//! Pre-resolve survival tests, both halves and waterlogged variants.

use super::{
    BlockRegistry, Carpet, Error, Pos, SIDES, SimpleWorld, StateId, Support, neighboring, states,
    support,
};
use crabgen_data::blocks::BlockState;

#[derive(Debug, Clone, Copy)]
enum Survival {
    Always,
    Floor(u32),
    Vegetation,
    SolidTop,
    Wall(usize),
    Spore,
    Carpet,
    Lily,
    Dripleaf,
    Seagrass(bool),
}

#[derive(Debug, Clone, Copy)]
enum Write {
    One,
    Double {
        lower: [StateId; 2],
        upper: [StateId; 2],
        water: bool,
    },
    PaleCarpet,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Target {
    pub(super) id: StateId,
    survival: Survival,
    write: Write,
}

fn facing(state: BlockState<'_>) -> Result<usize, Error> {
    SIDES
        .iter()
        .position(|&face| state.properties().any(|p| p == ("facing", face)))
        .ok_or(Error::Field("wall coral facing"))
}

fn behavior(state: BlockState<'_>, name: &str) -> Result<Survival, Error> {
    use Survival as S;
    Ok(match name {
        "melon" | "pumpkin" | "tuff" | "sculk_catalyst" | "sculk_shrieker" | "potent_sulfur" => {
            S::Always
        }
        "brown_mushroom" | "red_mushroom" => S::Floor(support::CENTER_UP),
        "ice_crystal" | "leaf_litter" => S::SolidTop,
        "spore_blossom" => S::Spore,
        "azalea" | "flowering_azalea" => S::Floor(support::AZALEA),
        "short_dry_grass" | "tall_dry_grass" | "dead_bush" => S::Floor(support::DRY),
        "small_dripleaf" => S::Dripleaf,
        "snow" => S::Floor(support::SNOW),
        "sea_pickle" => S::Floor(support::PICKLE),
        "seagrass" | "tall_seagrass" => S::Seagrass(name == "tall_seagrass"),
        "lily_pad" => S::Lily,
        "pale_moss_carpet" | "moss_carpet" => S::Carpet,
        "short_grass" | "tall_grass" | "fern" | "large_fern" | "bush" | "red_shrub"
        | "firefly_bush" | "sweet_berry_bush" | "lilac" | "peony" | "sunflower" | "rose_bush"
        | "pink_petals" | "wildflowers" | "poppy" | "dandelion" | "allium" | "blue_orchid"
        | "azure_bluet" | "oxeye_daisy" | "cornflower" | "lily_of_the_valley"
        | "closed_eyeblossom" | "red_tulip" | "orange_tulip" | "white_tulip" | "pink_tulip" => {
            S::Vegetation
        }
        _ if name.ends_with("_coral_block") => S::Always,
        _ if name.ends_with("_coral_wall_fan") => S::Wall(facing(state)?),
        _ if name.ends_with("_coral_fan") || name.ends_with("_coral") => S::SolidTop,
        _ => return Err(Error::Kind(name.into())),
    })
}

fn write_mode(blocks: &BlockRegistry, state: BlockState<'_>, name: &str) -> Result<Write, Error> {
    if name == "pale_moss_carpet" {
        return Ok(Write::PaleCarpet);
    }
    if !state.properties().any(|(k, _)| k == "half") {
        return Ok(Write::One);
    }
    if !state.properties().any(|p| p == ("half", "lower")) {
        return Err(Error::Field("double plant lower half"));
    }
    let half = |part, wet| {
        let props = state.properties().map(|(key, v)| {
            (
                key,
                match key {
                    "half" => part,
                    "waterlogged" => wet,
                    _ => v,
                },
            )
        });
        blocks.state_id(state.name(), props)
    };
    Ok(Write::Double {
        lower: [half("lower", "false")?, half("lower", "true")?],
        upper: [half("upper", "false")?, half("upper", "true")?],
        water: name == "tall_seagrass",
    })
}

impl Target {
    pub(super) fn resolve(blocks: &BlockRegistry, id: StateId) -> Result<Self, Error> {
        let state = blocks.state(id).ok_or(Error::Field("simple block state"))?;
        let name = state.name().trim_start_matches("minecraft:");
        Ok(Self {
            id,
            survival: behavior(state, name)?,
            write: write_mode(blocks, state, name)?,
        })
    }

    fn survives(self, world: &impl SimpleWorld, at: Pos, table: &Support) -> Result<bool, Error> {
        use Survival as S;
        let [x, y, z] = at;
        let floor = || table.read(world, [x, y - 1, z]);
        let here = || table.read(world, at);
        Ok(match self.survival {
            S::Always => true,
            S::Vegetation => floor()?.info.has(states::VEGETATION),
            S::Floor(mask) => floor()?.has(mask),
            S::SolidTop => floor()?.info.has(states::UP),
            S::Wall(i) => table
                .read(world, neighboring(at, i + 2))?
                .has(support::STURDY << i),
            S::Spore => {
                table.read(world, [x, y + 1, z])?.has(support::CENTER_DOWN)
                    && !here()?.info.has(states::WATER)
            }
            S::Carpet => !floor()?.info.has(states::AIR),
            S::Lily => {
                let base = floor()?;
                (base.info.has(states::WATER_SOURCE) || base.has(support::LILY))
                    && here()?.info.has(states::EMPTY)
            }
            S::Dripleaf => {
                let base = floor()?;
                base.has(support::DRIPLEAF)
                    || (here()?.info.has(states::WATER_SOURCE) && base.info.has(states::VEGETATION))
            }
            S::Seagrass(tall) => {
                let base = floor()?;
                base.info.has(states::UP)
                    && !base.has(support::NO_GRASS)
                    && (!tall || here()?.has(support::FULL_WATER))
            }
        })
    }

    pub(super) fn place(
        self,
        world: &mut impl SimpleWorld,
        at: Pos,
        table: &Support,
        carpet: &Carpet,
    ) -> Result<bool, Error> {
        if !self.survives(world, at, table)? {
            return Ok(false);
        }
        match self.write {
            Write::One => world.set_block(at, self.id)?,
            Write::PaleCarpet => carpet.place(world, at, table)?,
            Write::Double {
                lower,
                upper,
                water,
            } => {
                let [x, y, z] = at;
                let top = [x, y + 1, z];
                let above = table.read(world, top)?.info;
                let same_fluid = above.has(if water {
                    states::WATER_SOURCE
                } else {
                    states::EMPTY
                });
                if !(above.has(states::AIR) || same_fluid && above.has(states::REPLACEABLE)) {
                    return Ok(false);
                }
                // DoublePlantBlock copies waterlogging at each write. Other
                // two-block plants have no waterlogged property.
                let wet = lower[0] != lower[1] && table.read(world, at)?.info.has(states::WATER);
                world.set_block(at, lower[usize::from(wet)])?;
                let wet = upper[0] != upper[1] && table.read(world, top)?.info.has(states::WATER);
                world.set_block(top, upper[usize::from(wet)])?;
            }
        }
        Ok(true)
    }
}

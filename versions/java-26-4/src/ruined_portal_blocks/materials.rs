//! Position-seeded replacement, aging, protection and lava rules.

use super::{
    BTreeMap, BTreeSet, BlockRegistry, DataPack, Error, Info, LegacyRandom, Level, OreWorld,
    Portal, Prepared, Processor, RandomSource, Settings, StateId, coordinate_seed, decoration,
    feature_values, heightmaps, states,
};
use crate::simple_blocks::support::{STURDY, faces::classify};

const HORIZONTAL: [&str; 4] = ["north", "east", "south", "west"];

#[derive(Debug, Clone, Copy)]
enum Age {
    Full,
    Steps(StateId),
    SlabOrWall(StateId),
    Obsidian,
}

#[derive(Debug)]
pub(super) struct Materials {
    pub air: StateId,
    pub jigsaw: StateId,
    pub lava: StateId,
    pub rock: StateId,
    pub magma: StateId,
    pub obsidian: StateId,
    pub leaves: StateId,
    pub vine: StateId,
    pub vines: [StateId; 4],
    pub protected: BTreeSet<StateId>,
    sides: Box<[u32]>,
    gold: StateId,
    crying: StateId,
    stairs: [[StateId; 8]; 2],
    bricks: [StateId; 2],
    slabs: [StateId; 3],
    weather: BTreeMap<StateId, Age>,
    blackstone: BTreeMap<StateId, StateId>,
}

impl Materials {
    pub(super) fn new(
        data: &DataPack,
        registry: &BlockRegistry,
        templates: &[Prepared],
        nether: bool,
    ) -> Result<Self, Error> {
        let state = |name: &str| {
            registry
                .default_state(name)
                .ok_or(Error::Field("portal material"))
        };
        let template = templates.first().ok_or(Error::Field("portal templates"))?;
        let mut sides = Vec::with_capacity(registry.state_count());
        for raw in (0..=u16::MAX).take(registry.state_count()) {
            let id = StateId::new(raw);
            let block = registry.state(id).ok_or(Error::Field("portal block"))?;
            let name = block.name().trim_start_matches("minecraft:");
            let flags = if name.ends_with("_leaves") {
                15 * STURDY
            } else {
                classify(name, block, template.state_info(id)?)
            };
            sides.push(flags);
        }
        let vine = state("vine")?;
        let mut vines = [vine; 4];
        for (i, key) in HORIZONTAL.iter().enumerate() {
            vines[i] = feature_values::replace(registry, vine, key, "true")?;
        }
        let stairs = |name: &str| -> Result<[StateId; 8], Error> {
            let mut variants = [state(name)?; 8];
            for (i, side) in HORIZONTAL.iter().enumerate() {
                for (j, half) in ["top", "bottom"].iter().enumerate() {
                    let id = feature_values::replace(registry, state(name)?, "facing", side)?;
                    variants[2 * i + j] = feature_values::replace(registry, id, "half", half)?;
                }
            }
            Ok(variants)
        };
        Ok(Self {
            air: state("air")?,
            jigsaw: state("jigsaw")?,
            lava: state("lava")?,
            rock: state("netherrack")?,
            magma: state("magma_block")?,
            obsidian: state("obsidian")?,
            leaves: feature_values::replace(
                registry,
                state("jungle_leaves")?,
                "persistent",
                "true",
            )?,
            vine,
            vines,
            protected: heightmaps::tag(data, registry, "features_cannot_replace")
                .map_err(decoration::Error::from)?
                .into_iter()
                .map(|name| state(&name))
                .collect::<Result<_, _>>()?,
            sides: sides.into_boxed_slice(),
            gold: state("gold_block")?,
            crying: state("crying_obsidian")?,
            stairs: [
                stairs("stone_brick_stairs")?,
                stairs("mossy_stone_brick_stairs")?,
            ],
            bricks: [state("cracked_stone_bricks")?, state("mossy_stone_bricks")?],
            slabs: [
                state("stone_slab")?,
                state("stone_brick_slab")?,
                state("mossy_stone_brick_slab")?,
            ],
            weather: weathering(registry, templates)?,
            blackstone: if nether {
                blackstone(registry)?
            } else {
                BTreeMap::new()
            },
        })
    }

    pub(super) fn nether(&self) -> bool {
        !self.blackstone.is_empty()
    }

    pub(super) fn supports(&self, state: StateId, side: usize) -> Result<bool, Error> {
        Ok(self
            .sides
            .get(usize::from(state.get()))
            .ok_or(Error::Field("portal face"))?
            & (STURDY << side)
            != 0)
    }

    pub(super) fn bind(
        &self,
        registry: &BlockRegistry,
        template: &mut Prepared,
    ) -> Result<(), Error> {
        for id in [self.air, self.lava, self.magma, self.rock, self.crying]
            .into_iter()
            .chain(self.bricks)
            .chain(self.slabs)
            .chain(self.stairs.into_iter().flatten())
            .chain(self.blackstone.values().copied())
        {
            template.bind(registry, id)?;
        }
        for age in self.weather.values() {
            if let Age::Steps(id) | Age::SlabOrWall(id) = age {
                template.bind(registry, *id)?;
            }
        }
        Ok(())
    }
}

// BlackstoneReplaceProcessor follows aging and the lava substitution.
// Start from defaults and copy only stair facing, half, and slab type.
fn blackstone(registry: &BlockRegistry) -> Result<BTreeMap<StateId, StateId>, Error> {
    let mut result = BTreeMap::new();
    for raw in (0..=u16::MAX).take(registry.state_count()) {
        let id = StateId::new(raw);
        let block = registry.state(id).ok_or(Error::Field("blackstone state"))?;
        let name = match block.name().trim_start_matches("minecraft:") {
            "stone" => "polished_blackstone",
            "stone_bricks" | "mossy_stone_bricks" => "polished_blackstone_bricks",
            "stone_brick_stairs" | "mossy_stone_brick_stairs" => "polished_blackstone_brick_stairs",
            "stone_slab" | "smooth_stone_slab" => "polished_blackstone_slab",
            "stone_brick_slab" | "mossy_stone_brick_slab" => "polished_blackstone_brick_slab",
            "stone_brick_wall" | "mossy_stone_brick_wall" => "polished_blackstone_brick_wall",
            "chiseled_stone_bricks" => "chiseled_polished_blackstone",
            "cracked_stone_bricks" => "cracked_polished_blackstone_bricks",
            "iron_bars" => "iron_chain",
            _ => continue,
        };
        let mut target = registry
            .default_state(name)
            .ok_or(Error::Field("blackstone replacement"))?;
        for (key, value) in block.properties() {
            if matches!(key, "facing" | "half" | "type") {
                target = feature_values::replace(registry, target, key, value)?;
            }
        }
        result.insert(id, target);
    }
    Ok(result)
}

fn weathering(
    registry: &BlockRegistry,
    templates: &[Prepared],
) -> Result<BTreeMap<StateId, Age>, Error> {
    let mut result = BTreeMap::new();
    for &id in templates
        .iter()
        .flat_map(|t| t.template().palettes().iter().flatten())
    {
        let block = registry.state(id).ok_or(Error::Field("portal palette"))?;
        let inherit = |name: &str| registry.state_id(name, block.properties());
        let age = match block.name().trim_start_matches("minecraft:") {
            "stone" | "stone_bricks" | "chiseled_stone_bricks" => Age::Full,
            "stone_brick_stairs" => Age::Steps(inherit("mossy_stone_brick_stairs")?),
            "stone_brick_wall" => Age::SlabOrWall(inherit("mossy_stone_brick_wall")?),
            "stone_slab" | "smooth_stone_slab" | "stone_brick_slab" => {
                Age::SlabOrWall(inherit("mossy_stone_brick_slab")?)
            }
            "obsidian" => Age::Obsidian,
            _ => continue,
        };
        result.insert(id, age);
    }
    Ok(result)
}

pub(super) struct Weather<'a> {
    portal: Portal<'a>,
    blocks: &'a Materials,
}

impl<'a> Weather<'a> {
    pub(super) fn new(portal: Portal<'a>, blocks: &'a Materials) -> Self {
        Self { portal, blocks }
    }

    fn replace(&self, id: StateId, default: StateId, seed: i64) -> StateId {
        let blocks = self.blocks;
        let mut random = LegacyRandom::new(seed);
        if id == blocks.gold && random.next_float() < 0.3 {
            return blocks.air;
        }
        if default == blocks.lava {
            if matches!(self.portal.level, Level::Ocean) {
                return blocks.magma;
            }
            if self.portal.cold {
                return blocks.rock;
            }
            if random.next_float() < 0.2 {
                return blocks.magma;
            }
        }
        if id == blocks.rock && !self.portal.cold && random.next_float() < 0.07 {
            return blocks.magma;
        }
        id
    }

    fn age(&self, id: StateId, seed: i64) -> Result<StateId, Error> {
        let blocks = self.blocks;
        let mut random = LegacyRandom::new(seed);
        let moss = self.portal.mossiness;
        let draw = |r: &mut LegacyRandom, n| -> Result<usize, Error> {
            usize::try_from(r.next_int_bound(n)?).map_err(|_| Error::Field("age draw"))
        };
        let state = match blocks.weather.get(&id) {
            Some(Age::Full) if random.next_float() < 0.5 => {
                // Both variants consume orientation draws before choosing
                // the mossy group and then its brick or stair.
                let mut order = [0; 2];
                for index in &mut order {
                    *index = 2 * draw(&mut random, 4)? + draw(&mut random, 2)?;
                }
                let group = usize::from(random.next_float() < moss);
                if draw(&mut random, 2)? == 0 {
                    blocks.bricks[group]
                } else {
                    blocks.stairs[group][order[group]]
                }
            }
            Some(Age::Steps(stairs)) if random.next_float() < 0.5 => {
                let mossy = random.next_float() < moss;
                let i = draw(&mut random, 2)?;
                if mossy {
                    [*stairs, blocks.slabs[2]][i]
                } else {
                    blocks.slabs[i]
                }
            }
            Some(Age::SlabOrWall(state)) if random.next_float() < moss => *state,
            Some(Age::Obsidian) if random.next_float() < 0.15 => blocks.crying,
            _ => id,
        };
        Ok(state)
    }
}

impl<W: OreWorld> Processor<W> for Weather<'_> {
    fn process(
        &mut self,
        world: &W,
        _: &Settings,
        _: &Info,
        current: &mut Info,
    ) -> Result<bool, Error> {
        let [x, y, z] = current.at;
        let seed = coordinate_seed(x, y, z);
        let template = &self.portal.resource.template;
        let input = template.state_info(current.state)?.default;
        current.state = self.age(self.replace(current.state, input, seed), seed)?;
        let live = world
            .block(current.at)
            .ok_or(decoration::Error::MissingBlock(current.at))?;
        let default = template.state_info(live)?.default;
        if self.blocks.protected.contains(&default) {
            return Ok(false);
        }
        if default == self.blocks.lava {
            let info = template.state_info(current.state)?;
            if !info.has(states::UP) || !info.has(states::DOWN) {
                current.state = self.blocks.lava;
            }
        }
        if let Some(&replacement) = self.blocks.blackstone.get(&current.state) {
            current.state = replacement;
        }
        Ok(true)
    }
}

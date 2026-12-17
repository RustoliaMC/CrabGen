//! Local piece coordinates, clipped selector draws, doors and chests.

use super::{
    Bounds, Compound, Effect, Error, Frame, Material, OreWorld, Piece, Pos, StateId, Tag,
    decoration, number,
};
use crabgen_worldgen::random::RandomSource;

impl Frame {
    pub(super) fn parse(tag: &Compound) -> Result<Self, Error> {
        let Some(Tag::IntArray(values)) = tag.get("BB") else {
            return Err(Error::Field("BB"));
        };
        let &[x, y, z, end_x, end_y, end_z] = values.as_slice() else {
            return Err(Error::Field("BB"));
        };
        let bounds = Bounds {
            min: [x, y, z],
            max: [end_x, end_y, end_z],
        };
        for (lo, hi) in bounds.min.into_iter().zip(bounds.max) {
            if lo < -31_000_000 || hi > 31_000_000 || lo > hi || hi - lo >= 16 {
                return Err(Error::Field("BB"));
            }
        }
        let direction = match number(tag, "O")? {
            0 => 0,
            1 => 1,
            2 => 2,
            3 => 3,
            _ => return Err(Error::Field("O")),
        };
        Ok(Self { bounds, direction })
    }

    pub(super) fn intersects(self, clip: Bounds) -> bool {
        (0..3).all(|axis| {
            self.bounds.min[axis] <= clip.max[axis] && self.bounds.max[axis] >= clip.min[axis]
        })
    }

    pub(super) fn world(self, [x, y, z]: Pos) -> Pos {
        let Bounds { min, max } = self.bounds;
        let y = min[1] + y;
        match self.direction {
            0 => [min[0] + x, y, min[2] + z],
            1 => [max[0] - z, y, min[2] + x],
            2 => [min[0] + x, y, max[2] - z],
            _ => [min[0] + z, y, min[2] + x],
        }
    }

    pub(super) fn limit(self) -> Pos {
        let Bounds { min, max } = self.bounds;
        let mut size = std::array::from_fn(|i| max[i] - min[i]);
        if self.direction % 2 == 1 {
            size.swap(0, 2);
        }
        size
    }
}

fn volume(min: Pos, max: Pos) -> impl Iterator<Item = Pos> {
    (min[1]..=max[1]).flat_map(move |y| {
        (min[0]..=max[0]).flat_map(move |x| (min[2]..=max[2]).map(move |z| [x, y, z]))
    })
}

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Piece<'_, W, F> {
    pub(super) fn inside(&self, at: Pos) -> bool {
        (0..3).all(|i| (self.clip.min[i]..=self.clip.max[i]).contains(&at[i]))
    }

    fn material(&self, id: StateId) -> Result<Material, Error> {
        self.material
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::Field("state"))
    }

    fn read(&self, at: Pos) -> Result<Material, Error> {
        self.material(
            self.world
                .block(at)
                .ok_or(decoration::Error::MissingBlock(at))?,
        )
    }

    pub(super) fn put(&mut self, local: Pos, id: StateId) -> Result<(), Error> {
        let at = self.frame.world(local);
        if !self.inside(at) {
            return Ok(());
        }
        self.world.set_block(at, id)?;
        let event = if id == self.palette.water {
            Effect::Water(at)
        } else if id == self.palette.lava {
            Effect::Lava(at)
        } else if self.material(id)?.mark() {
            Effect::Mark(at)
        } else {
            return Ok(());
        };
        (self.sink)(self.world, event)
    }

    pub(super) fn fill(&mut self, min: Pos, max: Pos, id: StateId) -> Result<(), Error> {
        for at in volume(min, max) {
            self.put(at, id)?;
        }
        Ok(())
    }

    pub(super) fn shell(&mut self, door: &str, at: Pos) -> Result<(), Error> {
        self.bricks([0; 3], self.frame.limit(), true)?;
        self.door(door, at)
    }

    pub(super) fn bricks(&mut self, min: Pos, max: Pos, skip_air: bool) -> Result<(), Error> {
        let p = self.palette;
        for local in volume(min, max) {
            // Selectors that skip air see air outside the target. Unconditional
            // selectors still draw for the entire volume before clipping.
            if skip_air {
                let at = self.frame.world(local);
                if !self.inside(at) || self.read(at)?.air() {
                    continue;
                }
            }
            let id = if (0..3).any(|i| local[i] == min[i] || local[i] == max[i]) {
                match self.random.next_float() {
                    n if n < 0.2 => p.cracked,
                    n if n < 0.5 => p.mossy,
                    n if n < 0.55 => p.infested,
                    _ => p.brick,
                }
            } else {
                p.cave
            };
            self.put(local, id)?;
        }
        Ok(())
    }

    pub(super) fn door(&mut self, door: &str, [x, y, z]: Pos) -> Result<(), Error> {
        let p = self.palette;
        let frame = [[0, 0], [0, 1], [0, 2], [1, 2], [2, 2], [2, 1], [2, 0]];
        match door {
            "OPENING" => self.fill([x, y, z], [x + 2, y + 2, z], p.cave)?,
            "GRATES" => {
                self.fill([x + 1, y, z], [x + 1, y + 1, z], p.cave)?;
                for [dx, dy] in frame {
                    let id = if dy == 2 {
                        p.bars_ew
                    } else if dx == 0 {
                        p.bars_w
                    } else {
                        p.bars_e
                    };
                    self.put([x + dx, y + dy, z], id)?;
                }
            }
            "WOOD_DOOR" | "IRON_DOOR" => {
                for [dx, dy] in frame {
                    self.put([x + dx, y + dy, z], p.brick)?;
                }
                let iron = door == "IRON_DOOR";
                let [lower, upper] = if iron { p.iron_door } else { p.oak_door };
                self.put([x + 1, y, z], lower)?;
                self.put([x + 1, y + 1, z], upper)?;
                if iron {
                    self.put([x + 2, y + 1, z + 1], p.button_n)?;
                    self.put([x + 2, y + 1, z - 1], p.button_s)?;
                }
            }
            _ => return Err(Error::Field("EntryDoor")),
        }
        Ok(())
    }

    fn orientation(&self, [x, y, z]: Pos) -> Result<StateId, Error> {
        let chest = self.palette.chest;
        let nearby = [[x, y, z - 1], [x + 1, y, z], [x, y, z + 1], [x - 1, y, z]];
        let mut wall = None;
        for (side, at) in nearby.into_iter().enumerate() {
            let block = self.read(at)?;
            if block.chest() {
                return Ok(chest[0]);
            }
            if block.solid() && wall.replace(side).is_some() {
                wall = None;
                break;
            }
        }
        if let Some(side) = wall {
            return Ok(chest[(side + 2) % 4]);
        }
        for side in [0, 2, 3] {
            if !self.read(nearby[side])?.solid() {
                return Ok(chest[side]);
            }
        }
        Ok(chest[1])
    }

    pub(super) fn chest(&mut self, local: Pos, loot_table: &'static str) -> Result<(), Error> {
        let at = self.frame.world(local);
        if self.inside(at) && !self.read(at)?.chest() {
            let id = self.orientation(at)?;
            self.world.set_block(at, id)?;
            let loot_seed = self.random.next_long();
            (self.sink)(
                self.world,
                Effect::Chest {
                    at,
                    loot_table,
                    loot_seed,
                },
            )?;
        }
        Ok(())
    }
}

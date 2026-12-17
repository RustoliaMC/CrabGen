//! Material decisions descend from the highest non-air block. Carving changes
//! the output, but depth counters still describe the original noise column.

use super::{
    AREA, Aquifer, CarvingMask, Chunk, Error, HEIGHT, Sampler, Scratch, Substance, Terrain,
    world_position, y_at,
};
use crate::material::{Column, Solid};

impl Scratch {
    pub(super) fn fill(
        &mut self,
        source: &Terrain,
        density: &Sampler<'_>,
        chunk: &mut Chunk,
        fluids: &mut Aquifer<'_>,
        mask: Option<&CarvingMask>,
    ) -> Result<(), Error> {
        for (index, column) in self.columns.iter_mut().enumerate() {
            let [x, z] = world_position(chunk.position, index);
            let top = ((self.tops[index] + 1).cast_unsigned() as usize).min(HEIGHT - 1);
            let biome = chunk.biomes[top * AREA + index];
            if biome == source.eroded {
                source.extensions.eroded_badlands(x, z, column);
            }
            let rules = source.materials.column(
                density,
                [x, z],
                gradient(&self.tops, index),
                &mut self.cache,
            );
            let pass = Pass {
                source,
                mask,
                rules,
                index,
                x,
                z,
            };
            pass.apply(chunk, column, fluids)?;
            if biome == source.frozen || biome == source.deep_frozen {
                pass.freeze(chunk, biome == source.deep_frozen)?;
            }
        }
        Ok(())
    }
}

struct Pass<'a> {
    source: &'a Terrain,
    mask: Option<&'a CarvingMask>,
    rules: Column<'a>,
    index: usize,
    x: i32,
    z: i32,
}

impl Pass<'_> {
    fn carved(&self, y: i32) -> bool {
        self.mask
            .is_some_and(|mask| mask.contains([self.x, y, self.z]))
    }

    fn freeze(&self, chunk: &mut Chunk, deep: bool) -> Result<(), Error> {
        let mut states = std::array::from_fn(|y| chunk.blocks[y * AREA + self.index]);
        let melt = self.source.extensions.melts(self.x, self.z, deep);
        self.source.extensions.frozen_ocean(
            self.x,
            self.z,
            self.rules.minimum,
            melt,
            &mut states,
        )?;
        for (y, state) in states.into_iter().enumerate() {
            if !self.carved(y_at(y)) {
                chunk.blocks[y * AREA + self.index] = state;
            }
        }
        Ok(())
    }

    fn apply(
        &self,
        chunk: &mut Chunk,
        column: &[Substance; HEIGHT],
        fluids: &mut Aquifer<'_>,
    ) -> Result<(), Error> {
        let mut above = 0;
        let mut water = None;
        let mut ceiling = i32::MAX;
        let mut exposed = false;
        for (level, &cell) in column.iter().enumerate().rev() {
            let y = y_at(level);
            let slot = level * AREA + self.index;
            let carved = self.carved(y);
            match cell {
                Substance::Air => {
                    above = 0;
                    water = None;
                    exposed &= carved;
                }
                Substance::Lava | Substance::Water => {
                    water.get_or_insert(y + 1);
                    chunk.blocks[slot] = if cell == Substance::Water {
                        self.source.water
                    } else {
                        self.source.lava
                    };
                    exposed &= carved;
                }
                Substance::Solid => {
                    if y <= ceiling {
                        ceiling = ceiling_below(&column[..level]);
                    }
                    above += 1;
                    let block = Solid {
                        at: [self.x, y, self.z],
                        biome: chunk.biomes[slot],
                        water,
                        above,
                        below: y - ceiling + 1,
                    };
                    let mut state = self.rules.state(block)?;
                    // The pinned normal profile only marks bedrock uncarvable.
                    if carved && state != self.source.bedrock {
                        let (cut, schedule) = fluids.sample(block.at, 0.0)?;
                        if cut != Substance::Solid {
                            exposed |= above == 1;
                            chunk.blocks[slot] = match cut {
                                Substance::Water => self.source.water,
                                Substance::Lava => self.source.lava,
                                Substance::Solid | Substance::Air => self.source.air,
                            };
                            chunk.updates[slot] = schedule;
                            continue;
                        }
                    }
                    if exposed && state == self.source.dirt {
                        state = self.rules.state(Solid { above: 1, ..block })?;
                    }
                    exposed = false;
                    chunk.blocks[slot] = state;
                    chunk.updates[slot] = state == self.source.water || state == self.source.lava;
                }
            }
        }
        Ok(())
    }
}

// The original column clips its neighbors at the chunk edges.
pub(super) fn gradient(tops: &[i32; AREA], i: usize) -> [i32; 2] {
    let x = i % 16;
    let z = i / 16;
    let height = |x: usize, z: usize| tops[z * 16 + x];
    [
        height((x + 1).min(15), z) - height(x.saturating_sub(1), z),
        height(x, (z + 1).min(15)) - height(x, z.saturating_sub(1)),
    ]
}

fn ceiling_below(lower: &[Substance]) -> i32 {
    lower
        .iter()
        .rposition(|&v| v != Substance::Solid)
        .map_or(-4096, |i| y_at(i + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradients_clip_at_chunk_boundaries() {
        let mut height = [0; AREA];
        height[0] = 1;
        height[1] = 3;
        height[15] = 20;
        height[16] = 6;
        assert_eq!(gradient(&height, 0), [2, 5]);
        assert_eq!(gradient(&height, 15), [20, -20]);
        assert_eq!(gradient(&height, 1), [-1, -3]);
    }

    #[test]
    fn first_solid_above_air_or_fluid_is_the_ceiling() {
        assert_eq!(ceiling_below(&[Substance::Air, Substance::Solid]), -63);
        assert_eq!(ceiling_below(&[Substance::Lava, Substance::Water]), -62);
        assert!(ceiling_below(&[Substance::Solid]) < -64);
    }
}

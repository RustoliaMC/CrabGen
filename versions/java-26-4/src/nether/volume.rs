//! Fresh density, material and carving pass for the lower eight sections.

use super::{Beardifier, Chunk, Error, SEA_LEVEL, Terrain, surface::Solid};
use crate::carvers::CarvingMask;
use crabgen_data::blocks::StateId;
use crabgen_worldgen::upscale::VerticalCell;

impl Terrain {
    /// Sample the raw, uncarved column used for structure height and support tests.
    /// Coordinates are absolute block X and Z. The result uses netherrack for
    /// Java's solid sentinel, plus actual air and lava IDs. No surface rules apply.
    ///
    /// # Errors
    ///
    /// Rejects columns outside the supported horizontal chunk bounds.
    pub fn base_column(&self, [x, z]: [i32; 2]) -> Result<[StateId; 128], Error> {
        super::validate([x >> 4, z >> 4])?;
        let [x0, z0] = [x, z].map(|v| v.div_euclid(4) * 4);
        let mut columns = [[0.0; 17]; 4];
        for (i, column) in (0..).zip(&mut columns) {
            for (y, sample) in (0..=128).step_by(8).zip(column) {
                let base = self.base.sample(x0 + 4 * (i % 2), y, z0 + 4 * (i / 2));
                *sample = slides(y, base) * 0.64;
            }
        }
        let corner = |bx: i32, y: i32, bz: i32| {
            let index = ((bx - x0) / 4 + 2 * ((bz - z0) / 4)).cast_unsigned() as usize;
            columns[index][(y / 8).cast_unsigned() as usize]
        };
        let mut states = [self.air; 128];
        let mut line: Option<VerticalCell> = None;
        for (y, state) in (0..).zip(&mut states) {
            let at = [x, y, z];
            let sample = line.and_then(|cell| cell.get(at)).unwrap_or_else(|| {
                let (value, cell) = self.grid.vertical_cell(at, corner);
                line = Some(cell);
                value
            });
            if squeeze(sample) > 0.0 {
                *state = self.solid;
            } else if y < SEA_LEVEL {
                *state = self.lava;
            }
        }
        Ok(states)
    }

    pub(super) fn densities(
        &self,
        position: [i32; 2],
        influences: Option<&Beardifier>,
        values: &mut [f32],
    ) {
        let [x0, z0] = position.map(|v| v * 16);
        let mut columns = [[0.0; 17]; 25];
        for (i, column) in (0..).zip(&mut columns) {
            let x = x0 + 4 * (i % 5);
            let z = z0 + 4 * (i / 5);
            for (y, value) in (0..=128).step_by(8).zip(column) {
                *value = slides(y, self.base.sample(x, y, z)) * 0.64;
            }
        }
        let corner = |x: i32, y: i32, z: i32| {
            let i = ((x - x0) / 4 + 5 * ((z - z0) / 4)).cast_unsigned() as usize;
            columns[i][(y / 8).cast_unsigned() as usize]
        };
        for z in 0..16 {
            for x in 0..16 {
                let mut line: Option<VerticalCell> = None;
                for y in 0..128 {
                    let at = [x + x0, y, z + z0];
                    let sample = line.and_then(|cell| cell.get(at)).unwrap_or_else(|| {
                        let (value, cell) = self.grid.vertical_cell(at, corner);
                        line = Some(cell);
                        value
                    });
                    let squeezed = squeeze(sample);
                    let slot = (x + 16 * z + 256 * y).cast_unsigned() as usize;
                    values[slot] = squeezed + influences.map_or(0.0, |b| b.sample(at));
                }
            }
        }
    }

    pub(super) fn fill(
        &self,
        chunk: &mut Chunk,
        field: &[f32],
        mask: &CarvingMask,
    ) -> Result<(), Error> {
        let [x0, z0] = chunk.position.map(|v| v * 16);
        for index in 0..256_i32 {
            let x = x0 + index % 16;
            let z = z0 + index / 16;
            let samples = self.materials.samples(x, z);
            let index = index.cast_unsigned() as usize;
            let solid = |y: usize| field[index + 256 * y] > 0.0;
            let mut above = 0;
            let mut ceiling = i32::MAX;
            for y in (0..128_i32).rev() {
                let level = y.cast_unsigned() as usize;
                let slot = index + 256 * level;
                let fluid = if y < SEA_LEVEL { self.lava } else { self.air };
                if !solid(level) {
                    if fluid == self.air {
                        above = 0;
                    }
                    chunk.blocks[slot] = fluid;
                    continue;
                }
                // Material depths use original terrain, even through carved blocks.
                if y <= ceiling {
                    ceiling = (0..y)
                        .rev()
                        .find(|&j| !solid(j.cast_unsigned() as usize))
                        .map_or(-4096, |n| n + 1);
                }
                above += 1;
                let at = [x, y, z];
                let block = Solid {
                    at,
                    biome: chunk.biomes[slot],
                    above,
                    below: y - ceiling + 1,
                };
                let state = self.materials.state(&samples, block)?;
                if state != self.bedrock && mask.contains(at) {
                    chunk.blocks[slot] = fluid;
                } else {
                    chunk.blocks[slot] = state;
                    // Material-rule lava needs processing. Sea lava does not.
                    chunk.updates[slot] = state == self.lava;
                }
            }
        }
        Ok(())
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "The clipped slide distances are small integers, converted to Java float"
)]
fn slides(y: i32, sample: f32) -> f32 {
    let upper = 1.0 - (y.clamp(104, 128) - 104) as f32 * (1.0 / 24.0);
    let lower = (y.clamp(-8, 24) + 8) as f32 * (1.0 / 32.0);
    lerp(lower, 2.5, lerp(upper, 0.9375, sample))
}

fn squeeze(value: f32) -> f32 {
    let clamped = value.clamp(-1.0, 1.0);
    clamped / 2.0 - clamped * clamped * clamped / 24.0
}

fn lerp(weight: f32, first: f32, second: f32) -> f32 {
    match weight {
        0.0 => first,
        1.0 => second,
        _ => first + weight * (second - first),
    }
}

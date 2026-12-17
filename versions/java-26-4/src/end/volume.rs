//! Fill the lower 128 blocks from the seeded 8 × 4 × 8 density grid.

use super::{Beardifier, Terrain, islands::Field};
use crabgen_worldgen::upscale::VerticalCell;

impl Terrain {
    pub(super) fn densities(
        &self,
        position: [i32; 2],
        field: &Field,
        influences: Option<&Beardifier>,
        mut emit: impl FnMut(usize, f32),
    ) {
        let [base_x, base_z] = position.map(|v| v * 16);
        let mut columns = [[0.0; 33]; 9];
        for (index, values) in columns.iter_mut().enumerate() {
            let x = base_x + [0, 8, 16][index % 3];
            let z = base_z + [0, 8, 16][index / 3];
            for (y, value) in (0..=128).step_by(4).zip(values) {
                let sum = field.erosion[index] + self.base.sample(x, y, z);
                *value = slides(y, sum) * 0.64;
            }
        }
        let corner = |x: i32, y: i32, z: i32| {
            let dx = ((x - base_x) / 8).cast_unsigned() as usize;
            let dz = ((z - base_z) / 8).cast_unsigned() as usize;
            columns[dx + dz * 3][(y / 4).cast_unsigned() as usize]
        };
        for z in 0..16 {
            for x in 0..16 {
                let mut line: Option<VerticalCell> = None;
                for y in 0..128 {
                    let at = [base_x + x, y, base_z + z];
                    let raw = line.and_then(|v| v.get(at)).unwrap_or_else(|| {
                        let (value, cell) = self.grid.vertical_cell(at, corner);
                        line = Some(cell);
                        value
                    });
                    let clamped = raw.clamp(-1.0, 1.0);
                    let squeezed = clamped / 2.0 - clamped * clamped * clamped / 24.0;
                    let density = squeezed + influences.map_or(0.0, |input| input.sample(at));
                    emit((x + 16 * z + 256 * y).cast_unsigned() as usize, density);
                }
            }
        }
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "The End density graph uses float gradients at Y 0 to 128"
)]
fn slides(y: i32, sum: f32) -> f32 {
    let upper = 1.0 - (y.clamp(56, 312) - 56) as f32 * (1.0 / 256.0);
    let lower = (y.clamp(4, 32) - 4) as f32 * (1.0 / 28.0);
    lerp(lower, -0.234_375, lerp(upper, -23.4375, sum))
}

fn lerp(weight: f32, first: f32, second: f32) -> f32 {
    match weight {
        0.0 => first,
        1.0 => second,
        _ => first + weight * (second - first),
    }
}

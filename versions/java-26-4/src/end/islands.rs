//! Two-dimensional erosion lattice shared by the End biome and density paths.

use super::{BiomeId, BiomeZoom, Simplex, VOLUME};

#[derive(Debug, Clone, Copy)]
struct Site {
    chunk: [i32; 2],
    slope: Option<f32>,
}

#[derive(Debug)]
pub(super) struct Cache {
    sites: Vec<Option<Site>>,
    last: Option<([i32; 2], Field)>,
}

/// Nine density columns on an 8-block grid and the 3×3 biome neighborhood.
#[derive(Debug, Clone, Copy)]
pub(super) struct Field {
    pub(super) erosion: [f32; 9],
    biomes: [BiomeId; 9],
}

impl Cache {
    pub(super) fn new() -> Self {
        Self {
            sites: vec![None; 32 * 32],
            last: None,
        }
    }

    fn slope(&mut self, source: &Simplex, chunk: [i32; 2]) -> Option<f32> {
        let [x, z] = chunk.map(|v| (v.cast_unsigned() & 31) as usize);
        let slot = &mut self.sites[x + 32 * z];
        if let Some(site) = slot
            && site.chunk == chunk
        {
            return site.slope;
        }
        let slope = slope(source, chunk);
        *slot = Some(Site { chunk, slope });
        slope
    }

    pub(super) fn field(&mut self, source: &Simplex, chunk: [i32; 2]) -> Field {
        if let Some((previous, field)) = self.last
            && previous == chunk
        {
            return field;
        }
        let [cx, cz] = chunk;
        let mut erosion = [-100.0; 9];
        let mut centers = [-100.0; 9];
        // A 12-chunk search around each sample covers every positive
        // contribution. Include the adjacent chunk centers for biome zoom
        // and the extra truncation step on the negative side of the origin.
        for x in cx - 14..=cx + 14 {
            for z in cz - 14..=cz + 14 {
                if let Some(factor) = self.slope(source, [x, z]) {
                    let delta = [(cx - x) * 2, (cz - z) * 2];
                    spread(&mut erosion, delta, factor, [0, 1, 2]);
                    spread(&mut centers, delta, factor, [-1, 1, 3]);
                }
            }
        }
        let mut biomes = [BiomeId::End; 9];
        for (i, [dx, dz]) in (0..3).flat_map(|z| (0..3).map(move |x| [x, z])).enumerate() {
            erosion[i] = density(erosion[i].max(main_island(cx * 16 + dx * 8, cz * 16 + dz * 8)));
            let at = [cx + dx - 1, cz + dz - 1];
            if outer(at) {
                biomes[i] = biome(density(centers[i]));
            }
        }
        let field = Field { erosion, biomes };
        self.last = Some((chunk, field));
        field
    }
}

impl Field {
    pub(super) fn center(&self) -> BiomeId {
        self.biomes[4]
    }

    pub(super) fn zoom(&self, zoom: BiomeZoom, [x, z]: [i32; 2]) -> Vec<BiomeId> {
        if self.biomes.iter().all(|&v| v == self.center()) {
            return vec![self.center(); VOLUME];
        }
        let mut blocks = Vec::with_capacity(VOLUME);
        for y in 0..16 {
            blocks.extend(zoom.section([x, y, z], |[qx, _, qz]| {
                let dx = (qx >> 2) - x + 1;
                let dz = (qz >> 2) - z + 1;
                self.biomes[(dx + dz * 3).cast_unsigned() as usize]
            }));
        }
        blocks
    }
}

fn outer([x, z]: [i32; 2]) -> bool {
    i64::from(x).pow(2) + i64::from(z).pow(2) > 4096
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Vanilla computes outer island slope and its remainder in f32"
)]
fn slope(source: &Simplex, [x, z]: [i32; 2]) -> Option<f32> {
    if !outer([x, z]) || source.sample(f64::from(x), f64::from(z)) >= -0.9 {
        return None;
    }
    Some(((x as f32).abs() * 3439.0 + (z as f32).abs() * 147.0) % 13.0 + 9.0)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Offsets are at most 31 half-chunks"
)]
fn spread(values: &mut [f32; 9], [x, z]: [i32; 2], factor: f32, steps: [i32; 3]) {
    for (row, dz) in steps.into_iter().enumerate() {
        for (col, dx) in steps.into_iter().enumerate() {
            let distance = (((x + dx).pow(2) + (z + dz).pow(2)) as f32).sqrt();
            let cell = &mut values[row * 3 + col];
            *cell = cell.max((100.0 - distance * factor).min(80.0));
        }
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Only points near the main island require a square root"
)]
fn main_island(x: i32, z: i32) -> f32 {
    if x.abs() >= 200 || z.abs() >= 200 {
        return -100.0;
    }
    (100.0 - ((x * x + z * z) as f32).sqrt()).clamp(-100.0, 80.0)
}

fn density(height: f32) -> f32 {
    (height - 8.0) / 128.0
}

fn biome(erosion: f32) -> BiomeId {
    if erosion > 0.25 {
        BiomeId::Highlands
    } else if erosion >= -0.0625 {
        BiomeId::Midlands
    } else if erosion < -0.21875 {
        BiomeId::Islands
    } else {
        BiomeId::Barrens
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circle_and_erosion_thresholds_keep_stock_ties() {
        assert!(!outer([-64, 0]));
        assert!(outer([-64, 1]));
        assert!(outer([1_874_998, 1_874_998]));
        assert_eq!(biome(0.25), BiomeId::Midlands);
        assert_eq!(biome(-0.0625), BiomeId::Midlands);
        assert_eq!(biome(-0.21875), BiomeId::Barrens);
    }
}

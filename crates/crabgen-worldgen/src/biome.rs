//! Upscale Java Edition quart biomes to block coordinates.
//!
//! A quart spans four blocks per axis. Climate sampling and vertical
//! boundary rules belong to the source grid. The zoom only selects a
//! source coordinate, preserving the release-specific distance sum order.

use std::ops::Range;

use sha2::{Digest, Sha256};

/// Seeded block-to-quart selection for a world.
///
/// Construct once per world. Coordinates are always in X, Y, Z order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BiomeZoom {
    seed: i64,
    order: DistanceOrder,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DistanceOrder {
    XFirst,
    ZFirst,
}

impl BiomeZoom {
    /// Select the Java 26.4 cached biome resolver used by existing providers.
    #[must_use]
    pub fn new(seed: i64) -> Self {
        Self::with_order(seed, DistanceOrder::XFirst)
    }

    /// Select Java 26.3's direct `BiomeManager` arithmetic for block and
    /// section queries. Reversing the distance sum can change near-ties.
    #[must_use]
    pub fn java_26_3(seed: i64) -> Self {
        Self::with_order(seed, DistanceOrder::ZFirst)
    }

    // Both releases use BiomeManager.obfuscateSeed once per world.
    fn with_order(seed: i64, order: DistanceOrder) -> Self {
        let digest = Sha256::digest(seed.to_le_bytes());
        let mut bytes = [0; 8];
        bytes.copy_from_slice(&digest[..8]);
        Self {
            seed: i64::from_le_bytes(bytes),
            order,
        }
    }

    /// Returns the selected absolute quart coordinate for one absolute block.
    ///
    /// The selected Y can be one quart outside the world. Clamp it when
    /// reading the biome, after selection.
    #[must_use]
    pub fn source(self, block: [i32; 3]) -> [i32; 3] {
        let shifted = block.map(|v| v.wrapping_sub(2));
        let [xs, ys, zs] = shifted.map(|v| [v >> 2, (v >> 2) + 1]);
        let points = corners(|x, y, z| [xs[x], ys[y], zs[z]]);
        let jitter = points.map(|p| self.jitter(p));
        let fraction = shifted.map(|v| f64::from(v & 3) / 4.0);
        points[nearest(self.order, fraction, &jitter)]
    }

    /// Resolves one 16³ section at `[chunk_x, section_y, chunk_z]`.
    ///
    /// The result uses palette order `(local_y * 16 + local_z) * 16 + local_x`.
    /// Use a small copyable biome ID for `T`. The callback reads a 6³ grid of
    /// **absolute quart** positions from a prepared neighborhood, including
    /// one quart of padding on each side. It must apply any Y clamp to the
    /// lookup only. The jitter always uses the original position.
    ///
    /// ```
    /// use crabgen_worldgen::biome::BiomeZoom;
    ///
    /// let zoom = BiomeZoom::new(42);
    /// let read = |[_, y, _]: [i32; 3]| y.clamp(-16, 79);
    /// let section = zoom.section([-1, -4, 0], read);
    /// assert_eq!(section[0], read(zoom.source([-16, -64, 0])));
    /// ```
    #[must_use]
    pub fn section<T: Copy + Eq>(
        self,
        section: [i32; 3],
        lookup: impl FnMut([i32; 3]) -> T,
    ) -> [T; 4096] {
        // Each group of blocks shares the same eight candidates. The two
        // outer groups are half-width because the origin is shifted by two.
        const CELLS: [Range<usize>; 5] = [0..2, 2..6, 6..10, 10..14, 14..16];

        let grid = neighborhood(section, lookup);
        let first = grid[0][0][0];
        let mut blocks = [first; 4096];
        if grid.iter().flatten().flatten().all(|&v| v == first) {
            return blocks;
        }

        let jitter = neighborhood(section, |p| self.jitter(p));
        for (cy, ys) in CELLS.into_iter().enumerate() {
            for (cz, zs) in CELLS.into_iter().enumerate() {
                for (cx, xs) in CELLS.into_iter().enumerate() {
                    let values = corners(|x, y, z| grid[cx + x][cz + z][cy + y]);
                    let uniform = values.iter().all(|&v| v == values[0]);
                    let offsets = corners(|x, y, z| jitter[cx + x][cz + z][cy + y]);
                    for y in ys.clone() {
                        for z in zs.clone() {
                            let start = (y * 16 + z) * 16;
                            if uniform {
                                blocks[start + xs.start..start + xs.end].fill(values[0]);
                                continue;
                            }
                            for x in xs.clone() {
                                let fraction = [x, y, z].map(|i| [0.5, 0.75, 0.0, 0.25][i & 3]);
                                blocks[start + x] = values[nearest(self.order, fraction, &offsets)];
                            }
                        }
                    }
                }
            }
        }
        blocks
    }

    fn jitter(self, quart: [i32; 3]) -> [f64; 3] {
        let mut state = self.seed;
        for _ in 0..2 {
            for salt in quart {
                state = mix(state, i64::from(salt));
            }
        }
        let y = mix(state, self.seed);
        let z = mix(y, self.seed);
        [state, y, z].map(|v| {
            let bits = ((v >> 24) & 1023) as i32;
            (f64::from(bits) / 1024.0 - 0.5) * 0.9
        })
    }
}

fn mix(state: i64, salt: i64) -> i64 {
    let factor = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    state.wrapping_mul(factor).wrapping_add(salt)
}

// CachedChunkBiomeResolver visits X, then Z, then Y (innermost).
fn neighborhood<T>(section: [i32; 3], mut lookup: impl FnMut([i32; 3]) -> T) -> [[[T; 6]; 6]; 6] {
    let [xs, ys, zs] =
        section.map(|s| [-1, 0, 1, 2, 3, 4].map(|v| s.wrapping_mul(4).wrapping_add(v)));
    xs.map(|x| zs.map(|z| ys.map(|y| lookup([x, y, z]))))
}

fn corners<T>(mut lookup: impl FnMut(usize, usize, usize) -> T) -> [T; 8] {
    std::array::from_fn(|i| lookup(i >> 2, (i >> 1) & 1, i & 1))
}

fn nearest(order: DistanceOrder, fraction: [f64; 3], jitter: &[[f64; 3]; 8]) -> usize {
    let [xs, ys, zs] = fraction.map(|v| [v, v - 1.0]);
    let mut best = 0;
    let mut minimum = f64::INFINITY;
    for (i, &[dx, dy, dz]) in jitter.iter().enumerate() {
        let x = xs[i >> 2] + dx;
        let y = ys[(i >> 1) & 1] + dy;
        let z = zs[i & 1] + dz;
        // Both paths keep the first tie. The sum order matters before
        // that comparison, as the 26.3 rounding witness demonstrates.
        let distance = match order {
            DistanceOrder::XFirst => x * x + y * y + z * z,
            DistanceOrder::ZFirst => z * z + y * y + x * x,
        };
        if distance < minimum {
            best = i;
            minimum = distance;
        }
    }
    best
}

//! Seed-independent biome temperature for the normal Overworld.

use super::SEA_LEVEL;
use crate::random::{InvalidBound, LegacyRandom, RandomSource};

/// Immutable biome temperature samplers. These use fixed legacy seeds,
/// independent of both the world seed and the climate parameter router.
#[derive(Debug)]
pub struct Temperature {
    altitude: Simplex,
    biome: Simplex,
    frozen: [Simplex; 3],
}

impl Temperature {
    /// Prepare the fixed samplers once, or borrow them from
    /// [`super::Extensions::temperature`].
    ///
    /// # Errors
    ///
    /// Returns an error if a permutation draw rejects its bound.
    pub fn new() -> Result<Self, InvalidBound> {
        let mut source = LegacyRandom::new(3456);
        Ok(Self {
            altitude: Simplex::new(&mut LegacyRandom::new(1234))?,
            biome: Simplex::new(&mut LegacyRandom::new(2345))?,
            frozen: [
                Simplex::new(&mut source)?,
                Simplex::new(&mut source)?,
                Simplex::new(&mut source)?,
            ],
        })
    }

    /// Return the biome temperature at absolute block coordinates.
    /// Supply the biome's base temperature and whether its JSON uses the
    /// `frozen` modifier. Snow requires a result strictly below 0.15.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "Java converts coordinates to floats before altitude adjustment"
    )]
    pub fn at(&self, [x, y, z]: [i32; 3], base: f32, frozen: bool) -> f32 {
        const THRESHOLD: i32 = SEA_LEVEL + 17;
        let value = if frozen && self.warm_patch(f64::from(x), f64::from(z)) {
            0.2
        } else {
            base
        };
        if y <= THRESHOLD {
            return value;
        }
        let offset = self
            .altitude
            .sample(f64::from(x as f32 / 8.0), f64::from(z as f32 / 8.0));
        value - (offset * 8.0 + y as f32 - THRESHOLD as f32) * 0.05 / 40.0
    }

    /// The fixed legacy-seed 2345 field shared with placement counts.
    #[must_use]
    pub fn biome_info(&self, x: f64, z: f64) -> f32 {
        self.biome.sample(x, z)
    }

    fn warm_patch(&self, x: f64, z: f64) -> bool {
        let frozen = self.frozen_noise(x * 0.05, z * 0.05) * 7.0;
        let local = self.biome_info(x * 0.2, z * 0.2);
        f64::from(frozen) + f64::from(local) < 0.3
            && f64::from(self.biome_info(x * 0.09, z * 0.09)) < 0.8
    }

    pub(super) fn frozen_noise(&self, x: f64, z: f64) -> f32 {
        let [first, second, third] = &self.frozen;
        first.sample(x, z) * (1.0 / 7.0)
            + second.sample(x * 0.5, z * 0.5) * (2.0 / 7.0)
            + third.sample(x * 0.25, z * 0.25) * (4.0 / 7.0)
    }
}

/// Two-dimensional simplex lattice with the origin fixed at zero.
#[derive(Debug)]
pub struct Simplex([u8; 256]);

impl Simplex {
    /// Shuffle a permutation using the supplied legacy random stream.
    ///
    /// # Errors
    /// Propagates a rejected random bound.
    pub fn new(random: &mut LegacyRandom) -> Result<Self, InvalidBound> {
        // Three unused double offsets still advance the legacy stream.
        random.consume(6);
        let mut permutation = [0; 256];
        for value in 0..=u8::MAX {
            permutation[usize::from(value)] = value;
        }
        for i in 0..256 {
            let offset = random.next_int_bound(256 - i)?.cast_unsigned() as usize;
            let index = i.cast_unsigned() as usize;
            permutation.swap(index, index + offset);
        }
        Ok(Self(permutation))
    }

    /// Evaluate the noise at two continuous coordinates.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Java floors skewed coordinates to ints and narrows the final sample to float"
    )]
    pub fn sample(&self, x: f64, z: f64) -> f32 {
        let root = 3.0_f64.sqrt();
        let skew = (x + z) * (0.5 * (root - 1.0));
        let cell_x = (x + skew).floor() as i32;
        let cell_z = (z + skew).floor() as i32;
        let step = (3.0 - root) / 6.0;
        let unskew = f64::from(cell_x.wrapping_add(cell_z)) * step;
        let dx = x - (f64::from(cell_x) - unskew);
        let dz = z - (f64::from(cell_z) - unskew);
        let (ax, az) = if dx > dz { (1, 0) } else { (0, 1) };
        let corner = |ox: i32, oz: i32| {
            let shift = f64::from(ox + oz) * step;
            let px = dx - f64::from(ox) + shift;
            let pz = dz - f64::from(oz) + shift;
            let radius = 0.5 - px * px - pz * pz;
            if radius < 0.0 {
                return 0.0;
            }
            let hash_z = self.permute(cell_z.wrapping_add(oz));
            let hash = self.permute(cell_x.wrapping_add(ox).wrapping_add(hash_z));
            let weight = radius * radius;
            weight * weight * dot(hash, px, pz)
        };
        (70.0 * (corner(0, 0) + corner(ax, az) + corner(1, 1))) as f32
    }

    fn permute(&self, index: i32) -> i32 {
        i32::from(self.0[(index.cast_unsigned() & 255) as usize])
    }
}

// Project the twelve cube-edge gradients onto the horizontal plane.
fn dot(hash: i32, x: f64, z: f64) -> f64 {
    match hash % 12 {
        0 => x + z,
        1 => -x + z,
        2 => x - z,
        3 => -x - z,
        4 | 6 => x,
        5 | 7 => -x,
        8 | 10 => z,
        _ => -z,
    }
}

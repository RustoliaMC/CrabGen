//! Fluid level decisions are cached at the jittered cell centers.

use super::{AquiferField, Sampler, Substance};

const DRY: i32 = -32_512;
const DEEP_LAVA: i32 = -54;
const SEA_LEVEL: i32 = 63;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Fluid {
    level: i32,
    kind: Substance,
}

impl Fluid {
    pub(super) fn global(y: i32) -> Self {
        if y < DEEP_LAVA {
            Self {
                level: DEEP_LAVA,
                kind: Substance::Lava,
            }
        } else {
            Self {
                level: SEA_LEVEL,
                kind: Substance::Water,
            }
        }
    }

    pub(super) fn at(self, y: i32) -> Substance {
        if y < self.level {
            self.kind
        } else {
            Substance::Air
        }
    }

    /// Resolve the interface between two reservoirs. Only the narrow band
    /// near a potential wall requires a sample of the barrier field.
    pub(super) fn pressure(self, other: Self, y: i32, barrier: impl FnOnce() -> f64) -> f64 {
        if matches!(
            (self.at(y), other.at(y)),
            (Substance::Lava, Substance::Water) | (Substance::Water, Substance::Lava)
        ) {
            return 2.0;
        }
        if self.level == other.level {
            return 0.0;
        }
        let midpoint = f64::from(self.level + other.level) * 0.5;
        let offset = f64::from(y) + 0.5 - midpoint;
        let overlap = f64::from((self.level - other.level).abs()) * 0.5 - offset.abs();
        let shape = if offset > 0.0 {
            overlap / if overlap > 0.0 { 1.5 } else { 2.5 }
        } else {
            let shifted = overlap + 3.0;
            shifted / if shifted > 0.0 { 3.0 } else { 10.0 }
        };
        let noise = if (-2.0..=2.0).contains(&shape) {
            barrier()
        } else {
            0.0
        };
        2.0 * (noise + shape)
    }
}

// The central sample must come first. Subsequent early returns also depend
// on the order of neighboring offsets.
const SURFACE_OFFSETS: [[i32; 2]; 13] = [
    [0, 0],
    [-2, -1],
    [-1, -1],
    [0, -1],
    [1, -1],
    [-3, 0],
    [-2, 0],
    [-1, 0],
    [1, 0],
    [-2, 1],
    [-1, 1],
    [0, 1],
    [1, 1],
];

// All cell centers and their offsets fit in a 27 × 19 quart rectangle.
// Coordinates are retained in each slot so a collision only costs a sample.
#[derive(Debug)]
pub(super) struct Surfaces {
    slots: Vec<Option<[i32; 3]>>,
}

impl Surfaces {
    pub(super) fn new([cx, cz]: [i32; 2], sampler: &Sampler<'_>) -> (Self, i32) {
        let mut cache = Self {
            slots: vec![None; 27 * 19],
        };
        let mut max = i32::MIN;
        for x in (-16..=24).step_by(4) {
            for z in (-16..=24).step_by(4) {
                max = max.max(cache.sample(sampler, cx * 16 + x, cz * 16 + z));
            }
        }
        (cache, max)
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Surface values are bounded Y coordinates"
    )]
    fn sample(&mut self, sampler: &Sampler<'_>, x: i32, z: i32) -> i32 {
        let [qx, qz] = [x >> 2, z >> 2];
        let index = qx.rem_euclid(27) * 19 + qz.rem_euclid(19);
        let slot = self.slots.get_mut(index.cast_unsigned() as usize);
        if let Some([u, y, w]) = slot.as_deref().copied().flatten()
            && [qx, qz] == [u, w]
        {
            return y;
        }
        let value = sampler.aquifer(AquiferField::Surface, [qx * 4, 0, qz * 4]);
        let y = value.floor() as i32;
        if let Some(slot) = slot {
            *slot = Some([qx, y, qz]);
        }
        y
    }

    pub(super) fn fluid(&mut self, sampler: &Sampler<'_>, at: [i32; 3]) -> Fluid {
        let [x, y, z] = at;
        let global = Fluid::global(y);
        let mut lowest = i32::MAX;
        let mut wet = false;
        for [dx, dz] in SURFACE_OFFSETS {
            let surface = self.sample(sampler, x + dx * 16, z + dz * 16);
            let raised = surface + 8;
            let central = dx == 0 && dz == 0;
            if central && y - 12 > raised {
                return global;
            }
            let nearby = y + 12 > raised;
            if central || nearby {
                let above = Fluid::global(raised);
                if above.at(raised) != Substance::Air {
                    wet |= central;
                    if nearby {
                        return above;
                    }
                }
            }
            lowest = lowest.min(surface);
        }
        let level = choose_level(sampler, at, global, lowest, wet);
        let kind = if level <= -10 && level != DRY && global.kind != Substance::Lava {
            let coarse = [x.div_euclid(64), y.div_euclid(40), z.div_euclid(64)];
            if f64::from(sampler.aquifer(AquiferField::Lava, coarse)).abs() > 0.3 {
                Substance::Lava
            } else {
                global.kind
            }
        } else {
            global.kind
        };
        Fluid { level, kind }
    }
}

fn choose_level(sampler: &Sampler<'_>, at: [i32; 3], global: Fluid, lowest: i32, wet: bool) -> i32 {
    if sampler.aquifer(AquiferField::Exclusion, at) > 0.0 {
        return DRY;
    }
    let [x, y, z] = at;
    let proximity = if wet {
        1.0 - (f64::from(lowest + 8 - y) / 64.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let flooded = f64::from(sampler.aquifer(AquiferField::Floodedness, at)).clamp(-1.0, 1.0);
    let threshold = |near: f64, far: f64| near + ((proximity - 1.0) / -1.0) * (far - near);
    if flooded > threshold(-0.3, 0.8) {
        return global.level;
    }
    if flooded <= threshold(-0.8, 0.4) {
        return DRY;
    }

    let cell = [x.div_euclid(16), y.div_euclid(40), z.div_euclid(16)];
    let spread = sampler.aquifer(AquiferField::Spread, cell) * 10.0;
    lowest.min(cell[1] * 40 + 20 + quantize(spread))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "A small vertical noise offset rounded down to a multiple of three"
)]
fn quantize(spread: f32) -> i32 {
    (f64::from(spread) / 3.0).floor() as i32 * 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_fluid_uses_exclusive_levels() {
        for (y, expected) in [
            (-55, Substance::Lava),
            (-54, Substance::Water),
            (62, Substance::Water),
            (63, Substance::Air),
        ] {
            assert_eq!(Fluid::global(y).at(y), expected);
        }
    }

    #[test]
    fn spread_rounds_toward_negative_infinity() {
        for (value, expected) in [
            (-3.01, -6),
            (-3.0, -3),
            (-0.01, -3),
            (0.0, 0),
            (2.99, 0),
            (3.0, 3),
        ] {
            assert_eq!(quantize(value), expected);
        }
    }

    #[test]
    fn pressure_uses_a_barrier_only_near_the_interface() {
        let water = Fluid::global(0);
        let lava = Fluid::global(-55);
        let shallow = Fluid { level: 59, ..water };
        let no_noise = || f64::NAN;
        assert_eq!(
            water.pressure(water, 50, no_noise).to_bits(),
            0.0_f64.to_bits()
        );
        assert_eq!(
            water.pressure(lava, -55, no_noise).to_bits(),
            2.0_f64.to_bits()
        );
        // Well above both levels, the unscaled shape is -7.5 / 2.5.
        assert_eq!(
            water.pressure(shallow, 70, no_noise).to_bits(),
            (-6.0_f64).to_bits()
        );
        // At 61.5 the overlap is 1.5, hence a shape of one.
        assert_eq!(
            water.pressure(shallow, 61, || 0.25).to_bits(),
            2.5_f64.to_bits()
        );
        for y in -64..320 {
            let forward = water.pressure(shallow, y, || 0.25);
            let reverse = shallow.pressure(water, y, || 0.25);
            assert_eq!(forward.to_bits(), reverse.to_bits());
        }
    }
}

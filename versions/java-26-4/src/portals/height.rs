//! Terrain alignment for transformed portal templates.

use super::{Bounds, Error, Portals, Random, RandomSource, rule::Vertical, starts::base_heights};
use crate::aquifer::{Aquifer, Substance};

const LOWEST: i32 = -64 + 15;

impl Vertical {
    fn initial(self, random: &mut Random, top: i32, span: i32) -> Result<i32, Error> {
        let mut interval = |low, high| -> Result<i32, Error> {
            if low >= high {
                Ok(high)
            } else {
                Ok(low + random.next_int_bound(high - low + 1)?)
            }
        };
        match self {
            Self::Nether => Err(Error::Field("Overworld portal placement")),
            Self::Mountain => interval(70, top - span),
            Self::Underground => interval(LOWEST, top - span),
            Self::Buried => Ok(top - span + interval(2, 8)?),
            Self::Ocean | Self::Surface => Ok(top),
        }
    }

    fn supports(self, material: Substance) -> bool {
        match self {
            Self::Ocean => material == Substance::Solid,
            _ => material != Substance::Air,
        }
    }
}

impl Portals<'_> {
    pub(super) fn height(
        &self,
        random: &mut Random,
        placement: Vertical,
        bounds: Bounds,
    ) -> Result<i32, Error> {
        let Bounds { min, max } = bounds;
        let span = |axis: usize| max[axis] - min[axis] + 1;
        let center = |axis: usize| min[axis] + span(axis) / 2;
        let base = base_heights(self.seed, self.biomes, [center(0), center(2)])?;
        let top = if placement == Vertical::Ocean {
            base.floor
        } else {
            base.surface
        };
        let initial = placement.initial(random, top, span(1))?;
        if initial <= LOWEST {
            return Ok(initial);
        }

        // Query only the rows needed from each of the four independent
        // corner columns. The center height alone cannot detect overhangs.
        let sampler = self.biomes.router().volume_sampler();
        let mut columns = Vec::with_capacity(4);
        for z in [min[2], max[2]] {
            for x in [min[0], max[0]] {
                let aquifer = Aquifer::new(self.seed, [x >> 4, z >> 4], &sampler)?;
                columns.push((x, z, aquifer));
            }
        }
        supported_height(initial, |i, y| {
            let (x, z, aquifer) = &mut columns[i];
            let at = [*x, y, *z];
            let substance = aquifer.sample(at, sampler.density(at))?.0;
            Ok(placement.supports(substance))
        })
    }
}

fn supported_height(
    mut y: i32,
    mut supported: impl FnMut(usize, i32) -> Result<bool, Error>,
) -> Result<i32, Error> {
    while y > LOWEST {
        let mut count = 0;
        for i in 0..4 {
            if supported(i, y)? {
                count += 1;
                if count == 3 {
                    return Ok(y);
                }
            }
        }
        y -= 1;
    }
    Ok(y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portals::LegacyRandom;

    #[test]
    fn support_is_checked_at_one_level_and_stops_at_three_corners() {
        let mut calls = 0;
        let result = supported_height(80, |i, y| {
            calls += 1;
            Ok(matches!((i, y), (0 | 1, 80) | (2 | 3, 79) | (_, 78)))
        })
        .unwrap();
        assert_eq!(result, 78);
        assert_eq!(calls, 11);
        assert_eq!(supported_height(-47, |_, _| Ok(false)).unwrap(), LOWEST);
        assert_eq!(
            supported_height(-55, |_, _| panic!("below cutoff")).unwrap(),
            -55
        );
    }

    #[test]
    fn ocean_support_excludes_fluids() {
        for fluid in [Substance::Water, Substance::Lava] {
            assert!(!Vertical::Ocean.supports(fluid));
            assert!(Vertical::Surface.supports(fluid));
            assert!(Vertical::Underground.supports(fluid));
        }
        assert!(Vertical::Ocean.supports(Substance::Solid));
        assert!(!Vertical::Mountain.supports(Substance::Air));
    }

    #[test]
    fn short_intervals_take_upper_endpoint_without_a_draw() {
        let mut random = Random::new(LegacyRandom::new(42));
        assert_eq!(Vertical::Mountain.initial(&mut random, 80, 10).unwrap(), 70);
        assert_eq!(Vertical::Mountain.initial(&mut random, 60, 10).unwrap(), 50);
        assert_eq!(
            Vertical::Underground.initial(&mut random, -43, 10).unwrap(),
            -53
        );
        assert_eq!(random.next_long(), LegacyRandom::new(42).next_long());
    }
}

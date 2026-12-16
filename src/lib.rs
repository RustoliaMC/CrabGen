//! Square world selections shared by the CrabGen CLI and future GUI.

use std::ops::RangeInclusive;

const WORLD_LIMIT: i64 = 29_999_984;
const CHUNK_SIDE: i64 = 16;

#[derive(Debug, PartialEq, Eq)]
pub struct ChunkPlan {
    x: RangeInclusive<i32>,
    z: RangeInclusive<i32>,
}

impl ChunkPlan {
    /// Cover every chunk intersecting a square of `side` blocks.
    /// The lower edge is center - floor(side / 2), matching the vanilla pilot.
    pub fn square(side: u32, center_x: i32, center_z: i32) -> Result<Self, &'static str> {
        if side == 0 {
            return Err("Side length must be positive");
        }
        let side = i64::from(side);
        let axis = |center: i32| {
            let start = i64::from(center) - side / 2;
            let end = start + side;
            if start < -WORLD_LIMIT || end > WORLD_LIMIT {
                return Err("Square extends beyond the supported world bounds");
            }
            let first = start.div_euclid(CHUNK_SIDE) as i32;
            let last = (end - 1).div_euclid(CHUNK_SIDE) as i32;
            Ok(first..=last)
        };
        Ok(Self {
            x: axis(center_x)?,
            z: axis(center_z)?,
        })
    }

    pub fn x(&self) -> RangeInclusive<i32> {
        self.x.clone()
    }

    pub fn z(&self) -> RangeInclusive<i32> {
        self.z.clone()
    }

    pub fn chunk_count(&self) -> u64 {
        let width = |axis: &RangeInclusive<i32>| u64::from(axis.end().abs_diff(*axis.start())) + 1;
        width(&self.x) * width(&self.z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_vanilla_pilot() {
        let plan = ChunkPlan::square(512, 16384, 16384).unwrap();
        assert_eq!(plan.x, 1008..=1039);
        assert_eq!(plan.z, 1008..=1039);
        assert_eq!(plan.chunk_count(), 1024);
    }

    #[test]
    fn includes_partial_and_negative_chunks() {
        let plan = ChunkPlan::square(16, -1, 8).unwrap();
        assert_eq!(plan.x, -1..=0);
        assert_eq!(plan.z, 0..=0);
        assert_eq!(plan.chunk_count(), 2);
        assert_eq!(ChunkPlan::square(1, -1, 0).unwrap().x, -1..=-1);
        assert_eq!(
            ChunkPlan::square(10000, 0, 0).unwrap().chunk_count(),
            391876
        );
    }

    #[test]
    fn rejects_invalid_squares_without_overflow() {
        assert!(ChunkPlan::square(0, 0, 0).is_err());
        assert!(ChunkPlan::square(u32::MAX, i32::MIN, 0).is_err());
        assert!(ChunkPlan::square(1, 0, 29_999_984).is_err());
    }
}

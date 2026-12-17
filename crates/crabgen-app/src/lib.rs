//! Offline planning, generation and inspection shared by `CrabGen` interfaces.

pub mod action;
pub mod benchmark;
pub mod command;
pub mod create;
pub mod decorated;
pub mod expand;
pub mod palette;
pub mod profile;
pub mod save;
pub mod seed;
pub mod selection;
pub mod traversal;

use std::{fmt, ops::RangeInclusive};

#[cfg(test)]
fn test_runs() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/runs")
}

const WORLD_LIMIT: i64 = 29_999_984;
const CHUNK_SIDE: i64 = 16;

/// Why a square cannot be generated within the supported world bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// The requested side length was zero.
    Empty,
    /// At least one requested block lies outside the supported world.
    OutOfBounds,
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "Side length must be positive",
            Self::OutOfBounds => "Square extends beyond the supported world bounds",
        })
    }
}

impl std::error::Error for PlanError {}

/// Validated target chunks with inclusive bounds in one dimension.
/// For shaped selections the bounds may include excluded chunks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkPlan {
    x: RangeInclusive<i32>,
    z: RangeInclusive<i32>,
    mask: Option<selection::Selection>,
}

impl From<selection::Selection> for ChunkPlan {
    fn from(area: selection::Selection) -> Self {
        let mask = match area.shape() {
            selection::Shape::Square | selection::Shape::Rectangle => None,
            _ => Some(area),
        };
        Self {
            x: area.x(),
            z: area.z(),
            mask,
        }
    }
}

impl ChunkPlan {
    /// Whether the chunk belongs to this plan, excluding support work.
    #[must_use]
    pub fn contains(&self, position: crabgen_anvil::ChunkPos) -> bool {
        self.x.contains(&position.x)
            && self.z.contains(&position.z)
            && self.mask.is_none_or(|area| area.contains(position))
    }

    /// Cover every chunk intersecting a square of `side` blocks.
    /// The lower edge is center - floor(side / 2), matching the vanilla pilot.
    ///
    /// # Errors
    ///
    /// Returns [`PlanError::Empty`] for a zero side or [`PlanError::OutOfBounds`]
    /// if either axis extends outside `[-29_999_984, 29_999_984)` blocks.
    ///
    /// # Examples
    ///
    /// ```
    /// use crabgen_app::ChunkPlan;
    ///
    /// let plan = ChunkPlan::square(512, 16_384, 16_384)?;
    /// assert_eq!(plan.chunk_count(), 1_024);
    /// # Ok::<(), crabgen_app::PlanError>(())
    /// ```
    pub fn square(side: u32, center_x: i32, center_z: i32) -> Result<Self, PlanError> {
        if side == 0 {
            return Err(PlanError::Empty);
        }
        let side = i64::from(side);
        let axis = |center: i32| {
            let start = i64::from(center) - side / 2;
            let end = start + side;
            if start < -WORLD_LIMIT || end > WORLD_LIMIT {
                return Err(PlanError::OutOfBounds);
            }
            let chunk = |block: i64| {
                i32::try_from(block.div_euclid(CHUNK_SIDE)).map_err(|_| PlanError::OutOfBounds)
            };
            Ok(chunk(start)?..=chunk(end - 1)?)
        };
        Ok(Self {
            x: axis(center_x)?,
            z: axis(center_z)?,
            mask: None,
        })
    }

    /// West to east, including partially covered chunks.
    #[must_use]
    pub fn x(&self) -> RangeInclusive<i32> {
        self.x.clone()
    }

    /// North to south, including partially covered chunks.
    #[must_use]
    pub fn z(&self) -> RangeInclusive<i32> {
        self.z.clone()
    }

    /// Count requested chunks, excluding extra neighbors needed during generation.
    #[must_use]
    pub fn chunk_count(&self) -> u64 {
        if let Some(area) = self.mask {
            return area.chunk_count();
        }
        let width = |axis: &RangeInclusive<i32>| u64::from(axis.end().abs_diff(*axis.start())) + 1;
        width(&self.x) * width(&self.z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_vanilla_pilot() {
        let plan = ChunkPlan::square(512, 16_384, 16_384).unwrap();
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
            ChunkPlan::square(10_000, 0, 0).unwrap().chunk_count(),
            391_876
        );
    }

    #[test]
    fn rejects_invalid_squares_without_overflow() {
        assert_eq!(ChunkPlan::square(0, 0, 0), Err(PlanError::Empty));
        assert_eq!(
            ChunkPlan::square(u32::MAX, i32::MIN, 0),
            Err(PlanError::OutOfBounds)
        );
        assert_eq!(
            ChunkPlan::square(1, 0, 29_999_984),
            Err(PlanError::OutOfBounds)
        );
    }
}

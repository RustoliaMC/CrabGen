//! Coordinate transforms used by `StructureTemplate`.

use super::Error;

/// Mirror in local space, before rotating around the pivot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mirror {
    /// No reflection.
    #[default]
    None,
    /// Reflect north and south across the local X axis.
    LeftRight,
    /// Reflect east and west across the local Z axis.
    FrontBack,
}

/// Horizontal rotation viewed from above.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rotation {
    /// Keep the original orientation.
    #[default]
    None,
    /// Turn north to east.
    Clockwise90,
    /// Turn north to south.
    Clockwise180,
    /// Turn north to west.
    Counterclockwise90,
}

impl Rotation {
    pub(super) fn turns(self) -> usize {
        match self {
            Self::None => 0,
            Self::Clockwise90 => 1,
            Self::Clockwise180 => 2,
            Self::Counterclockwise90 => 3,
        }
    }
}

/// Inclusive, axis-aligned box in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    /// Lowest X, Y and Z.
    pub min: [i32; 3],
    /// Highest X, Y and Z.
    pub max: [i32; 3],
}

/// Mirror, rotate and finally translate a template. All coordinates are
/// X, Y, Z triples. The default is the identity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Transform {
    /// Absolute translation applied last.
    pub origin: [i32; 3],
    /// Local rotation center. Its Y component has no effect.
    pub pivot: [i32; 3],
    /// Local mirror operation.
    pub mirror: Mirror,
    /// Horizontal turn following the mirror.
    pub rotation: Rotation,
}

impl Transform {
    /// Transform an integer block coordinate or entity anchor.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Overflow`] for an unrepresentable result.
    pub fn block(self, position: [i32; 3]) -> Result<[i32; 3], Error> {
        let [mut x, y, mut z] = position.map(i64::from);
        match self.mirror {
            Mirror::None => {}
            Mirror::LeftRight => z = -z,
            Mirror::FrontBack => x = -x,
        }
        let [px, _, pz] = self.pivot.map(i64::from);
        let (x, z) = match self.rotation {
            Rotation::None => (x, z),
            Rotation::Clockwise90 => (px + pz - z, pz - px + x),
            Rotation::Clockwise180 => (2 * px - x, 2 * pz - z),
            Rotation::Counterclockwise90 => (px - pz + z, px + pz - x),
        };
        let [ox, oy, oz] = self.origin.map(i64::from);
        let narrow = |v| i32::try_from(v).map_err(|_| Error::Overflow);
        Ok([narrow(ox + x)?, narrow(oy + y)?, narrow(oz + z)?])
    }

    /// Transform a precise entity position. Reflections and rotations are
    /// about block centers, so reflecting a coordinate uses `1 - x`.
    ///
    /// # Errors
    ///
    /// Rejects nonfinite input coordinates.
    pub fn point(self, position: [f64; 3]) -> Result<[f64; 3], Error> {
        if !position.into_iter().all(f64::is_finite) {
            return Err(Error::Field("pos"));
        }
        let [mut x, y, mut z] = position;
        match self.mirror {
            Mirror::None => {}
            Mirror::LeftRight => z = 1.0 - z,
            Mirror::FrontBack => x = 1.0 - x,
        }
        let [px, _, pz] = self.pivot.map(f64::from);
        let (x, z) = match self.rotation {
            Rotation::None => (x, z),
            Rotation::Clockwise90 => (px + pz + 1.0 - z, pz - px + x),
            Rotation::Clockwise180 => (2.0 * px + 1.0 - x, 2.0 * pz + 1.0 - z),
            Rotation::Counterclockwise90 => (px - pz + z, px + pz + 1.0 - x),
        };
        let [ox, oy, oz] = self.origin.map(f64::from);
        Ok([ox + x, oy + y, oz + z])
    }

    /// Inclusive bounds of a transformed volume. Quarter turns and axis
    /// reflections preserve opposite corners of the axis-aligned box.
    ///
    /// # Errors
    ///
    /// Rejects nonpositive dimensions and unrepresentable block positions.
    pub fn bounds(self, size: [i32; 3]) -> Result<Bounds, Error> {
        if size.into_iter().any(|n| n <= 0) {
            return Err(Error::Field("size"));
        }
        let first = self.block([0; 3])?;
        let last = self.block(size.map(|n| n - 1))?;
        Ok(Bounds {
            min: std::array::from_fn(|i| first[i].min(last[i])),
            max: std::array::from_fn(|i| first[i].max(last[i])),
        })
    }
}

//! Absolute boxes for rooms and crossings, local coordinates for tunnels.

use super::{Bounds, Compound, Error, Pos, Tag};

#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub area: Bounds,
    pub direction: usize,
}

pub(super) fn bounds(value: &Tag) -> Result<Bounds, Error> {
    let Tag::IntArray(bb) = value else {
        return Err(Error::Field("BB"));
    };
    let &[x, y, z, x1, y1, z1] = bb.as_slice() else {
        return Err(Error::Field("BB"));
    };
    let area = Bounds {
        min: [x, y, z],
        max: [x1, y1, z1],
    };
    if (0..3).any(|i| {
        area.min[i] > area.max[i]
            || area.min[i].abs_diff(area.max[i]) > 64
            || area.min[i] < -31_000_000
            || area.max[i] > 31_000_000
    }) {
        return Err(Error::Field("BB"));
    }
    Ok(area)
}

impl Frame {
    pub(super) fn parse(tag: &Compound) -> Result<Self, Error> {
        let area = bounds(tag.get("BB").ok_or(Error::Field("BB"))?)?;
        let direction = match tag.get("O").and_then(Tag::as_int) {
            Some(-1) => 4,
            Some(0) => 0,
            Some(1) => 1,
            Some(2) => 2,
            Some(3) => 3,
            _ => return Err(Error::Field("O")),
        };
        Ok(Self { area, direction })
    }

    pub(super) fn intersects(self, other: Bounds) -> bool {
        (0..3).all(|i| self.area.min[i] <= other.max[i] && self.area.max[i] >= other.min[i])
    }

    pub(super) fn world(self, [x, y, z]: Pos) -> Pos {
        let Bounds { min, max } = self.area;
        match self.direction {
            0 => [min[0] + x, min[1] + y, min[2] + z],
            1 => [max[0] - z, min[1] + y, min[2] + x],
            2 => [min[0] + x, min[1] + y, max[2] - z],
            3 => [min[0] + z, min[1] + y, min[2] + x],
            _ => [x, y, z],
        }
    }
}

//! Local structure piece coordinates, clip checks and post-processing marks.

use super::{
    BlockRegistry, Bounds, Compound, Effect, Error, HeightSource, OreWorld, Pos, Stage, StateId,
    Tag,
};
use crate::{
    heightmaps,
    templates::{Mirror, Rotation, Transform},
};

/// Piece direction indices in order south, west, north, east.
pub(super) fn oriented(blocks: &BlockRegistry, id: StateId) -> Result<[StateId; 4], Error> {
    let transform = |mirror, rotation| {
        Transform {
            mirror,
            rotation,
            ..Transform::default()
        }
        .state(blocks, id)
    };
    Ok([
        transform(Mirror::LeftRight, Rotation::None)?,
        transform(Mirror::LeftRight, Rotation::Clockwise90)?,
        id,
        transform(Mirror::None, Rotation::Clockwise90)?,
    ])
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Frame {
    pub bounds: Bounds,
    pub face: usize,
}

impl Frame {
    pub(super) fn parse(bounds: Bounds, piece: &Compound) -> Result<Self, Error> {
        let direction = piece
            .get("O")
            .and_then(Tag::as_int)
            .ok_or(Error::Field("O"))?;
        let face = match direction {
            -1 | 0 => 0,
            1 => 1,
            2 => 2,
            3 => 3,
            _ => return Err(Error::Field("O")),
        };
        if (0..3).any(|i| bounds.max[i] - bounds.min[i] > 20) {
            return Err(Error::Field("piece dimensions"));
        }
        Ok(Self { bounds, face })
    }

    pub(super) fn at(self, [x, y, z]: Pos) -> Pos {
        let Bounds { min, max } = self.bounds;
        let y = min[1] + y;
        match self.face {
            0 => [min[0] + x, y, min[2] + z],
            1 => [max[0] - z, y, min[2] + x],
            2 => [min[0] + x, y, max[2] - z],
            _ => [min[0] + z, y, min[2] + x],
        }
    }
}

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Stage<'_, W, F> {
    pub(super) fn average(&mut self, piece: &mut Compound) -> Result<bool, Error> {
        let height = piece
            .get("HPos")
            .and_then(Tag::as_int)
            .ok_or(Error::Field("HPos"))?;
        if height >= 0 {
            return Ok(true);
        }
        let Bounds { min, max } = self.frame.bounds;
        let mut sum = 0;
        let mut n = 0;
        for z in min[2]..=max[2] {
            for x in min[0]..=max[0] {
                if self.inside([x, 64, z]) {
                    sum += self.height(
                        HeightSource::Live(heightmaps::Kind::MotionBlockingNoLeaves),
                        [x, z],
                    )?;
                    n += 1;
                }
            }
        }
        if n == 0 {
            return Ok(false);
        }
        self.move_ground(piece, sum / n, 0);
        Ok(true)
    }

    pub(super) fn move_ground(&mut self, piece: &mut Compound, height: i32, offset: i32) {
        let bounds = &mut self.frame.bounds;
        let dy = height + offset - bounds.min[1];
        bounds.min[1] += dy;
        bounds.max[1] += dy;
        piece.insert("HPos".into(), Tag::Int(height));
        piece.insert(
            "BB".into(),
            Tag::IntArray([bounds.min, bounds.max].concat()),
        );
    }

    pub(super) fn flagged_chest(
        &mut self,
        piece: &mut Compound,
        key: &'static str,
        local: Pos,
        table: &'static str,
    ) -> Result<(), Error> {
        match piece.get(key) {
            Some(Tag::Byte(0)) if self.chest(self.frame.at(local), table)? => {
                piece.insert(key.into(), Tag::Byte(1));
            }
            Some(Tag::Byte(0 | 1)) => (),
            _ => return Err(Error::Field(key)),
        }
        Ok(())
    }

    pub(super) fn put(&mut self, local: Pos, state: StateId) -> Result<(), Error> {
        let at = self.frame.at(local);
        if self.inside(at) {
            self.world.set_block(at, state)?;
            if state == self.table.hut.fence {
                (self.sink)(self.world, Effect::Mark(at))?;
            }
        }
        Ok(())
    }

    pub(super) fn fill(&mut self, min: Pos, max: Pos, state: StateId) -> Result<(), Error> {
        for y in min[1]..=max[1] {
            for x in min[0]..=max[0] {
                for z in min[2]..=max[2] {
                    self.put([x, y, z], state)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn column(&mut self, local: Pos, state: StateId) -> Result<(), Error> {
        let mut at = self.frame.at(local);
        if self.inside(at) {
            while at[1] > -63 && self.read(at)?.1.replaceable {
                self.world.set_block(at, state)?;
                at[1] -= 1;
            }
        }
        Ok(())
    }
}

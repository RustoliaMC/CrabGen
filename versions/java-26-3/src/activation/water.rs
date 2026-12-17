//! One horizontal opening, a level floor and no second contributor.
//! Wider flow and vertical drops stay pending.

use super::{Change, DOWN, Error, Kind, Pass, Pos, SHAPES, StateId, Trace, UP, add};
use crabgen_data::blocks::BlockRegistry;

#[derive(Clone, Copy, Debug)]
pub(super) struct Palette {
    pub(super) walls: [StateId; 2],
    pub(super) flowing: StateId,
}

impl Palette {
    pub(super) fn load(blocks: &BlockRegistry) -> Result<Self, Error> {
        let wall = |name| blocks.default_state(name).ok_or(Error::Registry);
        Ok(Self {
            walls: [wall("minecraft:stone")?, wall("minecraft:deepslate")?],
            flowing: blocks
                .state_id("minecraft:water", [("level", "1")])
                .map_err(|_| Error::Registry)?,
        })
    }
}

fn interior([x, y, z]: Pos) -> bool {
    (1..15).contains(&(x & 15)) && (1..15).contains(&(z & 15)) && (-63..319).contains(&y)
}

impl<R, P, T> Pass<'_, R, P, T>
where
    R: FnMut(Pos) -> Option<StateId>,
    P: FnMut(Kind, Pos) -> bool,
    T: Trace,
{
    fn original(&mut self, at: Pos) -> Result<StateId, Error> {
        if self
            .overlay
            .as_ref()
            .is_some_and(|o| o.written.contains(&at) || o.replacements.contains_key(&at))
        {
            return Err(Error::Deferred(at));
        }
        self.trace.read(at);
        self.lookup(at).map(|(id, _)| id)
    }

    // With two full floors and three closed horizontal faces at the target
    // the sole opening has no downhill path. Only the rear neighbor of the
    // marked water is another source. The new fluid drops one level.
    fn check_opening(
        &mut self,
        source: Pos,
        still: StateId,
        direction: Pos,
        palette: Palette,
    ) -> Result<[StateId; 6], Error> {
        let target = add(source, direction);
        let rear = add(source, direction.map(|v| -v));
        let wall = self.original(add(source, DOWN))?;
        if !palette.walls.contains(&wall) {
            return Err(Error::Deferred(source));
        }
        let mut neighbors = [wall; 6];
        for center in [source, target] {
            for (index, face) in SHAPES.into_iter().enumerate() {
                let at = add(center, face);
                let expected = if face == UP || at == target {
                    self.rules.air
                } else if at == source || at == rear {
                    still
                } else {
                    wall
                };
                let id = self.original(at)?;
                if id != expected {
                    return Err(Error::Deferred(source));
                }
                if center == target {
                    neighbors[index] = id;
                }
            }
        }
        Ok(neighbors)
    }

    pub(super) fn spread_one(
        &mut self,
        source: Pos,
        still: StateId,
        direction: Pos,
        row: &[u16],
    ) -> Result<(), Error> {
        let target = add(source, direction);
        let [x, y, z] = target;
        let offset = u16::try_from((x & 15) | ((y & 15) << 4) | ((z & 15) << 8))
            .map_err(|_| Error::Deferred(source))?;
        if self.overlay.is_none() || !interior(source) || !interior(target) || row.contains(&offset)
        {
            return Err(Error::Deferred(source));
        }
        let palette = self.rules.water.ok_or(Error::Deferred(source))?;
        let neighbors = self.check_opening(source, still, direction, palette)?;
        let change = Change {
            position: target,
            before: self.rules.air,
            after: palette.flowing,
        };
        let overlay = self.overlay.as_mut().ok_or(Error::Deferred(source))?;
        overlay.replacements.insert(target, change.after);
        overlay.changes.push(change);
        self.trace.change(change);

        // Placement and the direct neighbor notification precede shape
        // callbacks. The return face makes a duplicate request at the source.
        self.schedule(Kind::FlowingWater, target);
        self.schedule(Kind::Water, source);
        for (index, face) in SHAPES.into_iter().enumerate() {
            let at = add(target, face);
            self.trace.callback(at, neighbors[index], index ^ 1);
            if at == source {
                self.schedule(Kind::Water, source);
            }
        }
        // A solid non-magma floor and air above leave the marked source
        // unchanged during its subsequent bubble-column check.
        self.trace.write(source, still);
        Ok(())
    }
}

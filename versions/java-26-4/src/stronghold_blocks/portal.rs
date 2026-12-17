//! Portal rooms always build their full shell, even in air.

use super::{Effect, Error, Key, OreWorld, Piece, Pos, Progress, StateId};
use crabgen_worldgen::random::RandomSource;

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Piece<'_, W, F> {
    pub(super) fn portal(
        &mut self,
        placed: bool,
        progress: &mut Progress,
        key: Key,
    ) -> Result<(), Error> {
        let p = self.palette;
        self.bricks([0; 3], self.frame.limit(), false)?;
        self.door("GRATES", [4, 1, 0])?;
        for x in [1, 9] {
            self.bricks([x, 6, 1], [x, 6, 14], false)?;
        }
        self.bricks([2, 6, 1], [8, 6, 2], false)?;
        self.bricks([2, 6, 14], [8, 6, 14], false)?;
        for x in [1, 8] {
            self.bricks([x, 1, 1], [x + 1, 1, 4], false)?;
        }
        for x in [1, 9] {
            self.fill([x, 1, 1], [x, 1, 3], p.lava)?;
        }
        self.bricks([3, 1, 8], [7, 1, 12], false)?;
        self.fill([4, 1, 9], [6, 1, 11], p.lava)?;
        for z in (3..14).step_by(2) {
            for x in [0, 10] {
                self.fill([x, 3, z], [x, 4, z], p.bars_ns)?;
            }
        }
        for x in (2..9).step_by(2) {
            self.fill([x, 3, 15], [x, 4, 15], p.bars_ew)?;
        }
        for y in 1..=3 {
            self.bricks([4, y, 4 + y], [6, y, 7], false)?;
        }
        for x in 4..=6 {
            for y in 1..=3 {
                self.put([x, y, 3 + y], p.brick_stairs)?;
            }
        }
        let eyes = std::array::from_fn(|_| self.random.next_float() > 0.9);
        portal_frame(eyes, p.frame, p.portal, |at, id| self.put(at, id))?;
        let at = self.frame.world([5, 3, 6]);
        if !placed && self.inside(at) && progress.visited.insert(key) {
            self.world.set_block(at, p.spawner)?;
            (self.sink)(self.world, Effect::SilverfishSpawner(at))?;
        }
        Ok(())
    }
}

fn portal_frame(
    eyes: [bool; 12],
    frame: [[StateId; 2]; 4],
    portal: StateId,
    mut put: impl FnMut(Pos, StateId) -> Result<(), Error>,
) -> Result<(), Error> {
    let sides = [(4, 8, 1, 0), (4, 12, 1, 0), (3, 9, 0, 1), (7, 9, 0, 1)];
    let (rows, _) = eyes.as_chunks::<3>();
    for (((x, z, dx, dz), frames), row) in sides.into_iter().zip(frame).zip(rows) {
        for (i, &eye) in (0..3).zip(row) {
            put([x + i * dx, 3, z + i * dz], frames[usize::from(eye)])?;
        }
    }
    if eyes.into_iter().all(|eye| eye) {
        for z in 9..=11 {
            for x in 4..=6 {
                put([x, 3, z], portal)?;
            }
        }
    }
    Ok(())
}

#[test]
fn every_eye_is_required_for_the_nine_portal_blocks() {
    let frame = [[StateId::new(0), StateId::new(1)]; 4];
    let portal = StateId::new(2);
    let surface = |eyes| {
        let mut blocks = Vec::new();
        portal_frame(eyes, frame, portal, |at, id| {
            if id == portal {
                blocks.push(at);
            }
            Ok(())
        })
        .unwrap();
        blocks
    };
    for missing in 0..12 {
        let mut eyes = [true; 12];
        eyes[missing] = false;
        assert_eq!(surface(eyes), [] as [Pos; 0]);
    }
    assert_eq!(
        surface([true; 12]),
        [
            [4, 3, 9],
            [5, 3, 9],
            [6, 3, 9],
            [4, 3, 10],
            [5, 3, 10],
            [6, 3, 10],
            [4, 3, 11],
            [5, 3, 11],
            [6, 3, 11]
        ]
    );
}

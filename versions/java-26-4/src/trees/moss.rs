//! Exposed faces can change existing moss carpet beside the new tree.
//! The base acquires supported sides. The upper half can only lose them.

use super::{Attempt, BlockRegistry, Error, Pos, StateId, TreeWorld, trunk::SIDES, up};
use crate::feature_values::replace;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Faces {
    bottom: bool,
    sides: [u8; 4],
}

#[derive(Debug)]
pub(super) struct MossEdges {
    pub(super) carpet: StateId,
    pub(super) hanging: StateId,
    tips: [StateId; 2],
    states: BTreeMap<Faces, StateId>,
    faces: BTreeMap<StateId, Faces>,
}

impl MossEdges {
    pub(super) fn resolve(blocks: &BlockRegistry) -> Result<Self, Error> {
        let carpet = blocks
            .default_state("pale_moss_carpet")
            .ok_or(Error::Field("moss carpet"))?;
        let hanging = blocks
            .default_state("pale_hanging_moss")
            .ok_or(Error::Field("hanging moss"))?;
        let mut states = BTreeMap::new();
        let mut faces = BTreeMap::new();
        for n in (0..=u16::MAX).take(blocks.state_count()) {
            let id = StateId::new(n);
            let state = blocks.state(id).ok_or(Error::Field("moss carpet state"))?;
            if state.name() != "minecraft:pale_moss_carpet" {
                continue;
            }
            let has = |key, value| state.properties().any(|p| p == (key, value));
            let sides = ["north", "east", "south", "west"].map(|key| {
                if has(key, "tall") {
                    2
                } else {
                    u8::from(has(key, "low"))
                }
            });
            let spec = Faces {
                bottom: has("bottom", "true"),
                sides,
            };
            states.insert(spec, id);
            faces.insert(id, spec);
        }
        Ok(Self {
            carpet,
            hanging,
            states,
            faces,
            tips: [
                replace(blocks, hanging, "tip", "false")?,
                replace(blocks, hanging, "tip", "true")?,
            ],
        })
    }
}

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn moss_edge(&mut self, at: Pos, hanger: bool) -> Result<(), Error> {
        let old = self.world.block(at).ok_or(Error::Read(at))?;
        let below = up(at, -1);
        let edges = &self.rules.moss;
        let next = if hanger {
            let above = self.read(up(at, 1))?;
            if above.attachment & 1 == 0 && above.info.default != edges.hanging {
                self.world.schedule_block_tick(at, edges.hanging, 1)?;
            }
            edges.tips[usize::from(self.read(below)?.info.default != edges.hanging)]
        } else {
            self.carpet_state(at, old)?
        };
        if next != old {
            self.world.set_tree_block(at, next, 2)?;
        }
        Ok(())
    }

    fn carpet_state(&self, at @ [x, y, z]: Pos, old: StateId) -> Result<StateId, Error> {
        let edges = &self.rules.moss;
        let mut spec = *edges
            .faces
            .get(&old)
            .ok_or(Error::Field("carpet properties"))?;
        let carpet = |p| -> Result<Option<&Faces>, Error> {
            Ok(edges.faces.get(&self.world.block(p).ok_or(Error::Read(p))?))
        };
        let below = up(at, -1);
        let base = carpet(below)?.filter(|s| s.bottom);
        if (spec.bottom && self.read(below)?.air()) || (!spec.bottom && base.is_none()) {
            return Ok(self.rules.air);
        }
        let top = carpet(up(at, 1))?.filter(|s| !s.bottom);
        for (i, [dx, dz]) in SIDES.into_iter().enumerate() {
            let support = self.read([x + dx, y, z + dz])?.attachment & [8, 16, 4, 32][i] != 0;
            let face = &mut spec.sides[i];
            if !support {
                *face = 0;
            } else if spec.bottom || *face == 1 {
                *face = if !spec.bottom && base.is_some_and(|s| s.sides[i] == 0) {
                    0
                } else if top.is_some_and(|s| s.sides[i] != 0) {
                    2
                } else {
                    1
                };
            }
        }
        if !spec.bottom && spec.sides == [0; 4] {
            return Ok(self.rules.air);
        }
        edges
            .states
            .get(&spec)
            .copied()
            .ok_or(Error::Field("carpet shape"))
    }
}

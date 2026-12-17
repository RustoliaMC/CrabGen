//! Ordered postprocessing for fresh normal Overworld chunks.
//!
//! This planner handles confined fluids and a verified subset of shape changes.
//! It never mutates its input. The owner either applies the entire plan once
//! to the same revision or retains the original marks for later processing.
//! [`Rules::transition`] handles one column. [`Rules::transition_window`]
//! can route bubble callbacks across a bounded set of fresh columns.

mod blocks;
mod bubbles;
mod lichen;
mod mushrooms;
mod water;
mod window;
pub use bubbles::{Change, Transition};
pub use window::Column;
#[cfg(test)]
mod tests;

use blocks::Cell;
use crabgen_data::blocks::StateId;
use std::collections::{BTreeMap, BTreeSet};

type Pos = [i32; 3];
const DOWN: Pos = [0, -1, 0];
const UP: Pos = [0, 1, 0];
const WEST: Pos = [-1, 0, 0];
const EAST: Pos = [1, 0, 0];
const NORTH: Pos = [0, 0, -1];
const SOUTH: Pos = [0, 0, 1];
const SHAPES: [Pos; 6] = [WEST, EAST, NORTH, SOUTH, DOWN, UP];
const SPREAD: [Pos; 5] = [DOWN, NORTH, EAST, SOUTH, WEST];

/// A target type in the corresponding vanilla tick queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A scheduled gravel block tick.
    Gravel,
    /// A scheduled sand block tick.
    Sand,
    /// A bubble column update after a repeated visit.
    BubbleColumn,
    /// A scheduled source water fluid tick.
    Water,
    /// A flowing water request has a separate key in the saved fluid queue.
    FlowingWater,
}

impl Kind {
    /// Name of the tick's block or fluid in the saved queue.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Gravel => "minecraft:gravel",
            Self::Sand => "minecraft:sand",
            Self::BubbleColumn => "minecraft:bubble_column",
            Self::Water => "minecraft:water",
            Self::FlowingWater => "minecraft:flowing_water",
        }
    }

    /// Delay in game ticks in the normal Overworld.
    #[must_use]
    pub const fn delay(self) -> i32 {
        match self {
            Self::Gravel | Self::Sand => 2,
            Self::Water | Self::FlowingWater | Self::BubbleColumn => 5,
        }
    }
}

/// An accepted normal-priority request. Retain the first request for a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tick {
    /// Queue and registry key.
    pub kind: Kind,
    /// Absolute block X, Y and Z.
    pub position: Pos,
    /// Relative sub-tick order among all attempts, including rejected ones.
    pub order: u32,
}

/// Complete result for one activation. Preserve existing ticks before these
/// additions. Clear the supplied marks only in the same successful commit.
#[derive(Debug, Default, PartialEq, Eq)]
#[must_use]
pub struct Plan {
    /// New requests in order, already deduplicated against both queues.
    pub ticks: Vec<Tick>,
    /// Number of calls to schedule a tick, including duplicates.
    pub attempts: u32,
}

/// A failed plan has no effects, including on earlier successful entries.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    /// Not a verified Java 26.3 registry.
    #[error("expected the verified Java 26.3 block registry")]
    Registry,
    /// A query cannot be represented within the supported Overworld.
    #[error("invalid postprocessing chunk {0:?}")]
    Chunk([i32; 2]),
    /// The window is empty, exceeds 3 × 3, or repeats a chunk.
    #[error("invalid postprocessing window")]
    Window,
    /// A callback requires this additional column in the same transaction.
    #[error("missing postprocessing destination {0:?}")]
    Destination([i32; 2]),
    /// Packed offsets use exactly 12 bits.
    #[error("invalid section-local postprocessing offset {0}")]
    Offset(u16),
    /// The host input exceeds the bounded postprocessing list size.
    #[error("too many postprocessing entries")]
    Count,
    /// A sampled raw light level is outside the inclusive range 0 through 15.
    #[error("invalid raw light {value} at {position:?}, expected 0 through 15")]
    Brightness {
        /// Absolute block coordinates where light was sampled.
        position: Pos,
        /// The invalid level returned by the host.
        value: u8,
    },
    /// A required neighbor or mapped state is absent.
    #[error("missing activation input at {0:?}")]
    Missing(Pos),
    /// Retain all work until the owner can resolve this transition.
    #[error("unsupported postprocessing transition at {0:?}")]
    Deferred(Pos),
}

/// Read-only lookup bound to the world registry. Share across workers.
#[derive(Debug)]
pub struct Rules {
    states: Vec<Cell>,
    dragging: StateId,
    air: StateId,
    supports: Vec<mushrooms::Support>,
    dry_lichen: [Option<StateId>; 64],
    polished_tuff: Option<StateId>,
    water: Option<water::Palette>,
}

// A trace sink used by the independent stock replay. Production uses ().
trait Trace {
    fn mark(&mut self, _at: Pos) {}
    fn read(&mut self, _at: Pos) {}
    fn write(&mut self, _at: Pos, _state: StateId) {}
    fn callback(&mut self, _at: Pos, _state: StateId, _face: usize) {}
    fn change(&mut self, _change: Change) {}
    fn schedule(&mut self, _tick: Tick, _accepted: bool) {}
}

impl Trace for () {}

#[derive(Default)]
struct Overlay<'a> {
    destinations: Vec<[i32; 2]>,
    written: BTreeSet<Pos>,
    replacements: BTreeMap<Pos, StateId>,
    changes: Vec<Change>,
    raw_light: Option<&'a mut dyn FnMut(Pos) -> Option<u8>>,
}

struct Pass<'a, R, P, T> {
    rules: &'a Rules,
    read: R,
    pending: P,
    trace: &'a mut T,
    seen: BTreeSet<(Kind, Pos)>,
    plan: Plan,
    overlay: Option<Overlay<'a>>,
}

impl Rules {
    /// Evaluate the section lists in ascending section and insertion order.
    /// Sections span −4 through 19. `read` supplies immutable absolute block
    /// states from the center and its one-block border, in this registry.
    /// `pending` checks type and position in the saved or queued ticks.
    /// Callbacks must be observational. No writes or ticks run here.
    ///
    /// # Errors
    /// Rejects invalid inputs or an incomplete neighborhood. Returns
    /// [`Error::Deferred`] if any mark needs unsupported callbacks or
    /// block changes. Discard the whole attempt in either case.
    pub fn plan(
        &self,
        chunk: [i32; 2],
        marks: &[Vec<u16>; 24],
        read: impl FnMut(Pos) -> Option<StateId>,
        pending: impl FnMut(Kind, Pos) -> bool,
    ) -> Result<Plan, Error> {
        self.evaluate(chunk, marks, read, pending, &mut (), None)
            .map(|transition| transition.queues)
    }

    fn evaluate<'a>(
        &'a self,
        chunk: [i32; 2],
        marks: &[Vec<u16>; 24],
        read: impl FnMut(Pos) -> Option<StateId>,
        pending: impl FnMut(Kind, Pos) -> bool,
        trace: &'a mut impl Trace,
        overlay: Option<Overlay<'a>>,
    ) -> Result<Transition, Error> {
        self.evaluate_columns(&[Column { chunk, marks }], read, pending, trace, overlay)
    }

    fn evaluate_columns<'a>(
        &'a self,
        columns: &[Column<'_>],
        read: impl FnMut(Pos) -> Option<StateId>,
        pending: impl FnMut(Kind, Pos) -> bool,
        trace: &'a mut impl Trace,
        overlay: Option<Overlay<'a>>,
    ) -> Result<Transition, Error> {
        let mut pass = Pass {
            rules: self,
            read,
            pending,
            trace,
            seen: BTreeSet::new(),
            plan: Plan::default(),
            overlay,
        };
        for &Column { chunk, marks } in columns {
            pass.column(chunk, marks)?;
        }
        Ok(Transition {
            queues: pass.plan,
            changes: pass.overlay.map_or_else(Vec::new, |b| b.changes),
        })
    }
}

impl<R, P, T> Pass<'_, R, P, T>
where
    R: FnMut(Pos) -> Option<StateId>,
    P: FnMut(Kind, Pos) -> bool,
    T: Trace,
{
    fn column(&mut self, chunk: [i32; 2], marks: &[Vec<u16>; 24]) -> Result<(), Error> {
        if !chunk.iter().all(|c| (-1_875_000..1_875_000).contains(c)) {
            return Err(Error::Chunk(chunk));
        }
        let mut left = 24_usize * 4096;
        for (section, row) in (0..24).zip(marks) {
            left = left.checked_sub(row.len()).ok_or(Error::Count)?;
            for &offset in row {
                if offset >= 4096 {
                    return Err(Error::Offset(offset));
                }
                let v = i32::from(offset);
                self.visit(
                    [
                        chunk[0] * 16 + (v & 15),
                        (section - 4) * 16 + ((v >> 4) & 15),
                        chunk[1] * 16 + (v >> 8),
                    ],
                    row,
                )?;
            }
        }
        Ok(())
    }

    fn lookup(&mut self, at: Pos) -> Result<(StateId, Cell), Error> {
        if self
            .overlay
            .as_ref()
            .is_some_and(|overlay| overlay.written.contains(&at))
        {
            return Ok((self.rules.dragging, Cell::Dragging));
        }
        let id = self
            .overlay
            .as_ref()
            .and_then(|overlay| overlay.replacements.get(&at).copied())
            .or_else(|| (self.read)(at))
            .ok_or(Error::Missing(at))?;
        let state = self
            .rules
            .states
            .get(usize::from(id.get()))
            .ok_or(Error::Registry)?;
        Ok((id, *state))
    }

    fn neighbor(&mut self, at: Pos) -> Result<Cell, Error> {
        self.trace.read(at);
        self.lookup(at).map(|(_, state)| state)
    }

    fn schedule(&mut self, kind: Kind, position: Pos) {
        let tick = Tick {
            kind,
            position,
            order: self.plan.attempts,
        };
        // At most seven attempts per mark and six per changed block.
        self.plan.attempts += 1;
        let accepted = self.seen.insert((kind, position)) && !(self.pending)(kind, position);
        self.trace.schedule(tick, accepted);
        if accepted {
            self.plan.ticks.push(tick);
        }
    }

    fn visit(&mut self, pos: Pos, row: &[u16]) -> Result<(), Error> {
        let (id, state) = self.lookup(pos)?;
        self.trace.mark(pos);
        if state.contains_water_source() || state == Cell::Lava {
            for face in SPREAD {
                let neighbor = self.neighbor(add(pos, face))?;
                let same_source = if state == Cell::Lava {
                    neighbor == Cell::Lava
                } else {
                    neighbor.contains_water_source()
                };
                if state == Cell::Source && neighbor == Cell::Air && face != DOWN {
                    return self.spread_one(pos, id, face, row);
                }
                if !neighbor.sturdy() && !same_source {
                    return Err(Error::Deferred(pos));
                }
            }
        }
        match state {
            Cell::Source => self.bubble(pos, id),
            // Confined default lava skips the water-only bubble check.
            Cell::Lava => Ok(()),
            Cell::Mushroom => self.mushroom(pos, id),
            Cell::Lichen { attached, wet } => self.lichen(pos, id, attached, wet),
            Cell::Other => Err(Error::Deferred(pos)),
            _ => self.shapes(pos, state),
        }
    }

    fn bubble(&mut self, pos: Pos, water: StateId) -> Result<(), Error> {
        let base = self.neighbor(add(pos, DOWN))?;
        if self.neighbor(pos)? != Cell::Source || base == Cell::Dragging {
            return Err(Error::Deferred(pos));
        }
        if base == Cell::Magma {
            return self.drag(pos, water);
        }
        // A confined source without a column base requests a write of
        // its existing state. The next source, if any, also stays unchanged.
        self.trace.write(pos, water);
        let above = add(pos, UP);
        match self.neighbor(above)? {
            Cell::Source => self.trace.write(above, water),
            Cell::Other | Cell::Mushroom | Cell::Dragging | Cell::Lava => {
                return Err(Error::Deferred(above));
            }
            _ => {}
        }
        Ok(())
    }

    fn shapes(&mut self, pos: Pos, state: Cell) -> Result<(), Error> {
        for face in SHAPES {
            let neighbor = self.neighbor(add(pos, face))?;
            match state {
                Cell::Grass { snowy } if face == UP => {
                    if neighbor == Cell::Other || snowy != (neighbor == Cell::Snow) {
                        return Err(Error::Deferred(pos));
                    }
                }
                Cell::Snow => {
                    // The stock shape callback checks the block below on
                    // all six faces. Only unchanged snowy grass is covered.
                    if self.neighbor(add(pos, DOWN))? != (Cell::Grass { snowy: true }) {
                        return Err(Error::Deferred(pos));
                    }
                }
                Cell::Gravel => self.schedule(Kind::Gravel, pos),
                Cell::Sand => self.schedule(Kind::Sand, pos),
                Cell::Dragging => {
                    // A later mark can revisit the base or an upper segment.
                    // Water is scheduled first. On the downward face
                    // Java also schedules a block update after checking support.
                    self.schedule(Kind::Water, pos);
                    if !matches!(self.neighbor(add(pos, DOWN))?, Cell::Magma | Cell::Dragging)
                        || (face == UP
                            && !matches!(
                                neighbor,
                                Cell::Dragging
                                    | Cell::Solid
                                    | Cell::Air
                                    | Cell::Gravel
                                    | Cell::Sand
                                    | Cell::Ice
                            ))
                    {
                        return Err(Error::Deferred(pos));
                    }
                    if face == DOWN {
                        self.schedule(Kind::BubbleColumn, pos);
                    }
                }
                Cell::Magma
                    if face == UP
                        && !neighbor.sturdy()
                        && !matches!(neighbor, Cell::Source | Cell::Dragging) =>
                {
                    return Err(Error::Deferred(pos));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn add([x, y, z]: Pos, [dx, dy, dz]: Pos) -> Pos {
    [x + dx, y + dy, z + dz]
}

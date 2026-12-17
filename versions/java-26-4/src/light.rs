//! Initial sky and block lighting for fresh 26.4 chunks.
//!
//! Use the final decorated states of the target and its eight neighbors.
//! Propagation uses a bounded workspace, including one extra vertical
//! section at either end. Only the center chunk is returned.

mod faces;
mod rules;
#[cfg(test)]
mod tests;

use crate::heightmaps;
use crabgen_data::blocks::StateId;
use rules::Optics;

/// First saved light section, one below the bottom of the Overworld.
pub const MIN_SECTION: i8 = -5;
/// Count including the two light-only boundary sections.
pub const SECTIONS: usize = 26;
/// Light sections for the Nether or End including Y −1 and 16.
pub const SECTIONS_256: usize = 18;
/// A packed vanilla light array with two four-bit light values per byte.
pub type Layer = Box<[u8; 2048]>;

/// Lighting role of one chunk in a fresh generation window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Outside the initialized halo. No section storage contribution.
    Terrain,
    /// Allocate layers and accept spill from lit neighbors.
    InitializeLight,
    /// Contribute block emitters and direct sky sources.
    Full,
}

/// Nonempty packed arrays for a single center section. An absent layer
/// has no NBT field. Above the stored sky sections direct sky is implicit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Section {
    /// Saved `SkyLight` bytes in increasing X, then Z, then Y order.
    pub sky: Option<Layer>,
    /// Saved `BlockLight` bytes in the same order.
    pub block: Option<Layer>,
}

/// Invalid block data or neighborhood.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A required stock tag is missing or malformed.
    #[error(transparent)]
    Tags(#[from] heightmaps::Error),
    /// Required block states are missing or inconsistent.
    #[error("expected the standard 26.4 block registry for lighting")]
    Registry,
    /// Unregistered block state.
    #[error("unknown light state {0:?}")]
    UnknownState(StateId),
    /// Each chunk in the neighborhood must be fully populated.
    #[error("expected {expected} cells at neighborhood index {index}, got {actual}")]
    Volume {
        /// X-fastest index in the 3×3 chunk neighborhood.
        index: usize,
        /// Number of cells in one chunk of this dimension.
        expected: usize,
        /// Number of supplied state IDs.
        actual: usize,
    },
}

/// Immutable state optics shared by workers.
#[derive(Debug)]
pub struct Rules {
    states: Box<[Optics]>,
    air: StateId,
    stone: StateId,
    occluded: [u64; 64],
}

impl Rules {
    fn blocks(&self, a: u8, b: u8) -> bool {
        (a | b) != 0 && self.occluded[usize::from(a)] & (1_u64 << b) != 0
    }

    // Packed full occluding faces in down/up/north/south/west/east order.
    // Full opaque cubes bypass the propagation engine's shape checks.
    pub(crate) fn full_faces(&self, state: StateId, name: &str) -> Option<u8> {
        let optics = self.states.get(usize::from(state.get()))?;
        // Raw block occlusion differs from the light engine fast paths.
        // See MagmaVectors for a full-registry check in all six directions.
        match name {
            "minecraft:tinted_glass" => return Some(0),
            "minecraft:composter" => return Some(0b11_1101),
            "minecraft:repeater" | "minecraft:comparator" => return Some(1),
            n if n.ends_with("_carpet") && n != "minecraft:pale_moss_carpet" => return Some(1),
            _ => (),
        }
        if optics.dampening == 15 {
            return Some(63);
        }
        Some(optics.faces.iter().enumerate().fold(0, |bits, (i, &mask)| {
            bits | (u8::from(self.blocks(mask, 0)) << i)
        }))
    }

    /// Allocate reusable scratch for a single lighting worker.
    #[must_use]
    pub fn worker(&self) -> Worker<'_> {
        Worker {
            rules: self,
            states: vec![self.stone; SIZE],
            values: vec![0; SIZE],
        }
    }
}

// Surround 48×416×48 cells with an opaque sentinel on every side.
const SIDE: usize = 3 * 16 + 2;
const AREA: usize = SIDE * SIDE;
const HEIGHT: usize = SECTIONS * 16;
const SIZE: usize = AREA * (HEIGHT + 2);
const BORDER: usize = 17;
type Queue = [Vec<usize>; 16];

/// Worker-local state. Reuse between centers without retaining neighbor chunks.
#[derive(Debug)]
pub struct Worker<'a> {
    rules: &'a Rules,
    states: Vec<StateId>,
    values: Vec<u8>,
}

impl Worker<'_> {
    /// Compute initial lighting from a 3×3 window in increasing chunk X,
    /// then Z order (northwest first, target at index 4). Each input chunk
    /// uses X fastest, Z next, then ascending Y from −64 through 319.
    /// The 26 results correspond to section Y −5 through 20.
    ///
    /// # Errors
    ///
    /// Rejects wrong chunk lengths and unregistered state IDs. Only use a
    /// neighborhood after every feature that can write into it has finished.
    pub fn compute(&mut self, chunks: [&[StateId]; 9]) -> Result<[Section; SECTIONS], Error> {
        self.overworld_at(chunks, [Status::Full; 9])
    }

    /// Compute Nether block lighting. No skylight layers are stored.
    /// Supply nine chunks in the order used by [`Self::compute`], Y 0 to 255.
    ///
    /// # Errors
    ///
    /// Rejects incorrect chunk lengths and unknown state IDs.
    pub fn nether(&mut self, chunks: [&[StateId]; 9]) -> Result<[Section; SECTIONS_256], Error> {
        self.nether_at(chunks, [Status::Full; 9])
    }

    /// Compute End sky and block lighting with Y from 0 to 255.
    /// The 26.4 End stores skylight even though its sky light factor is zero.
    ///
    /// # Errors
    ///
    /// Rejects incorrect chunk lengths and unknown state IDs.
    pub fn end(&mut self, chunks: [&[StateId]; 9]) -> Result<[Section; SECTIONS_256], Error> {
        self.end_at(chunks, [Status::Full; 9])
    }

    /// Return Overworld light at the center, including partial edge lighting.
    /// The nine statuses follow the same order as the chunks in [`Self::compute`].
    ///
    /// # Errors
    ///
    /// Rejects invalid inputs as in [`Self::compute`].
    pub fn overworld_at(
        &mut self,
        chunks: [&[StateId]; 9],
        status: [Status; 9],
    ) -> Result<[Section; SECTIONS], Error> {
        self.compute_layers(chunks, status, true)
    }

    /// Return Nether block light with the roles described in [`Self::overworld_at`].
    ///
    /// # Errors
    ///
    /// Rejects invalid inputs as in [`Self::nether`].
    pub fn nether_at(
        &mut self,
        chunks: [&[StateId]; 9],
        status: [Status; 9],
    ) -> Result<[Section; SECTIONS_256], Error> {
        self.compute_layers(chunks, status, false)
    }

    /// Return End sky and block light with the roles described in [`Self::overworld_at`].
    ///
    /// # Errors
    ///
    /// Rejects invalid inputs as in [`Self::end`].
    pub fn end_at(
        &mut self,
        chunks: [&[StateId]; 9],
        status: [Status; 9],
    ) -> Result<[Section; SECTIONS_256], Error> {
        self.compute_layers(chunks, status, true)
    }

    fn compute_layers<const N: usize>(
        &mut self,
        chunks: [&[StateId]; 9],
        status: [Status; 9],
        skylight: bool,
    ) -> Result<[Section; N], Error> {
        let mut sources = Queue::default();
        self.values.fill(0);
        let active = self.prepare::<N>(chunks, status, &mut sources)?;
        let mut sections = std::array::from_fn(|_| Section::default());
        if status[4] == Status::Terrain || !status.contains(&Status::Full) {
            return Ok(sections);
        }
        self.propagate(sources);
        for (i, section) in sections.iter_mut().enumerate() {
            if active[i] {
                section.block = self.pack(i);
            }
        }
        if !skylight {
            return Ok(sections);
        }
        self.values.fill(0);
        let sources = self.direct_sky(N * 16, status);
        self.propagate(sources);
        for (i, section) in sections.iter_mut().enumerate() {
            if active[i] {
                section.sky = self.pack(i);
            }
        }
        Ok(sections)
    }

    fn state(&self, index: usize) -> &Optics {
        &self.rules.states[usize::from(self.states[index].get())]
    }

    fn prepare<const N: usize>(
        &mut self,
        chunks: [&[StateId]; 9],
        status: [Status; 9],
        sources: &mut Queue,
    ) -> Result<[bool; N], Error> {
        let height = N * 16;
        let size = (height + 2) * AREA;
        if self.states.len() != size {
            // Moving the upper boundary must restore its opaque sentinel.
            self.states.resize(size, self.rules.stone);
            self.states[size - AREA..].fill(self.rules.stone);
            self.values.resize(size, 0);
        }
        let mut active = [false; N];
        for y in (1..BORDER).chain((height - 15)..=height) {
            for z in 1..SIDE - 1 {
                let start = y * AREA + z * SIDE + 1;
                self.states[start..start + 48].fill(self.rules.air);
            }
        }
        for (index, chunk) in chunks.into_iter().enumerate() {
            let expected = (N - 2) * 4096;
            if chunk.len() != expected {
                return Err(Error::Volume {
                    expected,
                    index,
                    actual: chunk.len(),
                });
            }
            let origin = 1 + index % 3 * 16 + SIDE * (1 + index / 3 * 16);
            for (row, ids) in chunk.as_chunks::<16>().0.iter().enumerate() {
                let y = row / 16;
                let start = origin + (y + BORDER) * AREA + row % 16 * SIDE;
                self.states[start..start + 16].copy_from_slice(ids);
                let mut occupied = false;
                for (x, &id) in ids.iter().enumerate() {
                    let properties = self
                        .rules
                        .states
                        .get(usize::from(id.get()))
                        .ok_or(Error::UnknownState(id))?;
                    occupied |= !properties.air;
                    let emission = properties.emission;
                    if emission > 0 && status[index] == Status::Full {
                        self.values[start + x] = emission;
                        if emission > 1 {
                            sources[usize::from(emission)].push(start + x);
                        }
                    }
                }
                if occupied && status[index] != Status::Terrain {
                    active[y / 16..y / 16 + 3].fill(true);
                }
            }
        }
        Ok(active)
    }

    fn direct_sky(&mut self, height: usize, status: [Status; 9]) -> Queue {
        // Level 15 travels straight down until the first dampening block
        // or closed vertical face pair. Only exposed source edges need work.
        let mut lowest = vec![0_usize; AREA];
        let source = |x: usize, z: usize| status[(x - 1) / 16 + 3 * ((z - 1) / 16)] == Status::Full;
        for z in 1..SIDE - 1 {
            for x in 1..SIDE - 1 {
                let column = x + z * SIDE;
                let level = if source(x, z) { 15 } else { 0 };
                let mut previous = 0;
                for y in (1..=height).rev() {
                    let index = y * AREA + column;
                    let here = self.state(index);
                    if here.dampening != 0 || self.rules.blocks(previous, here.faces[faces::UP]) {
                        break;
                    }
                    previous = here.faces[faces::DOWN];
                    lowest[column] = y;
                    self.values[index] = level;
                }
            }
        }
        let mut queue = Queue::default();
        for z in 1..SIDE - 1 {
            for x in 1..SIDE - 1 {
                if !source(x, z) {
                    continue;
                }
                let column = x + z * SIDE;
                let base = lowest[column];
                let start = base * AREA + column;
                self.brighten(&mut queue, 14, start, start - AREA, faces::DOWN);
                // A neighbor at INITIALIZE_LIGHT still has a sky source map.
                // Its open sky is dark, but only shaded sides can receive a
                // first step directly from the adjoining level-15 source.
                let neighbors = [column - SIDE, column + SIDE, column - 1, column + 1];
                for (side, other) in neighbors.into_iter().enumerate() {
                    for y in base..lowest[other] {
                        let row = y * AREA;
                        self.brighten(&mut queue, 14, row + column, row + other, side + 2);
                    }
                }
            }
        }
        queue
    }

    fn propagate(&mut self, mut queue: Queue) {
        // In 26.4 all traversable steps cost one level. Removing the
        // brightest frontier first ensures each receiving cell settles once.
        for level in (2..=15_u8).rev() {
            let next = level - 1;
            for index in std::mem::take(&mut queue[usize::from(level)]) {
                if self.values[index] != level {
                    continue;
                }
                let neighbors = [
                    index - AREA,
                    index + AREA,
                    index - SIDE,
                    index + SIDE,
                    index - 1,
                    index + 1,
                ];
                for (dir, dest) in neighbors.into_iter().enumerate() {
                    self.brighten(&mut queue, next, index, dest, dir);
                }
            }
        }
    }

    fn brighten(&mut self, queue: &mut Queue, next: u8, index: usize, dest: usize, dir: usize) {
        if self.values[dest] >= next {
            return;
        }
        let target = self.state(dest);
        if target.dampening == 15
            || self
                .rules
                .blocks(self.state(index).faces[dir], target.faces[dir ^ 1])
        {
            return;
        }
        self.values[dest] = next;
        if next > 1 {
            queue[usize::from(next)].push(dest);
        }
    }

    fn pack(&self, section: usize) -> Option<Layer> {
        let mut packed = Box::new([0; 2048]);
        for (row, bytes) in packed.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            let start = (1 + section * 16 + row / 16) * AREA + (BORDER + row % 16) * SIDE + BORDER;
            let pairs = self.values[start..start + 16].as_chunks::<2>().0;
            for (byte, &[low, high]) in bytes.iter_mut().zip(pairs) {
                *byte = low | high << 4;
            }
        }
        packed.iter().any(|&byte| byte != 0).then_some(packed)
    }
}

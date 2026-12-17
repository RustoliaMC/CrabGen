//! Project state-dependent geometry onto the six light-transmitting faces.

use super::{Error, rules::Block};

/// Opposite directions are adjacent, so `d ^ 1` crosses the same boundary.
pub(super) const DOWN: usize = 0;
pub(super) const UP: usize = 1;
const NORTH: usize = 2;
const SOUTH: usize = 3;
const WEST: usize = 4;
const EAST: usize = 5;

type Mask = [u16; 16];

#[derive(Default)]
struct Faces([Mask; 6]);

impl Faces {
    // All relevant boundaries in this profile fall on a sixteenth. Project
    // onto X/Z, X/Y or Z/Y in increasing world order on BOTH opposing faces.
    fn add(&mut self, [x, y, z]: [usize; 3], [x1, y1, z1]: [usize; 3]) {
        let axes = [
            (y == 0, x, x1, z, z1),
            (y1 == 16, x, x1, z, z1),
            (z == 0, x, x1, y, y1),
            (z1 == 16, x, x1, y, y1),
            (x == 0, z, z1, y, y1),
            (x1 == 16, z, z1, y, y1),
        ];
        for (mask, (touches, from, to, start, end)) in self.0.iter_mut().zip(axes) {
            if touches {
                let strip = (u16::MAX << from) & (u16::MAX >> (16 - to));
                for line in &mut mask[start..end] {
                    *line |= strip;
                }
            }
        }
    }

    fn layer(&mut self, top: usize) {
        self.add([0, 0, 0], [16, top, 16]);
    }

    fn stairs(&mut self, state: Block<'_>) {
        let top = state.get("half") == "top";
        let (base, step) = if top { (8, 0) } else { (0, 8) };
        self.add([0, base, 0], [16, base + 8, 16]);
        let shape = state.get("shape");
        for x in [0, 8] {
            for z in [0, 8] {
                let (forward, left) = match facing(state) {
                    NORTH => (z == 0, x == 0),
                    SOUTH => (z == 8, x == 8),
                    WEST => (x == 0, z == 8),
                    _ => (x == 8, z == 0),
                };
                let selected = match shape {
                    "inner_left" => forward || left,
                    "inner_right" => forward || !left,
                    "outer_left" => forward && left,
                    "outer_right" => forward && !left,
                    _ => forward,
                };
                if selected {
                    self.add([x, step, z], [x + 8, step + 8, z + 8]);
                }
            }
        }
    }

    // Half-open depth from a named side, in sixteenths of a block.
    fn band(&mut self, dir: usize, depth: usize, y: usize, height: usize) {
        let mut low = [0, y, 0];
        let mut high = [16, y + height, 16];
        let axis = [1, 1, 2, 2, 0, 0][dir];
        if dir & 1 == 0 {
            high[axis] = depth;
        } else {
            low[axis] = 16 - depth;
        }
        self.add(low, high);
    }

    fn for_block(state: Block<'_>) -> Self {
        let mut faces = Self::default();
        match state.name {
            "farmland" | "dirt_path" => faces.layer(15),
            "enchanting_table" => faces.layer(12),
            "sculk_shrieker" | "sculk_sensor" | "calibrated_sculk_sensor" => faces.layer(8),
            "daylight_detector" => faces.layer(6),
            "lectern" => faces.layer(2),
            "stonecutter" => faces.layer(9),
            "snow" => faces.layer(usize::from(state.number("layers").clamp(1, 8)) * 2),
            "end_portal_frame" => {
                faces.layer(13);
                if state.get("eye") == "true" {
                    faces.add([4, 13, 4], [12, 16, 12]);
                }
            }
            "piston" | "sticky_piston" if state.get("extended") == "true" => {
                faces.band(facing(state) ^ 1, 12, 0, 16);
            }
            "piston_head" => {
                let dir = facing(state);
                faces.band(dir, 4, 0, 16);
                let mut min = [6; 3];
                let mut max = [10; 3];
                let axis = [1, 1, 2, 2, 0, 0][dir];
                min[axis] = 0;
                max[axis] = 16;
                faces.add(min, max);
            }
            name if name.ends_with("_shelf") => {
                let back = facing(state) ^ 1;
                faces.band(back, 3, 0, 16);
                faces.band(back, 5, 0, 4);
                faces.band(back, 5, 12, 4);
            }
            name if name.ends_with("_slab") => match state.get("type") {
                "top" => faces.add([0, 8, 0], [16; 3]),
                "bottom" => faces.layer(8),
                _ => (),
            },
            name if name.ends_with("_stairs") => faces.stairs(state),
            _ => (),
        }
        faces
    }
}

fn facing(state: Block<'_>) -> usize {
    match state.get("facing") {
        "up" => UP,
        "down" => DOWN,
        "west" => WEST,
        "east" => EAST,
        "south" => SOUTH,
        _ => NORTH,
    }
}

pub(super) struct Masks(Vec<Mask>);

impl Masks {
    pub(super) fn new() -> Self {
        Self(vec![[0; 16]])
    }

    pub(super) fn resolve(&mut self, block: Block<'_>) -> Result<[u8; 6], Error> {
        let mut ids = [0; 6];
        for (id, mask) in ids.iter_mut().zip(Faces::for_block(block).0) {
            let index = self
                .0
                .iter()
                .position(|known| *known == mask)
                .unwrap_or_else(|| {
                    self.0.push(mask);
                    self.0.len() - 1
                });
            if index >= 64 {
                return Err(Error::Registry);
            }
            *id = u8::try_from(index).map_err(|_| Error::Registry)?;
        }
        Ok(ids)
    }

    // A pair blocks the edge exactly when its projected union covers every pixel.
    pub(super) fn table(&self) -> [u64; 64] {
        let mut rows = [0; 64];
        for (i, a) in self.0.iter().enumerate() {
            for (j, b) in self.0.iter().enumerate() {
                if a.iter().zip(b).all(|(x, y)| x | y == u16::MAX) {
                    rows[i] |= 1_u64 << j;
                }
            }
        }
        rows
    }
}

#[cfg(test)]
pub(super) fn geometry(block: Block<'_>) -> [Mask; 6] {
    Faces::for_block(block).0
}

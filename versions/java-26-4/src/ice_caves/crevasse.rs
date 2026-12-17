//! Two tapered branches, connected surface selection and liquid seals.

use super::{
    BARRIER, CARVABLE, Error, IceCaves, Material, OreWorld, Pos, Random, RandomSource, StateId,
    local, narrow, whole,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    f32::consts::{PI, TAU},
};

type Point = [i32; 2];
type Grid = BTreeMap<Point, Column>;

#[derive(Debug, Clone, Copy)]
struct Column {
    top: i32,
    bottom: i32,
    original: StateId,
}

impl Column {
    fn contains(self, y: i32) -> bool {
        (self.bottom..=self.top).contains(&y)
    }
}

fn neighbors([x, z]: Point) -> [Point; 4] {
    [[x, z - 1], [x + 1, z], [x, z + 1], [x - 1, z]]
}

fn connected(grid: &Grid, start: Point) -> Grid {
    let mut keep = Grid::new();
    let mut seen = BTreeSet::new();
    let mut stack = vec![start];
    while let Some(pos) = stack.pop() {
        if !seen.insert(pos) {
            continue;
        }
        let Some(&column) = grid.get(&pos) else {
            continue;
        };
        // Check steepness against the whole original footprint, including
        // columns that are about to be removed.
        let sides = neighbors(pos);
        if sides
            .iter()
            .filter_map(|n| grid.get(n))
            .any(|other| column.top.abs_diff(other.top) > 1)
        {
            continue;
        }
        keep.insert(pos, column);
        stack.extend(sides);
    }
    keep
}

impl IceCaves {
    fn surface(&self, world: &impl OreWorld, [x, y, z]: Pos) -> Result<Option<Column>, Error> {
        let mut air = self.read(world, [x, y + 5, z])?.material == Material::Air;
        for level in ((y - 4).max(-64)..=y + 4).rev() {
            let cell = self.read(world, [x, level, z])?;
            if air && cell.has(CARVABLE) {
                return Ok(Some(Column {
                    top: level,
                    bottom: level,
                    original: cell.id,
                }));
            }
            air = cell.material == Material::Air;
        }
        Ok(None)
    }

    fn branch(
        &self,
        world: &impl OreWorld,
        grid: &mut Grid,
        at: Pos,
        depth: i32,
        mut angle: f32,
        random: &mut Random,
    ) -> Result<(), Error> {
        let mut x = f64::from(at[0]);
        let mut y = at[1];
        let mut z = f64::from(at[2]);
        let mut turn = 0.0;
        for step in 0..8 {
            // The cursor uses Math.cos/sin, unlike the table used for
            // large-column wind. Even an empty step advances this stream.
            let direction = f64::from(angle);
            x += direction.cos();
            z += direction.sin();
            turn = turn * 0.5 + narrow(random.next_gaussian()) * random.next_float() * 4.0;
            angle += turn * 0.05;
            let cx = whole(x.floor());
            let cz = whole(z.floor());
            let Some(center) = self.surface(world, [cx, y, cz])? else {
                continue;
            };
            y = center.top;
            let taper = 1.0 - (local(step) / 8.0) * 0.6;
            let width = (2.0 * taper).max(0.5);
            let limit = whole(f64::from(local(depth) * taper)).max(1);
            let radius = whole(f64::from(width.ceil()));
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    if local(dx * dx + dz * dz) > width * width {
                        continue;
                    }
                    let point = [cx + dx, cz + dz];
                    let std::collections::btree_map::Entry::Vacant(entry) = grid.entry(point)
                    else {
                        continue;
                    };
                    let Some(mut column) = self.surface(world, [point[0], y, point[1]])? else {
                        continue;
                    };
                    for _ in 1..limit {
                        if !self
                            .read(world, [point[0], column.bottom - 1, point[1]])?
                            .has(CARVABLE)
                        {
                            break;
                        }
                        column.bottom -= 1;
                    }
                    entry.insert(column);
                }
            }
        }
        Ok(())
    }

    fn seal(
        &self,
        world: &mut impl OreWorld,
        pos: Pos,
        original: StateId,
        filled: bool,
    ) -> Result<(), Error> {
        let existing = self.read(world, pos)?;
        let same = if filled {
            existing.material == Material::Water
        } else {
            existing.id == self.air
        };
        if !existing.has(BARRIER) && !same {
            Self::write(world, pos, original)?;
        }
        Ok(())
    }

    fn carve(
        &self,
        world: &mut impl OreWorld,
        grid: &Grid,
        point @ [x, z]: Point,
        column: Column,
        line: i32,
    ) -> Result<bool, Error> {
        let sides = neighbors(point);
        for y in (column.bottom..=column.top).rev() {
            let filled = y <= line;
            if !filled {
                for [nx, nz] in sides {
                    if self.read(world, [nx, y, nz])?.wet {
                        return Ok(y != column.top);
                    }
                }
            }
            for side @ [nx, nz] in sides {
                if !grid.get(&side).is_some_and(|other| other.contains(y)) {
                    self.seal(world, [nx, y, nz], column.original, filled)?;
                }
            }
            Self::write(world, [x, y, z], if filled { self.water } else { self.air })?;
            if filled && y == column.bottom {
                self.seal(world, [x, y - 1, z], column.original, true)?;
            }
        }
        Ok(true)
    }

    pub(super) fn crevasse(
        &self,
        world: &mut impl OreWorld,
        at @ [x, y, z]: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        let depth = self.crevasse.carve.draw(random)?;
        if y <= -64 + depth {
            return Ok(false);
        }
        let angle = random.next_float() * TAU;
        let fill = self.crevasse.fill.draw(random)?;
        let mut grid = Grid::new();
        self.branch(world, &mut grid, at, depth, angle, random)?;
        self.branch(world, &mut grid, at, depth, angle + PI, random)?;
        let grid = connected(&grid, [x, z]);
        if grid.len() < 10 {
            return Ok(false);
        }
        let line = grid
            .values()
            .fold(y - fill, |min, col| min.min(col.top - 1));
        // Stock sorts by X, then Z. Every later column sees earlier
        // water and barrier writes. The cap requires a successful carve.
        for (&point, &column) in &grid {
            if self.carve(world, &grid, point, column, line)? {
                Self::write(world, [point[0], column.top, point[1]], self.brittle)?;
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(top: i32) -> Column {
        Column {
            top,
            bottom: top - 3,
            original: StateId::new(1),
        }
    }

    #[test]
    fn steep_edges_remove_both_ends_and_isolate_distant_surfaces() {
        let grid = Grid::from([
            ([0, 0], column(8)),
            ([1, 0], column(9)),
            ([2, 0], column(9)),
            ([3, 0], column(12)),
            ([4, 0], column(12)),
            ([-2, 0], column(8)),
        ]);
        let connected_keys: Vec<_> = connected(&grid, [0, 0]).into_keys().collect();
        assert_eq!(connected_keys, [[0, 0], [1, 0]]);
        assert_eq!(connected(&grid, [2, 0]).len(), 0);
        assert_eq!(connected(&grid, [-1, 0]).len(), 0);
    }
}

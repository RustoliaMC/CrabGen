//! City layout in parent-relative coordinates with branch-local collision tests.

use super::{Cities, Error, Generated, ID, Random, RandomSource, Rotation};
use crate::templates::{Bounds, Transform};
use crabgen_nbt::{Compound, Tag};

type Pos = [i32; 3];
type Branch = Vec<Piece>;

#[derive(Clone, Copy, Debug)]
struct Piece {
    name: &'static str,
    transform: Transform,
    bounds: Bounds,
    overwrite: bool,
    group: i32,
}

impl Piece {
    fn tag(self) -> Compound {
        let [x, y, z] = self.transform.origin;
        let rotation = match self.transform.rotation {
            Rotation::None => "NONE",
            Rotation::Clockwise90 => "CLOCKWISE_90",
            Rotation::Clockwise180 => "CLOCKWISE_180",
            Rotation::Counterclockwise90 => "COUNTERCLOCKWISE_90",
        };
        Compound::from([
            ("id".into(), Tag::String("minecraft:ecp".into())),
            ("Template".into(), Tag::String(self.name.into())),
            ("TPX".into(), Tag::Int(x)),
            ("TPY".into(), Tag::Int(y)),
            ("TPZ".into(), Tag::Int(z)),
            ("O".into(), Tag::Int(2)),
            ("GD".into(), Tag::Int(self.group)),
            ("Rot".into(), Tag::String(rotation.into())),
            ("OW".into(), Tag::Byte(i8::from(self.overwrite))),
            (
                "BB".into(),
                Tag::IntArray([self.bounds.min, self.bounds.max].concat()),
            ),
        ])
    }
}

#[derive(Debug, Clone, Copy)]
enum Section {
    Tower,
    Wide,
    Bridge,
    House(Pos),
}

struct Layout<'a> {
    cities: &'a Cities,
    random: &'a mut Random,
    ship: bool,
}

pub(super) fn generate(
    cities: &Cities,
    origin: Pos,
    rotation: Rotation,
    random: &mut Random,
) -> Result<Generated, Error> {
    let mut layout = Layout {
        cities,
        random,
        ship: false,
    };
    let initial = layout.piece("base_floor", origin, rotation, true)?;
    let mut pieces = vec![initial];
    let mut tip = initial;
    for (name, y, overwrite) in [
        ("second_floor_1", 0, false),
        ("third_floor_1", 4, false),
        ("third_roof", 8, true),
    ] {
        tip = layout.add(&mut pieces, tip, [-1, y, -1], name, overwrite)?;
    }
    layout.expand(&mut pieces, tip, 1, Section::Tower)?;
    let mut bounds = initial.bounds;
    let mut children = Vec::with_capacity(pieces.len());
    for piece in pieces {
        for i in 0..3 {
            bounds.min[i] = bounds.min[i].min(piece.bounds.min[i]);
            bounds.max[i] = bounds.max[i].max(piece.bounds.max[i]);
        }
        children.push(piece.tag());
    }
    Ok(Generated::new(
        [origin[0] >> 4, origin[2] >> 4],
        ID.to_owned(),
        bounds,
        children,
    ))
}

impl Layout<'_> {
    fn piece(
        &self,
        name: &'static str,
        origin: Pos,
        rotation: Rotation,
        overwrite: bool,
    ) -> Result<Piece, Error> {
        let size = self.cities.sizes.get(name).ok_or(Error::Profile(name))?;
        let transform = Transform {
            origin,
            rotation,
            ..Transform::default()
        };
        Ok(Piece {
            name,
            transform,
            bounds: transform.bounds(*size)?,
            overwrite,
            group: 0,
        })
    }

    fn add(
        &self,
        branch: &mut Branch,
        parent: Piece,
        offset: Pos,
        name: &'static str,
        overwrite: bool,
    ) -> Result<Piece, Error> {
        let at = parent.transform.block(offset)?;
        let piece = self.piece(name, at, parent.transform.rotation, overwrite)?;
        branch.push(piece);
        Ok(piece)
    }

    fn end(
        &self,
        branch: &mut Branch,
        parent: Piece,
        offset: Pos,
        turns: usize,
    ) -> Result<Piece, Error> {
        let at = parent.transform.block(offset)?;
        let rotation = rotate(parent.transform.rotation, turns);
        let piece = self.piece("bridge_end", at, rotation, true)?;
        branch.push(piece);
        Ok(piece)
    }

    /// A recursive proposal can collide only with the first intersecting
    /// existing piece's group. Descendant groups are overwritten on acceptance.
    fn expand(
        &mut self,
        existing: &mut Branch,
        parent: Piece,
        depth: i32,
        section: Section,
    ) -> Result<bool, Error> {
        if depth > 8 {
            return Ok(false);
        }
        let mut branch = Vec::new();
        let complete = match section {
            Section::House(offset) => self.house(&mut branch, parent, depth, offset)?,
            Section::Tower => self.tower(&mut branch, parent, depth)?,
            Section::Wide => self.wide(&mut branch, parent, depth)?,
            Section::Bridge => self.bridge(&mut branch, parent, depth)?,
        };
        if !complete {
            return Ok(false);
        }
        let group = self.random.next_int();
        for piece in &mut branch {
            piece.group = group;
            if let Some(hit) = existing.iter().find(|p| overlap(p.bounds, piece.bounds))
                && hit.group != parent.group
            {
                return Ok(false);
            }
        }
        existing.extend(branch);
        Ok(true)
    }

    fn house(
        &mut self,
        branch: &mut Branch,
        parent: Piece,
        depth: i32,
        offset: Pos,
    ) -> Result<bool, Error> {
        let base = self.add(branch, parent, offset, "base_floor", true)?;
        let floors = self.random.next_int_bound(3)?;
        if floors == 0 {
            self.add(branch, base, [-1, 4, -1], "base_roof", true)?;
        } else {
            let second = self.add(branch, base, [-1, 0, -1], "second_floor_2", false)?;
            let roof = if floors == 1 {
                self.add(branch, second, [-1, 8, -1], "second_roof", false)?
            } else {
                let third = self.add(branch, second, [-1, 4, -1], "third_floor_2", false)?;
                self.add(branch, third, [-1, 8, -1], "third_roof", true)?
            };
            self.expand(branch, roof, depth + 1, Section::Tower)?;
        }
        Ok(true)
    }

    fn tower(&mut self, branch: &mut Branch, parent: Piece, depth: i32) -> Result<bool, Error> {
        let offset = [
            3 + self.random.next_int_bound(2)?,
            -3,
            3 + self.random.next_int_bound(2)?,
        ];
        let base = self.add(branch, parent, offset, "tower_base", true)?;
        let mut tip = self.add(branch, base, [0, 7, 0], "tower_piece", true)?;
        let mut hub = (self.random.next_int_bound(3)? == 0).then_some(tip);
        let height = 1 + self.random.next_int_bound(3)?;
        for i in 0..height {
            tip = self.add(branch, tip, [0, 4, 0], "tower_piece", true)?;
            if i + 1 < height && self.random.next_bool() {
                hub = Some(tip);
            }
        }
        if let Some(hub) = hub {
            self.links(branch, hub, depth, [(1, 0), (6, 1), (0, 5), (5, 6)])?;
        } else if depth != 7 {
            return self.expand(branch, tip, depth + 1, Section::Wide);
        }
        self.add(branch, tip, [-1, 4, -1], "tower_top", true)?;
        Ok(true)
    }

    fn links(
        &mut self,
        branch: &mut Branch,
        hub: Piece,
        depth: i32,
        sides: [(i32, i32); 4],
    ) -> Result<(), Error> {
        for (turns, (x, z)) in [0, 1, 3, 2].into_iter().zip(sides) {
            if self.random.next_bool() {
                let end = self.end(branch, hub, [x, -1, z], turns)?;
                self.expand(branch, end, depth + 1, Section::Bridge)?;
            }
        }
        Ok(())
    }

    fn wide(&mut self, branch: &mut Branch, parent: Piece, depth: i32) -> Result<bool, Error> {
        let base = self.add(branch, parent, [-3, 4, -3], "fat_tower_base", true)?;
        let mut tip = self.add(branch, base, [0, 4, 0], "fat_tower_middle", true)?;
        for _ in 0..2 {
            if self.random.next_int_bound(3)? == 0 {
                break;
            }
            tip = self.add(branch, tip, [0, 8, 0], "fat_tower_middle", true)?;
            self.links(branch, tip, depth, [(4, 0), (12, 4), (0, 8), (8, 12)])?;
        }
        self.add(branch, tip, [-2, 8, -2], "fat_tower_top", true)?;
        Ok(true)
    }

    fn bridge(&mut self, branch: &mut Branch, parent: Piece, depth: i32) -> Result<bool, Error> {
        let length = 1 + self.random.next_int_bound(4)?;
        let mut tip = self.add(branch, parent, [0, 0, -4], "bridge_piece", true)?;
        if let Some(first) = branch.last_mut() {
            first.group = -1;
        }
        let mut rise = 0;
        for _ in 0..length {
            let flat = self.random.next_bool();
            let (name, dz, next) = if flat {
                ("bridge_piece", -4, 0)
            } else if self.random.next_bool() {
                ("bridge_steep_stairs", -4, 4)
            } else {
                ("bridge_gentle_stairs", -8, 4)
            };
            tip = self.add(branch, tip, [0, rise, dz], name, true)?;
            rise = next;
        }
        if !self.ship && self.random.next_int_bound(10 - depth)? == 0 {
            let offset = [
                self.random.next_int_bound(8)? - 8,
                rise,
                self.random.next_int_bound(10)? - 70,
            ];
            self.add(branch, tip, offset, "ship", true)?;
            // Keep the reservation even if this branch later collides.
            self.ship = true;
        } else if !self.expand(branch, tip, depth + 1, Section::House([-3, rise + 1, -11]))? {
            return Ok(false);
        }
        self.end(branch, tip, [4, rise, 0], 2)?;
        if let Some(end) = branch.last_mut() {
            end.group = -1;
        }
        Ok(true)
    }
}

fn overlap(a: Bounds, b: Bounds) -> bool {
    (0..3).all(|i| a.min[i] <= b.max[i] && b.min[i] <= a.max[i])
}

fn rotate(rotation: Rotation, turns: usize) -> Rotation {
    use Rotation::{Clockwise90, Clockwise180, Counterclockwise90, None};
    let current = match rotation {
        None => 0,
        Clockwise90 => 1,
        Clockwise180 => 2,
        Counterclockwise90 => 3,
    };
    [None, Clockwise90, Clockwise180, Counterclockwise90][(current + turns) % 4]
}

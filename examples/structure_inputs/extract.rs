//! Recover test-only terrain inputs from references to vanilla structure starts.

use super::{Result, field, integer, read};
use crabgen_data::DataPack;
use crabgen_java_26_4::beardifier::{Adjustment, Beardifier, Rigid};
use crabgen_nbt::{Compound, Tag};
use std::{collections::BTreeSet, path::Path};

#[derive(Debug, Default)]
struct Group {
    pieces: Vec<Rigid>,
    junctions: Vec<[i32; 3]>,
}

#[derive(Debug, Default)]
pub(super) struct Selection {
    groups: Vec<Group>,
}

impl Selection {
    pub(super) fn counts(&self) -> [usize; 3] {
        [
            self.groups.len(),
            self.groups.iter().map(|g| g.pieces.len()).sum(),
            self.groups.iter().map(|g| g.junctions.len()).sum(),
        ]
    }

    pub(super) fn sampler(&self) -> Beardifier {
        Self::combine(self.groups.iter())
    }

    pub(super) fn reversed(&self) -> Beardifier {
        Self::combine(self.groups.iter().rev())
    }

    fn combine<'a>(groups: impl Iterator<Item = &'a Group>) -> Beardifier {
        let mut pieces = Vec::new();
        let mut junctions = Vec::new();
        for group in groups {
            pieces.extend_from_slice(&group.pieces);
            junctions.extend_from_slice(&group.junctions);
        }
        Beardifier::new(pieces, junctions)
    }
}

#[derive(Debug, Clone, Copy)]
struct Window {
    min: [i32; 2],
    max: [i32; 2],
}

impl Window {
    fn new(position: [i32; 2]) -> Self {
        Self {
            min: position.map(|c| c * 16 - 12),
            max: position.map(|c| c * 16 + 15 + 12),
        }
    }

    fn intersects(self, [x, _, z]: [i32; 3], [end_x, _, end_z]: [i32; 3]) -> bool {
        end_x >= self.min[0] && x <= self.max[0] && end_z >= self.min[1] && z <= self.max[1]
    }

    // Vanilla includes touching boxes but excludes sources on the exact edge.
    fn interior(self, [x, _, z]: [i32; 3]) -> bool {
        x > self.min[0] && x < self.max[0] && z > self.min[1] && z < self.max[1]
    }
}

fn adjustment(data: &DataPack, name: &str) -> Result<Adjustment> {
    let definition = data.worldgen("structure", name)?;
    Ok(match definition.get("terrain_adaptation") {
        None => Adjustment::None,
        Some(value) => match value.as_str() {
            Some("none") => Adjustment::None,
            Some("bury") => Adjustment::Bury,
            Some("beard_thin") => Adjustment::BeardThin,
            Some("beard_box") => Adjustment::BeardBox,
            Some("encapsulate") => Adjustment::Encapsulate,
            _ => return Err(format!("unknown terrain adaptation in {name}").into()),
        },
    })
}

fn unpack(value: i64) -> [i32; 2] {
    let [x0, x1, x2, x3, z0, z1, z2, z3] = value.to_le_bytes();
    [
        i32::from_le_bytes([x0, x1, x2, x3]),
        i32::from_le_bytes([z0, z1, z2, z3]),
    ]
}

pub(super) fn select(
    data: &DataPack,
    folder: &Path,
    position: [i32; 2],
    target: &Compound,
) -> Result<Selection> {
    let mut result = Selection::default();
    let window = Window::new(position);
    // Compound names have no wire ordering guarantee. Keep each long array
    // and start's child lists in original order and audit overlaps separately.
    for (name, refs) in field(field(target, "structures")?, "References")? {
        let adjustment = adjustment(data, name)?;
        if adjustment == Adjustment::None {
            continue;
        }
        let Tag::LongArray(values) = refs else {
            return Err(format!("invalid references to {name}").into());
        };
        let mut seen = BTreeSet::new();
        for &value in values {
            let origin = unpack(value);
            if !seen.insert(origin) || (0..2).any(|i| origin[i].abs_diff(position[i]) > 8) {
                return Err(format!("invalid reference to {name} at {origin:?}").into());
            }
            let source = read(folder, origin)?;
            let starts = field(field(&source, "structures")?, "starts")?;
            let start = field(starts, name)?;
            if [integer(start, "ChunkX")?, integer(start, "ChunkZ")?] != origin {
                return Err(format!("start {name} stored under wrong origin {origin:?}").into());
            }
            let children = start
                .get("Children")
                .and_then(Tag::as_list)
                .ok_or("missing structure children")?;
            let mut group = Group::default();
            for child in children {
                let piece = child.as_compound().ok_or("malformed structure piece")?;
                group.add(window, piece, adjustment)?;
            }
            result.groups.push(group);
        }
    }
    Ok(result)
}

impl Group {
    fn add(&mut self, window: Window, piece: &Compound, adjustment: Adjustment) -> Result<()> {
        let Some(Tag::IntArray(bb)) = piece.get("BB") else {
            return Err("missing piece bounds".into());
        };
        let &[x, y, z, max_x, max_y, max_z] = bb.as_slice() else {
            return Err("expected six inclusive bounding coordinates".into());
        };
        let min = [x, y, z];
        let max = [max_x, max_y, max_z];
        let kind = piece
            .get("id")
            .and_then(Tag::as_str)
            .ok_or("missing piece ID")?;
        let jigsaw = kind == "minecraft:jigsaw";
        let delta = if jigsaw {
            integer(piece, "ground_level_delta")?
        } else {
            0
        };
        let rigid = Rigid::new(min, max, adjustment, delta)?;
        if !window.intersects(min, max) {
            return Ok(());
        }
        if !jigsaw {
            self.pieces.push(rigid);
            return Ok(());
        }
        match field(piece, "pool_element")?
            .get("projection")
            .and_then(Tag::as_str)
        {
            Some("rigid") => self.pieces.push(rigid),
            Some("terrain_matching") => (),
            _ => return Err("unsupported jigsaw projection".into()),
        }
        // A terrain-matching piece can still contribute junctions.
        let joints = piece
            .get("junctions")
            .and_then(Tag::as_list)
            .ok_or("missing junctions")?;
        for joint in joints {
            let data = joint.as_compound().ok_or("malformed jigsaw junction")?;
            let source = [
                integer(data, "source_x")?,
                integer(data, "source_ground_y")?,
                integer(data, "source_z")?,
            ];
            if window.interior(source) {
                self.junctions.push(source);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crabgen_nbt::TagType;

    #[test]
    fn signed_origins_and_selection_edges() {
        assert_eq!(unpack(-1), [-1, -1]);
        assert_eq!(unpack(-4_294_967_295), [1, -1]);
        let window = Window::new([-1, 0]);
        assert!(window.intersects([-32, 0, 0], [-28, 0, 3]));
        assert!(!window.intersects([-32, 0, 0], [-29, 0, 3]));
        assert!(window.interior([-27, -50, 26]));
        assert!(!window.interior([-28, -50, 26]));
        assert!(!window.interior([-27, 10, 27]));
    }

    fn piece(projection: &str) -> Compound {
        let pool = Compound::from([("projection".into(), Tag::String(projection.into()))]);
        let joints = [0, 1, 0, 27].map(|x| {
            Tag::Compound(Compound::from([
                ("source_x".into(), Tag::Int(x)),
                ("source_ground_y".into(), Tag::Int(68)),
                ("source_z".into(), Tag::Int(2)),
            ]))
        });
        Compound::from([
            ("id".into(), Tag::String("minecraft:jigsaw".into())),
            ("BB".into(), Tag::IntArray(vec![0, 64, 0, 5, 71, 5])),
            ("ground_level_delta".into(), Tag::Int(1)),
            ("pool_element".into(), Tag::Compound(pool)),
            (
                "junctions".into(),
                Tag::List(TagType::Compound, joints.into()),
            ),
        ])
    }

    #[test]
    fn matching_pieces_keep_junctions_and_repetitions() -> Result<()> {
        let window = Window::new([0, 0]);
        let mut group = Group::default();
        group.add(window, &piece("terrain_matching"), Adjustment::BeardThin)?;
        assert!(group.pieces.is_empty());
        let sources = [[0, 68, 2], [1, 68, 2], [0, 68, 2]];
        assert_eq!(group.junctions, sources);
        group.add(window, &piece("rigid"), Adjustment::BeardThin)?;
        assert_eq!(
            group.pieces,
            [Rigid::new(
                [0, 64, 0],
                [5, 71, 5],
                Adjustment::BeardThin,
                1
            )?]
        );
        assert_eq!(group.junctions, sources.repeat(2));
        Ok(())
    }

    #[test]
    fn rejects_bad_geometry_and_projection() {
        let window = Window::new([0, 0]);
        let mut group = Group::default();
        assert!(
            group
                .add(window, &piece("unknown"), Adjustment::BeardThin)
                .is_err()
        );
        let mut invalid = piece("rigid");
        invalid.insert("BB".into(), Tag::IntArray(vec![0, 1, 0, 1, 0, 1]));
        assert!(group.add(window, &invalid, Adjustment::BeardThin).is_err());
    }
}

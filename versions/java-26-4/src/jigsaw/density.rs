//! Reconstruct density inputs from linked, pre-placement pieces.

use super::{Error, Generated, Pos, validate};
use crate::{
    beardifier::{Adjustment, Beardifier, Rigid},
    pieces,
};
use crabgen_nbt::{Compound, Tag};

/// Select the jigsaw and stronghold terrain inputs for one absolute target chunk.
///
/// Supply the same halo as [`pieces::structures`]. Starts from other
/// families are ignored. Visit structure names in deterministic key order,
/// preserving the serialized reference, child and junction list order.
///
/// # Errors
///
/// Rejects malformed piece fields, inconsistent references, inverted boxes
/// and positions outside the normal world.
pub fn beardifier(chunk: [i32; 2], neighboring: &[Generated]) -> Result<Beardifier, Error> {
    validate(chunk)?;
    let data = pieces::structures(chunk, neighboring).map_err(|_| Error::Field("structures"))?;
    let refs = data["References"]
        .as_compound()
        .ok_or(Error::Field("References"))?;
    let mut inputs = Inputs {
        min: chunk.map(|n| n * 16 - 12),
        max: chunk.map(|n| n * 16 + 27),
        pieces: Vec::new(),
        junctions: Vec::new(),
    };
    for (name, links) in refs {
        let adjustment = match name.as_str() {
            "minecraft:trial_chambers" => Adjustment::Encapsulate,
            "minecraft:ancient_city" => Adjustment::BeardBox,
            "minecraft:trail_ruins" | "minecraft:stronghold" => Adjustment::Bury,
            "minecraft:pillager_outpost" => Adjustment::BeardThin,
            id if id.starts_with("minecraft:village_")
                || id.starts_with("minecraft:abandoned_camp_") =>
            {
                Adjustment::BeardThin
            }
            _ => continue,
        };
        let Tag::LongArray(links) = links else {
            return Err(Error::Field("References"));
        };
        for link in links {
            let [x0, x1, x2, x3, z0, z1, z2, z3] = link.to_le_bytes();
            let pos = [
                i32::from_le_bytes([x0, x1, x2, x3]),
                i32::from_le_bytes([z0, z1, z2, z3]),
            ];
            let source = neighboring
                .iter()
                .find(|s| s.chunk() == pos && s.structure() == name)
                .ok_or(Error::Field("start"))?;
            for child in source.children() {
                inputs.add(child, adjustment, name == "minecraft:stronghold")?;
            }
        }
    }
    Ok(Beardifier::new(inputs.pieces, inputs.junctions))
}

struct Inputs {
    min: [i32; 2],
    max: [i32; 2],
    pieces: Vec<Rigid>,
    junctions: Vec<Pos>,
}

impl Inputs {
    fn add(
        &mut self,
        piece: &Compound,
        adjustment: Adjustment,
        stronghold: bool,
    ) -> Result<(), Error> {
        let Some(Tag::IntArray(bb)) = piece.get("BB") else {
            return Err(Error::Field("BB"));
        };
        let &[x, y, z, max_x, max_y, max_z] = bb.as_slice() else {
            return Err(Error::Field("BB"));
        };
        if max_x < self.min[0] || x > self.max[0] || max_z < self.min[1] || z > self.max[1] {
            return Ok(());
        }
        // Stronghold rooms use ordinary piece boxes, with the ground
        // plane at the lower face and no connector junctions.
        if stronghold {
            self.pieces
                .push(Rigid::new([x, y, z], [max_x, max_y, max_z], adjustment, 0)?);
            return Ok(());
        }
        let projection = piece
            .get("pool_element")
            .and_then(Tag::as_compound)
            .and_then(|e| e.get("projection"))
            .and_then(Tag::as_str);
        match projection {
            Some("rigid") => self.pieces.push(Rigid::new(
                [x, y, z],
                [max_x, max_y, max_z],
                adjustment,
                integer(piece, "ground_level_delta")?,
            )?),
            Some("terrain_matching") => (),
            _ => return Err(Error::Field("projection")),
        }
        let joints = piece
            .get("junctions")
            .and_then(Tag::as_list)
            .ok_or(Error::Field("junctions"))?;
        for joint in joints {
            let entry = joint.as_compound().ok_or(Error::Field("junction"))?;
            let (x, z) = (integer(entry, "source_x")?, integer(entry, "source_z")?);
            if x > self.min[0] && x < self.max[0] && z > self.min[1] && z < self.max[1] {
                self.junctions
                    .push([x, integer(entry, "source_ground_y")?, z]);
            }
        }
        Ok(())
    }
}

fn integer(tag: &Compound, key: &'static str) -> Result<i32, Error> {
    tag.get(key).and_then(Tag::as_int).ok_or(Error::Field(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crabgen_nbt::TagType;

    #[test]
    fn ordinary_buried_room_uses_its_floor_without_junctions() {
        let mut inputs = Inputs {
            min: [-12; 2],
            max: [27; 2],
            pieces: vec![],
            junctions: vec![],
        };
        let piece = Compound::from([("BB".into(), Tag::IntArray(vec![-3, -15, -5, 4, 2, 5]))]);
        inputs.add(&piece, Adjustment::Bury, true).unwrap();
        assert_eq!(inputs.junctions, Vec::<[i32; 3]>::new());
        let sampler = Beardifier::new(inputs.pieces, inputs.junctions);
        assert_eq!(sampler.sample([0, -15, 0]).to_bits(), 1.0_f32.to_bits());
        assert_eq!(sampler.sample([0, 2, 0]).to_bits(), 0.0_f32.to_bits());
    }

    #[test]
    fn inclusive_piece_window_but_strict_junction_edges() {
        let mut inputs = Inputs {
            min: [-12; 2],
            max: [27; 2],
            pieces: Vec::new(),
            junctions: Vec::new(),
        };
        let junctions = [-12, -11, 26, 27].map(|x| {
            Tag::Compound(Compound::from([
                ("source_x".into(), Tag::Int(x)),
                ("source_z".into(), Tag::Int(0)),
                ("source_ground_y".into(), Tag::Int(10)),
            ]))
        });
        let mut piece = Compound::from([
            ("BB".into(), Tag::IntArray(vec![-12, 1, 0, -12, 33, 2])),
            ("ground_level_delta".into(), Tag::Int(1)),
            (
                "pool_element".into(),
                Tag::Compound(Compound::from([(
                    "projection".into(),
                    Tag::String("rigid".into()),
                )])),
            ),
            (
                "junctions".into(),
                Tag::List(TagType::Compound, Vec::from(junctions)),
            ),
        ]);
        inputs.add(&piece, Adjustment::BeardThin, false).unwrap();
        assert_eq!(inputs.pieces.len(), 1);
        assert_eq!(inputs.junctions, [[-11, 10, 0], [26, 10, 0]]);
        piece.insert(
            "pool_element".into(),
            Tag::Compound(Compound::from([(
                "projection".into(),
                Tag::String("terrain_matching".into()),
            )])),
        );
        inputs.add(&piece, Adjustment::BeardThin, false).unwrap();
        assert_eq!(inputs.pieces.len(), 1);
        assert_eq!(inputs.junctions.len(), 4);
        piece.insert("BB".into(), Tag::IntArray(vec![-13, 1, 0, -13, 33, 2]));
        inputs.add(&piece, Adjustment::BeardThin, false).unwrap();
        assert_eq!(inputs.junctions.len(), 4);
    }
}

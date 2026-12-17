//! Initial 26.4 mineshaft child compounds. Postprocessing can change flags.

use super::{
    Bounds, Kind, Network,
    network::{Direction, Piece, Shape},
    shifted,
};
use crabgen_nbt::{Compound, Tag, TagType};

impl Direction {
    fn index(self) -> i8 {
        match self {
            Self::South => 0,
            Self::West => 1,
            Self::North => 2,
            Self::East => 3,
        }
    }
}

fn box_tag(bounds: Bounds, shift: i32) -> Tag {
    let Bounds { min, max } = shifted(bounds, shift);
    Tag::IntArray([min, max].concat())
}

impl Network {
    pub(super) fn tags(&self, kind: Kind, shift: i32) -> Vec<Compound> {
        self.pieces
            .iter()
            .map(|piece| self.child(*piece, kind, shift))
            .collect()
    }

    fn child(&self, piece: Piece, kind: Kind, shift: i32) -> Compound {
        let mut tag = Compound::from([
            ("BB".into(), box_tag(piece.bounds, shift)),
            ("GD".into(), Tag::Int(piece.depth)),
            ("MST".into(), Tag::Int(i32::from(kind == Kind::Mesa))),
        ]);
        let (id, orientation) = match piece.shape {
            Shape::Room => {
                let entrances = self.entrances.iter().map(|&b| box_tag(b, shift)).collect();
                let element = if self.entrances.is_empty() {
                    TagType::End
                } else {
                    TagType::IntArray
                };
                tag.insert("Entrances".into(), Tag::List(element, entrances));
                ("msroom", -1)
            }
            Shape::Crossing { direction, upper } => {
                tag.insert("tf".into(), Tag::Byte(i8::from(upper)));
                tag.insert("D".into(), Tag::Byte(direction.index()));
                ("mscrossing", -1)
            }
            Shape::Corridor {
                direction,
                rails,
                spiders,
                sections,
            } => {
                tag.extend([
                    ("hr".into(), Tag::Byte(i8::from(rails))),
                    ("sc".into(), Tag::Byte(i8::from(spiders))),
                    ("hps".into(), Tag::Byte(0)),
                    ("Num".into(), Tag::Int(sections)),
                ]);
                ("mscorridor", direction.index())
            }
            Shape::Stairs(direction) => ("msstairs", direction.index()),
        };
        tag.insert("id".into(), Tag::String(format!("minecraft:{id}")));
        tag.insert("O".into(), Tag::Int(i32::from(orientation)));
        tag
    }
}

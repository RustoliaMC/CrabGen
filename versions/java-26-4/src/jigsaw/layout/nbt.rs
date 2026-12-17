//! Serialize stock pool pieces in acceptance order.

use super::{Bounds, Builder, Generated, Piece, Rotation};
use crabgen_nbt::{Compound, Tag, TagType};

impl Builder<'_> {
    pub(super) fn finish(self, chunk: [i32; 2], mut bounds: Bounds) -> Generated {
        let mut children = Vec::with_capacity(self.pieces.len());
        for piece in self.pieces {
            let area = piece.location.bounds;
            for i in 0..3 {
                bounds.min[i] = bounds.min[i].min(area.min[i]);
                bounds.max[i] = bounds.max[i].max(area.max[i]);
            }
            children.push(piece.tag(self.rule.dry));
        }
        // Every supported jigsaw family has a nonempty terrain adjustment.
        bounds.min = bounds.min.map(|v| v - 12);
        bounds.max = bounds.max.map(|v| v + 12);
        Generated::new(chunk, self.rule.name.clone(), bounds, children)
    }
}

impl Piece<'_> {
    fn tag(self, dry: bool) -> Compound {
        let at = self.location;
        let rotation = match at.rotation {
            Rotation::None => "NONE",
            Rotation::Clockwise90 => "CLOCKWISE_90",
            Rotation::Clockwise180 => "CLOCKWISE_180",
            Rotation::Counterclockwise90 => "COUNTERCLOCKWISE_90",
        };
        let kind = if self.junctions.is_empty() {
            TagType::End
        } else {
            TagType::Compound
        };
        let mut tag = Compound::from([
            ("id".into(), Tag::String("minecraft:jigsaw".into())),
            ("GD".into(), Tag::Int(0)),
            ("O".into(), Tag::Int(-1)),
            ("PosX".into(), Tag::Int(at.origin[0])),
            ("PosY".into(), Tag::Int(at.origin[1])),
            ("PosZ".into(), Tag::Int(at.origin[2])),
            ("ground_level_delta".into(), Tag::Int(at.ground)),
            (
                "BB".into(),
                Tag::IntArray([at.bounds.min, at.bounds.max].concat()),
            ),
            ("rotation".into(), Tag::String(rotation.into())),
            ("pool_element".into(), Tag::Compound(at.element.tag.clone())),
            ("junctions".into(), Tag::List(kind, self.junctions)),
        ]);
        if dry {
            tag.insert(
                "liquid_settings".into(),
                Tag::String("ignore_waterlogging".into()),
            );
        }
        tag
    }
}

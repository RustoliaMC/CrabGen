//! Serialize stock pool pieces in acceptance order.

use super::{Arc, Bounds, Builder, Child, Junction, Layout, Pos, Rotation};
use crabgen_nbt::{Compound, Tag, TagType};

impl Builder<'_> {
    pub(super) fn finish(self, point: Pos, mut bounds: Bounds) -> Layout {
        let mut children = Vec::with_capacity(self.pieces.len());
        for piece in self.pieces {
            let area = piece.location.bounds;
            for i in 0..3 {
                bounds.min[i] = bounds.min[i].min(area.min[i]);
                bounds.max[i] = bounds.max[i].max(area.max[i]);
            }
            let at = piece.location;
            children.push(Child {
                bounds: area,
                origin: at.origin,
                rotation: at.rotation,
                ground: at.ground,
                element: Arc::clone(&at.element.tag),
                rigid: at.element.rigid,
                junctions: piece.junctions,
            });
        }
        bounds.min = bounds.min.map(|v| v - self.rule.inflation());
        bounds.max = bounds.max.map(|v| v + self.rule.inflation());
        Layout {
            point,
            bounds,
            children,
            dry: self.rule.dry,
        }
    }
}

impl Layout {
    /// Materialize the pre-placement `Children` compounds in acceptance order.
    /// Typed geometry remains available for subsequent density requests.
    #[must_use]
    pub fn children(&self) -> Vec<Compound> {
        self.children
            .iter()
            .map(|piece| piece.tag(self.dry))
            .collect()
    }
}

impl Child {
    fn tag(&self, dry: bool) -> Compound {
        let rotation = match self.rotation {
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
            ("PosX".into(), Tag::Int(self.origin[0])),
            ("PosY".into(), Tag::Int(self.origin[1])),
            ("PosZ".into(), Tag::Int(self.origin[2])),
            ("ground_level_delta".into(), Tag::Int(self.ground)),
            (
                "BB".into(),
                Tag::IntArray([self.bounds.min, self.bounds.max].concat()),
            ),
            ("rotation".into(), Tag::String(rotation.into())),
            (
                "pool_element".into(),
                Tag::Compound(self.element.as_ref().clone()),
            ),
            (
                "junctions".into(),
                Tag::List(kind, self.junctions.iter().map(Junction::tag).collect()),
            ),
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

impl Junction {
    fn tag(&self) -> Tag {
        let [x, y, z] = self.source;
        let projection = if self.rigid {
            "rigid"
        } else {
            "terrain_matching"
        };
        Tag::Compound(Compound::from([
            ("source_x".into(), Tag::Int(x)),
            ("source_ground_y".into(), Tag::Int(y)),
            ("source_z".into(), Tag::Int(z)),
            ("delta_y".into(), Tag::Int(self.delta)),
            ("dest_proj".into(), Tag::String(projection.into())),
        ]))
    }
}

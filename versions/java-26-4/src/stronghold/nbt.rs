//! Start children before block placement or loot processing.

use super::geometry::{Kind, Piece};
use Kind::{
    Chest, Crossing, Filler, Five, Left, Library, Portal, Prison, Right, Stairs, Start, Straight,
    StraightStairs,
};
use crabgen_nbt::{Compound, Tag};

impl Piece {
    pub(super) fn tag(self, shift: i32) -> Compound {
        let name = match self.kind {
            Start => "shstart",
            Straight => "shs",
            Prison => "shph",
            Left => "shlt",
            Right => "shrt",
            Crossing => "shrc",
            StraightStairs => "shssd",
            Stairs => "shsd",
            Five => "sh5c",
            Chest => "shcc",
            Library => "shli",
            Portal => "shpr",
            Filler => "shfc",
        };
        let mut area = self.bounds;
        area.min[1] += shift;
        area.max[1] += shift;
        let mut tag = Compound::from([
            ("id".into(), Tag::String(format!("minecraft:{name}"))),
            ("BB".into(), Tag::IntArray([area.min, area.max].concat())),
            ("GD".into(), Tag::Int(self.entrance.depth)),
            ("O".into(), Tag::Int(self.entrance.facing.id())),
            ("EntryDoor".into(), Tag::String(self.door_type.into())),
        ]);
        let bit = |flag: bool| Tag::Byte(i8::from(flag));
        match self.kind {
            Stairs | Start => {
                tag.insert("Source".into(), bit(self.kind == Start));
            }
            Chest => {
                tag.insert("Chest".into(), bit(false));
            }
            Portal => {
                tag.insert("Mob".into(), bit(false));
            }
            Filler => {
                let steps = (area.max[0] - area.min[0]).min(area.max[2] - area.min[2]) + 1;
                tag.insert("Steps".into(), Tag::Int(steps));
            }
            Crossing => {
                tag.insert("Type".into(), Tag::Int(self.variant));
            }
            Library => {
                tag.insert("Tall".into(), bit(area.max[1] - area.min[1] >= 10));
            }
            Straight => {
                tag.insert("Left".into(), bit(self.branches[0]));
                tag.insert("Right".into(), bit(self.branches[1]));
            }
            Five => {
                for (field, on) in ["leftLow", "leftHigh", "rightLow", "rightHigh"]
                    .into_iter()
                    .zip(self.branches)
                {
                    tag.insert(field.into(), bit(on));
                }
            }
            Left | Right | Prison | StraightStairs => (),
        }
        tag
    }
}

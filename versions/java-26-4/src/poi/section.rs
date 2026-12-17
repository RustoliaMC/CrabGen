//! The point list follows the value stream of a fastutil short-key map.
//! The scan, collision probing, resize and output orders are all observable.

use super::Kind;
use crabgen_nbt::{Compound, Tag, TagType};

#[derive(Debug, Clone, Copy)]
struct Entry {
    key: u16,
    kind: Kind,
}

impl Entry {
    fn record(self, [x, y, z]: [i32; 3]) -> Tag {
        let pos = vec![
            x + i32::from(self.key >> 8),
            y + i32::from(self.key & 15),
            z + i32::from((self.key >> 4) & 15),
        ];
        let mut record = Compound::from([
            ("pos".into(), Tag::IntArray(pos)),
            ("type".into(), Tag::String(self.kind.name().into())),
        ]);
        let tickets = self.kind.tickets();
        if tickets > 0 {
            record.insert("free_tickets".into(), Tag::Int(tickets));
        }
        Tag::Compound(record)
    }

    fn insert(self, slots: &mut [Option<Self>]) {
        let h = u32::from(self.key).wrapping_mul(0x9e37_79b9);
        let hash = h ^ (h >> 16);
        // At most 4,096 points in a section require 8,192 buckets.
        let [low, high, ..] = hash.to_le_bytes();
        let mask = slots.len() - 1;
        let mut index = usize::from(u16::from_le_bytes([low, high])) & mask;
        while slots[index].is_some() {
            index = (index + 1) & mask;
        }
        slots[index] = Some(self);
    }
}

#[derive(Debug, Default)]
pub(super) struct Section {
    zero: Option<Entry>,
    slots: Vec<Option<Entry>>,
    count: usize,
}

impl Section {
    pub(super) fn add(&mut self, [x, y, z]: [u16; 3], kind: Kind) {
        let entry = Entry {
            key: (x << 8) | (z << 4) | y,
            kind,
        };
        if self.count == 0 {
            self.slots.resize(32, None);
        }
        if entry.key == 0 {
            self.zero = Some(entry);
        } else {
            entry.insert(&mut self.slots);
        }
        self.count += 1;
        if self.count > self.slots.len() * 3 / 4 {
            let mut next = vec![None; self.slots.len() * 2];
            // The resize walks old buckets backward. The value stream
            // later walks forward, after the separately held zero key.
            for occupied in self.slots.iter().rev().flatten() {
                occupied.insert(&mut next);
            }
            self.slots = next;
        }
    }

    pub(super) fn pack(self, base: [i32; 3]) -> Option<Tag> {
        if self.count == 0 {
            return None;
        }
        let mut points = Vec::with_capacity(self.count);
        for entry in self
            .zero
            .into_iter()
            .chain(self.slots.into_iter().flatten())
        {
            points.push(entry.record(base));
        }
        Some(Tag::Compound(Compound::from([
            ("Valid".into(), Tag::Byte(1)),
            ("Records".into(), Tag::List(TagType::Compound, points)),
        ])))
    }
}

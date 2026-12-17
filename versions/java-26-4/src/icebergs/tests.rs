mod replay;

use super::*;
use crate::decoration::{HeightSource, PlacementContext};
use std::collections::BTreeMap;

const AIR: StateId = StateId::new(0);
const WATER: StateId = StateId::new(1);
const PACKED_ICE: StateId = StateId::new(2);
const BLUE_ICE: StateId = StateId::new(3);

fn example() -> Icebergs {
    Icebergs {
        materials: Box::new([
            Material::Air,
            Material::Water,
            Material::Packed,
            Material::Blue,
            Material::SnowBlock,
        ]),
        air: AIR,
        water: WATER,
        packed: PACKED_ICE,
        blue: BLUE_ICE,
        snow: StateId::new(4),
    }
}

struct Patch<'a> {
    input: &'a dyn Fn(Pos) -> StateId,
    writes: BTreeMap<Pos, StateId>,
    events: Vec<(Pos, StateId)>,
}

impl<'a> Patch<'a> {
    fn new(input: &'a dyn Fn(Pos) -> StateId) -> Self {
        Self {
            input,
            writes: BTreeMap::new(),
            events: Vec::new(),
        }
    }
}

impl PlacementContext for Patch<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        Some(
            self.writes
                .get(&at)
                .copied()
                .unwrap_or_else(|| (self.input)(at)),
        )
    }
}

impl OreWorld for Patch<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        self.writes.insert(at, state);
        self.events.push((at, state));
        Ok(())
    }
}

#[test]
fn packed_ice_below_does_not_anchor_a_blue_patch() {
    let rules = example();
    let mut random = Random::new(Xoroshiro::new(-1));
    let mut world = Patch::new(&|[_, y, _]| if y == 60 { PACKED_ICE } else { WATER });
    assert!(
        !rules
            .place(&mut world, PATCH, [0, 61, 0], &mut random)
            .unwrap()
    );
    assert!(
        !rules
            .place(&mut world, PATCH, [0, 63, 0], &mut random)
            .unwrap()
    );
    assert_eq!(random.count(), 0);
    assert!(
        rules
            .place(&mut world, PATCH, [0, 59, 0], &mut random)
            .unwrap()
    );
    assert_eq!(world.events[0], ([0, 59, 0], BLUE_ICE));
    assert_eq!(random.count(), 1200);
}

#[test]
fn iceberg_resets_y_and_keeps_the_stream_for_each_material() {
    let rules = example();
    let mut first = Random::new(Xoroshiro::new(123));
    let mut second = first.clone();
    let input = |[_, y, _]: Pos| if y < 63 { WATER } else { AIR };
    let mut a = Patch::new(&input);
    let mut b = Patch::new(&input);
    assert!(
        rules
            .place(&mut a, PACKED, [-1, -64, 8], &mut first)
            .unwrap()
    );
    assert!(
        rules
            .place(&mut b, BLUE, [-1, 120, 8], &mut second)
            .unwrap()
    );
    assert_eq!(first.next_long(), second.next_long());
    assert!(a.events.iter().any(|(at, _)| at[1] < 63));
    for (_, state) in &mut a.events {
        if *state == PACKED_ICE {
            *state = BLUE_ICE;
        }
    }
    assert_eq!(a.events, b.events);
}

#[test]
fn invalid_origin_and_id_consume_no_draws() {
    let rules = example();
    let mut random = Random::new(Xoroshiro::new(0));
    let mut world = Patch::new(&|_| AIR);
    assert!(matches!(
        rules.place(&mut world, PACKED, [i32::MAX, 0, 0], &mut random),
        Err(Error::Origin(_))
    ));
    assert!(matches!(
        rules.place(&mut world, "minecraft:ice", [0; 3], &mut random),
        Err(Error::Feature(_))
    ));
    assert_eq!(random.count(), 0);
}

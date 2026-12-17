mod patches;
mod replay;

use super::*;
use crate::{
    decoration::{HeightSource, PlacementContext},
    deposits::Fluid,
    ores::OreWorld,
};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Write(Pos, StateId),
    Mark(Pos),
}

struct World<'a, F> {
    context: Option<&'a dyn PlacementContext>,
    input: F,
    writes: BTreeMap<Pos, StateId>,
    events: Vec<Event>,
}

impl<F: Fn(Pos) -> StateId> World<'_, F> {
    fn new(input: F) -> Self {
        Self {
            context: None,
            input,
            writes: BTreeMap::new(),
            events: Vec::new(),
        }
    }
}

impl<F: Fn(Pos) -> StateId> PlacementContext for World<'_, F> {
    fn biome(&self, at: Pos) -> Option<&str> {
        self.context?.biome(at)
    }
    fn height(&self, source: HeightSource, at: [i32; 2]) -> Option<i32> {
        self.context?.height(source, at)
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

impl<F: Fn(Pos) -> StateId> OreWorld for World<'_, F> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        assert!((-64..320).contains(&at[1]));
        self.writes.insert(at, state);
        self.events.push(Event::Write(at, state));
        Ok(())
    }
}

impl<F: Fn(Pos) -> StateId> DepositWorld for World<'_, F> {
    fn mark_postprocessing(&mut self, at: Pos) -> Result<(), deposits::Error> {
        self.events.push(Event::Mark(at));
        Ok(())
    }
    fn schedule_fluid_tick(&mut self, _: Pos, _: Fluid, _: u32) -> Result<(), deposits::Error> {
        panic!("multiface growth has no fluid tick callback")
    }
}

const AIR: StateId = StateId::new(0);
const STONE: StateId = StateId::new(1);
const WATER: StateId = StateId::new(2);
const FLOW: StateId = StateId::new(3);

fn sample() -> Multiface {
    let mut states = vec![State {
        kind: Kind::Air,
        mask: 0,
        attach: 0,
        full_collision: false,
        sturdy: 0,
        primary: [false; 2],
        growth: sculk::Growth::default(),
        vein_forbidden: false,
        vein_target: false,
    }];
    states.push(State {
        kind: Kind::Other,
        attach: 63,
        full_collision: true,
        sturdy: 63,
        primary: [true; 2],
        ..states[0]
    });
    states.push(State {
        kind: Kind::Source,
        mask: WATERLOGGED,
        ..states[0]
    });
    states.push(State {
        kind: Kind::Flowing,
        ..states[0]
    });
    let mut variants = |kind| {
        std::array::from_fn(|mask| {
            let id = StateId::new(u16::try_from(states.len()).unwrap());
            states.push(State {
                kind,
                mask: u8::try_from(mask).unwrap(),
                ..states[0]
            });
            id
        })
    };
    let lichen = Preset {
        kind: Kind::Lichen,
        chance: 0.5,
        directions: &[UP, NORTH, EAST, SOUTH, WEST],
        variants: variants(Kind::Lichen),
    };
    let vein = Preset {
        kind: Kind::Vein,
        chance: 1.0,
        directions: &[UP, DOWN, NORTH, EAST, SOUTH, WEST],
        variants: variants(Kind::Vein),
    };
    Multiface {
        states: states.into_boxed_slice(),
        lichen,
        sculk: sculk::Rules {
            dry: AIR,
            wet: WATER,
            solid: STONE,
            sensors: [AIR; 2],
            shriekers: [AIR; 2],
        },
        vein,
        vines: [10, 11, 12, 13, 14].map(StateId::new),
        void_air: AIR,
    }
}

#[test]
fn vine_keeps_first_attachment_and_never_uses_floor() {
    let rules = sample();
    let at = [-16, -30, 15];
    for mask in 0_u8..64 {
        let mut world = World::new(|pos| {
            if FACES
                .iter()
                .any(|f| f.offset(at) == pos && mask & f.bit() != 0)
            {
                STONE
            } else {
                AIR
            }
        });
        let expected = (mask & !1).trailing_zeros();
        assert_eq!(rules.vine(&mut world, at).unwrap(), expected < 6);
        if expected < 6 {
            let state = rules.vines[usize::try_from(expected - 1).unwrap()];
            assert_eq!(world.events, [Event::Write(at, state)]);
        } else {
            assert_eq!(world.events, []);
        }
    }
    let mut water = World::new(|pos| if pos == at { WATER } else { STONE });
    assert!(!rules.vine(&mut water, at).unwrap());
}

#[test]
fn spread_in_place_keeps_source_water_and_duplicate_marks() {
    let rules = sample();
    for (fluid, wet) in [(WATER, true), (FLOW, false)] {
        let mut world = World::new(|p| if p == [0; 3] { fluid } else { STONE });
        let mut random = Random::new(Xoroshiro::new(-1));
        assert!(rules.place(&mut world, VEIN, [0; 3], &mut random).unwrap());
        let [
            Event::Write(p, primary),
            Event::Mark(q),
            Event::Mark(r),
            Event::Write(s, spread),
        ] = world.events[..]
        else {
            panic!("unexpected trace {:?}", world.events)
        };
        assert_eq!([p, q, r, s], [[0; 3]; 4]);
        let initial = rules.states[usize::from(primary.get())].mask;
        let end = rules.states[usize::from(spread.get())].mask;
        assert_eq!(initial.count_ones(), 1 + u32::from(wet));
        assert_eq!(initial & WATERLOGGED != 0, wet);
        assert_eq!(initial & end, initial);
        assert_eq!((end ^ initial).count_ones(), 1);
        assert_eq!(random.count(), 11);
    }
}

#[test]
fn side_probes_use_the_original_origin() {
    let rules = sample();
    let mut random = Random::new(Xoroshiro::new(42));
    let mut world = World::new(|[x, _, _]| if x == 3 { STONE } else { AIR });
    assert!(
        !rules
            .place(&mut world, LICHEN, [0; 3], &mut random)
            .unwrap()
    );
    assert_eq!(world.events, vec![]);
    assert_eq!(random.count(), 20);
    assert!(
        rules
            .place(&mut world, LICHEN, [1, 0, 0], &mut random)
            .unwrap()
    );
    assert!(matches!(world.events[0], Event::Write([2, 0, 0], _)));
}

#[test]
fn unsupported_or_blocked_origins_consume_no_draws() {
    let rules = sample();
    let mut world = World::new(|_| STONE);
    let mut random = Random::new(Xoroshiro::new(0));
    assert!(
        !rules
            .place(&mut world, LICHEN, [0; 3], &mut random)
            .unwrap()
    );
    assert!(matches!(
        rules.place(&mut world, VEIN, [i32::MIN; 3], &mut random),
        Err(Error::Origin(_))
    ));
    assert!(matches!(
        rules.place(&mut world, "other", [0; 3], &mut random),
        Err(Error::Feature(_))
    ));
    assert_eq!(random.count(), 0);
    assert_eq!(world.events, vec![]);
}

#[test]
fn opposing_faces_share_axes_and_cancel_offsets() {
    for face in FACES {
        assert_eq!(face.opposite().offset(face.offset([1, 2, 3])), [1, 2, 3]);
        assert_eq!(face.0 / 2, face.opposite().0 / 2);
        assert_ne!(face, face.opposite());
    }
}

mod replay;
mod sulfur;

use super::*;
use crate::{
    decoration::{HeightSource, PlacementContext},
    deposits::Fluid,
    ores::OreWorld,
};
use std::collections::BTreeMap;

const ROCK: StateId = StateId::new(0);
const AIR: StateId = StateId::new(1);
const LAVA: StateId = StateId::new(2);
const FLOW: StateId = StateId::new(3);
const BEDROCK: StateId = StateId::new(4);

fn lake() -> Lake {
    Lake {
        states: states::States::from_test_flags(&[
            states::SOLID,
            states::AIR,
            states::LIQUID,
            states::LIQUID,
            states::SOLID,
        ]),
        protected: BTreeSet::from([BEDROCK]),
        unlined: BTreeSet::from([BEDROCK]),
        lava: Materials {
            fluid: LAVA,
            barrier: ROCK,
            forbidden_wall: None,
        },
        sulfur: Materials {
            fluid: LAVA,
            barrier: ROCK,
            forbidden_wall: Some(BEDROCK),
        },
        cave_air: AIR,
        void_air: AIR,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Write(Pos, StateId),
    Tick(Pos, StateId, u32),
    Mark(Pos),
}

struct World<'a, F> {
    context: Option<&'a dyn PlacementContext>,
    light: u8,
    input: F,
    writes: BTreeMap<Pos, StateId>,
    events: Vec<Event>,
}

impl<F: Fn(Pos) -> StateId> World<'_, F> {
    fn new(input: F) -> Self {
        Self {
            context: None,
            light: 0,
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
        panic!("lava lakes have no fluid tick callback")
    }
}

impl<F: Fn(Pos) -> StateId> LakeWorld for World<'_, F> {
    fn schedule_block_tick(&mut self, at: Pos, state: StateId, delay: u32) -> Result<(), Error> {
        self.events.push(Event::Tick(at, state, delay));
        Ok(())
    }
}

#[test]
fn sulfur_wall_predicate_runs_before_any_writes() {
    let lake = lake();
    let mut rng = Random::new(Xoroshiro::new(0));
    let mut blocked = World::new(|_| BEDROCK);
    assert!(
        !lake
            .fill(&mut blocked, [0, 64, 0], &mut rng, lake.sulfur)
            .unwrap()
    );
    assert_eq!(blocked.events, []);
    assert!(matches!(rng.count(), 49 | 61 | 73 | 85));
}

#[test]
fn early_rejections_and_lower_wall_checks_preserve_the_stream() {
    let lake = lake();
    let mut rng = Random::new(Xoroshiro::new(0));
    let mut blocked = World::new(|_| BEDROCK);
    assert!(!lake.place(&mut blocked, [0, -60, 0], &mut rng).unwrap());
    assert!(matches!(
        lake.place(&mut blocked, [i32::MAX, 0, 0], &mut rng),
        Err(Error::Origin(_))
    ));
    assert_eq!(rng.count(), 0);
    for (lower, upper) in [(AIR, ROCK), (FLOW, ROCK), (ROCK, LAVA)] {
        let mut world = World::new(|[_, y, _]| if y < 0 { lower } else { upper });
        let mut copy = rng.clone();
        assert!(!lake.place(&mut world, [0, 0, 0], &mut copy).unwrap());
        assert!(matches!(copy.count(), 49 | 61 | 73 | 85));
        assert_eq!(world.events, []);
    }
    let mut lava = World::new(|[_, y, _]| if y < 0 { LAVA } else { AIR });
    let mut copy = rng.clone();
    assert!(lake.place(&mut lava, [0, 0, 0], &mut copy).unwrap());
    assert!(lake.place(&mut blocked, [0, 0, 0], &mut rng).unwrap());
    assert_eq!(blocked.events, []);
    assert_eq!(copy.next_long(), rng.next_long());
}

#[test]
fn carving_ticks_and_marks_precede_barrier_writes() {
    let lake = lake();
    let mut world = World::new(|_| ROCK);
    let mut rng = Random::new(Xoroshiro::new(-1));
    assert!(lake.place(&mut world, [-2, 0, 3], &mut rng).unwrap());
    let mut wall = false;
    let mut ticks = 0;
    for (i, &event) in world.events.iter().enumerate() {
        match event {
            Event::Write(_, ROCK) => wall = true,
            Event::Write([x, y, z], AIR) => {
                assert!(!wall && y >= 0);
                let after = &world.events[i + 1..i + 4];
                assert_eq!(
                    after,
                    [
                        Event::Tick([x, y, z], AIR, 0),
                        Event::Mark([x, y + 1, z]),
                        Event::Mark([x, y + 2, z])
                    ]
                );
            }
            Event::Write([_, y, _], LAVA) => assert!(!wall && y < 0),
            Event::Tick(..) => ticks += 1,
            Event::Mark(_) => (),
            Event::Write(..) => panic!("unknown lake write"),
        }
    }
    assert!(wall && ticks > 0);
}

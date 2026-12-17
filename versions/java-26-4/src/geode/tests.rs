mod replay;

use super::*;
use crate::{
    decoration::{HeightSource, PlacementContext},
    ores::OreWorld,
};
use crabgen_worldgen::random::LegacyRandom;
use std::collections::{BTreeMap, BTreeSet};

struct World<'a> {
    input: &'a dyn Fn(Pos) -> StateId,
    biome: Option<&'a dyn Fn(Pos) -> &'a str>,
    writes: BTreeMap<Pos, StateId>,
    trace: Vec<String>,
    ticks: BTreeSet<(Pos, &'static str)>,
    stored: Vec<String>,
}

impl<'a> World<'a> {
    fn new(input: &'a dyn Fn(Pos) -> StateId) -> Self {
        Self {
            input,
            biome: None,
            writes: BTreeMap::new(),
            trace: Vec::new(),
            ticks: BTreeSet::new(),
            stored: Vec::new(),
        }
    }
}

impl PlacementContext for World<'_> {
    fn biome(&self, at: Pos) -> Option<&str> {
        Some((self.biome?)(at))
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

impl OreWorld for World<'_> {
    fn set_block(&mut self, at @ [x, y, z]: Pos, state: StateId) -> Result<(), ores::Error> {
        assert!((-64..320).contains(&y));
        self.writes.insert(at, state);
        self.trace
            .push(format!("write {x} {y} {z} {}", state.get()));
        Ok(())
    }
}

fn fluid_name(fluid: Fluid) -> &'static str {
    match fluid {
        Fluid::Water => "minecraft:water",
        Fluid::Lava => "minecraft:lava",
    }
}

impl DepositWorld for World<'_> {
    fn mark_postprocessing(&mut self, _: Pos) -> Result<(), deposits::Error> {
        panic!("geodes do not issue explicit postprocessing marks")
    }
    fn schedule_fluid_tick(
        &mut self,
        at @ [x, y, z]: Pos,
        fluid: Fluid,
        delay: u32,
    ) -> Result<(), deposits::Error> {
        assert_eq!(delay, 0);
        let kind = fluid_name(fluid);
        self.trace.push(format!("tick {x} {y} {z} {kind}"));
        if self.ticks.insert((at, kind)) {
            self.stored.push(format!("stored {x} {y} {z} {kind}"));
        }
        Ok(())
    }
}

const AIR: StateId = StateId::new(0);
const STONE: StateId = StateId::new(1);
const PROTECTED: StateId = StateId::new(2);

fn example() -> Geode {
    let stone = State {
        invalid: false,
        protected: false,
        fluid: None,
        waterlogged: None,
    };
    let air = State {
        invalid: true,
        waterlogged: Some(false),
        ..stone
    };
    let protected = State {
        protected: true,
        ..stone
    };
    let mut random = WorldgenRandom::new(LegacyRandom::new(0));
    Geode {
        noise: NormalNoise::parity(&mut random, -4, &[1.0]).unwrap(),
        states: Box::new([air, stone, protected]),
        materials: Materials {
            filling: AIR,
            alternate: STONE,
            inner: STONE,
            middle: STONE,
            outer: STONE,
            placements: [[[STONE; 2]; 6]; 4],
        },
        void_air: AIR,
        invalid_limit: 1,
        wall: [4, 6],
        crack_chance: 0.95,
        alternate_chance: 0.083,
    }
}

#[test]
fn invalid_center_aborts_before_second_offset_draw() {
    let geode = example();
    let mut world = World::new(&|_| AIR);
    let mut random = Random::new(Xoroshiro::new(0));
    assert!(matches!(
        geode.place(&mut world, [i32::MAX, 0, 0], &mut random),
        Err(Error::Origin(_))
    ));
    assert_eq!(random.count(), 0);
    assert!(!geode.place(&mut world, [0; 3], &mut random).unwrap());
    assert_eq!(random.count(), 11);
    assert_eq!(world.trace, [] as [String; 0]);
}

#[test]
fn protected_center_can_skip_all_writes_without_skipping_draws() {
    let geode = example();
    let mut protected = World::new(&|_| PROTECTED);
    let mut rock = World::new(&|_| STONE);
    let mut first = Random::new(Xoroshiro::new(2));
    let mut second = first.clone();
    assert!(geode.place(&mut protected, [0; 3], &mut first).unwrap());
    assert!(geode.place(&mut rock, [0; 3], &mut second).unwrap());
    assert_eq!(protected.trace, [] as [String; 0]);
    assert!(rock.writes.len() > 100);
    assert_eq!(first.count(), second.count());
    assert_eq!(first.next_long(), second.next_long());
}

#[test]
fn first_full_water_target_sets_the_source_flag_on_the_selected_face() {
    let mut geode = example();
    let mut states = geode.states.into_vec();
    for wet in [false, true] {
        states.push(State {
            fluid: Some(Fluid::Water),
            waterlogged: Some(wet),
            ..states[1]
        });
    }
    geode.states = states.into_boxed_slice();
    for orientations in &mut geode.materials.placements {
        orientations[2] = [StateId::new(5), StateId::new(6)];
    }
    let mut random = Random::new(Xoroshiro::new(42));
    for (id, expected) in [(3, 5), (4, 6)] {
        let input = |[_, _, z]: Pos| if z == 0 { STONE } else { StateId::new(id) };
        let mut world = World::new(&input);
        geode.crystal(&mut world, [0; 3], &mut random).unwrap();
        assert_eq!(
            world.writes,
            BTreeMap::from([([0, 0, -1], StateId::new(expected))])
        );
    }
    let mut blocked = World::new(&|_| STONE);
    geode.crystal(&mut blocked, [0; 3], &mut random).unwrap();
    assert_eq!(blocked.trace, [] as [String; 0]);
    assert_eq!(random.count(), 3);
}

#[test]
fn neighbor_order_keeps_down_up_north_south_west_east() {
    assert_eq!(
        neighbors([-1, 63, 16]).collect::<Vec<_>>(),
        [
            [-1, 62, 16],
            [-1, 64, 16],
            [-1, 63, 15],
            [-1, 63, 17],
            [-2, 63, 16],
            [0, 63, 16]
        ]
    );
}

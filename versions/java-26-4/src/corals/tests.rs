//! Ordered child placement checks for stock Java 26.4 corals.

use super::*;
use crate::{
    decoration::{HeightSource, Modifiers, PlacementContext},
    ores::{self, OreWorld},
    simple_blocks::{self, SimpleBlocks, SimpleWorld},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};

const ROOT: &str = "minecraft:warm_ocean_vegetation";
type ResultFlag = Result<bool, Box<dyn std::error::Error>>;

#[test]
fn rejection_stops_trunk_and_skips_all_arms() {
    for (shape, expected, count) in [(Shape::Tree, true, 1), (Shape::Claw, false, 0)] {
        let catalog = Corals(BTreeMap::from([("reef".into(), (shape, "block".into()))]));
        let mut rng = Random::new(Xoroshiro::new(42));
        let mut calls = 0;
        let result: Result<bool, Error> = catalog.place(
            &mut calls,
            "reef",
            [8, 42, -11],
            &mut rng,
            |calls, id, at, _| {
                *calls += 1;
                assert_eq!(id, "block");
                assert_eq!(at, [8, 42, -11]);
                Ok(false)
            },
        );
        assert_eq!((result.unwrap(), calls, rng.count()), (expected, 1, count));
    }
}

#[test]
fn rejects_unknown_ids_and_near_overflow_before_drawing() {
    let catalog = Corals(BTreeMap::from([(
        "reef".into(),
        (Shape::Tree, "block".into()),
    )]));
    let mut rng = Random::new(Xoroshiro::new(42));
    for (id, at) in [
        ("other", [0; 3]),
        ("reef", [i32::MIN, 0, 0]),
        ("reef", [0, i32::MAX, 0]),
    ] {
        let result: Result<bool, Error> =
            catalog.place(&mut (), id, at, &mut rng, |(), _, _, _| {
                panic!("unexpected write")
            });
        assert!(result.is_err());
    }
    assert_eq!(rng.count(), 0);
}

struct World<'a> {
    blocks: &'a BlockRegistry,
    biome: &'a str,
    origin: Pos,
    profile: i32,
    changed: BTreeMap<Pos, StateId>,
    writes: Vec<String>,
    region: Xoroshiro,
}

impl PlacementContext for World<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        Some(self.biome)
    }
    fn height(&self, source: HeightSource, _: [i32; 2]) -> Option<i32> {
        assert_eq!(source, HeightSource::OceanFloorWg);
        Some(48)
    }
    fn block(&self, at @ [x, y, z]: Pos) -> Option<StateId> {
        if let Some(id) = self.changed.get(&at) {
            return Some(*id);
        }
        let dx = x - self.origin[0];
        let dz = z - self.origin[2];
        let dy = y - 48;
        let radius = dx.abs().max(dz.abs());
        self.blocks.default_state(match self.profile {
            _ if dy < 0 => "sand",
            1 if dy > 1 => "air",
            2 if dy == 0 => "tube_coral",
            3 if dy == 0 => "stone",
            4 if dy == 3 || radius == 3 => "stone",
            5 if dy > 0 => "air",
            6 if dy == 0 && radius == 1 => "sea_pickle",
            7 if dy == 2 && (dx + dz) & 1 == 0 => "brain_coral_block",
            _ => "water",
        })
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at @ [x, y, z]: Pos, state: StateId) -> Result<(), ores::Error> {
        self.changed.insert(at, state);
        self.writes
            .push(format!("write {x} {y} {z} {}", state.get()));
        Ok(())
    }
}

impl SimpleWorld for World<'_> {
    fn region_bool(&mut self) -> Result<bool, simple_blocks::Error> {
        Ok(self.region.next_bool())
    }
    fn schedule_block_tick(
        &mut self,
        at: Pos,
        _: StateId,
        _: u32,
    ) -> Result<(), simple_blocks::Error> {
        Err(simple_blocks::Error::Tick(at))
    }
}

struct Fixture {
    blocks: BlockRegistry,
    modifiers: Modifiers,
    branches: Branches,
    simple: SimpleBlocks,
    corals: Corals,
}

impl Fixture {
    fn new() -> Self {
        let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
        let blocks = BlockRegistry::load(&data).unwrap();
        let modifiers = Modifiers::with_blocks(&data, &blocks).unwrap();
        let branches = Branches::load(&data, &blocks, &modifiers).unwrap();
        let simple = SimpleBlocks::load(&data, &blocks, &branches).unwrap();
        let corals = Corals::load(&branches).unwrap();
        assert_eq!(corals.0.len(), 10);
        Self {
            blocks,
            modifiers,
            branches,
            simple,
            corals,
        }
    }

    fn visit(&self, world: &mut World<'_>, id: &str, at: Pos, rng: &mut Random) -> ResultFlag {
        self.branches.visit(
            &self.modifiers,
            world,
            id,
            at,
            rng,
            |world, leaf, at, rng| -> ResultFlag {
                if !self.corals.supports(leaf.id) {
                    return Ok(leaf.kind == "minecraft:no_op"
                        || self.simple.place(world, leaf.id, at, rng)?);
                }
                self.corals
                    .place(world, leaf.id, at, rng, |world, child, at, rng| {
                        self.branches.visit_placed(
                            &self.modifiers,
                            world,
                            child,
                            at,
                            rng,
                            |world, leaf, at, rng| -> ResultFlag {
                                Ok(leaf.kind == "minecraft:no_op"
                                    || self.simple.place(world, leaf.id, at, rng)?)
                            },
                        )
                    })
            },
        )
    }

    fn slot(
        &self,
        world: &mut World<'_>,
        seed: i64,
        chunk: [i32; 2],
        rng: &mut Random,
    ) -> ResultFlag {
        let plan = self
            .modifiers
            .schedule()
            .plan(seed, chunk, [world.biome], false)?;
        let slot = plan.entries().find(|slot| slot.id == ROOT).unwrap();
        self.modifiers
            .visit(slot, chunk, rng, world, |world, id, at, rng| {
                self.visit(world, id, at, rng)
            })
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_CORALS generated with CoralVectors.java"]
fn stock_corals() {
    let fixture = Fixture::new();
    let path = std::env::var_os("CRABGEN_CORALS").unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    let mut rows = text.lines();
    let (mut direct, mut slots, mut successes, mut writes) = (0, 0, 0, 0);
    while let Some(header) = rows.next() {
        let fields: Vec<_> = header.split_whitespace().collect();
        let [mode, id, profile, seed, x, z] = fields.as_slice() else {
            panic!("{header}")
        };
        let seed = seed.parse().unwrap();
        let x: i32 = x.parse().unwrap();
        let z: i32 = z.parse().unwrap();
        let scale = if *mode == "slot" { 16 } else { 1 };
        let mut random = Random::new(Xoroshiro::new(seed));
        let mut world = World {
            blocks: &fixture.blocks,
            biome: id,
            origin: [x * scale, 48, z * scale],
            region: Xoroshiro::new(!seed),
            profile: profile.parse().unwrap(),
            changed: BTreeMap::new(),
            writes: Vec::new(),
        };
        let success = if *mode == "slot" {
            slots += 1;
            fixture.slot(&mut world, seed, [x, z], &mut random)
        } else {
            assert_eq!(*mode, "direct");
            direct += 1;
            let at = world.origin;
            fixture.visit(&mut world, id, at, &mut random)
        }
        .unwrap();
        successes += usize::from(success);
        writes += world.writes.len();
        for (i, write) in world.writes.iter().enumerate() {
            assert_eq!(write, rows.next().unwrap(), "{header} {i}");
        }
        let end = format!(
            "end {success} {} {} {}",
            random.count(),
            random.next_long(),
            world.region.next_long()
        );
        assert_eq!(end, rows.next().unwrap(), "{header}");
    }
    assert_eq!((direct, slots, successes, writes), (2240, 256, 2074, 40837));
}

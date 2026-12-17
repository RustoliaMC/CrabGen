//! Ordered block writes, postprocessing marks and fluid ticks.

use super::*;
use crate::decoration::{HeightSource, Modifiers, PlacementContext};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use std::collections::BTreeSet;

struct Region<'a> {
    blocks: &'a BlockRegistry,
    member: Option<&'a str>,
    material: &'a str,
    origin: Pos,
    overlay: BTreeMap<Pos, StateId>,
    events: Vec<String>,
}

impl Region<'_> {
    fn mixed([x, y, z]: Pos) -> &'static str {
        let band = (x + 3 * z).rem_euclid(12);
        match y {
            64 if band < 6 => "water",
            64.. => "air",
            63 if band >= 9 => "snow_block",
            63 if band >= 6 => "mud",
            60..=63 => "dirt",
            _ if band == 0 => "cave_air",
            ..0 => "stone",
            _ => "packed_ice",
        }
    }
}

impl PlacementContext for Region<'_> {
    fn biome(&self, [x, y, z]: Pos) -> Option<&str> {
        if (x + 3 * y - z).rem_euclid(5) == 0 {
            Some("minecraft:the_void")
        } else {
            self.member
        }
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        Some(64)
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        if let Some(id) = self.overlay.get(&at) {
            return Some(*id);
        }
        let [x, y, z] = at;
        let [ox, oy, oz] = self.origin;
        let dy = y - oy;
        let band = (x + 3 * z).rem_euclid(12);
        let name = match self.material {
            _ if !(-64..=319).contains(&y) => "void_air",
            "gaps" if dy == -1 && band < 6 => "air",
            "gaps" if dy == -1 => "cave_air",
            "gaps" if dy == 1 => "stone",
            "hollow" if at == self.origin || at == [ox, oy, oz - 1] => "air",
            "gaps" | "hollow" | "dirt" => "dirt",
            "clay" => "clay",
            "wet" if dy < 1 => "mud",
            "wet" if band < 6 => "water",
            "wet" => "air",
            "stone" if at == [ox + 1, oy, oz] => "air",
            "blocked" if at == [ox + 1, oy, oz] => "water",
            "stone" | "blocked" => "stone",
            "frozen" if at == [ox - 1, oy, oz] => "cave_air",
            "frozen" => "packed_ice",
            "mixed" => Self::mixed(at),
            _ => return None,
        };
        self.blocks.default_state(name)
    }
}

impl OreWorld for Region<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        let [x, y, z] = at;
        self.events
            .push(format!("write {x} {y} {z} {}", state.get()));
        self.overlay.insert(at, state);
        Ok(())
    }
}

impl DepositWorld for Region<'_> {
    fn mark_postprocessing(&mut self, [x, y, z]: Pos) -> Result<(), Error> {
        self.events.push(format!("mark {x} {y} {z}"));
        Ok(())
    }

    fn schedule_fluid_tick(
        &mut self,
        [x, y, z]: Pos,
        fluid: Fluid,
        delay: u32,
    ) -> Result<(), Error> {
        let name = match fluid {
            Fluid::Water => "water",
            Fluid::Lava => "lava",
        };
        self.events
            .push(format!("tick {x} {y} {z} minecraft:{name} {delay}"));
        Ok(())
    }
}

fn fixture() -> (BlockRegistry, Deposits) {
    use serde_json::json;
    let blocks = BlockRegistry::from_report(&json!({
        "minecraft:stone":{"states":[{"id":0,"default":true}]},
        "minecraft:air":{"states":[{"id":1,"default":true}]},
        "minecraft:dirt":{"states":[{"id":2,"default":true}]},
        "minecraft:clay":{"states":[{"id":3,"default":true}]},
        "minecraft:cave_air":{"states":[{"id":4,"default":true}]},
        "minecraft:water":{"states":[{"id":5,"default":true}]},
        "minecraft:void_air":{"states":[{"id":6,"default":true}]},
        "minecraft:sandstone":{"states":[{"id":7,"default":true}]},
        "minecraft:sand":{"states":[{"id":8,"default":true}]},
    }))
    .unwrap();
    let solid = states::SOLID;
    let air = states::AIR;
    let states = states::States::from_test_flags(&[
        solid,
        air,
        solid,
        solid,
        air,
        states::WATER_SOURCE,
        air,
        solid,
        solid,
    ]);
    let disk = Feature::Disk(Disk {
        radius: [0, 0],
        half_height: 2,
        targets: vec![StateId::new(2), StateId::new(3)],
        provider: Provider::Support {
            air: StateId::new(1),
            stable: StateId::new(7),
            falling: StateId::new(8),
        },
    });
    let spring = Feature::Spring(Spring {
        fluid: Fluid::Water,
        block: StateId::new(5),
        valid: vec![StateId::new(0), StateId::new(2)],
    });
    let features = BTreeMap::from([("disk".to_owned(), disk), ("spring".to_owned(), spring)]);
    (
        blocks,
        Deposits {
            features,
            states,
            void_air: StateId::new(6),
        },
    )
}

fn example<'a>(blocks: &'a BlockRegistry, material: &'a str) -> Region<'a> {
    Region {
        blocks,
        material,
        member: None,
        origin: [0; 3],
        overlay: BTreeMap::new(),
        events: Vec::new(),
    }
}

#[test]
fn disk_marks_non_air_above_each_contiguous_run() {
    let (blocks, deposits) = fixture();
    let mut world = example(&blocks, "gaps");
    let mut random = WorldgenRandom::new(Xoroshiro::new(123));
    assert!(
        deposits
            .place(&mut world, "disk", [0; 3], &mut random)
            .unwrap()
    );
    assert_eq!(
        world.events,
        [
            "write 0 2 0 8",
            "mark 0 3 0",
            "mark 0 4 0",
            "write 0 0 0 7",
            "mark 0 1 0",
            "mark 0 2 0",
            "write 0 -2 0 8"
        ]
    );
    assert_eq!(random.count(), 1);
}

#[test]
fn spring_requires_one_air_neighbor_and_valid_floor_and_ceiling() {
    let (blocks, deposits) = fixture();
    let mut random = WorldgenRandom::new(Xoroshiro::new(123));
    for material in ["stone", "hollow"] {
        let mut world = example(&blocks, material);
        assert!(
            deposits
                .place(&mut world, "spring", [0; 3], &mut random)
                .unwrap()
        );
        assert_eq!(
            world.events,
            ["write 0 0 0 5", "tick 0 0 0 minecraft:water 0"]
        );
        assert!(
            !deposits
                .place(&mut world, "spring", [0; 3], &mut random)
                .unwrap()
        );
    }
    for material in ["blocked", "dirt", "gaps"] {
        let mut world = example(&blocks, material);
        assert!(
            !deposits
                .place(&mut world, "spring", [0; 3], &mut random)
                .unwrap()
        );
        assert_eq!(world.events, [] as [String; 0]);
    }
    assert_eq!(random.count(), 0);
}

#[test]
fn unavailable_positions_are_not_treated_as_air() {
    let (blocks, deposits) = fixture();
    let mut random = WorldgenRandom::new(Xoroshiro::new(123));
    let mut world = example(&blocks, "missing");
    assert!(matches!(
        deposits.place(&mut world, "spring", [0; 3], &mut random),
        Err(Error::Read([0, 1, 0]))
    ));
    assert!(matches!(
        deposits.place(&mut world, "disk", [i32::MAX; 3], &mut random),
        Err(Error::Origin(_))
    ));
    assert!(matches!(
        deposits.place(&mut world, "unknown", [0; 3], &mut random),
        Err(Error::Unknown(_))
    ));
    assert_eq!(random.count(), 0);
}

#[derive(Default)]
struct Results {
    calls: usize,
    successes: usize,
    writes: usize,
    marks: usize,
    ticks: usize,
    covered: BTreeSet<String>,
}

impl Results {
    fn compare(
        &mut self,
        world: &mut Region<'_>,
        lines: &mut std::str::Lines<'_>,
        id: &str,
        success: bool,
        rng: &mut WorldgenRandom<Xoroshiro>,
        start: i32,
    ) {
        self.calls += 1;
        self.successes += usize::from(success);
        if success {
            self.covered.insert(id.to_owned());
        }
        for event in world.events.drain(..) {
            assert_eq!(event, lines.next().unwrap(), "{id}");
            self.writes += usize::from(event.starts_with("write "));
            self.marks += usize::from(event.starts_with("mark "));
            self.ticks += usize::from(event.starts_with("tick "));
        }
        let end = format!("end {success} {} {}", rng.count() - start, rng.next_long());
        assert_eq!(end, lines.next().unwrap(), "{id}");
    }

    fn totals(&self) -> [usize; 6] {
        [
            self.calls,
            self.successes,
            self.writes,
            self.marks,
            self.ticks,
            self.covered.len(),
        ]
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_DEPOSITS from DepositVectors.java"]
fn stock_deposits() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let deposits = Deposits::load(&data, &blocks).unwrap();
    let modifiers = Modifiers::with_blocks(&data, &blocks).unwrap();
    let names = data
        .json("data/minecraft/tags/worldgen/biome/is_overworld.json")
        .unwrap();
    let names = names["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap());
    let text = std::fs::read_to_string(std::env::var_os("CRABGEN_DEPOSITS").unwrap()).unwrap();
    let mut lines = text.lines();
    let mut direct = Results::default();
    let mut chains = Results::default();
    let mut chunks = 0;
    while let Some(header) = lines.next() {
        let mut fields = header.split_ascii_whitespace();
        let mut world = Region {
            blocks: &blocks,
            member: None,
            material: "mixed",
            origin: [0; 3],
            overlay: BTreeMap::new(),
            events: Vec::new(),
        };
        if fields.next() == Some("attempt") {
            let id = fields.next().unwrap();
            world.material = fields.next().unwrap();
            let seed = fields.next().unwrap().parse().unwrap();
            let origin = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
            world.origin = origin;
            let mut random = WorldgenRandom::new(Xoroshiro::new(seed));
            let success = deposits.place(&mut world, id, origin, &mut random).unwrap();
            direct.compare(&mut world, &mut lines, id, success, &mut random, 0);
            continue;
        }
        assert!(header.starts_with("chunk "));
        let seed = fields.next().unwrap().parse().unwrap();
        let chunk = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
        let plan = modifiers
            .schedule()
            .plan(seed, chunk, names.clone(), false)
            .unwrap();
        let mut random = WorldgenRandom::new(Xoroshiro::new(0));
        chunks += 1;
        for slot in plan
            .entries()
            .filter(|e| deposits.supports(modifiers.configured_id(e.id).unwrap()))
        {
            let mut fields = lines.next().unwrap().split_ascii_whitespace();
            assert_eq!(fields.next(), Some("slot"));
            assert_eq!(fields.next(), Some(slot.id));
            world.member = fields.next();
            let start = random.count();
            let success = modifiers
                .visit(
                    slot,
                    chunk,
                    &mut random,
                    &mut world,
                    |world, id, at, rng| deposits.place(world, id, at, rng),
                )
                .unwrap();
            chains.compare(&mut world, &mut lines, slot.id, success, &mut random, start);
        }
    }
    assert_eq!(chunks, 32);
    assert_eq!(direct.totals(), [576, 185, 18_443, 9804, 39, 8]);
    assert_eq!(chains.totals(), [256, 147, 5631, 2979, 249, 8]);
}

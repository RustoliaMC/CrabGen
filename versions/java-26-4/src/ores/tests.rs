//! Stock ordered reads and writes against a deterministic block view.

use super::*;
use crate::decoration::{HeightSource, Modifiers};
use crabgen_data::{DataPack, blocks::BlockRegistry};

#[test]
fn scattered_offsets_round_java_ties() {
    assert_eq!(round_axis(-0.5), 0);
    assert_eq!(round_axis(0.5), 1);
    assert_eq!(round_axis(0.5_f32.next_down()), 0);
    assert_eq!(round_axis(-1.5), -1);
}

struct Region<'a> {
    registry: &'a BlockRegistry,
    profile: &'a str,
    member: Option<&'a str>,
    changed: BTreeMap<Pos, StateId>,
    trace: Vec<(Pos, StateId)>,
}

impl PlacementContext for Region<'_> {
    fn biome(&self, [x, y, z]: Pos) -> Option<&str> {
        if (x + 3 * y - z).rem_euclid(5) == 0 {
            Some("minecraft:the_void")
        } else {
            self.member
        }
    }

    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        assert_eq!(source, HeightSource::OceanFloorWg);
        Some(match self.profile {
            "low" => -64,
            "mixed" => 65 + (3 * x - z).rem_euclid(6),
            _ => 320,
        })
    }

    fn block(&self, at: Pos) -> Option<StateId> {
        if let Some(&value) = self.changed.get(&at) {
            return Some(value);
        }
        let [x, y, z] = at;
        let name = match self.profile {
            _ if !(-64..=319).contains(&y) => "void_air",
            "stone" | "tuff" => self.profile,
            "deep" => "deepslate",
            "ice" => "packed_ice",
            "nether" => "netherrack",
            "low" => "air",
            "read_only" => "stone",
            "mixed" => match (3 * x + 5 * y + 7 * z).rem_euclid(13) {
                0 => "cave_air",
                1 => "water",
                2 => "tuff",
                3 => "packed_ice",
                4 => "deepslate",
                5 => "netherrack",
                6 => "calcite",
                _ => "stone",
            },
            _ => return None,
        };
        self.registry.default_state(name)
    }
}

impl OreWorld for Region<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), Error> {
        if self.profile == "read_only" {
            return Err(Error::Write(at));
        }
        self.changed.insert(at, state);
        self.trace.push((at, state));
        Ok(())
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_ORES from OreVectors.java"]
fn stock_ores() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let ores = Ores::load(&data, &blocks).unwrap();
    let transcript = std::fs::read_to_string(std::env::var_os("CRABGEN_ORES").unwrap()).unwrap();
    let mut lines = transcript.lines();
    let mut counts = [0; 3];
    let mut covered = std::collections::BTreeSet::new();
    while let Some(header) = lines.next() {
        let mut fields = header.split_ascii_whitespace();
        assert_eq!(fields.next(), Some("attempt"));
        let id = fields.next().unwrap();
        let profile = fields.next().unwrap();
        let seed = fields.next().unwrap().parse().unwrap();
        let at = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
        let mut random = Random::new(Xoroshiro::new(seed));
        let mut world = Region {
            registry: &blocks,
            profile,
            member: None,
            changed: BTreeMap::new(),
            trace: Vec::new(),
        };
        assert!(ores.supports(id));
        let success = ores.place(&mut world, id, at, &mut random).unwrap();
        counts[0] += 1;
        counts[1] += usize::from(success);
        for ([x, y, z], state) in world.trace {
            let row = format!("write {x} {y} {z} {}", state.get());
            assert_eq!(row, lines.next().unwrap(), "{header}");
            counts[2] += 1;
            covered.insert(id);
        }
        let row = format!("end {success} {} {}", random.count(), random.next_long());
        assert_eq!(row, lines.next().unwrap(), "{header}");
    }
    assert_eq!(covered.len(), 35);
    assert_eq!(ores.features.len(), 35);
    assert_eq!(counts, [3430, 1467, 192_919]);
}

fn minimal() -> BlockRegistry {
    BlockRegistry::from_report(&serde_json::json!({
        "minecraft:stone":{"states":[{"id":0,"default":true}]},
        "minecraft:iron_ore":{"states":[{"id":1,"default":true}]},
        "minecraft:air":{"states":[{"id":2,"default":true}]},
    }))
    .unwrap()
}

#[test]
fn repeated_positions_consult_live_state_and_keep_column_order() {
    let registry = minimal();
    let ores = config::example(&registry);
    let mut world = Region {
        registry: &registry,
        profile: "stone",
        member: None,
        changed: BTreeMap::new(),
        trace: Vec::new(),
    };
    let mut random = Random::new(Xoroshiro::new(99));
    assert!(
        ores.place(&mut world, "regular", [0, 0, 0], &mut random)
            .unwrap()
    );
    let count = world.trace.len();
    assert!(count > 0);
    let columns = world.trace.iter().map(|([x, y, z], _)| (*x, *z, *y));
    assert!(columns.is_sorted());
    assert!(world.trace.iter().any(|([x, _, _], _)| *x < 0));
    random.set_seed(99);
    assert!(
        !ores
            .place(&mut world, "regular", [0, 0, 0], &mut random)
            .unwrap()
    );
    assert_eq!(world.trace.len(), count);
}

#[test]
fn height_culling_and_scattered_success_have_distinct_draw_counts() {
    let registry = minimal();
    let ores = config::example(&registry);
    let mut world = Region {
        registry: &registry,
        profile: "low",
        member: None,
        changed: BTreeMap::new(),
        trace: Vec::new(),
    };
    let mut random = Random::new(Xoroshiro::new(123));
    assert!(
        !ores
            .place(&mut world, "regular", [0, 0, 0], &mut random)
            .unwrap()
    );
    assert_eq!(random.count(), 3);
    let count = random.clone().next_int_bound(65).unwrap();
    assert!(
        ores.place(&mut world, "scatter", [0, 0, 0], &mut random)
            .unwrap()
    );
    assert_eq!(random.count(), 4 + 6 * count);
    assert_eq!(world.trace, [] as [(Pos, StateId); 0]);
}

#[test]
fn invalid_attempts_and_missing_world_data_are_errors() {
    let registry = minimal();
    let ores = config::example(&registry);
    let mut world = Region {
        registry: &registry,
        profile: "missing",
        member: None,
        changed: BTreeMap::new(),
        trace: Vec::new(),
    };
    let mut random = Random::new(Xoroshiro::new(123));
    assert!(matches!(
        ores.place(&mut world, "unknown", [0, 0, 0], &mut random),
        Err(Error::Unknown(_))
    ));
    assert!(matches!(
        ores.place(&mut world, "regular", [i32::MAX, 0, 0], &mut random),
        Err(Error::Origin(_))
    ));
    assert_eq!(random.count(), 0);
    assert!(matches!(
        ores.place(&mut world, "regular", [0, 0, 0], &mut random),
        Err(Error::Read(_))
    ));
    world.profile = "read_only";
    assert!(matches!(
        ores.place(&mut world, "regular", [0, 0, 0], &mut random),
        Err(Error::Write(_))
    ));
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_ORE_CHAINS from OreVectors.java --chains"]
fn stock_ore_chains() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let ores = Ores::load(&data, &blocks).unwrap();
    let modifiers = Modifiers::with_blocks(&data, &blocks).unwrap();
    let names = data
        .json("data/minecraft/tags/worldgen/biome/is_overworld.json")
        .unwrap();
    let names = names["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap());
    let transcript =
        std::fs::read_to_string(std::env::var_os("CRABGEN_ORE_CHAINS").unwrap()).unwrap();
    let mut lines = transcript.lines();
    let mut counts = [0; 6];
    while let Some(header) = lines.next() {
        let mut fields = header.split_ascii_whitespace();
        assert_eq!(fields.next(), Some("chunk"));
        let seed = fields.next().unwrap().parse().unwrap();
        let chunk = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
        let plan = modifiers
            .schedule()
            .plan(seed, chunk, names.clone(), false)
            .unwrap();
        let mut world = Region {
            registry: &blocks,
            profile: "mixed",
            member: None,
            changed: BTreeMap::new(),
            trace: Vec::new(),
        };
        let mut random = Random::new(Xoroshiro::new(0));
        counts[0] += 1;
        for slot in plan
            .entries()
            .filter(|e| ores.supports(modifiers.configured_id(e.id).unwrap()))
        {
            let mut fields = lines.next().unwrap().split_ascii_whitespace();
            assert_eq!(fields.next(), Some("slot"));
            assert_eq!(fields.next(), Some(slot.id));
            world.member = fields.next();
            let start = random.count();
            let before = world.changed.len();
            let success = modifiers
                .visit(
                    slot,
                    chunk,
                    &mut random,
                    &mut world,
                    |world, id, at, rng| ores.place(world, id, at, rng),
                )
                .unwrap();
            counts[1] += 1;
            counts[2] += usize::from(success);
            counts[5] += world.trace.len() - (world.changed.len() - before);
            for ([x, y, z], state) in world.trace.drain(..) {
                let row = format!("write {x} {y} {z} {}", state.get());
                assert_eq!(row, lines.next().unwrap(), "{header} {}", slot.id);
                counts[3] += 1;
                counts[4] += usize::from([x.div_euclid(16), z.div_euclid(16)] != chunk);
            }
            let draws = random.count() - start;
            let row = format!("end {success} {draws} {}", random.next_long());
            assert_eq!(row, lines.next().unwrap(), "{header} {}", slot.id);
        }
    }
    assert_eq!(counts, [8, 280, 205, 55_853, 14_274, 4206]);
}

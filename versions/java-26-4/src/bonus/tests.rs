use super::*;
use crate::{decoration::PlacementContext, flat::Flat, neighborhood::Features, terrain::Terrain};
use crabgen_nbt::{Compound, Limits, Tag, decode};
use std::{cell::RefCell, env, fs};

#[test]
fn first_vanilla_pair_and_loot_seed() {
    let mut stream = LegacyRandom::new(-8_392_244);
    let xs = shuffle(-23, &mut stream).unwrap();
    let zs = shuffle(24, &mut stream).unwrap();
    assert_eq!([xs[0], zs[0]], [-353, 391]);
    assert_eq!(stream.next_long(), 1_712_511_888_644_808_501);
    assert_eq!(stream.next_long(), 7_698_465_109_762_106_779);
    assert!(shuffle(i32::MAX, &mut stream).is_err());
}

#[test]
fn separate_replay_key_per_spawn() {
    let mut first = random(12345, [-377, 82, 1]);
    let mut repeated = random(12345, [-377, 82, 1]);
    let at_other = random(12345, [-377, 82, 2]).next_long();
    let other_seed = random(12346, [-377, 82, 1]).next_long();
    let n = first.next_long();
    assert_eq!(n, repeated.next_long());
    assert_ne!(n, at_other);
    assert_ne!(n, other_seed);
}

struct World<'a> {
    mode: i32,
    blocks: &'a BlockRegistry,
    columns: RefCell<Vec<i32>>,
    writes: Vec<i32>,
    loot: Option<i64>,
}

impl World<'_> {
    fn top(&self) -> i32 {
        match self.mode {
            4 => -60,
            5 => 320,
            _ => 79,
        }
    }

    fn name(&self, [x, y, z]: Pos) -> &'static str {
        if y == self.top() - 1 {
            if matches!(self.mode, 0 | 4) {
                return "grass_block";
            }
            return match (3 * x + z).rem_euclid(7) {
                0 => "air",
                1 => "oak_fence",
                2 => "iron_bars",
                3 => "oak_leaves",
                4 => "stone_slab",
                5 => "water",
                _ => "stone",
            };
        }
        if self.mode == 1 && y == self.top() {
            return match (x + 5 * z).rem_euclid(7) {
                0 => "dandelion",
                1 => "snow",
                2 => "short_grass",
                _ => "spruce_leaves",
            };
        }
        if self.mode == 3 || (self.mode == 2 && (x & 15) + 16 * (z & 15) != 15) {
            "oak_leaves"
        } else {
            "air"
        }
    }
}

impl PlacementContext for World<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, kind: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        assert_eq!(kind, HeightSource::Live(Kind::MotionBlockingNoLeaves));
        self.columns.borrow_mut().push((x & 15) + 16 * (z & 15));
        Some(self.top())
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        self.blocks.default_state(self.name(at))
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at: Pos, id: StateId) -> Result<(), ores::Error> {
        if !self.writes.is_empty() {
            assert!(self.loot.is_some());
        }
        self.writes.extend(at);
        self.writes.push(i32::from(id.get()));
        Ok(())
    }
}

fn data() -> DataPack {
    DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap()
}

fn fixture() -> Compound {
    let bytes = fs::read(env::var_os("CRABGEN_BONUS").unwrap()).unwrap();
    decode(&bytes, Limits::default()).unwrap().root
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_BONUS from BonusVectors"]
fn all_block_predicates() {
    let data = data();
    let blocks = BlockRegistry::load(&data).unwrap();
    let chest = BonusChest::new(&data, &blocks).unwrap();
    let root = fixture();
    let Tag::ByteArray(flags) = &root["flags"] else {
        panic!("flags")
    };
    assert_eq!(flags.len(), 37_840);
    assert_eq!(chest.states.len(), flags.len());
    let mut mismatches = 0;
    for (index, (&expected, info)) in flags.iter().zip(&chest.states).enumerate() {
        let actual = u8::from(info.available) + 2 * u8::from(info.supports);
        if actual != expected & 3 {
            if mismatches < 10 {
                let id = StateId::new(u16::try_from(index).unwrap());
                let state = blocks.state(id).unwrap();
                eprintln!("{id:?} {} {actual} expected {}", state.name(), expected & 3);
            }
            mismatches += 1;
        }
    }
    assert_eq!(mismatches, 0);
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_BONUS from BonusVectors"]
fn stock_search_and_writes() {
    let data = data();
    let blocks = BlockRegistry::load(&data).unwrap();
    let chest = BonusChest::new(&data, &blocks).unwrap();
    let mut counts = (0, 0, 0, 0);
    for input in fixture()["rows"].as_list().unwrap() {
        let row = input.as_compound().unwrap();
        let Tag::IntArray(spawn) = &row["spawn"] else {
            panic!("spawn")
        };
        let chunk = [spawn[0] >> 4, spawn[2] >> 4];
        let mut stream = LegacyRandom::new(row["seed"].as_long().unwrap());
        let mut world = World {
            mode: row["mode"].as_int().unwrap(),
            blocks: &blocks,
            columns: RefCell::default(),
            writes: Vec::new(),
            loot: None,
        };
        let result = chest
            .place(&mut world, chunk, &mut stream, |w, at, seed| {
                assert_eq!(w.writes[..3], at);
                w.loot = Some(seed);
            })
            .unwrap();
        counts.0 += 1;
        counts.1 += world.columns.borrow().len();
        counts.2 += world.writes.len() / 4;
        counts.3 += usize::from(result.is_some());
        assert_eq!(result.as_ref().map(|p| p.loot_seed), world.loot);
        assert_eq!(row.get("loot").and_then(Tag::as_long), world.loot);
        if let Some(placed) = result {
            assert_eq!(row["table"].as_str(), Some(LOOT));
            assert_eq!(placed.torches.len() + 1, world.writes.len() / 4);
        }
        assert_eq!(
            row["accepted"],
            Tag::Byte(i8::from(world.loot.is_some() || world.top() == 320))
        );
        assert_eq!(row["columns"], Tag::IntArray(world.columns.into_inner()));
        assert_eq!(row["writes"], Tag::IntArray(world.writes));
        assert_eq!(row["next"], Tag::Long(stream.next_long()));
    }
    assert_eq!(counts, (384, 26_101, 984, 256));
}

#[test]
#[ignore = "requires CRABGEN_DATA"]
fn superflat_live_window_and_neighbor_torch() {
    let data = data();
    let source = Terrain::overworld(&data, 12345).unwrap();
    let flat = Flat::overworld(&data, source.blocks(), source.biomes()).unwrap();
    let features = Features::superflat(&data, &source).unwrap();
    let bonus = BonusChest::new(&data, source.blocks()).unwrap();
    let mut chunks = Vec::new();
    for z in 23..=25 {
        for x in -24..=-22 {
            chunks.push(
                features
                    .prepare(flat.generate_terrain([x, z]).unwrap())
                    .unwrap(),
            );
        }
    }
    let mut stream = LegacyRandom::new(-8_392_244);
    let refs = chunks.iter_mut().collect::<Vec<_>>().try_into().unwrap();
    let placed = features
        .place_bonus(&bonus, refs, [-364, -60, 397], &mut stream)
        .unwrap()
        .unwrap();
    assert_eq!(placed.at, [-353, -60, 391]);
    assert_eq!(
        placed.torches,
        [
            [-353, -60, 390],
            [-352, -60, 391],
            [-353, -60, 392],
            [-354, -60, 391],
        ]
    );
    let tag = &chunks[4].block_entities()[&placed.at];
    assert_eq!(tag["LootTable"].as_str(), Some(LOOT));
    assert_eq!(tag["LootTableSeed"].as_long(), Some(placed.loot_seed));
    assert_eq!(
        chunks[4]
            .live()
            .get(Kind::WorldSurface)
            .first_available(15, 7),
        Some(-59)
    );
    assert_eq!(
        chunks[5]
            .live()
            .get(Kind::WorldSurface)
            .first_available(0, 7),
        Some(-59)
    );
    assert_eq!(chunks[5].terrain().blocks[4 * 256 + 7 * 16], bonus.torch);
}

use super::*;
use crate::{
    decoration::{Decoration, HeightSource, PlacementContext},
    ores::{self, OreWorld},
};
use crabgen_data::blocks::{BlockRegistry, StateId};
use crabgen_nbt::{Limits, decode};
use std::{collections::BTreeMap, env, fs};

#[test]
fn reject_incomplete_reference_halos() {
    validate([-1_875_000, 1_874_999], 0).unwrap();
    validate([-1_874_992, 1_874_991], 8).unwrap();
    for at in [[-1_874_993, 0], [0, 1_874_992], [i32::MAX, i32::MIN]] {
        assert!(matches!(validate(at, 8), Err(Error::Chunk(_))));
    }
}

fn coords(row: &Compound) -> [i32; 2] {
    ["x", "z"].map(|name| row[name].as_int().unwrap())
}

fn compare_tag(start: &Generated, row: &Compound) {
    let at = start.chunk();
    let expected = row["tag"].as_compound().unwrap();
    let children = expected["Children"].as_list().unwrap();
    for (index, (actual, want)) in start.children().iter().zip(children).enumerate() {
        let want = want.as_compound().unwrap();
        for key in ["id", "O", "GD", "Seed", "Chest", "Mob"] {
            assert_eq!(actual.get(key), want.get(key), "{at:?} #{index} {key}");
        }
    }
    assert_eq!(start.children().len(), children.len(), "{at:?}");
    for (index, (actual, want)) in start.children().iter().zip(children).enumerate() {
        assert_eq!(actual, want.as_compound().unwrap(), "{at:?} #{index}");
    }
    assert_eq!(&start.tag(), expected);
    let bounds = start.bounds();
    assert_eq!(
        row["bounds"],
        Tag::IntArray([bounds.min, bounds.max].concat())
    );
}

fn fixture() -> Compound {
    let bytes = fs::read(env::var_os("CRABGEN_FORTRESS").unwrap()).unwrap();
    decode(&bytes, Limits::default()).unwrap().root
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_FORTRESS from FortressVectors.java"]
fn stock_complexes() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let root = fixture();
    let mut counts = (0, 0, 0);
    for seed in [12345, 0] {
        let terrain = nether::Terrain::new(&data, seed).unwrap();
        let structures = Complexes::new(&data, &terrain).unwrap();
        let mut starts = Vec::new();
        let mut references = Vec::new();
        for input in root["rows"].as_list().unwrap() {
            let row = input.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let at = coords(row);
            let selected = structures.select(at).unwrap();
            let start = structures.generate(at).unwrap();
            match row["name"].as_str() {
                Some("minecraft:fortress") => {
                    assert_eq!(selected, Some(Kind::Fortress), "{seed} {at:?}");
                    let start = start.unwrap();
                    compare_tag(&start, row);
                    counts.0 += 1;
                    counts.1 += start.children().len();
                    starts.push(start);
                    references.extend(row["references"].as_list().unwrap());
                }
                Some("minecraft:bastion_remnant") => {
                    assert_eq!(selected, Some(Kind::Bastion), "{seed} {at:?}");
                    assert!(start.is_none());
                    counts.2 += 1;
                }
                _ => panic!("unexpected complex"),
            }
        }
        assert_eq!(references.len(), 25 * starts.len());
        for reference in references {
            let row = reference.as_compound().unwrap();
            let at = coords(row);
            let nbt = crate::pieces::structures(at, &starts).unwrap();
            let owners = nbt["References"]
                .as_compound()
                .unwrap()
                .get("minecraft:fortress");
            assert_eq!(
                owners.unwrap_or(&Tag::LongArray(Vec::new())),
                &row["owners"],
                "{seed} {at:?}"
            );
        }
    }
    assert_eq!(counts, (64, 7548, 64));
}

struct World<'a> {
    blocks: &'a BlockRegistry,
    chunk: [i32; 2],
    changed: BTreeMap<Pos, StateId>,
    events: Vec<i32>,
    loot: Vec<i64>,
}

impl World<'_> {
    fn event(&mut self, code: i32, [x, y, z]: Pos) {
        assert_eq!(self.chunk, [x >> 4, z >> 4]);
        assert!((1..256).contains(&y));
        self.events
            .extend([code, (y << 8) | ((z & 15) << 4) | (x & 15)]);
    }

    fn effect(&mut self, effect: Effect) {
        match effect {
            Effect::Mark(at) => self.event(-1, at),
            Effect::BlazeSpawner(at) => self.event(-2, at),
            Effect::Lava(at) => self.event(-4, at),
            Effect::Chest { at, loot_seed } => {
                self.event(-5, at);
                self.loot.push(loot_seed);
            }
        }
    }
}

impl PlacementContext for World<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        if let Some(&state) = self.changed.get(&at) {
            return Some(state);
        }
        let [x, y, z] = at;
        let column = (x + 3 * z).rem_euclid(11);
        let name = if column > 0 && y <= 35 + column * 2 {
            "netherrack"
        } else if y < 48 && column <= 4 {
            "lava"
        } else if y == 48 && column == 3 {
            "glow_lichen"
        } else {
            "air"
        };
        self.blocks.default_state(name)
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at: Pos, id: StateId) -> Result<(), ores::Error> {
        self.changed.insert(at, id);
        self.event(i32::from(id.get()), at);
        Ok(())
    }
}

struct Probe<'a> {
    registry: &'a BlockRegistry,
    seed: i64,
    table: &'a FortressBlocks,
    schedule: &'a Decoration,
    start: &'a Generated,
    progress: Progress,
}

fn flags(tag: &Compound) -> Vec<i32> {
    tag["Children"]
        .as_list()
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(index, child)| {
            let index = i32::try_from(index).unwrap();
            let child = child.as_compound().unwrap();
            if child.get("Chest") == Some(&Tag::Byte(1)) {
                Some(index)
            } else if child.get("Mob") == Some(&Tag::Byte(1)) {
                Some(!index)
            } else {
                None
            }
        })
        .collect()
}

impl Probe<'_> {
    fn compare(&mut self, target: &Compound) -> (usize, usize) {
        let chunk = coords(target);
        let owner = self.start.chunk();
        let entry = self
            .schedule
            .plan(self.seed, chunk, [], true)
            .unwrap()
            .entries()
            .find(|entry| entry.id == self.start.structure())
            .unwrap();
        let mut random = entry.random();
        let mut world = World {
            blocks: self.registry,
            chunk,
            changed: BTreeMap::new(),
            events: Vec::new(),
            loot: Vec::new(),
        };
        self.table
            .place_with(
                &mut world,
                chunk,
                self.start,
                &mut self.progress,
                &mut random,
                |w, e| {
                    w.effect(e);
                    Ok(())
                },
            )
            .unwrap();
        let Tag::IntArray(expected) = &target["events"] else {
            panic!("missing events");
        };
        let (actual, []) = world.events.as_chunks::<2>() else {
            panic!("partial event");
        };
        let (expected, []) = expected.as_chunks::<2>() else {
            panic!("partial event");
        };
        for (i, (event, want)) in actual.iter().zip(expected).enumerate() {
            assert_eq!(event, want, "{owner:?} {chunk:?} #{i}");
        }
        assert_eq!(actual.len(), expected.len(), "{owner:?} {chunk:?}");
        assert_eq!(target["loot"], Tag::LongArray(world.loot));
        assert_eq!(target["draws"], Tag::Int(random.count()));
        assert_eq!(target["next"], Tag::Long(random.next_long()));
        assert_eq!(
            target["flags"],
            Tag::IntArray(flags(&self.progress.apply(self.start)))
        );
        (
            actual.len(),
            actual.iter().filter(|event| event[0] >= 0).count(),
        )
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_FORTRESS from FortressVectors.java"]
fn stock_fortress_blocks() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let table = FortressBlocks::new(&data, &registry).unwrap();
    let schedule = Decoration::nether(&data).unwrap();
    let root = fixture();
    let mut counts = (0, 0, 0);
    for row in root["rows"].as_list().unwrap() {
        let row = row.as_compound().unwrap();
        let Some(targets) = row.get("targets").and_then(Tag::as_list) else {
            continue;
        };
        let seed = row["seed"].as_long().unwrap();
        let start = layout::generate(seed, coords(row)).unwrap();
        let mut probe = Probe {
            registry: &registry,
            table: &table,
            schedule: &schedule,
            seed,
            start: &start,
            progress: Progress::default(),
        };
        for target in targets {
            let (events, writes) = probe.compare(target.as_compound().unwrap());
            counts.0 += 1;
            counts.1 += events;
            counts.2 += writes;
        }
        let saved = probe
            .progress
            .saved_tag(start.chunk(), std::slice::from_ref(&start))
            .unwrap();
        let local = saved["starts"].as_compound().unwrap();
        assert_eq!(
            local[start.structure()],
            Tag::Compound(probe.progress.apply(&start))
        );
    }
    assert_eq!(counts, (1784, 1_071_732, 1_056_356));
}

#[test]
#[ignore = "requires CRABGEN_DATA"]
fn linked_callbacks_on_nether_terrain() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let terrain = nether::Terrain::new(&data, 12345).unwrap();
    let complexes = Complexes::new(&data, &terrain).unwrap();
    let blocks = FortressBlocks::new(&data, terrain.blocks()).unwrap();
    let features = crate::nether_features::Features::new(&data, &terrain).unwrap();
    let mut worker = terrain.worker();
    let mut progress = Progress::default();
    for ([x, z], name) in [
        ([-95, -89], "minecraft:mob_spawner"),
        ([-95, -85], "minecraft:chest"),
    ] {
        let starts = complexes.nearby([x, z]).unwrap();
        let mut chunks = Vec::new();
        for cz in z - 1..=z + 1 {
            for cx in x - 1..=x + 1 {
                let chunk = worker.generate_terrain([cx, cz]).unwrap();
                chunks.push(features.prepare(chunk).unwrap());
            }
        }
        features
            .decorate_row_with(&mut chunks, |world, _, entry, random| {
                if entry.id == "minecraft:fortress" {
                    blocks
                        .place_linked(world, &starts, &mut progress, random)
                        .map(Some)
                } else {
                    Ok(None)
                }
            })
            .unwrap();
        let entities = chunks[4].block_entities();
        assert_eq!(entities.len(), 1);
        let (position, payload) = entities.first_key_value().unwrap();
        assert_eq!(payload["id"].as_str(), Some(name));
        if name == "minecraft:mob_spawner" {
            assert_eq!(
                payload,
                &crate::rooms::spawner(*position, "minecraft:blaze")
            );
        } else {
            assert_eq!(
                payload["LootTable"].as_str(),
                Some("minecraft:chests/nether_bridge")
            );
        }
    }
}

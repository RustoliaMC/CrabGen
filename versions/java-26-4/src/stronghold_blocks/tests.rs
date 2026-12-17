use super::*;
use crate::{
    biomes::Biomes,
    decoration::{Decoration, HeightSource, PlacementContext},
    placement::Placements,
    stronghold::Strongholds,
};
use crabgen_nbt::{Limits, decode};
use crabgen_worldgen::random::RandomSource;
use std::{collections::BTreeMap, env, fs};

#[test]
fn rejects_out_of_range_or_unsupported_boxes() {
    let mut tag = Compound::from([("O".into(), Tag::Int(3))]);
    for coords in [
        vec![0, 1],
        vec![1, 0, 0, 0, 0, 0],
        vec![i32::MIN, 0, 0, i32::MAX, 0, 0],
        vec![0, 0, 0, 16, 0, 0],
    ] {
        tag.insert("BB".into(), Tag::IntArray(coords));
        assert!(matches!(Frame::parse(&tag), Err(Error::Field("BB"))));
    }
    tag.insert("BB".into(), Tag::IntArray(vec![-5, 0, -4, 3, 5, 2]));
    let frame = Frame::parse(&tag).unwrap();
    assert_eq!(frame.limit(), [6, 5, 8]);
    assert_eq!(frame.world([3, 4, 5]), [0, 4, -1]);
    tag.insert("O".into(), Tag::Int(-1));
    assert!(matches!(Frame::parse(&tag), Err(Error::Field("O"))));
}

#[test]
fn progress_is_local_to_an_owner() {
    let area = Bounds {
        min: [0; 3],
        max: [1; 3],
    };
    let children = vec![
        Compound::from([("Chest".into(), Tag::Byte(0))]),
        Compound::from([("Mob".into(), Tag::Byte(0))]),
    ];
    let start = Generated::new([2, 4], "minecraft:stronghold".into(), area, children);
    let mut progress = Progress::default();
    progress.visited.insert(([3, 4], 0));
    assert_eq!(progress.apply(&start), start.tag());
    progress.visited.insert(([2, 4], 1));
    let saved = progress.apply(&start);
    let children = saved["Children"].as_list().unwrap();
    assert_eq!(children[0].as_compound().unwrap()["Chest"], Tag::Byte(0));
    assert_eq!(children[1].as_compound().unwrap()["Mob"], Tag::Byte(1));
    assert_eq!(start.children()[1]["Mob"], Tag::Byte(0));
}

struct World<'a> {
    caves: bool,
    registry: &'a BlockRegistry,
    changes: BTreeMap<Pos, StateId>,
    events: Vec<i32>,
    loot: Vec<i64>,
}

fn ints(tag: &Tag) -> &[i32] {
    let Tag::IntArray(values) = tag else {
        panic!("expected int array");
    };
    values
}

impl World<'_> {
    fn effect(&mut self, effect: Effect) {
        let (code, pos) = match effect {
            Effect::Mark(at) => (-1, at),
            Effect::SilverfishSpawner(at) => (-2, at),
            Effect::Water(at) => (-3, at),
            Effect::Lava(at) => (-4, at),
            Effect::Chest {
                at,
                loot_table,
                loot_seed,
            } => {
                self.loot.push(loot_seed);
                let code = match loot_table {
                    "minecraft:chests/stronghold_corridor" => -5,
                    "minecraft:chests/stronghold_crossing" => -6,
                    "minecraft:chests/stronghold_library" => -7,
                    _ => panic!("unexpected loot table"),
                };
                (code, at)
            }
        };
        self.events.push(code);
        self.events.extend(pos);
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
        if let Some(&state) = self.changes.get(&at) {
            return Some(state);
        }
        let [x, y, z] = at;
        let name = match (x + 3 * y - z).rem_euclid(11) {
            _ if !self.caves => "stone",
            0..=2 => "air",
            3 => "cave_air",
            4 => "water",
            5 => "chest",
            _ => "stone",
        };
        self.registry.default_state(name)
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at: Pos, id: StateId) -> Result<(), ores::Error> {
        self.events.push(i32::from(id.get()));
        self.events.extend(at);
        self.changes.insert(at, id);
        Ok(())
    }
}

fn coords(tag: &Compound) -> [i32; 2] {
    ["x", "z"].map(|k| tag[k].as_int().unwrap())
}

struct Probe<'a> {
    table: &'a StrongholdBlocks,
    schedule: &'a Decoration,
    registry: &'a BlockRegistry,
    seed: i64,
    start: &'a Generated,
    mode: &'a str,
    progress: Progress,
}

impl Probe<'_> {
    fn compare(&mut self, target: &Compound) {
        let chunk = coords(target);
        let mode = self.mode;
        let owner = self.start.chunk();
        let entry = self
            .schedule
            .plan(self.seed, chunk, [], true)
            .unwrap()
            .entries()
            .find(|e| e.id == self.start.structure())
            .unwrap();
        let mut random = entry.random();
        let mut world = World {
            caves: mode == "caves",
            registry: self.registry,
            changes: BTreeMap::new(),
            events: Vec::new(),
            loot: Vec::new(),
        };
        let placed = self.table.place_with(
            &mut world,
            chunk,
            self.start,
            &mut self.progress,
            &mut random,
            |world, effect| {
                world.effect(effect);
                Ok(())
            },
        );
        placed.unwrap();
        assert_eq!(target["loot"], Tag::LongArray(world.loot));
        let (actual, tail) = world.events.as_chunks::<4>();
        assert_eq!(tail, &[] as &[i32]);
        let (expected, tail) = ints(&target["events"]).as_chunks::<4>();
        assert_eq!(tail, &[] as &[i32]);
        for (i, (found, want)) in actual.iter().zip(expected).enumerate() {
            assert_eq!(found, want, "{mode} {owner:?} {chunk:?} event #{i}");
        }
        assert_eq!(actual.len(), expected.len(), "{mode} {owner:?} {chunk:?}");
        assert_eq!(
            target["draws"].as_int(),
            Some(random.count()),
            "{mode} {owner:?} {chunk:?}"
        );
        assert_eq!(target["next"].as_long(), Some(random.next_long()));
        let nbt = self.progress.apply(self.start);
        let flags: Vec<_> = nbt["Children"]
            .as_list()
            .unwrap()
            .iter()
            .enumerate()
            .filter_map(|(index, tag)| {
                let tag = tag.as_compound().unwrap();
                let index = i32::try_from(index).unwrap();
                if tag.get("Chest") == Some(&Tag::Byte(1)) {
                    Some(index)
                } else if tag.get("Mob") == Some(&Tag::Byte(1)) {
                    Some(!index)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(flags, ints(&target["flags"]));
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_STRONGHOLD_BLOCKS from StrongholdBlockVectors.java"]
fn stock_stronghold_blocks() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_STRONGHOLD_BLOCKS").unwrap()).unwrap();
    let doc = decode(&bytes, Limits::default()).unwrap();
    let table = StrongholdBlocks::overworld(&data, &registry).unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let schedule = Decoration::overworld(&data).unwrap();
    let mut counts = (0, 0, 0);
    for seed in [12345, 0] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let strongholds = Strongholds::overworld(&data, seed, &biomes, &placements).unwrap();
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let mode = row["mode"].as_str().unwrap();
            let start = strongholds.in_chunk(coords(row)).unwrap().unwrap();
            assert_eq!(Some(start.structure()), row["name"].as_str());
            let mut probe = Probe {
                table: &table,
                schedule: &schedule,
                registry: &registry,
                seed,
                start: &start,
                mode,
                progress: Progress::default(),
            };
            for target in row["targets"].as_list().unwrap() {
                let target = target.as_compound().unwrap();
                probe.compare(target);
                counts.0 += 1;
                counts.1 += ints(&target["events"])
                    .iter()
                    .step_by(4)
                    .filter(|&&v| v >= 0)
                    .count();
                counts.2 += ints(&target["events"]).len() / 4;
            }
        }
    }
    assert_eq!(counts, (2574, 1_018_905, 1_032_494));
}

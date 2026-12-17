use super::*;
use crate::{
    biomes::Biomes,
    decoration::{Decoration, PlacementContext},
    mineshaft::Mineshafts,
    placement::Placements,
};
use crabgen_nbt::{Limits, decode};
use std::{env, fs};

#[test]
fn frame_rotations_and_inclusive_edges() {
    let area = Bounds {
        min: [-24, 30, -48],
        max: [-16, 35, -40],
    };
    for (direction, expected) in [
        [-23, 32, -45],
        [-19, 32, -47],
        [-23, 32, -43],
        [-21, 32, -47],
        [1, 2, 3],
    ]
    .into_iter()
    .enumerate()
    {
        let frame = Frame { area, direction };
        assert_eq!(frame.world([1, 2, 3]), expected);
        assert!(frame.intersects(Bounds {
            min: area.max,
            max: area.max
        }));
        assert!(!frame.intersects(Bounds {
            min: [-15, 30, -48],
            max: [0, 35, -40]
        }));
    }
}

#[test]
fn reject_malformed_piece_geometry() {
    for coordinates in [
        vec![0, 0, 0],
        vec![3, 0, 0, 2, 0, 0],
        vec![1, 2, 3, 1, 2, 68],
        vec![i32::MIN, 0, 0, i32::MAX, 0, 0],
    ] {
        assert!(matches!(
            frame::bounds(&Tag::IntArray(coordinates)),
            Err(Error::Field("BB"))
        ));
    }
    let tag = Compound::from([
        ("BB".into(), Tag::IntArray(vec![0; 6])),
        ("O".into(), Tag::Int(4)),
    ]);
    assert!(matches!(Frame::parse(&tag), Err(Error::Field("O"))));
}

#[test]
fn spawner_flags_belong_to_one_owner_and_piece() {
    let make = |owner| {
        let corridor = Compound::from([("hps".into(), Tag::Byte(0))]);
        Generated::new(
            owner,
            "minecraft:mineshaft".into(),
            Bounds {
                min: [0; 3],
                max: [0; 3],
            },
            vec![corridor.clone(), corridor, Compound::new()],
        )
    };
    let start = make([-1, 2]);
    let other = make([2, -1]);
    let mut progress = Progress::default();
    progress.spiders.insert((start.chunk(), 1));
    progress.spiders.insert((start.chunk(), 2));
    let saved = progress.apply(&start);
    let children = saved["Children"].as_list().unwrap();
    assert_eq!(children[0].as_compound().unwrap()["hps"], Tag::Byte(0));
    assert_eq!(children[1].as_compound().unwrap()["hps"], Tag::Byte(1));
    assert!(!children[2].as_compound().unwrap().contains_key("hps"));
    assert_eq!(start.children()[1]["hps"], Tag::Byte(0));
    assert_eq!(progress.apply(&other), other.tag());
}

struct World<'a> {
    mode: &'a str,
    target: &'a Compound,
    void: StateId,
    blocks: Vec<StateId>,
    events: Vec<i32>,
    loot: Vec<i64>,
}

fn index([x, y, z]: Pos) -> usize {
    usize::try_from((y + 64) * 256 + (z & 15) * 16 + (x & 15)).unwrap()
}

fn ints(tag: &Tag) -> &[i32] {
    let Tag::IntArray(values) = tag else {
        panic!("expected int array");
    };
    values
}

impl<'a> World<'a> {
    fn new(mode: &'a str, target: &'a Compound, registry: &BlockRegistry) -> Self {
        let state = |name| registry.default_state(name).unwrap();
        let mut blocks = vec![state("stone"); 384 * 256];
        match mode {
            "terrain" => {
                for (slot, &value) in blocks.iter_mut().zip(ints(&target["blocks"])) {
                    *slot = StateId::new(u16::try_from(value).unwrap());
                }
            }
            "flood" => blocks.fill(state("water")),
            "caves" => {
                let air = state("air");
                for y in -64_i32..320 {
                    for z in 0..16 {
                        for x in 0..16 {
                            if (y + 3 * x + z).rem_euclid(13) < 6 {
                                blocks[index([x, y, z])] = air;
                            }
                        }
                    }
                }
            }
            "stone" | "blocked" => (),
            _ => panic!("unknown fixture"),
        }
        Self {
            mode,
            target,
            void: state("void_air"),
            blocks,
            events: Vec::new(),
            loot: Vec::new(),
        }
    }

    fn effect(&mut self, effect: Effect) {
        let (code, pos) = match effect {
            Effect::Mark(at) => (-1, at),
            Effect::CaveSpiderSpawner(at) => (-2, at),
            Effect::ChestMinecart { at, loot_seed } => {
                self.loot.push(loot_seed);
                (-4, at)
            }
        };
        self.events.push(code);
        self.events.extend(pos);
    }
}

impl PlacementContext for World<'_> {
    fn biome(&self, at: Pos) -> Option<&str> {
        match self.mode {
            "terrain" => self.target.get(&format!("biome{}", index(at)))?.as_str(),
            "blocked" => Some("minecraft:deep_dark"),
            _ => Some("minecraft:plains"),
        }
    }

    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        assert_eq!(source, HeightSource::OceanFloorWg);
        if self.mode == "terrain" {
            Some(ints(&self.target["heights"])[index([x, -64, z])])
        } else {
            Some(320)
        }
    }

    fn block(&self, at: Pos) -> Option<StateId> {
        Some(if (-64..320).contains(&at[1]) {
            self.blocks[index(at)]
        } else {
            self.void
        })
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at: Pos, id: StateId) -> Result<(), ores::Error> {
        self.events.push(i32::from(id.get()));
        self.events.extend(at);
        self.blocks[index(at)] = id;
        Ok(())
    }
}

fn coords(tag: &Compound) -> [i32; 2] {
    ["x", "z"].map(|k| tag[k].as_int().unwrap())
}

struct Probe<'a> {
    table: &'a MineshaftBlocks,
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
        let mut world = World::new(mode, target, self.registry);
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
        let spiders: Vec<_> = nbt["Children"]
            .as_list()
            .unwrap()
            .iter()
            .enumerate()
            .filter(|(_, tag)| tag.as_compound().unwrap().get("hps") == Some(&Tag::Byte(1)))
            .map(|(i, _)| i32::try_from(i).unwrap())
            .collect();
        assert_eq!(spiders, ints(&target["spiders"]));
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_MINE_BLOCKS from MineshaftBlockVectors.java"]
fn stock_mineshaft_blocks() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_MINE_BLOCKS").unwrap()).unwrap();
    let doc = decode(&bytes, Limits::default()).unwrap();
    let table = MineshaftBlocks::overworld(&data, &registry).unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let schedule = Decoration::overworld(&data).unwrap();
    let mut counts = (0, 0, 0);
    for seed in [12345, 0] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let mines = Mineshafts::overworld(&data, seed, &biomes, &placements).unwrap();
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let mode = row["mode"].as_str().unwrap();
            let start = mines.in_chunk(coords(row)).unwrap().unwrap();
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
                    .filter(|&&v| v == -4)
                    .count();
                counts.2 += ints(&target["events"]).len() / 4;
            }
        }
    }
    assert_eq!(counts, (728, 30, 203_692));
    let flags = ints(&doc.root["predicates"]);
    assert_eq!(flags.len(), registry.state_count());
    for (i, &value) in flags.iter().enumerate() {
        let id = StateId::new(u16::try_from(i).unwrap());
        let state = registry.state(id).unwrap();
        assert_eq!(
            i32::from(table.palette.get(id).unwrap().flags),
            value,
            "{} {i}",
            state.name()
        );
    }
}

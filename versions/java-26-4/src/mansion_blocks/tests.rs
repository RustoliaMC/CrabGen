//! Comparisons against the stock 26.4 placement probe.
use super::*;
use crate::{
    biomes::Biomes,
    decoration::{Decoration, HeightSource, PlacementContext},
    mansions::Mansions,
    ores,
    placement::Placements,
    template_entities,
};
use crabgen_nbt::{Limits, decode};
use std::{env, fs};

struct World<'a> {
    registry: &'a BlockRegistry,
    base: i32,
    blocks: BTreeMap<Pos, StateId>,
    chunk: [i32; 2],
    region: Xoroshiro,
    events: Vec<[i32; 5]>,
    loads: Vec<(Pos, StateId, Compound)>,
    mobs: Vec<Resident>,
    loot: Vec<(Pos, &'static str, i64)>,
}

impl PlacementContext for World<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
    fn block(&self, [x, y, z]: Pos) -> Option<StateId> {
        assert!((x >> 4).abs_diff(self.chunk[0]) <= 1 && (z >> 4).abs_diff(self.chunk[1]) <= 1);
        if let Some(state) = self.blocks.get(&[x, y, z]) {
            return Some(*state);
        }
        let floor = self.base - 4 + (3 * x + 5 * z).rem_euclid(7);
        self.registry.default_state(if y < floor {
            "stone"
        } else if y < self.base - 1 {
            "water"
        } else {
            "air"
        })
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        self.blocks.insert(at, state);
        self.event(at, i32::from(state.get()), 0);
        Ok(())
    }
}

fn coords(tag: &Compound) -> [i32; 2] {
    ["x", "z"].map(|key| tag[key].as_int().unwrap())
}

impl<'a> World<'a> {
    fn new(registry: &'a BlockRegistry, base: i32) -> Self {
        Self {
            registry,
            base,
            blocks: BTreeMap::new(),
            chunk: [0, 0],
            region: Xoroshiro::new(0),
            events: Vec::new(),
            loads: Vec::new(),
            mobs: Vec::new(),
            loot: Vec::new(),
        }
    }
    fn prepare(&mut self, target: &Compound) {
        self.chunk = coords(target);
        self.region = Xoroshiro::new(target["regionSeed"].as_long().unwrap());
        self.events.clear();
        self.loads.clear();
        self.mobs.clear();
        self.loot.clear();
    }
    fn event(&mut self, [x, y, z]: Pos, code: i32, arg: i32) {
        self.events.push([x, y, z, code, arg]);
    }
    fn effect(&mut self, effect: Effect) -> Result<(), Error> {
        match effect {
            Effect::FluidTick { at, state, delay } => {
                let code = match self.registry.state(state).unwrap().name() {
                    "minecraft:water" => -1,
                    "minecraft:lava" => -2,
                    _ => return Err(Error::Effect(at)),
                };
                self.event(at, code, i32::try_from(delay).unwrap());
            }
            Effect::BlockTick { at, state, delay } => self.event(
                at,
                -10 - i32::from(state.get()),
                i32::try_from(delay).unwrap(),
            ),
            Effect::Neighbors { at, state } => self.event(at, -6, i32::from(state.get())),
            Effect::Changed(at) => self.event(at, -4, i32::from(self.blocks[&at].get())),
            Effect::Mansion { at, profile } => {
                self.event(at, -3, i32::try_from(self.mobs.len()).unwrap());
                self.mobs.push(profile);
            }
            Effect::BlockEntity { at, state, nbt } => {
                self.event(at, -4, i32::from(state.get()));
                self.loads.push((at, state, *nbt));
            }
            Effect::Loot {
                at,
                table,
                loot_seed,
            } => {
                self.event(at, -4, i32::from(self.blocks[&at].get()));
                self.loot.push((at, table, loot_seed));
            }
            _ => return Err(Error::Field("unexpected mansion effect")),
        }
        Ok(())
    }

    fn check(&mut self, target: &Compound, random: &mut Random) {
        let Tag::IntArray(trace) = &target["events"] else {
            panic!("events")
        };
        let (expected, tail) = trace.as_chunks::<5>();
        assert_eq!(tail, &[] as &[i32]);
        for (index, (found, want)) in self.events.iter().zip(expected).enumerate() {
            let len = if want[3] >= 0 { 4 } else { 5 };
            assert_eq!(
                found[..len],
                want[..len],
                "{:?} event {index} near {:?}",
                self.chunk,
                &expected[index.saturating_sub(3)..(index + 3).min(expected.len())]
            );
        }
        assert_eq!(self.events.len(), expected.len(), "{:?}", self.chunk);
        assert_eq!(Some(random.count()), target["draws"].as_int());
        assert_eq!(Some(random.next_long()), target["next"].as_long());
        assert_eq!(
            Some(self.region.next_long()),
            target["regionNext"].as_long(),
            "{:?}",
            self.chunk
        );
        let mobs = target["mobs"].as_list().unwrap();
        assert_eq!(self.mobs.len(), mobs.len());
        for (profile, record) in self.mobs.iter().zip(mobs) {
            let record = record.as_compound().unwrap();
            assert_eq!(Some(profile.id()), record["id"].as_str());
            assert_eq!(
                Tag::Byte(i8::from(profile.traits().left_handed)),
                record["LeftHanded"]
            );
            let attr = record["attributes"].as_list().unwrap()[0]
                .as_compound()
                .unwrap();
            let modifier = attr["modifiers"].as_list().unwrap()[0]
                .as_compound()
                .unwrap();
            assert_eq!(Tag::Double(profile.traits().bonus), modifier["amount"]);
        }
        let loot = target["loot"].as_list().unwrap();
        assert_eq!(self.loot.len(), loot.len());
        for ((at, table, seed), record) in self.loot.iter().zip(loot) {
            let record = record.as_compound().unwrap();
            assert_eq!(Tag::IntArray(at.to_vec()), record["at"]);
            assert_eq!(Some(*table), record["table"].as_str());
            assert_eq!(Some(*seed), record["seed"].as_long());
        }
        self.check_payloads(target);
    }

    fn check_payloads(&self, target: &Compound) {
        assert_eq!(
            self.loads.len(),
            target["entities"].as_list().unwrap().len()
        );
        for key in ["entities", "defaults"] {
            for (i, record) in target[key].as_list().unwrap().iter().enumerate() {
                let record = record.as_compound().unwrap();
                let Tag::IntArray(at) = &record["at"] else {
                    panic!("at")
                };
                let at = at.as_slice().try_into().unwrap();
                let state = StateId::new(u16::try_from(record["state"].as_int().unwrap()).unwrap());
                let input = record
                    .get("input")
                    .map(|raw| raw.as_compound().unwrap().clone());
                if let Some(payload) = &input {
                    assert_eq!(self.loads[i], (at, state, payload.clone()));
                }
                let normalized = template_entities::block(self.registry, at, state, input).unwrap();
                assert_eq!(
                    normalized.as_ref(),
                    record["saved"].as_compound(),
                    "{key} {at:?}"
                );
            }
        }
    }
}

#[test]
fn foundation_coverage_clips_to_negative_target_and_preserves_gaps() {
    let mut covered = [[false; 16]; 16];
    let clip = Bounds {
        min: [-16, -63, -32],
        max: [-1, 319, -17],
    };
    for bounds in [
        Bounds {
            min: [-30, 70, -32],
            max: [-15, 75, -31],
        },
        Bounds {
            min: [-1, 70, -18],
            max: [3, 76, -15],
        },
    ] {
        cover(&mut covered, clip, bounds);
    }
    assert_eq!(covered.iter().flatten().filter(|cell| **cell).count(), 6);
    assert!(covered[0][1] && covered[1][0] && covered[15][15]);
    assert!(!covered[7][7]);
}

#[test]
fn inverted_or_incomplete_piece_bounds_fail() {
    let mut child = Compound::from([("id".into(), Tag::String("minecraft:wmp".into()))]);
    assert!(piece_bounds(&child).is_err());
    child.insert("BB".into(), Tag::IntArray(vec![0, 80, 0, 1, 79, 1]));
    assert!(piece_bounds(&child).is_err());
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_MANSION_BLOCKS from MansionBlockVectors"]
fn stock_mansions() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_MANSION_BLOCKS").unwrap()).unwrap();
    let doc = decode(
        &bytes,
        Limits {
            max_tags: 1_048_576,
            ..Limits::default()
        },
    )
    .unwrap();
    let slots = Decoration::overworld(&data).unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let seed = 12345;
    let biomes = Biomes::overworld(&data, seed).unwrap();
    let layout = Mansions::overworld(&data, &registry, seed, &biomes, &placements).unwrap();
    let table = MansionBlocks::overworld(&data, &registry).unwrap();
    assert_eq!(table.templates.len(), 73);
    let mut counts = (0, 0, 0, 0, 0);
    for row in doc.root["rows"].as_list().unwrap() {
        let row = row.as_compound().unwrap();
        assert_eq!(row["seed"].as_long(), Some(seed));
        let start = layout.in_chunk(coords(row)).unwrap().unwrap();
        assert_eq!(start.tag(), *row["saved"].as_compound().unwrap());
        let mut world = World::new(&registry, start.bounds().min[1]);
        for target in row["targets"].as_list().unwrap() {
            let target = target.as_compound().unwrap();
            world.prepare(target);
            let chunk = world.chunk;
            let mut random = slots
                .plan(seed, chunk, [], true)
                .unwrap()
                .entries()
                .find(|e| e.id == start.structure())
                .unwrap()
                .random();
            table
                .place_with(
                    &mut world,
                    chunk,
                    &start,
                    &mut random,
                    |world| &mut world.region,
                    World::effect,
                )
                .unwrap();
            world.check(target, &mut random);
            counts.0 += 1;
            counts.1 += world.events.len();
            counts.2 += world.loads.len();
            counts.3 += world.mobs.len();
            counts.4 += world.loot.len();
        }
    }
    assert_eq!(counts, (60, 485_604, 149, 59, 14));
}

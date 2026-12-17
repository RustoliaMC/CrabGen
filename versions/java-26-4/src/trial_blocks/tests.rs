use super::*;
use crate::{
    biomes::Biomes,
    decoration::{Decoration, HeightSource, PlacementContext},
    jigsaw::Jigsaws,
    placement::Placements,
};
use crabgen_data::blocks::StateId;
use crabgen_nbt::{Limits, decode};
use crabgen_worldgen::random::RandomSource;
use std::{env, fs};

#[test]
fn reject_unknown_processor() {
    let input = Compound::from([("processors".into(), Tag::String("other".into()))]);
    assert!(matches!(rules::enabled(&input), Err(Error::Processor(_))));
}

#[test]
fn inline_processors_must_be_empty() {
    let inline = |values| {
        Compound::from([(
            "processors".into(),
            Tag::Compound(Compound::from([(
                "processors".into(),
                Tag::List(crabgen_nbt::TagType::Compound, values),
            )])),
        )])
    };
    assert!(!rules::enabled(&inline(vec![])).unwrap());
    assert!(rules::enabled(&inline(vec![Tag::Compound(Compound::new())])).is_err());
}

type Pos = [i32; 3];

struct World {
    chunk: [i32; 2],
    blocks: BTreeMap<Pos, StateId>,
    initial: [StateId; 9],
    events: Vec<[i32; 2]>,
    loads: Vec<(Pos, StateId, Compound)>,
}

impl World {
    fn new(chunk: [i32; 2], registry: &BlockRegistry) -> Self {
        let initial = [
            "bedrock",
            "chest",
            "spawner",
            "end_portal_frame",
            "reinforced_deepslate",
            "trial_spawner",
            "vault",
            "water",
            "deepslate",
        ]
        .map(|name| registry.default_state(name).unwrap());
        Self {
            chunk,
            blocks: BTreeMap::new(),
            initial,
            events: Vec::new(),
            loads: Vec::new(),
        }
    }

    fn event(&mut self, [x, y, z]: Pos, value: i32) {
        assert_eq!([x >> 4, z >> 4], self.chunk);
        assert!((-63..=319).contains(&y));
        let key = ((y + 64) << 8) | ((z & 15) << 4) | (x & 15);
        self.events.push([key, value]);
    }

    fn effect(&mut self, effect: Effect) -> Result<(), Error> {
        match effect {
            Effect::BlockEntity { at, state, nbt } => {
                assert_eq!(self.blocks[&at], state);
                self.event(at, -1 - i32::from(state.get()));
                self.loads.push((at, state, *nbt));
            }
            Effect::Changed(at) => self.event(at, -1 - i32::from(self.blocks[&at].get())),
            _ => return Err(Error::Field("trial effect")),
        }
        Ok(())
    }

    fn verify(&self, target: &Compound, random: &mut Random) {
        let Tag::IntArray(trace) = &target["events"] else {
            panic!("events")
        };
        let (expected, tail) = trace.as_chunks::<2>();
        assert_eq!(tail, &[] as &[i32]);
        for (i, (actual, wanted)) in self.events.iter().zip(expected).enumerate() {
            assert_eq!(actual, wanted, "{:?} event {i}", self.chunk);
        }
        assert_eq!(self.events.len(), expected.len(), "{:?}", self.chunk);
        let entities = target["entities"].as_list().unwrap();
        assert_eq!(self.loads.len(), entities.len());
        for ((at, state, raw), record) in self.loads.iter().zip(entities) {
            let record = record.as_compound().unwrap();
            assert_eq!(record["at"], Tag::IntArray(at.to_vec()));
            assert_eq!(record["state"].as_int(), Some(i32::from(state.get())));
            assert_eq!(record["input"].as_compound(), Some(raw), "{at:?}");
        }
        assert_eq!(Some(random.count()), target["draws"].as_int());
        assert_eq!(Some(random.next_long()), target["next"].as_long());
    }
}

impl PlacementContext for World {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
    fn block(&self, pos: Pos) -> Option<StateId> {
        let [x, y, z] = pos;
        assert_eq!([x >> 4, z >> 4], self.chunk);
        let index = (3 * x + 7 * y + 11 * z).rem_euclid(211).min(8);
        Some(
            *self
                .blocks
                .get(&pos)
                .unwrap_or(&self.initial[usize::try_from(index).unwrap()]),
        )
    }
}

impl OreWorld for World {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), crate::ores::Error> {
        self.blocks.insert(at, state);
        self.event(at, i32::from(state.get()));
        Ok(())
    }
}

fn coords(tag: &Compound) -> [i32; 2] {
    ["x", "z"].map(|k| tag[k].as_int().unwrap())
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TRIAL_BLOCKS from TrialBlockVectors.java"]
fn stock_trials() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_TRIAL_BLOCKS").unwrap()).unwrap();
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
    let table = TrialBlocks::overworld(&data, &registry).unwrap();
    assert_eq!(table.resources.len(), 191);
    let mut counts = (0, 0, 0, 0);
    for seed in [12345, 0] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let layouts = Jigsaws::overworld(&data, &registry, seed, &biomes, &placements).unwrap();
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let start = layouts
                .in_chunk(coords(row))
                .unwrap()
                .into_iter()
                .find(|s| s.structure() == "minecraft:trial_chambers")
                .unwrap();
            assert_eq!(start.tag(), *row["saved"].as_compound().unwrap());
            counts.0 += 1;
            for target in row["targets"].as_list().unwrap() {
                let target = target.as_compound().unwrap();
                let chunk = coords(target);
                let mut random = slots
                    .plan(seed, chunk, [], true)
                    .unwrap()
                    .entries()
                    .find(|e| e.id == start.structure())
                    .unwrap()
                    .random();
                let mut world = World::new(chunk, &registry);
                table
                    .place_with(&mut world, chunk, &start, &mut random, World::effect)
                    .unwrap();
                world.verify(target, &mut random);
                counts.1 += 1;
                counts.2 += world.events.len();
                counts.3 += world.loads.len();
            }
        }
    }
    assert_eq!(counts, (6, 459, 730_851, 904));
}

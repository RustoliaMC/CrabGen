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
fn incomplete_bounds_are_invalid() {
    let clip = Bounds {
        min: [0; 3],
        max: [15; 3],
    };
    assert!(intersects(&Compound::new(), clip).is_err());
    let bad = Compound::from([("BB".into(), Tag::IntArray(vec![0, 0, 0, 1, -1, 1]))]);
    assert!(intersects(&bad, clip).is_err());
}

struct World {
    chunk: [i32; 2],
    blocks: BTreeMap<Pos, StateId>,
    initial: [StateId; 5],
    events: Vec<[i32; 5]>,
    loads: Vec<(Pos, StateId, Compound)>,
    mobs: Vec<Tag>,
    features: Vec<Tag>,
}

impl World {
    fn new(registry: &BlockRegistry) -> Self {
        let initial = ["air", "dirt", "ice", "grass_block", "water"]
            .map(|id| registry.default_state(id).unwrap());
        Self {
            chunk: [0; 2],
            blocks: BTreeMap::new(),
            initial,
            events: Vec::new(),
            loads: Vec::new(),
            mobs: Vec::new(),
            features: Vec::new(),
        }
    }

    fn prepare(&mut self, chunk: [i32; 2]) {
        self.chunk = chunk;
        self.events.clear();
        self.loads.clear();
        self.features.clear();
        self.mobs.clear();
    }

    fn event(&mut self, [x, y, z]: Pos, code: i32, arg: i32) {
        self.events.push([x, y, z, code, arg]);
    }

    fn effect(&mut self, effect: Effect) -> Result<(), Error> {
        match effect {
            Effect::BlockEntity { at, state, nbt } => {
                assert_eq!(self.blocks[&at], state);
                self.event(at, -4, i32::from(state.get()));
                self.loads.push((at, state, *nbt));
            }
            Effect::Changed(at) => self.event(at, -4, i32::from(self.blocks[&at].get())),
            Effect::FluidTick { at, state, delay } => {
                assert_eq!(state, self.initial[4]);
                self.event(at, -1, i32::try_from(delay).unwrap());
            }
            Effect::PoolEntity {
                anchor,
                nbt,
                finalize,
            } => self.mob(anchor, &nbt, finalize),
            _ => return Err(Error::Field("settlement effect")),
        }
        Ok(())
    }

    fn mob(&mut self, anchor: Pos, nbt: &Compound, finalize: bool) {
        assert!(!nbt.contains_key("UUID"));
        if let Some(at) = nbt.get("block_pos") {
            assert_eq!(*at, Tag::IntArray(anchor.to_vec()));
        }
        let position = nbt["Pos"].as_list().unwrap();
        // A camel's clipping anchor is distinct from the block containing
        // its transformed fractional position.
        self.event(
            containing(position),
            -3,
            i32::try_from(self.mobs.len()).unwrap(),
        );
        let rotation = nbt["Rotation"].as_list().unwrap();
        self.mobs.push(Tag::Compound(Compound::from([
            ("id".into(), nbt["id"].clone()),
            ("x".into(), position[0].clone()),
            ("y".into(), position[1].clone()),
            ("z".into(), position[2].clone()),
            ("yaw".into(), rotation[0].clone()),
            ("pitch".into(), rotation[1].clone()),
            ("finalize".into(), Tag::Byte(i8::from(finalize))),
        ])));
    }

    fn verify(&self, target: &Compound, random: &mut Random) {
        let Tag::IntArray(trace) = &target["events"] else {
            panic!("events")
        };
        let (expected, tail) = trace.as_chunks::<5>();
        assert_eq!(tail, &[] as &[i32]);
        for (i, (found, want)) in self.events.iter().zip(expected).enumerate() {
            let end = if want[3] >= 0 { 4 } else { 5 };
            assert_eq!(found[..end], want[..end], "{:?} event {i}", self.chunk);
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
        assert_eq!(
            self.mobs,
            target["mobs"].as_list().unwrap(),
            "{:?}",
            self.chunk
        );
        assert_eq!(
            self.features,
            target["features"].as_list().unwrap(),
            "{:?}",
            self.chunk
        );
        assert_eq!(Some(random.count()), target["draws"].as_int());
        assert_eq!(Some(random.next_long()), target["next"].as_long());
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "finite pilot coordinates fit in i32"
)]
fn containing(position: &[Tag]) -> Pos {
    std::array::from_fn(|i| {
        let Tag::Double(v) = position[i] else {
            panic!("position")
        };
        v.floor() as i32
    })
}

impl PlacementContext for World {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        assert_eq!(source, HeightSource::WorldSurfaceWg);
        assert_eq!(self.chunk, [x >> 4, z >> 4]);
        Some(66 + (x + 3 * z).rem_euclid(7))
    }
    fn block(&self, [x, y, z]: Pos) -> Option<StateId> {
        assert!((x >> 4).abs_diff(self.chunk[0]) <= 1 && (z >> 4).abs_diff(self.chunk[1]) <= 1);
        let index = match (3 * x + 7 * y + 11 * z).rem_euclid(17) {
            0 => 2,
            1 => 3,
            2..=4 => 4,
            _ => usize::from(y < 70),
        };
        Some(*self.blocks.get(&[x, y, z]).unwrap_or(&self.initial[index]))
    }
}

impl OreWorld for World {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), crate::ores::Error> {
        assert_eq!(self.chunk, [at[0] >> 4, at[2] >> 4]);
        self.blocks.insert(at, state);
        self.event(at, i32::from(state.get()), 0);
        Ok(())
    }
}
fn coords(tag: &Compound) -> [i32; 2] {
    ["x", "z"].map(|k| tag[k].as_int().unwrap())
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_SETTLEMENT_BLOCKS from SettlementBlockVectors.java"]
fn stock_settlements() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_SETTLEMENT_BLOCKS").unwrap()).unwrap();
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
    let table = SettlementBlocks::overworld(&data, &registry).unwrap();
    assert_eq!(table.templates.len(), 780);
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
                .find(|s| {
                    s.structure().starts_with("minecraft:village_")
                        || s.structure().starts_with("minecraft:abandoned_camp_")
                })
                .unwrap();
            assert_eq!(start.tag(), *row["saved"].as_compound().unwrap());
            counts.0 += 1;
            let mut world = World::new(&registry);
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
                world.prepare(chunk);
                table
                    .place_with(
                        &mut world,
                        chunk,
                        &start,
                        &mut random,
                        World::effect,
                        |w, id, at, rng| {
                            w.event(at, -5, i32::try_from(w.features.len()).unwrap());
                            w.features.push(Tag::Compound(Compound::from([
                                ("id".into(), Tag::String(id.into())),
                                ("draw".into(), Tag::Int(rng.next_int())),
                            ])));
                            Ok::<_, Error>(())
                        },
                    )
                    .unwrap();
                world.verify(target, &mut random);
                counts.1 += 1;
                counts.2 += world.events.len();
                counts.3 += world.loads.len();
            }
        }
    }
    assert_eq!(counts, (9, 631, 34_205, 98));
}

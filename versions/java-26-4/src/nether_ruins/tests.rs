use super::*;
use crate::{
    beardifier::Beardifier,
    decoration::{HeightSource, PlacementContext},
    ores::OreWorld,
    postprocess,
    template_blocks::{Effect, Error as PlacementError},
};
use crabgen_data::blocks::BlockRegistry;
use crabgen_nbt::{Limits, decode};
use crabgen_worldgen::random::Xoroshiro;
use std::{env, fs};

#[test]
fn invalid_world_bounds_are_rejected_before_column_sampling() {
    assert!(influences([1_875_000, 0], &[]).is_err());
    assert_eq!(influences([0; 2], &[]).unwrap(), &[]);
}

fn numbers<const N: usize>(value: &Tag) -> &[[i32; N]] {
    let Tag::IntArray(raw) = value else {
        panic!("expected integer array")
    };
    let (rows, tail) = raw.as_chunks();
    assert_eq!(tail, &[] as &[i32]);
    rows
}

fn stock(mut check: impl FnMut(&NetherRuins<'_>, &Generated, &Compound), all: bool) {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_NETHER_RUINS").unwrap()).unwrap();
    let doc = decode(&bytes, Limits::default()).unwrap();
    let mut counts = [0; 4];
    for seed in [0, 12_345] {
        let terrain = Terrain::new(&data, seed).unwrap();
        let ruins = NetherRuins::new(&data, &terrain).unwrap();
        for value in doc.root["rows"].as_list().unwrap() {
            let row = value.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) || (!all && !row.contains_key("targets")) {
                continue;
            }
            let fossil = row["fossil"].as_byte().unwrap() != 0;
            let (grid, key) = if fossil {
                (&ruins.fossils, FOSSIL)
            } else {
                (&ruins.portals, PORTAL)
            };
            let query = numbers(&row["query"])[0];
            let owner = numbers(&row["owner"])[0];
            assert_eq!(grid.candidate(seed, query).unwrap().position, owner);
            let found = ruins
                .generate(owner)
                .unwrap()
                .into_iter()
                .find(|s| s.structure() == key);
            counts[0] += 1;
            let Some(expected) = row.get("start") else {
                assert!(
                    found.is_none(),
                    "unexpected {key} {seed} {owner:?} {found:?}"
                );
                continue;
            };
            let start = found.unwrap_or_else(|| panic!("missing {key} {seed} {owner:?}"));
            assert_eq!(
                start.tag(),
                *expected.as_compound().unwrap(),
                "{key} {seed} {owner:?}"
            );
            let bb = start.bounds();
            assert_eq!([bb.min, bb.max], numbers(&row["box"]));
            counts[1] += 1;
            if let Some(targets) = row.get("targets") {
                counts[2] += 1;
                counts[3] += targets.as_list().unwrap().len();
                check(&ruins, &start, row);
            }
        }
    }
    assert_eq!(
        counts,
        if all {
            [2304, 1261, 54, 238]
        } else {
            [54, 54, 54, 238]
        }
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_NETHER_RUINS from NetherRuinsVectors.java"]
fn stock_layouts() {
    stock(
        |ruins, start, _| {
            let nearby = ruins.nearby(start.chunk()).unwrap();
            assert!(nearby.iter().any(|s| s.tag() == start.tag()));
        },
        true,
    );
}
type Pos = [i32; 3];
struct World<'a> {
    blocks: &'a BlockRegistry,
    states: BTreeMap<Pos, StateId>,
    post: postprocess::Rules,
    events: Vec<[i32; 4]>,
    loot: BTreeMap<Pos, Compound>,
}

impl PlacementContext for World<'_> {
    fn block(&self, at: Pos) -> Option<StateId> {
        self.states.get(&at).copied()
    }
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, source: HeightSource, _: [i32; 2]) -> Option<i32> {
        assert_eq!(source, HeightSource::WorldSurfaceWg);
        Some(128)
    }
}
impl OreWorld for World<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), crate::ores::Error> {
        self.event(at, i32::from(state.get()));
        if let Some(old) = self.states.insert(at, state)
            && self.blocks.state(old).unwrap().name() != self.blocks.state(state).unwrap().name()
        {
            self.loot.remove(&at);
        }
        if let Some(mark) = self.post.target(at, state, 2) {
            self.event(mark, -1);
        }
        Ok(())
    }
}
impl World<'_> {
    fn event(&mut self, [x, y, z]: Pos, code: i32) {
        self.events.push([code, x, y, z]);
    }
    fn effect(&mut self, effect: Effect) -> Result<(), PlacementError> {
        match effect {
            Effect::BlockEntity { at, state, nbt } => {
                let value =
                    crate::template_entities::block(self.blocks, at, state, Some(*nbt))?.unwrap();
                self.loot.insert(at, value);
            }
            Effect::Neighbors { at, .. } => self.event(at, -2),
            Effect::FluidTick { at, state, delay } => {
                assert_eq!(delay, 10);
                assert_eq!(Some(state), self.blocks.default_state("lava"));
                self.event(at, -3);
            }
            Effect::BlockTick { at, state, delay } => {
                assert_eq!(delay, 2);
                self.event(at, -10 - i32::from(state.get()));
            }
            Effect::Changed(_) => (),
            _ => panic!("unexpected effect"),
        }
        Ok(())
    }
}
fn replay(ruins: &NetherRuins<'_>, start: &Generated, row: &Compound) {
    let blocks = ruins.source.blocks();
    let mut world = World {
        blocks,
        events: Vec::new(),
        loot: BTreeMap::new(),
        post: postprocess::Rules::load(blocks).unwrap(),
        states: numbers(&row["initial"])
            .iter()
            .map(|&[id, x, y, z]| ([x, y, z], StateId::new(u16::try_from(id).unwrap())))
            .collect(),
    };
    for target in row["targets"].as_list().unwrap() {
        let target = target.as_compound().unwrap();
        let pos = numbers(&target["pos"])[0];
        let label = format!("{} {:?} -> {:?}", start.structure(), start.chunk(), pos);
        let mut random = WorldgenRandom::new(Xoroshiro::new(0));
        let seed = random.set_decoration_seed(ruins.source.seed(), pos[0] * 16, pos[1] * 16);
        random.set_feature_seed(
            seed,
            row["index"].as_int().unwrap(),
            row["step"].as_int().unwrap(),
        );
        let before = random.count();
        world.events.clear();
        ruins
            .place(&mut world, pos, start, &mut random, World::effect)
            .unwrap_or_else(|err| panic!("{label}: {err:?}"));
        let expected = numbers(&target["events"]);
        for (i, (got, want)) in world.events.iter().zip(expected).enumerate() {
            assert_eq!(got, want, "{label} event {i}");
            assert!((got[1] >> 4).abs_diff(pos[0]) <= 1 && (got[3] >> 4).abs_diff(pos[1]) <= 1);
        }
        assert_eq!(world.events.len(), expected.len(), "{label}");
        assert_eq!(
            Some(random.count() - before),
            target["draws"].as_int(),
            "{label}"
        );
        assert_eq!(
            Some(random.next_long()),
            target["next"].as_long(),
            "{label}"
        );
    }
    let loot = row["loot"]
        .as_list()
        .unwrap()
        .iter()
        .map(|v| {
            let value = v.as_compound().unwrap();
            (
                ["x", "y", "z"].map(|key| value[key].as_int().unwrap()),
                value.clone(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(world.loot, loot);
}
#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_NETHER_RUINS from NetherRuinsVectors.java"]
fn stock_placement() {
    stock(replay, false);
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_NETHER_RUINS from NetherRuinsVectors.java"]
fn stock_initial_terrain() {
    let mut reads = 0;
    stock(
        |ruins, start, row| {
            let mut worker = ruins.source.worker();
            let mut chunks = BTreeMap::new();
            for &[id, x, y, z] in numbers(&row["initial"]) {
                let pos = [x >> 4, z >> 4];
                let blocks = chunks.entry(pos).or_insert_with(|| {
                    let rigid = influences(pos, std::slice::from_ref(start)).unwrap();
                    let shape = Beardifier::new(rigid, Vec::new());
                    worker.with_structures(pos, &shape).unwrap().blocks
                });
                let index = usize::try_from((x & 15) + (z & 15) * 16 + y * 256).unwrap();
                assert_eq!(
                    i32::from(blocks[index].get()),
                    id,
                    "{} {:?} at {x},{y},{z}",
                    start.structure(),
                    start.chunk()
                );
                reads += 1;
            }
        },
        false,
    );
    assert_eq!(reads, 27_589);
}

#[test]
fn density_uses_the_piece_not_the_inflated_reference() {
    let reference = Bounds {
        min: [-12, 22, -12],
        max: [16, 60, 16],
    };
    let exact = Bounds {
        min: [0, 34, 0],
        max: [4, 48, 4],
    };
    let child = Compound::from([
        ("id".into(), Tag::String("minecraft:nefos".into())),
        ("BB".into(), Tag::IntArray([exact.min, exact.max].concat())),
    ]);
    let start = Generated::new([0, 0], FOSSIL.into(), reference, vec![child]);
    let visits = [start];
    assert_eq!(
        influences([1, 1], &visits).unwrap(),
        [Rigid::new(exact.min, exact.max, Adjustment::BeardThin, 0).unwrap()]
    );
    assert_eq!(influences([1, 2], &visits).unwrap(), &[]);
    let invalid = Generated::new([0, 0], FOSSIL.into(), reference, vec![]);
    assert!(matches!(
        influences([1, 1], &[invalid]),
        Err(Error::Field("fossil children"))
    ));
}

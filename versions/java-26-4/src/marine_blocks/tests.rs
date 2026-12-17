use super::*;
use crate::{
    decoration::{Decoration, PlacementContext},
    pieces::{Generated, Pieces},
    starts::Start,
};
use crabgen_nbt::{Limits, decode};
use std::{cell::RefCell, env, fs};

#[test]
fn warm_ruins_are_not_cold_ruins() {
    assert_eq!(
        Family::parse("minecraft:ocean_ruin_warm").unwrap().biome(),
        Some("WARM")
    );
    assert_eq!(
        Family::parse("minecraft:ocean_ruin_cold").unwrap().biome(),
        Some("COLD")
    );
    assert!(Family::parse("minecraft:ocean_ruin").is_err());
}

fn coords(tag: &Compound) -> [i32; 2] {
    ["x", "z"].map(|k| tag[k].as_int().unwrap())
}

fn values<const N: usize>(tag: &Tag) -> &[[i32; N]] {
    let Tag::IntArray(data) = tag else {
        panic!("expected int array")
    };
    let (rows, extra) = data.as_chunks();
    assert_eq!(extra, &[] as &[i32]);
    rows
}

struct World<'a> {
    registry: &'a BlockRegistry,
    blocks: BTreeMap<Pos, StateId>,
    heights: BTreeMap<(i32, [i32; 2]), i32>,
    events: RefCell<Vec<[i32; 5]>>,
    loot: BTreeMap<Pos, (String, i64)>,
    chunk: [i32; 2],
}

impl<'a> World<'a> {
    fn new(row: &Compound, registry: &'a BlockRegistry) -> Self {
        let blocks = values::<4>(&row["initial"])
            .iter()
            .map(|&[x, y, z, id]| ([x, y, z], StateId::new(u16::try_from(id).unwrap())))
            .collect();
        Self {
            registry,
            blocks,
            heights: BTreeMap::new(),
            events: RefCell::default(),
            loot: BTreeMap::new(),
            chunk: [0; 2],
        }
    }

    fn event(&self, code: i32, [x, y, z]: Pos, arg: i32) {
        self.events.borrow_mut().push([code, x, y, z, arg]);
    }

    fn verify_range(&self, [x, _, z]: Pos) {
        assert!(
            (x >> 4).abs_diff(self.chunk[0]) <= 1 && (z >> 4).abs_diff(self.chunk[1]) <= 1,
            "{:?} {x} {z}",
            self.chunk
        );
    }

    fn handle(&mut self, effect: Effect) -> Result<(), Error> {
        match effect {
            Effect::Neighbors { at, state } => self.event(-6, at, i32::from(state.get())),
            Effect::FluidTick { at, state, delay } => {
                let code = match self.registry.state(state).unwrap().name() {
                    "minecraft:water" => -1,
                    "minecraft:lava" => -2,
                    _ => return Err(Error::Effect(at)),
                };
                self.event(code, at, i32::try_from(delay).unwrap());
            }
            Effect::BlockTick { at, state, delay } => self.event(
                -10 - i32::from(state.get()),
                at,
                i32::try_from(delay).unwrap(),
            ),
            Effect::Drowned(at) => self.event(-3, at, 0),
            Effect::Changed(at) => self.event(-4, at, i32::from(self.blocks[&at].get())),
            Effect::Loot {
                at,
                table,
                loot_seed,
            } => {
                self.event(-4, at, i32::from(self.blocks[&at].get()));
                self.loot.insert(at, (table.into(), loot_seed));
            }
            Effect::BlockEntity { at, state, nbt } => {
                self.event(-4, at, i32::from(state.get()));
                let saved =
                    crate::template_entities::block(self.registry, at, state, Some(*nbt))?.unwrap();
                if let Some(id) = saved.get("LootTable").and_then(Tag::as_str) {
                    if id.starts_with("minecraft:archaeology/") {
                        assert_eq!(saved["id"].as_str(), Some("minecraft:brushable_block"));
                    }
                    self.loot.insert(
                        at,
                        (
                            id.into(),
                            saved
                                .get("LootTableSeed")
                                .and_then(Tag::as_long)
                                .unwrap_or(0),
                        ),
                    );
                }
            }
            _ => panic!("unexpected marker"),
        }
        Ok(())
    }

    fn prepare(&mut self, target: &Compound) {
        self.chunk = coords(target);
        self.events.get_mut().clear();
        self.heights = values::<5>(&target["events"])
            .iter()
            .filter(|e| matches!(e[0], -7 | -8))
            .map(|&[code, x, y, z, _]| ((code, [x, z]), y))
            .collect();
    }

    fn compare(&self, target: &Compound, random: &mut Random, label: &str) {
        let events = self.events.borrow();
        let expected = values::<5>(&target["events"]);
        for (index, (found, want)) in events.iter().zip(expected).enumerate() {
            let len = if want[0] >= 0 { 4 } else { 5 };
            assert_eq!(found[..len], want[..len], "{label} event {index}");
        }
        assert_eq!(events.len(), expected.len(), "{label}");
        let expected = target["loot"]
            .as_list()
            .unwrap()
            .iter()
            .map(|tag| {
                let tag = tag.as_compound().unwrap();
                (
                    values::<3>(&tag["at"])[0],
                    (
                        tag["table"].as_str().unwrap().to_owned(),
                        tag["seed"].as_long().unwrap(),
                    ),
                )
            })
            .collect::<BTreeMap<_, _>>();
        assert_eq!(self.loot, expected, "{label}");
        assert_eq!(Some(random.count()), target["draws"].as_int(), "{label}");
        assert_eq!(
            Some(random.next_long()),
            target["next"].as_long(),
            "{label}"
        );
    }
}

impl PlacementContext for World<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, source: HeightSource, column: [i32; 2]) -> Option<i32> {
        let code = match source {
            HeightSource::WorldSurfaceWg => -8,
            HeightSource::OceanFloorWg => -7,
            HeightSource::Live(_) => panic!("live height"),
        };
        let height = *self.heights.get(&(code, column))?;
        let at = [column[0], height, column[1]];
        self.verify_range(at);
        self.event(code, at, 0);
        Some(height)
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        self.verify_range(at);
        self.blocks.get(&at).copied()
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), crate::ores::Error> {
        self.verify_range(at);
        if let Some(old) = self.blocks.insert(at, state)
            && self.registry.state(old).unwrap().name()
                != self.registry.state(state).unwrap().name()
        {
            self.loot.remove(&at);
        }
        self.event(i32::from(state.get()), at, 0);
        Ok(())
    }
}

fn start(row: &Compound, pieces: &Pieces) -> Generated {
    let id = row["id"].as_str().unwrap();
    let [x, z] = coords(row).map(|c| c * 16 + 8);
    let set = if id.starts_with("minecraft:ocean_ruin_") {
        "minecraft:ocean_ruins"
    } else {
        "minecraft:shipwrecks"
    };
    pieces
        .generate(&Start {
            set: set.into(),
            structure: id.into(),
            position: [x, 90, z],
        })
        .unwrap()
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_MARINE_BLOCKS from MarineBlockVectors.java"]
fn stock_marine() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_MARINE_BLOCKS").unwrap()).unwrap();
    let doc = decode(&bytes, Limits::default()).unwrap();
    let schedule = Decoration::overworld(&data).unwrap();
    // The stock GameTestServer used for CappedProcessor has its own
    // level seed. The starts and decoration use each row's world seed.
    let table =
        MarineBlocks::overworld(&data, &registry, doc.root["level_seed"].as_long().unwrap())
            .unwrap();
    let mut counts = (0, 0);
    for seed in [12345, 0] {
        let pieces = Pieces::overworld(&data, &registry, seed).unwrap();
        let mut progress = Progress::default();
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let start = start(row, &pieces);
            let mut world = World::new(row, &registry);
            for target in row["targets"].as_list().unwrap() {
                let target = target.as_compound().unwrap();
                world.prepare(target);
                let chunk = world.chunk;
                let mut random = schedule
                    .plan(seed, chunk, [], true)
                    .unwrap()
                    .entries()
                    .find(|e| e.id == start.structure())
                    .unwrap()
                    .random();
                let label = format!("{} {:?} -> {chunk:?}", start.structure(), start.chunk());
                table
                    .place_with(
                        &mut world,
                        chunk,
                        &start,
                        &mut progress,
                        &mut random,
                        World::handle,
                    )
                    .unwrap_or_else(|err| panic!("{label} {err:?}"));
                world.compare(target, &mut random, &label);
                let save = progress.apply(&start);
                let wanted = target["saved"].as_compound().unwrap();
                assert_eq!(save, *wanted, "{label}");
                counts.1 += 1;
            }
            counts.0 += 1;
        }
    }
    assert_eq!(counts, (61, 270));
}

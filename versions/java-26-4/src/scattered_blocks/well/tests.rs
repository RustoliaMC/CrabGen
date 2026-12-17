use super::*;
use crate::{
    branches::Branches,
    decoration::{HeightSource, Modifiers, PlacementContext},
    ores,
    template_blocks::Effect as Request,
    template_entities,
};
use crabgen_nbt::{Compound, Limits, decode};
use crabgen_worldgen::random::Xoroshiro;
use std::{env, fs};

struct World<'a> {
    blocks: &'a BlockRegistry,
    y: i32,
    wet: bool,
    states: BTreeMap<Pos, StateId>,
    entities: BTreeMap<Pos, Compound>,
    events: Vec<[i32; 5]>,
}

impl PlacementContext for World<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        if let Some(&id) = self.states.get(&at) {
            return Some(id);
        }
        self.blocks.default_state(if at[1] <= self.y {
            "sand"
        } else if self.wet {
            "water"
        } else {
            "air"
        })
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        self.states.insert(at, state);
        self.entities.remove(&at);
        self.event(i32::from(state.get()), at, 0);
        Ok(())
    }
}

impl World<'_> {
    fn event(&mut self, code: i32, [x, y, z]: Pos, data: i32) {
        self.events.push([code, x, y, z, data]);
    }
    fn effect(&mut self, request: Effect) -> Result<(), Error> {
        let Effect::Template(effect) = request else {
            panic!("unexpected well effect")
        };
        match effect {
            Request::BlockEntity { at, state, nbt } => {
                self.event(-1, at, 0);
                let saved = template_entities::block(self.blocks, at, state, Some(*nbt))?.unwrap();
                self.entities.insert(at, saved);
            }
            Request::Changed(at) => self.event(-1, at, 0),
            Request::Neighbors { at, state } => self.event(-3, at, i32::from(state.get())),
            Request::BlockTick { at, state, delay } | Request::FluidTick { at, state, delay } => {
                let code = match self.blocks.state(state).unwrap().name() {
                    "minecraft:water" => -2,
                    "minecraft:sand" => -4,
                    "minecraft:suspicious_sand" => -5,
                    _ => panic!("unexpected tick"),
                };
                self.event(code, at, i32::try_from(delay).unwrap());
            }
            _ => panic!("unexpected {effect:?}"),
        }
        Ok(())
    }

    fn check(&self, row: &Compound, seed: i64) {
        let Tag::IntArray(expected) = &row["events"] else {
            panic!("events")
        };
        let (expected, tail) = expected.as_chunks::<5>();
        assert_eq!(tail, &[] as &[i32]);
        for (i, (event, reference)) in self.events.iter().zip(expected).enumerate() {
            assert_eq!(event, reference, "seed {seed} event {i}");
        }
        assert_eq!(self.events.len(), expected.len());
        let saved = row["entities"].as_list().unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(self.entities.len(), saved.len());
        for entity in saved {
            let nbt = entity.as_compound().unwrap();
            let at = ["x", "y", "z"].map(|key| nbt[key].as_int().unwrap());
            assert_eq!(self.entities[&at], *nbt);
        }
    }
}

#[test]
fn missing_well_processor_is_invalid() {
    assert!(!loot_rule(&serde_json::json!({"processors":[]})));
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_WELLS from DesertWellVectors"]
fn stock_wells() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let table = ScatteredBlocks::overworld(&data, &blocks, 0).unwrap();
    let modifiers = Modifiers::with_blocks(&data, &blocks).unwrap();
    let graph = Branches::load(&data, &blocks, &modifiers).unwrap();
    assert_eq!(
        graph
            .terminals()
            .filter(|leaf| table.supports_well(leaf.id))
            .count(),
        3
    );
    let bytes = fs::read(env::var_os("CRABGEN_WELLS").unwrap()).unwrap();
    let doc = decode(&bytes, Limits::default()).unwrap();
    let rows = doc.root["rows"].as_list().unwrap();
    assert_eq!(rows.len(), 64);
    for row in rows {
        let row = row.as_compound().unwrap();
        let Tag::IntArray(at) = &row["at"] else {
            panic!("origin")
        };
        let at: Pos = at.as_slice().try_into().unwrap();
        let seed = row["seed"].as_long().unwrap();
        let mut random = Random::new(Xoroshiro::new(seed));
        let mut world = World {
            blocks: &blocks,
            y: at[1],
            wet: row["wet"] == Tag::Byte(1),
            states: BTreeMap::new(),
            entities: BTreeMap::new(),
            events: Vec::new(),
        };
        let success = graph
            .visit::<_, Box<dyn std::error::Error>>(
                &modifiers,
                &mut world,
                ID,
                at,
                &mut random,
                |world, terminal, pos, random| {
                    Ok(table.desert_well_with(world, terminal.id, pos, random, World::effect)?)
                },
            )
            .unwrap();
        assert_eq!(Tag::Byte(i8::from(success)), row["success"]);
        assert_eq!(Some(random.count()), row["draws"].as_int());
        assert_eq!(Some(random.next_long()), row["next"].as_long());
        world.check(row, seed);
    }
}

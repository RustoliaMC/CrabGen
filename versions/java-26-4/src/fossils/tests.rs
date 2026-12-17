use super::*;
use crate::{decoration::PlacementContext, ores};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_nbt::{Compound, Limits, Tag, decode};
use std::{cell::RefCell, collections::BTreeMap, env, fs};

struct World<'a> {
    blocks: &'a BlockRegistry,
    states: BTreeMap<Pos, StateId>,
    heights: BTreeMap<[i32; 2], i32>,
    events: RefCell<Vec<[i32; 5]>>,
}

impl PlacementContext for World<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        assert_eq!(source, HeightSource::OceanFloorWg);
        let y = *self.heights.get(&[x, z])?;
        self.events.borrow_mut().push([-1, x, y, z, 0]);
        Some(y)
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        self.states.get(&at).copied()
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        self.states.insert(at, state);
        self.event(i32::from(state.get()), at, 0);
        Ok(())
    }
}

fn arrays<const N: usize>(tag: &Tag) -> &[[i32; N]] {
    let Tag::IntArray(values) = tag else {
        panic!("array")
    };
    let (rows, tail) = values.as_chunks();
    assert_eq!(tail, &[] as &[i32]);
    rows
}

impl<'a> World<'a> {
    fn new(blocks: &'a BlockRegistry, row: &Compound) -> Self {
        let states = arrays::<4>(&row["initial"])
            .iter()
            .map(|&[id, x, y, z]| ([x, y, z], StateId::new(u16::try_from(id).unwrap())))
            .collect();
        let heights = arrays::<5>(&row["events"])
            .iter()
            .filter(|r| r[0] == -1)
            .map(|&[_, x, y, z, _]| ([x, z], y))
            .collect();
        Self {
            blocks,
            states,
            heights,
            events: RefCell::default(),
        }
    }
    fn event(&mut self, code: i32, [x, y, z]: Pos, data: i32) {
        self.events.get_mut().push([code, x, y, z, data]);
    }
    fn handle(&mut self, effect: &Effect) -> Result<(), Error> {
        match *effect {
            Effect::Neighbors { at, state } => self.event(-3, at, i32::from(state.get())),
            Effect::BlockTick { at, state, delay } => self.event(
                -5 - i32::from(state.get()),
                at,
                i32::try_from(delay).map_err(|_| Error::Effect(at))?,
            ),
            Effect::FluidTick { at, state, delay } => {
                let code = match self.blocks.state(state).unwrap().name() {
                    "minecraft:water" => -2,
                    "minecraft:lava" => -4,
                    _ => panic!("unrecognized fluid"),
                };
                self.event(
                    code,
                    at,
                    i32::try_from(delay).map_err(|_| Error::Effect(at))?,
                );
            }
            _ => panic!("unexpected {effect:?}"),
        }
        Ok(())
    }
}

#[test]
fn fossil_ids_are_configured_ids() {
    assert!(Fossils::supports("minecraft:fossil_diamonds"));
    assert!(Fossils::supports("minecraft:fossil_coal"));
    assert!(!Fossils::supports("minecraft:nether_fossil"));
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_FOSSILS from FossilVectors"]
fn stock_fossils() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let table = Fossils::overworld(&data, &blocks).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_FOSSILS").unwrap()).unwrap();
    let doc = decode(&bytes, Limits::default()).unwrap();
    let rows = doc.root["rows"].as_list().unwrap();
    assert_eq!(rows.len(), 512);
    let mut accepted = 0;
    let mut terrain = 0;
    for row in rows {
        let row = row.as_compound().unwrap();
        let mut world = World::new(&blocks, row);
        let id = row["id"].as_str().unwrap();
        let at = arrays::<3>(&row["at"])[0];
        let seed = row["seed"].as_long().unwrap();
        let mut random = Random::new(Xoroshiro::new(seed));
        let success = table
            .place_with(&mut world, id, at, &mut random, |world, effect| {
                world.handle(&effect)
            })
            .unwrap();
        assert_eq!(Tag::Byte(i8::from(success)), row["success"], "{id} {seed}");
        assert_eq!(Some(random.count()), row["draws"].as_int(), "{id} {seed}");
        assert_eq!(
            Some(random.next_long()),
            row["next"].as_long(),
            "{id} {seed}"
        );
        let actual = world.events.into_inner();
        let expected = arrays::<5>(&row["events"]);
        for (i, (a, b)) in actual.iter().zip(expected).enumerate() {
            assert_eq!(a, b, "{id} seed {seed} event {i}");
        }
        assert_eq!(actual.len(), expected.len(), "{id} {seed}");
        accepted += usize::from(success);
        terrain += usize::from(success && row["mode"].as_int() == Some(-1));
    }
    assert_eq!((accepted, terrain), (320, 63));
}

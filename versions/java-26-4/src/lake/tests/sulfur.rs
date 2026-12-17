//! Replay stock water lake calls, configured sequences and full placements.

use super::*;
use crate::{
    branches::Branches,
    decoration::Modifiers,
    simple_blocks::{self, SimpleBlocks, SimpleWorld},
};
use crabgen_data::DataPack;
use std::str::Lines;

struct Climate(u8);

impl PlacementContext for Climate {
    fn biome(&self, _: Pos) -> Option<&str> {
        Some(if (8..=10).contains(&self.0) {
            "minecraft:snowy_plains"
        } else {
            "minecraft:sulfur_caves"
        })
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
}

impl<F: Fn(Pos) -> StateId> FreezeWorld for World<'_, F> {
    fn block_light(&self, _: Pos) -> Option<u8> {
        Some(self.light)
    }
}

impl<F: Fn(Pos) -> StateId> SimpleWorld for World<'_, F> {
    fn schedule_block_tick(
        &mut self,
        at: Pos,
        state: StateId,
        delay: u32,
    ) -> Result<(), simple_blocks::Error> {
        self.events.push(Event::Tick(at, state, delay));
        Ok(())
    }
    fn region_bool(&mut self) -> Result<bool, simple_blocks::Error> {
        panic!("unexpected region draw")
    }
}

fn input(blocks: &BlockRegistry, mode: u8, center: Pos, at: Pos) -> StateId {
    if !(-64..320).contains(&at[1]) {
        return blocks.default_state("void_air").unwrap();
    }
    let [x, y, z] = std::array::from_fn(|i| at[i] - center[i]);
    let name = match mode {
        1 => "deepslate",
        2 if y == 0 => "sulfur_spike",
        3 if (x, y, z) == (1, 0, 2) => "sulfur_spike",
        4 if y < 0 => "water",
        5 if y < 0 => return blocks.state_id("water", [("level", "1")]).unwrap(),
        6 if y == 1 => "water",
        7 => match (x + 3 * z).rem_euclid(5) {
            0 => "bedrock",
            1 => "oak_log",
            2 => "chest",
            3 if y < 0 => "dirt",
            3 => "oak_leaves",
            _ => "stone",
        },
        8..=11 if (x, y, z) == (-8, 0, -8) => "water",
        12 if y == 0 && (x - z) % 7 == 0 => "sulfur_spike",
        13 if y == 0 && (x + z) % 5 == 0 => "potent_sulfur",
        14 if y < 0 => "lava",
        15 if y < 0 => "air",
        _ if y <= 0 => "sulfur",
        _ => "air",
    };
    blocks.default_state(name).unwrap()
}

fn entities(blocks: &BlockRegistry, lines: &mut Lines<'_>) {
    let at = [-17, 27, 511];
    assert!(potent_sulfur(blocks, at, blocks.default_state("sulfur").unwrap()).is_none());
    for _ in 0..5 {
        let mut row = lines.next().unwrap().split_ascii_whitespace();
        assert_eq!(row.next(), Some("entity"));
        let state = StateId::new(row.next().unwrap().parse().unwrap());
        let id = row.next().unwrap();
        let mut expected = Compound::from([
            ("id".into(), Tag::String(id.into())),
            ("components".into(), Tag::Compound(Compound::new())),
        ]);
        for key in ["x", "y", "z", "countdown"] {
            expected.insert(key.into(), Tag::Int(row.next().unwrap().parse().unwrap()));
        }
        assert_eq!(row.next(), None);
        assert_eq!(potent_sulfur(blocks, at, state).unwrap(), expected);
    }
}

struct Setup {
    lake: Lake,
    freeze: Freeze,
    graph: Branches,
    modifiers: Modifiers,
    simple: SimpleBlocks,
}

impl Setup {
    fn load(data: &DataPack, blocks: &BlockRegistry) -> Self {
        let modifiers = Modifiers::with_blocks(data, blocks).unwrap();
        let graph = Branches::load(data, blocks, &modifiers).unwrap();
        Self {
            lake: Lake::load(data, blocks).unwrap(),
            freeze: Freeze::load(data, blocks).unwrap(),
            simple: SimpleBlocks::load(data, blocks, &graph).unwrap(),
            modifiers,
            graph,
        }
    }

    fn sequence<F: Fn(Pos) -> StateId>(
        &self,
        world: &mut World<'_, F>,
        origin: Pos,
        random: &mut Random,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        self.graph.visit(
            &self.modifiers,
            world,
            "minecraft:sulfur_pool",
            origin,
            random,
            |world, leaf, pos, rng| -> Result<bool, Box<dyn std::error::Error>> {
                Ok(match leaf.id {
                    "minecraft:sulfur_pool#/features/0/feature" => {
                        self.lake.place_sulfur(world, pos, rng, &self.freeze)?
                    }
                    "minecraft:sulfur_pool#/features/1/feature" => {
                        self.simple.place(world, leaf.id, pos, rng)?
                    }
                    _ => panic!("unknown terminal {leaf:?}"),
                })
            },
        )
    }

    fn placed<F: Fn(Pos) -> StateId>(
        &self,
        world: &mut World<'_, F>,
        origin: Pos,
        seed: i64,
        random: &mut Random,
    ) -> bool {
        let chunk = [origin[0] / 16, origin[2] / 16];
        let plan = self
            .modifiers
            .schedule()
            .plan(seed, chunk, ["minecraft:sulfur_caves"], false)
            .unwrap();
        let slot = plan
            .entries()
            .find(|e| e.id == "minecraft:sulfur_pool")
            .unwrap();
        random.set_decoration_seed(seed, origin[0], origin[2]);
        self.modifiers
            .visit(slot, chunk, random, world, |world, id, pos, rng| {
                assert_eq!(id, "minecraft:sulfur_pool");
                self.sequence(world, pos, rng)
            })
            .unwrap()
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_SULFUR_POOL from SulfurPoolVectors.java"]
fn stock_sulfur() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let features = Setup::load(&data, &blocks);
    let text = std::fs::read_to_string(std::env::var_os("CRABGEN_SULFUR_POOL").unwrap()).unwrap();
    let mut lines = text.lines();
    entities(&blocks, &mut lines);
    let mut counts = [[0usize; 5]; 3];
    while let Some(header) = lines.next() {
        let mut row = header.split_ascii_whitespace();
        let kind = row.next().unwrap();
        let mode = row.next().unwrap().parse().unwrap();
        let seed = row.next().unwrap().parse().unwrap();
        let mut coord = || row.next().unwrap().parse::<i32>().unwrap();
        let origin = if kind == "placed" {
            [coord() * 16, 0, coord() * 16]
        } else {
            [coord(), coord(), coord()]
        };
        let mut random = Random::new(Xoroshiro::new(seed));
        let climate = Climate(mode);
        let mut world = World::new(|at| input(&blocks, mode, origin, at));
        world.light = match mode {
            9 | 10 => mode,
            _ => 0,
        };
        world.context = Some(&climate);
        let (index, success) = match kind {
            "direct" => (
                0,
                features
                    .lake
                    .place_sulfur(&mut world, origin, &mut random, &features.freeze)
                    .unwrap(),
            ),
            "sequence" => (
                1,
                features.sequence(&mut world, origin, &mut random).unwrap(),
            ),
            "placed" => (2, features.placed(&mut world, origin, seed, &mut random)),
            _ => panic!("unexpected trial {header}"),
        };
        replay::compare(&mut lines, header, &world.events, success, &mut random);
        counts[index][0] += 1;
        counts[index][1] += usize::from(success);
        for event in world.events {
            let i = match event {
                Event::Write(..) => 2,
                Event::Tick(..) => 3,
                Event::Mark(..) => 4,
            };
            counts[index][i] += 1;
        }
    }
    assert_eq!(
        counts,
        [
            [160, 84, 28_988, 15_096, 12_194],
            [160, 61, 29_049, 15_096, 12_194],
            [16, 11, 28_238, 13_036, 7_960],
        ]
    );
}

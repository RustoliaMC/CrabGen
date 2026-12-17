//! Replay direct attempts and both full placement chains using independently
//! generated Rust terrain and the stock feature's ordered trace.

use super::*;
use crate::{
    decoration::Modifiers,
    heightmaps::{self, Heightmaps, Kind},
    terrain::{Chunk, Terrain},
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use std::{fs, path::Path, str::Lines};

struct Region<'a> {
    terrain: &'a Terrain,
    chunks: BTreeMap<[i32; 2], Chunk>,
    maps: Heightmaps,
    center: [i32; 2],
}

fn chunk(x: i32, z: i32) -> [i32; 2] {
    [x.div_euclid(16), z.div_euclid(16)]
}

fn index([x, y, z]: Pos) -> usize {
    usize::try_from((x & 15) + 16 * (z & 15) + 256 * (y.clamp(-64, 319) + 64)).unwrap()
}

impl<'a> Region<'a> {
    fn new(terrain: &'a Terrain, heights: &heightmaps::Rules, center: [i32; 2]) -> Self {
        let [cx, cz] = center;
        let mut worker = terrain.worker();
        let mut chunks = BTreeMap::new();
        for z in cz - 1..=cz + 1 {
            for x in cx - 1..=cx + 1 {
                let pos = [x, z];
                chunks.insert(pos, worker.generate_terrain(pos).unwrap());
            }
        }
        let maps = heights.compute(&chunks[&center].blocks).unwrap();
        Self {
            terrain,
            chunks,
            maps,
            center,
        }
    }
}

impl PlacementContext for Region<'_> {
    fn biome(&self, at @ [x, _, z]: Pos) -> Option<&str> {
        self.terrain
            .biomes()
            .name(self.chunks.get(&chunk(x, z))?.biomes[index(at)])
    }
    fn block(&self, at @ [x, y, z]: Pos) -> Option<StateId> {
        if !(-64..320).contains(&y) {
            return self.terrain.blocks().default_state("void_air");
        }
        Some(self.chunks.get(&chunk(x, z))?.blocks[index(at)])
    }
    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        assert_eq!(chunk(x, z), self.center);
        let kind = match source {
            HeightSource::WorldSurfaceWg => Kind::WorldSurface,
            HeightSource::OceanFloorWg => Kind::OceanFloor,
            HeightSource::Live(kind) => kind,
        };
        self.maps
            .get(kind)
            .first_available(u8::try_from(x & 15).unwrap(), u8::try_from(z & 15).unwrap())
    }
}

fn controlled(blocks: &BlockRegistry, case: &str, level: i32, [x, y, z]: Pos) -> StateId {
    let lower = y < level;
    let name = match case {
        "flow" if lower => return blocks.state_id("lava", [("level", "1")]).unwrap(),
        "liquid" if !lower => "water",
        "rock" | "flow" | "liquid" => "stone",
        "bedrock" => "bedrock",
        "flat" if lower => "dirt",
        "lava" if lower => "lava",
        "air" | "flat" | "lava" => "air",
        "protected" => match (x + 3 * z).rem_euclid(5) {
            0 => "bedrock",
            1 => "oak_log",
            2 => "chest",
            3 if lower => "dirt",
            3 => "oak_leaves",
            _ => "stone",
        },
        _ => panic!("unknown fixture {case}"),
    };
    blocks.default_state(name).unwrap()
}

pub(super) fn compare(
    lines: &mut Lines<'_>,
    header: &str,
    events: &[Event],
    success: bool,
    rng: &mut Random,
) {
    for event in events {
        let value = match *event {
            Event::Write([x, y, z], id) => format!("write {x} {y} {z} {}", id.get()),
            Event::Tick([x, y, z], id, delay) => format!("tick {x} {y} {z} {} {delay}", id.get()),
            Event::Mark([x, y, z]) => format!("mark {x} {y} {z}"),
        };
        assert_eq!(value, lines.next().unwrap(), "{header}");
    }
    let end = format!("end {success} {} {}", rng.count(), rng.next_long());
    assert_eq!(end, lines.next().unwrap(), "{header}");
}

#[test]
#[ignore = "requires verified 26.4 reports and CRABGEN_LAKE_VECTORS"]
fn stock_lakes() {
    let data =
        DataPack::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/runs/data-dev/26.4"))
            .unwrap();
    let terrain = Terrain::overworld(&data, 12345).unwrap();
    let blocks = terrain.blocks();
    let heights = heightmaps::Rules::load(&data, blocks).unwrap();
    let lake = Lake::load(&data, blocks).unwrap();
    let modifiers = Modifiers::with_blocks(&data, blocks).unwrap();
    let names = data
        .json("data/minecraft/tags/worldgen/biome/is_overworld.json")
        .unwrap();
    let names = names["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap());
    let text = fs::read_to_string(std::env::var("CRABGEN_LAKE_VECTORS").unwrap()).unwrap();
    let mut lines = text.lines();
    let mut counts = [0; 2];
    let mut successes = [0; 2];
    while let Some(header) = lines.next() {
        let mut fields = header.split_whitespace();
        let kind = fields.next().unwrap();
        let case = fields.next().unwrap();
        let seed = fields.next().unwrap().parse().unwrap();
        let mut coord = || fields.next().unwrap().parse::<i32>().unwrap();
        if kind == "direct" {
            let at = [coord(), coord(), coord()];
            let mut rng = Random::new(Xoroshiro::new(seed));
            let mut world = World::new(|p| controlled(blocks, case, at[1], p));
            let ok = lake.place(&mut world, at, &mut rng).unwrap();
            compare(&mut lines, header, &world.events, ok, &mut rng);
            counts[0] += 1;
            successes[0] += usize::from(ok);
        } else {
            assert_eq!(kind, "placed");
            assert_eq!(seed, terrain.seed());
            let pos = [coord(), coord()];
            let region = Region::new(&terrain, &heights, pos);
            let mut world = World::new(|p| region.block(p).unwrap());
            world.context = Some(&region);
            let plan = modifiers
                .schedule()
                .plan(seed, pos, names.clone(), false)
                .unwrap();
            let slot = plan.entries().find(|e| e.id == case).unwrap();
            let mut rng = Random::new(Xoroshiro::new(0));
            let ok = modifiers
                .visit(slot, pos, &mut rng, &mut world, |world, id, at, rng| {
                    assert_eq!(id, "minecraft:lake_lava");
                    lake.place(world, at, rng)
                })
                .unwrap();
            compare(&mut lines, header, &world.events, ok, &mut rng);
            counts[1] += 1;
            successes[1] += usize::from(ok);
        }
        assert_eq!(fields.next(), None);
    }
    assert_eq!(counts, [80, 20]);
    assert_eq!(successes, [41, 10]);
}

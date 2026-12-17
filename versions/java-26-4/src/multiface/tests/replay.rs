//! Replay direct attempts and both full placement chains using independently
//! generated Rust terrain and the stock feature's ordered trace.

use super::*;
use crate::{
    decoration::Modifiers,
    heightmaps::{self, Heightmaps, Kind},
    terrain::{Chunk, Terrain},
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use std::{collections::BTreeSet, fs, path::Path, str::Lines};

struct Region<'a> {
    terrain: &'a Terrain,
    chunks: &'a BTreeMap<[i32; 2], Chunk>,
    maps: Heightmaps,
    center: [i32; 2],
}

fn chunk(x: i32, z: i32) -> [i32; 2] {
    [x.div_euclid(16), z.div_euclid(16)]
}

fn index([x, y, z]: Pos) -> usize {
    usize::try_from((x & 15) + 16 * (z & 15) + 256 * (y.clamp(-64, 319) + 64)).unwrap()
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

fn fixture(
    blocks: &BlockRegistry,
    id: &str,
    name: &str,
    [cx, cy, cz]: Pos,
    [x, y, z]: Pos,
) -> StateId {
    let [x, y, z] = [x - cx, y - cy, z - cz];
    let center = [x, y, z] == [0; 3];
    let pillar = [x, y, z] == [1, 0, 0];
    let block = match name {
        "merge" | "occupied" if x == 1 => {
            let face = if name == "merge" { "north" } else { "east" };
            let props = [
                "down",
                "up",
                "north",
                "south",
                "west",
                "east",
                "waterlogged",
            ]
            .map(|key| {
                (
                    key,
                    if key == face || key == "waterlogged" {
                        "true"
                    } else {
                        "false"
                    },
                )
            });
            return blocks.state_id(id, props).unwrap();
        }
        "merge" | "occupied" | "near" if x == 2 => "stone",
        "far" if x == 3 => "stone",
        "floor" if y == -1 => "stone",
        "sulfur" if x == 1 => "sulfur",
        "shell" if center => "water",
        "shell" | "blocked" => "stone",
        "plane" | "flow" | "source" | "grass" | "fire" if x == 1 => "stone",
        "plane" => "cave_air",
        "flow" => return blocks.state_id("water", [("level", "5")]).unwrap(),
        "source" => "water",
        "wrap" | "edge" | "leaves" | "sculk" if pillar => "stone",
        "leaves" if x == 1 => "oak_leaves",
        "sculk" if x == 1 => "sculk",
        "grass" if !center => "short_grass",
        "fire" if !center => "fire",
        "wrap" | "edge" | "leaves" | "sculk" | "grass" | "fire" | "near" | "far" | "floor"
        | "sulfur" | "merge" | "occupied" => "air",
        _ => panic!("unknown fixture {name}"),
    };
    blocks.default_state(block).unwrap()
}

fn verify(lines: &mut Lines<'_>, label: &str, events: &[Event], ok: bool, rng: &mut Random) {
    let (pairs, extra) = events.as_chunks::<2>();
    assert_eq!(extra, &[]);
    for &pair in pairs {
        let rows = match pair {
            [Event::Write([x, y, z], id), Event::Mark(at)] => {
                assert_eq!(at, [x, y, z]);
                [
                    format!("place {x} {y} {z} {}", id.get()),
                    format!("mark {x} {y} {z}"),
                ]
            }
            [Event::Mark(at), Event::Write([x, y, z], id)] => {
                assert_eq!(at, [x, y, z]);
                [
                    format!("mark {x} {y} {z}"),
                    format!("spread {x} {y} {z} {}", id.get()),
                ]
            }
            _ => panic!("unexpected effects {pair:?}"),
        };
        for row in rows {
            assert_eq!(row, lines.next().unwrap(), "{label}");
        }
    }
    let end = format!("end {ok} {} {}", rng.count(), rng.next_long());
    assert_eq!(end, lines.next().unwrap(), "{label}");
}

fn direct(rules: &Multiface, blocks: &BlockRegistry, lines: &mut Lines<'_>) {
    let mut totals = [0; 2];
    for _ in 0..1088 {
        let header = lines.next().unwrap();
        let mut pieces = header.split_whitespace();
        assert_eq!(pieces.next(), Some("direct"));
        let id = pieces.next().unwrap();
        let name = pieces.next().unwrap();
        let seed = pieces.next().unwrap().parse().unwrap();
        let at = std::array::from_fn(|_| pieces.next().unwrap().parse().unwrap());
        assert_eq!(pieces.next(), None);
        let mut world = World::new(|p| fixture(blocks, id, name, at, p));
        let mut rng = Random::new(Xoroshiro::new(seed));
        let ok = rules.place(&mut world, id, at, &mut rng).unwrap();
        verify(lines, header, &world.events, ok, &mut rng);
        totals[0] += usize::from(ok);
        totals[1] += world.events.len();
    }
    assert_eq!(totals, [832, 2678]);
}

fn square(
    terrain: &Terrain,
    heights: &heightmaps::Rules,
    modifiers: &Modifiers,
    rules: &Multiface,
    lines: &mut Lines<'_>,
) -> [usize; 3] {
    let mut pieces = lines.next().unwrap().split_whitespace();
    assert_eq!(pieces.next(), Some("square"));
    let [west, north, size] =
        std::array::from_fn(|_| pieces.next().unwrap().parse::<i32>().unwrap());
    assert_eq!(size, 8);
    let mut worker = terrain.worker();
    let mut totals = [0; 3];
    let mut chunks = BTreeMap::new();
    let mut biomes = BTreeMap::new();
    let mut writes = BTreeMap::new();
    for south in north - 1..=north + size {
        for x in west - 1..=west + size {
            let pos = [x, south];
            let tile = worker.generate_terrain(pos).unwrap();
            let names = tile
                .biomes
                .iter()
                .map(|&id| terrain.biomes().name(id).unwrap())
                .collect::<BTreeSet<_>>();
            biomes.insert(pos, names);
            chunks.insert(pos, tile);
        }
        if south <= north {
            continue;
        }
        let z = south - 1;
        for x in west..west + size {
            let pos = [x, z];
            assert_eq!(lines.next().unwrap(), format!("chunk {x} {z}"));
            let mut names = Vec::new();
            for cz in z - 1..=z + 1 {
                for cx in x - 1..=x + 1 {
                    names.extend(biomes[&[cx, cz]].iter().copied());
                }
            }
            let plan = modifiers
                .schedule()
                .plan(terrain.seed(), pos, names, false)
                .unwrap();
            let region = Region {
                terrain,
                chunks: &chunks,
                maps: heights.compute(&chunks[&pos].blocks).unwrap(),
                center: pos,
            };
            let mut world = World::new(|p| region.block(p).unwrap());
            world.context = Some(&region);
            world.writes = writes;
            for slot in plan.entries().filter(|e| rules.supports(e.id)) {
                let header = lines.next().unwrap();
                assert_eq!(header, format!("slot {}", slot.id));
                let mut rng = Random::new(Xoroshiro::new(0));
                let ok = modifiers
                    .visit(slot, pos, &mut rng, &mut world, |w, id, at, r| {
                        rules.place(w, id, at, r)
                    })
                    .unwrap();
                verify(
                    lines,
                    &format!("{header} at {pos:?}"),
                    &world.events,
                    ok,
                    &mut rng,
                );
                totals[0] += 1;
                totals[1] += usize::from(ok);
                totals[2] += world.events.len();
                world.events.clear();
            }
            writes = world.writes;
        }
        chunks.retain(|&[_, cz], _| cz >= z);
    }
    totals
}

#[test]
#[ignore = "requires verified 26.4 reports and CRABGEN_MULTIFACE_VECTORS"]
fn stock_growth() {
    let data =
        DataPack::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/runs/data-dev/26.4"))
            .unwrap();
    let terrain = Terrain::overworld(&data, 12345).unwrap();
    let blocks = terrain.blocks();
    let rules = Multiface::load(&data, blocks).unwrap();
    let text = fs::read_to_string(std::env::var_os("CRABGEN_MULTIFACE_VECTORS").unwrap()).unwrap();
    let mut lines = text.lines();
    for (index, state) in rules.states.iter().enumerate() {
        assert_eq!(
            lines.next().unwrap(),
            format!("{index} {} {}", state.attach, state.sturdy)
        );
    }
    direct(&rules, blocks, &mut lines);
    let heights = heightmaps::Rules::load(&data, blocks).unwrap();
    let modifiers = Modifiers::with_blocks(&data, blocks).unwrap();
    for expected in [[128, 68, 628], [64, 48, 448]] {
        assert_eq!(
            square(&terrain, &heights, &modifiers, &rules, &mut lines),
            expected
        );
    }
    assert_eq!(lines.next(), None);
}

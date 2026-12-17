//! Replay direct attempts and full placement chains using independently
//! generated Rust terrain and the stock feature's ordered trace.

use super::*;
use crate::branches::Branches;
use crate::{
    decoration::{HeightSource, Modifiers, PlacementContext},
    heightmaps::{self, Heightmaps, Kind},
    terrain::{Chunk, Terrain},
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    str::Lines,
};

struct Region<'a> {
    terrain: &'a Terrain,
    chunks: &'a BTreeMap<[i32; 2], Chunk>,
    maps: &'a BTreeMap<[i32; 2], Heightmaps>,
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
        let kind = match source {
            HeightSource::WorldSurfaceWg => Kind::WorldSurface,
            HeightSource::OceanFloorWg => Kind::OceanFloor,
            HeightSource::Live(kind) => kind,
        };
        self.maps[&chunk(x, z)]
            .get(kind)
            .first_available(u8::try_from(x & 15).unwrap(), u8::try_from(z & 15).unwrap())
    }
}

struct World<'a, F> {
    context: Option<&'a dyn PlacementContext>,
    input: F,
    writes: BTreeMap<Pos, StateId>,
    events: Vec<(Pos, StateId)>,
}

impl<F: Fn(Pos) -> StateId> World<'_, F> {
    fn new(input: F) -> Self {
        Self {
            context: None,
            input,
            writes: BTreeMap::new(),
            events: Vec::new(),
        }
    }
}

impl<F: Fn(Pos) -> StateId> PlacementContext for World<'_, F> {
    fn biome(&self, at: Pos) -> Option<&str> {
        self.context?.biome(at)
    }
    fn height(&self, source: HeightSource, at: [i32; 2]) -> Option<i32> {
        assert_eq!(source, HeightSource::WorldSurfaceWg);
        self.context.map_or(Some(14), |ctx| ctx.height(source, at))
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        Some(
            self.writes
                .get(&at)
                .copied()
                .unwrap_or_else(|| (self.input)(at)),
        )
    }
}

impl<F: Fn(Pos) -> StateId> OreWorld for World<'_, F> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        assert!((-64..320).contains(&at[1]));
        self.writes.insert(at, state);
        self.events.push((at, state));
        Ok(())
    }
}

fn fixture(blocks: &BlockRegistry, name: &str, [cx, cy, cz]: Pos, [x, y, z]: Pos) -> StateId {
    let [x, y, z] = [x - cx, y - cy, z - cz];
    let band = (x + 3 * z).rem_euclid(5);
    let block = match name {
        "floor" | "bottom" if y <= 0 => "packed_ice",
        "slope" if y <= x.div_euclid(3) => "calcite",
        "cliff" if y <= if x >= 1 { 3 } else { 0 } => "stone",
        "pockets" if y > 0 || y == -7 => "air",
        "pockets" if y < -1 && band == 1 => "water",
        "pockets" if y == -4 && band == 3 => "cave_air",
        "pockets" if band == 0 => "calcite",
        "pockets" => "packed_ice",
        "inlets" if x < -3 => "water",
        "inlets" if y == -6 => "cave_air",
        "inlets" if y <= 0 => "stone",
        "room" | "lake" if y.abs() >= 12 => "packed_ice",
        "lava" if y >= 12 => "packed_ice",
        "lava" if y <= -12 => "lava",
        "thin" if y >= 2 || y <= -1 => "packed_ice",
        "tall" if y.abs() >= 27 => "packed_ice",
        "irregular" if x > 5 || y <= -10 || y >= 5 + band => {
            if band < 2 {
                "deepslate"
            } else {
                "packed_ice"
            }
        }
        "stone" if y.abs() >= 12 => "stone",
        "dry" | "flood" if y.abs() >= 5 => "stone",
        "dry" | "room" => "cave_air",
        "flood" | "lake" if y <= 0 => "water",
        "short" if y.abs() >= 2 => "stone",
        "mixed" if y > 4 => "dripstone_block",
        "mixed" if y <= -4 => "deepslate",
        "sulfur" if y.abs() >= 5 => {
            if band < 3 {
                "sulfur"
            } else {
                "cinnabar"
            }
        }
        "springs" if y.abs() >= 3 => "cinnabar",
        "springs" if y <= 1 => "water",
        "tight" if y == 0 => "water",
        "tight" if x < 1 => "cinnabar",
        "blocked" | "tight" => "stone",
        "floor" | "bottom" | "slope" | "cliff" | "inlets" | "lake" | "lava" | "thin" | "tall"
        | "irregular" | "stone" | "open" | "flood" | "short" | "mixed" | "sulfur" | "springs" => {
            "air"
        }
        _ => panic!("unknown fixture {name}"),
    };
    blocks.default_state(block).unwrap()
}

fn verify(
    lines: &mut Lines<'_>,
    label: &str,
    events: &[(Pos, StateId)],
    ok: bool,
    before: i32,
    rng: &mut Random,
) {
    for &([x, y, z], id) in events {
        assert_eq!(
            format!("write {x} {y} {z} {}", id.get()),
            lines.next().unwrap(),
            "{label}"
        );
    }
    let end = format!("end {ok} {} {}", rng.count() - before, rng.next_long());
    assert_eq!(end, lines.next().unwrap(), "{label}");
}

fn direct(
    rules: &IceCaves,
    blocks: &BlockRegistry,
    branches: &Branches,
    modifiers: &Modifiers,
    lines: &mut Lines<'_>,
) {
    let mut totals = [0; 2];
    for _ in 0..840 {
        let header = lines.next().unwrap();
        let mut pieces = header.split_whitespace();
        assert_eq!(pieces.next(), Some("direct"));
        let id = pieces.next().unwrap();
        let name = pieces.next().unwrap();
        let seed = pieces.next().unwrap().parse().unwrap();
        let at = std::array::from_fn(|_| pieces.next().unwrap().parse().unwrap());
        assert_eq!(pieces.next(), None);
        let mut world = World::new(|p| fixture(blocks, name, at, p));
        let mut rng = Random::new(Xoroshiro::new(seed));
        let ok = branches
            .visit(
                modifiers,
                &mut world,
                id,
                at,
                &mut rng,
                |w, terminal, pos, r| {
                    assert!(rules.supports(terminal.id));
                    rules.place(w, terminal.id, pos, r)
                },
            )
            .unwrap();
        verify(lines, header, &world.events, ok, 0, &mut rng);
        totals[0] += usize::from(ok);
        totals[1] += world.events.len();
    }
    assert_eq!(totals, [516, 135_044]);
}

fn origin(lines: &mut Lines<'_>) -> [i32; 3] {
    let mut pieces = lines.next().unwrap().split_whitespace();
    assert_eq!(pieces.next(), Some("square"));
    let pos = std::array::from_fn(|_| pieces.next().unwrap().parse::<i32>().unwrap());
    assert_eq!(pos[2], 12);
    pos
}

fn biome_names<'a>(terrain: &'a Terrain, tile: &Chunk) -> BTreeSet<&'a str> {
    tile.biomes
        .iter()
        .map(|&id| terrain.biomes().name(id).unwrap())
        .collect()
}

fn square(
    terrain: &Terrain,
    heights: &heightmaps::Rules,
    modifiers: &Modifiers,
    rules: &IceCaves,
    branches: &Branches,
    lines: &mut Lines<'_>,
) -> [usize; 3] {
    let [west, north, size] = origin(lines);
    let mut worker = terrain.worker();
    let mut totals = [0; 3];
    let mut maps = BTreeMap::new();
    let mut chunks = BTreeMap::new();
    let mut biomes = BTreeMap::new();
    let mut writes = BTreeMap::new();
    for south in north - 1..=north + size {
        for x in west - 1..=west + size {
            let pos = [x, south];
            let tile = worker.generate_terrain(pos).unwrap();
            let names = biome_names(terrain, &tile);
            biomes.insert(pos, names);
            maps.insert(pos, heights.compute(&tile.blocks).unwrap());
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
                maps: &maps,
            };
            let mut world = World::new(|p| region.block(p).unwrap());
            world.context = Some(&region);
            world.writes = writes;
            let mut rng = Random::new(Xoroshiro::new(0));
            for slot in plan.entries().filter(|e| {
                rules.supports(e.id)
                    || matches!(
                        e.id,
                        "minecraft:pointed_dripstone" | "minecraft:sulfur_spike"
                    )
            }) {
                let header = lines.next().unwrap();
                assert_eq!(header, format!("slot {}", slot.id));
                let before = rng.count();
                let ok = modifiers
                    .visit(slot, pos, &mut rng, &mut world, |w, id, at, r| {
                        branches.visit(modifiers, w, id, at, r, |world, terminal, point, random| {
                            rules.place(world, terminal.id, point, random)
                        })
                    })
                    .unwrap();
                verify(
                    lines,
                    &format!("{header} at {pos:?}"),
                    &world.events,
                    ok,
                    before,
                    &mut rng,
                );
                totals[0] += 1;
                totals[1] += usize::from(ok);
                totals[2] += world.events.len();
                world.events.clear();
            }
            writes = world.writes;
        }
        maps.retain(|&[_, cz], _| cz >= z);
        chunks.retain(|&[_, cz], _| cz >= z);
    }
    totals
}

#[test]
#[ignore = "requires verified 26.4 reports and CRABGEN_ICE_CAVE_VECTORS"]
fn stock_ice_caves() {
    let data =
        DataPack::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/runs/data-dev/26.4"))
            .unwrap();
    let terrain = Terrain::overworld(&data, 12345).unwrap();
    let blocks = terrain.blocks();
    let rules = IceCaves::load(&data, blocks).unwrap();
    let text = fs::read_to_string(std::env::var_os("CRABGEN_ICE_CAVE_VECTORS").unwrap()).unwrap();
    let mut lines = text.lines();
    let heights = heightmaps::Rules::load(&data, blocks).unwrap();
    let modifiers = Modifiers::with_blocks(&data, blocks).unwrap();
    let branches = Branches::load(&data, blocks, &modifiers).unwrap();
    direct(&rules, blocks, &branches, &modifiers, &mut lines);
    for expected in [[363, 21, 1962], [432, 258, 59779], [244, 140, 22915]] {
        assert_eq!(
            square(
                &terrain, &heights, &modifiers, &rules, &branches, &mut lines
            ),
            expected
        );
    }
    assert_eq!(lines.next(), None);
}

//! Stock feature replay over controlled worlds and normal Overworld chunks.

use super::*;
use crate::{decoration::Modifiers, terrain::Terrain};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use std::{fs, path::Path, str::Lines};

fn verify_states(feature: &Geode, lines: &mut Lines<'_>) {
    for (id, state) in feature.states.iter().enumerate() {
        let fluid = state.fluid.map_or("-", fluid_name);
        let growth = match state.waterlogged {
            None => "-",
            Some(true) => "true",
            Some(false) => "false",
        };
        let row = format!(
            "{id} {} {} {fluid} {growth}",
            state.invalid, state.protected
        );
        assert_eq!(row, lines.next().unwrap());
    }
}

fn controlled(blocks: &BlockRegistry, case: &str, [x0, y0, z0]: Pos, [x, y, z]: Pos) -> StateId {
    let [x, y, z] = [x - x0, y - y0, z - z0];
    let band = (x + 3 * y - z).rem_euclid(6);
    if case == "wet" && [x, y, z].iter().any(|v| !(4..=6).contains(v)) {
        return match band {
            0 => blocks.default_state("lava").unwrap(),
            1 => blocks.state_id("lava", [("level", "2")]).unwrap(),
            2 => blocks.state_id("water", [("level", "8")]).unwrap(),
            _ => blocks.default_state("water").unwrap(),
        };
    }
    let name = match case {
        "air" => "cave_air",
        "invalid" => "packed_ice",
        "partial" if band < 2 => "bedrock",
        "rock" | "wet" | "partial" => "stone",
        "protected" if band < 4 => "chest",
        "protected" => "dirt",
        _ => panic!("unknown fixture {case}"),
    };
    blocks.default_state(name).unwrap()
}

fn compare(
    lines: &mut Lines<'_>,
    header: &str,
    world: &World<'_>,
    success: bool,
    rng: &mut Random,
) {
    for value in world.trace.iter().chain(&world.stored) {
        assert_eq!(value, lines.next().unwrap(), "{header}");
    }
    let end = format!("end {success} {} {}", rng.count(), rng.next_long());
    assert_eq!(end, lines.next().unwrap(), "{header}");
}

fn index([x, y, z]: Pos) -> usize {
    usize::try_from((x & 15) + 16 * (z & 15) + 256 * (y + 64)).unwrap()
}

fn chunk([x, _, z]: Pos) -> [i32; 2] {
    [x.div_euclid(16), z.div_euclid(16)]
}

fn placed(
    terrain: &Terrain,
    feature: &Geode,
    modifiers: &Modifiers,
    center: [i32; 2],
    header: &str,
    lines: &mut Lines<'_>,
) -> bool {
    let mut worker = terrain.worker();
    let [cx, cz] = center;
    let mut chunks = BTreeMap::new();
    let mut biomes = BTreeSet::new();
    for z in cz - 1..=cz + 1 {
        for x in cx - 1..=cx + 1 {
            let at = [x, z];
            let tile = worker.generate_terrain(at).unwrap();
            for &biome in &tile.biomes {
                biomes.insert(terrain.biomes().name(biome).unwrap());
            }
            chunks.insert(at, tile);
        }
    }
    let block = |p| chunks[&chunk(p)].blocks[index(p)];
    let biome = |p| {
        terrain
            .biomes()
            .name(chunks[&chunk(p)].biomes[index(p)])
            .unwrap()
    };
    let mut world = World::new(&block);
    world.biome = Some(&biome);
    let plan = modifiers
        .schedule()
        .plan(terrain.seed(), center, biomes, false)
        .unwrap();
    let slot = plan
        .entries()
        .find(|e| e.id == "minecraft:amethyst_geode")
        .unwrap();
    let mut rng = Random::new(Xoroshiro::new(0));
    let ok = modifiers
        .visit(
            slot,
            center,
            &mut rng,
            &mut world,
            |world, id, at, random| {
                assert_eq!(id, "minecraft:amethyst_geode");
                feature.place(world, at, random)
            },
        )
        .unwrap();
    compare(lines, header, &world, ok, &mut rng);
    ok
}

#[test]
#[ignore = "requires verified 26.4 reports and CRABGEN_GEODE_VECTORS"]
fn stock_geodes() {
    let data =
        DataPack::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/runs/data-dev/26.4"))
            .unwrap();
    let terrain = Terrain::overworld(&data, 12345).unwrap();
    let blocks = terrain.blocks();
    let modifiers = Modifiers::with_blocks(&data, blocks).unwrap();
    let text = fs::read_to_string(std::env::var("CRABGEN_GEODE_VECTORS").unwrap()).unwrap();
    let mut lines = text.lines();
    let mut seed = 0;
    let mut feature = Geode::load(&data, blocks, seed).unwrap();
    verify_states(&feature, &mut lines);
    let mut counts = [0; 2];
    let mut successes = [0; 2];
    while let Some(header) = lines.next() {
        let mut fields = header.split_whitespace();
        let kind = fields.next().unwrap();
        let world_seed = fields.next().unwrap().parse().unwrap();
        if seed != world_seed {
            seed = world_seed;
            feature = Geode::load(&data, blocks, seed).unwrap();
        }
        if kind == "direct" {
            let case = fields.next().unwrap();
            let stream = fields.next().unwrap().parse().unwrap();
            let origin = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
            let input = |p| controlled(blocks, case, origin, p);
            let mut world = World::new(&input);
            let mut rng = Random::new(Xoroshiro::new(stream));
            let ok = feature.place(&mut world, origin, &mut rng).unwrap();
            compare(&mut lines, header, &world, ok, &mut rng);
            counts[0] += 1;
            successes[0] += usize::from(ok);
        } else {
            assert_eq!(kind, "placed");
            assert_eq!(seed, terrain.seed());
            let center = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
            let ok = placed(&terrain, &feature, &modifiers, center, header, &mut lines);
            counts[1] += 1;
            successes[1] += usize::from(ok);
        }
        assert_eq!(fields.next(), None);
    }
    assert_eq!(counts, [90, 20]);
    assert_eq!(successes, [55, 20]);
}

use super::*;
use std::io::{Cursor, Read};

#[test]
fn offsets_at_negative_boundaries() {
    assert_eq!(neighbor(0, 0, -16, -16), Some(0));
    assert_eq!(neighbor(-1, -1, -1, -1), Some(4));
    assert_eq!(neighbor(-1, -1, 0, 0), Some(8));
    assert_eq!(neighbor(0, 0, -17, 0), None);
    assert_eq!(neighbor(0, 0, 32, 15), None);
    assert_eq!(neighbor(0, 0, i32::MAX, i32::MIN), None);
    assert_eq!(cell([-16, -64, 16]), Some(0));
    assert_eq!(cell([-1, 319, -1]), Some(VOLUME - 1));
    assert_eq!(cell([0, -65, 0]), None);
    assert_eq!(cell([0, 320, 0]), None);
}

fn take<const N: usize>(input: &mut impl Read) -> [u8; N] {
    let mut bytes = [0; N];
    input.read_exact(&mut bytes).unwrap();
    bytes
}

fn check_chunk(chunk: &DecorationChunk, input: &mut impl Read, rules: &Rules) {
    let terrain = chunk.terrain();
    for (i, &id) in terrain.blocks.iter().enumerate() {
        let expected = u16::from_be_bytes(take(input));
        assert_eq!(id.get(), expected, "{:?}, cell {}", terrain.position, i);
    }
    assert_eq!(chunk.live(), &rules.compute(&terrain.blocks).unwrap());
    let maps = Kind::ALL
        .map(HeightSource::Live)
        .into_iter()
        .chain([HeightSource::WorldSurfaceWg, HeightSource::OceanFloorWg]);
    for source in maps {
        let map = chunk.heightmap(source);
        for z in 0..16 {
            for x in 0..16 {
                let expected = i32::from(i16::from_be_bytes(take(input)));
                assert_eq!(
                    map.first_available(x, z),
                    Some(expected),
                    "{:?} {source:?}, ({x},{z})",
                    terrain.position
                );
            }
        }
    }
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors output"]
fn real_ore_neighborhoods() {
    compare("CRABGEN_NEIGHBORHOODS", Pass::Ores);
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --deposits"]
fn real_deposit_neighborhoods() {
    compare("CRABGEN_DEPOSIT_NEIGHBORHOODS", Pass::Deposits);
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --freeze"]
fn real_freeze_neighborhoods() {
    compare("CRABGEN_FREEZE_NEIGHBORHOODS", Pass::Freeze);
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --lakes"]
fn real_lake_neighborhoods() {
    compare("CRABGEN_LAKE_NEIGHBORHOODS", Pass::Lakes);
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --plants"]
fn real_plant_neighborhoods() {
    compare("CRABGEN_PLANT_NEIGHBORHOODS", Pass::Plants);
}

fn check_pending(chunk: &DecorationChunk, input: &mut impl Read, pass: Pass) {
    let pos = chunk.terrain().position;
    for section in -4..20 {
        let count = u32::from_be_bytes(take(input));
        let expected: Vec<_> = (0..count)
            .map(|_| i32::from(u16::from_be_bytes(take(input))))
            .collect();
        let marks: Vec<_> = chunk
            .postprocessing()
            .iter()
            .filter(|[_, y, _]| *y >> 4 == section)
            .map(|[x, y, z]| (x & 15) | ((y & 15) << 4) | ((z & 15) << 8))
            .collect();
        assert_eq!(marks, expected, "{pos:?}, section {section}");
    }
    if pass >= Pass::Lakes {
        let count = u32::from_be_bytes(take(input));
        assert_eq!(
            chunk.block_ticks().len(),
            usize::try_from(count).unwrap(),
            "{pos:?}"
        );
        for tick in chunk.block_ticks() {
            let block = StateId::new(u16::from_be_bytes(take(input)));
            let at = std::array::from_fn(|_| i32::from_be_bytes(take(input)));
            let delay = u32::from_be_bytes(take(input));
            assert_eq!(i32::from_be_bytes(take(input)), 0);
            assert_eq!(*tick, BlockTick { at, block, delay });
        }
    } else {
        assert_eq!(chunk.block_ticks(), []);
    }
    let count = u32::from_be_bytes(take(input));
    assert_eq!(chunk.fluid_ticks().len(), usize::try_from(count).unwrap());
    for tick in chunk.fluid_ticks() {
        let lava = take::<1>(input)[0] != 0;
        let at = std::array::from_fn(|_| i32::from_be_bytes(take(input)));
        let delay = u32::from_be_bytes(take(input));
        let priority = i32::from_be_bytes(take(input));
        assert_eq!(priority, 0);
        assert_eq!(tick.fluid == deposits::Fluid::Lava, lava);
        assert_eq!(tick.at, at);
        assert_eq!(tick.delay, delay);
    }
    if pass >= Pass::Rooms {
        check_entities(chunk, input);
    }
}

fn check_entities(chunk: &DecorationChunk, input: &mut impl Read) {
    let count = usize::try_from(u32::from_be_bytes(take(input))).unwrap();
    assert_eq!(
        count,
        chunk.block_entities().len(),
        "{:?}",
        chunk.terrain().position
    );
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..count {
        let size = usize::try_from(u32::from_be_bytes(take(input))).unwrap();
        assert!(size <= 1024 * 1024);
        let mut bytes = vec![0; size];
        input.read_exact(&mut bytes).unwrap();
        let expected = crabgen_nbt::decode(&bytes, crabgen_nbt::Limits::default())
            .unwrap()
            .root;
        let at = ["x", "y", "z"].map(|key| expected[key].as_int().unwrap());
        assert!(seen.insert(at));
        assert_eq!(chunk.block_entities().get(&at), Some(&expected), "{at:?}");
    }
}

fn sample_points(pass: Pass) -> Vec<(i64, i32, i32)> {
    let mut points = vec![
        (12345, 1023, 1023),
        (0, -1, -1),
        (12345, 4449, 7185),
        (-1, 0, -1),
    ];
    if pass == Pass::Freeze {
        points.extend([
            (172, 7, -8),
            (12345, 534, 1638),
            (12345, 1693, 3635),
            (12345, -8972, 1849),
        ]);
    }
    if pass == Pass::Lakes {
        points.extend([
            (12345, -11305, 4147),
            (12345, -700, -7022),
            (12345, 480, -463),
            (12345, -349, -332),
        ]);
    }
    if pass == Pass::Plants {
        points.extend([
            (12345, 4, 13),
            (12345, -353, -336),
            (12345, -21, -4),
            (12345, 480, -463),
        ]);
    }
    points
}

fn compare(path: &str, pass: Pass) {
    let pack = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let mut input = Cursor::new(std::fs::read(std::env::var_os(path).unwrap()).unwrap());
    let mut slots = 0;
    let mut successes = 0;
    let points = sample_points(pass);
    let count = points.len() * 16;
    for point in points {
        let seed = i64::from_be_bytes(take(&mut input));
        let x = i32::from_be_bytes(take(&mut input));
        let z = i32::from_be_bytes(take(&mut input));
        assert_eq!((seed, x, z), point);
        let terrain = Terrain::overworld(&pack, seed).unwrap();
        let rules = Features::new(&pack, &terrain).unwrap();
        let mut worker = terrain.worker();
        let mut area = Vec::new();
        for cz in z - 1..=z + 2 {
            for cx in x - 1..=x + 2 {
                area.push(
                    rules
                        .prepare(worker.generate_terrain([cx, cz]).unwrap())
                        .unwrap(),
                );
            }
        }
        let indices = [0, 1, 2, 4, 5, 6, 8, 9, 10];
        let mut wrong = area.get_disjoint_mut(indices).unwrap();
        wrong.swap(0, 1);
        assert!(matches!(
            rules.ores_only(wrong),
            Err(Error::Position { .. })
        ));
        for offset in [0, 1, 4, 5] {
            let chunks = area.get_disjoint_mut(indices.map(|i| i + offset)).unwrap();
            let placed = match pass {
                Pass::Ores => rules.ores_only(chunks),
                Pass::Deposits => rules.with_deposits(chunks),
                _ => rules.diagnostic(chunks, pass),
            };
            for slot in placed.unwrap() {
                let expected = read_slot(&mut input);
                assert_eq!(slot, expected, "{point:?}, offset {offset}");
                slots += 1;
                successes += u32::from(slot.success);
            }
            assert_eq!(take::<1>(&mut input), [255]);
        }
        for chunk in &area {
            check_chunk(chunk, &mut input, &rules.heights);
            if pass != Pass::Ores {
                check_pending(chunk, &mut input, pass);
            }
        }
    }
    assert_eq!(
        usize::try_from(input.position()).unwrap(),
        input.get_ref().len()
    );
    println!("Compared {slots} slots, {successes} successful, over {count} chunks");
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --square"]
fn real_square() {
    compare_square(
        "CRABGEN_FEATURE_SQUARE",
        Pass::Ocean,
        12345,
        false,
        (69_463, 26_950, 12_176_652),
    );
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --rooms"]
fn real_rooms() {
    compare_square(
        "CRABGEN_ROOM_SQUARE",
        Pass::Rooms,
        12345,
        false,
        (71_775, 26_969, 12_259_085),
    );
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --mines"]
fn real_mines() {
    compare_square(
        "CRABGEN_MINE_SQUARE",
        Pass::Rooms,
        12345,
        true,
        (74_087, 27_321, 12_306_283),
    );
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --vegetation"]
fn real_vegetation() {
    compare_square(
        "CRABGEN_VEGETATION_SQUARE",
        Pass::Vegetation,
        12345,
        true,
        (76_629, 28_422, 12_845_138),
    );
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --vegetation-zero"]
fn real_vegetation_zero() {
    compare_square(
        "CRABGEN_VEGETATION_ZERO",
        Pass::Vegetation,
        0,
        true,
        (60_136, 26_808, 10_532_540),
    );
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --caves"]
fn real_caves() {
    compare_square(
        "CRABGEN_CAVE_SQUARE",
        Pass::Caves,
        12345,
        true,
        (79_900, 29_029, 14_315_918),
    );
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --caves-zero"]
fn real_caves_zero() {
    compare_square(
        "CRABGEN_CAVE_ZERO",
        Pass::Caves,
        0,
        true,
        (60_454, 26_821, 11_538_693),
    );
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --pilot"]
fn real_pilot_features() {
    compare_square(
        "CRABGEN_PILOT_SQUARE",
        Pass::AllFeatures,
        12345,
        true,
        (81_164, 29_057, 14_358_938),
    );
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --pilot-zero"]
fn real_pilot_features_zero() {
    compare_square(
        "CRABGEN_PILOT_ZERO",
        Pass::AllFeatures,
        0,
        true,
        (61_928, 26_828, 11_664_789),
    );
}

#[test]
#[ignore = "needs local 26.4 cache and NeighborhoodVectors --springs"]
fn real_spring_selector() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let terrain = Terrain::overworld(&data, 0).unwrap();
    let features = Features::new(&data, &terrain).unwrap();
    let mut worker = terrain.worker();
    let mut chunks = Vec::new();
    for z in -2..=0 {
        for x in -2..=0 {
            chunks.push(
                features
                    .prepare(worker.generate_terrain([x, z]).unwrap())
                    .unwrap(),
            );
        }
    }
    let mut input =
        Cursor::new(std::fs::read(std::env::var_os("CRABGEN_SPRINGS").unwrap()).unwrap());
    let mut world = Window::new(
        &features,
        chunks.iter_mut().collect::<Vec<_>>().try_into().unwrap(),
    )
    .unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for i in 0..256 {
        let at = [
            -16 + 15 * ((i >> 4) & 1),
            20 * (i % 16) - 40,
            -1 - 15 * ((i >> 5) & 1),
        ];
        let mut random = WorldgenRandom::new(Xoroshiro::new(i64::from(i)));
        let result = features
            .branches
            .visit(
                &features.modifiers,
                &mut world,
                "minecraft:sulfur_spring",
                at,
                &mut random,
                |world, leaf, pos, random| {
                    if features.springs.supports(leaf.id) {
                        seen.insert(leaf.id.to_owned());
                    }
                    features.terminal(world, leaf, pos, random)
                },
            )
            .unwrap();
        assert_eq!(result, take::<1>(&mut input)[0] != 0, "{i}");
        assert_eq!(random.count(), i32::from_be_bytes(take(&mut input)), "{i}");
    }
    assert_eq!(seen.len(), 4);
    for chunk in &chunks {
        check_square_chunk(chunk, &mut input, &features, Pass::Caves, true);
    }
    assert_eq!(input.read(&mut [0]).unwrap(), 0);
}

fn read_slot(input: &mut impl Read) -> Slot {
    let code = take::<1>(input)[0];
    Slot {
        kind: if code & 128 == 0 {
            decoration::Kind::Feature
        } else {
            decoration::Kind::Structure
        },
        step: code & 127,
        index: u16::from_be_bytes(take(input)),
        success: take::<1>(input)[0] != 0,
        draws: i32::from_be_bytes(take(input)),
    }
}

fn check_square_chunk(
    chunk: &DecorationChunk,
    input: &mut impl Read,
    features: &Features<'_>,
    pass: Pass,
    mines: bool,
) {
    check_chunk(chunk, input, &features.heights);
    check_pending(chunk, input, pass);
    if mines {
        let count = usize::try_from(u32::from_be_bytes(take(input))).unwrap();
        assert_eq!(chunk.chest_minecarts().len(), count);
        for cart in chunk.chest_minecarts() {
            let at = std::array::from_fn(|_| i32::from_be_bytes(take(input)));
            let loot_seed = i64::from_be_bytes(take(input));
            assert_eq!(cart, &ChestMinecart { at, loot_seed });
        }
        if pass == Pass::AllFeatures {
            let count = usize::try_from(u32::from_be_bytes(take(input))).unwrap();
            assert_eq!(chunk.elder_guardians().len(), count);
            for guardian in chunk.elder_guardians() {
                let at = std::array::from_fn(|_| i32::from_be_bytes(take(input)));
                assert_eq!(guardian.at, at);
            }
        }
    }
}

fn compare_square(path: &str, pass: Pass, seed: i64, mines: bool, totals: (i32, u32, i64)) {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let terrain = Terrain::overworld(&data, seed).unwrap();
    let first = if seed == 0 { -18 } else { 1006 };
    let features = Features::new(&data, &terrain).unwrap();
    let tile = mines.then(|| {
        let placements = crate::placement::Placements::overworld(&data).unwrap();
        crate::structures::Structures::overworld(&data, &terrain, &placements)
            .unwrap()
            .tile([first + 1; 2], [first + 34; 2])
            .unwrap()
    });
    let mut structures = tile.as_ref().map(|tile| {
        let rules = StructurePass::new(&data, &terrain, tile).unwrap();
        if pass == Pass::AllFeatures {
            rules.with_monuments(&data, &terrain).unwrap()
        } else {
            rules
        }
    });
    let mut worker = terrain.worker();
    assert!(matches!(
        features.diagnostic_row(&mut [], pass),
        Err(Error::Rows(0))
    ));
    let file = std::fs::File::open(std::env::var_os(path).unwrap()).unwrap();
    let mut input = std::io::BufReader::new(file);
    let mut rows = Vec::with_capacity(36 * 3);
    let (mut slots, mut successes, mut draws) = (0, 0, 0_i64);
    for z in first..first + 36 {
        for x in first..first + 36 {
            rows.push(
                features
                    .prepare(worker.generate_terrain([x, z]).unwrap())
                    .unwrap(),
            );
        }
        if z < first + 2 {
            continue;
        }
        let results = features
            .row_with_structures(&mut rows, pass, structures.as_mut())
            .unwrap();
        assert_eq!(results.len(), 34);
        for (x, placements) in (first + 1..).zip(results) {
            for slot in placements {
                let expected = read_slot(&mut input);
                assert_eq!(slot, expected, "center ({x},{})", z - 1);
                slots += 1;
                successes += u32::from(slot.success);
                draws += i64::from(slot.draws);
            }
            assert_eq!(take::<1>(&mut input), [255], "center ({x},{})", z - 1);
        }
        for chunk in rows.drain(..36) {
            check_square_chunk(&chunk, &mut input, &features, pass, mines);
        }
    }
    for chunk in &rows {
        check_square_chunk(chunk, &mut input, &features, pass, mines);
    }
    assert_eq!(input.read(&mut [0]).unwrap(), 0);
    assert_eq!((slots, successes, draws), totals);
}

#[test]
#[ignore = "requires the verified 26.4 cache with reports"]
fn overworld_dispatch_inventory() {
    let pack = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let source = Terrain::overworld(&pack, 0).unwrap();
    let features = Features::new(&pack, &source).unwrap();
    let biomes: Vec<_> = pack
        .paths()
        .filter_map(|p| {
            p.strip_prefix("data/minecraft/worldgen/biome/")?
                .strip_suffix(".json")
        })
        .map(|name| format!("minecraft:{name}"))
        .collect();
    let plan = features
        .modifiers
        .schedule()
        .plan(0, [0, 0], biomes.iter().map(String::as_str), false)
        .unwrap();
    let mut roots = std::collections::BTreeSet::new();
    let mut missing = std::collections::BTreeSet::new();
    let mut count = 0;
    for entry in plan.entries() {
        let id = features.modifiers.configured_id(entry.id).unwrap();
        assert!(features.modifiers.supports(entry.id), "{}", entry.id);
        count += 1;
        roots.insert(id);
        if features.handler(id, Pass::AllFeatures).is_none() {
            missing.insert(id);
        }
    }
    println!(
        "{count} placements, {} roots, {} pending {missing:?}",
        roots.len(),
        missing.len()
    );
    assert_eq!((count, roots.len()), (197, 148));
    let branches = &features.branches;
    let nested = branches
        .terminals()
        .filter(|leaf| leaf.kind != "minecraft:no_op" && features.leaf_handler(leaf.id).is_none())
        .map(|leaf| (leaf.id, leaf.kind))
        .collect::<Vec<_>>();
    println!(
        "configured {}, nested {}, terminals {}",
        branches.configured().count(),
        branches.placed_ids().count(),
        branches.terminals().count()
    );
    assert_eq!(
        (
            branches.configured().count(),
            branches.placed_ids().count(),
            branches.terminals().count()
        ),
        (306, 189, 243)
    );
    assert_eq!(nested, Vec::new());
    assert_eq!(missing, std::collections::BTreeSet::new());
}

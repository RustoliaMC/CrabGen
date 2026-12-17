//! Java 26.3 structure stages exercised through the live caller's engine API.
#![cfg(test)]
#![cfg(feature = "java-26-3")]

#[path = "../../../test/vanilla/live263_stock.rs"]
mod stock;

use crabgen_engine::{
    BiomeId, ChunkPos, DataPack, Error, Kind, References, StartChunk, Terrain, World, WorldId,
};
use crabgen_nbt::{Compound, Limits, Tag, decode};
use std::{
    collections::{BTreeSet, HashMap},
    env, fs,
    io::Read,
    path::PathBuf,
};

const SEED: i64 = 12345;
const TRIAL: ChunkPos = ChunkPos(1022, 1029);
const VILLAGE: ChunkPos = ChunkPos(1004, 1041);
const MIXED: ChunkPos = ChunkPos(-158_061, -136_669);

#[test]
fn owner_order_and_limits() {
    fn shareable<T: Send + Sync + 'static>() {}
    shareable::<World>();
    shareable::<StartChunk>();
    shareable::<References>();

    for center in [ChunkPos(-1, 0), ChunkPos(-1_874_992, 1_874_991)] {
        let positions = center.start_window().unwrap();
        assert_eq!(positions[144], center);
        let expected =
            (-8..=8).flat_map(|z| (-8..=8).map(move |x| ChunkPos(center.0 + x, center.1 + z)));
        assert!(positions.into_iter().eq(expected));
    }
    for edge in [-1_874_993, 1_874_992, i32::MIN, i32::MAX] {
        for center in [ChunkPos(edge, 0), ChunkPos(0, edge)] {
            assert!(matches!(center.start_window(), Err(Error::Bounds(at)) if at == center));
        }
    }
}

fn data() -> DataPack {
    DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap()
}

fn enabled(pack: &DataPack) -> World {
    World::normal_overworld_with_structures(WorldId(8), "26.3", SEED, pack).unwrap()
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 with reports"]
fn owner_and_reference_admission() {
    let pack = data();
    let world = enabled(&pack);
    assert!(world.binding().generate_structures);
    let disabled = World::normal_overworld(WorldId(8), "26.3", SEED, &pack).unwrap();
    assert!(!disabled.binding().generate_structures);
    assert!(matches!(
        disabled.structure_starts(TRIAL),
        Err(Error::StructuresDisabled)
    ));
    assert!(matches!(
        world.structure_starts(ChunkPos(0, 1_875_000)),
        Err(Error::Bounds(_))
    ));
    let owners = TRIAL
        .start_window()
        .unwrap()
        .map(|pos| world.structure_starts(pos).unwrap());
    let mut window = owners.each_ref();
    check_adjustment_admission(&world, &disabled, &window);
    assert!(matches!(
        disabled.structure_references(TRIAL, &window),
        Err(Error::StructuresDisabled)
    ));
    // Missing even an empty owner is different from a verified empty slot.
    assert!(window[0].starts().is_empty());
    assert!(matches!(
        world.structure_references(TRIAL, &window[1..]),
        Err(Error::StartCount(288))
    ));
    assert!(matches!(
        world.structure_references_if_invariant(TRIAL, &window[1..]),
        Err(Error::StartCount(288))
    ));
    window.swap(0, 1);
    assert!(matches!(
        world.structure_adjustment_ids(TRIAL, &window),
        Err(Error::Neighbor { .. })
    ));
    assert!(matches!(
        world.structure_references(TRIAL, &window),
        Err(Error::Neighbor { expected, actual })
            if expected == owners[0].position() && actual == owners[1].position()
    ));
    window.swap(0, 1);

    // Even equal world metadata must not make independent bindings interchangeable.
    let other = enabled(&pack);
    assert_eq!(other.binding(), world.binding());
    let replacement = other.structure_starts(TRIAL).unwrap();
    window[144] = &replacement;
    assert!(matches!(
        world.structure_adjustment_ids(TRIAL, &window),
        Err(Error::Binding(TRIAL))
    ));
    assert!(matches!(
        world.structure_references(TRIAL, &window),
        Err(Error::Binding(TRIAL))
    ));
    assert!(matches!(
        world.structure_references_if_invariant(TRIAL, &window),
        Err(Error::Binding(TRIAL))
    ));
    let refs = world
        .structure_references(TRIAL, &owners.each_ref())
        .unwrap();
    check_worker_admission(&world, &other, &refs);
}

fn check_adjustment_admission(world: &World, disabled: &World, owners: &[&StartChunk]) {
    assert!(matches!(
        disabled.structure_adjustment_ids(TRIAL, owners),
        Err(Error::StructuresDisabled)
    ));
    assert!(matches!(
        world.structure_adjustment_ids(TRIAL, &owners[..288]),
        Err(Error::StartCount(288))
    ));
    // A larger owner set cannot repair an out-of-range target.
    let outside = ChunkPos(i32::MAX, 0);
    assert!(matches!(
        world.structure_adjustment_ids(outside, &[]),
        Err(Error::Bounds(at)) if at == outside
    ));
    assert!(matches!(
        world.structure_references(outside, &[]),
        Err(Error::Bounds(at)) if at == outside
    ));
    // Stock "cold" has a saved ocean ruin reference and no adjusting IDs.
    let cold = ChunkPos(1021, 1020);
    let starts = cold
        .start_window()
        .unwrap()
        .map(|p| world.structure_starts(p).unwrap());
    let window = starts.each_ref();
    let required = world.structure_adjustment_ids(cold, &window).unwrap();
    assert_eq!(required, BTreeSet::new());
    let refs = world
        .structure_references_in_order(cold, &window, &[])
        .unwrap();
    assert!(refs.entries().contains_key("minecraft:ocean_ruin_cold"));
    assert!(
        world
            .structure_references_in_order(cold, &window, &["minecraft:ocean_ruin_cold"])
            .is_err()
    );
}

fn check_worker_admission(world: &World, other: &World, refs: &References) {
    let mut worker = world.worker();
    let neighbors = TRIAL
        .biome_window()
        .unwrap()
        .map(|pos| worker.biomes(pos).unwrap());
    assert!(matches!(
        worker.fresh_terrain(TRIAL),
        Err(Error::MissingReferences(TRIAL))
    ));
    assert!(matches!(
        worker.terrain(TRIAL, neighbors.each_ref()),
        Err(Error::MissingReferences(TRIAL))
    ));
    assert!(matches!(
        other.worker().fresh_terrain_with_references(TRIAL, refs),
        Err(Error::Binding(TRIAL))
    ));
    let next = ChunkPos(1022, 1030);
    assert!(matches!(
        worker.fresh_terrain_with_references(next, refs),
        Err(Error::Neighbor { expected, actual: TRIAL }) if expected == next
    ));
    let mut wrong = neighbors.each_ref();
    wrong.swap(0, 1);
    assert!(matches!(
        worker.terrain_with_references(TRIAL, wrong, refs),
        Err(Error::Neighbor { .. })
    ));
    let foreign = other.worker().biomes(TRIAL).unwrap();
    wrong = neighbors.each_ref();
    wrong[4] = &foreign;
    assert!(matches!(
        worker.terrain_with_references(TRIAL, wrong, refs),
        Err(Error::Binding(TRIAL))
    ));
}

fn child<'a>(tag: &'a Compound, key: &str) -> &'a Compound {
    tag[key].as_compound().unwrap()
}

fn rows<'a>(tag: &'a Compound, key: &str) -> impl Iterator<Item = &'a Compound> {
    tag[key]
        .as_list()
        .unwrap()
        .iter()
        .map(|t| t.as_compound().unwrap())
}

fn check_starts(owner: &StartChunk, expected: &Compound) {
    let records = child(child(expected, "structures"), "starts");
    let pos = owner.position();
    assert_eq!(owner.starts().len(), records.len(), "starts {pos:?}");
    for start in owner.starts() {
        assert_eq!(start.chunk(), [pos.0, pos.1]);
        assert_eq!(
            &start.tag(),
            child(records, start.id()),
            "{pos:?} {}",
            start.id()
        );
    }
}

fn observed_order<'a>(
    mut required: BTreeSet<&str>,
    observations: impl IntoIterator<Item = &'a str>,
) -> Vec<&'a str> {
    let order = observations
        .into_iter()
        .filter(|id| required.remove(*id))
        .collect();
    assert_eq!(required, BTreeSet::new(), "missing observed IDs");
    order
}

#[test]
fn observed_order_preserves_first_visits_across_repeated_owners() {
    let trial = "minecraft:trial_chambers";
    let ruins = "minecraft:trail_ruins";
    let rows = [
        "minecraft:mineshaft",
        trial,
        trial,
        "minecraft:ocean_ruin_cold",
        ruins,
        ruins,
    ];
    assert_eq!(
        observed_order(BTreeSet::from([trial, ruins]), rows),
        [trial, ruins]
    );
}

fn resolve(
    world: &World,
    pos: ChunkPos,
    window: &[&StartChunk],
    target: &Compound,
) -> Vec<References> {
    let trial = "minecraft:trial_chambers";
    // Java reports one row per referenced start, including non-adjusting ones.
    let required = world.structure_adjustment_ids(pos, window).unwrap();
    let mut order = observed_order(
        required,
        rows(target, "traversal").map(|row| row["id"].as_str().unwrap()),
    );
    let mut variants = Vec::new();
    if matches!(pos, MIXED | VILLAGE) {
        let second = if pos == MIXED {
            "minecraft:trail_ruins"
        } else {
            "minecraft:village_snowy"
        };
        assert_eq!(order.len(), 2);
        assert!(order.contains(&trial) && order.contains(&second));
        let ambiguous = world.structure_references(pos, window).unwrap_err();
        assert!(matches!(ambiguous, Error::Structures(_)));
        assert_eq!(
            ambiguous.class(),
            crabgen_engine::ErrorClass::AmbiguousOrder
        );
        for invalid in [
            &[trial][..],
            &[trial, trial],
            &[trial, "minecraft:mineshaft"],
        ] {
            let rejected = world
                .structure_references_in_order(pos, window, invalid)
                .unwrap_err();
            assert!(matches!(rejected, Error::Structures(_)));
            assert_eq!(rejected.class(), crabgen_engine::ErrorClass::InvalidInput);
        }
        for _ in 0..2 {
            variants.push(
                world
                    .structure_references_in_order(pos, window, &order)
                    .unwrap(),
            );
            order.reverse();
        }
    } else {
        assert_eq!(order, [trial]);
        variants.push(world.structure_references(pos, window).unwrap());
    }
    // Both mixed controls are invariant. The village contributes nothing
    // here. In the other control the chambers and trail ruins affect
    // disjoint elevations, even where their horizontal bounds overlap.
    variants.push(
        world
            .structure_references_if_invariant(pos, window)
            .unwrap(),
    );
    for refs in &variants {
        check_entries(pos, refs, target);
    }
    variants
}

fn check_entries(pos: ChunkPos, refs: &References, target: &Compound) {
    assert_eq!(refs.position(), pos);
    let entries: Compound = refs
        .entries()
        .iter()
        .map(|(id, links)| (id.clone(), Tag::LongArray(links.clone())))
        .collect();
    assert_eq!(
        &entries,
        child(child(target, "structures"), "References"),
        "{pos:?}"
    );
}

// These controls all have nonempty beardifier inputs. Each frame carries
// the seed and chunk coordinates, then f32 bits in X, Z, Y stride order.
fn check_density(stream: &mut impl Read, pos: ChunkPos, variants: &[References]) {
    let mut header = [0; 16];
    stream.read_exact(&mut header).unwrap();
    assert_eq!(header[..8], SEED.to_be_bytes());
    assert_eq!(header[8..12], pos.0.to_be_bytes());
    assert_eq!(header[12..], pos.1.to_be_bytes());
    let mut bytes = vec![0; 16 * 16 * 384 * 4];
    stream.read_exact(&mut bytes).unwrap();
    let (samples, tail) = bytes.as_chunks::<4>();
    assert_eq!(tail, &[] as &[u8]);
    for (i, word) in samples.iter().enumerate() {
        let i = i32::try_from(i).unwrap();
        let at = [pos.0 * 16 + i % 16, i / 256 - 64, pos.1 * 16 + i / 16 % 16];
        for (variant, refs) in variants.iter().enumerate() {
            assert_eq!(
                refs.density(at).to_bits(),
                u32::from_be_bytes(*word),
                "{pos:?}, {at:?}, variant {variant}"
            );
        }
    }
}

fn check_terrain(
    result: &Terrain,
    expected: &stock::Expected,
    table: &[Option<BiomeId>],
    pos: ChunkPos,
) {
    let chunk = &result.chunk;
    assert_eq!(chunk.position, [pos.0, pos.1]);
    assert_eq!(result.quarts.position(), pos);
    assert_eq!(result.updates, expected.marks, "marks {pos:?}");
    assert!(
        chunk
            .blocks
            .iter()
            .map(|id| id.get())
            .eq(expected.blocks.iter().copied()),
        "blocks {pos:?}"
    );
    assert!(
        chunk
            .updates
            .iter()
            .copied()
            .map(u8::from)
            .eq(expected.flags.iter().copied()),
        "flags {pos:?}"
    );
    let translate = |&id: &u16| table[usize::from(id)].unwrap();
    assert!(
        chunk
            .biomes
            .iter()
            .copied()
            .eq(expected.zoom.iter().map(translate)),
        "zoom {pos:?}"
    );
    assert!(
        result
            .quarts
            .sections()
            .iter()
            .flatten()
            .copied()
            .eq(expected.quarts.iter().map(translate)),
        "quarts {pos:?}"
    );
    let kinds = [Kind::WorldSurface, Kind::OceanFloor]
        .into_iter()
        .chain(Kind::ALL);
    for (kind, heights) in kinds.zip(&expected.heights) {
        assert!(
            result
                .heights
                .get(kind)
                .relative()
                .iter()
                .map(|&word| i32::from(word) - 64)
                .eq(heights.iter().map(|word| i32::from(word.cast_signed()))),
            "{kind:?} {pos:?}"
        );
    }
}

fn replay(variable: &str, case: &str, targets: &[ChunkPos]) {
    let pack = data();
    let world = enabled(&pack);
    let directory = PathBuf::from(env::var_os(variable).unwrap());
    let path = directory.join(format!("{case}.structures.nbt"));
    let limits = Limits::default();
    assert!(path.metadata().unwrap().len() <= u64::try_from(limits.max_bytes).unwrap());
    let root = decode(&fs::read(path).unwrap(), limits).unwrap().root;
    assert_eq!(root["DataVersion"].as_int(), Some(pack.data_version()));
    assert_eq!(root["seed"].as_long(), Some(SEED));
    let saved = rows(&root, "owners")
        .map(|row| {
            (
                ChunkPos(row["x"].as_int().unwrap(), row["z"].as_int().unwrap()),
                row,
            )
        })
        .collect::<HashMap<_, _>>();
    stock::check_blocks(&directory, world.blocks());
    let table = stock::biome_table(&directory, &pack, world.biomes());
    let mut streams = stock::Streams::open(&directory, case, i32::try_from(targets.len()).unwrap());
    let mut density = fs::File::open(directory.join(format!("{case}.beard.bin"))).unwrap();
    let mut cache = HashMap::new();
    let mut worker = world.worker();
    for &pos in targets {
        let positions = pos.start_window().unwrap();
        for key in positions {
            cache.entry(key).or_insert_with(|| {
                let owner = world.structure_starts(key).unwrap();
                assert_eq!(owner.position(), key);
                check_starts(&owner, saved[&key]);
                owner
            });
        }
        let window = positions.map(|key| &cache[&key]);
        let variants = resolve(&world, pos, &window, saved[&pos]);
        check_density(&mut density, pos, &variants);
        let expected = streams.next(SEED, [pos.0, pos.1]);
        let volumes = pos
            .biome_window()
            .unwrap()
            .map(|p| worker.biomes(p).unwrap());
        for refs in &variants {
            std::thread::scope(|scope| {
                let pending = scope.spawn(|| {
                    world
                        .worker()
                        .fresh_terrain_with_references(pos, refs)
                        .unwrap()
                });
                let supplied = worker
                    .terrain_with_references(pos, volumes.each_ref(), refs)
                    .unwrap();
                check_terrain(&supplied, &expected, &table, pos);
                check_terrain(&pending.join().unwrap(), &expected, &table, pos);
            });
        }
    }
    assert_eq!(density.read(&mut [0]).unwrap(), 0, "trailing density bytes");
    streams.finish();
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_STRUCTURES_263 with trial"]
fn local_and_neighboring_trial_chambers() {
    replay(
        "CRABGEN_STRUCTURES_263",
        "trial",
        &[TRIAL, ChunkPos(1022, 1030)],
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_MIXED_263 with mixed_pieces"]
fn mixed_reference_order_comes_from_stock() {
    replay("CRABGEN_MIXED_263", "mixed_pieces", &[MIXED]);
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_MIXED_263 with mixed"]
fn mixed_village_order_has_invariant_density() {
    replay("CRABGEN_MIXED_263", "mixed", &[VILLAGE]);
}

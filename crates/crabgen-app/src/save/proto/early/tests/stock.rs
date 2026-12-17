//! Reconstruct direct-FULL support records without reusing any vanilla tags.
use super::{Compound, Dimension, JAVA_26_4, noise_biomes, structure_starts};
use crabgen_anvil::{ChunkPos, Region};
use crabgen_data::DataPack;
use crabgen_java_26_4::{
    bastion::Bastions, end, end_city::Cities, fortress::Progress, neighborhood::StructurePass,
    nether, nether_ruins::NetherRuins, pieces, placement::Placements, structures::Structures,
    terrain,
};
use std::{collections::BTreeMap, env, path::PathBuf};

const SEED: i64 = 12345;
const VILLAGE: [i32; 2] = [1004, 1045];
const BASTION: [i32; 2] = [-97, 5];
const CITY: [i32; 2] = [-120, -78];

fn data() -> DataPack {
    DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap()
}

fn area([x, z]: [i32; 2]) -> impl Iterator<Item = [i32; 2]> {
    (z - 11..=z + 11).flat_map(move |j| (x - 11..=x + 11).map(move |i| [i, j]))
}

fn compare<'a, M: Copy + Ord>(
    dimension: Dimension,
    center: [i32; 2],
    structures: impl Fn([i32; 2], bool) -> Compound,
    mut noise: impl FnMut([i32; 3]) -> [M; 64],
    name: impl FnMut(M) -> Option<&'a str> + Copy,
) {
    let path = PathBuf::from(env::var_os("CRABGEN_DIRECT_FULL").unwrap())
        .join(dimension.directory())
        .join("region");
    let mut files = BTreeMap::new();
    let mut counts = [0; 2];
    for at @ [x, z] in area(center) {
        let distance = x.abs_diff(center[0]).max(z.abs_diff(center[1]));
        if distance < 3 {
            continue;
        }
        let position = ChunkPos::new(x, z);
        let region = position.region();
        let file = files
            .entry((region.x(), region.z()))
            .or_insert_with(|| Region::open(path.join(region.file_name())).unwrap());
        let bytes = file
            .read(position, crabgen_anvil::Limits::default())
            .unwrap()
            .unwrap();
        let expected = crabgen_nbt::decode(&bytes, crabgen_nbt::Limits::default()).unwrap();
        let starts = structures(at, distance == 3);
        let actual = if distance == 3 {
            counts[0] += 1;
            let quarts: Vec<_> = JAVA_26_4
                .sections(dimension)
                .map(|y| noise([x, i32::from(y), z]))
                .collect();
            noise_biomes(dimension, at, starts, &quarts, name).unwrap()
        } else {
            counts[1] += 1;
            structure_starts(dimension, at, starts).unwrap()
        };
        let fields: Vec<_> = expected
            .root
            .iter()
            .filter_map(|(k, v)| (actual.root.get(k) != Some(v)).then_some(k))
            .collect();
        assert_eq!(fields.len(), 0, "{dimension} {at:?} fields {fields:?}");
        assert_eq!(actual, expected, "{dimension} {at:?}");
    }
    assert_eq!(counts, [24, 480]);
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_DIRECT_FULL from ChunkStatusVectors"]
fn overworld() {
    let data = data();
    let source = terrain::Terrain::overworld(&data, SEED).unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let structures = Structures::overworld(&data, &source, &placements).unwrap();
    let tile = structures
        .tile(VILLAGE.map(|v| v - 3), VILLAGE.map(|v| v + 3))
        .unwrap();
    let pass = StructurePass::new(&data, &source, &tile).unwrap();
    let mut worker = source.biomes().sampler();
    compare(
        Dimension::Overworld,
        VILLAGE,
        |at, refs| {
            if refs {
                pass.saved_tag(at).unwrap()
            } else {
                pass.saved_starts(at).unwrap()
            }
        },
        |section| worker.noise_section(section).unwrap(),
        |id| source.biomes().name(id),
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_DIRECT_FULL from ChunkStatusVectors"]
fn underworld() {
    let data = data();
    let source = nether::Terrain::new(&data, SEED).unwrap();
    let bastions = Bastions::new(&data, &source).unwrap();
    let ruins = NetherRuins::new(&data, &source).unwrap();
    let mut starts = Vec::new();
    for at in area(BASTION) {
        starts.extend(bastions.complexes().generate(at).unwrap());
        starts.extend(bastions.generate(at).unwrap());
        starts.extend(ruins.generate(at).unwrap());
    }
    let progress = Progress::default();
    let mut worker = source.worker();
    compare(
        Dimension::Nether,
        BASTION,
        |at, _| progress.saved_tag(at, &starts).unwrap(),
        |section| worker.noise_section(section).unwrap(),
        |id| source.biomes().name(id),
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_DIRECT_FULL from ChunkStatusVectors"]
fn islands() {
    let data = data();
    let source = end::Terrain::new(&data, SEED).unwrap();
    let cities = Cities::new(&data, &source).unwrap();
    let mut worker = source.worker();
    let mut starts = Vec::new();
    for at in area(CITY) {
        starts.extend(cities.generate(&mut worker, at).unwrap());
    }
    compare(
        Dimension::End,
        CITY,
        |at, _| pieces::structures(at, &starts).unwrap(),
        |section| worker.noise_section(section).unwrap(),
        |id| source.biomes().name(id),
    );
}

//! Default Superflat in the full linked structure schedule.

use super::*;
use crate::{
    flat::Flat,
    placement::Placements,
    structures::{Structures, Tile},
};
use crabgen_nbt::Tag;

fn window(features: &Features<'_>, flat: Flat, [x, z]: [i32; 2]) -> Vec<DecorationChunk> {
    let mut rows = Vec::new();
    for cz in z - 1..=z + 1 {
        for cx in x - 1..=x + 1 {
            rows.push(
                features
                    .prepare(flat.generate_terrain([cx, cz]).unwrap())
                    .unwrap(),
            );
        }
    }
    rows
}

fn place<'a>(
    data: &DataPack,
    features: &Features<'_>,
    flat: Flat,
    tile: &'a Tile,
    target: [i32; 2],
) -> (StructurePass<'a>, DecorationChunk) {
    assert!(tile.density(target).unwrap().is_empty());
    let mut chunks = window(features, flat, target);
    let initial = chunks[4].terrain.blocks.clone();
    let no_structures = features
        .diagnostic_row(&mut chunks, Pass::AllFeatures)
        .unwrap();
    assert_eq!(no_structures, [Vec::<Slot>::new()]);
    assert_eq!(chunks[4].terrain.blocks, initial);
    let mut pass = StructurePass::new(data, features.source, tile)
        .unwrap()
        .with_strongholds(data, features.source)
        .unwrap()
        .with_templates(data, features.source)
        .unwrap();
    let rows = features
        .row_with_structures(&mut chunks, Pass::AllFeatures, Some(&mut pass))
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0]
            .iter()
            .all(|s| s.kind == decoration::Kind::Structure)
    );
    assert!(rows[0].iter().any(|s| s.success));
    assert_eq!(pass.missing(), &std::collections::BTreeSet::new());
    assert_ne!(chunks[4].terrain.blocks, initial);
    (pass, chunks.swap_remove(4))
}

#[test]
#[ignore = "requires CRABGEN_DATA"]
fn superflat_structure_slots_without_plains_features() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let terrain = Terrain::overworld(&data, 0).unwrap();
    let flat = Flat::overworld(&data, terrain.blocks(), terrain.biomes()).unwrap();
    let features = Features::superflat(&data, &terrain).unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let structures = Structures::superflat(&data, &terrain, &placements).unwrap();
    let village = structures.tile([14, 2], [15, 2]).unwrap();
    let starts = village.linked([14, 2], "minecraft:village_plains").unwrap();
    assert_eq!(starts[0].chunk(), [15, 2]);
    let (_, center) = place(&data, &features, flat, &village, [14, 2]);
    let air = terrain.blocks().default_state("air").unwrap();
    assert!(center.terrain.blocks[4 * 256..].iter().any(|&id| id != air));

    let owner = [-19, -108];
    let target = [-23, -108];
    let stronghold = structures.tile(target, owner).unwrap();
    let starts = stronghold.linked(target, "minecraft:stronghold").unwrap();
    assert_eq!(starts[0].chunk(), owner);
    let (pass, center) = place(&data, &features, flat, &stronghold, target);
    let at = [-355, 15, -1723];
    assert_eq!(
        center.block_entities()[&at],
        rooms::spawner(at, "minecraft:silverfish")
    );
    let nbt = pass.saved_tag(owner).unwrap();
    let starts = nbt["starts"].as_compound().unwrap();
    let saved = starts["minecraft:stronghold"].as_compound().unwrap();
    assert!(
        saved["Children"].as_list().unwrap().iter().any(|tag| tag
            .as_compound()
            .unwrap()
            .get("Mob")
            == Some(&Tag::Byte(1)))
    );
}

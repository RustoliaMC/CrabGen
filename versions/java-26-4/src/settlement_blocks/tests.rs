use super::*;
use crate::{
    biomes::Biomes,
    decoration::Decoration,
    jigsaw::Jigsaws,
    placement::Placements,
    template_blocks::pool::fixture::{World, coords},
};
use crabgen_nbt::{Limits, decode};
use std::{env, fs};

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_SETTLEMENT_BLOCKS from SettlementBlockVectors.java"]
fn stock_settlements() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_SETTLEMENT_BLOCKS").unwrap()).unwrap();
    let doc = decode(
        &bytes,
        Limits {
            max_tags: 1_048_576,
            ..Limits::default()
        },
    )
    .unwrap();
    let slots = Decoration::overworld(&data).unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let table = SettlementBlocks::overworld(&data, &registry).unwrap();
    assert_eq!(table.templates.len(), 780);
    let mut counts = (0, 0, 0, 0);
    for seed in [12345, 0] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let layouts = Jigsaws::overworld(&data, &registry, seed, &biomes, &placements).unwrap();
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let start = layouts
                .in_chunk(coords(row))
                .unwrap()
                .into_iter()
                .find(|s| {
                    s.structure().starts_with("minecraft:village_")
                        || s.structure().starts_with("minecraft:abandoned_camp_")
                })
                .unwrap();
            assert_eq!(start.tag(), *row["saved"].as_compound().unwrap());
            counts.0 += 1;
            let mut world = World::new(&registry);
            for target in row["targets"].as_list().unwrap() {
                let target = target.as_compound().unwrap();
                let chunk = coords(target);
                let mut random = slots
                    .plan(seed, chunk, [], true)
                    .unwrap()
                    .entries()
                    .find(|e| e.id == start.structure())
                    .unwrap()
                    .random();
                world.prepare(chunk);
                table
                    .place_with(
                        &mut world,
                        chunk,
                        &start,
                        &mut random,
                        World::effect,
                        World::feature,
                    )
                    .unwrap();
                world.verify(target, &mut random);
                counts.1 += 1;
                counts.2 += world.counts().0;
                counts.3 += world.counts().1;
            }
        }
    }
    assert_eq!(counts, (9, 631, 34_205, 98));
}

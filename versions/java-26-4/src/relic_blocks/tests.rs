use super::*;
use crate::{
    biomes::Biomes,
    decoration::Decoration,
    jigsaw::Jigsaws,
    placement::Placements,
    template_blocks::pool::fixture::{World, coords},
};
use crabgen_data::blocks::StateId;
use crabgen_nbt::{Compound, Limits, Tag, decode};
use std::{env, fs};

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_RELIC_BLOCKS from RelicBlockVectors.java"]
fn stock_relics() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_RELIC_BLOCKS").unwrap()).unwrap();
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
    let table = RelicBlocks::overworld(&data, &registry, doc.root["level_seed"].as_long().unwrap())
        .unwrap();
    assert_eq!(table.templates.len(), 153);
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
                .find(|s| Some(s.structure()) == row["id"].as_str())
                .unwrap();
            assert_eq!(start.tag(), *row["saved"].as_compound().unwrap());
            counts.0 += 1;
            let mut world = World::new(&registry);
            if start.structure() == "minecraft:ancient_city" {
                world.protected = registry.default_state("bedrock");
            }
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
                verify_payloads(&registry, target);
                counts.1 += 1;
                counts.2 += world.counts().0;
                counts.3 += world.counts().1;
            }
        }
    }
    assert_eq!(counts, (15, 818, 142_743, 482));
}

fn verify_payloads(registry: &BlockRegistry, target: &Compound) {
    for key in ["entities", "defaults"] {
        for row in target[key].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            let Tag::IntArray(at) = &row["at"] else {
                panic!("at")
            };
            let at = at.as_slice().try_into().unwrap();
            let state = StateId::new(u16::try_from(row["state"].as_int().unwrap()).unwrap());
            let input = row
                .get("input")
                .map(|raw| raw.as_compound().unwrap().clone());
            let got = crate::template_entities::block(registry, at, state, input).unwrap();
            assert_eq!(got.as_ref(), row["saved"].as_compound(), "{key} {at:?}");
        }
    }
}

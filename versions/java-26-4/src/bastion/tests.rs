use super::*;
use crabgen_nbt::{Compound, Limits, Tag, decode};
use std::{env, fs};

#[test]
fn stock_region_and_first_piglin() {
    use crabgen_nbt::TagType;
    use crabgen_worldgen::random::RandomSource;
    assert_eq!(
        region_random(12345, [-101, -60]).next_long(),
        9_204_349_810_236_009_877
    );
    let mainhand = Compound::from([("id".into(), Tag::String("minecraft:crossbow".into()))]);
    let equipment = Compound::from([("mainhand".into(), Tag::Compound(mainhand))]);
    let nbt = Compound::from([
        ("id".into(), Tag::String("minecraft:piglin".into())),
        ("equipment".into(), Tag::Compound(equipment)),
        (
            "Pos".into(),
            Tag::List(
                TagType::Double,
                [-1593.5, 34.0, -955.5].map(Tag::Double).into(),
            ),
        ),
        (
            "Rotation".into(),
            Tag::List(TagType::Float, [180.0, 0.0].map(Tag::Float).into()),
        ),
    ]);
    let mut region = region_random(12345, [-100, -60]);
    let resident = Resident::finalize(&nbt, &mut region).unwrap();
    assert_eq!(resident.at, [-1594, 34, -956]);
    assert_eq!(
        resident.profile,
        Profile::Piglin {
            crossbow: true,
            cooldown: 623,
            armor: [true, false, false, false],
            enchantments: crate::spawn_traits::Enchantments::default(),
        }
    );
    assert_eq!(resident.traits.bonus.to_bits(), 0x3faf_203b_5a16_a05f);
    assert!(!resident.traits.left_handed);
}

fn coords(row: &Compound) -> [i32; 2] {
    ["x", "z"].map(|name| row[name].as_int().unwrap())
}

fn compare_tag(start: &Generated, row: &Compound) {
    let at = start.chunk();
    let expected = row["tag"].as_compound().unwrap();
    let children = expected["Children"].as_list().unwrap();
    for (index, (actual, want)) in start.children().iter().zip(children).enumerate() {
        let want = want.as_compound().unwrap();
        for key in [
            "id",
            "BB",
            "PosX",
            "PosY",
            "PosZ",
            "rotation",
            "pool_element",
        ] {
            assert_eq!(actual.get(key), want.get(key), "{at:?} #{index} {key}");
        }
    }
    assert_eq!(start.children().len(), children.len(), "{at:?}");
    for (index, (actual, want)) in start.children().iter().zip(children).enumerate() {
        assert_eq!(actual, want.as_compound().unwrap(), "{at:?} #{index}");
    }
    assert_eq!(&start.tag(), expected);
    let bounds = start.bounds();
    assert_eq!(
        row["bounds"],
        Tag::IntArray([bounds.min, bounds.max].concat())
    );
}

fn fixture() -> Compound {
    let bytes = fs::read(env::var_os("CRABGEN_BASTION").unwrap()).unwrap();
    decode(
        &bytes,
        Limits {
            max_tags: 1_048_576,
            max_bytes: 64 * 1024 * 1024,
            ..Limits::default()
        },
    )
    .unwrap()
    .root
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_BASTION from BastionVectors.java"]
fn stock_bastions() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let root = fixture();
    let mut counts = (0, 0, 0);
    for seed in [12345, 0] {
        let terrain = nether::Terrain::new(&data, seed).unwrap();
        let structures = Bastions::new(&data, &terrain).unwrap();
        let mut starts = Vec::new();
        let mut references = Vec::new();
        for input in root["rows"].as_list().unwrap() {
            let row = input.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let at = coords(row);
            let selected = structures.complexes().select(at).unwrap();
            let start = structures.generate(at).unwrap();
            match row["name"].as_str() {
                Some("minecraft:bastion_remnant") => {
                    assert_eq!(selected, Some(Kind::Bastion), "{seed} {at:?}");
                    let start = start.unwrap();
                    compare_tag(&start, row);
                    counts.0 += 1;
                    counts.1 += start.children().len();
                    starts.push(start);
                    references.extend(row["references"].as_list().unwrap());
                }
                Some("minecraft:fortress") => {
                    assert_eq!(selected, Some(Kind::Fortress), "{seed} {at:?}");
                    assert!(start.is_none());
                    counts.2 += 1;
                }
                _ => panic!("unexpected complex"),
            }
        }
        assert_eq!(references.len(), 25 * starts.len());
        for reference in references {
            let row = reference.as_compound().unwrap();
            let at = coords(row);
            let nbt = crate::pieces::structures(at, &starts).unwrap();
            let owners = nbt["References"]
                .as_compound()
                .unwrap()
                .get("minecraft:bastion_remnant");
            assert_eq!(
                owners.unwrap_or(&Tag::LongArray(Vec::new())),
                &row["owners"],
                "{seed} {at:?}"
            );
        }
    }
    assert_eq!(counts, (64, 5979, 64));
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_BASTION from BastionVectors.java"]
fn stock_blocks() {
    use crate::{
        decoration::Decoration,
        template_blocks::{Effect, pool::fixture::World},
    };
    use crabgen_worldgen::random::RandomSource;
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let root = fixture();
    let schedule = Decoration::nether(&data).unwrap();
    let mut counts = (0, 0, 0, 0);
    for seed in [12345, 0] {
        let terrain = nether::Terrain::new(&data, seed).unwrap();
        let layouts = Bastions::new(&data, &terrain).unwrap();
        let table = BastionBlocks::new(&data, &terrain).unwrap();
        for row in root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let Some(targets) = row.get("targets").and_then(Tag::as_list) else {
                continue;
            };
            let start = layouts.generate(coords(row)).unwrap().unwrap();
            let mut world = World::nether(terrain.blocks());
            for target in targets {
                let target = target.as_compound().unwrap();
                let chunk = coords(target);
                world.prepare(chunk);
                let mut random = schedule
                    .plan(seed, chunk, [], true)
                    .unwrap()
                    .entries()
                    .find(|e| e.id == start.structure())
                    .unwrap()
                    .random();
                let mut region = region_random(seed, chunk);
                let mut entities = target["entities"].as_list().unwrap().iter();
                let mut residents = target["residents"].as_list().unwrap().iter();
                table
                    .place_with(&mut world, chunk, &start, &mut random, |world, effect| {
                        match &effect {
                            Effect::BlockEntity { at, state, nbt } => {
                                let actual =
                                    blocks::block(terrain.blocks(), *at, *state, (**nbt).clone())?;
                                let expected = entities.next().unwrap().as_compound().unwrap();
                                assert_eq!(Tag::Compound(actual), expected["saved"]);
                            }
                            Effect::PoolEntity { nbt, .. } => {
                                let resident = Resident::finalize(nbt, &mut region)?;
                                let saved = residents.next().unwrap().as_compound().unwrap();
                                compare_resident(resident, saved);
                                counts.3 += 1;
                            }
                            _ => {}
                        }
                        world.effect(effect)
                    })
                    .unwrap();
                world.verify(target, &mut random);
                assert_eq!(residents.next(), None);
                assert_eq!(target["region"], Tag::Long(region.next_long()), "{chunk:?}");
                let (events, loads) = world.counts();
                counts.0 += 1;
                counts.1 += events;
                counts.2 += loads;
            }
        }
    }
    assert_eq!(counts, (157, 675_984, 73, 281));
}

fn compare_resident(resident: Resident, saved: &Compound) {
    assert_eq!(saved["id"].as_str(), Some(resident.id()));
    assert_eq!(
        saved["Pos"].as_list().unwrap(),
        resident.position.map(Tag::Double)
    );
    assert_eq!(
        saved["Rotation"].as_list().unwrap(),
        resident.rotation.map(Tag::Float)
    );
    if let Profile::Piglin { crossbow, .. } = resident.profile {
        let equipment = saved["equipment"].as_compound().unwrap();
        let hand = equipment["mainhand"].as_compound().unwrap();
        let weapon = if crossbow {
            "minecraft:crossbow"
        } else {
            "minecraft:golden_sword"
        };
        assert_eq!(hand["id"].as_str(), Some(weapon));
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA"]
fn linked_treasure_room() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let terrain = nether::Terrain::new(&data, 12345).unwrap();
    let layouts = Bastions::new(&data, &terrain).unwrap();
    let blocks = BastionBlocks::new(&data, &terrain).unwrap();
    let features = crate::nether_features::Features::new(&data, &terrain).unwrap();
    let mut worker = terrain.worker();
    let mut residents = Vec::new();
    let starts = layouts.nearby([-96, 6]).unwrap();
    let mut chunks = Vec::new();
    for z in 5..=7 {
        for x in -97..=-95 {
            let chunk = worker.generate_terrain([x, z]).unwrap();
            chunks.push(features.prepare(chunk).unwrap());
        }
    }
    features
        .decorate_row_with(&mut chunks, |world, _, entry, random| {
            if entry.id == "minecraft:bastion_remnant" {
                blocks
                    .place_linked(world, &starts, random, |resident| residents.push(resident))
                    .map(Some)
            } else {
                Ok(None)
            }
        })
        .unwrap();
    let entities = chunks[4].block_entities();
    assert_eq!(entities.len(), 3);
    assert_eq!(
        entities[&[-1530, 39, 98]]["id"].as_str(),
        Some("minecraft:mob_spawner")
    );
    for z in [97, 99] {
        assert_eq!(
            entities[&[-1525, 36, z]]["id"].as_str(),
            Some("minecraft:chest")
        );
    }
    let poses: Vec<_> = residents
        .iter()
        .map(|resident| (resident.id(), resident.at))
        .collect();
    assert_eq!(
        poses,
        [
            ("minecraft:piglin", [-1531, 44, 99]),
            ("minecraft:piglin_brute", [-1523, 37, 100]),
            ("minecraft:piglin_brute", [-1522, 37, 100]),
        ]
    );
}

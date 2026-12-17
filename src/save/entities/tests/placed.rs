//! Entity and block-entity NBT from actual 26.4 template placement.
mod difficulty;
use super::*;
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_java_26_4::{
    decoration::{HeightSource, PlacementContext},
    ores::{self, OreWorld},
    template_blocks::{Effect, PaletteSource, Prepared, Settings},
    template_entities::{self, Drowned, Weapon},
    templates::{Rotation, Transform},
};
use crabgen_worldgen::random::{LegacyRandom, RandomSource, WorldgenRandom, Xoroshiro};
use std::{collections::BTreeMap, env, fs};

fn sample() -> Compound {
    let path = env::var_os("CRABGEN_TEMPLATE_ENTITIES").unwrap();
    crabgen_nbt::decode(&fs::read(path).unwrap(), Limits::default())
        .unwrap()
        .root
}

fn uuid(fields: &Compound) -> [i32; 4] {
    let Tag::IntArray(words) = &fields["UUID"] else {
        panic!("expected UUID")
    };
    words.as_slice().try_into().unwrap()
}

// Vanilla writes attribute map values in JVM-dependent order. Require
// identical IDs, values, modifiers and every other list in the record.
fn normalize(mut fields: Compound) -> Compound {
    let Some(Tag::List(TagType::Compound, attributes)) = fields.get_mut("attributes") else {
        panic!("attributes")
    };
    attributes.sort_by_key(|entry| {
        entry.as_compound().unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    fields
}

pub(super) fn compare(chunk: [i32; 2], entity: Entity<'_>, reference: &Compound) {
    let doc = encode(chunk, vec![entity]).unwrap().unwrap();
    let rebuilt = doc.root["Entities"].as_list().unwrap()[0]
        .as_compound()
        .unwrap();
    assert_eq!(normalize(rebuilt.clone()), normalize(reference.clone()));
}

struct Air;

impl PlacementContext for Air {
    fn biome(&self, _: [i32; 3]) -> Option<&str> {
        None
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
}

impl OreWorld for Air {
    fn set_block(&mut self, _: [i32; 3], _: StateId) -> Result<(), ores::Error> {
        Ok(())
    }
}

fn igloo(catalog: &[Prepared], registry: &BlockRegistry, row: &Compound) {
    let rotation = match row["rotation"].as_str().unwrap() {
        "NONE" => Rotation::None,
        "CLOCKWISE_90" => Rotation::Clockwise90,
        "CLOCKWISE_180" => Rotation::Clockwise180,
        "COUNTERCLOCKWISE_90" => Rotation::Counterclockwise90,
        _ => panic!("unknown rotation"),
    };
    let mut blocks = BTreeMap::new();
    let mut people = Vec::new();
    for (template, y) in catalog.iter().zip([36, 51]) {
        let settings = Settings {
            transform: Transform {
                origin: [-24, y, 67],
                rotation,
                ..Transform::default()
            },
            clip: None,
            palette: PaletteSource::Origin,
            waterlogging: false,
            ignore_entities: false,
            known_shape: true,
        };
        template
            .place(
                &mut Air,
                settings,
                &mut WorldgenRandom::new(Xoroshiro::new(0)),
                &mut [],
                |_, effect| {
                    match effect {
                        Effect::BlockEntity { at, state, nbt }
                            if registry.state(state).unwrap().name()
                                != "minecraft:structure_block" =>
                        {
                            let fields = template_entities::block(registry, at, state, Some(*nbt))
                                .unwrap()
                                .unwrap();
                            blocks.insert(at, (state, fields));
                        }
                        Effect::Entity { anchor, nbt } => people.push((anchor, *nbt)),
                        _ => (),
                    }
                    Ok(())
                },
            )
            .unwrap();
    }
    assert_eq!(blocks.len(), 4);
    for block in row["blocks"].as_list().unwrap() {
        let data = block.as_compound().unwrap();
        let saved = data["saved"].as_compound().unwrap();
        let at = ["x", "y", "z"].map(|k| saved[k].as_int().unwrap());
        let (state, fields) = blocks.remove(&at).unwrap();
        assert_eq!(i32::from(state.get()), data["state"].as_int().unwrap());
        assert_eq!(&fields, saved);
    }
    assert!(blocks.is_empty());
    let mobs = row["mobs"].as_list().unwrap();
    assert_eq!(people.len(), 2);
    assert_eq!(people.len(), mobs.len());
    for (([x, _, z], input), saved) in people.into_iter().zip(mobs) {
        let fields = saved.as_compound().unwrap();
        let person = Entity::igloo(input, uuid(fields)).unwrap();
        compare([x.div_euclid(16), z.div_euclid(16)], person, fields);
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TEMPLATE_ENTITIES"]
fn stock_rotated_igloo_and_containers() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let catalog = Prepared::load_many(&data, &registry, &["igloo/bottom", "igloo/top"]).unwrap();
    let root = sample();
    let rows = root["igloo"].as_list().unwrap();
    assert_eq!(rows.len(), 4);
    for row in rows {
        igloo(&catalog, &registry, row.as_compound().unwrap());
    }
    let at = [-17, 19, 128];
    let bed = registry.default_state("red_bed").unwrap();
    assert_eq!(
        template_entities::block(&registry, at, bed, None).unwrap(),
        None
    );
    let containers = root["containers"].as_list().unwrap();
    assert_eq!(containers.len(), 8);
    for row in containers {
        let fields = row.as_compound().unwrap();
        let state = StateId::new(u16::try_from(fields["state"].as_int().unwrap()).unwrap());
        let input = fields["input"].as_compound().unwrap().clone();
        let entity = template_entities::block(&registry, at, state, Some(input))
            .unwrap()
            .unwrap();
        assert_eq!(Some(&entity), fields["saved"].as_compound());
        if let Some(chest) = fields.get("loot") {
            let seed = fields["seed"].as_long().unwrap();
            let expected = template_entities::loot(at, template_entities::IGLOO_LOOT, seed);
            assert_eq!(Some(&expected), chest.as_compound());
            assert_eq!(
                Some(entity),
                template_entities::block(&registry, at, state, None).unwrap()
            );
        }
    }
}

#[test]
#[ignore = "requires CRABGEN_TEMPLATE_ENTITIES"]
fn stock_drowned_after_load() {
    let data = sample();
    let mut vehicles = BTreeMap::new();
    let mut supported = 0;
    for row in data["drowned"].as_list().unwrap() {
        let fields = row.as_compound().unwrap();
        let seed = fields["seed"].as_long().unwrap();
        let mut region = Xoroshiro::new(seed);
        let mut private = LegacyRandom::new(!seed);
        let result = Drowned::draw(&mut region);
        if let Some(vehicle) = fields.get("vehicle") {
            let id = vehicle.as_compound().unwrap()["id"].as_str().unwrap();
            assert!(matches!(result,Err(template_entities::Error::Vehicle(found)) if id==found));
            *vehicles.entry(id).or_insert(0) += 1;
            continue;
        }
        let profile = result.unwrap();
        assert_eq!(
            region.next_long(),
            fields["next"].as_long().unwrap(),
            "region seed {seed}"
        );
        let bonuses = DrownedAttributes::draw(&mut private);
        assert_eq!(
            private.next_long(),
            fields["private_next"].as_long().unwrap(),
            "entity seed {seed}"
        );
        let saved = fields["mob"].as_compound().unwrap();
        let drowned = Entity::drowned_with([-4, 26, 11], uuid(saved), profile, bonuses).unwrap();
        compare([-1, 0], drowned, saved);
        supported += 1;
    }
    assert_eq!(supported, 250);
    assert_eq!(vehicles["minecraft:chicken"], 3);
    assert_eq!(vehicles["minecraft:zombie_nautilus"], 3);
}

#[test]
fn drowned_shell_equipment_and_private_randomness() {
    let drowned = Drowned {
        traits: traits(),
        baby: true,
        weapon: Some(Weapon::FishingRod),
        shell: true,
        zombie: crabgen_java_26_4::template_entities::ZombieTraits::default(),
    };
    let build = |uuid| Entity::drowned(BLOCK, uuid, drowned).unwrap();
    let entity = build([7; 4]);
    assert_eq!(entity, build([7; 4]));
    assert_ne!(
        entity.fields["attributes"],
        build([8; 4]).fields["attributes"]
    );
    assert_eq!(entity.fields["IsBaby"], Tag::Byte(1));
    assert_eq!(entity.fields["equipment"].as_compound().unwrap().len(), 2);
    assert_eq!(
        entity.fields["drop_chances"].as_compound().unwrap()["offhand"],
        Tag::Float(2.0)
    );
    assert!(Entity::igloo(Compound::new(), [0; 4]).is_err());
}

#[test]
#[ignore = "requires both stopped 26.4 frozen pilot saves"]
fn saved_drowned_private_attribute_boundary() {
    use crate::{
        ChunkPlan,
        profile::WorldSettings,
        save::{self, SaveError, Store},
    };
    use crabgen_java_26_4::simple_blocks::region_random;
    let mut bonuses = Vec::new();
    let plan = ChunkPlan::square(16, 16_328, 16_328).unwrap();
    for run in ["02-frozen", "03-frozen"] {
        let world = std::path::Path::new("test/runs/pilot")
            .join(run)
            .join("world");
        save::visit_records(&world, WorldSettings::normal(12_345), &plan, |record| {
            if record.store == Store::Entities {
                let saved = record.document.root["Entities"].as_list().unwrap()[0]
                    .as_compound()
                    .unwrap();
                let attr = |id| {
                    saved["attributes"]
                        .as_list()
                        .unwrap()
                        .iter()
                        .find_map(|tag| {
                            let entry = tag.as_compound().unwrap();
                            (entry["id"].as_str() == Some(id)).then_some(entry)
                        })
                        .unwrap()
                };
                let number = |v: &Tag| {
                    if let Tag::Double(n) = v {
                        *n
                    } else {
                        panic!("expected double")
                    }
                };
                let private = DrownedAttributes {
                    leader: None,
                    reinforcements: number(&attr("minecraft:spawn_reinforcements")["base"]),
                    knockback: number(
                        &attr("minecraft:knockback_resistance")["modifiers"]
                            .as_list()
                            .unwrap()[0]
                            .as_compound()
                            .unwrap()["amount"],
                    ),
                };
                let chunk = [1020, 1020];
                let profile = Drowned::draw(&mut region_random(12_345, chunk)).unwrap();
                let entity =
                    Entity::drowned_with([16_334, 58, 16_321], uuid(saved), profile, private)
                        .unwrap();
                compare(chunk, entity, saved);
                bonuses.push(private);
            }
            Ok::<(), SaveError>(())
        })
        .unwrap();
    }
    assert_eq!(bonuses.len(), 2);
    assert_ne!(bonuses[0], bonuses[1]);
}

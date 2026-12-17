//! Replay actual 26.4 creature groups from a controlled stock level.

use super::*;
use crabgen_data::DataPack;
use crabgen_java_26_4::{
    population::{Bounds, Candidate, Group, Inhabitant},
    population_rules::{Gene, Horse, SpeciesRules},
    spawn_traits::SpawnTraits,
};
use crabgen_nbt::{Limits, decode};
use crabgen_worldgen::random::{LegacyRandom, RandomSource, Xoroshiro};
use std::{env, fs};

const SPECIES: [Creature; 10] = [
    Creature::Camel,
    Creature::Horse,
    Creature::Donkey,
    Creature::Llama,
    Creature::Frog,
    Creature::Goat,
    Creature::Mooshroom,
    Creature::Panda,
    Creature::Parrot,
    Creature::Turtle,
];

fn request(creature: Creature, member: u8) -> Inhabitant {
    Inhabitant {
        candidate: Candidate {
            group: Group {
                index: 0,
                creature,
                size: 4,
                anchor: [-4, 11],
            },
            member,
            attempt: 0,
            accepted: member,
            block: [-4, 64, 11],
            rule_block: [-4, 64, 11],
            position: [-3.5, 64.0, 11.5],
            bounds: Bounds {
                min: [-4.0, 64.0, 11.0],
                max: [-3.0, 65.0, 12.0],
            },
            draws: 0,
        },
        yaw: 27.0,
    }
}

fn fresh(creature: Creature, appearance: Appearance) -> Resident {
    Resident {
        request: request(creature, 0),
        traits: SpawnTraits {
            bonus: 0.125,
            left_handed: false,
        },
        age: 0,
        appearance,
    }
}

#[test]
fn weak_panda_requires_both_genes() {
    for (hidden, expected) in [(Gene::Weak, 10.0), (Gene::Normal, 20.0)] {
        let resident = fresh(
            Creature::Panda,
            Appearance::Panda {
                main: Gene::Weak,
                hidden,
            },
        );
        let entity = entities(0, &[resident]).unwrap().pop().unwrap();
        assert_eq!(entity.fields["Health"], Tag::Float(expected));
        assert_eq!(entity.fields["CanPickUpLoot"], Tag::Byte(1));
    }
}

#[test]
fn rejects_incompatible_or_out_of_range_profiles() {
    for (creature, appearance) in [
        (
            Creature::Horse,
            Appearance::Horse(Horse {
                variant: 7,
                health: 22,
                speed: 0.22,
                jump: 0.51,
            }),
        ),
        (
            Creature::Horse,
            Appearance::Horse(Horse {
                variant: 3,
                health: 22,
                speed: f64::NAN,
                jump: 0.51,
            }),
        ),
        (
            Creature::Llama,
            Appearance::Llama {
                variant: 0,
                health: 19,
                strength: 6,
            },
        ),
        (Creature::Donkey, Appearance::Donkey { health: 31 }),
        (Creature::Goat, Appearance::Plain),
        (Creature::Parrot, Appearance::Parrot { variant: 5 }),
    ] {
        assert!(entities(0, &[fresh(creature, appearance)]).is_err());
    }
}

fn sorted(tag: &Tag) -> Compound {
    let mut fields = tag.as_compound().unwrap().clone();
    let Some(Tag::List(_, attributes)) = fields.get_mut("attributes") else {
        panic!("attributes")
    };
    attributes.sort_by_key(|attr| {
        attr.as_compound().unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    fields
}

fn compare(row: &Compound, rules: &SpeciesRules, kind: Creature) {
    let seed = row["seed"].as_long().unwrap();
    let biome = row["biome"].as_str().unwrap();
    let members = row["members"].as_list().unwrap();
    assert_eq!(members.len(), 4);
    let mut region = Xoroshiro::new(seed);
    let mut group = Vec::new();
    for (member, row) in (0..4_u8).zip(members) {
        let resident = rules
            .finalize(request(kind, member), biome, group.last(), &mut region)
            .unwrap();
        group.push(resident);
        let mut private = LegacyRandom::new(!(seed * 4 + i64::from(member)));
        assert_eq!(
            private.next_long(),
            row.as_compound().unwrap()["private_next"]
                .as_long()
                .unwrap(),
            "{kind:?} {seed} {member}"
        );
    }
    assert_eq!(
        region.next_long(),
        row["next"].as_long().unwrap(),
        "{kind:?} {seed}"
    );
    let mut records = entities(seed, &group).unwrap();
    for (entity, reference) in records.iter_mut().zip(members) {
        let saved = reference.as_compound().unwrap()["saved"]
            .as_compound()
            .unwrap();
        let Tag::IntArray(uuid) = &saved["UUID"] else {
            panic!("uuid")
        };
        entity.uuid = uuid.as_slice().try_into().unwrap();
    }
    let actual = save::entities::encode([-1, 0], records).unwrap().unwrap();
    for (member, (actual, reference)) in actual.root["Entities"]
        .as_list()
        .unwrap()
        .iter()
        .zip(members)
        .enumerate()
    {
        let expected = &reference.as_compound().unwrap()["saved"];
        assert_eq!(
            sorted(actual),
            sorted(expected),
            "{kind:?} seed {seed} member {member}"
        );
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_CREATURES from CreatureVectors"]
fn fresh_groups_match_stock() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let rules = SpeciesRules::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_CREATURES").unwrap()).unwrap();
    let doc = decode(
        &bytes,
        Limits {
            max_tags: 1_048_576,
            ..Limits::default()
        },
    )
    .unwrap();
    let mut seeds = std::collections::BTreeSet::new();
    let mut control = Xoroshiro::new(0);
    let mut invalid = Xoroshiro::new(0);
    let request = request(Creature::Horse, 1);
    assert!(
        rules
            .finalize(request, "minecraft:plains", None, &mut invalid)
            .is_err()
    );
    assert_eq!(invalid.next_long(), control.next_long());
    for tag in doc.root["rows"].as_list().unwrap() {
        let row = tag.as_compound().unwrap();
        let kind = SPECIES
            .into_iter()
            .find(|k| Some(k.id()) == row["type"].as_str())
            .unwrap();
        let seed = row["seed"].as_long().unwrap();
        assert!((0..64).contains(&seed));
        assert!(seeds.insert((kind, seed)));
        compare(row, &rules, kind);
    }
    assert_eq!(seeds.len(), SPECIES.len() * 64);
}

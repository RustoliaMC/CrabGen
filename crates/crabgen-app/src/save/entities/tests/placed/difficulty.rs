//! Controlled private and region streams for the four variable resident types.
use super::*;
use crate::save::entities::{templates::ZombieBonuses, village::village};
use crabgen_java_26_4::{
    bastion, mansion_blocks, spawn_traits::Difficulty, template_entities::VillageRules,
    templates::Template,
};

fn piglin(bow: bool, level: Difficulty, region: &mut impl RandomSource) -> Entity<'static> {
    let weapon = if bow {
        "minecraft:crossbow"
    } else {
        "minecraft:golden_sword"
    };
    let hand = Compound::from([("id".into(), Tag::String(weapon.into()))]);
    let equipment = Compound::from([("mainhand".into(), Tag::Compound(hand))]);
    let input = Compound::from([
        ("id".into(), Tag::String("minecraft:piglin".into())),
        ("equipment".into(), Tag::Compound(equipment)),
        (
            "Pos".into(),
            Tag::List(TagType::Double, [0.5, 64., 0.5].map(Tag::Double).into()),
        ),
        (
            "Rotation".into(),
            Tag::List(TagType::Float, vec![Tag::Float(0.); 2]),
        ),
    ]);
    let resident = bastion::Resident::finalize_at(&input, region, level).unwrap();
    Entity::bastion(resident, [0; 4]).unwrap()
}

fn source(data: &DataPack) -> Compound {
    let blocks = BlockRegistry::load(data).unwrap();
    let id = "minecraft:village/snowy/zombie/villagers/unemployed";
    let template = Template::load(data, &blocks, id).unwrap();
    let mut nbt = template.entities()[0].nbt.clone();
    nbt.remove("UUID");
    // DifficultyVectors creates a fresh entity with no preexisting modifier.
    nbt.insert(
        "attributes".into(),
        Tag::List(TagType::Compound, Vec::new()),
    );
    nbt.insert(
        "Pos".into(),
        Tag::List(TagType::Double, [0.5, 64., 0.5].map(Tag::Double).into()),
    );
    nbt.insert(
        "Rotation".into(),
        Tag::List(TagType::Float, vec![Tag::Float(0.); 2]),
    );
    nbt
}

fn compare_fields(mob: &str, seed: i64, fields: &Compound, saved: &Compound) {
    let mut keys = vec!["equipment", "Health", "LeftHanded", "CanPickUpLoot"];
    if matches!(mob, "drowned" | "zombie_villager") {
        keys.extend(["IsBaby", "CanBreakDoors", "drop_chances"]);
    }
    for name in keys {
        assert_eq!(fields.get(name), saved.get(name), "{mob} {seed} {name}");
    }
    let attributes = fields["attributes"].as_list().unwrap();
    for expected in saved["attributes"].as_list().unwrap() {
        let id = expected.as_compound().unwrap()["id"].as_str().unwrap();
        if matches!(id, "minecraft:movement_speed" | "minecraft:attack_damage") {
            continue;
        }
        assert!(
            attributes.contains(expected),
            "{mob} {seed} {id} expected {expected:?} got {attributes:?}"
        );
    }
}

fn rows(variable: &str) -> Compound {
    let bytes = fs::read(env::var_os(variable).unwrap()).unwrap();
    crabgen_nbt::decode(
        &bytes,
        Limits {
            max_tags: 1_048_576,
            max_bytes: 32 * 1024 * 1024,
            ..Limits::default()
        },
    )
    .unwrap()
    .root
}

#[test]
fn hard_drowned_leader_with_controlled_streams() {
    let mut random = Xoroshiro::new(76);
    let profile = Drowned::draw_at(&mut random, Difficulty::Hard).unwrap();
    assert_eq!(random.next_long(), 5_623_471_261_280_134_067);
    let private = DrownedAttributes::draw_at(&mut LegacyRandom::new(76), Difficulty::Hard);
    let entity = Entity::drowned_with([0, 64, 0], [0; 4], profile, private).unwrap();
    assert_eq!(entity.fields["Health"], Tag::Float(64.066_87));
    assert_eq!(entity.fields["CanBreakDoors"], Tag::Byte(1));
    assert_eq!(entity.fields["CanPickUpLoot"], Tag::Byte(0));
    assert_eq!(entity.fields.get("equipment"), None);
}

#[test]
fn aged_drowned_has_both_follow_range_modifiers() {
    let hard = Difficulty::Hard.with_multiplier(0.875).unwrap();
    let mut random = Xoroshiro::new(4);
    let profile = Drowned::draw_at(&mut random, hard).unwrap();
    assert_eq!(random.next_long(), 8_320_842_687_537_710_241);
    let private = ZombieBonuses::draw_at(&mut LegacyRandom::new(4), hard);
    let entity = Entity::drowned_profile([0, 64, 0], [0; 4], profile, private).unwrap();
    let follow = entity.fields["attributes"]
        .as_list()
        .unwrap()
        .iter()
        .filter_map(Tag::as_compound)
        .find(|entry| entry["id"].as_str() == Some("minecraft:follow_range"))
        .unwrap();
    let modifiers = follow["modifiers"].as_list().unwrap();
    assert_eq!(modifiers.len(), 2);
    let extra = modifiers[1].as_compound().unwrap();
    assert_eq!(
        extra["id"].as_str(),
        Some("minecraft:zombie_random_spawn_bonus")
    );
    assert_eq!(extra["operation"].as_str(), Some("add_multiplied_total"));
    assert_eq!(extra["amount"], Tag::Double(1.205_671_843_675_511_4));
}

fn profiles(data: &DataPack) -> [(&'static str, Difficulty, VillageRules); 7] {
    [
        ("HARD", Difficulty::Hard),
        ("NORMAL", Difficulty::Normal),
        ("EASY", Difficulty::Easy),
        ("PEACEFUL", Difficulty::Peaceful),
        (
            "NORMAL",
            Difficulty::Normal
                .with_multiplier(f32::from_bits(0x3b88_8800))
                .unwrap(),
        ),
        ("NORMAL", Difficulty::Normal.with_multiplier(0.25).unwrap()),
        ("HARD", Difficulty::Hard.with_multiplier(0.875).unwrap()),
    ]
    .map(|(name, level)| {
        (
            name,
            level,
            VillageRules::load(data).unwrap().with_difficulty(level),
        )
    })
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_DIFFICULTY from DifficultyVectors.java"]
fn controlled_residents() {
    check_residents("CRABGEN_DIFFICULTY", [96, 22, 4202, 10, 0]);
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_AGED_DIFFICULTY from DifficultyVectors.java --aged"]
fn controlled_aged_residents() {
    check_residents("CRABGEN_AGED_DIFFICULTY", [0, 36, 5724, 44, 182]);
}

fn check_residents(variable: &str, expected: [usize; 5]) {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let source = source(&data);
    let profiles = profiles(&data);
    let mut totals = [0; 5];
    for row in rows(variable)["rows"].as_list().unwrap() {
        let row = row.as_compound().unwrap();
        let Some(mob) = row.get("mob").and_then(Tag::as_str) else {
            continue;
        };
        let &(_, level, ref rules) = profiles
            .iter()
            .find(|(key, level, _)| {
                row["difficulty"].as_str() == Some(key)
                    && row
                        .get("multiplier")
                        .is_none_or(|v| v == &Tag::Float(level.multiplier()))
            })
            .unwrap();
        let seed = row["seed"].as_long().unwrap();
        let mut region = Xoroshiro::new(seed);
        if row.contains_key("blocked") {
            match mob {
                "vindicator" => {
                    assert!(mansion_blocks::Resident::vindicator(level, &mut region).is_err());
                }
                "drowned" => assert!(Drowned::draw_at(&mut region, level).is_err()),
                "zombie_villager" => assert!(
                    rules
                        .resident(source.clone(), true, "minecraft:plains", &mut region)
                        .is_err()
                ),
                other => panic!("blocked {other}"),
            }
            assert_eq!(region.next_long(), Xoroshiro::new(seed).next_long());
            totals[0] += 1;
            continue;
        }
        let private = || ZombieBonuses::draw_at(&mut LegacyRandom::new(seed), level);
        let slot = [0, 64, 0];
        let result = match mob {
            "piglin_sword" | "piglin_bow" => Ok(piglin(mob == "piglin_bow", level, &mut region)),
            "vindicator" => {
                let profile = mansion_blocks::Resident::vindicator(level, &mut region).unwrap();
                Ok(Entity::mansion(slot, profile, [0; 4]).unwrap())
            }
            "drowned" => Drowned::draw_at(&mut region, level)
                .map(|profile| Entity::drowned_profile(slot, [0; 4], profile, private()).unwrap()),
            "zombie_villager" => rules
                .resident(source.clone(), true, "minecraft:plains", &mut region)
                .map(|resident| village(&resident, [0; 4], Some(private())).unwrap()),
            other => panic!("unexpected resident {other}"),
        };
        let entity = result.unwrap();
        assert_eq!(
            Tag::Long(region.next_long()),
            row["after"],
            "{mob} {level:?} {seed}"
        );
        if row["vehicle"] == Tag::Byte(1) {
            assert!(matches!(
                entity.id,
                "minecraft:chicken" | "minecraft:zombie_nautilus"
            ));
            assert_eq!(entity.fields["Passengers"].as_list().unwrap().len(), 1);
            totals[1] += 1;
            continue;
        }
        compare_fields(
            mob,
            seed,
            &entity.fields,
            row["saved"].as_compound().unwrap(),
        );
        totals[2] += 1;
        if matches!(mob, "drowned" | "zombie_villager") {
            totals[3] += usize::from(private().attributes.leader.is_some());
            totals[4] += usize::from(private().follow_range.is_some());
        }
    }
    assert_eq!(totals, expected);
}

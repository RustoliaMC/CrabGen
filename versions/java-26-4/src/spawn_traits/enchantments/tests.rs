use super::*;
use crabgen_nbt::{Limits, decode};
use crabgen_worldgen::random::Xoroshiro;
use std::{env, fs};

fn inputs() -> Compound {
    let bytes = fs::read(env::var_os("CRABGEN_DIFFICULTY").unwrap()).unwrap();
    decode(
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

fn identify(id: &str) -> (Kind, i32) {
    if let Some(gear) = Kind::tool(id) {
        return gear;
    }
    let tier = [
        Tier::Leather,
        Tier::Copper,
        Tier::Gold,
        Tier::Chainmail,
        Tier::Iron,
        Tier::Diamond,
    ]
    .into_iter()
    .find(|tier| id.starts_with(&format!("minecraft:{}_", tier.material().0)))
    .unwrap();
    let (_, slot) = id.split_once('_').unwrap();
    let kind = match slot {
        "helmet" => Kind::Helmet,
        "chestplate" => Kind::Chestplate,
        "leggings" => Kind::Leggings,
        "boots" => Kind::Boots,
        _ => panic!("unknown armor slot {slot}"),
    };
    (kind, tier.material().1)
}

#[test]
#[ignore = "requires CRABGEN_DIFFICULTY from DifficultyVectors.java"]
fn stock_equipment() {
    let root = inputs();
    let rows = root["rows"].as_list().unwrap();
    let mut counts = [0; 3];
    for row in rows {
        let row = row.as_compound().unwrap();
        let Some(id) = row.get("item").and_then(Tag::as_str) else {
            continue;
        };
        let (kind, value) = identify(id);
        counts[0] += 1;
        assert_eq!(row["value"], Tag::Int(value), "{id}");
        for (index, choices) in row["choices"].as_list().unwrap().iter().enumerate() {
            let cost = i32::try_from(index + 1).unwrap();
            let expected = choices.as_list().unwrap();
            let actual = kind.choices(cost);
            counts[1] += 1;
            assert_eq!(actual.len(), expected.len(), "{id} {cost}");
            for (got, want) in actual.iter().zip(expected) {
                let want = want.as_compound().unwrap();
                assert_eq!(want["weight"], Tag::Int(got.weight));
                assert_eq!(want["level"], Tag::Int(i32::from(got.level)));
                let name = format!("minecraft:{}", kind.rules()[got.index].name);
                assert_eq!(want["name"].as_str(), Some(name.as_str()), "{id} {cost}");
            }
        }
        for (seed, roll) in row["rolls"].as_list().unwrap().iter().enumerate() {
            let mut random = Xoroshiro::new(i64::try_from(seed).unwrap());
            let got = Upgrade::roll(kind, value, &mut random).unwrap();
            let want = roll.as_compound().unwrap();
            assert_eq!(want["levels"], Tag::Compound(got.levels()), "{id} {seed}");
            assert_eq!(want["after"], Tag::Long(random.next_long()), "{id} {seed}");
            counts[2] += 1;
        }
    }
    assert_eq!(counts, [32, 736, 6144]);
}

#[test]
#[ignore = "requires CRABGEN_DIFFICULTY from DifficultyVectors.java"]
fn stock_peaceful_creation() {
    let root = inputs();
    let rows = root["rows"].as_list().unwrap();
    let expected = rows[0].as_compound().unwrap()["peaceful"]
        .as_compound()
        .unwrap();
    for name in [
        "witch",
        "elder_guardian",
        "drowned",
        "evoker",
        "vindicator",
        "zombie_villager",
        "piglin_brute",
        "hoglin",
        "piglin",
        "shulker",
        "cat",
        "allay",
        "iron_golem",
        "villager",
        "camel",
        "horse",
        "armor_stand",
        "cushion",
        "pig",
        "sheep",
        "cow",
        "item_frame",
        "chest_minecart",
    ] {
        let id = format!("minecraft:{name}");
        assert_eq!(
            expected[&id],
            Tag::Byte(i8::from(Difficulty::Peaceful.allows(&id))),
            "{name}"
        );
    }
}

#[test]
fn hard_gold_boots_match_the_four_enchantment_stock_roll() {
    let mut random = Xoroshiro::new(143);
    let got = Upgrade::roll(Kind::Boots, 25, &mut random).unwrap();
    let expected = [
        ("minecraft:unbreaking", 1),
        ("minecraft:feather_falling", 2),
        ("minecraft:depth_strider", 1),
        ("minecraft:protection", 2),
    ]
    .map(|(id, level)| (id.to_owned(), Tag::Int(level)));
    assert_eq!(got.levels(), Compound::from(expected));
    assert_eq!(random.next_long(), 5_013_179_073_569_388_584);
}

#[test]
fn initial_probability_and_peaceful_species() {
    for difficulty in [Difficulty::Easy, Difficulty::Normal, Difficulty::Peaceful] {
        assert_eq!(difficulty.multiplier().to_bits(), 0);
        assert!(difficulty.allows("minecraft:piglin"));
        assert!(difficulty.allows("minecraft:shulker"));
    }
    assert_eq!(Difficulty::Hard.multiplier().to_bits(), 0.125_f32.to_bits());
    assert!(!Difficulty::Peaceful.allows("minecraft:witch"));
    assert!(Difficulty::Hard.allows("minecraft:witch"));
}

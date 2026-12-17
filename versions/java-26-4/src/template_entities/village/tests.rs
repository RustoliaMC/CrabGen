use super::*;
use crabgen_worldgen::random::Xoroshiro;
#[test]
fn inherited_range_skips_only_the_bonus_draw() {
    let modifier = Compound::from([
        (
            "id".into(),
            Tag::String("minecraft:random_spawn_bonus".into()),
        ),
        (
            "operation".into(),
            Tag::String("add_multiplied_base".into()),
        ),
        ("amount".into(), Tag::Double(0.0625)),
    ]);
    let attribute = Compound::from([
        ("id".into(), Tag::String("minecraft:follow_range".into())),
        (
            "modifiers".into(),
            Tag::List(
                super::super::TagType::Compound,
                vec![Tag::Compound(modifier)],
            ),
        ),
    ]);
    let nbt = Compound::from([(
        "attributes".into(),
        Tag::List(
            super::super::TagType::Compound,
            vec![Tag::Compound(attribute)],
        ),
    )]);
    let mut region = Xoroshiro::new(9);
    let mut control = Xoroshiro::new(9);
    let t = traits(&nbt, "minecraft:cat", &mut region).unwrap();
    assert_eq!(t.bonus.to_bits(), 0.0625_f64.to_bits());
    assert_eq!(t.left_handed, control.next_float() < 0.05);
    assert_eq!(region.next_long(), control.next_long());
}

#[test]
fn unexpected_species_and_mismatched_finalize_fail_closed() {
    let rules = VillageRules {
        difficulty: crate::spawn_traits::Difficulty::default(),
        riders: crate::template_entities::RiderRules::default(),
    };
    for (id, finalize) in [
        ("minecraft:cow", false),
        ("minecraft:armor_stand", true),
        ("minecraft:other", true),
    ] {
        let input = Compound::from([
            ("id".into(), Tag::String(id.into())),
            (
                "Pos".into(),
                Tag::List(super::super::TagType::Double, vec![Tag::Double(1.0); 3]),
            ),
        ]);
        assert!(
            rules
                .resident(input, finalize, "minecraft:plains", &mut Xoroshiro::new(1))
                .is_err()
        );
    }
}

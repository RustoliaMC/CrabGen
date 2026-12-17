mod settlement;
mod trial;

use super::*;
use crabgen_worldgen::random::Xoroshiro;

#[test]
fn marker_uses_the_last_seed_and_omits_zero() {
    let at = [-32, 17, 63];
    let plain = empty_chest(at);
    let marked = loot(at, IGLOO_LOOT, i64::MIN);
    assert!(plain.contains_key("Items"));
    assert!(!marked.contains_key("Items"));
    assert!(!marked.contains_key("keepPacked"));
    assert_eq!(marked["x"], Tag::Int(-32));
    assert_eq!(marked["LootTableSeed"], Tag::Long(i64::MIN));
    assert!(!loot(at, IGLOO_LOOT, 0).contains_key("LootTableSeed"));
}

#[test]
fn controls_held_items_and_keeps_the_next_draw() {
    // WorldGenLevel streams from TemplateEntityVectors.
    for (seed, baby, weapon, shell, next) in [
        (8, true, None, false, -1_519_890_184_892_022_180),
        (
            20,
            false,
            Some(Weapon::FishingRod),
            false,
            -1_136_886_458_770_611_832,
        ),
        (
            25,
            false,
            Some(Weapon::Trident),
            true,
            -7_747_428_991_315_920_806,
        ),
    ] {
        let mut source = Xoroshiro::new(seed);
        let profile = Drowned::draw(&mut source).unwrap();
        assert_eq!(
            (profile.baby, profile.weapon, profile.shell),
            (baby, weapon, shell)
        );
        assert_eq!(source.next_long(), next);
    }
}

#[test]
fn unsupported_mounts_abort_before_serialization() {
    for (seed, id) in [
        (155, "minecraft:zombie_nautilus"),
        (191, "minecraft:chicken"),
    ] {
        assert!(
            matches!(Drowned::draw(&mut Xoroshiro::new(seed)),Err(Error::Vehicle(name)) if name==id)
        );
    }
}

//! Opt-in comparisons with stock entity serialization, including all nested tags.

use super::*;
use crate::{
    ChunkPlan,
    profile::WorldSettings,
    save::{self, SaveError, Store},
};
use crabgen_java_26_4::simple_blocks::region_random;
use crabgen_worldgen::random::RandomSource;
use std::{env, fs, path::Path};

fn integers<const N: usize>(tag: &Tag) -> [i32; N] {
    let Tag::IntArray(words) = tag else {
        panic!("expected int array")
    };
    words.as_slice().try_into().unwrap()
}

fn identity(entity: &Tag) -> [i32; 4] {
    integers(&entity.as_compound().unwrap()["UUID"])
}

#[test]
#[ignore = "requires CRABGEN_ENTITIES from EntityVectors"]
fn stock_unticked_entities_and_remaining_random_stream() {
    let bytes = fs::read(env::var_os("CRABGEN_ENTITIES").unwrap()).unwrap();
    let fixture = crabgen_nbt::decode(&bytes, Limits::default()).unwrap();
    let rows = fixture.root["rows"].as_list().unwrap();
    assert_eq!(rows.len(), 128);
    let mut hands = 0;
    for (index, row) in rows.iter().enumerate() {
        let row = row.as_compound().unwrap();
        let seed = row["seed"].as_long().unwrap();
        let at = integers(&row["block"]);
        let chunk = [at[0].div_euclid(16), at[2].div_euclid(16)];
        let mut source = region_random(seed, chunk);
        for _ in 0..row["preceding"].as_int().unwrap() {
            source.next_long();
        }
        let traits = SpawnTraits::draw(&mut source);
        hands += usize::from(traits.left_handed);
        assert_eq!(
            source.next_long(),
            row["next"].as_long().unwrap(),
            "row {index}"
        );
        let loot_seed = row["loot"].as_long().unwrap();
        let cart = Entity::minecart(ChestMinecart { at, loot_seed }, identity(&row["cart"]));
        let elder = Entity::elder_guardian(at, identity(&row["elder"]), traits).unwrap();
        let document = encode(chunk, vec![cart, elder]).unwrap().unwrap();
        let tags = document.root["Entities"].as_list().unwrap();
        assert_eq!(tags[0], row["cart"], "cart {index}");
        assert_eq!(tags[1], row["elder"], "elder {index}");
    }
    assert_eq!(hands, 8);
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "checked every floored block value is in i32 bounds"
)]
fn block(entity: &Compound) -> [i32; 3] {
    let coords = entity["Pos"].as_list().unwrap();
    assert_eq!(coords.len(), 3);
    std::array::from_fn(|i| {
        let Tag::Double(value) = coords[i] else {
            panic!("expected double")
        };
        let cell = value.floor();
        assert!((f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&cell));
        cell as i32
    })
}

#[derive(Default, Debug)]
struct Counts {
    carts: usize,
    elders: usize,
    exclusive: usize,
    mixed: usize,
}

fn check_slot(chunk: [i32; 2], seed: i64, document: &Document, counts: &mut Counts) {
    let records = document.root["Entities"].as_list().unwrap();
    let mut source = region_random(seed, chunk);
    let mut fresh = Vec::new();
    let mut expected = Vec::new();
    for row in records {
        let fields = row.as_compound().unwrap();
        let at = block(fields);
        let uuid = identity(row);
        match fields["id"].as_str().unwrap() {
            MINECART => {
                let loot_seed = fields
                    .get("LootTableSeed")
                    .map_or(0, |v| v.as_long().unwrap());
                fresh.push(Entity::minecart(ChestMinecart { at, loot_seed }, uuid));
                counts.carts += 1;
            }
            ELDER_GUARDIAN => {
                // No preceding region draws for these six measured targets.
                let traits = SpawnTraits::draw(&mut source);
                fresh.push(Entity::elder_guardian(at, uuid, traits).unwrap());
                counts.elders += 1;
            }
            _ => continue,
        }
        expected.push(row.clone());
    }
    let rebuilt = encode(chunk, fresh).unwrap();
    if expected.is_empty() {
        assert!(rebuilt.is_none());
        return;
    }
    let mut projected = document.clone();
    if expected.len() == records.len() {
        counts.exclusive += 1;
    } else {
        counts.mixed += 1;
        projected
            .root
            .insert("Entities".into(), Tag::List(TagType::Compound, expected));
    }
    assert_eq!(rebuilt.as_ref(), Some(&projected), "chunk {chunk:?}");
}

#[test]
#[ignore = "requires stopped pilot and zero-origin saves"]
fn stopped_structure_entities() {
    for (run, seed, center, carts, elders) in [
        ("pilot/02-frozen", 12_345, 16_384, 22, 6),
        ("pilot/03-frozen", 12_345, 16_384, 21, 6),
        ("zero-origin/01-frozen", 0, 0, 18, 0),
    ] {
        let path = Path::new("test/runs").join(run).join("world");
        let plan = ChunkPlan::square(512, center, center).unwrap();
        let mut counts = Counts::default();
        let coverage = save::visit_records(&path, WorldSettings::normal(seed), &plan, |record| {
            if record.store == Store::Entities {
                let pos = record.entry.pos;
                check_slot([pos.x, pos.z], seed, &record.document, &mut counts);
            }
            Ok::<(), SaveError>(())
        })
        .unwrap();
        assert_eq!((counts.carts, counts.elders), (carts, elders));
        println!("{run}, {} slots, {counts:?}", coverage.entities);
    }
}

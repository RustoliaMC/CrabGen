//! Compare mounted entity trees after stock protochunk insertion and reload.
use super::*;
use crabgen_java_26_4::{
    spawn_traits::Difficulty,
    template_entities::{RiderRules, VillageRules},
    templates::Template,
};

fn fixture() -> Compound {
    let bytes = fs::read(env::var_os("CRABGEN_RIDERS").unwrap()).unwrap();
    crabgen_nbt::decode(
        &bytes,
        Limits {
            max_tags: 1_048_576,
            max_bytes: 16 * 1024 * 1024,
            ..Limits::default()
        },
    )
    .unwrap()
    .root
}

fn passenger(record: &Compound) -> Option<&Compound> {
    let [Tag::Compound(passenger)] = record.get("Passengers")?.as_list().unwrap() else {
        panic!("expected one passenger")
    };
    Some(passenger)
}

#[test]
fn passenger_ownership_and_identity() {
    let uuid = [1, 2, 3, 4];
    let resident = |seed| {
        Entity::drowned(
            [-4, 26, 11],
            uuid,
            Drowned::draw(&mut Xoroshiro::new(seed)).unwrap(),
        )
        .unwrap()
    };
    let chicken = resident(191);
    assert_eq!(chicken, resident(191));
    assert_eq!(
        chicken.uuid,
        [574_887_482, 82_806_378, -1_458_358_991, -462_010_866]
    );
    let nautilus = resident(155);
    assert_eq!(
        nautilus.uuid,
        [-1_389_416_879, -249_067_938, -1_745_437_542, 1_807_228_784]
    );
    // The two distinct vehicles cannot both contain the same rider.
    assert!(matches!(
        encode([-1, 0], vec![chicken, nautilus]),
        Err(Error::Entry {
            index: 1,
            reason: "duplicate UUID"
        })
    ));
}

fn normalized(mut fields: Compound) -> Compound {
    if let Some(Tag::List(_, children)) = fields.remove("Passengers") {
        let children = children
            .into_iter()
            .map(|child| {
                let Tag::Compound(fields) = child else {
                    panic!("passenger")
                };
                Tag::Compound(normalize(fields))
            })
            .collect();
        fields.insert("Passengers".into(), Tag::List(TagType::Compound, children));
    }
    normalize(fields)
}

fn compare_tree(entity: Entity<'static>, saved: &Compound) {
    let mut expected = saved.clone();
    if let Some(rider) = passenger(saved) {
        // Keep the rider's reference UUID. The newly created mount receives
        // its own deterministic identity and a private egg timer if needed.
        let rider_uuid = uuid(rider);
        assert_ne!(entity.uuid, rider_uuid);
        assert_eq!(
            entity.uuid,
            crate::save::entities::riders::vehicle_uuid(rider_uuid, entity.id)
        );
        expected.insert("UUID".into(), Tag::IntArray(entity.uuid.into()));
        if entity.id == "minecraft:chicken" {
            let timer = saved["EggLayTime"].as_int().unwrap();
            assert!((6000..12000).contains(&timer));
            expected.insert(
                "EggLayTime".into(),
                crate::save::creatures::timer(entity.uuid),
            );
        }
    }
    let document = encode([-1, 0], vec![entity]).unwrap().unwrap();
    let root = document.root["Entities"].as_list().unwrap();
    assert_eq!(root.len(), 1);
    assert_eq!(
        normalized(root[0].as_compound().unwrap().clone()),
        normalized(expected)
    );
}

fn village_rider(
    source: &Compound,
    rules: &VillageRules,
    row: &Compound,
    biome: &str,
    region: &mut Xoroshiro,
) -> Entity<'static> {
    let input = passenger(row["placed"].as_compound().unwrap()).unwrap();
    let mut source = source.clone();
    source.remove("UUID");
    // The template engine verifies the transform independently.
    for field in ["Pos", "Rotation"] {
        source.insert(field.into(), input[field].clone());
    }
    let resident = rules.resident(source, true, biome, region).unwrap();
    Entity::village(&resident, uuid(input)).unwrap()
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_RIDERS from RiderVectors.java"]
fn stock_rider_trees() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let rules = RiderRules::load(&data).unwrap();
    let normal = VillageRules::load(&data).unwrap();
    let hard = VillageRules::load(&data)
        .unwrap()
        .with_difficulty(Difficulty::Hard);
    let blocks = BlockRegistry::load(&data).unwrap();
    let id = "minecraft:village/snowy/zombie/villagers/unemployed";
    let template = Template::load(&data, &blocks, id).unwrap();
    let source = &template.entities()[0].nbt;
    let mut counts = [0; 4];
    for row in fixture()["rows"].as_list().unwrap() {
        let row = row.as_compound().unwrap();
        let seed = row["seed"].as_long().unwrap();
        let biome = row["biome"].as_str().unwrap();
        let mut region = Xoroshiro::new(seed);
        let saved = row["saved"].as_compound().unwrap();
        let (difficulty, village) = if row["hard"] == Tag::Byte(1) {
            (Difficulty::Hard, &hard)
        } else {
            (Difficulty::Normal, &normal)
        };
        let entity = if row["source"].as_str() == Some(id) {
            counts[0] += 1;
            village_rider(source, village, row, biome, &mut region)
        } else {
            let profile = rules.drowned(&mut region, difficulty, biome).unwrap();
            let private = DrownedAttributes::draw_at(&mut LegacyRandom::new(!seed), difficulty);
            let rider = passenger(saved).unwrap_or(saved);
            match saved["id"].as_str().unwrap() {
                "minecraft:drowned" => counts[1] += 1,
                "minecraft:chicken" => counts[2] += 1,
                "minecraft:zombie_nautilus" => counts[3] += 1,
                other => panic!("unexpected mount {other}"),
            }
            Entity::drowned_with([-4, 26, 11], uuid(rider), profile, private).unwrap()
        };
        assert_eq!(
            Tag::Long(region.next_long()),
            row["after"],
            "{seed} {biome}"
        );
        compare_tree(entity, saved);
    }
    assert_eq!(counts, [144, 64, 36, 128]);
}

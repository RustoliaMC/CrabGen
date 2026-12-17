use super::*;
use crabgen_data::DataPack;
use serde_json::json;
use std::{fs, path::Path};

#[test]
fn retained_targets_obey_flags_height_and_event_order() {
    let blocks = BlockRegistry::from_report(&json!({
        "minecraft:stone": {"states":[{"id":0,"default":true}]},
        "minecraft:red_mushroom": {"states":[{"id":1,"default":true}]},
        "minecraft:magma_block": {"states":[{"id":2,"default":true}]},
        "minecraft:brown_mushroom": {"states":[{"id":3,"default":true}]},
        "minecraft:soul_sand": {"states":[{"id":4,"default":true}]}
    }))
    .unwrap();
    let rules = Rules::load(&blocks).unwrap();
    let p = [-1, 15, 32];
    let above = [-1, 16, 32];
    let events = [2, 1, 2, 0, 3, 4]
        .into_iter()
        .filter_map(|state| rules.target(p, StateId::new(state), 2))
        .collect::<Vec<_>>();
    assert_eq!(events, [above, p, above, p, above]);
    let mushroom = StateId::new(1);
    let magma = StateId::new(2);
    for flags in [0, 1, 2, 3, 4, 32, 64, 255 & !16] {
        assert_eq!(rules.target(p, mushroom, flags), Some(p));
        assert_eq!(rules.target(p, magma, flags), Some(above));
        assert_eq!(rules.target(p, mushroom, flags | 16), None);
        assert_eq!(rules.target(p, magma, flags | 16), None);
    }
    let top = [0, 319, 0];
    assert_eq!(rules.target(top, mushroom, 2), Some(top));
    assert_eq!(rules.target(top, magma, 2), None);
    assert_eq!(rules.target([0, -64, 0], magma, 2), Some([0, -63, 0]));
    for y in [i32::MIN, -65, 320, i32::MAX] {
        assert_eq!(rules.target([0, y, 0], magma, 2), None);
        assert_eq!(rules.target([0, y, 0], mushroom, 2), None);
    }
}

#[test]
#[ignore = "requires verified 26.4 reports and CRABGEN_POSTPROCESS_VECTORS"]
fn stock_targets() {
    let pack =
        DataPack::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/runs/data-dev/26.4"))
            .unwrap();
    let blocks = BlockRegistry::load(&pack).unwrap();
    let rules = Rules::load(&blocks).unwrap();
    let input = fs::read_to_string(std::env::var("CRABGEN_POSTPROCESS_VECTORS").unwrap()).unwrap();
    let mut lines = input.lines();
    let count = blocks.state_count();
    assert_eq!(
        lines.next().unwrap(),
        format!("{UPDATE_KNOWN_SHAPE} {count}")
    );
    for id in 0..count {
        let state = StateId::new(u16::try_from(id).unwrap());
        let row = lines.next().unwrap();
        let (number, expected) = row.split_once(' ').unwrap();
        assert_eq!(number, id.to_string());
        for p @ [x, y, z] in [[0, -64, 0], [-31, 15, 16], [512, 319, -33]] {
            let retained = match expected {
                "self" => Some(p),
                "above" if y < 319 => Some([x, y + 1, z]),
                "above" | "none" => None,
                _ => panic!("unexpected row {row}"),
            };
            assert_eq!(rules.target(p, state, 2), retained, "{row} at {p:?}");
            assert_eq!(rules.target(p, state, 18), None);
        }
    }
    assert_eq!(lines.next(), None);
}

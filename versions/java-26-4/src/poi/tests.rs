use super::*;
use std::{fs, path::PathBuf};

const AIR: StateId = StateId::new(0);

fn rules() -> Rules {
    Rules {
        states: Box::new([
            None,
            Some(Kind::BeeNest),
            Some(Kind::Home),
            Some(Kind::Meeting),
        ]),
    }
}

#[test]
fn fresh_empty_slot_is_absent_and_unknown_states_are_rejected() {
    let rules = rules();
    let mut blocks = vec![AIR; VOLUME];
    assert_eq!(rules.record([0, 0], &blocks).unwrap(), None);
    blocks[VOLUME - 1] = StateId::new(4);
    assert!(matches!(
        rules.record([0, 0], &blocks),
        Err(Error::State(_))
    ));
    assert!(matches!(
        rules.record([0, 0], &blocks[1..]),
        Err(Error::Volume(_))
    ));
    assert!(matches!(
        rules.record([i32::MIN, 0], &blocks),
        Err(Error::Chunk(_))
    ));
}

#[test]
fn absolute_positions_and_ticket_defaults() {
    let rules = rules();
    let mut blocks = vec![AIR; VOLUME];
    blocks[0] = StateId::new(1);
    blocks[64 * 256 + 7 * 16 + 10] = StateId::new(2);
    blocks[VOLUME - 1] = StateId::new(3);
    let doc = rules.record([-1, -3], &blocks).unwrap().unwrap();
    let sections = doc.root["Sections"].as_compound().unwrap();
    assert_eq!(sections.len(), 3);
    for (key, pos, tickets) in [
        ("-4", [-16, -64, -48], None),
        ("0", [-6, 0, -41], Some(1)),
        ("19", [-1, 319, -33], Some(32)),
    ] {
        let section = sections[key].as_compound().unwrap();
        assert_eq!(section["Valid"], Tag::Byte(1));
        let records = section["Records"].as_list().unwrap();
        assert_eq!(records.len(), 1);
        let record = records[0].as_compound().unwrap();
        assert_eq!(record["pos"], Tag::IntArray(pos.to_vec()));
        assert_eq!(record.get("free_tickets"), tickets.map(Tag::Int).as_ref());
    }
    let bytes = crabgen_nbt::encode(&doc, crabgen_nbt::Limits::default()).unwrap();
    assert_eq!(
        crabgen_nbt::decode(&bytes, crabgen_nbt::Limits::default()).unwrap(),
        doc
    );
}

#[test]
fn zero_key_precedes_the_value_stream_after_resizing() {
    let rules = rules();
    let mut blocks = vec![AIR; VOLUME];
    blocks[..4096].fill(StateId::new(2));
    let doc = rules.record([0, 0], &blocks).unwrap().unwrap();
    let section = doc.root["Sections"].as_compound().unwrap()["-4"]
        .as_compound()
        .unwrap();
    let records = section["Records"].as_list().unwrap();
    assert_eq!(records.len(), 4096);
    let points = records
        .iter()
        .map(|p| {
            let Tag::IntArray(pos) = &p.as_compound().unwrap()["pos"] else {
                panic!("position type");
            };
            pos.as_slice()
        })
        .collect::<Vec<_>>();
    assert_eq!(points[0], &[0, -64, 0]);
    assert_eq!(points.iter().collect::<BTreeSet<_>>().len(), 4096);
}

#[test]
#[ignore = "requires local reports and CRABGEN_POI_VECTORS from PoiVectors.java"]
fn stock_states_and_order() {
    let root = PathBuf::from(std::env::var_os("CRABGEN_POI_VECTORS").unwrap());
    let data = DataPack::open(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test/runs/data-dev/26.4"),
    )
    .unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let rules = Rules::load(&data, &registry).unwrap();
    let text = fs::read_to_string(root.join("poi.txt")).unwrap();
    let mut lines = text.lines();
    assert_eq!(rules.states.len(), 37840);
    assert_eq!(rules.states.iter().flatten().count(), 496);
    for (id, kind) in rules.states.iter().enumerate() {
        let value = kind.map_or_else(
            || "-".to_owned(),
            |k| format!("{} {}", k.name(), k.tickets()),
        );
        assert_eq!(lines.next().unwrap(), format!("{id} {value}"));
    }
    let air = registry.default_state("air").unwrap();
    let mut blocks = vec![air; VOLUME];
    assert_eq!(lines.clone().count(), 12024);
    for line in lines {
        let mut parts = line.split_whitespace();
        let [x, y, z] = std::array::from_fn(|_| parts.next().unwrap().parse::<i32>().unwrap());
        assert_eq!([x.div_euclid(16), z.div_euclid(16)], [-17, 32]);
        let index = usize::try_from((x & 15) + 16 * (z & 15) + 256 * (y + 64)).unwrap();
        let id = StateId::new(parts.next().unwrap().parse().unwrap());
        assert_eq!(std::mem::replace(&mut blocks[index], id), air);
        assert_eq!(parts.next(), None);
    }
    let parsed = rules.record([-17, 32], &blocks).unwrap().unwrap();
    let bytes = fs::read(root.join("poi.nbt")).unwrap();
    let reference = crabgen_nbt::decode(&bytes, crabgen_nbt::Limits::default()).unwrap();
    let sections = parsed.root["Sections"].as_compound().unwrap();
    let expected = reference.root["Sections"].as_compound().unwrap();
    assert_eq!(sections.len(), 24);
    for (y, entry) in sections {
        let list = entry.as_compound().unwrap()["Records"].as_list().unwrap();
        let stock = expected[y].as_compound().unwrap()["Records"]
            .as_list()
            .unwrap();
        assert_eq!(list.len(), stock.len());
        for (at, (left, right)) in list.iter().zip(stock).enumerate() {
            assert_eq!(left, right, "section {y} record {at}");
        }
    }
    assert_eq!(parsed, reference);
}

#[test]
fn short_dimension_top_and_floor_positions() {
    let rules = rules();
    let mut cells = vec![AIR; 65_536];
    cells[0] = StateId::new(1);
    cells[65_535] = StateId::new(2);
    let doc = rules.record_256([-1, 1], &cells).unwrap().unwrap();
    let sections = doc.root["Sections"].as_compound().unwrap();
    for (sy, at) in [("0", [-16, 0, 16]), ("15", [-1, 255, 31])] {
        let entries = sections[sy].as_compound().unwrap()["Records"]
            .as_list()
            .unwrap();
        assert_eq!(
            entries[0].as_compound().unwrap()["pos"],
            Tag::IntArray(at.to_vec())
        );
    }
    assert!(rules.record_256([0, 0], &cells[1..]).is_err());
}

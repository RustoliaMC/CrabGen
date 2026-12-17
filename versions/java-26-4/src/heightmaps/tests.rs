use super::*;

const AIR: StateId = StateId::new(0);
const SOLID: StateId = StateId::new(1);
const WATER: StateId = StateId::new(2);
const FLOWER: StateId = StateId::new(3);
const LEAVES: StateId = StateId::new(4);
const WET_LEAVES: StateId = StateId::new(5);

fn rules() -> Rules {
    Rules {
        entries: Box::new([
            Predicates::dry(false, false, false),
            Predicates::dry(true, true, true),
            Predicates::dry(true, false, false).with_fluid(),
            Predicates::dry(true, false, false),
            Predicates::dry(true, true, false),
            Predicates::dry(true, true, false).with_fluid(),
        ]),
    }
}

#[test]
fn empty_floor_top_and_local_coordinates() {
    let mut states = vec![AIR; VOLUME];
    states[0] = SOLID;
    states[VOLUME - 1] = SOLID;
    let maps = rules().compute(&states).unwrap();
    for kind in Kind::ALL {
        let map = maps.get(kind);
        assert_eq!(map.first_available(0, 0), Some(-63));
        assert_eq!(map.first_available(1, 0), Some(-64));
        assert_eq!(map.first_available(15, 15), Some(320));
        assert_eq!(map.first_available(16, 0), None);
        assert_eq!(map.first_available(0, 16), None);
        assert_eq!(map.packed()[0], 1);
        assert_eq!(map.packed()[36], 384 << 27);
    }
}

#[test]
fn motion_includes_fluid_even_inside_leaves() {
    let mut states = vec![AIR; VOLUME];
    let column = 4 + 16 * 7;
    states[column] = SOLID;
    states[column + COLUMNS] = WATER;
    states[column + 2 * COLUMNS] = FLOWER;
    states[column + 1] = WATER;
    states[column + 1 + COLUMNS] = LEAVES;
    states[column + 2 + COLUMNS] = WET_LEAVES;
    let maps = rules().compute(&states).unwrap();
    let heights = |x| Kind::ALL.map(|kind| maps.get(kind).first_available(x, 7).unwrap());
    assert_eq!(heights(4), [-61, -63, -62, -62]);
    assert_eq!(heights(5), [-62, -62, -62, -63]);
    assert_eq!(heights(6), [-62; 4]);
    assert_eq!(heights(7), [-64; 4]);
}

#[test]
fn rows_pack_without_crossing_longs() {
    let map = Heightmap {
        relative: std::array::from_fn(|i| u16::try_from(i + 1).unwrap()),
    };
    let mut words = map.packed();
    assert_eq!(words.len(), 37);
    assert_eq!(words[0] >> 54, 7);
    assert_eq!(words[1] & 511, 8);
    assert_eq!(words[36] >> 27, 256);
    assert_eq!(Heightmap::decode(&words).unwrap(), map);
    words[0] |= i64::MIN;
    words[36] |= 511 << 36;
    assert_eq!(Heightmap::decode(&words).unwrap(), map);
}

#[test]
fn rejects_invalid_data_including_hidden_cells() {
    assert!(matches!(
        Heightmap::decode(&[0; 36]),
        Err(Error::WordCount(36))
    ));
    assert!(matches!(
        Heightmap::decode(&[0; 38]),
        Err(Error::WordCount(38))
    ));
    let mut words = [0; 37];
    words[1] = 385 << 9;
    assert!(matches!(
        Heightmap::decode(&words),
        Err(Error::Height {
            column: 8,
            height: 385
        })
    ));
    let rules = rules();
    assert!(matches!(rules.compute(&[]), Err(Error::Volume(0))));
    let mut states = vec![SOLID; VOLUME];
    states[0] = StateId::new(6);
    assert!(matches!(
        rules.compute(&states),
        Err(Error::UnknownState(_))
    ));
}

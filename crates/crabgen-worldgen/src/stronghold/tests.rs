use super::*;
use crabgen_nbt::Tag;

#[test]
fn empty_and_single_match_relocation_keep_the_stream_position() {
    let mut random = LegacyRandom::new(0);
    let original = [-16, -1];
    let mut visited = 0;
    let result = rings::relocate(original, &mut random, |pos| {
        visited += 1;
        assert_eq!(pos[1], 0);
        false
    })
    .unwrap();
    assert_eq!(result, original);
    assert_eq!(visited, 57 * 57);
    let corner = [-16 * 16 + 8 - 112, 0, -16 + 8 + 112];
    let result = rings::relocate(original, &mut random, |pos| pos == corner).unwrap();
    assert_eq!(result, [-23, 6]);
    assert_eq!(random.next_long(), LegacyRandom::new(0).next_long());
}

#[test]
fn missing_portal_retries_with_the_next_seed() {
    let pos = [803, 971];
    let mut stream = Random::new(LegacyRandom::new(0));
    stream.set_large_feature_seed(12345, pos[0], pos[1]);
    assert_eq!(
        geometry::Direction::draw(&mut stream).unwrap(),
        geometry::Direction::South
    );
    let accepted = Generated::generate(12345, pos, -64, 63).unwrap();
    assert_eq!(
        accepted.children()[0]["O"],
        Tag::Int(geometry::Direction::East.id())
    );
    assert_eq!(accepted, Generated::generate(12346, pos, -64, 63).unwrap());
}

#[test]
fn library_retries_a_short_box_when_its_upper_floor_collides() {
    use geometry::{Direction, Door, Kind, Piece};
    let door = Door {
        at: [0, 20, 0],
        facing: Direction::West,
        depth: 5,
    };
    let tall = door.fit(Kind::Library, &[]).unwrap();
    assert_eq!(tall.min, [-14, 19, -4]);
    assert_eq!(tall.max, [0, 29, 9]);
    let mut random = Random::new(LegacyRandom::new(0));
    let obstruction = Bounds {
        min: [-5, 25, 0],
        max: [-1, 26, 2],
    };
    let room = Piece::new(Kind::Straight, door, obstruction, &mut random).unwrap();
    let short = door.fit(Kind::Library, &[room]).unwrap();
    assert_eq!(short.max, [0, 24, 9]);
}

#[test]
fn validate_inputs_before_coordinate_arithmetic() {
    assert!(origins(1, 32, 3, 900).is_err());
    assert!(Generated::generate(1, [i32::MIN, 0], -64, 63).is_err());
    assert!(Generated::generate(1, [0, 0], i32::MAX, 63).is_err());
}

#[test]
fn each_origin_can_be_replayed_in_any_order() {
    let table = origins(12345, 32, 3, 128).unwrap();
    for origin in table.iter().rev() {
        let pos = origin.relocate(|_| true).unwrap();
        assert!(origin.near(pos));
        assert!(origin.near(origin.flat().unwrap()));
        assert_eq!(origin.relocate(|_| true).unwrap(), pos);
        assert!(!origin.near([i32::MIN, i32::MAX]));
    }
}

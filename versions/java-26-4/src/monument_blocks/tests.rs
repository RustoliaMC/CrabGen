mod replay;

use super::graph::Kind;
use super::*;

#[test]
fn clip_inverts_every_direction_in_negative_chunks() {
    for direction in 0..4 {
        let frame = Frame {
            base: [-45, 39, -61],
            direction,
        };
        for x in -5..63 {
            for z in -5..63 {
                let [wx, _, wz] = frame.world([x, 12, z]);
                let [left, front, right, back] = frame.clip([wx >> 4, wz >> 4]);
                assert!((left..=right).contains(&x));
                assert!((front..=back).contains(&z));
                assert_eq!((right - left, back - front), (15, 15));
            }
        }
    }
}

#[test]
fn plans_fill_all_cells() {
    for seed in -64..=64 {
        let plan = Plan::new(seed, [-1, 4]).unwrap();
        assert_eq!(plan.rooms[0].kind, Kind::Entry);
        assert_eq!(plan.rooms[1].kind, Kind::Core);
        let mut cells = [false; 75];
        for room in &plan.rooms[..plan.rooms.len() - 3] {
            for y in 0..room.size[1] / 4 {
                for z in 0..room.size[2] / 8 {
                    for x in 0..room.size[0] / 8 {
                        let i = room.cell + usize::try_from(x + z * 5 + y * 25).unwrap();
                        assert!(!cells[i]);
                        assert_ne!(plan.doors[i], 0);
                        cells[i] = true;
                    }
                }
            }
        }
        assert_eq!(cells.iter().filter(|&&v| v).count(), 46);
    }
}

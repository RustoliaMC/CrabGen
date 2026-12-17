mod replay;

use super::*;

#[test]
fn clip_checks_both_closed_corners() {
    use super::placement::inside;
    let bounds = Bounds {
        min: [-16, -63, 0],
        max: [-1, 319, 15],
    };
    for corner in [bounds.min, bounds.max] {
        assert!(inside(Some(bounds), corner));
    }
    for outside in [
        [0, 1, 1],
        [-17, 1, 1],
        [-8, -64, 1],
        [-8, 320, 1],
        [-8, 1, -1],
        [-8, 1, 16],
    ] {
        assert!(!inside(Some(bounds), outside));
        assert!(inside(None, outside));
    }
}

#[test]
fn untouched_igloo_progress_preserves_start() {
    use crate::{igloo_blocks::Progress, pieces::Generated};
    let bounds = Bounds {
        min: [-2, 90, 3],
        max: [4, 97, 8],
    };
    let child = Compound::from([
        ("TPY".into(), Tag::Int(90)),
        (
            "BB".into(),
            Tag::IntArray([bounds.min, bounds.max].concat()),
        ),
    ]);
    let start = Generated::new([0, 0], "minecraft:igloo".into(), bounds, vec![child]);
    assert_eq!(Progress::default().apply(&start), start.tag());
}

#[test]
fn unique_mirror_rotation_slots() {
    let mut slots = BTreeSet::new();
    for mirror in [Mirror::None, Mirror::FrontBack, Mirror::LeftRight] {
        for rotation in [
            Rotation::None,
            Rotation::Clockwise90,
            Rotation::Clockwise180,
            Rotation::Counterclockwise90,
        ] {
            slots.insert(variant(Transform {
                mirror,
                rotation,
                ..Transform::default()
            }));
        }
    }
    assert_eq!(slots, BTreeSet::from_iter(0..12));
}

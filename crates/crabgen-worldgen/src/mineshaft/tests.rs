use super::*;
use crabgen_nbt::{Tag, TagType};

#[test]
fn isolated_room_uses_an_empty_end_list() {
    let network = Network::build(0, [876_035, 12_345]).unwrap();
    assert_eq!(network.pieces.len(), 1);
    let offset = network
        .offset(Kind::Normal, |_| {
            panic!("normal shafts never sample surface")
        })
        .unwrap();
    let tags = network.tags(Kind::Normal, offset);
    assert_eq!(tags[0]["Entrances"], Tag::List(TagType::End, Vec::new()));
    assert_eq!(
        tags[0]["BB"],
        Tag::IntArray(vec![14_016_562, -30, 197_522, 14_016_570, -23, 197_529])
    );
}

#[test]
fn normal_and_mesa_share_layout_but_not_vertical_adjustment() {
    let network = Network::build(12_345, [1000, 1027]).unwrap();
    let offset = network.offset(Kind::Normal, |_| unreachable!()).unwrap();
    let normal = shifted(network.bounds, offset);
    assert_eq!(
        normal,
        Bounds {
            min: [15_922, -40, 16_353],
            max: [16_076, -24, 16_524]
        }
    );
    assert_eq!(network.pieces.len(), 97);
    let entrance = &network.tags(Kind::Normal, offset)[0]["Entrances"];
    assert_eq!(
        entrance.as_list().unwrap()[0],
        Tag::IntArray(vec![16_006, -31, 16_434, 16_008, -29, 16_435])
    );
    let center_y = |b: Bounds| b.min[1] + (b.max[1] - b.min[1] + 1) / 2;
    for top in [20, 63, 64, 100] {
        let shift = network
            .offset(Kind::Mesa, |at| {
                assert_eq!(at, [15_999, 16_439]);
                Ok(top)
            })
            .unwrap();
        let center = center_y(shifted(network.bounds, shift));
        assert!((63..=top.max(63)).contains(&center));
    }
}

#[test]
fn child_boxes_are_disjoint_and_depth_is_bounded() {
    for (seed, chunk) in [
        (0, [-1, -1]),
        (i64::MIN, [-1_875_000, 1_874_999]),
        (i64::MAX, [7, -10]),
    ] {
        let network = Network::build(seed, chunk).unwrap();
        for (i, child) in network.pieces.iter().enumerate() {
            assert!((0..=9).contains(&child.depth));
            for prior in &network.pieces[..i] {
                let a = child.bounds;
                let b = prior.bounds;
                assert!((0..3).any(|axis| a.max[axis] < b.min[axis] || b.max[axis] < a.min[axis]));
            }
            if let network::Shape::Corridor {
                rails,
                spiders,
                sections,
                ..
            } = child.shape
            {
                assert!(!(rails && spiders));
                assert!((1..=4).contains(&sections));
            }
        }
    }
}

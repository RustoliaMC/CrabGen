//! Compare every registered state with local stock Java predicates.

use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_java_26_4::heightmaps::{Kind, Rules};

#[test]
#[ignore = "requires the local 26.4 cache with reports and HeightmapVectors output"]
fn matches_all_stock_predicates() {
    let pack = DataPack::open("../../test/runs/data-dev/26.4").unwrap();
    let registry = BlockRegistry::load(&pack).unwrap();
    let rules = Rules::load(&pack, &registry).unwrap();
    let vectors = std::fs::read_to_string("../../test/runs/heightmaps-dev/masks.txt").unwrap();
    assert_eq!(vectors.lines().count(), registry.state_count());
    for (i, row) in vectors.lines().enumerate() {
        let mut parts = row.split_ascii_whitespace();
        let number = parts.next().unwrap().parse::<u16>().unwrap();
        assert_eq!(usize::from(number), i);
        let expected = parts.next().unwrap().parse::<u8>().unwrap();
        let fluid = parts.next().unwrap().parse::<u8>().unwrap();
        assert_eq!(parts.next(), None);
        let id = StateId::new(number);
        let flags = rules.predicates(id).unwrap();
        let mut mask = 0;
        for (bit, kind) in Kind::ALL.into_iter().enumerate() {
            if flags.matches(kind) {
                mask |= 1 << bit;
            }
        }
        assert_eq!(
            (mask, u8::from(flags.has_fluid())),
            (expected, fluid),
            "{id:?}"
        );
    }
}

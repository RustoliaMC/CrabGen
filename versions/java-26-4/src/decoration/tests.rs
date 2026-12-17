//! Compare the scheduling table, neighborhood selections and Java streams.

use super::*;
use crate::biomes::Biomes;
use crabgen_data::DataPack;
use crabgen_worldgen::random::RandomSource;
use std::collections::BTreeSet;

fn example() -> Decoration {
    Decoration {
        masks: BTreeMap::from([
            ("a".to_owned(), 1),
            ("b".to_owned(), 2),
            ("outside".to_owned(), 0),
        ]),
        slots: vec![
            Slot {
                step: 1,
                kind: Kind::Structure,
                index: 0,
                biomes: 0,
                id: "s".to_owned(),
            },
            Slot {
                step: 1,
                kind: Kind::Feature,
                index: 0,
                biomes: 1,
                id: "x".to_owned(),
            },
            Slot {
                step: 1,
                kind: Kind::Feature,
                index: 1,
                biomes: 3,
                id: "y".to_owned(),
            },
        ],
    }
}

#[test]
fn filtering_never_renumbers_or_reseeds() {
    let catalog = example();
    let plan = |names: &[&str], enabled| {
        catalog
            .plan(12_345, [1008, 1008], names.iter().copied(), enabled)
            .unwrap()
            .entries()
            .collect::<Vec<_>>()
    };
    let all = plan(&["a", "b"], true);
    assert_eq!(all, plan(&["b", "a", "b", "outside"], true));
    assert_eq!(all[0].kind, Kind::Structure);
    assert_eq!(all[0].seed, all[1].seed);
    assert_eq!(all[1].seed, -2_013_679_310_908_116_151);
    assert_eq!(all[1].random().next_long(), 3_898_348_250_976_331_006);
    assert_eq!(plan(&["b"], false), all[2..]);
    assert_eq!(plan(&["outside"], false), [] as [Entry<'_>; 0]);
}

#[test]
fn invalid_inputs_fail_before_a_plan_is_returned() {
    let catalog = example();
    assert!(matches!(
        catalog.plan(0, [0, 0], ["missing"], true),
        Err(Error::Biome(_))
    ));
    assert!(matches!(
        catalog.plan(0, [i32::MAX, 0], ["a"], false),
        Err(Error::Chunk(_))
    ));
}

fn reference() -> String {
    std::fs::read_to_string(std::env::var_os("CRABGEN_DECORATION").unwrap()).unwrap()
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_DECORATION from DecorationVectors.java"]
fn stock_decoration() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let catalog = Decoration::overworld(&data).unwrap();
    let transcript = reference();
    let mut lines = transcript.lines();
    let mut counts = [0; 3];
    while let Some(header) = lines.next() {
        let mut fields = header.split_ascii_whitespace();
        assert_eq!(fields.next(), Some("chunk"));
        let seed = fields.next().unwrap().parse().unwrap();
        let chunk = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
        let enabled = fields.next().unwrap().parse().unwrap();
        let expected = fields.next().unwrap().parse::<i64>().unwrap();
        // The all-biomes header is in the Java source's encounter order.
        if counts[0] == 0 {
            assert_eq!(fields.clone().count(), 57);
            for (rank, id) in fields.clone().enumerate() {
                assert_eq!(catalog.masks.get(id), Some(&(1_u64 << rank)), "{id}");
            }
        }
        let plan = catalog.plan(seed, chunk, fields, enabled).unwrap();
        assert_eq!(plan.decoration_seed, expected);
        counts[0] += 1;
        for entry in plan.entries() {
            let kind = match entry.kind {
                Kind::Structure => {
                    counts[1] += 1;
                    "structure"
                }
                Kind::Feature => {
                    counts[2] += 1;
                    "feature"
                }
            };
            let actual = format!(
                "{kind} {} {} {} {} {}",
                entry.step,
                entry.index,
                entry.id,
                entry.seed,
                entry.random().next_long()
            );
            assert_eq!(lines.next().unwrap(), actual, "{header}");
        }
    }
    assert_eq!(counts, [74, 468, 3806]);
}

#[test]
#[ignore = "requires CRABGEN_DATA with reports and CRABGEN_DECORATION from DecorationVectors.java"]
fn stock_neighborhoods() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let transcript = reference();
    let mut checked = 0;
    // The first header contains every possible biome. Remaining enabled
    // headers are the eight center chunks with measured 3x3 palettes.
    for line in transcript
        .lines()
        .filter(|v| v.starts_with("chunk "))
        .skip(1)
    {
        let mut fields = line.split_ascii_whitespace().skip(1);
        let seed = fields.next().unwrap().parse().unwrap();
        let [cx, cz] = std::array::from_fn(|_| fields.next().unwrap().parse::<i32>().unwrap());
        if fields.next() != Some("true") {
            continue;
        }
        let expected: BTreeSet<_> = fields.skip(1).collect();
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let mut sampler = biomes.sampler();
        let mut ids = BTreeSet::new();
        for x in cx - 1..=cx + 1 {
            for z in cz - 1..=cz + 1 {
                for y in -4..20 {
                    ids.extend(sampler.section([x, y, z]).unwrap());
                }
            }
        }
        let found: BTreeSet<_> = ids.into_iter().map(|id| biomes.name(id).unwrap()).collect();
        assert_eq!(found, expected, "{line}");
        checked += 1;
    }
    assert_eq!(checked, 8);
}

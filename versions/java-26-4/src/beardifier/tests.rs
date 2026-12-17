use super::{Adjustment, Beardifier, InvalidBox, Rigid};

struct Case {
    name: &'static str,
    sampler: Beardifier,
    origin: [i32; 3],
    hash: i64,
}

fn cases() -> Vec<Case> {
    let single = |adjustment| Rigid::new([-3, -4, -5], [4, 6, 5], adjustment, 2).unwrap();
    let mut cases = vec![Case {
        name: "empty",
        sampler: Beardifier::default(),
        origin: [0; 3],
        hash: 0,
    }];
    for (name, adjustment, hash) in [
        ("none", Adjustment::None, 0),
        ("bury", Adjustment::Bury, 2_508_941_716_380_908_314),
        (
            "beard_thin",
            Adjustment::BeardThin,
            -1_542_789_596_207_746_112,
        ),
        ("beard_box", Adjustment::BeardBox, 8_157_159_061_652_466_784),
        (
            "encapsulate",
            Adjustment::Encapsulate,
            -1_257_253_417_706_098_770,
        ),
    ] {
        cases.push(Case {
            name,
            sampler: Beardifier::new(vec![single(adjustment)], vec![]),
            origin: [0; 3],
            hash,
        });
    }
    cases.push(Case {
        name: "junction",
        sampler: Beardifier::new(vec![], vec![[0; 3]]),
        origin: [0; 3],
        hash: -197_445_580_386_070_752,
    });
    let clipped = Rigid::new([0; 3], [0; 3], Adjustment::Bury, 26).unwrap();
    cases.push(Case {
        name: "clipped",
        sampler: Beardifier::new(vec![clipped], vec![]),
        origin: [0; 3],
        hash: 6_031_380_655_568_839_139,
    });
    let mut pieces = vec![
        single(Adjustment::BeardThin),
        Rigid::new([1, 2, -6], [4, 9, 5], Adjustment::BeardBox, -2).unwrap(),
        Rigid::new([-6, 1, -4], [-3, 8, 2], Adjustment::Encapsulate, 3).unwrap(),
        Rigid::new([-3, -2, -7], [3, 3, 2], Adjustment::Bury, 1).unwrap(),
    ];
    let mut joints = vec![[0; 3], [-1, -2, 4], [3, 5, 0]];
    cases.push(Case {
        name: "mixed",
        sampler: Beardifier::new(pieces.clone(), joints.clone()),
        origin: [0; 3],
        hash: 411_050_906_589_746_121,
    });
    pieces.reverse();
    joints.reverse();
    cases.push(Case {
        name: "reverse",
        sampler: Beardifier::new(pieces, joints),
        origin: [0; 3],
        hash: -8_631_256_382_376_494_117,
    });
    let origin = [29_990_000, 250, -29_990_000];
    let [x, y, z] = origin;
    let edge = Rigid::new(
        [x - 3, y - 4, z - 5],
        [x + 4, y + 6, z + 5],
        Adjustment::BeardBox,
        -1,
    )
    .unwrap();
    cases.push(Case {
        name: "edge",
        sampler: Beardifier::new(vec![edge], vec![origin]),
        origin,
        hash: 8_058_668_670_458_714_832,
    });
    cases
}

#[test]
fn invalid_bounds_are_rejected() {
    for max in [[-1, 2, 3], [1, -1, 3], [1, 2, -1]] {
        assert_eq!(
            Rigid::new([0; 3], max, Adjustment::Bury, 1),
            Err(InvalidBox { min: [0; 3], max })
        );
    }
}

#[test]
fn outside_the_kernel_is_zero() {
    let empty = Beardifier::default();
    assert!(empty.is_empty());
    assert_eq!(empty.sample([i32::MIN; 3]).to_bits(), 0);
    let joint = Beardifier::new(vec![], vec![[0; 3]]);
    assert!(!joint.is_empty());
    for axis in 0..3 {
        let mut at = [0; 3];
        for offset in [-12, 11] {
            at[axis] = offset;
            assert_ne!(joint.sample(at).to_bits(), 0);
        }
        for offset in [-13, 12] {
            at[axis] = offset;
            assert_eq!(joint.sample(at).to_bits(), 0);
        }
    }
}

fn columns([x, y, z]: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    (x - 24..x + 24).flat_map(move |bx| (z - 24..z + 24).map(move |bz| [bx, y - 32, bz]))
}

#[test]
fn synthetic_volume_fingerprints_match_java() {
    for case in cases() {
        let mut hash = 0_i64;
        for [x, start, z] in columns(case.origin) {
            for y in start..start + 64 {
                let bits = case.sampler.sample([x, y, z]).to_bits();
                hash = hash
                    .wrapping_mul(31)
                    .wrapping_add(i64::from(bits.cast_signed()));
            }
        }
        assert_eq!(hash, case.hash, "{}", case.name);
    }
}

#[test]
#[ignore = "requires the stock probe output from docs/project/beardifier.md"]
fn every_sample_matches_java() {
    let reference = std::fs::read_to_string(std::env::var_os("CRABGEN_BEARD").unwrap()).unwrap();
    let mut lines = reference.lines();
    for case in cases() {
        assert_eq!(lines.next(), Some(case.name));
        for [x, start, z] in columns(case.origin) {
            let column = lines.next().unwrap();
            assert_eq!(column.len(), 64 * 8);
            for (i, y) in (start..start + 64).enumerate() {
                let bits = u32::from_str_radix(&column[i * 8..i * 8 + 8], 16).unwrap();
                let at = [x, y, z];
                assert_eq!(
                    case.sampler.sample(at).to_bits(),
                    bits,
                    "{} {at:?}",
                    case.name
                );
            }
        }
    }
    assert_eq!(lines.next(), None);
}

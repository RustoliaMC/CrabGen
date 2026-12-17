use super::*;
use serde_json::json;

fn weighted_attempts(seed: i64, chunk: [i32; 2], stop: Option<char>) -> String {
    let choices = Choices::new(vec![(3, '0'), (1, '1'), (5, '2'), (2, '3'), (7, '4')]).unwrap();
    let mut trace = String::new();
    let selected = choices
        .select(seed, chunk, |&id| {
            trace.push(id);
            Ok(stop.filter(|&target| target == id))
        })
        .unwrap();
    assert_eq!(selected, stop);
    trace
}

#[test]
fn weighted_retry_order_matches_java_and_stops_on_success() {
    for (seed, chunk, trace) in [
        (12345, [0, 0], "42130"),
        (12345, [-1, -17], "12430"),
        (0, [1008, 1023], "42103"),
        (0, [35147, -8192], "14023"),
    ] {
        assert_eq!(weighted_attempts(seed, chunk, None), trace);
    }
    assert_eq!(weighted_attempts(12345, [-1, -17], Some('4')), "124");
}

#[test]
fn choice_validation_rejects_empty_zero_negative_and_overflow() {
    assert!(Choices::<()>::new(Vec::new()).is_err());
    for weight in [0, -1, i32::MAX] {
        assert!(Choices::new(vec![(weight, ()), (1, ())]).is_err());
    }
    let single = Choices::new(vec![(i32::MAX, 42)]).unwrap();
    assert_eq!(
        single.select(1, [0, 0], |&x| Ok(Some(x))).unwrap(),
        Some(42)
    );
}

#[test]
fn failure_to_evaluate_a_candidate_aborts_the_query() {
    let choices = Choices::new(vec![(1, ()), (2, ())]).unwrap();
    let mut attempts = 0;
    let result: Result<Option<()>, _> = choices.select(1, [0, 0], |()| {
        attempts += 1;
        Err(Error::Field("test"))
    });
    assert!(matches!(result, Err(Error::Field("test"))));
    assert_eq!(attempts, 1);
}

#[test]
fn shipwrecks_require_a_beach_setting_and_unknown_types_fail() {
    let wreck = |flag| json!({"type":"minecraft:shipwreck", "is_beached":flag});
    assert_eq!(Rule::load(&wreck(true)).unwrap(), Rule::Surface);
    assert_eq!(Rule::load(&wreck(false)).unwrap(), Rule::OceanFloor);
    assert!(Rule::load(&json!({"type":"minecraft:shipwreck"})).is_err());
    assert!(Rule::load(&json!({"type":"minecraft:mineshaft"})).is_err());
}

#[test]
fn temples_check_full_dimensions_across_chunk_edges() {
    for (width, depth) in [(12, 15), (21, 21)] {
        let corners = [
            [-16, -32],
            [-16, -32 + depth],
            [-16 + width, -32],
            [-16 + width, -32 + depth],
        ];
        let mut queried = Vec::new();
        assert!(
            high_enough([-1, -2], width, depth, |at| {
                queried.push(at);
                Ok(63)
            })
            .unwrap()
        );
        assert_eq!(queried, corners);
        for low in corners {
            assert!(
                !high_enough([-1, -2], width, depth, |at| Ok(if at == low {
                    62
                } else {
                    100
                }))
                .unwrap()
            );
        }
    }
}

#[test]
fn first_occupied_heights_distinguish_fluids_from_solid() {
    for fluid in [Substance::Lava, Substance::Water] {
        let heights = classify_column(|y| {
            Ok(match y {
                62 => fluid,
                -7 => Substance::Solid,
                _ => Substance::Air,
            })
        })
        .unwrap();
        assert_eq!(
            heights,
            Heights {
                surface: 62,
                floor: -7
            }
        );
    }
    for (block, surface, floor) in [
        (Substance::Air, -65, -65),
        (Substance::Water, 319, -65),
        (Substance::Solid, 319, 319),
    ] {
        assert_eq!(
            classify_column(|_| Ok(block)).unwrap(),
            Heights { surface, floor }
        );
    }
}

// The stock probe emits every placement candidate, including sets beyond the
// scope of this first implementation. Reconstruct absence on the whole square,
// so an unexpected success where vanilla had no candidate cannot go unnoticed.
#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_STARTS from StartVectors.java --coverage"]
fn stock_starts() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let input = std::fs::read_to_string(std::env::var_os("CRABGEN_STARTS").unwrap()).unwrap();
    let mut traces = 0;
    for line in input.lines().filter(|line| line.starts_with("order ")) {
        let fields: Vec<_> = line.split_whitespace().collect();
        let seed = fields[1].parse().unwrap();
        let chunk = [fields[2], fields[3]].map(|v| v.parse().unwrap());
        assert_eq!(weighted_attempts(seed, chunk, None), fields[4]);
        traces += 1;
    }
    assert_eq!(traces, 8);
    for (seed, min, candidates, winners, extra) in [(12345, 1000, 63, 17, 14), (0, -24, 38, 3, 0)] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let starts = Starts::overworld(&data, seed, &biomes, &placements).unwrap();
        assert!(matches!(
            starts.in_chunk([i32::MAX, i32::MIN]),
            Err(Error::Bounds(_))
        ));
        let (tested, accepted, sampled) = replay(&starts, min, &input);
        assert_eq!(
            (tested, accepted, sampled),
            (candidates, winners, 48 * 48 + extra)
        );
    }
}

fn replay(starts: &Starts<'_>, min: i32, input: &str) -> (usize, usize, usize) {
    use std::collections::BTreeMap;

    let mut chunks = BTreeMap::<_, Vec<Start>>::new();
    for z in min..min + 48 {
        for x in min..min + 48 {
            chunks.insert([x, z], Vec::new());
        }
    }
    let mut candidates = BTreeSet::new();
    let seed = starts.seed.to_string();
    for line in input.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields[0] != seed || !SUPPORTED_SETS.contains(&fields[3]) {
            continue;
        }
        let at = |i: usize| fields[i].parse::<i32>().unwrap();
        let chunk = [at(1), at(2)];
        let set = fields[3];
        assert!(candidates.insert((chunk, set)), "duplicate {line}");
        let expected = chunks.entry(chunk).or_default();
        let center = chunk.map(|v| 16 * v + 8);
        let heights = Heights {
            surface: at(6),
            floor: at(7),
        };
        assert_eq!(starts.heights(center).unwrap(), heights, "{line}");
        if fields[4] != "-" {
            expected.push(Start {
                set: set.to_owned(),
                structure: fields[4].to_owned(),
                position: [at(8), at(9), at(10)],
            });
        }
    }
    let mut accepted = 0;
    for (&chunk, expected) in &mut chunks {
        for set in &starts.sets {
            let allowed = set.placement.accepts(starts.seed, chunk).unwrap();
            assert_eq!(
                allowed,
                candidates.contains(&(chunk, set.placement.id())),
                "{chunk:?}"
            );
        }
        expected.sort_by(|a, b| a.set.cmp(&b.set));
        let actual = starts.in_chunk(chunk).unwrap();
        assert_eq!(&actual, expected, "seed {seed} chunk {chunk:?}");
        accepted += actual.len();
    }
    (candidates.len(), accepted, chunks.len())
}

#[test]
fn monuments_require_every_quart_even_at_the_far_edge() {
    let mut visited = vec![];
    assert!(!monument_surroundings([-1, 0], |p| {
        visited.push(p);
        p != [20, 92, 36]
    }));
    assert_eq!(visited.len(), 15 * 16 * 15);
    assert_eq!(visited[0], [-36, 32, -20]);
    assert_eq!(visited[1], [-36, 36, -20]);
    assert_eq!(visited[16], [-32, 32, -20]);
    assert!(monument_surroundings([0, 0], |_| true));
}

use super::*;
use crate::density::Router;
use std::{collections::BTreeSet, fs, path::Path};

#[test]
fn spiral_visits_each_neighbor_once_even_west_of_zero() {
    let origin = Origin { block: [-1, 31] };
    assert_eq!(origin.chunk(), [-1, 1]);
    let positions = origin.candidates().collect::<Vec<_>>();
    assert_eq!(
        &positions[..9],
        &[
            [-1, 1],
            [0, 1],
            [0, 2],
            [-1, 2],
            [-2, 2],
            [-2, 1],
            [-2, 0],
            [-1, 0],
            [0, 0]
        ]
    );
    assert_eq!(positions.len(), 121);
    assert_eq!(positions.iter().collect::<BTreeSet<_>>().len(), 121);
    assert!(
        positions
            .iter()
            .all(|&[x, z]| (-6..=4).contains(&x) && (-4..=6).contains(&z))
    );
    let fallback = origin.first(|_| Ok::<_, ()>(None)).unwrap();
    assert_eq!(
        fallback,
        Spawn {
            block: [-8, 64, 24],
            inspected: 121,
            fallback: true
        }
    );
    let found = origin
        .first(|chunk| Ok::<_, ()>((chunk == [-2, 1]).then_some([-32, 77, 16])))
        .unwrap();
    assert_eq!(
        found,
        Spawn {
            block: [-32, 77, 16],
            inspected: 6,
            fallback: false
        }
    );
    assert_eq!(origin.first(|_| Err("missing")), Err("missing"));
}

#[test]
fn radial_search_keeps_the_first_tie_and_restarts_at_the_best_coarse_point() {
    let mut seen = Vec::new();
    let origin = climate::search(|at| {
        seen.push(at);
        match at {
            [0, 512] => 5,
            [0, 544] => 0,
            _ => 9,
        }
    });
    assert_eq!(origin.block(), [0, 544]);
    assert_eq!(&seen[..3], &[[0, 0], [0, 512], [430, 276]]);
    assert_eq!(climate::search(|_| 0).block(), [0, 0]);
}

#[test]
fn fluids_stop_scanning_before_support_and_partial_faces_are_skipped() {
    let dry = Floor {
        fluid: false,
        full_top: true,
    };
    let part = Floor {
        fluid: false,
        full_top: false,
    };
    let wet = Floor {
        fluid: true,
        full_top: true,
    };
    assert_eq!(support::scan(-64, -64, -64, |_| dry), None);
    assert_eq!(support::scan(62, 62, 57, |_| dry), None);
    assert_eq!(
        support::scan(68, 69, 68, |y| if y == 68 { wet } else { dry }),
        None
    );
    assert_eq!(
        support::scan(68, 69, 68, |y| if y >= 67 { part } else { dry }),
        Some(67)
    );
    assert_eq!(support::scan(319, 320, 319, |_| dry), Some(320));
    assert_eq!(support::scan(320, 320, 320, |_| dry), Some(320));
}

#[test]
#[ignore = "requires the verified data cache and CRABGEN_SPAWN_VECTORS"]
fn stock_origins_and_collision_faces() {
    let pack =
        DataPack::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/runs/data-dev/26.4"))
            .unwrap();
    let blocks = BlockRegistry::load(&pack).unwrap();
    let rules = Rules::load(&pack, &blocks).unwrap();
    let path = std::env::var("CRABGEN_SPAWN_VECTORS").unwrap();
    let text = fs::read_to_string(path).unwrap();
    let mut lines = text.lines();
    for _ in 0..100 {
        let mut row = lines.next().unwrap().split_whitespace();
        let seed = row.next().unwrap().parse().unwrap();
        let values = row.map(|v| v.parse::<i32>().unwrap()).collect::<Vec<_>>();
        let router = Router::overworld(&pack, seed).unwrap();
        let origin = Origin::find(&pack, &router).unwrap();
        let [x, z] = origin.block();
        let [cx, cz] = origin.chunk();
        assert_eq!(values, [x, z, cx, cz], "origin {seed}");
    }
    for (i, floor) in rules.floors.iter().enumerate() {
        let row = lines.next().unwrap();
        assert_eq!(
            row,
            format!("{i} {}", u8::from(floor.full_top)),
            "collision {}",
            blocks
                .state(StateId::new(u16::try_from(i).unwrap()))
                .unwrap()
                .name()
        );
    }
    assert_eq!(lines.next(), None);
    let water = blocks.default_state("water").unwrap();
    let stone = blocks.default_state("stone").unwrap();
    let air = blocks.default_state("air").unwrap();
    let flooded = vec![water; heightmaps::VOLUME];
    let mut land = vec![air; heightmaps::VOLUME];
    land[256 * 128 + 1] = stone;
    land[256 * 128 + 16 * 9] = stone;
    let start = Origin { block: [0, 0] };
    let chosen = rules
        .search(start, |p| {
            Ok::<_, Error>(if p == [0, 0] { &flooded } else { &land })
        })
        .unwrap();
    assert_eq!(
        chosen,
        Spawn {
            block: [16, 65, 9],
            inspected: 2,
            fallback: false
        }
    );
    assert!(matches!(
        rules.search(start, |_| Ok::<_, Error>(&land[..5])),
        Err(Error::Chunk {
            position: [0, 0],
            ..
        })
    ));
}

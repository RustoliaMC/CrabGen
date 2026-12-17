//! Sculk charge replay tests.

use super::*;
use crabgen_data::{DataPack, blocks::BlockRegistry};
use std::{fs, path::Path};

const ORIGIN: Pos = [-16, -37, 511];

#[test]
fn no_support_means_no_draws_and_no_writes() {
    let rules = sample();
    let mut random = Random::new(Xoroshiro::new(12345));
    for fill in [AIR, STONE, WATER, FLOW] {
        let mut world = World::new(|_| fill);
        assert!(!rules.patch(&mut world, ORIGIN, &mut random).unwrap());
        assert_eq!(random.count(), 0);
        assert_eq!(world.events, []);
        assert!(matches!(
            rules.patch(&mut world, [i32::MIN, 0, 0], &mut random),
            Err(Error::Origin(_))
        ));
    }
}

fn input(blocks: &BlockRegistry, rules: &Multiface, name: &str, [x, y, z]: Pos) -> StateId {
    let [x, y, z] = [x - ORIGIN[0], y - ORIGIN[1], z - ORIGIN[2]];
    let id = match name {
        "solid" => "deepslate",
        "vein" if [x, y, z] == [0; 3] => return rules.vein.variants[1],
        "floor" | "vein" => {
            if y < 0 {
                "stone"
            } else {
                "air"
            }
        }
        "wet" => {
            if y < 0 {
                "deepslate"
            } else {
                "water"
            }
        }
        "wall" => {
            if x > 0 {
                "tuff"
            } else {
                "cave_air"
            }
        }
        "ore" => {
            if y < 0 {
                "iron_ore"
            } else {
                "air"
            }
        }
        "sculk" => {
            if y > 0 {
                "air"
            } else {
                "sculk"
            }
        }
        "rough" => {
            if y < 0 || (x * x + 3 * z * z + y * y + 3 * y) % 7 == 1 {
                "stone"
            } else {
                "air"
            }
        }
        "edges" if y < 0 && x + z < 3 => "stone",
        "edges" if y == 1 && x > 0 => "andesite",
        "edges" | "void" => "air",
        _ => panic!("unknown fixture {name}"),
    };
    blocks.default_state(id).unwrap()
}

#[test]
#[ignore = "requires verified reports and CRABGEN_SCULK_VECTORS"]
fn stock_patches() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let terrain = crate::terrain::Terrain::overworld(&data, 12345).unwrap();
    let blocks = terrain.blocks();
    let rules = Multiface::load(&data, blocks).unwrap();
    let trace = fs::read_to_string(Path::new(
        &std::env::var_os("CRABGEN_SCULK_VECTORS").unwrap(),
    ))
    .unwrap();
    let mut lines = trace.lines();
    for (index, state) in rules.states.iter().enumerate() {
        if state.full_collision {
            assert_eq!(lines.next().unwrap(), format!("full {index}"));
        }
    }
    let mut totals = [0; 3];
    while let Some(start) = lines.next() {
        let mut fields = start.split_ascii_whitespace();
        assert_eq!(fields.next(), Some("start"));
        let name = fields.next().unwrap();
        let seed = fields.next().unwrap().parse().unwrap();
        let mut random = Random::new(Xoroshiro::new(seed));
        let mut world = World::new(|at| input(blocks, &rules, name, at));
        let ok = rules.patch(&mut world, ORIGIN, &mut random).unwrap();
        totals[0] += 1;
        for (i, event) in world.events.iter().enumerate() {
            let row = match event {
                Event::Write([x, y, z], id) => {
                    totals[1] += 1;
                    format!("write {x} {y} {z} {}", id.get())
                }
                Event::Mark([x, y, z]) => {
                    totals[2] += 1;
                    format!("mark {x} {y} {z}")
                }
            };
            assert_eq!(row, lines.next().unwrap(), "{start} event {i}");
        }
        let end = format!("end {ok} {} {}", random.count(), random.next_long());
        assert_eq!(end, lines.next().unwrap(), "{start}");
    }
    assert_eq!(totals, [160, 86591, 34310]);
}

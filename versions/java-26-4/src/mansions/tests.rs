use super::*;
use crabgen_nbt::{Limits, decode};
use std::{env, fs};

#[test]
fn room_groups_have_one_owner_and_a_consistent_footprint() {
    use grid::{CARDINAL, DOOR, DOUBLE, HALL, OWNER, ROOM, SHAPE, SINGLE, SQUARE, cells};
    for seed in 0..256 {
        let mut random = Random::new(LegacyRandom::new(seed));
        let floors = Floor::build(&mut random).unwrap();
        for floor in &floors {
            let mut groups = BTreeMap::new();
            for cell in cells().filter(|&cell| floor.plan.get(cell) == ROOM) {
                let label = floor.rooms.get(cell);
                let id = label & 0xffff;
                let group = groups.entry(id).or_insert((0, 0, label & SHAPE));
                assert_eq!(group.2, label & SHAPE);
                group.0 += 1;
                group.1 += i32::from(label & OWNER != 0);
                if label & DOOR != 0 {
                    assert_ne!(label & OWNER, 0);
                    assert!(
                        CARDINAL
                            .iter()
                            .any(|dir| floor.plan.get(dir.step(cell)) == HALL)
                    );
                }
            }
            for (count, owners, shape) in groups.into_values() {
                assert_eq!(owners, 1);
                assert!(matches!(
                    (count, shape),
                    (1, SINGLE) | (2, DOUBLE) | (4, SQUARE)
                ));
            }
        }
    }
}

#[test]
fn upper_floor_stays_above_the_base_and_has_a_single_stair_connection() {
    use grid::{ASCEND, CARPET, STAIR, cells};
    for seed in 0..256 {
        let mut random = Random::new(LegacyRandom::new(seed));
        let [base, middle, upper] = Floor::build(&mut random).unwrap();
        let mut connections = (0, 0, 0);
        for cell in cells() {
            assert_eq!(base.plan.get(cell), middle.plan.get(cell));
            if upper.plan.inside(cell) {
                assert!(base.plan.inside(cell));
            }
            connections.0 += i32::from(middle.rooms.get(cell) & ASCEND != 0);
            connections.1 += i32::from(upper.plan.get(cell) == STAIR);
            connections.2 +=
                i32::from(upper.plan.get(cell) == STAIR && upper.rooms.get(cell) & CARPET != 0);
        }
        assert!(matches!(connections, (0, 0, 0) | (1, 2, 1)));
    }
}

#[test]
fn template_rotation_composes_with_the_mansion_turn() {
    let sizes = BTreeMap::from([("sample".into(), [5, 3, 7])]);
    let mut layout = Layout {
        sizes: &sizes,
        random: Random::new(LegacyRandom::new(0)),
        origin: [-32, 89, -16],
        turn: 3,
        bounds: None,
        children: Vec::new(),
    };
    layout
        .emit("sample", [1, 0, 2], 1, Mirror::FrontBack)
        .unwrap();
    assert_eq!(
        layout.bounds,
        Some(Bounds {
            min: [-34, 89, -17],
            max: [-30, 91, -11]
        })
    );
    assert_eq!(layout.children[0]["Rot"].as_str(), Some("NONE"));
    assert_eq!(layout.children[0]["Mi"].as_str(), Some("FRONT_BACK"));
    assert!(matches!(
        layout.place("missing", [0; 3], 0),
        Err(Error::Missing(_))
    ));
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_MANSIONS from MansionVectors.java"]
fn stock_mansions() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_MANSIONS").unwrap()).unwrap();
    let doc = decode(
        &bytes,
        Limits {
            max_tags: 524_288,
            ..Limits::default()
        },
    )
    .unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let mut counts = (0, 0, 0);
    let mut templates = BTreeSet::new();
    for seed in [12345, 0] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let mansions = Mansions::overworld(&data, &registry, seed, &biomes, &placements).unwrap();
        let low = if seed == 12345 { 1000 } else { -24 };
        let mut grid = BTreeSet::new();
        for x in low..low + 48 {
            for z in low..low + 48 {
                if mansions.placement.accepts(seed, [x, z]).unwrap() {
                    grid.insert([x, z]);
                }
            }
        }
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let chunk = ["x", "z"].map(|key| row[key].as_int().unwrap());
            grid.remove(&chunk);
            assert!(mansions.placement.accepts(seed, chunk).unwrap());
            let start = mansions.in_chunk(chunk).unwrap();
            let Some(expected) = row.get("tag").and_then(Tag::as_compound) else {
                assert!(start.is_none(), "{chunk:?}");
                counts.1 += 1;
                continue;
            };
            let start = start.unwrap_or_else(|| panic!("missing {chunk:?}"));
            assert_eq!(row["winner"].as_str().unwrap(), start.structure());
            let children = expected["Children"].as_list().unwrap();
            for (i, (actual, want)) in start.children().iter().zip(children).enumerate() {
                assert_eq!(actual, want.as_compound().unwrap(), "{chunk:?} #{i}");
                templates.insert(actual["Template"].as_str().unwrap().to_owned());
            }
            assert_eq!(start.children().len(), children.len(), "{chunk:?}");
            assert_eq!(&start.tag(), expected);
            let bounds = start.bounds();
            assert_eq!(
                row["bounds"],
                Tag::IntArray([bounds.min, bounds.max].concat())
            );
            assert_eq!(
                row["point"],
                Tag::IntArray(vec![
                    chunk[0] * 16 + 7,
                    start.children()[0]["TPY"].as_int().unwrap(),
                    chunk[1] * 16 + 7
                ])
            );
            counts.0 += 1;
            counts.2 += children.len();
        }
        assert!(grid.is_empty(), "extra candidates {grid:?}");
    }
    assert_eq!(counts, (24, 32, 13210));
    assert_eq!(templates.len(), 73);
}

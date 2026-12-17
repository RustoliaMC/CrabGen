use super::*;
use crabgen_nbt::{Limits, Tag, decode};
use std::{env, fs};

#[test]
fn empty_and_single_match_relocation_keep_the_stream_position() {
    let mut random = LegacyRandom::new(0);
    let original = [-16, -1];
    let mut visited = 0;
    let result = rings::relocate(original, &mut random, |pos| {
        visited += 1;
        assert_eq!(pos[1], 0);
        false
    })
    .unwrap();
    assert_eq!(result, original);
    assert_eq!(visited, 57 * 57);
    let corner = [-16 * 16 + 8 - 112, 0, -16 + 8 + 112];
    let result = rings::relocate(original, &mut random, |pos| pos == corner).unwrap();
    assert_eq!(result, [-23, 6]);
    assert_eq!(random.next_long(), LegacyRandom::new(0).next_long());
}

#[test]
fn layout_is_deterministic_across_unrelated_queries() {
    let positions = vec![[-1, -2], [100, 200]];
    let query = Strongholds {
        seed: i64::MAX,
        accepted: positions.iter().copied().collect(),
        positions,
    };
    let first = query.in_chunk([-1, -2]).unwrap().unwrap();
    assert!(query.in_chunk([0, 0]).unwrap().is_none());
    assert!(query.in_chunk([100, 200]).unwrap().is_some());
    assert_eq!(query.in_chunk([-1, -2]).unwrap().unwrap(), first);
    let names: Vec<_> = first
        .children()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(&names[..2], &["minecraft:shstart", "minecraft:sh5c"]);
    assert_eq!(
        names.iter().filter(|&&id| id == "minecraft:shpr").count(),
        1
    );
}

#[test]
fn missing_portal_retries_with_the_next_seed() {
    let pos = [803, 971];
    let mut stream = Random::new(LegacyRandom::new(0));
    stream.set_large_feature_seed(12345, pos[0], pos[1]);
    assert_eq!(
        geometry::Direction::draw(&mut stream).unwrap(),
        geometry::Direction::South
    );
    let accepted = layout::generate(12345, pos).unwrap();
    assert_eq!(
        accepted.children()[0]["O"],
        Tag::Int(geometry::Direction::East.id())
    );
    assert_eq!(accepted, layout::generate(12346, pos).unwrap());
}

#[test]
fn library_retries_a_short_box_when_its_upper_floor_collides() {
    use geometry::{Direction, Door, Kind, Piece};
    let door = Door {
        at: [0, 20, 0],
        facing: Direction::West,
        depth: 5,
    };
    let tall = door.fit(Kind::Library, &[]).unwrap();
    assert_eq!(tall.min, [-14, 19, -4]);
    assert_eq!(tall.max, [0, 29, 9]);
    let mut random = Random::new(LegacyRandom::new(0));
    let obstruction = Bounds {
        min: [-5, 25, 0],
        max: [-1, 26, 2],
    };
    let room = Piece::new(Kind::Straight, door, obstruction, &mut random).unwrap();
    let short = door.fit(Kind::Library, &[room]).unwrap();
    assert_eq!(short.max, [0, 24, 9]);
}

fn hashes(start: &Generated) -> Tag {
    let [cx, cz] = start.chunk();
    let mut samples = Vec::new();
    for [dx, dz] in [[0, 0], [-2, 0], [2, 0], [0, -2], [0, 2]] {
        let chunk = [cx + dx, cz + dz];
        let [x0, z0] = chunk.map(|v| v * 16);
        let density = crate::jigsaw::beardifier(chunk, std::slice::from_ref(start)).unwrap();
        let mut hash = 0_i64;
        for x in (x0..x0 + 16).step_by(3) {
            for z in (z0..z0 + 16).step_by(3) {
                for y in (-64..320).step_by(3) {
                    let value = density.sample([x, y, z]).to_bits().cast_signed();
                    hash = hash.wrapping_mul(31).wrapping_add(i64::from(value));
                }
            }
        }
        samples.push(hash);
    }
    Tag::LongArray(samples)
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_STRONGHOLD from StrongholdVectors.java"]
fn stock_strongholds() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_STRONGHOLD").unwrap()).unwrap();
    let doc = decode(
        &bytes,
        Limits {
            max_tags: 524_288,
            ..Limits::default()
        },
    )
    .unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let mut counts = (0, 0);
    for seed in [12345, 0] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let starts = Strongholds::overworld(&data, seed, &biomes, &placements).unwrap();
        let rows: Vec<_> = doc.root["rows"]
            .as_list()
            .unwrap()
            .iter()
            .filter_map(Tag::as_compound)
            .filter(|r| r["seed"].as_long() == Some(seed))
            .collect();
        assert_eq!(rows.len(), 128);
        assert_eq!(starts.positions().len(), rows.len());
        for (i, (&pos, row)) in starts.positions().iter().zip(rows).enumerate() {
            assert_eq!(
                pos,
                ["x", "z"].map(|k| row[k].as_int().unwrap()),
                "{seed} #{i}"
            );
            assert_eq!(
                row["accepted"],
                Tag::Byte(i8::from(starts.accepted.contains(&pos)))
            );
            let Some(expected) = row.get("tag").and_then(Tag::as_compound) else {
                continue;
            };
            let start = starts.in_chunk(pos).unwrap().unwrap();
            let children = expected["Children"].as_list().unwrap();
            for (j, (actual, child)) in start.children().iter().zip(children).enumerate() {
                let want = child.as_compound().unwrap();
                assert_eq!(actual, want, "{seed} {pos:?} child #{j}");
            }
            assert_eq!(start.children().len(), children.len());
            assert_eq!(&start.tag(), expected);
            assert_eq!(
                row["point"],
                Tag::IntArray(vec![pos[0] * 16, 0, pos[1] * 16])
            );
            let area = start.bounds();
            assert_eq!(row["bounds"], Tag::IntArray([area.min, area.max].concat()));
            assert_eq!(row["beard"], hashes(&start));
            counts.0 += 1;
            counts.1 += children.len();
        }
    }
    assert_eq!(counts, (256, 41_889));
}

use super::*;
use crate::pieces;
use crabgen_nbt::{Compound, Limits, Tag, decode};
use std::{env, fs};

#[test]
fn city_owner_bounds_include_quart_halo() {
    assert!(valid([0, -1_874_999]));
    assert!(!valid([1_874_999, 0]));
}

fn array(tag: &Tag) -> &[i32] {
    let Tag::IntArray(data) = tag else {
        panic!("expected array")
    };
    data
}

fn references(start: &Generated, row: &Compound) {
    let (targets, tail) = array(&row["targets"]).as_chunks::<2>();
    assert_eq!(tail, &[] as &[i32]);
    let [x, z] = start.chunk();
    let packed = (i64::from(z) << 32) | i64::from(x.cast_unsigned());
    let sources = std::slice::from_ref(start);
    for &target in targets {
        let tags = pieces::structures(target, sources).unwrap();
        let refs = tags["References"].as_compound().unwrap();
        assert_eq!(refs[ID], Tag::LongArray(vec![packed]));
        let owners = tags["starts"].as_compound().unwrap();
        assert_eq!(owners.contains_key(ID), target == start.chunk());
    }
    let hits = ((x - 8)..=(x + 8))
        .flat_map(|cx| ((z - 8)..=(z + 8)).map(move |cz| [cx, cz]))
        .filter(|&at| !pieces::linked(at, sources, ID).is_empty())
        .collect::<Vec<_>>();
    assert_eq!(hits, targets);
}

fn check(cities: &Cities, worker: &mut Worker<'_>, row: &Compound) -> Option<Generated> {
    let query = array(&row["query"]).try_into().unwrap();
    let owner = cities.candidate(query).unwrap();
    assert_eq!(owner, array(&row["owner"]));
    let (rotation, _) = cities.stream(owner).unwrap();
    assert_eq!(row["rotation"].as_int(), Some(rotation as i32));
    assert_eq!(
        worker.city_heights(owner, rotation).unwrap(),
        array(&row["heights"]),
        "{owner:?}"
    );
    let result = cities.start(worker, owner).unwrap();
    assert_eq!(row.contains_key("start"), result.is_some(), "{owner:?}");
    let (at, rotation, mut random) = result?;
    let start = layout::generate(cities, at, rotation, &mut random).unwrap();
    assert_eq!(Some(random.count()), row["draws"].as_int(), "{owner:?}");
    assert_eq!(Some(random.next_long()), row["next"].as_long(), "{owner:?}");
    let expected = row["start"].as_compound().unwrap();
    let children = expected["Children"].as_list().unwrap();
    assert_eq!(start.children().len(), children.len(), "{owner:?}");
    for (index, (piece, tag)) in start.children().iter().zip(children).enumerate() {
        assert_eq!(Some(piece), tag.as_compound(), "{owner:?} piece {index}");
    }
    assert_eq!(&start.tag(), expected);
    let bounds = start.bounds();
    assert_eq!([bounds.min, bounds.max].concat(), array(&row["bounds"]));
    references(&start, row);
    Some(start)
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_END_CITIES from EndCityVectors"]
fn stock_end_cities() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let buffer = fs::read(env::var_os("CRABGEN_END_CITIES").unwrap()).unwrap();
    let doc = decode(&buffer, Limits::default()).unwrap();
    let rows = doc.root["rows"].as_list().unwrap();
    assert_eq!(rows.len(), 848);
    let mut totals = [0, 0, 0];
    for group in rows.chunks(212) {
        let seed = group[0].as_compound().unwrap()["seed"].as_long().unwrap();
        let source = Terrain::new(&data, seed).unwrap();
        let cities = Cities::new(&data, &source).unwrap();
        let mut worker = source.worker();
        let mut first = true;
        let mut ring = Vec::new();
        for item in group {
            let row = item.as_compound().unwrap();
            assert_eq!(row["seed"].as_long(), Some(seed));
            if let Some(start) = check(&cities, &mut worker, row) {
                totals[0] += 1;
                totals[1] += start.children().len();
                totals[2] += array(&row["targets"]).len() / 2;
                let [x, z] = start.chunk().map(|v| v.div_euclid(20));
                let radius = x.abs().max(z.abs());
                if radius <= 6 {
                    ring.push((radius, x, z, start.chunk()));
                }
                if first {
                    let owner = start.chunk();
                    assert_eq!(cities.locate(&mut worker, owner, 0).unwrap(), Some(owner));
                    assert!(cities.nearby(&mut worker, owner).unwrap().contains(&start));
                    first = false;
                }
            }
        }
        let expected = ring.into_iter().min().map(|entry| entry.3);
        assert_eq!(cities.locate(&mut worker, [0; 2], 6).unwrap(), expected);
    }
    assert_eq!(totals, [81, 3748, 1986]);
}

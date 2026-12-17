//! Position multiplicity and order checks independent of palette layout.

use super::{empty_maps, round_trip};
use crate::save::{
    OVERWORLD,
    terrain::{Error, Input, State, Update, encode_ordered, offsets, ordered_offsets},
};
use crabgen_anvil::{ChunkPos, Region};
use crabgen_nbt::{Tag, TagType};
use std::{collections::BTreeSet, path::Path};

#[test]
fn preserves_duplicate_updates_and_order_across_section_boundaries() {
    let first = Update {
        x: 14,
        y: 61,
        z: 12,
    };
    let updates = [
        first,
        Update { x: 0, y: -1, z: 0 },
        Update { x: 1, y: 48, z: 3 },
        first,
        Update {
            x: 15,
            y: 319,
            z: 15,
        },
        Update { x: 0, y: -64, z: 0 },
    ];
    let ids = vec![0_u8; 98_304];
    let fields = encode_ordered(
        Input {
            position: [1004, 1026],
            blocks: &ids,
            biomes: &ids,
            updates: &updates,
            heightmaps: &empty_maps(),
        },
        |_| Some(State::new("minecraft:air")),
        |_| Some("minecraft:plains"),
    )
    .unwrap();
    let fields = round_trip(fields);
    let groups = fields["PostProcessing"].as_list().unwrap();
    assert_eq!(groups[0], Tag::List(TagType::Short, vec![Tag::Short(0)]));
    assert_eq!(groups[1], Tag::List(TagType::End, vec![]));
    assert_eq!(groups[3], Tag::List(TagType::Short, vec![Tag::Short(0xf0)]));
    assert_eq!(
        groups[7],
        Tag::List(
            TagType::Short,
            vec![Tag::Short(3294), Tag::Short(0x301), Tag::Short(3294)]
        )
    );
    assert_eq!(
        groups[23],
        Tag::List(TagType::Short, vec![Tag::Short(0xfff)])
    );
}

#[test]
fn refuses_invalid_offsets_and_excessive_counts() {
    let origin = Update { x: 0, y: 0, z: 0 };
    for bad in [
        Update { x: 16, ..origin },
        Update { z: 16, ..origin },
        Update { y: -65, ..origin },
        Update { y: 320, ..origin },
    ] {
        assert!(
            matches!(ordered_offsets(crate::profile::Dimension::Overworld, &[origin, bad]), Err(Error::Update { index: 1, update }) if update == bad)
        );
    }
    let count = crabgen_nbt::Limits::default().max_tags + 1;
    assert!(
        matches!(ordered_offsets(crate::profile::Dimension::Overworld, &vec![origin; count]), Err(Error::UpdateCount(n)) if n == count)
    );
}

fn expand(section: usize, packed: i16) -> Update {
    assert!((0..4096).contains(&packed));
    Update {
        x: u8::try_from(packed % 16).unwrap(),
        y: i16::try_from(section).unwrap() * 16 - 64 + packed / 16 % 16,
        z: u8::try_from(packed / 256).unwrap(),
    }
}

fn saved_lists(folder: &Path, pos: ChunkPos, status: &str) -> Vec<Tag> {
    let path = folder.join(pos.region().file_name());
    let mut region = Region::open(path).unwrap();
    let data = region
        .read(pos, crabgen_anvil::Limits::default())
        .unwrap()
        .unwrap();
    let mut root = crabgen_nbt::decode(&data, crabgen_nbt::Limits::default())
        .unwrap()
        .root;
    assert_eq!(root["status"].as_str(), Some(status));
    assert_eq!(root["DataVersion"], Tag::Int(5136));
    assert_eq!(root["xPos"], Tag::Int(pos.x));
    assert_eq!(root["zPos"], Tag::Int(pos.z));
    let Some(Tag::List(TagType::List, groups)) = root.remove("PostProcessing") else {
        panic!("missing saved lists");
    };
    assert_eq!(groups.len(), 24);
    groups
}

#[derive(Debug, Default)]
struct Counts {
    chunks: usize,
    entries: usize,
    repeats: usize,
    reordered: usize,
    extra: usize,
    non_prefix: usize,
}

fn check_saved(saved: &[Tag], probe: &[Vec<Tag>], count: &mut Counts) {
    let mut updates = Vec::new();
    count.chunks += 1;
    for (section, tags) in saved.iter().enumerate() {
        let values = tags.as_list().unwrap();
        let mut unique = BTreeSet::new();
        let mut previous = None;
        let mut out_of_order = false;
        for value in values {
            let &Tag::Short(packed) = value else {
                panic!("expected short")
            };
            let update = expand(section, packed);
            let key = (update.x, update.z, -update.y);
            out_of_order |= previous.is_some_and(|last| key < last);
            previous = Some(key);
            unique.insert(packed);
            updates.push(update);
        }
        count.entries += values.len();
        count.repeats += values.len() - unique.len();
        count.reordered += usize::from(out_of_order);
        if values.starts_with(&probe[section]) {
            count.extra += values.len() - probe[section].len();
        } else {
            count.non_prefix += 1;
        }
    }
    assert_eq!(
        ordered_offsets(crate::profile::Dimension::Overworld, &updates).unwrap(),
        saved
    );
}

fn check_probe(section: &str) -> Vec<Tag> {
    let mut flags = [false; 4096];
    let mut events = Vec::new();
    for token in section.split_ascii_whitespace() {
        let packed = token.parse().unwrap();
        let Update { x, y, z } = expand(4, packed);
        let cell = usize::from(x) + usize::from(z) * 16 + usize::try_from(y).unwrap() * 256;
        flags[cell] = true;
        events.push(Tag::Short(packed));
    }
    // Check the membership representation only on the isolated fill pass.
    assert_eq!(offsets(&flags).as_list().unwrap(), events);
    events
}

#[test]
#[ignore = "requires the two stopped frozen saves and the ordered TerrainVectors transcript"]
fn neighbor_postprocessing() {
    let reference =
        std::fs::read_to_string(std::env::var_os("CRABGEN_POSTPROCESSING").unwrap()).unwrap();
    let mut coordinates = BTreeSet::new();
    let mut counts: [[Counts; 3]; 2] = Default::default();
    let mut isolated = 0;
    for line in reference.lines() {
        let mut segments = line.split(" /");
        let mut values = segments.next().unwrap().split_ascii_whitespace();
        assert_eq!(values.next(), Some("12345"));
        let x: i32 = values.next().unwrap().parse().unwrap();
        let z: i32 = values.next().unwrap().parse().unwrap();
        assert_eq!(values.next(), None);
        assert!(coordinates.insert((x, z)));
        let ring = (1008 - x).max(x - 1039).max(1008 - z).max(z - 1039);
        let index = usize::try_from(ring - 2).unwrap();
        let status = [
            "minecraft:full",
            "minecraft:initialize_light",
            "minecraft:terrain",
        ][index];
        let probe: Vec<_> = segments.map(check_probe).collect();
        assert_eq!(probe.len(), 24);
        isolated += probe.iter().map(Vec::len).sum::<usize>();
        for (run, totals) in ["02-frozen", "03-frozen"].iter().zip(&mut counts) {
            let folder = crate::test_runs()
                .join("pilot")
                .join(run)
                .join("world")
                .join(OVERWORLD)
                .join("region");
            let saved = saved_lists(&folder, ChunkPos::new(x, z), status);
            check_saved(&saved, &probe, &mut totals[index]);
        }
    }
    assert_eq!(coordinates.len(), 444);
    println!("Isolated marks {isolated}, rings 2 through 4 in frozen trials {counts:#?}");
    for trial in counts {
        for metrics in trial {
            assert!(metrics.repeats > 0);
            assert!(metrics.reordered > 0);
        }
    }
}

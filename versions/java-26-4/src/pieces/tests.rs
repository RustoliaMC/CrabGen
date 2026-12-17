mod vectors;

use super::*;

fn sample_start(chunk: [i32; 2], bounds: Bounds) -> Generated {
    Generated {
        chunk,
        bounds,
        structure: "minecraft:test".into(),
        children: vec![Compound::new()],
    }
}

fn covering(chunk: [i32; 2]) -> Generated {
    sample_start(
        chunk,
        Bounds {
            min: [0; 3],
            max: [15; 3],
        },
    )
}

fn synthetic() -> Pieces {
    let ruin = |kind: &str| {
        Ruin::parse(
            &serde_json::json!({
                "type":"minecraft:ocean_ruin", "biome_temp":kind,
                "cluster_probability":0.9, "large_probability":0.3,
            }),
            kind,
        )
        .unwrap()
    };
    let sizes = BTreeMap::from([
        ("igloo/top".into(), [7, 5, 8]),
        ("shipwreck/with_mast".into(), [9, 21, 28]),
    ]);
    Pieces {
        seed: 12345,
        sizes,
        cold: ruin("cold"),
        warm: ruin("warm"),
    }
}

fn accepted(id: &str) -> Start {
    Start {
        set: String::new(),
        structure: format!("minecraft:{id}"),
        position: [8, 62, 8],
    }
}

#[test]
fn new_pieces_use_their_own_origin_and_fresh_seed() {
    let pieces = synthetic();
    for (id, min, max) in [
        ("swamp_hut", [0, 64, 0], [8, 70, 6]),
        ("monument", [-29, 39, -29], [28, 61, 28]),
        ("buried_treasure", [9, 90, 9], [9, 90, 9]),
        ("igloo", [1, 90, 2], [8, 94, 8]),
        ("shipwreck", [-8, 90, 11], [19, 110, 19]),
    ] {
        let mut start = accepted(id);
        let generated = pieces.generate(&start).unwrap();
        assert_eq!(generated.bounds(), Bounds { min, max });
        assert_eq!(generated.children().len(), 1);
        assert_eq!(generated.tag()["references"], Tag::Int(0));
        start.position[1] = -20;
        assert_eq!(generated, pieces.generate(&start).unwrap());
    }
}

#[test]
fn malformed_points_unavailable_templates_and_unsupported_types_fail() {
    let pieces = synthetic();
    let mut start = accepted("desert_pyramid");
    for x in [i32::MIN, 0, 30_000_008] {
        start.position[0] = x;
        assert!(matches!(pieces.generate(&start), Err(Error::Point(_))));
    }
    assert!(matches!(
        pieces.generate(&accepted("mineshaft")),
        Err(Error::Unsupported(_))
    ));
    assert!(matches!(
        pieces.generate(&accepted("shipwreck_beached")),
        Err(Error::Config(_))
    ));
}

#[test]
fn inclusive_intersections_clip_the_halo_and_ignore_height() {
    let corner = Bounds {
        min: [15, -9, 15],
        max: [16, -1, 16],
    };
    let outside = Bounds {
        min: [16, 0, 0],
        max: [31, 15, 15],
    };
    let mut starts = vec![
        sample_start([-8, 8], corner),
        sample_start([1, 0], outside),
        covering([-9, 8]),
        covering([8, -9]),
        covering([0, 0]),
    ];
    let data = structures([0, 0], &starts).unwrap();
    let refs = data["References"].as_compound().unwrap();
    let packed = (8_i64 << 32) | i64::from((-8_i32).cast_unsigned());
    assert_eq!(refs["minecraft:test"], Tag::LongArray(vec![0, packed]));
    assert_eq!(data["starts"].as_compound().unwrap().len(), 1);
    starts.reverse();
    assert_eq!(structures([0, 0], &starts).unwrap(), data);
    starts.push(covering([0, 0]));
    assert!(matches!(
        structures([0, 0], &starts),
        Err(Error::Duplicate(_))
    ));
}

#[test]
fn local_start_can_have_no_reference_to_itself() {
    let start = sample_start(
        [-1, -1],
        Bounds {
            min: [0; 3],
            max: [1; 3],
        },
    );
    let owner = structures([-1, -1], std::slice::from_ref(&start)).unwrap();
    assert_eq!(owner["starts"].as_compound().unwrap().len(), 1);
    assert_eq!(owner["References"], Tag::Compound(Compound::new()));
    let neighbor = structures([0, 0], &[start]).unwrap();
    assert_eq!(neighbor["starts"], Tag::Compound(Compound::new()));
    assert_eq!(
        neighbor["References"].as_compound().unwrap()["minecraft:test"],
        Tag::LongArray(vec![-1])
    );
}

#[test]
fn empty_structure_data_keeps_both_compounds() {
    let data = structures([0, 0], &[]).unwrap();
    assert_eq!(data["starts"], Tag::Compound(Compound::new()));
    assert_eq!(data["References"], Tag::Compound(Compound::new()));
    assert!(matches!(
        structures([i32::MIN, 0], &[]),
        Err(Error::Chunk(_))
    ));
}

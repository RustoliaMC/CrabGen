//! Selection geometry through the public planning API.
use crabgen::{
    ChunkPlan,
    selection::{Error, Selection, Shape, Size, parse_size},
    traversal,
};
use crabgen_anvil::{ChunkPos, RegionPos};
use std::collections::HashSet;

#[test]
fn sizes_use_exact_block_units() {
    assert_eq!(Shape::default(), Shape::Square);
    for shape in Shape::ALL {
        assert_eq!(shape.to_string().parse::<Shape>(), Ok(shape));
    }
    assert_eq!(" STAR ".parse::<Shape>(), Ok(Shape::Star));
    assert_eq!("box".parse::<Shape>(), Err(Error::Shape));
    for input in ["10000", "10k", "625c", "10000b", "10.000K", " 625.0C "] {
        assert_eq!(parse_size(input), Ok(10_000));
    }
    assert_eq!(parse_size("0.001k"), Ok(1));
    assert_eq!(parse_size("0.062500c"), Ok(1));
    assert_eq!(parse_size("2.25c"), Ok(36));
    assert_eq!(parse_size("1.5k"), Ok(1500));
    assert_eq!(parse_size("4294967295"), Ok(u32::MAX));
    for text in [
        "",
        "0",
        "0c",
        "k",
        "1 k",
        "-2",
        "2.0.5",
        "1.",
        "0.1b",
        "1.00001k",
        "0.1c",
        "1e3",
        "∞",
        "1ck",
        "4294967296",
        "4294967295c",
    ] {
        assert!(parse_size(text).is_err(), "{text}");
    }
}

#[test]
fn equivalent_boxes_have_one_normalization() {
    let size = Size::Dimensions([48, 32]);
    for shape in [Shape::Rectangle, Shape::Ellipse] {
        let area = Selection::centered(shape, [-512, -16], size).unwrap();
        assert_eq!(
            area,
            Selection::spawn(shape, [-512, 90, -16], Size::Radii([24, 16])).unwrap()
        );
        for (a, b) in [
            ([-536, -32], [-489, -1]),
            ([-489, -1], [-536, -32]),
            ([-489, -32], [-536, -1]),
        ] {
            assert_eq!(Selection::corners(shape, a, b).unwrap(), area);
        }
        assert_eq!(area.expand(8).unwrap().dimensions(), [64, 48]);
        assert_eq!(area.expand(8).unwrap().contract(8).unwrap(), area);
        assert_eq!(area.contract(16), Err(Error::Empty));
        assert_eq!(area.contract(u32::MAX), Err(Error::Empty));
        assert_eq!(area.expand(u32::MAX), Err(Error::Overflow));
    }
    for shape in Shape::ALL {
        let area = Selection::centered(shape, [-1, 0], Size::Radius(72)).unwrap();
        assert_eq!(
            area,
            Selection::centered(shape, [-1, 0], Size::Side(144)).unwrap()
        );
        assert_eq!(area, Selection::border(shape, [-1.0, 0.0], 144.0).unwrap());
        assert_eq!(area.shape(), shape);
        assert_eq!(area.center(), [-1, 0]);
        assert_eq!(area.dimensions(), [144; 2]);
        if !shape.independent_axes() {
            assert_eq!(
                Selection::centered(shape, [0; 2], size),
                Err(Error::Unequal(shape))
            );
        }
    }
}

#[test]
fn borders_cover_intersected_blocks_in_both_directions() {
    let a = Selection::border(Shape::Rectangle, [-16.125, 0.0], 32.0).unwrap();
    assert_eq!(a.dimensions(), [33, 32]);
    assert_eq!(a.center(), [-17, 0]);
    assert_eq!(
        a,
        Selection::corners(Shape::Rectangle, [-33, -16], [-1, 15]).unwrap()
    );
    assert!(Selection::border(Shape::Square, [-16.125, 0.0], 32.0).is_err());
    for diameter in [f64::NAN, f64::INFINITY, -1.0, 0.0, f64::MAX] {
        assert!(Selection::border(Shape::Square, [0.0; 2], diameter).is_err());
    }
    assert!(Selection::border(Shape::Circle, [f64::NAN, 1.0], 1.0).is_err());
}

#[test]
fn world_limit_and_arithmetic_rejections() {
    let limit = 29_999_984;
    for shape in Shape::ALL {
        let one = Selection::corners(shape, [-limit, limit - 1], [-limit, limit - 1]).unwrap();
        assert_eq!(one.dimensions(), [1, 1]);
        assert_eq!(one.chunk_count(), 1);
        assert_eq!(one.expand(1), Err(Error::OutOfBounds));
        for center in [[-limit - 1, 0], [0, limit], [i32::MIN, i32::MAX]] {
            assert_eq!(
                Selection::centered(shape, center, Size::Side(1)),
                Err(Error::OutOfBounds)
            );
        }
        assert!(Selection::corners(shape, [i32::MIN; 2], [i32::MAX; 2]).is_err());
        for size in [
            Size::Side(0),
            Size::Radius(0),
            Size::Side(u32::MAX),
            Size::Radius(u32::MAX),
        ] {
            assert!(Selection::centered(shape, [0; 2], size).is_err());
        }
    }
}

#[test]
fn square_preserves_the_original_planner_including_order() {
    for side in [1, 2, 15, 16, 17, 31, 511, 512, 513, 2049] {
        for [x, z] in [[0, 0], [-1, 8], [-513, -17], [16_384, 16_384]] {
            let square = ChunkPlan::square(side, x, z).unwrap();
            let area = Selection::centered(Shape::Square, [x, z], Size::Side(side)).unwrap();
            assert_eq!(area.x(), square.x());
            assert_eq!(area.z(), square.z());
            assert_eq!(area.chunk_count(), square.chunk_count());
            assert_eq!(area.region_count(), square.region_count());
            assert!(area.regions().eq(square.regions()));
        }
    }
}

#[test]
fn boundaries_discard_contacts_but_include_slivers() {
    // Distance 80 from the origin at (48,64), an exact 3:4:5 tangent.
    let disk = Selection::centered(Shape::Circle, [0, 0], Size::Radius(80)).unwrap();
    for chunk in [ChunkPos::new(3, 4), ChunkPos::new(-4, -5)] {
        assert!(!disk.contains(chunk));
        assert!(disk.expand(1).unwrap().contains(chunk));
    }
    let diamond = Selection::centered(Shape::Diamond, [0, 0], Size::Radius(64)).unwrap();
    assert!(!diamond.contains(ChunkPos::new(2, 2)));
    assert!(diamond.contains(ChunkPos::new(1, 2)));
    let triangle = Selection::centered(Shape::Triangle, [0, 0], Size::Radius(64)).unwrap();
    assert!(triangle.contains(ChunkPos::new(0, 1)));
    assert!(!triangle.contains(ChunkPos::new(0, 2)));
    let needle = Selection::centered(Shape::Ellipse, [-1, 0], Size::Dimensions([1, 1025])).unwrap();
    assert_eq!(needle.x(), -1..=-1);
    assert_eq!(needle.chunk_count(), 65);
    assert!(needle.contains(ChunkPos::new(-1, 32)));
}

// Rows progress from north to south, X = -37..=-28, Z = -6..=3.
// Polygon masks were derived independently using separating axes
// against the triangular sectors between successive vertices.
const FIXTURES: [(Shape, [&str; 10]); 9] = [
    (
        Shape::Square,
        [
            "##########",
            "##########",
            "##########",
            "##########",
            "##########",
            "##########",
            "##########",
            "##########",
            "##########",
            "##########",
        ],
    ),
    (
        Shape::Rectangle,
        [
            "..........",
            "..........",
            "##########",
            "##########",
            "##########",
            "##########",
            "##########",
            "##########",
            "..........",
            "..........",
        ],
    ),
    (
        Shape::Circle,
        [
            "..######..",
            ".########.",
            "##########",
            "##########",
            "##########",
            "##########",
            "##########",
            "##########",
            ".########.",
            "..######..",
        ],
    ),
    (
        Shape::Ellipse,
        [
            "..........",
            "..........",
            ".########.",
            "##########",
            "##########",
            "##########",
            "##########",
            ".########.",
            "..........",
            "..........",
        ],
    ),
    (
        Shape::Triangle,
        [
            "....##....",
            "...####...",
            "...####...",
            "..######..",
            "..######..",
            ".########.",
            "##########",
            "##########",
            "..........",
            "..........",
        ],
    ),
    (
        Shape::Diamond,
        [
            "....##....",
            "...####...",
            "..######..",
            ".########.",
            "##########",
            "##########",
            ".########.",
            "..######..",
            "...####...",
            "....##....",
        ],
    ),
    (
        Shape::Pentagon,
        [
            "...####...",
            "..######..",
            "##########",
            "##########",
            "##########",
            "##########",
            ".########.",
            ".########.",
            ".########.",
            "..######..",
        ],
    ),
    (
        Shape::Hexagon,
        [
            "...####...",
            ".########.",
            "##########",
            "##########",
            "##########",
            "##########",
            "##########",
            "##########",
            ".########.",
            "...####...",
        ],
    ),
    (
        Shape::Star,
        [
            "....##....",
            "....##....",
            "....##....",
            "##########",
            "##########",
            "..######..",
            "..######..",
            "..######..",
            "..##..##..",
            "..#....#..",
        ],
    ),
];

#[test]
fn exact_negative_region_and_chunk_coordinates() {
    for (shape, rows) in FIXTURES {
        let depth = if shape.independent_axes() { 96 } else { 160 };
        let selection =
            Selection::centered(shape, [-512, -16], Size::Dimensions([160, depth])).unwrap();
        let mut expected = HashSet::new();
        for (z, row) in (-6..=3).zip(rows) {
            for (x, value) in (-37..=-28).zip(row.bytes()) {
                let at = ChunkPos::new(x, z);
                let selected = value == b'#';
                if selected {
                    expected.insert(at);
                }
                assert_eq!(selection.contains(at), selected, "{shape} {at:?}");
            }
        }
        assert_eq!(
            selection.x(),
            expected.iter().map(|c| c.x).min().unwrap()
                ..=expected.iter().map(|c| c.x).max().unwrap()
        );
        assert_eq!(
            selection.z(),
            expected.iter().map(|c| c.z).min().unwrap()
                ..=expected.iter().map(|c| c.z).max().unwrap()
        );
        assert_eq!(selection.chunk_count(), expected.len() as u64);
        let masks = selection.regions().collect::<Vec<_>>();
        assert_eq!(selection.region_count(), masks.len() as u64);
        for mask in masks {
            assert_eq!(selection.rows(mask.position()), *mask.rows());
            for chunk in mask.chunks() {
                assert!(expected.remove(&chunk));
            }
        }
        assert!(expected.is_empty(), "{shape}");
    }
}

#[test]
fn pruning_preserves_hilbert_order_and_disconnected_rows() {
    for shape in Shape::ALL {
        let area = Selection::centered(shape, [-1553, 129], Size::Side(16_001)).unwrap();
        let first = ChunkPos::new(*area.x().start(), *area.z().start()).region();
        let last = ChunkPos::new(*area.x().end(), *area.z().end()).region();
        let all = traversal::hilbert(first, last, |at| area.rows(at));
        assert!(area.regions().eq(all), "{shape}");
        let mut chunks = 0;
        let mut regions = 0;
        for mask in area.regions() {
            chunks += u64::from(mask.chunk_count());
            regions += 1;
        }
        assert_eq!(chunks, area.chunk_count(), "{shape}");
        assert_eq!(regions, area.region_count(), "{shape}");
    }
}

#[test]
fn huge_areas_start_without_enumerating_empty_corner_regions() {
    let size = Size::Side(59_999_968);
    for shape in Shape::ALL {
        let area = Selection::centered(shape, [0; 2], size).unwrap();
        let first = area.regions().next().unwrap();
        assert!(first.chunks().all(|p| area.contains(p)));
        assert!(area.contains(ChunkPos::new(0, 0)));
        for far in [i32::MIN, i32::MAX] {
            assert!(!area.contains(ChunkPos::new(far, far)));
            let region = RegionPos::new(far.div_euclid(32), far.div_euclid(32)).unwrap();
            assert_eq!(area.rows(region), [0; 32]);
        }
    }
    let world = Selection::centered(Shape::Square, [0; 2], size).unwrap();
    assert_eq!(world.chunk_count(), 3_749_998_u64.pow(2));
}

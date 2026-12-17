use super::*;

#[test]
fn unshifted_colors_match_java_tables() {
    // SurfaceVectors assigns symbolic IDs independently of the registry.
    for (seed, expected) in [
        (12345, -2_163_845_540_996_484_682),
        (0, 4_636_538_247_548_177_141),
        (-1, -7_653_892_375_839_896_431),
        (1, -6_098_156_909_064_033_928),
        (-1_605_467_072, 8_943_862_090_709_702_692),
        (i64::MIN, -1_862_722_279_205_573_086),
        (i64::MAX, -501_488_321_601_339_867),
    ] {
        let labels = Colors {
            base: StateId::new(0),
            orange: StateId::new(1),
            yellow: StateId::new(2),
            brown: StateId::new(3),
            red: StateId::new(4),
            white: StateId::new(5),
            gray: StateId::new(6),
        };
        let factory = Xoroshiro::new(seed).fork_positional();
        let bands = build_bands(factory, &labels).unwrap();
        let hash = bands.iter().fold(0_i64, |hash, state| {
            hash.wrapping_mul(31).wrapping_add(i64::from(state.get()))
        });
        assert_eq!(hash, expected, "seed {seed}");
    }
}

#[test]
fn shifts_break_ties_toward_positive_infinity() {
    assert_eq!(band_shift(-0.125), 0);
    assert_eq!(band_shift(-0.375), -1);
    assert_eq!(band_shift(0.125_f32.next_down()), 0);
    assert_eq!(band_shift(0.125), 1);
    assert_eq!(band_shift(0.125_f32.next_up()), 1);
}

#[test]
fn depth_widens_before_arithmetic_and_truncates() {
    assert_eq!(depth(-1.25, 0.0), 0);
    assert_eq!(depth(-1.5, 0.0), -1);
    assert_eq!(depth(0.0, 0.5), 3);
    assert_eq!(depth(1.0, 0.999_999_999), 5);
}

#[test]
#[ignore = "requires local 26.4 cache and output from SurfaceVectors.java"]
#[expect(
    clippy::cast_possible_truncation,
    reason = "floor of a valid Overworld height fits i32"
)]
fn stock_surface_materials() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let reference = std::fs::read_to_string(std::env::var_os("CRABGEN_SURFACE").unwrap()).unwrap();
    let mut lines = reference.lines();
    for _ in 0..8 {
        let mut header = lines.next().unwrap().split_ascii_whitespace();
        assert_eq!(header.next(), Some("table"));
        let seed = header.next().unwrap().parse::<i64>().unwrap();
        let router = Router::overworld(&data, seed).unwrap();
        let sampler = router.volume_sampler();
        let surface = Surface::new(seed, &router, &data, &registry).unwrap();
        for _ in 0..256 {
            let mut fields = lines.next().unwrap().split_ascii_whitespace();
            let x = fields.next().unwrap().parse().unwrap();
            let z = fields.next().unwrap().parse().unwrap();
            let depth = fields.next().unwrap().parse::<i32>().unwrap();
            let secondary = u64::from_str_radix(fields.next().unwrap(), 16).unwrap();
            let minimum = fields.next().unwrap().parse::<i32>().unwrap();
            let bands = fields.next().unwrap();
            assert_eq!(surface.depth(x, z), depth, "depth at {seed} {x} {z}");
            assert_eq!(
                surface.secondary(x, z).to_bits(),
                secondary,
                "secondary at {seed} {x} {z}"
            );
            let level = sampler.surface([x, 0, z]).floor() as i32 + depth - 8;
            assert_eq!(level, minimum, "minimum at {seed} {x} {z}");
            assert_eq!(bands.len(), 384 * 4);
            for (index, y) in (-64..320).enumerate() {
                let id = u16::from_str_radix(&bands[index * 4..index * 4 + 4], 16).unwrap();
                assert_eq!(
                    surface.bandlands([x, y, z]),
                    StateId::new(id),
                    "band at {seed} {x} {y} {z}"
                );
            }
        }
    }
    assert!(lines.next().is_none());
}

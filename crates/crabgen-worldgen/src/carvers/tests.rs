use super::*;
use serde_json::json;

const CAVE_HASH: i64 = -148_345_331_324_834_750;
const CANYON_HASH: i64 = -4_139_993_342_101_117_406;

#[test]
fn synthetic_paths_match_java() {
    // Independent test providers shared with CarverVectors.synthetic.
    let height = json!({"type":"minecraft:uniform", "min_inclusive":{"absolute":24},
        "max_inclusive":{"absolute":48}});
    let thickness = json!({"type":"minecraft:trapezoid", "min":1, "max":5, "plateau":1.5});
    let uniform = |min: f64, max: f64| {
        json!({"type":"minecraft:uniform",
        "min_inclusive":min,"max_exclusive":max})
    };
    let scale = uniform(0.6, 1.25);
    let cave = json!({
        "type":"minecraft:cave", "probability":1, "y":height,
        "count":{"type":"minecraft:very_biased_to_bottom","min_inclusive":5,"max_inclusive":7},
        "thickness":thickness, "weird_thickness_bias":true,
        "room_vertical_radius_multiplier":scale,"horizontal_radius_multiplier":scale,
        "vertical_radius_multiplier":scale, "start_vertical_radius_multiplier":1.5,
        "floor_level": uniform(-0.8,-0.1)
    });
    let canyon = json!({
        "type":"minecraft:canyon", "probability":1, "y":height,
        "vertical_rotation":uniform(-0.2,0.2),
        "shape":{"distance_factor":uniform(0.8,1.0), "thickness":thickness, "width_smoothness":4,
        "horizontal_radius_factor":scale,"vertical_radius_default_factor":1.25,
        "vertical_radius_center_factor":0.5,"y_scale":2}
    });
    for (input, expected) in [(cave, CAVE_HASH), (canyon, CANYON_HASH)] {
        let entry = config::parse(&input).unwrap();
        let mut rng = WorldgenRandom::new(LegacyRandom::new(97));
        let mut mask = CarvingMask::new([0, 0]);
        assert!(rng.next_float() <= entry.probability);
        entry.carve(&mut rng, [0, 0], &mut mask).unwrap();
        let mut hash = 0_i64;
        for x in 0..16 {
            for z in 0..16 {
                for y in -64..320 {
                    hash = hash
                        .wrapping_mul(31)
                        .wrapping_add(i64::from(mask.contains([x, y, z])));
                }
            }
        }
        assert_eq!(hash, expected);
    }
}

#[test]
fn sine_table_matches_all_java_entries() {
    let hash = geometry::SINE.iter().fold(0_i64, |hash, sample| {
        hash.wrapping_mul(31)
            .wrapping_add(i64::from(sample.to_bits().cast_signed()))
    });
    assert_eq!(hash, 6_114_297_142_136_899_408);
    assert_eq!(
        geometry::sin(-std::f32::consts::FRAC_PI_2).to_bits(),
        (-1.0_f32).to_bits()
    );
    assert_eq!(
        geometry::cos(std::f32::consts::PI).to_bits(),
        (-1.0_f32).to_bits()
    );
}

#[test]
fn mask_clips_to_target_height_and_chunk() {
    let mut mask = CarvingMask::new([-16, 16]);
    assert!(mask.is_empty());
    mask.ellipsoid([-0.5, 0.0, 16.5], 1.0, 400.0, |_, _, _, _| true);
    assert!(!mask.is_empty());
    for y in -64..320 {
        assert_eq!(mask.contains([-1, y, 16]), (-62..=312).contains(&y));
        assert!(!mask.contains([-2, y, 16]));
        assert!(!mask.contains([-1, y, 17]));
    }
    for at in [
        [0, 0, 16],
        [-1, 0, 15],
        [-1, 0, 32],
        [-17, 0, 16],
        [i32::MAX; 3],
        [i32::MIN; 3],
    ] {
        assert!(!mask.contains(at));
    }
}

#[test]
fn ellipsoids_use_the_lower_vertical_half_block() {
    let mut mask = CarvingMask::new([0, 0]);
    mask.ellipsoid([3.5, 4.5, 7.5], 0.5, 0.5, |x, y, z, _| {
        x * x + y * y + z * z < 1.0
    });
    assert!(mask.contains([3, 5, 7]));
    assert!(!mask.contains([3, 4, 7]));
}

#[test]
#[ignore = "requires the verified data and stock probe from docs/project/carvers.md"]
fn stock_carving_masks() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let rows = std::fs::read_to_string(std::env::var_os("CRABGEN_CARVERS").unwrap()).unwrap();
    let mut lines = rows.lines();
    assert_eq!(lines.next(), Some("sine 6114297142136899408 biomes 57"));
    for expected in [CAVE_HASH, CANYON_HASH] {
        assert_eq!(lines.next().unwrap(), format!("synthetic {expected}"));
    }
    let mut prepared = None;
    let mut chunks = 0;
    let mut empty = 0;
    let mut carved = 0;
    let mut errors = 0;
    for line in lines {
        let mut fields = line.split_ascii_whitespace();
        let seed = fields.next().unwrap().parse().unwrap();
        let at = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
        if !matches!(&prepared, Some(Carvers {seed: previous, ..}) if seed == *previous) {
            prepared = Some(Carvers::new(seed, &data).unwrap());
        }
        let mask = prepared.as_ref().unwrap().mask(at).unwrap();
        let mut reference = vec![[0_u64; 6]; 256];
        for token in fields {
            let (index, bits) = token.split_once('=').unwrap();
            let index = index.parse::<usize>().unwrap();
            let bits = u64::from_str_radix(bits, 16).unwrap();
            reference[index / 6][index % 6] = bits;
            carved += bits.count_ones();
        }
        if mask.columns.as_ref() != reference {
            let mismatch: u32 = mask
                .columns
                .iter()
                .flatten()
                .zip(reference.iter().flatten())
                .map(|(a, b)| (a ^ b).count_ones())
                .sum();
            if errors < 8 {
                eprintln!("seed {seed}, chunk {at:?}, {mismatch} wrong bits");
            }
            errors += 1;
        }
        chunks += 1;
        empty += i32::from(mask.is_empty());
    }
    assert_eq!(errors, 0);
    assert_eq!((chunks, empty, carved), (1120, 46, 1_420_379));
}

#[test]
fn signed_phase_is_truncated_before_wrapping_on_26_3() {
    // Raw float bits from 26.3 Mth.sin and Mth.cos. The two small angles
    // have equal sine magnitude but land on different cosine entries.
    let table = geometry::Angles::Truncated;
    for (angle, sine, cosine) in [
        (0.002, 0x3afb_53c7, 0x3f7f_ffe1),
        (-0.002, 0xbafb_53c7, 0x3f7f_ffde),
        (1.0, 0x3f57_695c, 0x3f0a_5341),
        (-1.0, 0xbf57_695c, 0x3f0a_4df7),
        (std::f32::consts::PI, 0x250d_3132, 0xbf80_0000),
        (-2.35, 0xbf36_24d6, 0xbf33_e344),
    ] {
        assert_eq!(table.sin(angle).to_bits(), sine);
        assert_eq!(table.cos(angle).to_bits(), cosine);
    }
}

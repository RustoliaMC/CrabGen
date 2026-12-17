//! Verify placement positions and interleaved draws.

use super::*;

use serde_json::json;
use std::collections::BTreeSet;

struct View<'a>(&'a str, Option<&'a BlockRegistry>);

impl PlacementContext for View<'_> {
    fn biome(&self, [x, y, z]: [i32; 3]) -> Option<&str> {
        Some(if (x + 3 * y - z) % 5 == 1 {
            "minecraft:the_void"
        } else {
            self.0
        })
    }
    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        let phase = (7 * x + 5 * z).rem_euclid(31);
        if phase == 0 {
            return Some(-64);
        }
        if self.1.is_some() {
            let water = source == HeightSource::Live(HeightKind::WorldSurface);
            return Some(if water { 64 + phase % 4 } else { 64 });
        }
        let base = match source {
            HeightSource::WorldSurfaceWg => 65,
            HeightSource::OceanFloorWg => 55,
            HeightSource::Live(HeightKind::WorldSurface) => 58 + phase % 4,
            HeightSource::Live(HeightKind::OceanFloor) => 58,
            HeightSource::Live(HeightKind::MotionBlocking) => 67,
            HeightSource::Live(HeightKind::MotionBlockingNoLeaves) => 61,
        };
        Some(base + phase)
    }
    fn block(&self, [x, y, z]: [i32; 3]) -> Option<StateId> {
        let band = (x + 5 * z).rem_euclid(12);
        let name = match y {
            -64..=59 => match y.rem_euclid(20) {
                0..=6 => "stone",
                7 if band % 2 == 0 => "packed_ice",
                7 => "sulfur",
                _ => "cave_air",
            },
            60..=62 => "stone",
            63 => match band {
                0 | 8 => "sand",
                1 | 7 => "grass_block",
                2 | 9 => "water",
                3 => "snow_block",
                4 => "mud",
                5 => "podzol",
                6 => "packed_ice",
                10 => "sulfur",
                _ => "magma_block",
            },
            64 | 65 if matches!(band, 4 | 11) => "water",
            64..=319 => "air",
            _ => "void_air",
        };
        self.1?.default_state(name)
    }
}

fn example(placement: &Value) -> Modifiers {
    let value = json!({"feature":"configured", "placement":placement});
    Modifiers {
        schedule: Decoration {
            slots: Vec::new(),
            masks: BTreeMap::from([("test".to_owned(), 1), ("minecraft:the_void".to_owned(), 0)]),
        },
        chains: BTreeMap::from([("placed".to_owned(), Chain::parse(&value, 1, None).unwrap())]),
        full: None,
    }
}

impl Modifiers {
    pub(crate) fn empty_for_test() -> Self {
        example(&json!([]))
    }
}

fn entry() -> Entry<'static> {
    Entry {
        kind: Kind::Feature,
        step: 0,
        index: 0,
        id: "placed",
        seed: 12345,
    }
}

#[test]
fn depth_first_visit_observes_previous_callback() {
    let modifiers = example(&json!([
        {"type":"minecraft:count","count":2},
        {"type":"minecraft:biome"},
        {"type":"minecraft:offset","x":2,"y":-1,"z":3},
    ]));
    let mut random = Random::new(Xoroshiro::new(0));
    let mut calls = Vec::new();
    let success = modifiers
        .visit(
            entry(),
            [-1, 0],
            &mut random,
            &mut View("test", None),
            |context, id, at, random| {
                assert_eq!(id, "configured");
                calls.push((at, random.next_long()));
                context.0 = "minecraft:the_void";
                Ok::<_, Error>(true)
            },
        )
        .unwrap();
    assert!(success);
    assert_eq!(calls, [([-14, -65, 3], entry().random().next_long())]);
}

#[test]
fn unsupported_chains_fail_before_drawing_or_reseeding() {
    let modifiers = example(&json!([
        {"type":"minecraft:in_square"},
        {"type":"minecraft:environment_scan"},
    ]));
    assert!(!modifiers.supports("placed"));
    let mut random = Random::new(Xoroshiro::new(-1));
    let mut control = random.clone();
    let result = modifiers.visit(
        entry(),
        [0, 0],
        &mut random,
        &mut View("test", None),
        |_, _, _, _| Ok::<_, Error>(true),
    );
    assert!(matches!(result, Err(Error::Unsupported(_, _))));
    assert_eq!(random.next_long(), control.next_long());
}

#[test]
fn threshold_count_uses_fixed_noise_on_both_sides() {
    let noise = Temperature::new().unwrap();
    let value = json!({
        "type":"minecraft:noise_threshold_count", "noise_level": -0.8,
        "below_noise":0, "above_noise":7
    });
    let count = NoiseCount::parse(&value).unwrap();
    // Java 26.4 Biome.BIOME_INFO_NOISE at the origin of chunk (-256,-251).
    let (x, z) = (-4096, -4016);
    assert_eq!(
        noise
            .biome_info(f64::from(x) / 200.0, f64::from(z) / 200.0)
            .to_bits(),
        0xbf5e_000e
    );
    assert_eq!(count.sample(&noise, x, z).unwrap(), 0);
    assert_eq!(count.sample(&noise, 0, 0).unwrap(), 7);
}

#[test]
fn scan_includes_final_target_but_rejects_invalid_start_and_outside_height() {
    let registry = BlockRegistry::from_report(&json!({
        "minecraft:air":{"states":[{"id":0,"default":true}]}
    }))
    .unwrap();
    let catalog = example(&json!([]));
    let mut context = View("test", None);
    let traversal = Traversal {
        chain: &catalog.chains["placed"],
        catalog: &catalog,
        context: &mut context,
    };
    let below = json!({"type":"minecraft:below_heightmap","heightmap":"OCEAN_FLOOR"});
    let raw = json!({
        "max_steps": 2, "direction_of_search":"down",
        "allowed_search_condition":{"type":"minecraft:not","predicate":below},
        "target_condition":below,
    });
    let scan = Scan::parse(&raw, &registry).unwrap();
    let mut pos = [1, 66, 0];
    assert!(scan.apply(&traversal, &mut pos).unwrap());
    assert_eq!(pos, [1, 64, 0]);
    assert!(!scan.apply(&traversal, &mut pos).unwrap());
    assert!(!scan.apply(&traversal, &mut [1, 67, 0]).unwrap());
    assert!(!scan.apply(&traversal, &mut [0, -64, 0]).unwrap());
}

#[test]
fn malformed_ranges_and_excessive_repeat_counts_are_rejected() {
    for list in [
        json!([{"type":"minecraft:count","count":-1}]),
        json!([{"type":"minecraft:count","count":256},{"type":"minecraft:count","count":256}]),
        json!([{"type":"minecraft:height_range","height":{"type":"minecraft:uniform",
            "min_inclusive":{"absolute":42},"max_inclusive":{"below_top":300}}}]),
        json!([{"type":"minecraft:rarity_filter","chance":0}]),
    ] {
        assert!(Chain::parse(&json!({"feature":"f","placement":list}), 1, None).is_err());
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_MODIFIERS from ModifierVectors.java"]
fn stock_modifiers() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let catalog = Modifiers::overworld(&data).unwrap();
    let transcript =
        std::fs::read_to_string(std::env::var_os("CRABGEN_MODIFIERS").unwrap()).unwrap();
    assert_eq!(replay(&catalog, None, &transcript), [19, 851, 23155, 105]);
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_ALL_MODIFIERS from ModifierVectors.java --all"]
fn stock_all_modifiers() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let catalog = Modifiers::with_blocks(&data, &blocks).unwrap();
    let transcript =
        std::fs::read_to_string(std::env::var_os("CRABGEN_ALL_MODIFIERS").unwrap()).unwrap();
    assert_eq!(
        replay(&catalog, Some(&blocks), &transcript),
        [43, 1611, 41215, 197]
    );
}

fn replay(catalog: &Modifiers, blocks: Option<&BlockRegistry>, transcript: &str) -> [usize; 4] {
    let names = catalog.schedule().masks.keys().map(String::as_str);
    let mut lines = transcript.lines().peekable();
    let mut covered = BTreeSet::new();
    let mut counts = [0; 3];
    while let Some(header) = lines.next() {
        let mut fields = header.split_ascii_whitespace();
        assert_eq!(fields.next(), Some("chunk"));
        let seed = fields.next().unwrap().parse().unwrap();
        let chunk = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
        let plan = catalog
            .schedule()
            .plan(seed, chunk, names.clone(), false)
            .unwrap();
        let mut random = Random::new(Xoroshiro::new(0));
        let mut entries = plan.entries().filter(|e| catalog.supports(e.id));
        counts[0] += 1;
        while let Some(line) = lines.next_if(|s| s.starts_with("slot ")) {
            let mut fields = line.split_ascii_whitespace().skip(1);
            let id = fields.next().unwrap();
            let mut view = View(fields.next().unwrap(), blocks);
            let configured = fields.next().unwrap();
            let entry = if counts[0] <= 8 {
                entries.next().unwrap()
            } else {
                entries.find(|e| e.id == id).unwrap()
            };
            assert_eq!(entry.id, id);
            counts[1] += 1;
            let start = random.count();
            let success = catalog
                .visit(
                    entry,
                    chunk,
                    &mut random,
                    &mut view,
                    |_, feature, [x, y, z], rng| {
                        assert_eq!(feature, configured);
                        let draw = rng.next_int();
                        let row = format!("call {x} {y} {z} {draw}");
                        assert_eq!(row, lines.next().unwrap(), "{header} {id}");
                        counts[2] += 1;
                        covered.insert(id);
                        Ok::<_, Error>(draw < 0)
                    },
                )
                .unwrap();
            let draws = random.count() - start;
            let end = format!("end {success} {draws} {}", random.next_long());
            assert_eq!(end, lines.next().unwrap(), "{header} {id}");
        }
        if counts[0] <= 8 {
            assert_eq!(entries.next(), None);
        }
    }
    [counts[0], counts[1], counts[2], covered.len()]
}

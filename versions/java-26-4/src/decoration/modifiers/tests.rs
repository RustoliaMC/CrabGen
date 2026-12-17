//! Verify placement positions and interleaved draws.

use super::*;

use serde_json::json;
use std::collections::BTreeSet;

struct View<'a>(&'a str);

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
}

fn example(placement: &Value) -> Modifiers {
    let value = json!({"feature":"configured", "placement":placement});
    Modifiers {
        schedule: Decoration {
            slots: Vec::new(),
            masks: BTreeMap::from([("test".to_owned(), 1), ("minecraft:the_void".to_owned(), 0)]),
        },
        chains: BTreeMap::from([("placed".to_owned(), Chain::parse(&value, 1).unwrap())]),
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
            &mut View("test"),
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
        &mut View("test"),
        |_, _, _, _| Ok::<_, Error>(true),
    );
    assert!(matches!(result, Err(Error::Unsupported(_, _))));
    assert_eq!(random.next_long(), control.next_long());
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
        assert!(Chain::parse(&json!({"feature":"f","placement":list}), 1).is_err());
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_MODIFIERS from ModifierVectors.java"]
fn stock_modifiers() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let catalog = Modifiers::overworld(&data).unwrap();
    let names = catalog.schedule().masks.keys().map(String::as_str);
    let transcript =
        std::fs::read_to_string(std::env::var_os("CRABGEN_MODIFIERS").unwrap()).unwrap();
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
            let mut view = View(fields.next().unwrap());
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
    assert_eq!(covered.len(), 105);
    assert_eq!(counts, [19, 851, 23155]);
}

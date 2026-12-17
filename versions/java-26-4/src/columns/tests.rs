//! Stock direct and integrated column replays.

use super::*;
use crate::{
    decoration::{HeightSource, Modifiers, PlacementContext},
    heightmaps::Kind,
};
use serde_json::json;
use std::collections::BTreeSet;

#[test]
fn trimming_preserves_selected_end_and_never_creates_height() {
    for (tip, expected) in [(true, [1, 1]), (false, [2, 0])] {
        let mut heights = [3, 1];
        trim(&mut heights, 2, tip);
        assert_eq!(heights, expected);
        trim(&mut heights, 2, tip);
        assert_eq!(heights, [0; 2]);
    }
}

#[test]
fn biased_height_draws_twice_even_at_minimum() {
    let height = Height::parse(
        &json!({"type":"minecraft:biased_to_bottom","min_inclusive":2,"max_inclusive":4}),
    )
    .unwrap();
    let mut random = Random::new(Xoroshiro::new(0));
    let mut copy = Random::new(Xoroshiro::new(0));
    let mut observed = BTreeSet::new();
    for _ in 0..64 {
        let n = copy.next_int_bound(3).unwrap() + 1;
        let expected = copy.next_int_bound(n).unwrap() + 2;
        assert_eq!(height.sample(&mut random).unwrap(), expected);
        observed.insert(expected);
    }
    assert_eq!(random.count(), 128);
    assert_eq!(observed, BTreeSet::from([2, 3, 4]));
}

#[test]
fn malformed_heights_are_rejected() {
    for raw in [
        json!(-1),
        json!(33),
        json!({"type":"minecraft:uniform","min_inclusive":3,"max_inclusive":2}),
        json!({"type":"minecraft:weighted_list","distribution":[{"weight":0,"data":1}]}),
    ] {
        assert!(Height::parse(&raw).is_err());
    }
}

struct Region<'a> {
    blocks: &'a BlockRegistry,
    profile: Option<u8>,
    origin: Pos,
    member: Option<&'a str>,
    overlay: BTreeMap<Pos, StateId>,
    writes: Vec<String>,
}

fn wet(x: i32, z: i32) -> bool {
    (x + 2 * z).rem_euclid(8) < 3
}

fn mixed([x, y, z]: Pos) -> &'static str {
    if y >= 64 {
        "air"
    } else if wet(x, z) && y >= 52 {
        "water"
    } else if y >= 51 {
        "sand"
    } else if y.rem_euclid(14) == 0 {
        "stone"
    } else {
        "cave_air"
    }
}

fn material(profile: u8, d: i32) -> &'static str {
    match profile {
        1 => "cave_air",
        3 => "stone",
        4 if d == 0 => "stone",
        5 if d == 0 => "kelp",
        2 | 5 => "water",
        6 if d >= 2 => "lava",
        7 if d >= 3 => "stone",
        8 if d >= 5 => "water",
        9 if d < 7 => "cave_air",
        9 => "dirt",
        10 if d < 2 => "water",
        11 if d < 3 => "water",
        12 if d < 4 => "water",
        13 if d < 6 => "water",
        13 => "kelp_plant",
        14 if d < 9 => "water",
        15 if d == 1 => "tall_grass",
        _ => "air",
    }
}

impl PlacementContext for Region<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        self.member
    }
    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        Some(
            if source == HeightSource::Live(Kind::OceanFloor) && wet(x, z) {
                52
            } else {
                64
            },
        )
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        if let Some(id) = self.overlay.get(&at) {
            return Some(*id);
        }
        let name = match self.profile {
            _ if !(-64..=319).contains(&at[1]) => "void_air",
            Some(n) => material(n, (at[1] - self.origin[1]).abs()),
            None => mixed(at),
        };
        self.blocks.default_state(name)
    }
}

impl OreWorld for Region<'_> {
    fn set_block(&mut self, at: Pos, id: StateId) -> Result<(), ores::Error> {
        let [x, y, z] = at;
        self.writes.push(format!("write {x} {y} {z} {}", id.get()));
        self.overlay.insert(at, id);
        Ok(())
    }
}

#[test]
fn obstruction_can_succeed_without_writing_and_missing_data_fails() {
    let blocks = BlockRegistry::from_report(&json!({
        "minecraft:air":{"states":[{"id":0,"default":true}]},
        "minecraft:stone":{"states":[{"id":1,"default":true}]}
    }))
    .unwrap();
    let states = states::States::from_test_flags(&[states::AIR, 0]);
    let layer = Layer {
        height: Height::Fixed(2),
        provider: Provider::inline(&blocks, &json!({"id":"minecraft:stone"})).unwrap(),
    };
    let column = Column {
        layers: vec![layer],
        step: 1,
        allowed: Allowed::Air,
        tip: false,
    };
    let origin = [-17, 63, -1];
    let mut world = Region {
        blocks: &blocks,
        profile: Some(3),
        member: None,
        origin,
        overlay: BTreeMap::new(),
        writes: Vec::new(),
    };
    let mut random = Random::new(Xoroshiro::new(0));
    assert!(
        column
            .place(&mut world, &states, origin, &mut random)
            .unwrap()
    );
    assert_eq!(world.writes, [] as [String; 0]);
    world.profile = Some(2);
    assert!(matches!(
        column.place(&mut world, &states, origin, &mut random),
        Err(Error::Read([-17, 64, -1]))
    ));
    world.profile = Some(4);
    assert!(
        column
            .place(&mut world, &states, origin, &mut random)
            .unwrap()
    );
    assert_eq!(world.writes, ["write -17 63 -1 1", "write -17 64 -1 1"]);
    assert_eq!(random.count(), 0);
}

#[derive(Default)]
struct Totals {
    counts: [usize; 4],
    covered: BTreeSet<String>,
}

impl Totals {
    fn compare(
        &mut self,
        world: &mut Region<'_>,
        lines: &mut std::str::Lines<'_>,
        id: &str,
        success: bool,
        random: &mut Random,
        start: i32,
    ) {
        self.counts[0] += 1;
        self.counts[1] += usize::from(success);
        self.counts[2] += world.writes.len();
        self.counts[3] += usize::from(success && world.writes.is_empty());
        if !world.writes.is_empty() {
            self.covered.insert(id.to_owned());
        }
        for row in world.writes.drain(..) {
            assert_eq!(row, lines.next().unwrap(), "{id} {:?}", world.origin);
        }
        let end = format!(
            "end {success} {} {}",
            random.count() - start,
            random.next_long()
        );
        assert_eq!(end, lines.next().unwrap(), "{id} {:?}", world.origin);
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_COLUMNS from ColumnVectors.java"]
fn stock_columns() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let modifiers = Modifiers::with_blocks(&data, &blocks).unwrap();
    let graph = Branches::load(&data, &blocks, &modifiers).unwrap();
    let columns = Columns::load(&data, &blocks, &graph).unwrap();
    assert_eq!(columns.features.len(), 9);
    let names = data
        .json("data/minecraft/tags/worldgen/biome/is_overworld.json")
        .unwrap();
    let names = names["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap());
    let text = std::fs::read_to_string(std::env::var_os("CRABGEN_COLUMNS").unwrap()).unwrap();
    let mut lines = text.lines();
    let mut direct = Totals::default();
    let mut integrated = Totals::default();
    let mut chunks = 0;
    while let Some(header) = lines.next() {
        let mut fields = header.split_ascii_whitespace();
        let mut world = Region {
            blocks: &blocks,
            member: None,
            profile: None,
            origin: [0; 3],
            overlay: BTreeMap::new(),
            writes: Vec::new(),
        };
        if fields.next() == Some("attempt") {
            let id = fields.next().unwrap();
            world.profile = Some(fields.next().unwrap().parse().unwrap());
            let seed = fields.next().unwrap().parse().unwrap();
            let origin = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
            world.origin = origin;
            let mut random = Random::new(Xoroshiro::new(seed));
            let result = columns.place(&mut world, id, origin, &mut random).unwrap();
            direct.compare(&mut world, &mut lines, id, result, &mut random, 0);
            continue;
        }
        assert!(header.starts_with("chunk "));
        let seed = fields.next().unwrap().parse().unwrap();
        let chunk = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
        world.origin = [16 * chunk[0], -64, 16 * chunk[1]];
        let plan = modifiers
            .schedule()
            .plan(seed, chunk, names.clone(), false)
            .unwrap();
        let mut random = Random::new(Xoroshiro::new(0));
        chunks += 1;
        for slot in plan
            .entries()
            .filter(|e| columns.supports(modifiers.configured_id(e.id).unwrap()))
        {
            let mut next = lines.next().unwrap().split_ascii_whitespace();
            assert_eq!(next.next(), Some("slot"));
            assert_eq!(next.next(), Some(slot.id));
            world.member = next.next();
            let start = random.count();
            let result = modifiers
                .visit(
                    slot,
                    chunk,
                    &mut random,
                    &mut world,
                    |world, id, at, rng| columns.place(world, id, at, rng),
                )
                .unwrap();
            integrated.compare(&mut world, &mut lines, slot.id, result, &mut random, start);
        }
    }
    assert_eq!(chunks, 64);
    assert_eq!(direct.counts, [6912, 6912, 10_202, 2560]);
    assert_eq!(integrated.counts, [576, 240, 20_723, 0]);
    assert_eq!(direct.covered.len(), 9);
    assert_eq!(integrated.covered.len(), 9);
}

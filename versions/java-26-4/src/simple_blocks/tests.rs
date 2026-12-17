//! Replays stock support masks and ordered writes from `SimpleBlockVectors`.

use super::*;
use crate::decoration::{HeightSource, Modifiers, PlacementContext};
use std::collections::BTreeSet;

#[test]
fn stock_region_random_at_distant_chunks() {
    // First four regions in SimpleBlockVectors before a region draw.
    for (chunk, next) in [
        ([-1_874_883, 221_243], -7_302_100_143_333_192_496),
        ([1_387_268, 1_128_144], -1_152_216_465_548_702_590),
        ([-1_709_139, -760_163], -5_416_219_928_490_480_023),
        ([1_553_012, 146_738], 5_026_977_852_653_441_499),
    ] {
        assert_eq!(region_random(42, chunk).next_long(), next);
    }
}

#[test]
fn facing_and_origin_are_independent() {
    assert_eq!(neighboring([-16, 63, -1], 0), [-16, 63, -2]);
    assert_eq!(neighboring([-16, 63, -1], 1), [-15, 63, -1]);
    assert_eq!(neighboring([-16, 63, -1], 2), [-16, 63, 0]);
    assert_eq!(neighboring([-16, 63, -1], 3), [-17, 63, -1]);
}

struct Region<'a> {
    blocks: &'a BlockRegistry,
    origin: Pos,
    material: u8,
    stream: Xoroshiro,
    overlay: BTreeMap<Pos, StateId>,
    log: Vec<String>,
}

impl Region<'_> {
    fn floor(&self) -> &'static str {
        match self.material {
            0..=4 => "grass_block",
            5..=7 => "clay",
            8 => "water",
            9 => "ice",
            10 => "air",
            11 => "sand",
            12 => "dirt",
            13 => "magma_block",
            14 => "oak_leaves",
            15 => "moss_block",
            _ => "stone",
        }
    }
}

impl PlacementContext for Region<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        if let Some(id) = self.overlay.get(&at) {
            return Some(*id);
        }
        let [x, y, z] = at;
        let [ox, oy, oz] = self.origin;
        let side = x != ox || z != oz;
        let name = match self.material {
            _ if !(-64..=319).contains(&y) => "void_air",
            _ if y < oy => self.floor(),
            1 | 16 if side => "stone",
            22 if side && z == oz => "stone",
            7 | 17 if side => "tube_coral_block",
            2 | 12 if at != self.origin => "short_grass",
            3 | 18 if at != self.origin => "stone",
            4 | 6 | 19 if at == self.origin => "water",
            7 | 13 | 17 | 20 => "water",
            10 => "cave_air",
            21 => "lava",
            23 => "powder_snow",
            _ => "air",
        };
        self.blocks.default_state(name)
    }
}

impl OreWorld for Region<'_> {
    fn set_block(&mut self, at: Pos, id: StateId) -> Result<(), ores::Error> {
        let [x, y, z] = at;
        self.log.push(format!("write {x} {y} {z} {}", id.get()));
        self.overlay.insert(at, id);
        Ok(())
    }
}

impl SimpleWorld for Region<'_> {
    fn region_bool(&mut self) -> Result<bool, Error> {
        Ok(self.stream.next_bool())
    }
    fn schedule_block_tick(
        &mut self,
        [x, y, z]: Pos,
        state: StateId,
        delay: u32,
    ) -> Result<(), Error> {
        self.log
            .push(format!("tick {x} {y} {z} {} {delay}", state.get()));
        Ok(())
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_SIMPLE_BLOCKS from SimpleBlockVectors.java"]
fn stock_support() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let support = Support::load(&data, &blocks).unwrap();
    let trace =
        std::fs::read_to_string(std::env::var_os("CRABGEN_SIMPLE_BLOCKS").unwrap()).unwrap();
    let mut differences = BTreeSet::new();
    let mut count = 0;
    for row in trace.lines().take_while(|s| s.starts_with("support ")) {
        let mut fields = row.split_ascii_whitespace().skip(1);
        let index: usize = fields.next().unwrap().parse().unwrap();
        assert_eq!(index, count);
        let expected: u32 = fields.next().unwrap().parse().unwrap();
        let surface = support.0[index];
        let actual = surface.flags & 4095;
        if actual != expected {
            let state = blocks.state(surface.id).unwrap();
            differences.insert((state.name().to_owned(), expected, actual));
        }
        count += 1;
    }
    assert_eq!(count, blocks.state_count());
    assert!(differences.is_empty(), "{differences:?}");
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_SIMPLE_BLOCKS from SimpleBlockVectors.java"]
fn stock_placements() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let modifiers = Modifiers::with_blocks(&data, &blocks).unwrap();
    let graph = Branches::load(&data, &blocks, &modifiers).unwrap();
    let simple = SimpleBlocks::load(&data, &blocks, &graph).unwrap();
    assert_eq!(simple.features.len(), 62);
    let trace =
        std::fs::read_to_string(std::env::var_os("CRABGEN_SIMPLE_BLOCKS").unwrap()).unwrap();
    let mut lines = trace.lines().skip_while(|s| s.starts_with("support "));
    let mut counts = [0; 4];
    let mut succeeded = BTreeSet::new();
    while let Some(header) = lines.next() {
        let mut fields = header.split_ascii_whitespace();
        assert_eq!(fields.next(), Some("attempt"));
        let id = fields.next().unwrap();
        assert!(simple.supports(id));
        let material = fields.next().unwrap().parse().unwrap();
        let seed = fields.next().unwrap().parse().unwrap();
        let at: Pos = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
        let [x, _, z] = at;
        let mut world = Region {
            blocks: &blocks,
            origin: at,
            material,
            stream: region_random(42, [x.div_euclid(16), z.div_euclid(16)]),
            overlay: BTreeMap::new(),
            log: Vec::new(),
        };
        let mut random = Random::new(Xoroshiro::new(seed));
        let result = simple.place(&mut world, id, at, &mut random).unwrap();
        counts[0] += 1;
        if result {
            counts[1] += 1;
            succeeded.insert(id);
        }
        for row in &world.log {
            counts[2] += usize::from(row.starts_with("write "));
            counts[3] += usize::from(row.starts_with("tick "));
            assert_eq!(row, lines.next().unwrap(), "{header}");
        }
        let end = format!(
            "end {result} {} {} {}",
            random.count(),
            random.next_long(),
            world.stream.next_long()
        );
        assert_eq!(end, lines.next().unwrap(), "{header}");
    }
    assert_eq!(counts, [17_856, 9058, 9824, 154]);
    assert_eq!(succeeded.len(), 62);
}

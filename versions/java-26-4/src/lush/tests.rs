//! Controlled stock trials from LushVectors.java.

use super::*;
use crate::{
    columns::Columns,
    decoration::{HeightSource, Modifiers, PlacementContext},
    deposits::{self, DepositWorld, Fluid},
    heightmaps::Kind,
    simple_blocks::{self, SimpleBlocks, SimpleWorld},
    trees::{self, TreeWorld, Trees},
};

type Outcome = Result<bool, Box<dyn std::error::Error>>;

struct Region<'a> {
    blocks: &'a BlockRegistry,
    profile: u8,
    origin: Pos,
    root: bool,
    ceiling: bool,
    log: Vec<String>,
    overlay: BTreeMap<Pos, StateId>,
    random: Xoroshiro,
}

impl Region<'_> {
    fn cap(&self) -> i32 {
        match self.profile {
            7 => 101,
            8 => 185,
            9 => 2,
            _ => 7,
        }
    }

    fn roots(&self, [x, y, z]: Pos) -> &'static str {
        let r = x.abs().max(z.abs());
        let cap = self.cap();
        match self.profile {
            1 if y <= 0 => "water",
            2 if y <= 1 => "cave_air",
            _ if y <= 0 => "cave_air",
            4 if r >= 8 => "air",
            5 if y == 3 && r == 1 => "air",
            6 if y == 2 => "bedrock",
            _ if y < cap => "stone",
            3 if y == cap => "lava",
            10 if y == cap => "stone",
            11 if y == cap => "powder_snow",
            _ if y == cap => "grass_block",
            12 if y == cap + 1 => "water",
            13 if y == cap + 2 => "water",
            14 if y == cap + 5 && r == 1 => "stone",
            15 if r >= 8 => "stone",
            _ => "air",
        }
    }

    fn ground(&self, [x, y, z]: Pos) -> &'static str {
        let y = if self.ceiling { -y } else { y };
        let r = x.abs().max(z.abs());
        let edge = match self.profile {
            1 => (x + 2 * z).rem_euclid(5) - 2,
            2 => 5.min(r),
            3 => -4,
            4 => 4,
            5 if (x - z) % 7 == 0 => -6,
            6 => -7,
            _ => 0,
        };
        if y >= edge {
            return match self.profile {
                7 if y == 0 => "water",
                8 if y == 1 => "stone",
                9 => "cave_air",
                _ => "air",
            };
        }
        match self.profile {
            9 => "gravel",
            10 if r <= 2 => "clay",
            10 => "dirt",
            11 if r < 4 => "moss_block",
            11 => "sand",
            12 if y != -1 => "bedrock",
            13 if (x + z) % 2 != 0 => "oak_leaves",
            14 if (x + z) % 3 != 0 => "glass",
            15 if (x - z) % 3 == 0 => "deepslate",
            15 => "cobblestone_stairs",
            _ => "stone",
        }
    }

    fn event(&mut self, kind: &str, [x, y, z]: Pos, suffix: &str) {
        self.log.push(format!("{kind} {x} {y} {z} {suffix}"));
    }
}

impl PlacementContext for Region<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, source: HeightSource, column: [i32; 2]) -> Option<i32> {
        assert_eq!(source, HeightSource::Live(Kind::WorldSurface));
        assert_eq!(column, [self.origin[0], self.origin[2]]);
        Some(self.origin[1] + self.cap() + if self.profile >= 12 { 6 } else { 1 })
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        if let Some(id) = self.overlay.get(&at) {
            return Some(*id);
        }
        let offset = std::array::from_fn(|i| at[i] - self.origin[i]);
        self.blocks.default_state(if !(-64..320).contains(&at[1]) {
            "void_air"
        } else if self.root {
            self.roots(offset)
        } else {
            self.ground(offset)
        })
    }
}

impl OreWorld for Region<'_> {
    fn set_block(&mut self, at: Pos, id: StateId) -> Result<(), ores::Error> {
        self.set_tree_block(at, id, 2)
            .map_err(|_| ores::Error::Write(at))
    }
}

impl SimpleWorld for Region<'_> {
    fn region_bool(&mut self) -> Result<bool, simple_blocks::Error> {
        Ok(self.random.next_bool())
    }
    fn schedule_block_tick(
        &mut self,
        at: Pos,
        id: StateId,
        delay: u32,
    ) -> Result<(), simple_blocks::Error> {
        self.event("block", at, &format!("{} {delay}", id.get()));
        Ok(())
    }
}

impl DepositWorld for Region<'_> {
    fn mark_postprocessing(&mut self, at: Pos) -> Result<(), deposits::Error> {
        Err(deposits::Error::Postprocessing(at))
    }
    fn schedule_fluid_tick(
        &mut self,
        at: Pos,
        fluid: Fluid,
        delay: u32,
    ) -> Result<(), deposits::Error> {
        assert_eq!(fluid, Fluid::Water);
        self.event("water", at, &delay.to_string());
        Ok(())
    }
}

impl TreeWorld for Region<'_> {
    fn set_tree_block(&mut self, at: Pos, id: StateId, flags: u8) -> Result<(), trees::Error> {
        self.event("write", at, &format!("{} {flags}", id.get()));
        self.overlay.insert(at, id);
        Ok(())
    }
    fn bee_nest(&mut self, at: Pos, _: &[u16]) -> Result<(), trees::Error> {
        Err(trees::Error::BeeNest(at))
    }
}

struct Children {
    graph: Branches,
    modifiers: Modifiers,
    columns: Columns,
    simple: SimpleBlocks,
    trees: Trees,
}

impl Children {
    fn new(data: &DataPack, blocks: &BlockRegistry) -> Self {
        let modifiers = Modifiers::with_blocks(data, blocks).unwrap();
        let graph = Branches::load(data, blocks, &modifiers).unwrap();
        Self {
            columns: Columns::load(data, blocks, &graph).unwrap(),
            simple: SimpleBlocks::load(data, blocks, &graph).unwrap(),
            trees: Trees::load(data, blocks, &graph).unwrap(),
            graph,
            modifiers,
        }
    }

    fn place(&self, world: &mut Region<'_>, id: &str, at: Pos, random: &mut Random) -> Outcome {
        if id == "minecraft:rooted_sulfur_spring#/feature" {
            let draw = random.next_int();
            world.event("sulfur", at, &draw.to_string());
            return Ok(draw < 0);
        }
        self.graph.visit_placed(
            &self.modifiers,
            world,
            id,
            at,
            random,
            |world, leaf, pos, rng| -> Outcome {
                Ok(match leaf.kind {
                    "minecraft:simple_block" => self.simple.place(world, leaf.id, pos, rng)?,
                    "minecraft:block_column" => self.columns.place(world, leaf.id, pos, rng)?,
                    "minecraft:tree" => self.trees.place(world, leaf.id, pos, rng)?,
                    _ => panic!("unexpected child {leaf:?}"),
                })
            },
        )
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_LUSH from LushVectors.java"]
fn stock_placements() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let children = Children::new(&data, &blocks);
    let lush = Lush::load(&data, &blocks, &children.graph).unwrap();
    assert_eq!(lush.profiles.len(), 7);
    check_failures(&lush, &blocks);
    let file = std::env::var_os("CRABGEN_LUSH").unwrap();
    let text = std::fs::read_to_string(file).unwrap();
    let mut lines = text.lines();
    let mut counts = [0usize; 6];
    while let Some(header) = lines.next() {
        let mut fields = header.split_ascii_whitespace();
        assert_eq!(fields.next(), Some("attempt"));
        let id = fields.next().unwrap();
        let profile = fields.next().unwrap().parse().unwrap();
        let seed: i64 = fields.next().unwrap().parse().unwrap();
        let origin = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
        let mut random = Random::new(Xoroshiro::new(seed));
        let mut world = Region {
            blocks: &blocks,
            origin,
            profile,
            root: id.starts_with("minecraft:rooted_"),
            ceiling: id.ends_with("ceiling"),
            overlay: BTreeMap::new(),
            log: Vec::new(),
            random: Xoroshiro::new(!seed),
        };
        assert!(lush.supports(id));
        let result = lush
            .place(
                &mut world,
                id,
                origin,
                &mut random,
                |world, child, at, rng| children.place(world, child, at, rng),
            )
            .unwrap();
        counts[0] += 1;
        counts[1] += usize::from(result);
        for (i, row) in world.log.iter().enumerate() {
            let index = ["write", "block", "water", "sulfur"]
                .iter()
                .position(|&prefix| row.starts_with(prefix))
                .unwrap();
            counts[2 + index] += 1;
            assert_eq!(row, lines.next().unwrap(), "{header} event {i}");
        }
        let end = format!(
            "end {result} {} {} {}",
            random.count(),
            random.next_long(),
            world.random.next_long()
        );
        assert_eq!(end, lines.next().unwrap(), "{header}");
    }
    assert_eq!(counts, [896, 732, 199_257, 13_467, 117, 56]);
}

#[test]
fn size_intervals_reject_backwards_or_large_ranges() {
    let value = serde_json::json!({"type":"minecraft:uniform","min_inclusive":7,"max_inclusive":4});
    assert!(patch::Size::parse(&value).is_err());
    assert!(patch::Size::parse(&17.into()).is_err());
}

fn check_failures(lush: &Lush, blocks: &BlockRegistry) {
    let origin = [0, 64, 0];
    let mut world = Region {
        blocks,
        origin,
        profile: 0,
        root: false,
        ceiling: false,
        overlay: BTreeMap::new(),
        log: Vec::new(),
        random: Xoroshiro::new(0),
    };
    let mut random = Random::new(Xoroshiro::new(1));
    let reject = |_: &mut Region<'_>, _: &str, _: Pos, _: &mut Random| Err(Error::Field("child"));
    let id = "minecraft:moss_patch";
    assert!(matches!(
        lush.place(&mut world, "unknown", origin, &mut random, reject),
        Err(Error::Unknown(_))
    ));
    assert!(matches!(
        lush.place(&mut world, id, [0, i32::MAX, 0], &mut random, reject),
        Err(Error::Origin(_))
    ));
    assert_eq!(world.log, Vec::<String>::new());
    assert_eq!(random.count(), 0);
    assert!(matches!(
        lush.place(&mut world, id, origin, &mut random, reject),
        Err(Error::Field("child"))
    ));
    assert!(world.log.iter().any(|row| row.starts_with("write ")));
}

#[test]
fn dense_buckets_preserve_stock_order_across_splits() {
    // LushVectors checks these against HashSet<BlockPos> directly.
    let ascending = std::array::from_fn(|i| i32::try_from(i).unwrap());
    let descending = ascending.map(|x| 16 - x);
    let mixed = [4, 16, 8, 12, 3, 15, 5, 14, 7, 10, 0, 1, 6, 2, 9, 13, 11];
    for (input, resize, expected) in [
        (
            ascending,
            false,
            [3, 0, 1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
        ),
        (
            descending,
            false,
            [13, 16, 15, 14, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0],
        ),
        (
            mixed,
            false,
            [8, 4, 16, 12, 3, 2, 15, 5, 14, 13, 7, 6, 10, 11, 9, 0, 1],
        ),
        (
            mixed,
            true,
            [5, 3, 15, 13, 7, 11, 9, 1, 8, 4, 16, 12, 2, 14, 6, 10, 0],
        ),
    ] {
        let mut points = input.map(|x| [x, 63, 300 - x]).to_vec();
        if resize {
            points.extend((0..33).map(|x| [90 + x, 0, 318 + x]));
        }
        order::order_positions(&mut points);
        let actual = points
            .iter()
            .filter_map(|p| (p[1] == 63).then_some(p[0]))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected);
    }
}

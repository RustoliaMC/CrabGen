//! Controlled placement and ordering checks from `TreeVectors.java`.

use super::*;
use crate::{
    decoration::{HeightSource, PlacementContext},
    deposits::Fluid,
    ores::OreWorld,
};
use std::collections::BTreeSet;

type ProbeResult = Result<bool, Box<dyn std::error::Error>>;

struct Ground<'a> {
    modifiers: &'a decoration::Modifiers,
    branches: &'a Branches,
    lush: crate::lush::Lush,
    simple: simple_blocks::SimpleBlocks,
}

impl<'a> Ground<'a> {
    fn new(
        data: &DataPack,
        blocks: &BlockRegistry,
        modifiers: &'a decoration::Modifiers,
        branches: &'a Branches,
    ) -> Self {
        Self {
            modifiers,
            branches,
            lush: crate::lush::Lush::load(data, blocks, branches).unwrap(),
            simple: simple_blocks::SimpleBlocks::load(data, blocks, branches).unwrap(),
        }
    }
}

struct Region<'a> {
    ground: &'a Ground<'a>,
    blocks: &'a BlockRegistry,
    profile: u8,
    member: Option<&'a str>,
    origin: Pos,
    overlay: BTreeMap<Pos, StateId>,
    log: Vec<String>,
    random: Xoroshiro,
}

impl<'a> Region<'a> {
    fn new(
        blocks: &'a BlockRegistry,
        profile: u8,
        origin: Pos,
        seed: i64,
        ground: &'a Ground<'a>,
    ) -> Self {
        Self {
            ground,
            blocks,
            member: None,
            profile,
            origin,
            overlay: BTreeMap::new(),
            log: Vec::new(),
            random: Xoroshiro::new(!seed),
        }
    }

    fn event(&mut self, event: &str, [x, y, z]: Pos, suffix: &str) {
        self.log.push(format!("{event} {x} {y} {z}{suffix}"));
    }

    fn compare(
        &mut self,
        rows: &mut std::str::Lines<'_>,
        counts: &mut [usize; 7],
        header: &str,
        placed: bool,
        random: &mut Random,
        start: i32,
    ) {
        for (n, event) in self.log.drain(..).enumerate() {
            let category = event.split_ascii_whitespace().next().unwrap();
            let index = ["write", "block", "water", "bee", "mark"]
                .iter()
                .position(|&s| s == category)
                .unwrap();
            counts[2 + index] += 1;
            assert_eq!(event, rows.next().unwrap(), "{header} {n}");
        }
        let tail = format!(
            "end {placed} {} {} {}",
            random.count() - start,
            random.next_long(),
            self.random.next_long()
        );
        assert_eq!(tail, rows.next().unwrap(), "{header}");
    }

    fn terrain(&self, [x, y, z]: Pos) -> &'static str {
        let [ox, oy, oz] = self.origin;
        let (x, y, z) = (x - ox, y - oy, z - oz);
        let r = x.abs().max(z.abs());
        match self.profile {
            20 if y < 0 => "gravel",
            21 if y < 0 => "sand",
            14 if (-2..0).contains(&y) => "mud",
            15 if (-10..0).contains(&y) => "water",
            16 if (-3..0).contains(&y) => "muddy_mangrove_roots",
            17 if (-20..0).contains(&y) => "air",
            2 if y < 0 => "stone",
            9 if (-2..0).contains(&y) && x.abs() + z.abs() > 2 => "air",
            10 if y < 0 => "podzol",
            _ if y < 0 => "grass_block",
            1 if y == 0 => "short_grass",
            3 if y == 2 && r == 0 => "stone",
            4 if y == 0 => "water",
            5 if y == 8 && r <= 2 => "stone",
            6 if (x, y, z) == (1, 4, 0) => "oak_log",
            7 | 13 if y == 4 && r < 3 => "oak_leaves",
            8 if y == 1 && r == 1 => "stone",
            11 if (x, y, z) == (1, 4, 0) => "water",
            12 if y == 2 && r == 0 => "vine",
            14 | 16 if y <= 1 => "water",
            15 if y == 0 => "mangrove_roots",
            18 if y == 0 && r < 2 => "moss_carpet",
            19 if y == 3 => "stone",
            _ => "air",
        }
    }
}

impl PlacementContext for Region<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        self.member
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        Some(self.origin[1])
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        if let Some(id) = self.overlay.get(&at) {
            return Some(*id);
        }
        let name = if (-64..=319).contains(&at[1]) {
            self.terrain(at)
        } else {
            "void_air"
        };
        let state = self.blocks.default_state(name)?;
        if self.profile == 13 && name == "oak_leaves" {
            Some(crate::feature_values::replace(self.blocks, state, "persistent", "true").unwrap())
        } else {
            Some(state)
        }
    }
}

impl OreWorld for Region<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        self.set_tree_block(at, state, 2)
            .map_err(|_| ores::Error::Write(at))
    }
}

impl SimpleWorld for Region<'_> {
    fn schedule_block_tick(
        &mut self,
        at: Pos,
        id: StateId,
        delay: u32,
    ) -> Result<(), simple_blocks::Error> {
        self.event("block", at, &format!(" {} {delay}", id.get()));
        Ok(())
    }
    fn region_bool(&mut self) -> Result<bool, simple_blocks::Error> {
        Ok(self.random.next_bool())
    }
}

impl DepositWorld for Region<'_> {
    fn mark_postprocessing(&mut self, at: Pos) -> Result<(), deposits::Error> {
        self.event("mark", at, "");
        Ok(())
    }
    fn schedule_fluid_tick(
        &mut self,
        at: Pos,
        fluid: Fluid,
        delay: u32,
    ) -> Result<(), deposits::Error> {
        assert_eq!(fluid, Fluid::Water);
        self.event("water", at, &format!(" {delay}"));
        Ok(())
    }
}

impl TreeWorld for Region<'_> {
    fn pale_patch(&mut self, at: Pos, random: &mut Random) -> Result<(), Error> {
        let ground = self.ground;
        ground
            .lush
            .place(
                self,
                "minecraft:pale_moss_patch",
                at,
                random,
                |world, child, pos, rng| -> ProbeResult {
                    ground.branches.visit_placed(
                        ground.modifiers,
                        world,
                        child,
                        pos,
                        rng,
                        |world, leaf, p, rng| -> ProbeResult {
                            Ok(ground.simple.place(world, leaf.id, p, rng)?)
                        },
                    )
                },
            )
            .unwrap();
        Ok(())
    }
    fn set_tree_block(&mut self, at: Pos, id: StateId, flags: u8) -> Result<(), Error> {
        self.event("write", at, &format!(" {} {flags}", id.get()));
        self.overlay.insert(at, id);
        Ok(())
    }
    fn bee_nest(&mut self, at: Pos, ticks: &[u16]) -> Result<(), Error> {
        assert!((2..=3).contains(&ticks.len()));
        for val in ticks {
            self.event("bee", at, &format!(" {val}"));
        }
        Ok(())
    }
}

fn transcript(file: &str) -> String {
    let path = std::path::PathBuf::from(std::env::var_os("CRABGEN_TREES").unwrap());
    std::fs::read_to_string(path.join(file)).unwrap()
}

fn replay(file: &str) -> ([usize; 7], usize) {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let modifiers = decoration::Modifiers::with_blocks(&data, &blocks).unwrap();
    let graph = Branches::load(&data, &blocks, &modifiers).unwrap();
    let graph = if matches!(file, "birch.txt" | "pale.txt" | "settlement.txt") {
        graph.with_settlement_placements(&data, &blocks).unwrap()
    } else {
        graph
    };
    let trees = Trees::load(&data, &blocks, &graph).unwrap();
    let ground = Ground::new(&data, &blocks, &modifiers, &graph);
    let text = transcript(file);
    let mut rows = text.lines();
    let mut counts = [0; 7];
    let mut covered = BTreeSet::new();
    while let Some(header) = rows.next() {
        let mut fields = header.split_ascii_whitespace();
        assert_eq!(fields.next(), Some("attempt"));
        let id = fields.next().unwrap();
        let profile = fields.next().unwrap().parse().unwrap();
        let seed: i64 = fields.next().unwrap().parse().unwrap();
        let origin = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
        let mut random = Random::new(Xoroshiro::new(seed));
        let mut world = Region::new(&blocks, profile, origin, seed, &ground);
        assert!(trees.supports(id), "{header}");
        let placed = trees.place(&mut world, id, origin, &mut random).unwrap();
        counts[0] += 1;
        counts[1] += usize::from(placed);
        if placed {
            covered.insert(id);
        }
        world.compare(&mut rows, &mut counts, header, placed, &mut random, 0);
    }
    (counts, covered.len())
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java"]
fn stock_azalea() {
    assert_eq!(
        replay("azalea-trees.txt"),
        ([64, 42, 11_806, 8_793, 16, 0, 0], 1)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java birch"]
fn stock_settlement_birch() {
    assert_eq!(replay("birch.txt"), ([36, 28, 3286, 3123, 17, 0, 0], 1));
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java settlement"]
fn stock_settlement_cherry_and_poplars() {
    assert_eq!(
        replay("settlement.txt"),
        ([144, 100, 52_301, 34_720, 64, 0, 0], 4)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java dark"]
fn stock_dark_oak_and_mushrooms() {
    assert_eq!(replay("dark.txt"), ([384, 247, 46146, 21043, 83, 0, 0], 3));
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java tropical"]
fn stock_tropical() {
    assert_eq!(
        replay("tropical.txt"),
        ([384, 306, 56673, 30635, 970, 0, 0], 3)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java wet"]
fn stock_wet_chains() {
    assert_eq!(chains("wet.txt", 2), ([128, 124, 52693, 28462, 0, 0, 0], 2));
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java"]
fn stock_related_trees() {
    assert_eq!(
        replay("related.txt"),
        ([396, 326, 61_472, 42_801, 163, 138, 0], 11)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java"]
fn stock_core_trees() {
    assert_eq!(replay("core.txt"), ([108, 86, 10_122, 11_671, 70, 0, 0], 3));
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java"]
fn stock_pilot_trees() {
    assert_eq!(
        replay("pilot.txt"),
        ([708, 648, 138_426, 95_551, 185, 46, 0], 11)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java"]
fn stock_chains() {
    assert_eq!(
        chains("chains.txt", 7),
        ([448, 267, 273_028, 330_708, 0, 2, 6], 7)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java forest"]
fn stock_forest_chains() {
    assert_eq!(
        chains("forest.txt", 10),
        ([640, 392, 478_585, 503_758, 0, 10, 18], 8)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java giant"]
fn stock_giant() {
    assert_eq!(
        replay("giant.txt"),
        ([384, 273, 262_773, 109_014, 2383, 0, 0], 3)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java tall"]
fn stock_tall_chains() {
    assert_eq!(
        chains("tall.txt", 3),
        ([192, 192, 559_762, 600_441, 0, 0, 13], 3)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java bamboo"]
fn stock_bamboo_chains() {
    assert_eq!(
        chains("bamboo.txt", 1),
        ([64, 64, 227_842, 122_719, 0, 0, 0], 1)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java cherry"]
fn stock_cherry() {
    assert_eq!(
        replay("cherry.txt"),
        ([192, 181, 103_369, 65727, 18, 40, 0], 1)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java grove"]
fn stock_grove_chains() {
    assert_eq!(
        chains("grove.txt", 1),
        ([64, 64, 352_728, 278_319, 0, 72, 0], 1)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java poplar"]
fn stock_poplar() {
    assert_eq!(
        replay("poplar.txt"),
        ([512, 422, 155_549, 100_326, 131, 0, 0], 4)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java dappled"]
fn stock_dappled_chains() {
    assert_eq!(
        chains("dappled.txt", 1),
        ([64, 64, 162_186, 119_862, 0, 0, 6], 1)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java pale"]
fn stock_pale() {
    assert_eq!(replay("pale.txt"), ([256, 201, 88188, 39945, 169, 0, 0], 2));
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java garden"]
fn stock_garden_chains() {
    assert_eq!(
        chains("garden.txt", 1),
        ([64, 64, 183_662, 98892, 0, 0, 0], 1)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java mangrove"]
fn stock_mangrove() {
    assert_eq!(
        replay("mangrove.txt"),
        ([384, 282, 292_211, 75649, 3424, 5, 0], 2)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java swamp"]
fn stock_swamp_chains() {
    assert_eq!(
        chains("swamp.txt", 1),
        ([64, 64, 1_901_659, 798_912, 0, 3, 0], 1)
    );
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java stalks"]
fn stock_stalks() {
    assert_eq!(replay("stalks.txt"), ([512, 380, 4067, 0, 0, 0, 0], 2));
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TREES from TreeVectors.java thicket"]
fn stock_thicket_chains() {
    assert_eq!(chains("thicket.txt", 2), ([128, 28, 24946, 0, 0, 0, 0], 2));
}

fn chains(file: &str, slots: usize) -> ([usize; 7], usize) {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let modifiers = decoration::Modifiers::with_blocks(&data, &blocks).unwrap();
    let graph = Branches::load(&data, &blocks, &modifiers).unwrap();
    let trees = Trees::load(&data, &blocks, &graph).unwrap();
    let ground = Ground::new(&data, &blocks, &modifiers, &graph);
    let text = transcript(file);
    let names = data
        .json("data/minecraft/tags/worldgen/biome/is_overworld.json")
        .unwrap();
    let names = names["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap());
    let mut rows = text.lines();
    let mut counts = [0; 7];
    let mut covered = BTreeSet::new();
    while let Some(header) = rows.next() {
        let mut fields = header.split_ascii_whitespace();
        assert_eq!(fields.next(), Some("chunk"));
        let seed: i64 = fields.next().unwrap().parse().unwrap();
        let chunk: [i32; 2] = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
        let profile = fields.next().unwrap().parse().unwrap();
        let origin = [chunk[0] * 16, 64, chunk[1] * 16];
        let mut random = Random::new(Xoroshiro::new(0));
        let mut world = Region::new(&blocks, profile, origin, seed, &ground);
        let plan = modifiers
            .schedule()
            .plan(seed, chunk, names.clone(), false)
            .unwrap();
        let mut entries = plan.entries();
        for _ in 0..slots {
            let row = rows.next().unwrap();
            let mut fields = row.split_ascii_whitespace();
            assert_eq!(fields.next(), Some("slot"));
            let id = fields.next().unwrap();
            let slot = entries.find(|s| s.id == id).unwrap();
            world.member = fields.next();
            let start = random.count();
            let placed = modifiers
                .visit(
                    slot,
                    chunk,
                    &mut random,
                    &mut world,
                    |world, id, at, rng| {
                        graph.visit(
                            &modifiers,
                            world,
                            id,
                            at,
                            rng,
                            |world, leaf, point, rng| -> ProbeResult {
                                if ground.simple.supports(leaf.id) {
                                    return Ok(ground.simple.place(world, leaf.id, point, rng)?);
                                }
                                Ok(trees.place(world, leaf.id, point, rng)?)
                            },
                        )
                    },
                )
                .unwrap();
            counts[0] += 1;
            counts[1] += usize::from(placed);
            if placed {
                covered.insert(id);
            }
            world.compare(
                &mut rows,
                &mut counts,
                &format!("{header} {row}"),
                placed,
                &mut random,
                start,
            );
        }
    }
    (counts, covered.len())
}

use super::*;
use crate::decoration::{HeightSource, PlacementContext};
use crabgen_nbt::{Limits, decode};
use std::{collections::BTreeMap, env, fs};

#[test]
fn chest_orientation_uses_opaque_support() {
    for side in 0..4 {
        let mut sides = [Block::default(); 4];
        sides[side].solid = true;
        assert_eq!(facing(&sides), 0);
        sides[side].render = true;
        assert_eq!(facing(&sides), (side + 2) % 4);
        sides[(side + 1) % 4].kind = Material::Chest;
        assert_eq!(facing(&sides), 0);
    }
}

#[test]
fn spawner_has_protochunk_metadata() {
    let tag = spawner([-1, 5, 0], "minecraft:cave_spider");
    assert_eq!(tag["x"], Tag::Int(-1));
    assert_eq!(tag["Delay"], Tag::Short(20));
    assert_eq!(tag["SpawnPotentials"], Tag::List(TagType::End, Vec::new()));
    assert!(!tag.contains_key("keepPacked"));
}

struct Trial<'a> {
    mode: i32,
    y: i32,
    blocks: &'a BlockRegistry,
    changes: BTreeMap<Pos, StateId>,
    events: Vec<i32>,
    entities: Vec<Tag>,
}

impl Trial<'_> {
    fn material(&self, [x, y, z]: Pos) -> &'static str {
        if !(-64..320).contains(&y) {
            return "void_air";
        }
        let (x, y, z) = (x + 16, y - self.y, z - 15);
        match self.mode {
            0 => "stone",
            1 if matches!(y, 0 | 1) => "cave_air",
            2 if (x, y, z) == (0, 4, 0) => "air",
            3 if (x, y, z) == (-1, -1, 0) => "water",
            4 if y == -2 && x < 0 => "lava",
            5 if (x, y, z) == (0, 0, 0) => "bedrock",
            6 if (x, y, z) == (1, 0, 0) => "chest",
            7 if (x == 1 || x == 0) && y == 0 && z == 0 => "spawner",
            8 if z < 0 && x < 0 && y >= -1 => "reinforced_deepslate",
            9 if x < 0 && y == 0 => "glass",
            10 if z == -1 && y == -1 => "bedrock",
            11 if y == 0 && x > 0 && z != 0 => "water",
            12 if (x, y, z) == (1, 0, 1) => "trial_spawner",
            _ if x >= 3 && matches!(y, 0 | 1) && z == 0 => "cave_air",
            13 if z >= 3 && matches!(y, 0 | 1) && x.abs() < 3 => "air",
            14 if x <= -3 && matches!(y, 0 | 1) && z.abs() < 2 => "air",
            _ => "stone",
        }
    }
}

impl PlacementContext for Trial<'_> {
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        self.changes
            .get(&at)
            .copied()
            .or_else(|| self.blocks.default_state(self.material(at)))
    }
}

impl OreWorld for Trial<'_> {
    fn set_block(&mut self, at: Pos, id: StateId) -> Result<(), ores::Error> {
        self.changes.insert(at, id);
        self.events.extend(at);
        self.events.push(i32::from(id.get()));
        Ok(())
    }
}

impl RoomWorld for Trial<'_> {
    fn set_room_entity(&mut self, at: Pos, tag: Compound) -> Result<(), Error> {
        assert_eq!(tag["x"], Tag::Int(at[0]));
        self.entities.push(Tag::Compound(tag));
        Ok(())
    }
}

#[test]
#[ignore = "needs a local 26.4 cache and RoomVectors transcript"]
fn stock_rooms() {
    let pack = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&pack).unwrap();
    let rooms = Rooms::load(&pack, &blocks).unwrap();
    let input = fs::read(env::var_os("CRABGEN_ROOMS").unwrap()).unwrap();
    let root = decode(&input, Limits::default()).unwrap().root;
    let trials = root["trials"].as_list().unwrap();
    assert_eq!(trials.len(), 1024);
    let (mut successes, mut writes, mut draws) = (0, 0, 0);
    for trial in trials {
        let case = trial.as_compound().unwrap();
        let seed = case["seed"].as_long().unwrap();
        let mode = case["mode"].as_int().unwrap();
        let y = case["y"].as_int().unwrap();
        let mut world = Trial {
            mode,
            y,
            blocks: &blocks,
            changes: BTreeMap::new(),
            events: Vec::new(),
            entities: Vec::new(),
        };
        let mut rng = WorldgenRandom::new(Xoroshiro::new(seed));
        let ok = rooms.place(&mut world, [-16, y, 15], &mut rng).unwrap();
        assert_eq!(
            case["success"],
            Tag::Byte(i8::from(ok)),
            "mode {mode} seed {seed}"
        );
        assert_eq!(
            case["draws"],
            Tag::Int(rng.count()),
            "mode {mode} seed {seed}"
        );
        successes += usize::from(ok);
        writes += world.events.len() / 4;
        draws += rng.count();
        assert_eq!(
            case["next"],
            Tag::Long(rng.next_long()),
            "mode {mode} seed {seed}"
        );
        assert_eq!(
            case["events"],
            Tag::IntArray(world.events),
            "mode {mode} seed {seed}"
        );
        assert_eq!(
            case["entities"].as_list().unwrap(),
            world.entities,
            "mode {mode} seed {seed}"
        );
    }
    assert_eq!((successes, writes, draws), (682, 212_729, 50_998));
}

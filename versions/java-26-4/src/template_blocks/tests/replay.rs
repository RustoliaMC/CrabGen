use super::*;
use crate::decoration::{HeightSource, PlacementContext};
use crate::{
    decoration::Decoration,
    igloo_blocks::{IglooBlocks, Progress},
    pieces::Pieces,
    starts::Start,
};
use crabgen_nbt::{Limits, decode};
use std::{cell::RefCell, env, fs};

fn coords(tag: &Compound) -> [i32; 2] {
    ["x", "z"].map(|key| tag[key].as_int().unwrap())
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TEMPLATE_BLOCKS"]
fn stock_igloos() {
    let (data, registry, doc) = stock();
    let igloos = IglooBlocks::overworld(&data, &registry).unwrap();
    let schedule = Decoration::overworld(&data).unwrap();
    let mut count = 0;
    for seed in [12345, 0] {
        let layouts = Pieces::overworld(&data, &registry, seed).unwrap();
        let mut progress = Progress::default();
        for row in doc["igloos"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let [x, z] = coords(row).map(|v| v * 16 + 8);
            let start = layouts
                .generate(&Start {
                    set: "minecraft:igloos".into(),
                    structure: "minecraft:igloo".into(),
                    position: [x, 90, z],
                })
                .unwrap();
            let mut world = World::new(if seed == 0 { "stone" } else { "terrain" }, &registry);
            for target in row["targets"].as_list().unwrap() {
                let target = target.as_compound().unwrap();
                let chunk = coords(target);
                if let Some(data) = target.get("blocks") {
                    let [left, front] = chunk.map(|c| c * 16);
                    for (index, &state) in ints(data).iter().enumerate() {
                        let i = i32::try_from(index).unwrap();
                        let at = [left + (i & 15), (i >> 8) - 64, front + ((i >> 4) & 15)];
                        world
                            .blocks
                            .insert(at, StateId::new(u16::try_from(state).unwrap()));
                    }
                }
                world.entries.get_mut().clear();
                world.spawns.clear();
                let mut random = schedule
                    .plan(seed, chunk, [], true)
                    .unwrap()
                    .entries()
                    .find(|e| e.id == start.structure())
                    .unwrap()
                    .random();
                igloos
                    .place_with(
                        &mut world,
                        chunk,
                        &start,
                        &mut progress,
                        &mut random,
                        World::handle,
                    )
                    .unwrap();
                let label = format!("{seed} {:?} -> {chunk:?}", start.chunk());
                world.check(target, &label, &mut random);
                assert_eq!(
                    progress.apply(&start),
                    *target["saved"].as_compound().unwrap(),
                    "{label}"
                );
                count += 1;
            }
        }
    }
    assert_eq!(count, 41);
}

fn ints(value: &Tag) -> &[i32] {
    let Tag::IntArray(array) = value else {
        panic!("expected int array")
    };
    array
}

fn stock() -> (DataPack, BlockRegistry, Compound) {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_TEMPLATE_BLOCKS").unwrap()).unwrap();
    (
        data,
        registry,
        decode(&bytes, Limits::default()).unwrap().root,
    )
}

struct World {
    mode: String,
    blocks: BTreeMap<Pos, StateId>,
    entries: RefCell<Vec<[i32; 5]>>,
    states: [StateId; 4],
    spawns: Vec<Compound>,
    loot: Option<i64>,
}

impl World {
    fn new(mode: &str, registry: &BlockRegistry) -> Self {
        Self {
            mode: mode.into(),
            blocks: BTreeMap::new(),
            entries: RefCell::default(),
            states: ["water", "lava", "stone", "air"].map(|id| registry.default_state(id).unwrap()),
            spawns: Vec::new(),
            loot: None,
        }
    }

    fn add(&self, code: i32, [x, y, z]: Pos, arg: i32) {
        self.entries.borrow_mut().push([code, x, y, z, arg]);
    }

    fn handle(&mut self, effect: Effect) -> Result<(), Error> {
        match effect {
            Effect::PoolEntity { .. } => panic!("unexpected pool entity"),
            Effect::Mansion { .. } => panic!("unexpected mansion resident"),
            Effect::Drowned(_) | Effect::Loot { .. } => panic!("unexpected marine marker"),
            Effect::FluidTick { at, state, delay } => {
                let code = if state == self.states[0] {
                    -1
                } else if state == self.states[1] {
                    -8
                } else {
                    return Err(Error::Effect(at));
                };
                self.add(code, at, i32::try_from(delay).unwrap());
            }
            Effect::BlockTick { at, delay, .. } => self.add(-2, at, i32::try_from(delay).unwrap()),
            Effect::Neighbors { at, state } => self.add(-6, at, i32::from(state.get())),
            Effect::BlockEntity { at, state, .. } => self.add(-4, at, i32::from(state.get())),
            Effect::Changed(at) => self.add(-4, at, i32::from(self.block(at).unwrap().get())),
            Effect::Entity { nbt, .. } => {
                let at = position(&nbt);
                self.add(-3, at, i32::try_from(self.spawns.len()).unwrap());
                self.spawns.push(*nbt);
            }
            Effect::IglooChest { at, loot_seed } => {
                self.add(-4, at, i32::from(self.block(at).unwrap().get()));
                self.loot = Some(loot_seed);
            }
        }
        Ok(())
    }

    fn check(&self, row: &Compound, label: &str, random: &mut Random) {
        let (expected, extra) = ints(&row["events"]).as_chunks::<5>();
        assert_eq!(extra, &[] as &[i32]);
        let events = self.entries.borrow();
        let mut entries = events.iter();
        for (i, want) in expected.iter().enumerate() {
            let found = entries
                .next()
                .unwrap_or_else(|| panic!("{label} missing {i} {want:?}"));
            // OreWorld exposes state and position only. JVM block update flags
            // stay in the private trace for diagnosis.
            let len = if want[0] >= 0 { 4 } else { 5 };
            assert_eq!(found[..len], want[..len], "{label} event {i}");
        }
        assert_eq!(entries.next(), None);
        assert_eq!(Some(random.count()), row["draws"].as_int());
        assert_eq!(Some(random.next_long()), row["next"].as_long());
        assert_eq!(self.loot, row.get("loot").and_then(Tag::as_long));
        let spawns = row["spawns"].as_list().unwrap();
        assert_eq!(self.spawns.len(), spawns.len());
        for (entity, expected) in self.spawns.iter().zip(spawns) {
            let expected = expected.as_compound().unwrap();
            assert_eq!(entity["id"], expected["id"]);
            assert_eq!(entity["Rotation"].as_list().unwrap()[0], expected["yaw"]);
            for (i, key) in ["x", "y", "z"].into_iter().enumerate() {
                assert_eq!(entity["Pos"].as_list().unwrap()[i], expected[key]);
            }
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "stock probes stay in normal world coordinates"
)]
fn position(nbt: &Compound) -> Pos {
    std::array::from_fn(|i| {
        if let Tag::Double(v) = nbt["Pos"].as_list().unwrap()[i] {
            v.floor() as i32
        } else {
            panic!("position")
        }
    })
}

impl PlacementContext for World {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        assert_eq!(source, HeightSource::WorldSurfaceWg);
        let height = if self.mode == "terrain" {
            (-64..320)
                .rev()
                .find(|&y| self.block([x, y, z]) != Some(self.states[3]))
                .map(|h| h + 1)?
        } else {
            68 + (x + 3 * z).rem_euclid(5)
        };
        self.add(-7, [x, height, z], 0);
        Some(height)
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        if let Some(&state) = self.blocks.get(&at) {
            return Some(state);
        }
        let index = match self.mode.as_str() {
            "water" => 0,
            "air" => 3,
            "pattern" => usize::try_from(at.into_iter().sum::<i32>().rem_euclid(4)).unwrap(),
            _ => 2,
        };
        Some(self.states[index])
    }
}

impl OreWorld for World {
    fn set_block(&mut self, at: Pos, id: StateId) -> Result<(), ores::Error> {
        self.blocks.insert(at, id);
        self.add(i32::from(id.get()), at, 0);
        Ok(())
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TEMPLATE_BLOCKS"]
fn stock_springs() {
    let (data, registry, doc) = stock();
    assert!(matches!(
        Prepared::load(&data, &registry, "missing/test"),
        Err(Error::MissingTemplate(_))
    ));
    assert!(matches!(
        Ignore::new(&registry, "example:unexpected", &[]),
        Err(Error::Processor(_))
    ));
    let rows = doc["springs"].as_list().unwrap();
    let ids: BTreeSet<_> = rows
        .iter()
        .map(|row| row.as_compound().unwrap()["id"].as_str().unwrap())
        .collect();
    let ids = Vec::from_iter(ids);
    let tables = Prepared::load_many(&data, &registry, &ids).unwrap();
    assert_eq!(rows.len(), 40);
    let solid: BTreeSet<_> = ints(&doc["solid"]).iter().copied().collect();
    let mut wrong = BTreeSet::new();
    for raw in 0..registry.state_count() {
        let state = StateId::new(u16::try_from(raw).unwrap());
        if tables[0].catalog.full(state).unwrap() != solid.contains(&i32::from(state.get())) {
            wrong.insert(registry.state(state).unwrap().name());
        }
    }
    assert_eq!(wrong, BTreeSet::new());
    for row in rows {
        let row = row.as_compound().unwrap();
        let id = row["id"].as_str().unwrap();
        let template = &tables[ids.binary_search(&id).unwrap()];
        let mode = row["mode"].as_str().unwrap();
        let rotation = match row["rotation"].as_int().unwrap() {
            0 => Rotation::None,
            1 => Rotation::Clockwise90,
            2 => Rotation::Clockwise180,
            3 => Rotation::Counterclockwise90,
            _ => panic!("rotation"),
        };
        let mut random = WorldgenRandom::new(Xoroshiro::new(-5189));
        let mut world = World::new(mode, &registry);
        assert!(
            template
                .place_feature(
                    &mut world,
                    [-37, 20, 9],
                    rotation,
                    &mut random,
                    World::handle
                )
                .unwrap()
        );
        world.check(row, &format!("{id} {mode}"), &mut random);
    }
}

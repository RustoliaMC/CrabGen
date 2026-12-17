use super::*;
use crate::{
    biomes::Biomes,
    decoration::{Decoration, PlacementContext},
    placement::Placements,
    portals::Portals,
};
use crabgen_nbt::{Limits, decode};
use std::{
    cell::{Cell, RefCell},
    env, fs,
    rc::Rc,
};

#[test]
fn missing_portal_field_is_a_typed_error() {
    assert!(matches!(
        text(&Compound::new(), "Mirror"),
        Err(Error::Field("Mirror"))
    ));
}

fn coords(tag: &Compound) -> [i32; 2] {
    ["x", "z"].map(|k| tag[k].as_int().unwrap())
}

fn numbers<const N: usize>(tag: &Tag) -> &[[i32; N]] {
    let Tag::IntArray(raw) = tag else {
        panic!("array")
    };
    let (rows, tail) = raw.as_chunks();
    assert_eq!(tail, &[] as &[i32]);
    rows
}

struct World<'a> {
    registry: &'a BlockRegistry,
    blocks: BTreeMap<Pos, StateId>,
    events: RefCell<Vec<[i32; 6]>>,
    loads: Vec<Compound>,
    draws: Rc<Cell<i32>>,
    base: i32,
    chunk: [i32; 2],
}

impl<'a> World<'a> {
    fn new(registry: &'a BlockRegistry, base: i32) -> Self {
        Self {
            registry,
            blocks: BTreeMap::new(),
            events: RefCell::default(),
            loads: Vec::new(),
            draws: Rc::default(),
            base,
            chunk: [0; 2],
        }
    }

    fn surface(&self, x: i32, z: i32) -> i32 {
        self.base + (3 * x + 5 * z).rem_euclid(9) - 3
    }

    fn check(&self, x: i32, z: i32) {
        assert!((x >> 4).abs_diff(self.chunk[0]) <= 1 && (z >> 4).abs_diff(self.chunk[1]) <= 1);
    }

    fn event(&self, [x, y, z]: Pos, code: i32, arg: i32) {
        self.events
            .borrow_mut()
            .push([x, y, z, code, arg, self.draws.get()]);
    }

    fn effect(&mut self, e: Effect) -> Result<(), Error> {
        match e {
            Effect::BlockEntity { at, state, nbt } => {
                assert_eq!(nbt["id"].as_str(), Some("minecraft:chest"));
                assert_eq!(self.blocks[&at], state);
                self.event(at, -4, i32::from(state.get()));
                self.draws.set(self.draws.get() + 2);
                self.loads.push(*nbt);
            }
            Effect::Changed(at) => self.event(at, -4, i32::from(self.blocks[&at].get())),
            Effect::Neighbors { at, state } => self.event(at, -6, i32::from(state.get())),
            Effect::FluidTick { at, state, delay } => {
                let code = match self.registry.state(state).unwrap().name() {
                    "minecraft:water" => -1,
                    "minecraft:lava" => -2,
                    _ => return Err(Error::Effect(at)),
                };
                self.event(at, code, i32::try_from(delay).unwrap());
            }
            Effect::BlockTick { at, state, delay } => self.event(
                at,
                -10 - i32::from(state.get()),
                i32::try_from(delay).unwrap(),
            ),
            _ => return Err(Error::Field("portal effect")),
        }
        Ok(())
    }

    fn compare(&self, target: &Compound, label: &str) {
        let expected = numbers::<6>(&target["events"])
            .iter()
            .filter(|e| {
                e[3] != -4
                    || self
                        .registry
                        .state(StateId::new(u16::try_from(e[4]).unwrap()))
                        .unwrap()
                        .name()
                        == "minecraft:chest"
            })
            .collect::<Vec<_>>();
        let actual = self.events.borrow();
        for (i, (found, want)) in actual.iter().zip(&expected).enumerate() {
            let mut entry = **want;
            if entry[3] >= 0 {
                entry[4] = 0;
            }
            assert_eq!(*found, entry, "{label} event {i}");
        }
        assert_eq!(actual.len(), expected.len(), "{label}");
        let expected = target["entities"]
            .as_list()
            .unwrap()
            .iter()
            .map(|v| v.as_compound().unwrap()["input"].as_compound().unwrap())
            .filter(|v| v["id"].as_str() == Some("minecraft:chest"))
            .collect::<Vec<_>>();
        assert_eq!(self.loads.iter().collect::<Vec<_>>(), expected);
    }

    fn run(
        &mut self,
        table: &RuinedPortalBlocks,
        start: &Generated,
        target: &Compound,
        mut random: Random,
    ) {
        self.events.get_mut().clear();
        self.loads.clear();
        self.draws.set(0);
        self.chunk = coords(target);
        let label = format!(
            "{} {:?} -> {:?}",
            start.structure(),
            start.chunk(),
            self.chunk
        );
        let expected = numbers::<2>(&target["draws"]);
        let mut check = random.clone();
        for &[width, value] in expected {
            let raw = check.next_high_bits() >> (32 - width);
            assert_eq!(raw.cast_signed(), value, "{label}");
        }
        let count = Rc::clone(&self.draws);
        let before = random.count();
        table
            .run(
                self,
                self.chunk,
                start,
                &mut random,
                World::effect,
                |width, now| {
                    let begin = usize::try_from(count.get()).unwrap();
                    let end = usize::try_from(now - before).unwrap();
                    let bits = &expected[begin..end];
                    if width == 26 {
                        assert_eq!(bits.len(), 2);
                        assert_eq!(bits[0][0], 26);
                        assert_eq!(bits[1][0], 27);
                    } else {
                        assert!(
                            !bits.is_empty() && bits.iter().all(|b| b[0] == i32::from(width)),
                            "{label} draw {begin}: {bits:?} vs {width}"
                        );
                    }
                    count.set(now - before);
                },
            )
            .unwrap();
        self.compare(target, &label);
        assert_eq!(self.draws.get(), random.count() - before);
        assert_eq!(usize::try_from(self.draws.get()).unwrap(), expected.len());
        assert_eq!(Some(random.next_long()), target["next"].as_long());
    }
}

impl PlacementContext for World<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        self.check(x, z);
        let (code, y) = match source {
            HeightSource::WorldSurfaceWg => (-8, self.surface(x, z) + 1),
            HeightSource::OceanFloorWg => (-7, self.surface(x, z)),
            HeightSource::Live(_) => panic!("live height"),
        };
        self.event([x, y, z], code, 0);
        Some(y)
    }
    fn block(&self, [x, y, z]: Pos) -> Option<StateId> {
        self.check(x, z);
        if let Some(state) = self.blocks.get(&[x, y, z]) {
            return Some(*state);
        }
        let name = if y > self.base + 4 {
            "air"
        } else {
            match (7 * x + 11 * y + 13 * z).rem_euclid(37) {
                0 => "bedrock",
                1 => "obsidian",
                2 => "cave_air",
                3 | 4 => "water",
                5 | 6 => "lava",
                7 => "sand",
                _ if y < self.surface(x, z) => "stone",
                _ => "air",
            }
        };
        self.registry.default_state(name)
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), crate::ores::Error> {
        self.check(at[0], at[2]);
        self.blocks.insert(at, state);
        self.event(at, i32::from(state.get()), 0);
        Ok(())
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_PORTAL_BLOCKS from RuinedPortalBlockVectors.java"]
fn stock_portals() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_PORTAL_BLOCKS").unwrap()).unwrap();
    let doc = decode(&bytes, Limits::default()).unwrap();
    let placements = Placements::overworld(&data).unwrap();
    let table = RuinedPortalBlocks::overworld(&data, &registry).unwrap();
    let slots = Decoration::overworld(&data).unwrap();
    let mut counts = (0, 0);
    for seed in [12345, 0] {
        let biomes = Biomes::overworld(&data, seed).unwrap();
        let starts = Portals::overworld(&data, &registry, seed, &biomes, &placements).unwrap();
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let Some(start) = starts.in_chunk(coords(row)).unwrap() else {
                assert!(!row.contains_key("tag"));
                continue;
            };
            assert_eq!(start.tag(), *row["tag"].as_compound().unwrap());
            let mut world = World::new(&registry, start.bounds().min[1]);
            for target in row["targets"].as_list().unwrap() {
                let target = target.as_compound().unwrap();
                let random = slots
                    .plan(seed, coords(target), [], true)
                    .unwrap()
                    .entries()
                    .find(|e| e.id == start.structure())
                    .unwrap()
                    .random();
                world.run(&table, &start, target, random);
                counts.1 += 1;
            }
            counts.0 += 1;
        }
    }
    assert_eq!(counts, (45, 70));
}

use super::*;
use crate::{
    decoration::{Decoration, PlacementContext},
    pieces::Pieces,
    starts::Start,
    template_entities,
};
use crabgen_nbt::{Limits, decode};
use std::{cell::RefCell, env, fs};

#[test]
fn invalid_boxes_are_rejected() {
    for bb in [
        vec![1; 5],
        vec![0, 0, 0, -1, 0, 0],
        vec![0, 0, 0, i32::MAX, 1, 1],
    ] {
        assert!(bounds(&Compound::from([("BB".into(), Tag::IntArray(bb))])).is_err());
    }
}

fn array(tag: &Tag) -> &[[i32; 4]] {
    let Tag::IntArray(values) = tag else {
        panic!("transcript");
    };
    let (rows, tail) = values.as_chunks();
    assert_eq!(tail, &[] as &[i32]);
    rows
}

fn coords(row: &Compound) -> [i32; 2] {
    ["x", "z"].map(|k| row[k].as_int().unwrap())
}

struct World<'a> {
    registry: &'a BlockRegistry,
    blocks: BTreeMap<Pos, StateId>,
    heights: BTreeMap<(i32, [i32; 2]), i32>,
    events: RefCell<Vec<[i32; 4]>>,
    loot: BTreeMap<Pos, Compound>,
    region: Xoroshiro,
}

impl<'a> World<'a> {
    fn new(row: &Compound, registry: &'a BlockRegistry) -> Self {
        let blocks = array(&row["initial"])
            .iter()
            .map(|&[state, x, y, z]| ([x, y, z], StateId::new(u16::try_from(state).unwrap())))
            .collect();
        Self {
            blocks,
            registry,
            heights: BTreeMap::new(),
            events: RefCell::default(),
            loot: BTreeMap::new(),
            region: Xoroshiro::new(0),
        }
    }
    fn begin(&mut self, target: &Compound) {
        self.events.get_mut().clear();
        self.region = Xoroshiro::new(target["region_seed"].as_long().unwrap());
        self.heights = array(&target["events"])
            .iter()
            .filter(|event| matches!(event[0], -1 | -2))
            .map(|&[code, x, h, z]| ((code, [x, z]), h))
            .collect();
    }
    fn handle(&mut self, effect: Effect) -> Result<(), Error> {
        match effect {
            Effect::Template(TemplateEffect::Loot {
                at: [x, y, z],
                table,
                loot_seed,
            }) => {
                self.events.get_mut().push([-3, x, y, z]);
                self.loot.insert(
                    [x, y, z],
                    template_entities::loot([x, y, z], table, loot_seed),
                );
            }
            Effect::Template(TemplateEffect::BlockEntity { at, state, nbt }) => {
                if nbt.contains_key("LootTable") {
                    self.events.get_mut().push([-3, at[0], at[1], at[2]]);
                }
                let saved =
                    template_entities::block(self.registry, at, state, Some(*nbt))?.unwrap();
                self.loot.insert(at, saved);
            }
            Effect::Mark([x, y, z]) => self.events.get_mut().push([-4, x, y, z]),
            Effect::Witch([x, y, z]) => {
                let _ = HutMob::witch(&mut self.region);
                self.events.get_mut().push([-5, x, y, z]);
            }
            Effect::Cat([x, y, z]) => {
                let _ = HutMob::cat(&mut self.region)?;
                self.events.get_mut().push([-6, x, y, z]);
            }
            _ => panic!("unexpected {effect:?}"),
        }
        Ok(())
    }
    fn check(&mut self, target: &Compound, random: &mut Random, label: &str) {
        let events = self.events.borrow();
        let reference = array(&target["events"]);
        for (i, (actual, expected)) in events.iter().zip(reference).enumerate() {
            assert_eq!(actual, expected, "{label} event {i}");
        }
        assert_eq!(events.len(), reference.len(), "{label}");
        let expected = target["loot"]
            .as_list()
            .unwrap()
            .iter()
            .map(|item| {
                let nbt = item.as_compound().unwrap();
                let at = ["x", "y", "z"].map(|k| nbt[k].as_int().unwrap());
                (at, nbt.clone())
            })
            .collect::<BTreeMap<_, _>>();
        assert_eq!(self.loot, expected, "{label}");
        assert_eq!(
            self.region.next_long(),
            target["region_next"].as_long().unwrap(),
            "{label} region"
        );
        assert_eq!(random.count(), target["draws"].as_int().unwrap(), "{label}");
        assert_eq!(
            random.next_long(),
            target["next"].as_long().unwrap(),
            "{label}"
        );
    }
}

impl PlacementContext for World<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        let code = match source {
            HeightSource::OceanFloorWg => -1,
            HeightSource::Live(crate::heightmaps::Kind::MotionBlockingNoLeaves) => -2,
            _ => panic!("unexpected height type"),
        };
        let y = *self.heights.get(&(code, [x, z]))?;
        self.events.borrow_mut().push([code, x, y, z]);
        Some(y)
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        self.blocks.get(&at).copied()
    }
}

impl ScatteredWorld for World<'_> {
    fn region_random(&mut self) -> &mut Xoroshiro {
        &mut self.region
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at: [i32; 3], state: StateId) -> Result<(), crate::ores::Error> {
        self.blocks.insert(at, state);
        self.loot.remove(&at);
        self.events
            .get_mut()
            .push([i32::from(state.get()), at[0], at[1], at[2]]);
        Ok(())
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_SCATTERED from ScatteredBlockVectors"]
fn stock_scattered_structures() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let schedule = Decoration::overworld(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_SCATTERED").unwrap()).unwrap();
    let doc = decode(&bytes, Limits::default()).unwrap();
    let mut totals = [0, 0, 0, 0];
    for seed in [0, 12345] {
        let pieces = Pieces::overworld(&data, &registry, seed).unwrap();
        let table = ScatteredBlocks::overworld(&data, &registry, seed).unwrap();
        let mut progress = Progress::default();
        for item in doc.root["rows"].as_list().unwrap() {
            let row = item.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let id = row["id"].as_str().unwrap();
            let [x, z] = coords(row).map(|c| c * 16 + 8);
            let start = pieces
                .generate(&Start {
                    set: format!("{id}s"),
                    structure: id.into(),
                    position: [x, 90, z],
                })
                .unwrap();
            assert_eq!(start.tag(), *row["before"].as_compound().unwrap());
            let mut world = World::new(row, &registry);
            for item in row["targets"].as_list().unwrap() {
                let target = item.as_compound().unwrap();
                let chunk = coords(target);
                let label = format!("{id} {:?} -> {chunk:?}", start.chunk());
                world.begin(target);
                let mut random = schedule
                    .plan(seed, chunk, [], true)
                    .unwrap()
                    .entries()
                    .find(|entry| entry.id == id)
                    .unwrap()
                    .random();
                table
                    .place_with(
                        &mut world,
                        chunk,
                        &start,
                        &mut progress,
                        &mut random,
                        World::handle,
                    )
                    .unwrap_or_else(|e| panic!("{label} {e:?}"));
                world.check(target, &mut random, &label);
                assert_eq!(
                    progress.apply(&start),
                    *target["saved"].as_compound().unwrap(),
                    "{label}"
                );
                totals[1] += 1;
            }
            totals[0] += 1;
            totals[2] += world.loot.len();
            totals[3] += usize::from(row["mode"].as_int() == Some(-1));
        }
    }
    assert_eq!(totals, [69, 108, 226, 8]);
}

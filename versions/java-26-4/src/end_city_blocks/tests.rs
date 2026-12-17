use super::*;
use crate::{
    decoration::{HeightSource, PlacementContext},
    end::{Terrain, Worker},
    end_city::Cities,
    template_entities,
};
use crabgen_nbt::{Limits, decode};
use std::{env, fs};

#[test]
fn ship_facing_follows_the_south_normal() {
    assert_eq!(Facing::ship(Rotation::None), Facing::South);
    assert_eq!(Facing::ship(Rotation::Clockwise90), Facing::West);
    assert_eq!(Facing::ship(Rotation::Clockwise180), Facing::North);
    assert_eq!(Facing::ship(Rotation::Counterclockwise90), Facing::East);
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
    blocks: BTreeMap<[i32; 2], Vec<StateId>>,
    events: Vec<[i32; 4]>,
    loot: BTreeMap<Pos, Compound>,
    frames: Vec<Facing>,
}

fn index([x, y, z]: Pos) -> usize {
    usize::try_from(256 * y + (z & 15) * 16 + (x & 15)).unwrap()
}

impl<'a> World<'a> {
    fn new(row: &Compound, registry: &'a BlockRegistry, worker: &mut Worker<'_>) -> Self {
        let mut blocks = BTreeMap::new();
        for &[state, x, y, z] in array(&row["initial"]) {
            let at = [x >> 4, z >> 4];
            let chunk = blocks
                .entry(at)
                .or_insert_with(|| worker.generate_terrain(at).unwrap().blocks);
            assert_eq!(i32::from(chunk[index([x, y, z])].get()), state);
        }
        Self {
            blocks,
            registry,
            events: Vec::new(),
            frames: Vec::new(),
            loot: BTreeMap::new(),
        }
    }

    fn handle(&mut self, effect: Effect) -> Result<(), Error> {
        let (code, [x, y, z]) = match effect {
            Effect::Template(TemplateEffect::Loot {
                at,
                table,
                loot_seed,
            }) => {
                self.loot
                    .insert(at, template_entities::loot(at, table, loot_seed));
                (-3, at)
            }
            Effect::Template(TemplateEffect::BlockEntity { at, state, nbt }) => {
                let saved =
                    template_entities::block(self.registry, at, state, Some(*nbt))?.unwrap();
                self.loot.insert(at, saved);
                (-3, at)
            }
            Effect::Template(TemplateEffect::Neighbors { at, .. }) => (-2, at),
            Effect::Template(TemplateEffect::Changed(at)) => (-3, at),
            Effect::Shulker(at) => (-5, at),
            Effect::Elytra { at, facing } => {
                self.frames.push(facing);
                (-6, at)
            }
            _ => panic!("unexpected {effect:?}"),
        };
        self.events.push([code, x, y, z]);
        Ok(())
    }

    fn check(&mut self, target: &Compound, random: &mut Random, before: i32) {
        let pos = coords(target);
        let reference = array(&target["events"]);
        for (i, (actual, expected)) in self.events.iter().zip(reference).enumerate() {
            assert_eq!(actual, expected, "{pos:?} event {i}");
        }
        assert_eq!(self.events.len(), reference.len(), "{pos:?}");
        self.events.clear();
        let expected = target["loot"].as_list().unwrap();
        for item in expected {
            let nbt = item.as_compound().unwrap();
            let at = ["x", "y", "z"].map(|k| nbt[k].as_int().unwrap());
            assert_eq!(self.loot.remove(&at).as_ref(), Some(nbt), "{at:?}");
        }
        assert!(self.loot.is_empty());
        let mut frames = self.frames.drain(..);
        for item in target["residents"].as_list().unwrap() {
            let saved = item.as_compound().unwrap()["saved"].as_compound().unwrap();
            if let Some(facing) = saved.get("Facing") {
                assert_eq!(
                    frames.next(),
                    Some(match facing.as_byte().unwrap() {
                        2 => Facing::North,
                        3 => Facing::South,
                        4 => Facing::West,
                        5 => Facing::East,
                        _ => panic!("unknown facing"),
                    })
                );
            }
        }
        assert!(frames.next().is_none());
        let mut region = Xoroshiro::new(target["region_seed"].as_long().unwrap());
        assert_eq!(
            region.next_long(),
            target["region_next"].as_long().unwrap(),
            "{pos:?} region"
        );
        assert_eq!(
            random.count() - before,
            target["draws"].as_int().unwrap(),
            "{pos:?}"
        );
        assert_eq!(
            random.next_long(),
            target["next"].as_long().unwrap(),
            "{pos:?}"
        );
    }
}

impl PlacementContext for World<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        self.blocks
            .get(&[at[0] >> 4, at[2] >> 4])?
            .get(index(at))
            .copied()
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), crate::ores::Error> {
        self.blocks.get_mut(&[at[0] >> 4, at[2] >> 4]).unwrap()[index(at)] = state;
        self.loot.remove(&at);
        self.events
            .push([i32::from(state.get()), at[0], at[1], at[2]]);
        Ok(())
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_END_CITY_BLOCKS from EndCityBlockVectors"]
fn stock_end_city_blocks() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_END_CITY_BLOCKS").unwrap()).unwrap();
    let doc = decode(&bytes, Limits::default()).unwrap();
    let terrain = Terrain::new(&data, 0).unwrap();
    let cities = Cities::new(&data, &terrain).unwrap();
    let table = CityBlocks::new(&data, terrain.blocks()).unwrap();
    let mut worker = terrain.worker();
    let mut totals = [0, 0, 0, 0];
    for item in doc.root["rows"].as_list().unwrap() {
        let row = item.as_compound().unwrap();
        let start = cities.generate(&mut worker, coords(row)).unwrap().unwrap();
        assert_eq!(Some(&start.tag()), row["before"].as_compound());
        let mut world = World::new(row, terrain.blocks(), &mut worker);
        for item in row["targets"].as_list().unwrap() {
            let target = item.as_compound().unwrap();
            let pos = coords(target);
            let mut random = Random::new(Xoroshiro::new(0));
            let seed = random.set_decoration_seed(
                row["seed"].as_long().unwrap(),
                pos[0] * 16,
                pos[1] * 16,
            );
            random.set_feature_seed(
                seed,
                row["index"].as_int().unwrap(),
                row["step"].as_int().unwrap(),
            );
            let before = random.count();
            table
                .place_with(&mut world, pos, &start, &mut random, World::handle)
                .unwrap();
            totals[0] += 1;
            totals[1] += world.events.len();
            totals[2] += world.loot.len();
            totals[3] += world.frames.len();
            world.check(target, &mut random, before);
        }
    }
    assert_eq!(totals, [163, 196_611, 108, 4]);
}

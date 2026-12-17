use super::*;
use crate::{
    decoration::{Decoration, HeightSource, PlacementContext},
    pieces::Pieces,
    starts::Start,
};
use crabgen_nbt::{Compound, Limits, decode};
use std::{env, fs};

fn coords(values: &Compound) -> [i32; 2] {
    ["x", "z"].map(|k| values[k].as_int().unwrap())
}

fn ints(tag: &Tag) -> &[i32] {
    let Tag::IntArray(values) = tag else {
        panic!("expected int array")
    };
    values
}

struct World {
    chunk: [i32; 2],
    blocks: Vec<StateId>,
    events: Vec<i32>,
}

impl World {
    fn new(registry: &BlockRegistry, mode: &str, target: &Compound) -> Self {
        let state = |name| registry.default_state(name).unwrap();
        let ice = [
            "water",
            "ice",
            "packed_ice",
            "blue_ice",
            "lava",
            "seagrass",
            "tall_seagrass",
            "glow_lichen",
            "stone",
        ]
        .map(state);
        let stone = state("stone");
        let air = state("air");
        let water = state("water");
        let blocks = (0..129 * 256)
            .map(|i| match mode {
                "terrain" => StateId::new(u16::try_from(ints(&target["blocks"])[i]).unwrap()),
                "ice" => ice[i % ice.len()],
                "void" => air,
                "ocean" => match i >> 8 {
                    ..=92 => stone,
                    93..=126 => water,
                    _ => air,
                },
                "stone" => stone,
                _ => panic!("unknown terrain"),
            })
            .collect();
        Self {
            chunk: coords(target),
            blocks,
            events: Vec::new(),
        }
    }

    fn index(&self, [x, y, z]: Pos) -> usize {
        assert_eq!([x >> 4, z >> 4], self.chunk);
        usize::try_from((y + 64) * 256 + (z & 15) * 16 + (x & 15)).unwrap()
    }

    fn event(&mut self, code: i32, at: Pos) {
        let pos = i32::try_from(self.index(at)).unwrap();
        self.events.push((code << 16) | pos);
    }
}

impl PlacementContext for World {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        Some(self.blocks[self.index(at)])
    }
}

impl OreWorld for World {
    fn set_block(&mut self, at: Pos, id: StateId) -> Result<(), ores::Error> {
        self.event(i32::from(id.get()), at);
        let i = self.index(at);
        self.blocks[i] = id;
        Ok(())
    }
}

fn geometry(plan: &Plan, frame: Frame, expected: &[Tag]) {
    for (i, (room, want)) in plan.rooms.iter().zip(expected).enumerate() {
        let id = match room.kind {
            Kind::Core => "omcr",
            Kind::Entry => "omentry",
            Kind::Simple(_) => "omsimple",
            Kind::Sponge => "omsimplet",
            Kind::Wide => "omdxr",
            Kind::Tall => "omdyr",
            Kind::Deep => "omdzr",
            Kind::WideTall => "omdxyr",
            Kind::DeepTall => "omdyzr",
            Kind::Penthouse => "ompenthouse",
            Kind::Wing(_) => "omwr",
        };
        let want = want.as_compound().unwrap();
        assert_eq!(
            want["id"].as_str().unwrap(),
            format!("minecraft:{id}"),
            "room {i}, {room:?}"
        );
        let lo = frame.world(room.origin);
        let hi = frame.world(std::array::from_fn(|j| room.origin[j] + room.size[j] - 1));
        let bounds: [i32; 6] = std::array::from_fn(|j| {
            if j < 3 {
                lo[j].min(hi[j])
            } else {
                lo[j - 3].max(hi[j - 3])
            }
        });
        assert_eq!(ints(&want["BB"]), bounds, "room {i}, {room:?}");
    }
    assert_eq!(plan.rooms.len(), expected.len());
}

fn decode_event(value: i32) -> (i32, Pos) {
    (
        value >> 16,
        [value & 15, ((value >> 8) & 255) - 64, (value >> 4) & 15],
    )
}

fn compare(
    start: &Generated,
    target: &Compound,
    mut world: World,
    table: &MonumentBlocks,
    mut random: Random,
) {
    let chunk = world.chunk;
    let owner = start.chunk();
    table
        .place_with(&mut world, chunk, start, &mut random, |world, effect| {
            match effect {
                Effect::WaterTick(at) => world.event(-2, at),
                Effect::ElderGuardian(at) => world.event(-1, at),
            }
            Ok(())
        })
        .unwrap();
    let expected = ints(&target["events"]);
    for (i, (&actual, &want)) in world.events.iter().zip(expected).enumerate() {
        assert_eq!(
            decode_event(actual),
            decode_event(want),
            "{owner:?} {chunk:?} event {i}"
        );
    }
    assert_eq!(world.events.len(), expected.len(), "{owner:?} {chunk:?}");
    assert_eq!(target["draws"].as_int(), Some(random.count()));
    assert_eq!(target["next"].as_long(), Some(random.next_long()));
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_MONUMENT_BLOCKS from MonumentBlockVectors.java"]
fn stock_monuments() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let schedule = Decoration::overworld(&data).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_MONUMENT_BLOCKS").unwrap()).unwrap();
    let doc = decode(&bytes, Limits::default()).unwrap();
    let mut counts = (0, 0, 0);
    for seed in [12345, 0] {
        let table = MonumentBlocks::overworld(&data, &registry, seed).unwrap();
        let layouts = Pieces::overworld(&data, &registry, seed).unwrap();
        for row in doc.root["rows"].as_list().unwrap() {
            let row = row.as_compound().unwrap();
            if row["seed"].as_long() != Some(seed) {
                continue;
            }
            let owner = coords(row);
            let mode = row["mode"].as_str().unwrap();
            let [x, z] = owner.map(|c| c * 16 + 8);
            let start = layouts
                .generate(&Start {
                    set: "minecraft:ocean_monuments".into(),
                    structure: "minecraft:monument".into(),
                    position: [x, 39, z],
                })
                .unwrap();
            let frame = Frame::new(&start).unwrap();
            assert_eq!(Some(frame.direction), row["direction"].as_int());
            let plan = Plan::new(seed, owner).unwrap();
            geometry(&plan, frame, row["rooms"].as_list().unwrap());
            counts.0 += plan.rooms.len();
            for target in row["targets"].as_list().unwrap() {
                let target = target.as_compound().unwrap();
                let world = World::new(&registry, mode, target);
                let entry = schedule
                    .plan(seed, world.chunk, [], true)
                    .unwrap()
                    .entries()
                    .find(|e| e.id == start.structure())
                    .unwrap();
                compare(&start, target, world, &table, entry.random());
                counts.1 += 1;
                counts.2 += ints(&target["events"]).len();
            }
        }
    }
    assert_eq!(counts, (329, 176, 1_567_880));
}

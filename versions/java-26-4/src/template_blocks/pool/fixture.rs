//! Controlled settlement and relic placement world shared with the JVM probe.
use super::*;
use crate::{
    decoration::{HeightSource, PlacementContext},
    template_blocks::Effect,
};
use crabgen_data::blocks::StateId;
use crabgen_worldgen::random::RandomSource;

pub(crate) struct World {
    chunk: [i32; 2],
    blocks: BTreeMap<Pos, StateId>,
    initial: [StateId; 5],
    nether: Option<[StateId; 3]>,
    pub(crate) protected: Option<StateId>,
    events: Vec<[i32; 5]>,
    loads: Vec<(Pos, StateId, Compound)>,
    mobs: Vec<Tag>,
    features: Vec<Tag>,
}

impl World {
    pub(crate) fn new(registry: &BlockRegistry) -> Self {
        let initial = ["air", "dirt", "ice", "grass_block", "water"]
            .map(|id| registry.default_state(id).unwrap());
        Self {
            chunk: [0; 2],
            blocks: BTreeMap::new(),
            initial,
            nether: None,
            protected: None,
            events: Vec::new(),
            loads: Vec::new(),
            mobs: Vec::new(),
            features: Vec::new(),
        }
    }

    pub(crate) fn nether(registry: &BlockRegistry) -> Self {
        let floor = ["lava", "netherrack", "air"].map(|id| registry.default_state(id).unwrap());
        Self {
            nether: Some(floor),
            ..Self::new(registry)
        }
    }

    pub(crate) fn prepare(&mut self, chunk: [i32; 2]) {
        self.chunk = chunk;
        self.events.clear();
        self.loads.clear();
        self.features.clear();
        self.mobs.clear();
    }

    fn event(&mut self, [x, y, z]: Pos, code: i32, arg: i32) {
        self.events.push([x, y, z, code, arg]);
    }

    pub(crate) fn effect(&mut self, effect: Effect) -> Result<(), Error> {
        match effect {
            Effect::BlockEntity { at, state, nbt } => {
                assert_eq!(self.blocks[&at], state);
                self.event(at, -4, i32::from(state.get()));
                self.loads.push((at, state, *nbt));
            }
            Effect::Changed(at) => self.event(at, -4, i32::from(self.blocks[&at].get())),
            Effect::FluidTick { at, state, delay } => {
                assert_eq!(state, self.initial[4]);
                self.event(at, -1, i32::try_from(delay).unwrap());
            }
            Effect::PoolEntity {
                anchor,
                nbt,
                finalize,
            } => self.mob(anchor, &nbt, finalize),
            _ => return Err(Error::Field("settlement effect")),
        }
        Ok(())
    }

    fn mob(&mut self, anchor: Pos, nbt: &Compound, finalize: bool) {
        assert!(!nbt.contains_key("UUID"));
        if let Some(at) = nbt.get("block_pos") {
            assert_eq!(*at, Tag::IntArray(anchor.to_vec()));
        }
        let position = nbt["Pos"].as_list().unwrap();
        // A camel's clipping anchor is distinct from the block containing
        // its transformed fractional position.
        self.event(
            containing(position),
            -3,
            i32::try_from(self.mobs.len()).unwrap(),
        );
        let rotation = nbt["Rotation"].as_list().unwrap();
        self.mobs.push(Tag::Compound(Compound::from([
            ("id".into(), nbt["id"].clone()),
            ("x".into(), position[0].clone()),
            ("y".into(), position[1].clone()),
            ("z".into(), position[2].clone()),
            ("yaw".into(), rotation[0].clone()),
            ("pitch".into(), rotation[1].clone()),
            ("finalize".into(), Tag::Byte(i8::from(finalize))),
        ])));
    }

    pub(crate) fn feature(&mut self, id: &str, at: Pos, rng: &mut Random) -> Result<(), Error> {
        let index =
            i32::try_from(self.features.len()).map_err(|_| Error::Field("feature index"))?;
        self.event(at, -5, index);
        self.features.push(Tag::Compound(Compound::from([
            ("id".into(), Tag::String(id.into())),
            ("draw".into(), Tag::Int(rng.next_int())),
        ])));
        Ok(())
    }

    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.events.len(), self.loads.len())
    }

    pub(crate) fn verify(&self, target: &Compound, random: &mut Random) {
        let Tag::IntArray(trace) = &target["events"] else {
            panic!("events")
        };
        let (expected, tail) = trace.as_chunks::<5>();
        assert_eq!(tail, &[] as &[i32]);
        for (i, (found, want)) in self.events.iter().zip(expected).enumerate() {
            let end = if want[3] >= 0 { 4 } else { 5 };
            assert_eq!(found[..end], want[..end], "{:?} event {i}", self.chunk);
        }
        assert_eq!(self.events.len(), expected.len(), "{:?}", self.chunk);
        let entities = target["entities"].as_list().unwrap();
        assert_eq!(self.loads.len(), entities.len());
        for ((at, state, raw), record) in self.loads.iter().zip(entities) {
            let record = record.as_compound().unwrap();
            assert_eq!(record["at"], Tag::IntArray(at.to_vec()));
            assert_eq!(record["state"].as_int(), Some(i32::from(state.get())));
            assert_eq!(record["input"].as_compound(), Some(raw), "{at:?}");
        }
        assert_eq!(
            self.mobs,
            target["mobs"].as_list().unwrap(),
            "{:?}",
            self.chunk
        );
        assert_eq!(
            self.features,
            target["features"].as_list().unwrap(),
            "{:?}",
            self.chunk
        );
        assert_eq!(Some(random.count()), target["draws"].as_int());
        assert_eq!(Some(random.next_long()), target["next"].as_long());
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "finite pilot coordinates fit in i32"
)]
fn containing(position: &[Tag]) -> Pos {
    std::array::from_fn(|i| {
        let Tag::Double(v) = position[i] else {
            panic!("position")
        };
        v.floor() as i32
    })
}

impl PlacementContext for World {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        assert_eq!(source, HeightSource::WorldSurfaceWg);
        assert_eq!(self.chunk, [x >> 4, z >> 4]);
        Some(66 + (x + 3 * z).rem_euclid(7))
    }
    fn block(&self, [x, y, z]: Pos) -> Option<StateId> {
        assert!((x >> 4).abs_diff(self.chunk[0]) <= 1 && (z >> 4).abs_diff(self.chunk[1]) <= 1);
        if let Some([lava, rock, air]) = self.nether {
            return self.blocks.get(&[x, y, z]).copied().or(Some(match y {
                ..32 => lava,
                32..55 => rock,
                _ => air,
            }));
        }
        let index = match (3 * x + 7 * y + 11 * z).rem_euclid(17) {
            0 => 2,
            1 => 3,
            2..=4 => 4,
            5 if self.protected.is_some() => {
                return self.blocks.get(&[x, y, z]).copied().or(self.protected);
            }
            _ => usize::from(y < 70),
        };
        Some(*self.blocks.get(&[x, y, z]).unwrap_or(&self.initial[index]))
    }
}

impl OreWorld for World {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), crate::ores::Error> {
        assert_eq!(self.chunk, [at[0] >> 4, at[2] >> 4]);
        self.blocks.insert(at, state);
        self.event(at, i32::from(state.get()), 0);
        Ok(())
    }
}
pub(crate) fn coords(tag: &Compound) -> [i32; 2] {
    ["x", "z"].map(|k| tag[k].as_int().unwrap())
}

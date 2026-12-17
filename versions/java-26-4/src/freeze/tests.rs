mod replay;

use super::*;
use crate::decoration::PlacementContext;

#[derive(Debug)]
struct Column<'a> {
    y: i32,
    biome: &'a str,
    states: [StateId; 2],
    lights: [u8; 2],
    writes: Vec<(Pos, StateId)>,
}

impl PlacementContext for Column<'_> {
    fn biome(&self, [_, y, _]: Pos) -> Option<&str> {
        (y == self.y).then_some(self.biome)
    }
    fn height(&self, source: HeightSource, _: [i32; 2]) -> Option<i32> {
        (source == HeightSource::Live(Kind::MotionBlocking)).then_some(self.y)
    }
    fn block(&self, [_, y, _]: Pos) -> Option<StateId> {
        self.states
            .get(usize::try_from(y - self.y + 1).ok()?)
            .copied()
    }
}

impl OreWorld for Column<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        let i = usize::try_from(at[1] - self.y + 1).unwrap();
        self.states[i] = state;
        self.writes.push((at, state));
        Ok(())
    }
}

impl FreezeWorld for Column<'_> {
    fn block_light(&self, [_, y, _]: Pos) -> Option<u8> {
        self.lights
            .get(usize::try_from(y - self.y + 1).ok()?)
            .copied()
    }
}

const AIR: StateId = StateId::new(0);
const WATER: StateId = StateId::new(1);
const ICE: StateId = StateId::new(2);
const SNOW: StateId = StateId::new(3);
const GRASS: StateId = StateId::new(4);
const WHITE: StateId = StateId::new(5);

fn fixture() -> (Freeze, Column<'static>) {
    let plain = State {
        replaceable: false,
        supports_snow: false,
        snowy: None,
    };
    let snowable = State {
        replaceable: true,
        ..plain
    };
    let grass = State {
        supports_snow: true,
        snowy: Some(WHITE),
        ..plain
    };
    let cold = Climate {
        base: 0.0,
        frozen: false,
        precipitation: true,
    };
    let feature = Freeze {
        temperature: Temperature::new().unwrap(),
        climates: BTreeMap::from([
            ("cold".to_string(), cold),
            (
                "dry".to_string(),
                Climate {
                    precipitation: false,
                    ..cold
                },
            ),
            ("warm".to_string(), Climate { base: 0.15, ..cold }),
        ]),
        states: Box::new([snowable, plain, plain, snowable, grass, grass]),
        water: WATER,
        ice: ICE,
        snow: SNOW,
    };
    let column = Column {
        y: 63,
        biome: "cold",
        states: [WATER, AIR],
        lights: [0, 0],
        writes: Vec::new(),
    };
    (feature, column)
}

#[test]
fn water_freezes_independently_of_precipitation_and_blocks_snow() {
    let (feature, mut world) = fixture();
    world.biome = "warm";
    feature.column(&mut world, 9, -1).unwrap();
    assert_eq!(world.writes, []);
    world.biome = "dry";
    world.lights[0] = 10;
    feature.column(&mut world, 9, -1).unwrap();
    assert_eq!(world.writes, []);
    world.lights[0] = 9;
    feature.column(&mut world, 9, -1).unwrap();
    assert_eq!(world.writes, [([9, 62, -1], ICE)]);
    world.biome = "cold";
    feature.column(&mut world, 9, -1).unwrap();
    assert_eq!(world.states, [ICE, AIR]);
}

#[test]
fn snow_precedes_the_snowy_property_and_same_state_writes_are_preserved() {
    let (feature, mut world) = fixture();
    world.states = [GRASS, AIR];
    world.lights[1] = 10;
    feature.column(&mut world, 0, 0).unwrap();
    assert_eq!(world.writes, []);
    world.lights[1] = 9;
    for _ in 0..2 {
        feature.column(&mut world, 0, 0).unwrap();
    }
    let pair = [([0, 63, 0], SNOW), ([0, 62, 0], WHITE)];
    assert_eq!(world.writes, pair.repeat(2));
    world.biome = "dry";
    feature.column(&mut world, 0, 0).unwrap();
    assert_eq!(world.writes.len(), 4);
}

#[test]
fn invalid_inputs_do_not_skip_the_column() {
    let (feature, mut world) = fixture();
    assert!(matches!(
        feature.place(&mut world, [i32::MAX, 4, 0]),
        Err(Error::Origin(_))
    ));
    world.y = 321;
    assert!(matches!(
        feature.column(&mut world, 0, 0),
        Err(Error::Height(_))
    ));
    world.y = -64;
    world.lights[1] = 16;
    assert!(matches!(
        feature.column(&mut world, 0, 0),
        Err(Error::Light(_))
    ));
    world.y = 320;
    feature.column(&mut world, 0, 0).unwrap();
    assert_eq!(world.writes, [([0, 319, 0], ICE)]);
    world.states[0] = StateId::new(99);
    assert!(matches!(
        feature.column(&mut world, 0, 0),
        Err(Error::Read(_))
    ));
}

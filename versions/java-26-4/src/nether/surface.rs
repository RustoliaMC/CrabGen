//! Compile Nether material references once. All seven noise inputs are
//! constant within a column. Positional gradients still sample per block.

mod compile;

use super::{BiomeId, Biomes, BlockRegistry, Error, StateId, profile};
use crabgen_data::DataPack;
use crabgen_worldgen::{
    noise::NormalNoise,
    random::{LegacyFactory, LegacyRandom, PositionalRandom, RandomSource},
};

const NOISES: [&str; 7] = [
    "minecraft:surface",
    "minecraft:nether_state_selector",
    "minecraft:patch",
    "minecraft:soul_sand_layer",
    "minecraft:gravel_layer",
    "minecraft:netherrack",
    "minecraft:nether_wart",
];

#[derive(Debug)]
pub(super) struct Materials {
    random: LegacyFactory,
    noises: Vec<NormalNoise>,
    root: Rule,
}

#[derive(Debug)]
enum Rule {
    Block(StateId),
    If(Condition, Box<Rule>),
    Sequence(Vec<Rule>),
}

#[derive(Debug)]
enum Condition {
    Not(Box<Condition>),
    Biome(BiomeId),
    Hole,
    Noise {
        index: usize,
        min: f64,
        max: f64,
    },
    Stone {
        ceiling: bool,
        surface: bool,
    },
    Height {
        level: i32,
        stone: bool,
    },
    Gradient {
        random: LegacyFactory,
        bottom: i32,
        top: i32,
    },
}

pub(super) struct Samples {
    pub depth: i32,
    pub noises: [f32; NOISES.len()],
}

#[derive(Clone, Copy)]
pub(super) struct Solid {
    pub at: [i32; 3],
    pub biome: BiomeId,
    pub above: i32,
    pub below: i32,
}

impl Materials {
    pub(super) fn new(
        data: &DataPack,
        seed: i64,
        blocks: &BlockRegistry,
        biomes: &Biomes,
    ) -> Result<Self, Error> {
        let random = LegacyRandom::new(seed).fork_positional();
        let noises = NOISES
            .iter()
            .map(|name| profile::noise(data, name, profile::Source::Surface(random.by_name(name))))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            random,
            noises,
            root: compile::nether(data, blocks, biomes, random)?,
        })
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Java narrows the double surface depth toward zero"
    )]
    pub(super) fn samples(&self, x: i32, z: i32) -> Samples {
        let noises = std::array::from_fn(|i| self.noises[i].sample_2d(f64::from(x), f64::from(z)));
        let jitter = self.random.at(x, 0, z).next_double();
        let depth = (f64::from(noises[0]) * 2.75 + 3.0 + jitter * 0.25) as i32;
        Samples { depth, noises }
    }

    pub(super) fn state(&self, samples: &Samples, block: Solid) -> Result<StateId, Error> {
        self.root
            .apply(samples, block)
            .ok_or(Error::Material(block.at))
    }
}

impl Rule {
    fn apply(&self, samples: &Samples, block: Solid) -> Option<StateId> {
        match self {
            Self::Block(state) => Some(*state),
            Self::If(condition, rule) => {
                if condition.test(samples, block) {
                    rule.apply(samples, block)
                } else {
                    None
                }
            }
            Self::Sequence(rules) => rules.iter().find_map(|rule| rule.apply(samples, block)),
        }
    }
}

impl Condition {
    fn test(&self, samples: &Samples, block: Solid) -> bool {
        let [x, y, z] = block.at;
        match self {
            Self::Not(condition) => !condition.test(samples, block),
            Self::Biome(id) => *id == block.biome,
            Self::Hole => samples.depth <= 0,
            Self::Noise { index, min, max } => {
                (*min..=*max).contains(&f64::from(samples.noises[*index]))
            }
            Self::Stone { ceiling, surface } => {
                let depth = if *ceiling { block.below } else { block.above };
                depth <= 1 + if *surface { samples.depth } else { 0 }
            }
            Self::Height { level, stone } => y + if *stone { block.above } else { 0 } >= *level,
            Self::Gradient {
                random,
                bottom,
                top,
            } => {
                if y <= *bottom {
                    return true;
                }
                if y >= *top {
                    return false;
                }
                let chance = 1.0 - f64::from(y - bottom) / f64::from(top - bottom);
                f64::from(random.at(x, y, z).next_float()) < chance
            }
        }
    }
}

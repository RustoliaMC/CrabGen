//! A compiled normal Overworld material tree. Resolve names at world setup
//! and preserve first-successful-rule order for each solid block.

mod compile;

use crate::{
    biomes::{BiomeId, Biomes},
    density::{self, Id, Sampler},
    surface::{self, Surface},
    veins::{Material, OreVeins},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::{
    noise::NormalNoise,
    random::{PositionalRandom, RandomSource, XoroshiroFactory},
};
use std::cell::Cell;

/// Failures while preparing material rules for a world.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A material reference was absent from this profile.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Could not prepare a density function.
    #[error(transparent)]
    Density(#[from] density::Error),
    /// Could not prepare the surface.
    #[error(transparent)]
    Surface(#[from] surface::Error),
    /// Invalid material parameter.
    #[error("Invalid material parameter {0}")]
    Field(&'static str),
    /// Unknown rule, block, density or biome.
    #[error("Unsupported material definition {0}")]
    Unsupported(String),
    /// An invalid rule graph cannot be resolved.
    #[error("Material nesting exceeds the supported profile")]
    TooDeep,
    /// The pinned normal Overworld must select a state for every solid.
    #[error("Missing material for solid block at {0:?}")]
    NoMaterial([i32; 3]),
}

#[derive(Debug)]
pub(crate) struct Materials {
    root: Rule,
    surface: Surface,
    veins: OreVeins,
    noises: Vec<NormalNoise>,
}

#[derive(Debug)]
enum Rule {
    Block(StateId),
    Bands,
    Sequence(Vec<Rule>),
    If(Condition, Box<Rule>),
    Vein {
        density: Id,
        richness: Id,
        gap: Id,
        ore: StateId,
        raw: StateId,
        filler: StateId,
    },
}

#[derive(Debug)]
enum Condition {
    Above,
    Biome(Vec<BiomeId>),
    Not(Box<Condition>),
    Hole,
    Steep,
    Noise {
        index: usize,
        volumetric: bool,
        min: f64,
        max: f64,
    },
    Stone {
        ceiling: bool,
        offset: i32,
        surface: bool,
        secondary: i32,
    },
    Height {
        anchor: Anchor,
        multiplier: i32,
        stone: bool,
    },
    Gradient {
        random: XoroshiroFactory,
        bottom: i32,
        top: i32,
    },
}

#[derive(Debug, Clone, Copy)]
enum Anchor {
    Absolute(i32),
    Water(i32),
}

/// The rule context below belongs to one X/Z column only.
pub(crate) struct Column<'a> {
    materials: &'a Materials,
    sampler: &'a Sampler<'a>,
    gradient: [i32; 2],
    depth: i32,
    pub(crate) minimum: i32,
    secondary: f64,
    cache: &'a [Cell<Option<f64>>],
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Solid {
    pub at: [i32; 3],
    pub biome: BiomeId,
    pub water: Option<i32>,
    pub above: i32,
    pub below: i32,
}

impl Materials {
    pub(crate) fn new(
        seed: i64,
        biomes: &Biomes,
        data: &DataPack,
        registry: &BlockRegistry,
    ) -> Result<Self, Error> {
        let (root, noises) = compile::overworld(seed, biomes, data, registry)?;
        Ok(Self {
            root,
            surface: Surface::new(seed, biomes.router(), data, registry)?,
            veins: OreVeins::new(seed),
            noises,
        })
    }

    pub(crate) fn cache(&self) -> Vec<Cell<Option<f64>>> {
        vec![Cell::new(None); self.noises.len()]
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Vanilla floors the bounded preliminary surface to block Y"
    )]
    pub(crate) fn column<'a>(
        &'a self,
        sampler: &'a Sampler<'a>,
        [x, z]: [i32; 2],
        gradient: [i32; 2],
        cache: &'a mut [Cell<Option<f64>>],
    ) -> Column<'a> {
        cache.fill(Cell::new(None));
        let depth = self.surface.depth(x, z);
        let minimum = sampler.surface([x, 0, z]).floor() as i32 + depth - 8;
        Column {
            materials: self,
            sampler,
            gradient,
            depth,
            minimum,
            secondary: self.surface.secondary(x, z),
            cache,
        }
    }
}

impl Column<'_> {
    pub(crate) fn state(&self, block: Solid) -> Result<StateId, Error> {
        self.evaluate(&self.materials.root, block)
            .ok_or(Error::NoMaterial(block.at))
    }

    fn evaluate(&self, rule: &Rule, block: Solid) -> Option<StateId> {
        match rule {
            Rule::Block(id) => Some(*id),
            Rule::Bands => Some(self.materials.surface.bandlands(block.at)),
            Rule::Sequence(rules) => rules.iter().find_map(|r| self.evaluate(r, block)),
            Rule::If(test, next) => {
                if self.matches(test, block) {
                    self.evaluate(next, block)
                } else {
                    None
                }
            }
            Rule::Vein {
                density,
                richness,
                gap,
                ore,
                raw,
                filler,
            } => {
                let sample = |id| self.sampler.eval(id, block.at);
                let material =
                    self.materials
                        .veins
                        .material_with(block.at, sample(*density), || {
                            (sample(*richness), sample(*gap))
                        })?;
                Some(match material {
                    Material::CopperOre | Material::DeepslateIronOre => *ore,
                    Material::RawCopperBlock | Material::RawIronBlock => *raw,
                    Material::Granite | Material::Tuff => *filler,
                })
            }
        }
    }

    fn noise(&self, index: usize, volumetric: bool, [x, y, z]: [i32; 3]) -> f64 {
        let sampler = &self.materials.noises[index];
        let (x, z) = (f64::from(x), f64::from(z));
        if volumetric {
            return f64::from(sampler.sample(x, f64::from(y), z));
        }
        let cached = &self.cache[index];
        if let Some(value) = cached.get() {
            return value;
        }
        let value = f64::from(sampler.sample_2d(x, z));
        cached.set(Some(value));
        value
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Java truncates the scaled secondary depth towards zero"
    )]
    fn matches(&self, test: &Condition, block: Solid) -> bool {
        let [x, y, z] = block.at;
        match test {
            Condition::Above => y >= self.minimum,
            Condition::Biome(allowed) => allowed.contains(&block.biome),
            Condition::Not(test) => !self.matches(test, block),
            Condition::Hole => self.depth <= 0,
            Condition::Steep => self.gradient[0] <= -4 || self.gradient[1] >= 4,
            Condition::Noise {
                index,
                volumetric,
                min,
                max,
            } => {
                let value = self.noise(*index, *volumetric, block.at);
                value >= *min && value <= *max
            }
            Condition::Stone {
                ceiling,
                offset,
                surface,
                secondary,
            } => {
                let depth = if *ceiling { block.below } else { block.above };
                let surface = if *surface { self.depth } else { 0 };
                let extra = (self.secondary.midpoint(1.0) * f64::from(*secondary)) as i32;
                depth <= 1 + offset + surface + extra
            }
            Condition::Height {
                anchor,
                multiplier,
                stone,
            } => {
                let level = match *anchor {
                    Anchor::Absolute(level) => level,
                    Anchor::Water(offset) => {
                        let Some(water) = block.water else {
                            return true;
                        };
                        water + offset
                    }
                };
                let depth = if *stone { block.above } else { 0 };
                y + depth >= level + self.depth * multiplier
            }
            Condition::Gradient {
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
                let probability = 1.0 - f64::from(y - bottom) / f64::from(top - bottom);
                f64::from(random.at(x, y, z).next_float()) < probability
            }
        }
    }
}

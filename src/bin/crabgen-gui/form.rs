//! Desktop input and validation. Random choices live with their field.

use crabgen::{
    action::{Request, Square},
    benchmark::available_threads,
    profile::{Dimension, Preset, WorldSettings},
    seed::SeedInput,
};
use std::{num::NonZeroUsize, path::PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Plan,
    Benchmark,
    Inspect,
    Verify,
    Versions,
}

impl Mode {
    pub(super) const ALL: [Self; 5] = [
        Self::Plan,
        Self::Benchmark,
        Self::Inspect,
        Self::Verify,
        Self::Versions,
    ];
    pub(super) const fn title(self) -> &'static str {
        match self {
            Self::Plan => "Plan",
            Self::Benchmark => "Benchmark",
            Self::Inspect => "Inspect",
            Self::Verify => "Verify",
            Self::Versions => "Versions",
        }
    }

    pub(super) const fn has_square(self) -> bool {
        matches!(self, Self::Plan | Self::Benchmark | Self::Verify)
    }

    pub(super) const fn submit(self) -> &'static str {
        match self {
            Self::Plan => "Calculate plan",
            Self::Benchmark => "Run benchmark",
            Self::Inspect => "Inspect world",
            Self::Verify => "Verify chunks",
            Self::Versions => "List versions",
        }
    }
}

#[derive(Debug)]
pub(super) struct Seed {
    pub text: String,
    random: Option<i64>,
}

impl Seed {
    pub(super) fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            random: None,
        }
    }
    pub(super) fn reroll(&mut self) {
        self.text.clear();
        self.random = None;
    }
    pub(super) fn resolve(&mut self) -> Result<i64, String> {
        let input = SeedInput::parse(&self.text);
        if input == SeedInput::Random {
            if let Some(number) = self.random {
                return Ok(number);
            }
        } else {
            self.random = None;
        }
        let value = input.resolve().map_err(|e| e.to_string())?;
        if input == SeedInput::Random {
            self.random = Some(value);
        }
        Ok(value)
    }
}

#[derive(Debug)]
pub(super) struct Form {
    pub mode: Mode,
    pub side: String,
    pub x: String,
    pub z: String,
    pub seeded: bool,
    pub seed: Seed,
    pub extra: Vec<Seed>,
    pub preset: Preset,
    pub dimension: Dimension,
    pub structures: bool,
    pub threads: String,
    pub cache: String,
    pub world: String,
    pub expected_seed: String,
    pub expected_structures: bool,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            mode: Mode::Plan,
            side: "512".into(),
            x: "0".into(),
            z: "0".into(),
            seeded: false,
            seed: Seed::new("12345"),
            extra: Vec::new(),
            preset: Preset::default(),
            dimension: Dimension::default(),
            structures: true,
            threads: available_threads().to_string(),
            cache: String::new(),
            world: String::new(),
            expected_seed: String::new(),
            expected_structures: true,
        }
    }
}

impl Form {
    pub(super) fn area(&self) -> Result<Square, String> {
        let square = Square {
            side: self
                .side
                .trim()
                .parse()
                .map_err(|_| "Enter a positive whole side length in blocks.")?,
            center: [
                self.x
                    .trim()
                    .parse()
                    .map_err(|_| "Center X must be a whole number.")?,
                self.z
                    .trim()
                    .parse()
                    .map_err(|_| "Center Z must be a whole number.")?,
            ],
        };
        square.plan().map_err(|e| e.to_string())?;
        Ok(square)
    }

    fn world_path(&self) -> Result<PathBuf, String> {
        if self.world.is_empty() {
            return Err("Choose a stopped world containing level.dat.".into());
        }
        Ok(PathBuf::from(&self.world))
    }

    pub(super) fn request(&mut self) -> Result<Request, String> {
        Ok(match self.mode {
            Mode::Plan => Request::Plan {
                area: self.area()?,
                world: if self.seeded {
                    Some((
                        WorldSettings {
                            preset: self.preset,
                            structures: self.structures,
                            ..WorldSettings::normal(self.seed.resolve()?)
                        },
                        self.dimension,
                    ))
                } else {
                    None
                },
            },
            Mode::Benchmark => {
                let area = self.area()?;
                if self.cache.is_empty() {
                    return Err("Choose a prepared 26.4 data cache with reports.".into());
                }
                let threads = self
                    .threads
                    .trim()
                    .parse::<NonZeroUsize>()
                    .map_err(|_| "Workers must be a positive integer.")?;
                let seeds = std::iter::once(&mut self.seed)
                    .chain(&mut self.extra)
                    .map(Seed::resolve)
                    .collect::<Result<_, _>>()?;
                Request::Benchmark {
                    area,
                    data: self.cache.clone().into(),
                    threads,
                    seeds,
                }
            }
            Mode::Inspect => Request::Inspect(self.world_path()?),
            Mode::Verify => Request::Verify {
                world: self.world_path()?,
                area: self.area()?,
                seed: self
                    .expected_seed
                    .trim()
                    .parse()
                    .map_err(|_| "Enter the signed 64-bit seed shown by Inspect.")?,
                structures: self.expected_structures,
            },
            Mode::Versions => Request::Versions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blank_seed_stays_resolved_between_frames() {
        let mut f = Form {
            seeded: true,
            seed: Seed::new(" "),
            ..Form::default()
        };
        let req = f.request().unwrap();
        assert_eq!(req, f.request().unwrap());
        f.seed.text = "🦀".into();
        assert_eq!(f.seed.resolve().unwrap(), 1_772_802);
        assert_eq!(f.seed.random, None);
    }
    #[test]
    fn invalid_inputs_and_unrelated_fields() {
        let mut f = Form {
            side: "0".into(),
            ..Form::default()
        };
        assert!(f.request().is_err());
        f.mode = Mode::Inspect;
        assert!(f.request().is_err());
        f.world = "a b".into();
        assert_eq!(f.request(), Ok(Request::Inspect("a b".into())));
        f.mode = Mode::Verify;
        f.side = "512".into();
        f.expected_seed = "text".into();
        assert!(f.request().is_err());
        f.mode = Mode::Benchmark;
        f.cache = "cache".into();
        f.threads = "0".into();
        assert!(f.request().is_err());
    }
}

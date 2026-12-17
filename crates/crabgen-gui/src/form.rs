//! Desktop input and validation. Random choices live with their field.

use crabgen_app::{
    action::{Request, Square},
    benchmark::available_threads,
    create,
    profile::{Dimension, Preset, WorldSettings},
    seed::SeedInput,
    selection::{Selection, Shape, Size},
};
use std::{num::NonZeroUsize, path::PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Plan,
    Create,
    Batch,
    Benchmark,
    Inspect,
    Verify,
    Maintain,
    Versions,
}

impl Mode {
    pub(super) const ALL: [Self; 8] = [
        Self::Plan,
        Self::Create,
        Self::Batch,
        Self::Benchmark,
        Self::Inspect,
        Self::Verify,
        Self::Maintain,
        Self::Versions,
    ];
    pub(super) const fn title(self) -> &'static str {
        match self {
            Self::Plan => "Plan",
            Self::Create => "Create",
            Self::Batch => "Batch",
            Self::Benchmark => "Benchmark",
            Self::Inspect => "Inspect",
            Self::Verify => "Verify",
            Self::Maintain => "Maintain",
            Self::Versions => "Versions",
        }
    }

    pub(super) const fn has_square(self) -> bool {
        matches!(
            self,
            Self::Plan | Self::Create | Self::Benchmark | Self::Verify
        )
    }

    pub(super) const fn submit(self) -> &'static str {
        match self {
            Self::Plan => "Calculate plan",
            Self::Create => "Create world",
            Self::Batch => "Run batch",
            Self::Benchmark => "Run benchmark",
            Self::Inspect => "Inspect world",
            Self::Verify => "Verify chunks",
            Self::Maintain => "Preview maintenance",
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

fn parse_square(side: &str, x: &str, z: &str) -> Result<Square, String> {
    let square = Square {
        side: side
            .trim()
            .parse()
            .map_err(|_| "Enter a positive whole side length in blocks.")?,
        center: [
            x.trim()
                .parse()
                .map_err(|_| "Center X must be a whole number.")?,
            z.trim()
                .parse()
                .map_err(|_| "Center Z must be a whole number.")?,
        ],
    };
    Ok(square)
}

#[derive(Debug, Default)]
pub(super) struct Outline {
    pub shape: Shape,
    pub depth: String,
}

impl Outline {
    pub(super) fn resolve(&self, square: Square) -> Result<Selection, String> {
        let depth = if self.shape.independent_axes() && !self.depth.trim().is_empty() {
            self.depth
                .trim()
                .parse()
                .map_err(|_| "Enter a whole depth in blocks.")?
        } else {
            square.side
        };
        Selection::centered(
            self.shape,
            square.center,
            Size::Dimensions([square.side, depth]),
        )
        .map_err(|e| e.to_string())
    }
}

#[derive(Debug)]
pub(super) struct ExtraArea {
    pub outline: Outline,
    pub enabled: bool,
    pub side: String,
    pub x: String,
    pub z: String,
}

impl Default for ExtraArea {
    fn default() -> Self {
        Self {
            enabled: false,
            outline: Outline::default(),
            side: "128".into(),
            x: "0".into(),
            z: "0".into(),
        }
    }
}

impl ExtraArea {
    pub(super) fn selected(&self) -> Result<Option<Selection>, String> {
        self.enabled
            .then(|| {
                self.outline
                    .resolve(parse_square(&self.side, &self.x, &self.z)?)
            })
            .transpose()
    }
}

#[derive(Debug)]
pub(super) struct Creation {
    pub nether: ExtraArea,
    pub end: ExtraArea,
    pub seed: Seed,
    pub parent: String,
    pub name: String,
    pub spawn_at_center: bool,
    pub setup: crate::settings::Setup,
}

#[derive(Debug)]
pub(super) struct Form {
    pub mode: Mode,
    pub outline: Outline,
    pub queue: crate::queue::Queue,
    pub planning: crate::planning::Planning,
    pub inspection: crate::inspection::Inspection,
    pub maintenance: crate::maintenance::Maintenance,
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
    pub creation: Creation,
    pub expected_seed: String,
    pub verify_dimension: Dimension,
    pub expected_preset: Preset,
    pub expected_structures: bool,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            mode: Mode::Plan,
            outline: Outline::default(),
            queue: crate::queue::Queue::default(),
            planning: crate::planning::Planning::default(),
            inspection: crate::inspection::Inspection::default(),
            maintenance: crate::maintenance::Maintenance::default(),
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
            creation: Creation {
                nether: ExtraArea::default(),
                end: ExtraArea::default(),
                seed: Seed::new("0"),
                parent: String::new(),
                name: "CrabGen world".into(),
                spawn_at_center: false,
                setup: crate::settings::Setup::default(),
            },
            expected_seed: String::new(),
            verify_dimension: Dimension::default(),
            expected_preset: Preset::default(),
            expected_structures: true,
        }
    }
}

impl Form {
    pub(super) fn area(&self) -> Result<Square, String> {
        let square = parse_square(&self.side, &self.x, &self.z)?;
        square.plan().map_err(|e| e.to_string())?;
        Ok(square)
    }

    pub(super) fn selection(&self) -> Result<Selection, String> {
        self.outline
            .resolve(parse_square(&self.side, &self.x, &self.z)?)
    }

    pub(super) fn show_area(&mut self, area: Selection) {
        self.outline.shape = area.shape();
        let [width, depth] = area.dimensions();
        self.side = width.to_string();
        self.outline.depth = if depth == width {
            String::new()
        } else {
            depth.to_string()
        };
        self.x = area.center()[0].to_string();
        self.z = area.center()[1].to_string();
    }

    pub(super) fn preview(&self) -> Result<crabgen_app::ChunkPlan, String> {
        if matches!(self.mode, Mode::Create | Mode::Verify) {
            return self.selection().map(crabgen_app::ChunkPlan::from);
        }
        self.area()?.plan().map_err(|e| e.to_string())
    }

    pub(super) fn world_path(&self) -> Result<PathBuf, String> {
        if self.world.is_empty() {
            return Err("Choose a stopped world containing level.dat.".into());
        }
        Ok(PathBuf::from(&self.world))
    }

    pub(super) fn resources(&self) -> Result<(PathBuf, NonZeroUsize), String> {
        if self.cache.is_empty() {
            return Err("Choose a prepared 26.4 data cache with reports.".into());
        }
        let threads = self
            .threads
            .trim()
            .parse::<NonZeroUsize>()
            .map_err(|_| "Workers must be a positive integer.")?;
        Ok((self.cache.clone().into(), threads))
    }

    fn create(&mut self) -> Result<Request, String> {
        let area = self.selection()?;
        let name = self.creation.name.trim();
        if name.is_empty() || matches!(name, "." | "..") || name.contains(['/', '\\', ':']) {
            return Err("Choose a name that works as one folder name.".into());
        }
        if self.creation.parent.trim().is_empty() {
            return Err("Choose a parent folder for the new world.".into());
        }
        let (data, threads) = self.resources()?;
        let request = create::Request {
            nether: self
                .creation
                .nether
                .selected()
                .map_err(|e| format!("Nether · {e}"))?,
            end: self
                .creation
                .end
                .selected()
                .map_err(|e| format!("End · {e}"))?,
            area,
            seed: self.creation.seed.resolve()?,
            preset: self.preset,
            world: PathBuf::from(&self.creation.parent).join(name),
            name: name.to_string(),
            data,
            threads,
            structures: self.structures,
            spawn: self.creation.setup.spawn(self.creation.spawn_at_center),
            options: self.creation.setup.options()?,
        };
        request.validate().map_err(|error| error.to_string())?;
        Ok(Request::Create(request))
    }

    pub(super) fn request(&mut self) -> Result<Request, String> {
        Ok(match self.mode {
            Mode::Plan if self.planning.active() => crate::planning::request(self)?,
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
            Mode::Create => self.create()?,
            Mode::Batch => self.queue.request()?,
            Mode::Benchmark => {
                let area = self.area()?;
                let (data, threads) = self.resources()?;
                let seeds = std::iter::once(&mut self.seed)
                    .chain(&mut self.extra)
                    .map(Seed::resolve)
                    .collect::<Result<_, _>>()?;
                Request::Benchmark {
                    area,
                    data,
                    threads,
                    seeds,
                }
            }
            Mode::Inspect => self.inspection.request(self.world_path()?)?,
            Mode::Maintain => self.maintenance.request(self)?,
            Mode::Verify => Request::Verify {
                world: self.world_path()?,
                area: self.selection()?,
                seed: self
                    .expected_seed
                    .trim()
                    .parse()
                    .map_err(|_| "Enter the signed 64-bit seed shown by Inspect.")?,
                dimension: self.verify_dimension,
                preset: self.expected_preset,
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

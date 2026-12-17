//! Validated generation settings of an initialized, stopped Java 26.4 save.
//!
//! This module only reads files. Keep the session alive until publication,
//! and check both the plan fingerprint and [`Settings::revalidate`]. Existing
//! worlds already have a spawn. Never repeat first-boot generation.

mod clocks;
mod fields;
mod inputs;

use super::{
    Metadata, SaveError,
    fresh::{self, Options, WorldBorder},
    session::{self, Session},
};
use crate::profile::{Dimension, WorldSettings};
use inputs::{Input, Inputs};
use std::path::{Path, PathBuf};

/// Global clock state relative to a 26.4 save.
pub const CLOCKS: &str = "data/minecraft/world_clocks.dat";

/// Reasons a save cannot be expanded under the requested settings.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Failed ownership or profile check.
    #[error(transparent)]
    Session(#[from] session::Error),
    /// A document could not be read or encoded within the NBT limits.
    #[error(transparent)]
    Metadata(#[from] SaveError),
    /// Unknown, missing or conflicting generation input.
    #[error("{file} field {field}: {reason}")]
    Invalid {
        /// Path below the save root.
        file: &'static str,
        /// Relevant NBT field.
        field: String,
        /// Reason the value could not be used.
        reason: String,
    },
    /// A known 26.4 setting has an unsupported value.
    #[error("{file} field {field}: {source}")]
    Value {
        /// Path below the save root.
        file: &'static str,
        /// Relevant NBT field.
        field: String,
        /// Stock validation error.
        source: fresh::Error,
    },
    /// A preview or locked snapshot no longer describes these inputs.
    #[error("{} changed. Inspect the stopped save and plan expansion again", .0.display())]
    Changed(PathBuf),
    /// A provider supporting only the initial local difficulty cannot use this save.
    #[error(
        "The saved Overworld clock at {ticks} ticks changes mob equipment odds on {difficulty}. This generator only supports fresh-world odds"
    )]
    LocalDifficulty {
        /// Saved Overworld clock value.
        ticks: i64,
        /// Base difficulty.
        difficulty: fresh::Difficulty,
    },
}

/// Existing world spawn. The selected expansion need not contain this block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spawn {
    /// Saved spawn dimension, independent of the dimension being expanded.
    pub dimension: Dimension,
    /// Absolute X, Y and Z in that dimension.
    pub position: [i32; 3],
}

/// Validated inputs for one dimension. Never write these options back to
/// the save. The original documents retain all unrelated metadata.
#[derive(Clone, Debug)]
pub struct Settings {
    world: WorldSettings,
    dimension: Dimension,
    level: fields::Level,
    overworld_time: i64,
    inputs: Inputs,
}

impl Settings {
    /// Read a planning snapshot without opening or creating `session.lock`.
    /// A writer must read again under a [`Session`] and compare fingerprints.
    ///
    /// # Errors
    /// Rejects incompatible world layouts, invalid settings and I/O errors.
    pub fn preview(root: &Path, dimension: Dimension) -> Result<Self, Error> {
        let metadata = session::inspect(root)?;
        Self::load(root, dimension, &metadata)
    }

    /// Read validated inputs while the caller holds the exclusive lock.
    ///
    /// # Errors
    /// Rejects ownership changes, incompatible settings and I/O errors.
    pub fn read(session: &Session, dimension: Dimension) -> Result<Self, Error> {
        session.revalidate()?;
        let snapshot = Self::load(session.root(), dimension, session.metadata())?;
        session.revalidate()?;
        Ok(snapshot)
    }

    fn load(root: &Path, dimension: Dimension, metadata: &Metadata) -> Result<Self, Error> {
        let mut level = fields::level(metadata)?;
        let (rules, saved_rules) = Input::optional(root, fresh::GAME_RULES, fields::rules)?;
        let (border, saved_border) =
            Input::optional(root, fields::border_path(dimension), fields::border)?;
        let (clocks, saved_time) = Input::optional(root, CLOCKS, clocks::time)?;
        level.options.rules = saved_rules.unwrap_or_default();
        level.options.border = saved_border;
        Ok(Self {
            world: metadata.settings,
            dimension,
            level,
            overworld_time: saved_time.unwrap_or_default(),
            inputs: Inputs::new(root, metadata, [rules, border, clocks])?,
        })
    }

    /// Check session ownership and all inputs again immediately before a write.
    /// Detects in-place changes, replacement and creation of optional files.
    ///
    /// # Errors
    /// Rejects changed ownership, file identities, metadata or profile.
    pub fn revalidate(&self, session: &Session) -> Result<(), Error> {
        let current = Self::read(session, self.dimension)?;
        self.inputs.verify(session.root(), &current.inputs)
    }

    /// SHA-256 over the dimension, input paths, presence and canonical NBT.
    /// Stable across directories, compression choices and file timestamps.
    #[must_use]
    pub fn fingerprint(&self) -> [u8; 32] {
        self.inputs.fingerprint(self.dimension)
    }

    /// Version, preset, signed world seed and structure setting.
    #[must_use]
    pub const fn world(&self) -> WorldSettings {
        self.world
    }

    /// Dimension for which this snapshot was read.
    #[must_use]
    pub const fn dimension(&self) -> Dimension {
        self.dimension
    }

    /// Effective gameplay settings for new chunks only. The bonus chest
    /// request is always off, even when the world began with one.
    #[must_use]
    pub const fn options(&self) -> &Options {
        &self.level.options
    }

    /// Effective stationary border in this dimension's block coordinates.
    #[must_use]
    pub fn border(&self) -> WorldBorder {
        self.options().border.unwrap_or_default()
    }

    /// Original world spawn. Do not recalculate or move it.
    #[must_use]
    pub const fn spawn(&self) -> Spawn {
        self.level.spawn
    }

    /// Whether initialization originally requested a bonus chest.
    #[must_use]
    pub const fn had_bonus_chest(&self) -> bool {
        self.level.bonus_chest
    }

    /// Whether the saved difficulty is locked.
    #[must_use]
    pub const fn difficulty_locked(&self) -> bool {
        self.level.locked
    }

    /// Global game ticks from `level.dat`. Use this for chunk timestamps.
    #[must_use]
    pub const fn game_time(&self) -> i64 {
        self.level.game_time
    }

    /// Overworld clock ticks used in all dimensions for local difficulty.
    #[must_use]
    pub const fn overworld_time(&self) -> i64 {
        self.overworld_time
    }

    /// Stock special difficulty multiplier for new, uninhabited chunks.
    #[must_use]
    pub fn local_multiplier(&self) -> f32 {
        clocks::multiplier(
            self.options().difficulty,
            self.dimension,
            self.overworld_time,
        )
    }

    /// Guard an expansion path using only fresh-world mob finalization odds.
    ///
    /// # Errors
    /// Rejects a clock and difficulty combination that changes these odds.
    pub fn require_initial_multiplier(&self) -> Result<(), Error> {
        let difficulty = self.options().difficulty;
        if self.local_multiplier().to_bits() != difficulty.initial_multiplier().to_bits() {
            return Err(Error::LocalDifficulty {
                ticks: self.overworld_time,
                difficulty,
            });
        }
        Ok(())
    }
}

//! Editable settings for a new 26.4 save.
use super::{Error, GameRules, WorldBorder, border, rules};
use crabgen_nbt::{Compound, Document, Tag};
use std::{fmt, str::FromStr};

/// Default mode for players entering the world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameMode {
    /// Ordinary survival play.
    #[default]
    Survival,
    /// Creative inventory and flight.
    Creative,
    /// Survival with restricted building.
    Adventure,
    /// Observe without interacting.
    Spectator,
}

impl GameMode {
    /// Stock modes in numeric order.
    pub const ALL: [Self; 4] = [
        Self::Survival,
        Self::Creative,
        Self::Adventure,
        Self::Spectator,
    ];

    pub(super) const fn id(self) -> i32 {
        match self {
            Self::Survival => 0,
            Self::Creative => 1,
            Self::Adventure => 2,
            Self::Spectator => 3,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Survival => "survival",
            Self::Creative => "creative",
            Self::Adventure => "adventure",
            Self::Spectator => "spectator",
        }
    }
}

impl fmt::Display for GameMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for GameMode {
    type Err = Error;
    fn from_str(value: &str) -> Result<Self, Error> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.name() == value)
            .ok_or(Error::GameMode)
    }
}

/// Stock difficulty. Easy matches a fresh 26.4 dedicated server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Difficulty {
    /// Peaceful.
    Peaceful,
    /// Easy.
    #[default]
    Easy,
    /// Normal.
    Normal,
    /// Hard.
    Hard,
}

impl Difficulty {
    /// The available difficulties in increasing order.
    pub const ALL: [Self; 4] = [Self::Peaceful, Self::Easy, Self::Normal, Self::Hard];

    fn name(self) -> &'static str {
        match self {
            Self::Peaceful => "peaceful",
            Self::Easy => "easy",
            Self::Normal => "normal",
            Self::Hard => "hard",
        }
    }

    /// Local special difficulty multiplier at zero game and inhabited time.
    #[must_use]
    pub const fn initial_multiplier(self) -> f32 {
        match self {
            Self::Hard => 0.125,
            Self::Peaceful | Self::Easy | Self::Normal => 0.0,
        }
    }
}

impl fmt::Display for Difficulty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Difficulty {
    type Err = Error;
    fn from_str(value: &str) -> Result<Self, Error> {
        Self::ALL
            .into_iter()
            .find(|level| level.name() == value)
            .ok_or(Error::Difficulty)
    }
}

/// Initial gameplay settings, independent of the world generation preset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Default game mode.
    pub mode: GameMode,
    /// Initial world difficulty.
    pub difficulty: Difficulty,
    /// One life, requiring survival, hard difficulty and no cheats.
    pub hardcore: bool,
    /// Permit single-player commands.
    pub cheats: bool,
    /// Request a bonus chest during world initialization. The caller must
    /// place the chest before publishing an initialized world.
    pub bonus_chest: bool,
    /// Validated overrides to the 26.4 vanilla rules.
    pub rules: GameRules,
    /// A static border in each dimension's own block coordinates.
    pub border: Option<WorldBorder>,
}

impl Options {
    /// Check cross-field requirements before starting generation.
    ///
    /// # Errors
    ///
    /// Rejects incompatible gameplay settings.
    pub fn validate(&self) -> Result<(), Error> {
        if self.hardcore
            && (self.mode != GameMode::Survival
                || self.difficulty != Difficulty::Hard
                || self.cheats
                || self.bonus_chest)
        {
            return Err(Error::Hardcore);
        }
        Ok(())
    }

    /// Relative paths and complete gzip-ready documents for requested options.
    /// Write each file alongside the two primary documents before publication.
    /// Defaults require no additional files.
    ///
    /// # Errors
    ///
    /// Rejects incompatible gameplay settings.
    pub fn additional_files(&self) -> Result<Vec<(&'static str, Document)>, Error> {
        self.validate()?;
        let mut files = Vec::new();
        if !self.rules.is_default() {
            files.push((rules::GAME_RULES, document(self.rules.data())));
        }
        if let Some(border) = self.border {
            for path in border::BORDERS {
                files.push((path, document(border.data())));
            }
        }
        Ok(files)
    }
}

fn document(data: Compound) -> Document {
    Document {
        name: String::new(),
        root: Compound::from([
            (
                "DataVersion".into(),
                Tag::Int(crate::profile::JAVA_26_4.data_version()),
            ),
            ("data".into(), Tag::Compound(data)),
        ]),
    }
}

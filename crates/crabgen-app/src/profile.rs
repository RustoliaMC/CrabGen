//! Version and world settings shared by planners and save readers.

use crate::{ChunkPlan, PlanError};
use crabgen_java_26_4::density::NoisePreset;
use std::{fmt, ops::Range, str::FromStr};

/// A compiled game profile describing version-specific save conventions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameVersion {
    name: &'static str,
    data_version: i32,
    full_status: &'static str,
    overworld_sections: (i8, i8),
}

/// Vanilla Java Edition 26.4, as measured in the stock pilot.
pub const JAVA_26_4: GameVersion = GameVersion {
    name: "26.4",
    data_version: 5136,
    full_status: "minecraft:full",
    overworld_sections: (-4, 20),
};

/// Versions recognized by this build for planning.
pub const VERSIONS: &[GameVersion] = &[JAVA_26_4];

impl GameVersion {
    /// Exact game release identifier.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// Expected `DataVersion` in saved records.
    #[must_use]
    pub const fn data_version(self) -> i32 {
        self.data_version
    }

    /// Recognize a completed chunk's persisted generation stage.
    #[must_use]
    pub fn is_full(self, status: &str) -> bool {
        self.full_status == status
    }

    /// Vertical section indices containing blocks in the standard Overworld.
    #[must_use]
    pub fn overworld_sections(self) -> Range<i8> {
        self.overworld_sections.0..self.overworld_sections.1
    }

    /// Buildable vertical section range, excluding light-only boundaries.
    #[must_use]
    pub fn sections(self, dimension: Dimension) -> Range<i8> {
        match dimension {
            Dimension::Overworld => self.overworld_sections(),
            Dimension::Nether | Dimension::End => 0..16,
        }
    }

    /// Absolute buildable Y in this dimension. The end is exclusive.
    #[must_use]
    pub fn build_range(self, dimension: Dimension) -> Range<i32> {
        let range = self.sections(dimension);
        i32::from(range.start) * 16..i32::from(range.end) * 16
    }

    /// Reject a record from another data version before decoding its fields.
    ///
    /// # Errors
    ///
    /// Returns a mismatch containing both versions when they differ.
    pub fn check_data_version(self, found: i32) -> Result<(), ProfileError> {
        if self.data_version != found {
            return Err(ProfileError::DataVersion {
                expected: self.data_version,
                found,
            });
        }
        Ok(())
    }
}

fn find_version(versions: &[GameVersion], name: &str) -> Result<GameVersion, ProfileError> {
    versions
        .iter()
        .copied()
        .find(|v| v.name == name)
        .ok_or_else(|| ProfileError::UnknownVersion(name.to_owned()))
}

impl FromStr for GameVersion {
    type Err = ProfileError;
    fn from_str(name: &str) -> Result<Self, Self::Err> {
        find_version(VERSIONS, name)
    }
}

impl fmt::Display for GameVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

/// Built-in Java dimension selected for the requested square.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dimension {
    /// The default surface dimension.
    #[default]
    Overworld,
    /// Nether, in its own block coordinates.
    Nether,
    /// The End, in its own block coordinates.
    End,
}

impl Dimension {
    /// Directory under the vanilla 26.4 world root, before the store name.
    #[must_use]
    pub const fn directory(self) -> &'static str {
        match self {
            Self::Overworld => "dimensions/minecraft/overworld",
            Self::Nether => "dimensions/minecraft/the_nether",
            Self::End => "dimensions/minecraft/the_end",
        }
    }

    /// English display name used in reports.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Overworld => "Overworld",
            Self::Nether => "Nether",
            Self::End => "End",
        }
    }
}

impl FromStr for Dimension {
    type Err = ProfileError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "overworld" => Ok(Self::Overworld),
            "nether" => Ok(Self::Nether),
            "end" => Ok(Self::End),
            _ => Err(ProfileError::UnknownDimension(value.to_owned())),
        }
    }
}

impl fmt::Display for Dimension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Overworld => "overworld",
            Self::Nether => "nether",
            Self::End => "end",
        })
    }
}

/// Overworld generation preset belonging to the entire save.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    /// Standard terrain.
    #[default]
    Normal,
    /// Large biomes.
    LargeBiomes,
    /// Amplified terrain.
    Amplified,
    /// Default flat layers.
    Superflat,
}

impl Preset {
    pub(crate) const fn noise(self) -> Option<NoisePreset> {
        match self {
            Self::Normal => Some(NoisePreset::Normal),
            Self::LargeBiomes => Some(NoisePreset::LargeBiomes),
            Self::Amplified => Some(NoisePreset::Amplified),
            Self::Superflat => None,
        }
    }
}

impl From<NoisePreset> for Preset {
    fn from(preset: NoisePreset) -> Self {
        match preset {
            NoisePreset::Normal => Self::Normal,
            NoisePreset::LargeBiomes => Self::LargeBiomes,
            NoisePreset::Amplified => Self::Amplified,
        }
    }
}

impl FromStr for Preset {
    type Err = ProfileError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "normal" => Ok(Self::Normal),
            "large_biomes" => Ok(Self::LargeBiomes),
            "amplified" => Ok(Self::Amplified),
            "superflat" => Ok(Self::Superflat),
            _ => Err(ProfileError::UnknownPreset(value.to_owned())),
        }
    }
}

impl fmt::Display for Preset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Normal => "normal",
            Self::LargeBiomes => "large_biomes",
            Self::Amplified => "amplified",
            Self::Superflat => "superflat",
        })
    }
}

/// Effective save-wide inputs. The seed is always resolved before use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldSettings {
    /// Selected compiled profile.
    pub version: GameVersion,
    /// Effective signed seed, including zero.
    pub seed: i64,
    /// The world's Overworld preset.
    pub preset: Preset,
    /// Whether to generate structures.
    pub structures: bool,
}

impl fmt::Display for WorldSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Java {} seed {}, {} preset, structures {}",
            self.version, self.seed, self.preset, self.structures
        )
    }
}

impl WorldSettings {
    /// Standard vanilla 26.4 settings with the supplied seed.
    #[must_use]
    pub const fn normal(seed: i64) -> Self {
        Self {
            version: JAVA_26_4,
            seed,
            preset: Preset::Normal,
            structures: true,
        }
    }

    /// Bind the requested square in dimension-local blocks to this world.
    ///
    /// # Errors
    ///
    /// Returns a planning error for an empty or out-of-bounds selection.
    pub fn square(
        self,
        dimension: Dimension,
        side: u32,
        x: i32,
        z: i32,
    ) -> Result<WorldPlan, PlanError> {
        Ok(WorldPlan {
            settings: self,
            dimension,
            chunks: ChunkPlan::square(side, x, z)?,
        })
    }
}

/// A selected dimension and validated coverage within one world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldPlan {
    /// Shared world settings.
    pub settings: WorldSettings,
    /// Dimension whose chunks were selected.
    pub dimension: Dimension,
    /// Exact inclusive chunk coverage.
    pub chunks: ChunkPlan,
}

/// Unsupported plan input or incompatible save data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    /// Exact game identifier missing from this build.
    UnknownVersion(String),
    /// Unrecognized dimension.
    UnknownDimension(String),
    /// Unrecognized Overworld preset.
    UnknownPreset(String),
    /// The persisted version differs from the selected profile.
    DataVersion {
        /// Required save version.
        expected: i32,
        /// Actual save version.
        found: i32,
    },
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownVersion(s) => write!(f, "Unsupported game version {s:?}"),
            Self::UnknownDimension(s) => write!(f, "Unsupported dimension {s:?}"),
            Self::UnknownPreset(s) => write!(f, "Unsupported preset {s:?}"),
            Self::DataVersion { expected, found } => {
                write!(f, "Expected DataVersion {expected}, found {found}")
            }
        }
    }
}
impl std::error::Error for ProfileError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pilot_world_plan() {
        let plan = WorldSettings::normal(12345)
            .square(Dimension::Overworld, 512, 16384, 16384)
            .unwrap();
        assert_eq!(plan.settings.version, "26.4".parse().unwrap());
        assert_eq!(plan.settings.version.data_version(), 5136);
        assert_eq!(plan.settings.seed, 12345);
        assert!(plan.settings.structures);
        assert_eq!(plan.chunks.x(), 1008..=1039);
        assert_eq!(plan.chunks.z(), 1008..=1039);
        assert_eq!(plan.chunks.chunk_count(), 1024);
    }

    #[test]
    fn version_specific_status_and_vertical_bounds() {
        let alternate = GameVersion {
            name: "test",
            data_version: 9,
            full_status: "complete",
            overworld_sections: (0, 16),
        };
        let registry = [JAVA_26_4, alternate];
        let other = find_version(&registry, "test").unwrap();
        assert_eq!(other.overworld_sections().count(), 16);
        assert!(other.is_full("complete"));
        assert!(!JAVA_26_4.is_full("complete"));
        assert_eq!(JAVA_26_4.overworld_sections().count(), 24);
        assert!(JAVA_26_4.check_data_version(9).is_err());
        assert!("test".parse::<GameVersion>().is_err());
        assert!("26.4.1".parse::<GameVersion>().is_err());
        assert!("modded".parse::<Dimension>().is_err());
        assert!("custom".parse::<Preset>().is_err());
    }
}

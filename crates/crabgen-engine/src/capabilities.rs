//! Contract 0.2. Keep graph discovery separate from executable operations.

use crate::{Error, Profile, Stage, World};

/// Public contract (major, minor), independent of crate and Java releases.
pub const CONTRACT_VERSION: (u16, u16) = (0, 2);

/// Dimension selected at binding.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dimension {
    /// The standard Overworld.
    Overworld,
}

/// Generator selected at binding.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// Built-in normal world generation.
    Normal,
}

/// Structure setting of this world, fixed for its lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructureMode {
    /// Empty start and reference sets are implicit.
    Disabled,
    /// Compute starts and supply references before terrain.
    Enabled,
}

/// Admissible inputs to a terrain worker. No mode permits blending or edits.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerrainInputs {
    /// No public terrain worker for this binding.
    Unavailable,
    /// Supply the nine original quart chunks or let the worker sample them.
    Fresh,
    /// As for fresh terrain, plus the target's validated structure influences.
    FreshWithReferences,
}

/// An operation a host can check before scheduling.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// A complete generation graph step, including its required inputs.
    Stage(Stage),
    /// Coordinate caller-supplied decoration on private structure-free inputs.
    FeaturePlan,
    /// Reconstruct private feature inputs from a verified host history.
    FeatureRecovery,
    /// Bounded transitions during promotion after the full status.
    Activation,
}

/// Execution through the public engine under the current binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// Callable with the documented prerequisites. Results still need validation.
    Executable,
    /// A restricted operation can be attempted. Retain unresolved work.
    Partial,
    /// No matching implementation under this binding.
    Unsupported,
}

/// An immutable description of the caller's bound world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    profile: Profile,
    structures: StructureMode,
}

impl World {
    /// Discover available operations without allocating a worker or sampling terrain.
    #[must_use]
    pub fn capabilities(&self) -> Capabilities {
        Capabilities {
            profile: self.binding().profile,
            structures: if self.binding().generate_structures {
                StructureMode::Enabled
            } else {
                StructureMode::Disabled
            },
        }
    }
}

impl Capabilities {
    /// Exact Java release, data version and vanilla dependencies.
    #[must_use]
    pub const fn profile(self) -> Profile {
        self.profile
    }

    /// Dimension supported by this binding.
    #[must_use]
    pub const fn dimension(self) -> Dimension {
        Dimension::Overworld
    }

    /// Built-in generation settings.
    #[must_use]
    pub const fn preset(self) -> Preset {
        Preset::Normal
    }

    /// Whether starts and references are required.
    #[must_use]
    pub const fn structures(self) -> StructureMode {
        self.structures
    }

    /// Restrictions for the current terrain stage.
    #[must_use]
    pub fn terrain_inputs(self) -> TerrainInputs {
        if self.stage(Stage::Terrain) != Support::Executable {
            TerrainInputs::Unavailable
        } else if self.structures == StructureMode::Enabled {
            TerrainInputs::FreshWithReferences
        } else {
            TerrainInputs::Fresh
        }
    }

    /// Status for the unzoomed output of a worker's biome call.
    #[must_use]
    pub fn quart_stage(self) -> Stage {
        if self.profile.step(Stage::NoiseBiomes).is_some() {
            Stage::NoiseBiomes
        } else {
            Stage::Biomes
        }
    }

    /// Describe the whole stage. A host-provided feature pass alone cannot
    /// satisfy the features status. Use [`Self::profile`] to inspect the graph.
    #[must_use]
    pub fn stage(self, stage: Stage) -> Support {
        if self.profile.step(stage).is_none() {
            return Support::Unsupported;
        }
        if stage == self.quart_stage() {
            return Support::Executable;
        }
        match (self.profile.release, stage) {
            ("26.3", Stage::Terrain) => Support::Executable,
            ("26.3", Stage::StructureStarts | Stage::StructureReferences)
                if self.structures == StructureMode::Enabled =>
            {
                Support::Executable
            }
            _ => Support::Unsupported,
        }
    }

    /// Query the public surface. A partial operation cannot guarantee
    /// completion for an arbitrary fresh input.
    #[must_use]
    pub fn support(self, operation: Operation) -> Support {
        match operation {
            Operation::Stage(stage) => self.stage(stage),
            Operation::FeaturePlan | Operation::FeatureRecovery
                if self.profile.release == "26.3" && self.structures == StructureMode::Disabled =>
            {
                Support::Executable
            }
            Operation::Activation if self.profile.release == "26.3" => Support::Partial,
            Operation::FeaturePlan | Operation::FeatureRecovery | Operation::Activation => {
                Support::Unsupported
            }
        }
    }

    /// Require full operation coverage. Restricted activation callers
    /// must explicitly handle [`Support::Partial`] and declined transitions.
    ///
    /// # Errors
    /// Rejects partial or unsupported operations before any generation.
    pub fn require(self, operation: Operation) -> Result<(), Error> {
        let support = self.support(operation);
        if support == Support::Executable {
            return Ok(());
        }
        let release = self.profile.release;
        match operation {
            Operation::Stage(stage) => Err(Error::Unsupported { release, stage }),
            Operation::FeaturePlan | Operation::FeatureRecovery | Operation::Activation => {
                Err(Error::Unavailable {
                    release,
                    operation,
                    support,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_compiled_graph_has_an_explicit_execution_boundary() {
        for &profile in crate::PROFILES {
            let plain = Capabilities {
                profile,
                structures: StructureMode::Disabled,
            };
            let stages = profile
                .generation
                .iter()
                .filter(|step| plain.stage(step.target) == Support::Executable)
                .map(|step| step.target)
                .collect::<Vec<_>>();
            assert_eq!(plain.stage(Stage::Features), Support::Unsupported);
            assert_eq!(plain.stage(Stage::Full), Support::Unsupported);
            assert_eq!(
                plain.support(Operation::FeatureRecovery),
                plain.support(Operation::FeaturePlan)
            );
            assert!(profile.step(Stage::Features).is_some());
            assert!(profile.step(Stage::Full).is_some());
            match profile.release {
                "26.3" => {
                    assert_eq!(stages, [Stage::Biomes, Stage::Terrain]);
                    assert_eq!(plain.terrain_inputs(), TerrainInputs::Fresh);
                    assert_eq!(plain.support(Operation::Activation), Support::Partial);
                    let enabled = Capabilities {
                        structures: StructureMode::Enabled,
                        ..plain
                    };
                    for stage in [Stage::StructureStarts, Stage::StructureReferences] {
                        assert_eq!(enabled.stage(stage), Support::Executable);
                    }
                    assert_eq!(enabled.terrain_inputs(), TerrainInputs::FreshWithReferences);
                    assert_eq!(
                        enabled.support(Operation::FeaturePlan),
                        Support::Unsupported
                    );
                }
                "26.4" => {
                    assert_eq!(stages, [Stage::NoiseBiomes]);
                    assert_eq!(plain.terrain_inputs(), TerrainInputs::Unavailable);
                    assert_eq!(plain.support(Operation::Activation), Support::Unsupported);
                }
                _ => panic!("new providers must specify the public execution boundary"),
            }
        }
    }
}

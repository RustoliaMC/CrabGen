//! Public categories for routing failures without inspecting provider errors.

use crate::{ChunkPos, DataError, Error};

/// Stable categories for host admission, diagnostics and retry decisions.
/// Preserve the original error in the host's error chain for context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorClass {
    /// Invalid settings, coordinates, order or mismatched input identity.
    InvalidInput,
    /// A capability is absent or a specific operation is outside its subset.
    Unsupported,
    /// Previously observed generations or dependencies are inconsistent.
    StaleDependencies,
    /// Required reads, start results or writable receivers are missing.
    IncompleteNeighborhood,
    /// Different legal manager traversals can yield different results.
    AmbiguousOrder,
    /// Evaluation or a host callback failed. Inspect the source.
    GenerationFailure,
}

/// Minimum action before a fresh attempt. No retry may publish a failed prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Retry {
    /// Fix the request or cache before resubmitting.
    CorrectInput,
    /// Reacquire current ownership and reload a consistent snapshot.
    Refresh,
    /// Supply the complete read and write set.
    CompleteInputs,
    /// Obtain an observed ordering or use a proven order-invariant result.
    ResolveOrder,
    /// No automatic retry. Preserve the failure and original work.
    Stop,
}

impl ErrorClass {
    /// Guidance for the caller. This never schedules a retry.
    #[must_use]
    pub const fn retry(self) -> Retry {
        match self {
            Self::InvalidInput => Retry::CorrectInput,
            Self::StaleDependencies => Retry::Refresh,
            Self::IncompleteNeighborhood => Retry::CompleteInputs,
            Self::AmbiguousOrder => Retry::ResolveOrder,
            Self::Unsupported | Self::GenerationFailure => Retry::Stop,
        }
    }
}

impl Error {
    /// Classify an error without losing coordinates or its underlying cause.
    #[must_use]
    pub fn class(&self) -> ErrorClass {
        use ErrorClass::{GenerationFailure, IncompleteNeighborhood, InvalidInput, Unsupported};
        match self {
            Self::Release(_) | Self::Unavailable { .. } | Self::Unsupported { .. } => Unsupported,
            Self::Data(error) => data_failure(error),
            Self::Binding(_)
            | Self::Version { .. }
            | Self::Reports
            | Self::Bounds(_)
            | Self::Neighbor { .. } => InvalidInput,
            Self::MissingReferences(_) => IncompleteNeighborhood,
            #[cfg(feature = "java-26-3")]
            Self::StartCount(count) if *count < 289 => IncompleteNeighborhood,
            #[cfg(feature = "java-26-3")]
            Self::StartCount(_) => InvalidInput,
            #[cfg(feature = "java-26-3")]
            Self::StructuresDisabled => Unsupported,
            #[cfg(feature = "java-26-3")]
            Self::Structures(error) => structure_failure(error),
            #[cfg(feature = "java-26-3")]
            Self::Activation(error) => activation_failure(error),
            Self::Terrain(_) | Self::Biomes(_) | Self::Heights(_) => GenerationFailure,
        }
    }

    /// Additional column needed for atomic activation. Other errors do
    /// not grant permission to extend a write window.
    #[must_use]
    pub const fn required_destination(&self) -> Option<ChunkPos> {
        #[cfg(feature = "java-26-3")]
        if let Self::Activation(crate::activation_263::Error::Destination([x, z])) = self {
            return Some(ChunkPos(*x, *z));
        }
        None
    }
}

fn data_failure(error: &DataError) -> ErrorClass {
    match error {
        DataError::UnsupportedVersion(_) => ErrorClass::Unsupported,
        DataError::VersionMismatch { .. }
        | DataError::Manifest(_)
        | DataError::Unexpected(_)
        | DataError::Integrity(_)
        | DataError::TooLarge(_)
        | DataError::InvalidPath(_)
        | DataError::Missing(_)
        | DataError::Json { .. } => ErrorClass::InvalidInput,
        _ => ErrorClass::GenerationFailure,
    }
}

#[cfg(feature = "java-26-3")]
fn structure_failure(error: &crabgen_java_26_3::structures::Error) -> ErrorClass {
    use crabgen_java_26_3::structures::Error as Structure;
    match error {
        Structure::AmbiguousOrder(_) => ErrorClass::AmbiguousOrder,
        Structure::InvalidOrder(_)
        | Structure::Profile
        | Structure::Chunk(_)
        | Structure::Owner(..)
        | Structure::Field(_)
        | Structure::Data(_) => ErrorClass::InvalidInput,
        _ => ErrorClass::GenerationFailure,
    }
}

#[cfg(feature = "java-26-3")]
fn activation_failure(error: &crate::activation_263::Error) -> ErrorClass {
    use crate::activation_263::Error as Activation;
    match error {
        Activation::Destination(_) | Activation::Missing(_) => ErrorClass::IncompleteNeighborhood,
        Activation::Deferred(_) => ErrorClass::Unsupported,
        Activation::Registry
        | Activation::Chunk(_)
        | Activation::Window
        | Activation::Offset(_)
        | Activation::Brightness { .. }
        | Activation::Count => ErrorClass::InvalidInput,
    }
}

#[cfg(feature = "java-26-3")]
mod history {
    use crate::{
        ErrorClass,
        feature_263::{HistoryError, PlanError, RunError},
    };

    impl PlanError {
        /// Classify invalid source requests and incomplete writer coverage.
        #[must_use]
        pub const fn class(&self) -> ErrorClass {
            match self {
                Self::Incomplete { .. } => ErrorClass::IncompleteNeighborhood,
                Self::Empty | Self::Duplicate(_) | Self::Bounds(_) => ErrorClass::InvalidInput,
            }
        }
    }

    impl<E> HistoryError<E> {
        /// A conflict requires revalidation of all observed receivers.
        #[must_use]
        pub const fn class(&self) -> ErrorClass {
            match self {
                Self::Conflict { .. } => ErrorClass::StaleDependencies,
                Self::Plan(plan) => plan.class(),
                Self::Read { .. } => ErrorClass::GenerationFailure,
            }
        }
    }

    impl<E> RunError<E> {
        /// A host callback failure may also carry the caller's cancellation
        /// reason. Inspect the underlying error before starting another run.
        #[must_use]
        pub const fn class(&self) -> ErrorClass {
            match self {
                Self::Ownership => ErrorClass::StaleDependencies,
                Self::Load { .. } | Self::Placement(_) => ErrorClass::GenerationFailure,
            }
        }
    }
}

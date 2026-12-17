//! Contract 0.2 consumer checks. Cache-backed tests use the public API only.
#![cfg(test)]

#[cfg(feature = "java-26-3")]
use crabgen_engine::DataPack;
use crabgen_engine::{
    CONTRACT_VERSION, ChunkPos, DataError, Error, ErrorClass, PROFILES, Retry, open_data,
};
#[cfg(any(feature = "java-26-3", feature = "java-26-4"))]
use crabgen_engine::{
    Dimension, Operation, Preset, Stage, StructureMode, Support, TerrainInputs, World, WorldId,
};

#[test]
fn cache_admission_preserves_the_class_and_source() {
    use std::error::Error as _;
    // An existing regular file is never a cache directory.
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let Some(profile) = PROFILES.first() else {
        for release in ["26.3", "26.4"] {
            assert!(matches!(
                open_data(&file, release),
                Err(Error::Release(name)) if name == release
            ));
        }
        return;
    };
    let release = profile.release;
    assert_eq!(
        open_data(&file, "other").unwrap_err().class(),
        ErrorClass::Unsupported
    );
    let invalid = open_data(&file, release).unwrap_err();
    assert_eq!(invalid.class(), ErrorClass::InvalidInput);
    assert!(matches!(invalid, Error::Data(DataError::Unexpected(_))));
    let io = open_data(file.join("unreachable"), release).unwrap_err();
    assert_eq!(io.class().retry(), Retry::Stop);
    let data = io.source().unwrap().downcast_ref::<DataError>().unwrap();
    assert!(data.source().unwrap().is::<std::io::Error>());
    let dir = std::env::temp_dir().join(format!("crabgen-invalid-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("manifest.json");
    std::fs::write(&path, "{}").unwrap();
    let corrupt = open_data(&dir, release).unwrap_err();
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
    assert_eq!(corrupt.class(), ErrorClass::InvalidInput);
    assert!(matches!(corrupt, Error::Data(DataError::Manifest(_))));
}

#[cfg(feature = "java-26-3")]
#[test]
#[ignore = "requires CRABGEN_RAW_263 without reports"]
fn verified_raw_cache_is_inspectable_but_cannot_bind() {
    let path = std::env::var_os("CRABGEN_RAW_263").unwrap();
    let raw = DataPack::open_for(&path, "26.3").unwrap();
    assert!(!raw.has_reports());
    for error in [
        open_data(&path, "26.3").unwrap_err(),
        World::normal_overworld(WorldId(1), "26.3", 0, &raw).unwrap_err(),
    ] {
        assert_eq!(error.class().retry(), Retry::CorrectInput);
        assert!(matches!(error, Error::Reports));
    }
}

#[test]
fn version_and_failure_routing_are_independent_of_java() {
    assert_eq!(CONTRACT_VERSION, (0, 2));
    for (error, class, retry) in [
        (
            Error::Release("unknown".into()),
            ErrorClass::Unsupported,
            Retry::Stop,
        ),
        (
            Error::Reports,
            ErrorClass::InvalidInput,
            Retry::CorrectInput,
        ),
        (
            Error::Binding(ChunkPos(1, 2)),
            ErrorClass::InvalidInput,
            Retry::CorrectInput,
        ),
        (
            Error::MissingReferences(ChunkPos(-1, 2)),
            ErrorClass::IncompleteNeighborhood,
            Retry::CompleteInputs,
        ),
    ] {
        assert_eq!(error.class(), class);
        assert_eq!(error.class().retry(), retry);
        assert_eq!(error.required_destination(), None);
    }
    assert_eq!(ErrorClass::GenerationFailure.retry(), Retry::Stop);
    assert_eq!(ErrorClass::AmbiguousOrder.retry(), Retry::ResolveOrder);
    assert_eq!(ErrorClass::StaleDependencies.retry(), Retry::Refresh);
}

#[cfg(any(feature = "java-26-3", feature = "java-26-4"))]
fn check(world: &World, structure_mode: StructureMode, terrain: TerrainInputs) {
    let caps = world.capabilities();
    let profile = caps.profile();
    assert_eq!(profile, world.binding().profile);
    assert_eq!(caps.dimension(), Dimension::Overworld);
    assert_eq!(caps.preset(), Preset::Normal);
    assert_eq!(caps.structures(), structure_mode);
    assert_eq!(caps.terrain_inputs(), terrain);
    assert_eq!(caps.quart_stage(), world.quart_stage());
    for step in profile.generation {
        let op = Operation::Stage(step.target);
        let expected = if step.target == caps.quart_stage()
            || (step.target == Stage::Terrain && terrain != TerrainInputs::Unavailable)
            || (matches!(
                step.target,
                Stage::StructureStarts | Stage::StructureReferences
            ) && structure_mode == StructureMode::Enabled)
        {
            Support::Executable
        } else {
            Support::Unsupported
        };
        assert_eq!(caps.stage(step.target), expected);
        assert_eq!(caps.support(op), expected);
        assert_eq!(caps.require(op).is_ok(), expected == Support::Executable);
    }
    assert_eq!(
        caps.require(Operation::Activation).unwrap_err().class(),
        ErrorClass::Unsupported
    );
    assert_eq!(
        caps.require(Operation::Stage(Stage::Full))
            .unwrap_err()
            .class(),
        ErrorClass::Unsupported
    );
}

#[cfg(feature = "java-26-3")]
mod current {
    use super::*;
    use crabgen_engine::{
        activation::{Column, Kind},
        feature_263::{FeatureStep, HistoryError, PlanError, RunError, Writers},
    };

    #[test]
    fn activation_light_failures_require_distinct_host_actions() {
        use crabgen_engine::activation_263::Error as Activation;

        let position = [2, -62, 2];
        for (failure, class, retry) in [
            (
                Activation::Brightness {
                    position,
                    value: 16,
                },
                ErrorClass::InvalidInput,
                Retry::CorrectInput,
            ),
            (
                Activation::Missing(position),
                ErrorClass::IncompleteNeighborhood,
                Retry::CompleteInputs,
            ),
            (
                Activation::Deferred(position),
                ErrorClass::Unsupported,
                Retry::Stop,
            ),
        ] {
            let error = Error::from(failure);
            assert_eq!(error.class(), class);
            assert_eq!(error.class().retry(), retry);
            assert_eq!(error.required_destination(), None);
        }
    }

    #[test]
    #[ignore = "requires CRABGEN_DATA_263 with reports"]
    fn sampled_raw_light_must_fit_four_bits() {
        let data = open_data(std::env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
        let world = World::normal_overworld(WorldId(9), "26.3", 0, &data).unwrap();
        let planner = world.activation_planner().unwrap();
        let mut marks = [const { Vec::new() }; 24];
        marks[0].push(0x222);
        let columns = [Column {
            chunk: [0, 0],
            marks: &marks,
        }];
        let position = [2, -62, 2];
        let mushroom = world.blocks().default_state("brown_mushroom").unwrap();
        let stone = world.blocks().default_state("stone").unwrap();
        let run = |light| {
            planner.transition_window(
                &columns,
                |at| Some(if at == position { mushroom } else { stone }),
                |_, _| false,
                |at| {
                    assert_eq!(at, position);
                    light
                },
            )
        };
        for invalid in [16, u8::MAX] {
            let error = run(Some(invalid)).unwrap_err();
            assert_eq!(error.class(), ErrorClass::InvalidInput);
            assert_eq!(error.class().retry(), Retry::CorrectInput);
            assert_eq!(error.required_destination(), None);
        }
        assert_eq!(
            run(None).unwrap_err().class(),
            ErrorClass::IncompleteNeighborhood
        );
        assert_eq!(run(Some(12)).unwrap().changes, []);
        assert_eq!(run(Some(15)).unwrap().changes[0].position, position);
    }

    #[test]
    fn stale_or_incomplete_writer_history_cannot_be_used() {
        let writer = ChunkPos(0, 0);
        let step = FeatureStep::new(&[writer], |at| {
            let bits = u16::from(at == ChunkPos(1, 1));
            Ok::<_, ()>(Writers::from_bits(bits).unwrap())
        })
        .unwrap_err();
        assert!(matches!(
            step,
            HistoryError::Conflict {
                writer: ChunkPos(0, 0)
            }
        ));
        assert_eq!(step.class(), ErrorClass::StaleDependencies);
        let partial = PlanError::Incomplete {
            target: writer,
            writer,
        };
        assert_eq!(partial.class(), ErrorClass::IncompleteNeighborhood);
        assert_eq!(
            RunError::Placement("cancelled").class(),
            ErrorClass::GenerationFailure
        );
    }

    #[test]
    #[ignore = "requires CRABGEN_DATA_263 with reports"]
    fn both_structure_modes_require_their_advertised_inputs() {
        let data =
            DataPack::open_for(std::env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
        let id = WorldId(7);
        let first = World::normal_overworld(id, "26.3", 12345, &data).unwrap();
        check(&first, StructureMode::Disabled, TerrainInputs::Fresh);
        assert_eq!(
            first.capabilities().stage(Stage::NoiseBiomes),
            Support::Unsupported
        );
        for op in [Operation::FeaturePlan, Operation::FeatureRecovery] {
            first.capabilities().require(op).unwrap();
        }
        let at = ChunkPos(1022, 1029);
        assert_eq!(
            first.structure_starts(at).unwrap_err().class(),
            ErrorClass::Unsupported
        );
        let mut worker = first.worker();
        let inputs = at
            .biome_window()
            .unwrap()
            .map(|pos| worker.biomes(pos).unwrap());
        let plain = worker.terrain(at, inputs.each_ref()).unwrap();
        let other = World::normal_overworld_with_structures(id, "26.3", 12345, &data).unwrap();
        check(
            &other,
            StructureMode::Enabled,
            TerrainInputs::FreshWithReferences,
        );
        for op in [Operation::FeaturePlan, Operation::FeatureRecovery] {
            assert!(other.capabilities().require(op).is_err());
        }
        let mut structured = other.worker();
        let outside = ChunkPos(i32::MAX, 0);
        for error in [
            structured.fresh_terrain(outside).unwrap_err(),
            structured.terrain(outside, inputs.each_ref()).unwrap_err(),
            other.structure_references(outside, &[]).unwrap_err(),
        ] {
            assert_eq!(error.class().retry(), Retry::CorrectInput);
            assert!(matches!(error, Error::Bounds(_)));
        }
        assert_eq!(
            structured.fresh_terrain(at).unwrap_err().class(),
            ErrorClass::IncompleteNeighborhood
        );
        let starts = at
            .start_window()
            .unwrap()
            .map(|pos| other.structure_starts(pos).unwrap());
        let owners = starts.each_ref();
        assert_eq!(
            other
                .structure_references(at, &owners[..288])
                .unwrap_err()
                .class(),
            ErrorClass::IncompleteNeighborhood
        );
        let links = other.structure_references(at, &owners).unwrap();
        assert_eq!(
            structured
                .terrain_with_references(at, inputs.each_ref(), &links)
                .unwrap_err()
                .class(),
            ErrorClass::InvalidInput
        );
        let full = structured
            .fresh_terrain_with_references(at, &links)
            .unwrap();
        assert_ne!(full.chunk.blocks, plain.chunk.blocks);
        assert_eq!(full.updates, plain.updates);
        for world in [&first, &other] {
            activation(world);
        }
    }

    fn activation(world: &World) {
        assert_eq!(
            world.capabilities().support(Operation::Activation),
            Support::Partial
        );
        let planner = world.activation_planner().unwrap();
        let state = |name| world.blocks().default_state(name).unwrap();
        let read = |at: [i32; 3]| {
            Some(state(match at {
                [-1 | 0, 0, 8] => "water",
                [-1, -1, 8] => "magma_block",
                _ => "stone",
            }))
        };
        let mut marks = std::array::from_fn(|_| Vec::new());
        marks[4] = vec![0x80f, 0x80f];
        let empty = std::array::from_fn(|_| Vec::new());
        let columns = [
            Column {
                chunk: [-1, 0],
                marks: &marks,
            },
            Column {
                chunk: [0, 0],
                marks: &empty,
            },
        ];
        let run = |columns: &[Column<'_>]| {
            planner.transition_window(columns, read, |_, _| false, |_| None)
        };
        let blocked = run(&columns[..1]).unwrap_err();
        assert_eq!(blocked.class(), ErrorClass::IncompleteNeighborhood);
        assert_eq!(blocked.required_destination(), Some(ChunkPos(0, 0)));
        let complete = run(&columns).unwrap();
        assert_eq!(complete.changes.len(), 1);
        assert_eq!(complete.changes[0].position, [-1, 0, 8]);
        assert_eq!(complete.queues.ticks[0].position, [0, 0, 8]);
        assert_eq!(complete.queues.ticks[0].kind, Kind::Water);
        assert!(complete.queues.attempts > u32::try_from(complete.queues.ticks.len()).unwrap());
        assert_eq!(run(&columns).unwrap(), complete);
        assert_eq!(columns[0].marks[4], [0x80f, 0x80f]);
    }
}

#[cfg(feature = "java-26-4")]
#[test]
#[ignore = "requires CRABGEN_DATA with reports"]
fn graph_stages_do_not_enable_unsupported_workers() {
    let path = std::env::var_os("CRABGEN_DATA").unwrap();
    let data = open_data(&path, "26.4").unwrap();
    #[cfg(feature = "java-26-3")]
    {
        let mixed = open_data(&path, "26.3").unwrap_err();
        assert_eq!(mixed.class(), ErrorClass::InvalidInput);
        assert!(matches!(
            mixed,
            Error::Data(DataError::VersionMismatch { .. })
        ));
        let disabled =
            World::normal_overworld_with_structures(WorldId(7), "26.4", 12345, &data).unwrap_err();
        assert_eq!(disabled.class(), ErrorClass::Unsupported);
    }
    let world = World::normal_overworld(WorldId(7), "26.4", 12345, &data).unwrap();
    check(&world, StructureMode::Disabled, TerrainInputs::Unavailable);
    assert_eq!(
        world.capabilities().support(Operation::Activation),
        Support::Unsupported
    );
    assert_eq!(
        world.capabilities().support(Operation::FeatureRecovery),
        Support::Unsupported
    );
    assert_eq!(
        world.capabilities().support(Operation::FeaturePlan),
        Support::Unsupported
    );
    #[cfg(feature = "java-26-3")]
    assert_eq!(
        world.activation_planner().unwrap_err().class(),
        ErrorClass::Unsupported
    );
    let at = ChunkPos(0, 0);
    let mut worker = world.worker();
    assert_eq!(worker.biomes(at).unwrap().position(), at);
    assert_eq!(
        worker.fresh_terrain(at).unwrap_err().class(),
        ErrorClass::Unsupported
    );
}

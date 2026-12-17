//! Direct fresh generation dependencies from the `ChunkStatusVectors` probe.

use crabgen_worldgen::stage::{
    Profile, Stage,
    Stage::{
        Biomes, Empty, Features, Full, InitializeLight, Light, NoiseBiomes, Spawn,
        StructureReferences as References, StructureStarts as Starts, Terrain,
    },
    Step,
};

const fn step(target: Stage, direct: &'static [Stage], writes: Option<u8>) -> Step {
    Step {
        target,
        direct,
        writes,
    }
}

/// Java 26.4 generation pyramid. Distances are in chunks.
pub const PROFILE: Profile = Profile {
    release: "26.4",
    data_version: 5136,
    generation: &[
        step(Empty, &[], None),
        step(Starts, &[Empty], None),
        step(References, &[Starts; 9], None),
        step(
            NoiseBiomes,
            &[
                References, Empty, Empty, Empty, Empty, Empty, Empty, Empty, Empty,
            ],
            None,
        ),
        step(Biomes, &[NoiseBiomes, NoiseBiomes], None),
        step(
            Terrain,
            &[
                Biomes, Starts, Starts, Starts, Starts, Starts, Starts, Starts, Starts,
            ],
            Some(0),
        ),
        step(
            Features,
            &[
                Terrain, Terrain, Starts, Starts, Starts, Starts, Starts, Starts, Starts,
            ],
            Some(1),
        ),
        step(InitializeLight, &[Features], None),
        step(Light, &[InitializeLight; 2], None),
        step(Spawn, &[Light, Features], None),
        step(Full, &[Spawn], None),
    ],
};

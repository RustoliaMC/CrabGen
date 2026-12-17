//! Direct fresh generation dependencies from the `LiveStatus` probe.

use crabgen_worldgen::stage::{
    Profile, Stage,
    Stage::{
        Biomes, Empty, Features, Full, InitializeLight, Light, Spawn,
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

/// Java 26.3 generation pyramid. Distances are in chunks.
pub const PROFILE: Profile = Profile {
    release: "26.3",
    data_version: 5023,
    generation: &[
        step(Empty, &[], None),
        step(Starts, &[Empty], None),
        step(References, &[Starts; 9], None),
        step(
            Biomes,
            &[
                References, Starts, Starts, Starts, Starts, Starts, Starts, Starts, Starts,
            ],
            None,
        ),
        step(
            Terrain,
            &[
                Biomes, Biomes, Starts, Starts, Starts, Starts, Starts, Starts, Starts,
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
        step(Spawn, &[Light, Biomes], None),
        step(Full, &[Spawn], None),
    ],
};

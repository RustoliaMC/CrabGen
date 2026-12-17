//! The stock mineshaft grid nominates every chunk. A separate legacy
//! frequency draw decides which chunks need the shared network builder.

use super::{Error, Terrain};
use crabgen_data::DataPack;
use crabgen_worldgen::{
    mineshaft::{Candidates, SET, Start},
    random::{LegacyRandom, RandomSource, WorldgenRandom},
};

#[derive(Debug)]
pub(super) struct Mineshafts<'a> {
    seed: i64,
    candidates: Candidates<'a>,
}

impl<'a> Mineshafts<'a> {
    pub(super) fn new(data: &DataPack, terrain: &'a Terrain) -> Result<Self, Error> {
        let descriptor = data.worldgen("structure_set", SET)?;
        let rule = &descriptor["placement"];
        if rule["type"] != "minecraft:random_spread"
            || rule["spacing"] != 1
            || rule["separation"] != 0
            || rule["salt"] != 0
            || rule["frequency_reduction_method"] != "legacy_type_3"
            || rule["frequency"] != 0.004
            || rule.as_object().is_none_or(|object| object.len() != 6)
        {
            return Err(Error::Field("mineshaft placement"));
        }
        let seed = terrain.seed();
        Ok(Self {
            seed,
            candidates: Candidates::new(data, seed, terrain.biomes())?,
        })
    }

    pub(super) fn in_chunk(&self, chunk: [i32; 2]) -> Result<Option<Start>, Error> {
        if !allows(self.seed, chunk) {
            return Ok(None);
        }
        Ok(self.candidates.select(chunk)?)
    }
}

fn allows(seed: i64, [x, z]: [i32; 2]) -> bool {
    let mut random = WorldgenRandom::new(LegacyRandom::new(0));
    random.set_large_feature_seed(seed, x, z);
    // The JSON threshold is rounded once to float before double comparison.
    random.next_double() < f64::from(0.004_f32)
}

#[cfg(test)]
mod tests {
    use super::allows;
    #[test]
    fn candidates_still_require_variant_selection() {
        for (seed, chunk) in [
            (12345, [1029, 1017]),
            (12345, [1_695_175, -480_231]),
            (0, [-480_707, -146_474]),
        ] {
            assert!(allows(seed, chunk));
        }
        assert!(!allows(0, [-1, -1]));
    }
}

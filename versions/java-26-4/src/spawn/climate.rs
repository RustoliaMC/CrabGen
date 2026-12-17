//! The two stock radial passes operate on unrounded block positions.
//! Only climate sampling snaps down to the quart grid.

use super::{Error, Origin};
use crate::density::{Id, Router, Sampler};
use crabgen_data::DataPack;
use crabgen_worldgen::climate::quantize;
use serde_json::Value;

struct Target {
    field: Id,
    min: i64,
    max: i64,
}

impl Target {
    fn parse(router: &Router, key: &str, bounds: &Value) -> Result<Self, Error> {
        let field = router.resolve(key).ok_or(Error::Target)?;
        let [low, high]: [f32; 2] =
            serde_json::from_value(bounds.clone()).map_err(|_| Error::Target)?;
        if !(-2.0..=2.0).contains(&low) || !(low..=2.0).contains(&high) {
            return Err(Error::Target);
        }
        Ok(Self {
            field,
            min: quantize(low),
            max: quantize(high),
        })
    }

    fn penalty(&self, sampler: &Sampler<'_>, at: [i32; 3]) -> i64 {
        let point = quantize(sampler.eval(self.field, at));
        // Climate.Parameter.distance counts a point on the upper endpoint
        // as one unit outside the interval.
        let delta = 0.max(self.min - point).max(point - self.max + 1);
        delta * delta
    }
}

impl Origin {
    /// Locate the stock generator's climate origin for a seeded noise-based
    /// Overworld. No block or biome volumes are required for this step.
    ///
    /// # Errors
    ///
    /// Rejects missing or unsupported spawn targets in the 26.4 cache.
    pub fn find(pack: &DataPack, router: &Router) -> Result<Self, Error> {
        let settings = pack.worldgen("noise_settings", router.preset().settings())?;
        let targets = settings["spawn_target"].as_array().ok_or(Error::Target)?;
        let mut groups = Vec::new();
        for group in targets {
            let mut axes = Vec::new();
            for (key, bounds) in group.as_object().ok_or(Error::Target)? {
                axes.push(Target::parse(router, key, bounds)?);
            }
            if axes.is_empty() {
                return Err(Error::Target);
            }
            groups.push(axes);
        }
        let sampler = router.sampler();
        let (first, rest) = groups.split_first().ok_or(Error::Target)?;
        Ok(search(|[x, z]| {
            let at = [x & !3, 0, z & !3];
            let score = |group: &Vec<Target>| {
                group
                    .iter()
                    .map(|axis| axis.penalty(&sampler, at))
                    .sum::<i64>()
            };
            let fit = rest.iter().map(score).fold(score(first), i64::min);
            fit * 2048_i64.pow(2) + i64::from(x).pow(2) + i64::from(z).pow(2)
        }))
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Java truncates the radial offsets toward zero before adding the center"
)]
pub(super) fn search(mut score: impl FnMut([i32; 2]) -> i64) -> Origin {
    let mut best = [0, 0];
    let mut cost = score(best);
    for (limit, step) in [(2048.0_f32, 512.0_f32), (512.0, 32.0)] {
        let [x, z] = best;
        let mut radius = step;
        let mut angle = 0.0_f32;
        while radius <= limit {
            let phase = f64::from(angle);
            let candidate = [
                x + (phase.sin() * f64::from(radius)) as i32,
                z + (phase.cos() * f64::from(radius)) as i32,
            ];
            let value = score(candidate);
            if value < cost {
                cost = value;
                best = candidate;
            }
            angle += step / radius;
            if f64::from(angle) > std::f64::consts::TAU {
                angle = 0.0;
                radius += step;
            }
        }
    }
    Origin { block: best }
}

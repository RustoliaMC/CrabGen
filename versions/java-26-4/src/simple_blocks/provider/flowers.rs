//! Flower forest, meadow and plains noise providers use a fixed legacy
//! source. Only the threshold provider advances the current feature stream.

use super::{BlockRegistry, Error, Pos, Random, RandomSource, Target, Value, index, state};
use crabgen_worldgen::{
    noise::{NoiseParameters, NormalNoise},
    random::LegacyRandom,
};

#[derive(Debug)]
enum Choice {
    Noise(Vec<Target>),
    Meadow {
        states: Vec<Target>,
        slow: NormalNoise,
        scale: f32,
    },
    Threshold {
        threshold: f32,
        chance: f32,
        low: Vec<Target>,
        high: Vec<Target>,
        fallback: Target,
    },
}

#[derive(Debug)]
pub(in crate::simple_blocks) struct Flowers {
    noise: NormalNoise,
    scale: f32,
    choice: Choice,
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "stock provider parameters are floats"
)]
fn parameter(v: &Value, min: f64, max: f64) -> Result<f32, Error> {
    v.as_f64()
        .filter(|f| (min..=max).contains(f))
        .map(|f| f as f32)
        .ok_or(Error::Field("flower parameter"))
}

fn sampler(raw: &Value, seed: i64) -> Result<NormalNoise, Error> {
    if raw.as_object().is_none_or(|o| o.len() != 2) {
        return Err(Error::Field("flower noise parameters"));
    }
    let params = NoiseParameters {
        base_octave: raw["base_octave"]
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or(Error::Field("base octave"))?,
        base_amplitude: raw["base_amplitude"]
            .as_f64()
            .ok_or(Error::Field("base amplitude"))?,
        ..NoiseParameters::default()
    };
    Ok(NormalNoise::new(&mut LegacyRandom::new(seed), params)?)
}

fn states(blocks: &BlockRegistry, raw: &Value) -> Result<Vec<Target>, Error> {
    raw.as_array()
        .filter(|v| (1..=32).contains(&v.len()))
        .ok_or(Error::Field("flower palette"))?
        .iter()
        .map(|v| state(blocks, v))
        .collect()
}

impl Flowers {
    pub(super) fn parse(blocks: &BlockRegistry, raw: &Value) -> Result<Self, Error> {
        let seed = raw["seed"].as_i64().ok_or(Error::Field("flower seed"))?;
        let noise = sampler(&raw["noise"], seed)?;
        let scale = parameter(&raw["scale"], 1e-6, 1.0)?;
        let choice = match raw["type"].as_str() {
            Some("minecraft:noise") => Choice::Noise(states(blocks, &raw["states"])?),
            Some("minecraft:dual_noise")
                if raw["variety"]
                    .as_array()
                    .is_some_and(|v| v.as_slice() == [1, 3]) =>
            {
                Choice::Meadow {
                    states: states(blocks, &raw["states"])?,
                    slow: sampler(&raw["slow_noise"], seed)?,
                    scale: parameter(&raw["slow_scale"], 1e-6, 1.0)?,
                }
            }
            Some("minecraft:noise_threshold") => Choice::Threshold {
                threshold: parameter(&raw["threshold"], -1.0, 1.0)?,
                chance: parameter(&raw["high_chance"], 0.0, 1.0)?,
                low: states(blocks, &raw["low_states"])?,
                high: states(blocks, &raw["high_states"])?,
                fallback: state(blocks, &raw["default_state"])?,
            },
            _ => return Err(Error::Field("flower provider")),
        };
        Ok(Self {
            noise,
            scale,
            choice,
        })
    }

    pub(super) fn sample(&self, at: Pos, random: &mut Random) -> Result<Target, Error> {
        let [x, y, z] = at.map(|c| f64::from(c) * f64::from(self.scale));
        let noise = self.noise.sample(x, y, z);
        Ok(match &self.choice {
            Choice::Noise(states) => states[palette(noise, states.len())],
            Choice::Meadow {
                states,
                slow,
                scale,
            } => {
                // Only the selected palette slot is observable. The omitted
                // slow samples are pure and cannot affect the RNG.
                let count = variety(slow_sample(slow, *scale, at));
                let slot =
                    i32::try_from(palette(noise, count)).map_err(|_| Error::Field("variety"))?;
                let [x, y, z] = at;
                let offset = [
                    x.wrapping_add(54_545 * slot),
                    y,
                    z.wrapping_add(34_234 * slot),
                ];
                let value = slow_sample(slow, *scale, offset);
                states[palette(value, states.len())]
            }
            Choice::Threshold {
                threshold,
                chance,
                low,
                high,
                fallback,
            } => {
                if noise < *threshold {
                    low[index(random, low.len())?]
                } else if random.next_float() < *chance {
                    high[index(random, high.len())?]
                } else {
                    *fallback
                }
            }
        })
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "the JVM narrows coordinates before multiplying the slow scale"
)]
fn slow_sample(noise: &NormalNoise, scale: f32, at: Pos) -> f32 {
    let [x, y, z] = at.map(|v| f64::from(v as f32 * scale));
    noise.sample(x, y, z)
}

#[expect(
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "the floating bin lies in [0, size) and the list has at most 32 entries"
)]
fn palette(noise: f32, size: usize) -> usize {
    (f32::midpoint(1.0, noise).clamp(0.0, 0.9999) * size as f32) as usize
}

#[expect(
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation,
    reason = "stock clamped mapping to 1 through 4, truncated toward zero"
)]
fn variety(noise: f32) -> usize {
    (1.0 + 3.0 * f64::midpoint(f64::from(noise), 1.0).clamp(0.0, 1.0)) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_and_variety_have_distinct_upper_bounds() {
        assert_eq!(palette(-1.1, 8), 0);
        assert_eq!(palette(0.0, 8), 4);
        assert_eq!(palette(1.1, 8), 7);
        assert_eq!(variety(-1.0), 1);
        assert_eq!(variety(0.0), 2);
        assert_eq!(variety(1.0), 4);
    }
}

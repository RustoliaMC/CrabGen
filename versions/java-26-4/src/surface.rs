//! Java 26.4 Overworld surface depth, secondary noise and badlands bands.
//!
//! Construct once per world. All evaluations are independent of traversal
//! order and access only the seed-dependent table and noise samplers.

use crate::density::{self, Router};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::{
    noise::NormalNoise,
    random::{InvalidBound, PositionalRandom, RandomSource, Xoroshiro, XoroshiroFactory},
};

#[cfg(test)]
mod tests;

/// Failure to prepare the surface material samplers.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A required named noise is missing or invalid.
    #[error(transparent)]
    Noise(#[from] density::Error),
    /// The supplied block registry lacks a required default state.
    #[error("missing surface block {0}")]
    MissingBlock(&'static str),
    /// The seeded random source rejected a palette draw.
    #[error(transparent)]
    Random(#[from] InvalidBound),
}

/// Immutable material inputs for the default Overworld.
///
/// ```no_run
/// use crabgen_data::{DataPack, blocks::BlockRegistry};
/// use crabgen_java_26_4::{density::Router, surface::Surface};
///
/// let seed = 12345;
/// let data = DataPack::open("test/runs/data-dev/26.4")?;
/// let blocks = BlockRegistry::load(&data)?;
/// let router = Router::overworld(&data, seed)?;
/// let surface = Surface::new(seed, &router, &data, &blocks)?;
/// assert_eq!(surface.bandlands([10, -64, 20]), surface.bandlands([10, 128, 20]));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct Surface {
    random: XoroshiroFactory,
    depth_noise: NormalNoise,
    secondary: NormalNoise,
    offset: NormalNoise,
    bands: [StateId; 192],
}

impl Surface {
    /// Prepare a world using the same signed seed and data as the router.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] for unavailable or invalid noise parameters, missing
    /// terracotta states or a rejected random bound.
    pub fn new(
        seed: i64,
        router: &Router,
        data: &DataPack,
        registry: &BlockRegistry,
    ) -> Result<Self, Error> {
        let random = Xoroshiro::new(seed).fork_positional();
        let colors = Colors::load(registry)?;
        Ok(Self {
            random,
            depth_noise: router.noise(data, "minecraft:surface")?,
            secondary: router.noise(data, "minecraft:surface_secondary")?,
            offset: router.noise(data, "minecraft:clay_bands_offset")?,
            bands: build_bands(random, &colors)?,
        })
    }

    /// Column surface depth in blocks at absolute X and Z.
    #[must_use]
    pub fn depth(&self, x: i32, z: i32) -> i32 {
        let noise = self.depth_noise.sample_2d(f64::from(x), f64::from(z));
        let jitter = self.random.at(x, 0, z).next_double();
        depth(noise, jitter)
    }

    /// Secondary surface noise at absolute X and Z, widened to Java double.
    #[must_use]
    pub fn secondary(&self, x: i32, z: i32) -> f64 {
        f64::from(self.secondary.sample_2d(f64::from(x), f64::from(z)))
    }

    /// Terracotta state selected by `BandlandsRule` at an absolute block.
    ///
    /// The caller determines where the rule applies. The pattern repeats
    /// vertically every 192 blocks and shifts with horizontal position.
    #[must_use]
    pub fn bandlands(&self, [x, y, z]: [i32; 3]) -> StateId {
        let offset = self.offset.sample_2d(f64::from(x), f64::from(z));
        let index = y.wrapping_add(band_shift(offset)).rem_euclid(192);
        self.bands[index.cast_unsigned() as usize]
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Java narrows double toward zero"
)]
fn depth(noise: f32, jitter: f64) -> i32 {
    (f64::from(noise) * 2.75 + 3.0 + jitter * 0.25) as i32
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Java Math.round(float) returns int"
)]
fn band_shift(noise: f32) -> i32 {
    // Math.round resolves half-integers toward positive infinity. Widen
    // before adding 0.5 so the float just below a tie stays below it.
    (f64::from(noise * 4.0) + 0.5).floor() as i32
}

struct Colors {
    base: StateId,
    orange: StateId,
    yellow: StateId,
    brown: StateId,
    red: StateId,
    white: StateId,
    gray: StateId,
}

impl Colors {
    fn load(registry: &BlockRegistry) -> Result<Self, Error> {
        let state = |name| {
            registry
                .default_state(name)
                .ok_or(Error::MissingBlock(name))
        };
        Ok(Self {
            base: state("minecraft:terracotta")?,
            orange: state("minecraft:orange_terracotta")?,
            yellow: state("minecraft:yellow_terracotta")?,
            brown: state("minecraft:brown_terracotta")?,
            red: state("minecraft:red_terracotta")?,
            white: state("minecraft:white_terracotta")?,
            gray: state("minecraft:light_gray_terracotta")?,
        })
    }
}

fn draw(random: &mut Xoroshiro, bound: i32) -> Result<usize, InvalidBound> {
    Ok(random.next_int_bound(bound)?.cast_unsigned() as usize)
}

fn build_bands(factory: XoroshiroFactory, colors: &Colors) -> Result<[StateId; 192], InvalidBound> {
    let mut random = factory.by_name("minecraft:clay_bands");
    let mut bands = [colors.base; 192];
    let mut index = 0;
    while index < bands.len() {
        index += 1 + draw(&mut random, 5)?;
        if let Some(slot) = bands.get_mut(index) {
            *slot = colors.orange;
        }
        index += 1;
    }

    // The order matters when colored stripes overlap. Vanilla draws
    // thickness before start and clips at the last layer.
    for (color, minimum) in [(colors.yellow, 1), (colors.brown, 2), (colors.red, 1)] {
        let stripes = 6 + draw(&mut random, 10)?;
        for _ in 0..stripes {
            let thickness = minimum + draw(&mut random, 3)?;
            let start = draw(&mut random, 192)?;
            let end = (start + thickness).min(bands.len());
            bands[start..end].fill(color);
        }
    }

    index = 0;
    let count = 9 + draw(&mut random, 7)?;
    for _ in 0..count {
        if index >= bands.len() {
            break;
        }
        bands[index] = colors.white;
        // Boundary checks skip the corresponding random draw.
        if index > 1 && random.next_bool() {
            bands[index - 1] = colors.gray;
        }
        if index + 1 < bands.len() && random.next_bool() {
            bands[index + 1] = colors.gray;
        }
        index += 4 + draw(&mut random, 16)?;
    }
    Ok(bands)
}

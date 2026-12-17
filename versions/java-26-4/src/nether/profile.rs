//! Check the fixed parts of the Nether density graph before specializing the loop.

use super::{
    Biomes, BlendedNoise, BlockRegistry, Carvers, Error, Grid, HEIGHT, MIN_Y, NOISE_HEIGHT,
    SEA_LEVEL, Terrain, surface::Materials,
};
use crabgen_data::DataPack;
use crabgen_worldgen::{
    noise::{BlendedParameters, NoiseParameters, NormalNoise},
    random::LegacyRandom,
};
use serde_json::Value;

impl Terrain {
    /// Load the standard Java 26.4 Nether from a verified cache for this seed.
    ///
    /// # Errors
    ///
    /// Rejects missing or incompatible settings, biomes, states and rules.
    pub fn new(data: &DataPack, seed: i64) -> Result<Self, Error> {
        let dim = data.json("data/minecraft/dimension_type/the_nether.json")?;
        if dim["min_y"] != MIN_Y || dim["height"] != HEIGHT {
            return Err(Error::Profile("dimension_type/the_nether"));
        }
        let settings = data.worldgen("noise_settings", "nether")?;
        if settings["noise"]["min_y"] != MIN_Y
            || settings["noise"]["height"] != NOISE_HEIGHT
            || settings["legacy_random_source"] != true
            || settings["material_rule"] != "minecraft:nether"
            || settings["default_fluid"] != "minecraft:lava"
            || settings["sea_level"] != SEA_LEVEL
            || settings.get("aquifers").is_some()
        {
            return Err(Error::Profile("noise_settings/nether"));
        }
        let router = &settings["noise_router"];
        graph(&router["final_density"])?;
        let blocks = BlockRegistry::load(data)?;
        let state = |name| blocks.default_state(name).ok_or(Error::Profile(name));
        let biomes = Biomes::new(data, seed, router)?;
        let materials = Materials::new(data, seed, &blocks, &biomes)?;
        Ok(Self {
            seed,
            min_y: MIN_Y,
            air: state("air")?,
            lava: state("lava")?,
            bedrock: state("bedrock")?,
            solid: state("netherrack")?,
            blocks,
            biomes,
            base: BlendedNoise::new(&mut LegacyRandom::new(seed), parameters(data)?)?,
            grid: Grid::new([4, 8, 4])?,
            materials,
            carvers: Carvers::nether(seed, data)?,
        })
    }
}

fn parameters(data: &DataPack) -> Result<BlendedParameters, Error> {
    let value = data.worldgen("density_function", "nether/base_3d_noise")?;
    if value["type"] != "minecraft:old_blended_noise" {
        return Err(Error::Profile("nether/base_3d_noise"));
    }
    let number = |key: &'static str| value[key].as_f64().ok_or(Error::Profile(key));
    Ok(BlendedParameters {
        xz_scale: number("xz_scale")?,
        y_scale: number("y_scale")?,
        xz_factor: number("xz_factor")?,
        y_factor: number("y_factor")?,
        smear_scale_multiplier: number("smear_scale_multiplier")?,
    })
}

fn graph(output: &Value) -> Result<(), Error> {
    let squeeze = &output["left"];
    let grid = &squeeze["input"];
    if output["type"] != "minecraft:add"
        || output["right"]["type"] != "minecraft:beardifier"
        || squeeze["type"] != "minecraft:squeeze"
        || grid["type"] != "minecraft:upscale"
        || grid["input"]["type"] != "minecraft:mul"
        || grid["input"]["right"] != 0.64
        || grid["input"]["left"]["type"] != "minecraft:blend_density"
    {
        return Err(Error::Profile("nether density"));
    }
    for (axis, size) in [("x", 4), ("y", 8), ("z", 4)] {
        if grid[axis]["cell_size"] != size || grid[axis]["mode"] != "interpolate_linear" {
            return Err(Error::Profile("nether grid"));
        }
    }
    let bottom = &grid["input"]["left"]["input"];
    let top = &bottom["second"];
    if !slide(bottom, [-8, 24], [0.0, 1.0], 2.5)
        || !slide(top, [104, 128], [1.0, 0.0], 0.9375)
        || top["second"] != "minecraft:nether/base_3d_noise"
    {
        return Err(Error::Profile("nether slides"));
    }
    Ok(())
}

fn slide(node: &Value, range: [i32; 2], values: [f64; 2], limit: f64) -> bool {
    let gradient = &node["alpha"];
    node["type"] == "minecraft:lerp"
        && node["first"] == limit
        && gradient["type"] == "minecraft:gradient"
        && gradient["axis"] == "y"
        && gradient["from_coordinate"] == range[0]
        && gradient["to_coordinate"] == range[1]
        && gradient["from_value"] == values[0]
        && gradient["to_value"] == values[1]
}

pub(super) enum Source {
    Climate(i64),
    Surface(LegacyRandom),
}

pub(super) fn noise(data: &DataPack, key: &str, source: Source) -> Result<NormalNoise, Error> {
    let raw = data.worldgen("noise", key)?;
    let modifiers = match raw.get("amplitude_modifiers") {
        Some(Value::Array(values)) => values
            .iter()
            .map(|n| n.as_f64().ok_or(Error::Profile("noise modifier")))
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(Error::Profile("amplitude_modifiers")),
        None => Vec::new(),
    };
    let params = NoiseParameters {
        base_octave: raw["base_octave"]
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or(Error::Profile("base_octave"))?,
        octave_count: raw
            .get("octave_count")
            .map_or(Some(1), |n| n.as_u64().and_then(|v| u8::try_from(v).ok()))
            .ok_or(Error::Profile("octave_count"))?,
        base_amplitude: raw["base_amplitude"]
            .as_f64()
            .ok_or(Error::Profile("base_amplitude"))?,
        amplitude_modifiers: &modifiers,
        ..NoiseParameters::default()
    };
    match source {
        Source::Climate(seed) => Ok(NormalNoise::legacy_nether(
            &mut LegacyRandom::new(seed),
            params,
        )?),
        Source::Surface(mut random) => Ok(NormalNoise::new(&mut random, params)?),
    }
}

//! Validate the stock End graph before using its specialized volume loop.

use super::{
    BiomeZoom, Biomes, BlendedNoise, BlockRegistry, Error, Grid, HEIGHT, MIN_Y, PALETTE, Simplex,
    Terrain,
};
use crabgen_data::DataPack;
use crabgen_worldgen::{
    noise::BlendedParameters,
    random::{LegacyRandom, RandomSource},
};
use serde_json::Value;

impl Terrain {
    /// Prepare the normal Java 26.4 End for a signed seed.
    ///
    /// # Errors
    ///
    /// Rejects missing or incompatible settings, biomes and block states.
    pub fn new(data: &DataPack, seed: i64) -> Result<Self, Error> {
        let dimension = data.json("data/minecraft/dimension_type/the_end.json")?;
        if dimension["min_y"] != MIN_Y || dimension["height"] != HEIGHT {
            return Err(Error::Profile("dimension_type/the_end"));
        }
        let settings = data.worldgen("noise_settings", "end")?;
        if settings["noise"]["min_y"] != MIN_Y
            || settings["noise"]["height"] != 128
            || settings["legacy_random_source"] != true
            || settings["default_fluid"] != "minecraft:air"
            || settings["sea_level"] != 0
            || settings["material_rule"] != "minecraft:end"
            || settings.get("aquifers").is_some()
        {
            return Err(Error::Profile("noise_settings/end"));
        }
        let material = data.worldgen("material_rule", "end")?;
        if material["type"] != "minecraft:block"
            || material["result_state"] != "minecraft:end_stone"
        {
            return Err(Error::Profile("material_rule/end"));
        }
        graph(data, &settings["noise_router"])?;
        for (_, name) in PALETTE {
            let biome = data.worldgen("biome", name)?;
            if !biome["carvers"].as_array().is_some_and(Vec::is_empty) {
                return Err(Error::Profile("End carvers"));
            }
        }
        let blocks = BlockRegistry::load(data)?;
        let state = |name| blocks.default_state(name).ok_or(Error::Profile(name));
        // The legacy terrain stack and island source each start from the
        // original world seed. The island sampler skips 17,292 prior draws.
        let mut source = LegacyRandom::new(seed);
        source.consume(17_292);
        let islands = Simplex::new(&mut source)?;
        Ok(Self {
            seed,
            min_y: MIN_Y,
            air: state("air")?,
            stone: state("end_stone")?,
            blocks,
            biomes: Biomes {
                islands,
                zoom: BiomeZoom::new(seed),
            },
            base: BlendedNoise::new(&mut LegacyRandom::new(seed), parameters(data)?)?,
            grid: Grid::new([8, 4, 8])?,
        })
    }
}

fn parameters(data: &DataPack) -> Result<BlendedParameters, Error> {
    let raw = data.worldgen("density_function", "end/base_3d_noise")?;
    if raw["type"] != "minecraft:old_blended_noise" {
        return Err(Error::Profile("end/base_3d_noise"));
    }
    let number = |key: &'static str| raw[key].as_f64().ok_or(Error::Profile(key));
    Ok(BlendedParameters {
        xz_scale: number("xz_scale")?,
        y_scale: number("y_scale")?,
        xz_factor: number("xz_factor")?,
        y_factor: number("y_factor")?,
        smear_scale_multiplier: number("smear_scale_multiplier")?,
    })
}

fn graph(data: &DataPack, router: &Value) -> Result<(), Error> {
    let output = &router["final_density"];
    let squeeze = &output["left"];
    let grid = &squeeze["input"];
    if router["erosion"] != "minecraft:end/islands"
        || output["type"] != "minecraft:add"
        || output["right"]["type"] != "minecraft:beardifier"
        || squeeze["type"] != "minecraft:squeeze"
        || grid["type"] != "minecraft:upscale"
        || grid["input"]["type"] != "minecraft:mul"
        || grid["input"]["right"] != 0.64
        || grid["input"]["left"]["type"] != "minecraft:blend_density"
    {
        return Err(Error::Profile("end density"));
    }
    for (axis, size) in [("x", 8), ("y", 4), ("z", 8)] {
        if grid[axis]["cell_size"] != size || grid[axis]["mode"] != "interpolate_linear" {
            return Err(Error::Profile("end grid"));
        }
    }
    let bottom = &grid["input"]["left"]["input"];
    let top = &bottom["second"];
    if !slide(bottom, [4, 32], [0.0, 1.0], -0.234_375)
        || !slide(top, [56, 312], [1.0, 0.0], -23.4375)
        || top["second"] != "minecraft:end/sloped_cheese"
    {
        return Err(Error::Profile("end slides"));
    }
    let sum = data.worldgen("density_function", "end/sloped_cheese")?;
    let field = data.worldgen("density_function", "end/islands")?;
    if sum["type"] != "minecraft:add"
        || sum["left"] != "minecraft:end/islands"
        || sum["right"] != "minecraft:end/base_3d_noise"
        || field["type"] != "minecraft:cache"
        || field["input"]["type"] != "minecraft:max"
        || field["input"]["right"]["type"] != "minecraft:end_outer_islands"
        || !central(&field["input"]["left"])
    {
        return Err(Error::Profile("end islands"));
    }
    Ok(())
}

fn central(slice: &Value) -> bool {
    let product = &slice["input"];
    let offset = &product["left"];
    let clamp = &offset["left"];
    let height = &clamp["input"];
    let distance = &height["right"];
    slice["type"] == "minecraft:slice"
        && slice["axis"] == "y"
        && slice["coordinate"] == 0
        && product["type"] == "minecraft:mul"
        && product["right"] == 0.007_812_5
        && offset["type"] == "minecraft:sub"
        && offset["right"] == 8.0
        && clamp["type"] == "minecraft:clamp"
        && clamp["min"] == -100.0
        && clamp["max"] == 80.0
        && height["type"] == "minecraft:sub"
        && height["left"] == 100.0
        && distance["type"] == "minecraft:distance_to_point"
        && distance["metric"] == "euclidean"
        && distance["point"] == serde_json::json!([0, 0, 0])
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

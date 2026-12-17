//! Nether climate is two-dimensional. Preserve the vanilla traversal of
//! repeated vertical samples so ties still depend on the preceding query.

use super::{Error, VOLUME, profile};
use crabgen_data::DataPack;
use crabgen_worldgen::{
    biome::BiomeZoom,
    climate::{Parameters, Resolver},
    noise::NormalNoise,
};
use serde_json::Value;

/// Compact local biome identifier. Use [`Biomes::name`] for persistent keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum BiomeId {
    /// Nether wastes.
    Wastes,
    /// Crimson forest.
    Crimson,
    /// Warped forest.
    Warped,
    /// Soul sand valley.
    Valley,
    /// Basalt deltas.
    Deltas,
}

const PALETTE: [(BiomeId, &str); 5] = [
    (BiomeId::Wastes, "minecraft:nether_wastes"),
    (BiomeId::Crimson, "minecraft:crimson_forest"),
    (BiomeId::Warped, "minecraft:warped_forest"),
    (BiomeId::Valley, "minecraft:soul_sand_valley"),
    (BiomeId::Deltas, "minecraft:basalt_deltas"),
];

impl BiomeId {
    /// Dense index in this dimension's table.
    #[must_use]
    pub const fn index(self) -> u16 {
        self as u16
    }
}

/// Stock climate resolver and block-resolution biome source.
#[derive(Debug)]
pub struct Biomes {
    source: [NormalNoise; 2],
    resolver: Resolver,
    rows: Vec<BiomeId>,
    zoom: BiomeZoom,
}

fn find(name: &str) -> Option<BiomeId> {
    PALETTE
        .iter()
        .find_map(|&(id, key)| (key == name).then_some(id))
}

impl Biomes {
    pub(super) fn new(data: &DataPack, seed: i64, router: &Value) -> Result<Self, Error> {
        let source = |key: &str, name: &str, seed| {
            let input = &router[key];
            if input["type"] != "minecraft:noise"
                || input["noise"] != name
                || input["xz_scale"] != 0.25
                || input["y_scale"] != 0.0
            {
                return Err(Error::Profile("nether climate"));
            }
            profile::noise(data, name, profile::Source::Climate(seed))
        };
        for key in ["continents", "erosion", "depth", "ridges"] {
            if router[key] != 0.0 {
                return Err(Error::Profile(key));
            }
        }
        let report = data.json("reports/biome_parameters/minecraft/nether.json")?;
        let entries = report["biomes"]
            .as_array()
            .ok_or(Error::Profile("nether report"))?;
        let mut rows = Vec::new();
        let mut points = Vec::new();
        for entry in entries {
            let id = entry["biome"]
                .as_str()
                .and_then(find)
                .ok_or(Error::Profile("nether biome"))?;
            if rows.contains(&id) {
                return Err(Error::Profile("duplicate Nether biome"));
            }
            rows.push(id);
            points.push(point(&entry["parameters"])?);
        }
        if rows.len() != PALETTE.len() {
            return Err(Error::Profile("nether biome count"));
        }
        for (_, name) in PALETTE {
            if data.worldgen("biome", name)?["carvers"] != "minecraft:nether_cave" {
                return Err(Error::Profile("nether carvers"));
            }
        }
        Ok(Self {
            source: [
                source("temperature", "minecraft:nether/temperature", seed)?,
                source(
                    "vegetation",
                    "minecraft:nether/vegetation",
                    seed.wrapping_add(1),
                )?,
            ],
            resolver: Resolver::new(points)?,
            rows,
            zoom: BiomeZoom::new(seed),
        })
    }

    /// Resolve a local ID to its namespaced biome key.
    #[must_use]
    pub fn name(&self, id: BiomeId) -> Option<&'static str> {
        PALETTE.get(usize::from(id.index())).map(|entry| entry.1)
    }

    /// Resolve a namespaced biome key.
    #[must_use]
    pub fn id(&self, name: &str) -> Option<BiomeId> {
        find(name)
    }

    /// Sample one unzoomed biome at absolute block coordinates with a fresh tie cursor.
    /// Structure checks should align X and Z to quart boundaries before calling.
    #[must_use]
    pub fn noise(&self, [x, _, z]: [i32; 3]) -> BiomeId {
        self.rows[self.resolver.cursor().sample(self.axes(x, z))]
    }

    pub(super) fn axes(&self, x: i32, z: i32) -> [f32; 6] {
        let sample =
            |noise: &NormalNoise| noise.sample_2d(f64::from(x) * 0.25, f64::from(z) * 0.25);
        [
            sample(&self.source[0]),
            sample(&self.source[1]),
            0.0,
            0.0,
            0.0,
            0.0,
        ]
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Java reads climate axes as floats before quantization"
)]
fn point(input: &Value) -> Result<Parameters, Error> {
    let scalar = |key: &'static str| {
        input[key]
            .as_f64()
            .map(|v| v as f32)
            .ok_or(Error::Profile(key))
    };
    let mut ranges = [[0.0; 2]; 6];
    for (range, key) in ranges.iter_mut().zip([
        "temperature",
        "humidity",
        "continentalness",
        "erosion",
        "depth",
        "weirdness",
    ]) {
        *range = [scalar(key)?; 2];
    }
    Ok(Parameters::new(ranges, scalar("offset")?)?)
}

#[derive(Debug)]
struct Column {
    position: [i32; 2],
    sections: Box<[[BiomeId; 64]; 16]>,
}

impl Column {
    fn fill(biomes: &Biomes, position: [i32; 2]) -> Self {
        let [x0, z0] = position.map(|v| v * 16);
        let mut inputs = [[0.0; 6]; 16];
        for (i, input) in (0..).zip(&mut inputs) {
            *input = biomes.axes(x0 + 4 * (i % 4), z0 + 4 * (i / 4));
        }
        let mut cursor = biomes.resolver.cursor();
        let mut sections = Box::new([[BiomeId::Wastes; 64]; 16]);
        for section in &mut *sections {
            for x in 0..4 {
                for y in 0..4 {
                    for z in 0..4 {
                        let index = x + 4 * z;
                        section[index + 16 * y] = biomes.rows[cursor.sample(inputs[index])];
                    }
                }
            }
        }
        Self { position, sections }
    }
}

#[derive(Debug)]
pub(super) struct Cache(Vec<Option<Column>>);

impl Cache {
    pub(super) fn new() -> Self {
        // Three adjacent rows of one region and its border.
        Self((0..34 * 3).map(|_| None).collect())
    }

    fn column(&mut self, biomes: &Biomes, position: [i32; 2]) -> &Column {
        let slot =
            (position[0].rem_euclid(34) + 34 * position[1].rem_euclid(3)).cast_unsigned() as usize;
        let cached = &mut self.0[slot];
        if cached.as_ref().is_some_and(|c| c.position != position) {
            *cached = None;
        }
        cached.get_or_insert_with(|| Column::fill(biomes, position))
    }

    pub(super) fn section(&mut self, biomes: &Biomes, [x, y, z]: [i32; 3]) -> [BiomeId; 64] {
        self.column(biomes, [x, z]).sections[y.cast_unsigned() as usize]
    }

    pub(super) fn zoom(&mut self, biomes: &Biomes, [cx, cz]: [i32; 2]) -> Vec<BiomeId> {
        let mut output = Vec::with_capacity(VOLUME);
        for sy in 0..16 {
            let section = biomes.zoom.section([cx, sy, cz], |[x, y, z]| {
                let column = self.column(biomes, [x.div_euclid(4), z.div_euclid(4)]);
                let y = y.clamp(0, 63);
                let slot = x.rem_euclid(4) + 4 * z.rem_euclid(4) + 16 * (y % 4);
                column.sections[(y / 4).cast_unsigned() as usize][slot.cast_unsigned() as usize]
            });
            output.extend_from_slice(&section);
        }
        output
    }
}

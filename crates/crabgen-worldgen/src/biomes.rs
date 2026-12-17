//! Fresh noise-based Overworld biome volumes, before feature placement.
//!
//! Resolve all 4×4×4 quart points in a section with a stable cursor, then
//! choose a jittered source quart for every block using neighboring columns.
use crate::density::{self, Router, Sampler};
use crate::{
    biome::BiomeZoom,
    climate::{self, Parameters, Resolver},
};
use crabgen_data::DataPack;
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

/// Profile, parameter table or coordinate errors.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Required report was not present.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Noise router failed to compile.
    #[error(transparent)]
    Density(#[from] density::Error),
    /// Invalid parameter interval.
    #[error(transparent)]
    Climate(#[from] climate::Error),
    /// Missing or malformed biome parameters.
    #[error("Invalid Overworld biome report")]
    Report,
    /// Requested section is outside the normal world bounds.
    #[error("Section outside the Overworld: {0:?}")]
    Bounds([i32; 3]),
}

/// Small identifier local to a biome table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BiomeId(u16);

impl BiomeId {
    /// Index within this profile's biome table, for compact in-memory buffers.
    /// Use [`Biomes::name`] for persistent palette keys.
    #[must_use]
    pub const fn index(self) -> u16 {
        self.0
    }
}

/// Immutable, seeded climate router with the stock parameter list.
/// Clones share the compiled router and biome tables. Cursor state and
/// sampled columns always belong to the individual worker.
#[derive(Debug, Clone)]
pub struct Biomes {
    data: Arc<BiomeData>,
}

#[derive(Debug)]
struct BiomeData {
    router: Router,
    resolver: Resolver,
    names: Vec<String>,
    rows: Vec<BiomeId>,
    zoom: BiomeZoom,
}

impl Biomes {
    /// Compile the normal Overworld from a verified cache with reports.
    ///
    /// # Errors
    ///
    /// Requires the Overworld parameter report and all referenced noise data.
    pub fn overworld(data: &DataPack, seed: i64) -> Result<Self, Error> {
        Self::with_preset(data, seed, crate::density::NoisePreset::Normal)
    }

    /// Build a climate lookup for any of the three Overworld noise presets.
    /// They share a biome parameter table and use distinct density inputs.
    ///
    /// # Errors
    ///
    /// Rejects missing or invalid climate data, settings or density functions.
    pub fn with_preset(
        data: &DataPack,
        seed: i64,
        preset: crate::density::NoisePreset,
    ) -> Result<Self, Error> {
        let report = data.json("reports/biome_parameters/minecraft/overworld.json")?;
        let values = report["biomes"].as_array().ok_or(Error::Report)?;
        let mut ids = BTreeMap::new();
        let mut names = Vec::new();
        let mut rows = Vec::with_capacity(values.len());
        let mut params = Vec::with_capacity(values.len());
        for entry in values {
            params.push(parameters(&entry["parameters"])?);
            let name = entry["biome"].as_str().ok_or(Error::Report)?;
            let id = if let Some(&id) = ids.get(name) {
                id
            } else {
                let id = BiomeId(u16::try_from(names.len()).map_err(|_| Error::Report)?);
                ids.insert(name, id);
                names.push(name.to_owned());
                id
            };
            rows.push(id);
        }
        let (resolver, zoom) = match data.version() {
            "26.3" => (Resolver::for_26_3(params)?, BiomeZoom::java_26_3(seed)),
            "26.4" => (Resolver::new(params)?, BiomeZoom::new(seed)),
            _ => return Err(Error::Report),
        };
        Ok(Self {
            data: Arc::new(BiomeData {
                router: Router::with_preset(data, seed, preset)?,
                resolver,
                names,
                rows,
                zoom,
            }),
        })
    }

    /// Borrow the shared terrain and climate graph.
    #[must_use]
    pub fn router(&self) -> &Router {
        &self.data.router
    }

    /// Namespaced keys in local ID order. A host can map these once at
    /// world initialization and index the result with [`BiomeId::index`].
    pub fn names(&self) -> impl ExactSizeIterator<Item = &str> {
        self.data.names.iter().map(String::as_str)
    }

    /// Resolve a local identifier to its namespaced registry key.
    #[must_use]
    pub fn name(&self, id: BiomeId) -> Option<&str> {
        self.data.names.get(usize::from(id.0)).map(String::as_str)
    }

    /// Resolve a namespaced biome key when preparing this provider's rules.
    #[must_use]
    pub fn id(&self, name: &str) -> Option<BiomeId> {
        let index = self.data.names.iter().position(|n| n == name)?;
        Some(BiomeId(u16::try_from(index).ok()?))
    }

    /// Resolve absolute block coordinates in a caller-defined order, before
    /// zoom. Use a new cursor for each independent biome search.
    pub fn noise_cursor(&self) -> impl FnMut([i32; 3]) -> BiomeId + '_ {
        let data = self.data.as_ref();
        let mut cursor = data.resolver.cursor();
        let density = data.router.sampler();
        move |at| data.rows[cursor.sample(density.climate(at))]
    }

    /// Create a separate bounded cache for each worker.
    #[must_use]
    pub fn sampler(&self) -> BiomeSampler<'_> {
        BiomeSampler {
            source: &self.data,
            density: self.data.router.sampler(),
            columns: (0..CACHE_SIZE).map(|_| None).collect(),
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Vanilla quantizes each reported parameter after f32 conversion"
)]
fn number(v: &Value) -> Result<f32, Error> {
    v.as_f64().map(|n| n as f32).ok_or(Error::Report)
}

fn interval(v: &Value) -> Result<[f32; 2], Error> {
    match v.as_array().map(Vec::as_slice) {
        Some([min, max]) => Ok([number(min)?, number(max)?]),
        None => Ok([number(v)?; 2]),
        Some(_) => Err(Error::Report),
    }
}

fn parameters(v: &Value) -> Result<Parameters, Error> {
    let axes = [
        interval(&v["temperature"])?,
        interval(&v["humidity"])?,
        interval(&v["continentalness"])?,
        interval(&v["erosion"])?,
        interval(&v["depth"])?,
        interval(&v["weirdness"])?,
    ];
    Ok(Parameters::new(axes, number(&v["offset"])?)?)
}

// Three rows cover the neighboring quart samples across one region plus edges.
const CACHE_SIZE: usize = 34 * 3;
const QUART_COUNT: usize = 4 * 4 * 96;

#[derive(Debug)]
struct Column {
    position: [i32; 2],
    values: Box<[BiomeId; QUART_COUNT]>,
}

/// Bounded per-worker biome sampler. A cache miss always rebuilds the entire
/// source column in the same traversal order.
#[derive(Debug)]
pub struct BiomeSampler<'a> {
    source: &'a BiomeData,
    density: Sampler<'a>,
    columns: Vec<Option<Column>>,
}

impl BiomeSampler<'_> {
    /// Fill a 16³ section with X increasing fastest, then Z, then Y.
    ///
    /// # Errors
    ///
    /// Requires an absolute chunk X and Z and section Y from -4 through 19.
    pub fn section(&mut self, section: [i32; 3]) -> Result<[BiomeId; 4096], Error> {
        Self::validate(section)?;
        Ok(self.source.zoom.section(section, |p| self.lookup(p)))
    }

    /// Get the 4³ quart biome grid retained by a terrain-stage chunk before
    /// zoom. X varies fastest, then Z, then Y.
    ///
    /// # Errors
    ///
    /// Requires the same absolute section bounds as [`Self::section`].
    pub fn noise_section(&mut self, section: [i32; 3]) -> Result<[BiomeId; 64], Error> {
        Self::validate(section)?;
        let [x, y, z] = section.map(|v| v * 4);
        let mut values = [BiomeId(0); 64];
        for (i, value) in (0..64).zip(&mut values) {
            *value = self.lookup([x + i % 4, y + i / 16, z + i / 4 % 4]);
        }
        Ok(values)
    }

    fn validate(section: [i32; 3]) -> Result<(), Error> {
        let [x, y, z] = section;
        let limit = -1_874_999..=1_874_998;
        if !limit.contains(&x) || !limit.contains(&z) || !(-4..20).contains(&y) {
            return Err(Error::Bounds(section));
        }
        Ok(())
    }

    fn lookup(&mut self, [x, y, z]: [i32; 3]) -> BiomeId {
        let position = [x.div_euclid(4), z.div_euclid(4)];
        let slot =
            (position[1].rem_euclid(3) * 34 + position[0].rem_euclid(34)).cast_unsigned() as usize;
        let cached = &mut self.columns[slot];
        if cached.as_ref().is_some_and(|c| c.position != position) {
            *cached = None;
        }
        let column =
            cached.get_or_insert_with(|| Column::fill(position, self.source, &self.density));
        let index = quart_index(x, y.clamp(-16, 79), z);
        column.values[index]
    }
}

fn quart_index(x: i32, y: i32, z: i32) -> usize {
    ((y + 16) * 16 + z.rem_euclid(4) * 4 + x.rem_euclid(4)).cast_unsigned() as usize
}

impl Column {
    fn fill(position: [i32; 2], source: &BiomeData, density: &Sampler<'_>) -> Self {
        let [x0, z0] = position.map(|c| c * 4);
        let mut cursor = source.resolver.cursor();
        let mut values = Box::new([BiomeId(0); QUART_COUNT]);
        // Match the initializer's X/Y/Z loop. Reset the tie cursor at the
        // chunk boundary so another worker cannot affect the first lookup.
        for section in -4..20 {
            for x in x0..x0 + 4 {
                for y in section * 4..section * 4 + 4 {
                    for z in z0..z0 + 4 {
                        let row = cursor.sample(density.climate([4 * x, 4 * y, 4 * z]));
                        values[quart_index(x, y, z)] = source.rows[row];
                    }
                }
            }
        }
        Self { position, values }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn all_local_quarts_have_distinct_slots_at_negative_origins() {
        let mut occupied = [false; QUART_COUNT];
        for y in -16..80 {
            for z in -4..0 {
                for x in -8..-4 {
                    let index = quart_index(x, y, z);
                    assert!(!occupied[index]);
                    occupied[index] = true;
                }
            }
        }
        assert!(occupied.into_iter().all(std::convert::identity));
    }

    #[test]
    fn climate_report_checks_scalar_and_interval_parameters() {
        let mut row = json!({
            "temperature": 0, "humidity": [0.1, 0.3], "continentalness": -0.5,
            "erosion": 0, "depth": [0, 0.5], "weirdness": 0, "offset": 0,
        });
        assert!(parameters(&row).is_ok());
        row["temperature"] = json!([0.5, 0.1]);
        assert!(matches!(parameters(&row), Err(Error::Climate(_))));
        row["temperature"] = json!([0]);
        assert!(matches!(parameters(&row), Err(Error::Report)));
    }
}

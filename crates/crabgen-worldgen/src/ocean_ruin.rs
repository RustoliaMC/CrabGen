//! Java ocean ruin layouts at the stock pre-placement height.
//! Both warm and cold variants use the same rotated collision probes.

use crate::{
    random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom},
    templates::{self, Bounds, Rotation, Transform},
};
use crabgen_data::DataPack;
use crabgen_nbt::{Compound, Tag};

/// Structure set containing the two ocean ruin temperature variants.
pub const SET: &str = "minecraft:ocean_ruins";

/// Failed to load an ocean ruin or produce its template layout.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The structure resource could not be loaded.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// An unknown configuration field or absent template size.
    #[error("invalid ocean ruin setting {0}")]
    Config(String),
    /// A template transform failed validation.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// A draw bound was invalid.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// An invalid satellite index was requested.
    #[error("invalid ocean ruin cluster index")]
    Index(#[from] std::num::TryFromIntError),
    /// The owner is outside the playable world.
    #[error("ocean ruin outside the Overworld at {0:?}")]
    Chunk([i32; 2]),
}

/// Configuration of the warm or cold variant.
#[derive(Debug)]
pub struct Ruin {
    warm: bool,
    large_probability: f32,
    cluster_probability: f32,
}

impl Ruin {
    /// Load a stock `warm` or `cold` ocean ruin rule.
    ///
    /// # Errors
    /// Rejects missing profiles, unknown temperatures and invalid probabilities.
    pub fn load(data: &DataPack, temperature: &str) -> Result<Self, Error> {
        let config = data.worldgen("structure", &format!("minecraft:ocean_ruin_{temperature}"))?;
        Self::parse(&config, temperature)
    }

    /// Parse an already loaded structure descriptor for this temperature.
    ///
    /// # Errors
    /// Rejects other types, wrong temperatures or malformed probabilities.
    pub fn parse(config: &serde_json::Value, temperature: &str) -> Result<Self, Error> {
        let id = format!("minecraft:ocean_ruin_{temperature}");
        if !matches!(temperature, "warm" | "cold")
            || config["type"] != "minecraft:ocean_ruin"
            || config["biome_temp"] != temperature
        {
            return Err(Error::Config(id));
        }
        let probability = |key: &str| {
            serde_json::from_value::<f32>(config[key].clone())
                .ok()
                .filter(|v| (0.0..=1.0).contains(v))
                .ok_or_else(|| Error::Config(format!("{id}.{key}")))
        };
        Ok(Self {
            warm: temperature == "warm",
            large_probability: probability("large_probability")?,
            cluster_probability: probability("cluster_probability")?,
        })
    }

    /// Namespaced structure ID for the selected temperature.
    #[must_use]
    pub fn id(&self) -> &'static str {
        if self.warm {
            "minecraft:ocean_ruin_warm"
        } else {
            "minecraft:ocean_ruin_cold"
        }
    }

    /// Build one layout after biome approval. Supply a freshly seeded
    /// large-feature stream and the verified size of each template by path.
    ///
    /// # Errors
    /// Rejects invalid coordinates, unavailable sizes, transforms and draws.
    pub fn generate(
        &self,
        random: &mut WorldgenRandom<LegacyRandom>,
        chunk: [i32; 2],
        size: impl Fn(&str) -> Option<[i32; 3]>,
    ) -> Result<Start, Error> {
        if chunk.iter().any(|c| !(-1_875_000..1_875_000).contains(c)) {
            return Err(Error::Chunk(chunk));
        }
        let origin = [chunk[0] * 16, 90, chunk[1] * 16];
        let mut builder = Builder {
            origin,
            random,
            children: Vec::new(),
        };
        builder.ruins(self)?;
        let mut pieces = Vec::new();
        let mut bounds: Option<Bounds> = None;
        for piece in builder.children {
            let dims = size(&piece.name).ok_or_else(|| Error::Config(piece.name.clone()))?;
            let area = piece.transform.bounds(dims)?;
            bounds = Some(bounds.map_or(area, |b| Bounds {
                min: std::array::from_fn(|i| b.min[i].min(area.min[i])),
                max: std::array::from_fn(|i| b.max[i].max(area.max[i])),
            }));
            pieces.push((piece, area));
        }
        Ok(Start {
            id: self.id(),
            bounds: bounds.ok_or_else(|| Error::Config(self.id().into()))?,
            pieces,
        })
    }
}

/// Accepted cluster geometry, before terrain projection or block placement.
#[derive(Debug)]
pub struct Start {
    id: &'static str,
    bounds: Bounds,
    pieces: Vec<(Piece, Bounds)>,
}

impl Start {
    /// Namespaced structure ID.
    #[must_use]
    pub fn id(&self) -> &'static str {
        self.id
    }

    /// Union of actual rotated template volumes at Y 90.
    #[must_use]
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// Materialize the child tags in overlay and satellite order.
    #[must_use]
    pub fn children(&self) -> Vec<Compound> {
        self.pieces
            .iter()
            .map(|(piece, bounds)| piece.tag(*bounds))
            .collect()
    }
}

#[derive(Debug)]
struct Piece {
    name: String,
    transform: Transform,
    integrity: f32,
    biome: &'static str,
    large: bool,
}

impl Piece {
    fn tag(&self, bounds: Bounds) -> Compound {
        let [x, y, z] = self.transform.origin;
        let rotation = match self.transform.rotation {
            Rotation::None => "NONE",
            Rotation::Clockwise90 => "CLOCKWISE_90",
            Rotation::Clockwise180 => "CLOCKWISE_180",
            Rotation::Counterclockwise90 => "COUNTERCLOCKWISE_90",
        };
        Compound::from([
            ("Integrity".into(), Tag::Float(self.integrity)),
            ("BiomeType".into(), Tag::String(self.biome.into())),
            ("IsLarge".into(), Tag::Byte(i8::from(self.large))),
            ("TPX".into(), Tag::Int(x)),
            ("TPY".into(), Tag::Int(y)),
            ("TPZ".into(), Tag::Int(z)),
            (
                "Template".into(),
                Tag::String(format!("minecraft:{}", self.name)),
            ),
            ("Rot".into(), Tag::String(rotation.into())),
            ("id".into(), Tag::String("minecraft:orp".into())),
            ("GD".into(), Tag::Int(0)),
            ("O".into(), Tag::Int(2)),
            (
                "BB".into(),
                Tag::IntArray([bounds.min, bounds.max].concat()),
            ),
        ])
    }
}

struct Builder<'a> {
    random: &'a mut WorldgenRandom<LegacyRandom>,
    children: Vec<Piece>,
    origin: [i32; 3],
}

impl Builder<'_> {
    fn rotation(&mut self) -> Result<Rotation, Error> {
        Ok(match self.random.next_int_bound(4)? {
            0 => Rotation::None,
            1 => Rotation::Clockwise90,
            2 => Rotation::Clockwise180,
            _ => Rotation::Counterclockwise90,
        })
    }

    fn ruins(&mut self, settings: &Ruin) -> Result<(), Error> {
        let rotation = self.rotation()?;
        let large = self.random.next_float() <= settings.large_probability;
        self.ruin(settings, self.origin, rotation, large)?;
        if !large || self.random.next_float() > settings.cluster_probability {
            return Ok(());
        }

        // These collision probes use fixed dimensions, independent of the
        // selected template's true height and any previous satellites.
        let core = Transform {
            origin: self.origin,
            rotation,
            ..Transform::default()
        }
        .bounds([16, 1, 16])?;
        let mut positions = self.satellites(core.min)?;
        let attempts = self.random.next_int_bound(5)? + 4;
        for _ in 0..attempts {
            let len = i32::try_from(positions.len())?;
            let index = usize::try_from(self.random.next_int_bound(len)?)?;
            let origin = positions.remove(index);
            let rotation = self.rotation()?;
            let satellite = Transform {
                origin,
                rotation,
                ..Transform::default()
            }
            .bounds([6, 1, 7])?;
            if !overlaps(core, satellite) {
                self.ruin(settings, origin, rotation, false)?;
            }
        }
        Ok(())
    }

    fn satellites(&mut self, [x, y, z]: [i32; 3]) -> Result<Vec<[i32; 3]>, Error> {
        // Inclusive X and Z offsets around the rotated main footprint.
        // All sixteen draws occur before the attempt count is chosen.
        let mut positions = Vec::with_capacity(8);
        for [x0, x1, z0, z1] in [
            [-15, -8, 17, 23],
            [-15, -8, 1, 7],
            [-15, -8, -12, -8],
            [1, 7, 17, 23],
            [1, 7, -12, -10],
            [17, 23, 19, 24],
            [17, 23, 1, 7],
            [17, 23, -12, -8],
        ] {
            positions.push([
                x + x0 + self.random.next_int_bound(x1 - x0 + 1)?,
                y,
                z + z0 + self.random.next_int_bound(z1 - z0 + 1)?,
            ]);
        }
        Ok(positions)
    }

    fn ruin(
        &mut self,
        settings: &Ruin,
        origin: [i32; 3],
        rotation: Rotation,
        large: bool,
    ) -> Result<(), Error> {
        let roll = self.random.next_int_bound(if large { 4 } else { 8 })?;
        let variant = match (large, settings.warm, roll) {
            (true, true, _) => roll + 4,
            (true, false, 3) => 8,
            _ => roll + 1,
        };
        let transform = Transform {
            origin,
            rotation,
            ..Transform::default()
        };
        let prefix = if large { "big_" } else { "" };
        let biome = if settings.warm { "WARM" } else { "COLD" };
        let base = if large { 0.9 } else { 0.8 };
        let mut add = |material: &str, integrity| {
            let name = format!("underwater_ruin/{prefix}{material}_{variant}");
            self.children.push(Piece {
                name,
                transform,
                integrity,
                biome,
                large,
            });
        };
        if settings.warm {
            add("warm", base);
        } else {
            add("brick", base);
            add("cracked", 0.7);
            add("mossy", 0.5);
        }
        Ok(())
    }
}

fn overlaps(a: Bounds, b: Bounds) -> bool {
    (0..3).all(|i| a.min[i] <= b.max[i] && b.min[i] <= a.max[i])
}

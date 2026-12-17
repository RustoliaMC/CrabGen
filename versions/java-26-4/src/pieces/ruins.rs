//! Ocean ruin clusters and ordered cold template overlays.

use super::{Bounds, Compound, DataPack, Error, Layout, RandomSource, Rotation, Tag, Transform};

#[derive(Debug)]
pub(super) struct Ruin {
    warm: bool,
    large_probability: f32,
    cluster_probability: f32,
}

impl Ruin {
    pub(super) fn load(data: &DataPack, temperature: &str) -> Result<Self, Error> {
        let config = data.worldgen("structure", &format!("minecraft:ocean_ruin_{temperature}"))?;
        Self::parse(&config, temperature)
    }

    pub(super) fn parse(config: &serde_json::Value, temperature: &str) -> Result<Self, Error> {
        let id = format!("minecraft:ocean_ruin_{temperature}");
        if config["type"] != "minecraft:ocean_ruin" || config["biome_temp"] != temperature {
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
}

impl Layout<'_> {
    pub(super) fn ruins(&mut self, settings: &Ruin) -> Result<(), Error> {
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
            self.template(
                "orp",
                &name,
                transform,
                Compound::from([
                    ("Integrity".into(), Tag::Float(integrity)),
                    ("BiomeType".into(), Tag::String(biome.into())),
                    ("IsLarge".into(), Tag::Byte(i8::from(large))),
                ]),
            )
        };
        if settings.warm {
            add("warm", base)
        } else {
            add("brick", base)?;
            add("cracked", 0.7)?;
            add("mossy", 0.5)
        }
    }
}

fn overlaps(a: Bounds, b: Bounds) -> bool {
    (0..3).all(|i| a.min[i] <= b.max[i] && b.min[i] <= a.max[i])
}

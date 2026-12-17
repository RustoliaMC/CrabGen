//! Nether fossil placement, twelve-block terrain influence and dried ghasts.

use super::{
    Bounds, Compound, Error, FOSSIL, Generated, NetherRuins, RandomSource, Rotation, Tag, Transform,
};
use crate::{
    ores::OreWorld,
    template_blocks::{Effect, Error as PlacementError, PaletteSource, Settings},
};
use crabgen_worldgen::random::{LegacyRandom, PositionalRandom, WorldgenRandom, Xoroshiro};

const ROTATIONS: [(Rotation, &str); 4] = [
    (Rotation::None, "NONE"),
    (Rotation::Clockwise90, "CLOCKWISE_90"),
    (Rotation::Clockwise180, "CLOCKWISE_180"),
    (Rotation::Counterclockwise90, "COUNTERCLOCKWISE_90"),
];

impl NetherRuins<'_> {
    pub(super) fn fossil(&self, chunk: [i32; 2]) -> Result<Option<Generated>, Error> {
        let mut random = self.random(chunk);
        let x = chunk[0] * 16 + random.next_int_bound(16)?;
        let z = chunk[1] * 16 + random.next_int_bound(16)?;
        // The Nether climate is two-dimensional. Reject a failed biome
        // before sampling the uncarved base column at the block coordinates.
        let biome = self
            .source
            .biomes()
            .noise([x.div_euclid(4) * 4, 0, z.div_euclid(4) * 4]);
        if biome != self.valley {
            return Ok(None);
        }
        let column = self.source.base_column([x, z])?;
        // below_top:2 resolves to 125 using the generator's 128-block depth.
        let high = 32 + random.next_int_bound(94)?;
        let Some(y) = (33..high).rev().find(|&y| {
            let index = y.cast_unsigned() as usize;
            column[index] == self.solid && self.air.contains(&column[index + 1])
        }) else {
            return Ok(None);
        };
        let (rotation, name) = ROTATIONS[random.next_int_bound(4)?.cast_unsigned() as usize];
        let index = 1 + random.next_int_bound(14)?;
        let id = format!("minecraft:nether_fossils/fossil_{index}");
        let template = self.bones.get(&id).ok_or(Error::Field("fossil template"))?;
        let transform = Transform {
            origin: [x, y, z],
            rotation,
            ..Transform::default()
        };
        let bb = transform.bounds(template.size())?;
        let tag = Compound::from([
            ("id".into(), Tag::String("minecraft:nefos".into())),
            ("O".into(), Tag::Int(2)),
            ("GD".into(), Tag::Int(0)),
            ("Rot".into(), Tag::String(name.into())),
            ("Template".into(), Tag::String(id)),
            ("TPX".into(), Tag::Int(x)),
            ("TPY".into(), Tag::Int(y)),
            ("TPZ".into(), Tag::Int(z)),
            ("BB".into(), Tag::IntArray([bb.min, bb.max].concat())),
        ]);
        let bounds = Bounds {
            min: bb.min.map(|v| v - 12),
            max: bb.max.map(|v| v + 12),
        };
        Ok(Some(Generated::new(
            chunk,
            FOSSIL.into(),
            bounds,
            vec![tag],
        )))
    }

    pub(super) fn place_fossil<W: OreWorld>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        start: &Generated,
        random: &mut WorldgenRandom<Xoroshiro>,
        sink: impl FnMut(&mut W, Effect) -> Result<(), PlacementError>,
    ) -> Result<(), Error> {
        let bb = piece_bounds(start)?;
        let [x, z] = chunk.map(|v| v * 16);
        if bb.min[0] > x + 15 || bb.max[0] < x || bb.min[2] > z + 15 || bb.max[2] < z {
            return Ok(());
        }
        let tag = &start.children()[0];
        let text = |key| tag.get(key).and_then(Tag::as_str).ok_or(Error::Field(key));
        let field = |key| tag.get(key).and_then(Tag::as_int).ok_or(Error::Field(key));
        let id = text("Template")?;
        let template = self.bones.get(id).ok_or(Error::Field("fossil template"))?;
        let name = text("Rot")?;
        let &(rotation, _) = ROTATIONS
            .iter()
            .find(|(_, key)| *key == name)
            .ok_or(Error::Field("Rot"))?;
        let transform = Transform {
            origin: [field("TPX")?, field("TPY")?, field("TPZ")?],
            rotation,
            ..Transform::default()
        };
        if transform.bounds(template.size())? != bb {
            return Err(Error::Field("fossil bounds"));
        }
        // The fossil expands the writable clip to the entire template after
        // the start checks its uninflated piece intersects the target.
        let settings = Settings {
            transform,
            clip: Some(bb),
            palette: PaletteSource::Origin,
            waterlogging: true,
            ignore_entities: false,
            known_shape: false,
        };
        let mut ignore = &self.ignore;
        template.place(world, settings, random, &mut [&mut ignore], sink)?;
        self.ghast(world, bb)?;
        Ok(())
    }

    fn ghast(&self, world: &mut impl OreWorld, bb: Bounds) -> Result<(), PlacementError> {
        let extent = |i: usize| bb.max[i] - bb.min[i] + 1;
        let [x, y, z] = std::array::from_fn(|i| bb.min[i] + extent(i) / 2);
        let mut random = LegacyRandom::new(self.source.seed())
            .fork_positional()
            .at(x, y, z);
        if random.next_float() < 0.5 {
            let at = [
                bb.min[0] + random.next_int_bound(extent(0))?,
                bb.min[1],
                bb.min[2] + random.next_int_bound(extent(2))?,
            ];
            let state = world
                .block(at)
                .ok_or(crate::decoration::Error::MissingBlock(at))?;
            if self.air.contains(&state) {
                let facing = random.next_int_bound(4)?.cast_unsigned() as usize;
                world.set_block(at, self.ghasts[facing])?;
            }
        }
        Ok(())
    }
}

pub(super) fn piece_bounds(start: &Generated) -> Result<Bounds, Error> {
    let [child] = start.children() else {
        return Err(Error::Field("fossil children"));
    };
    if child.get("id").and_then(Tag::as_str) != Some("minecraft:nefos") {
        return Err(Error::Field("fossil piece"));
    }
    let Some(Tag::IntArray(boxed)) = child.get("BB") else {
        return Err(Error::Field("BB"));
    };
    let &[x, y, z, x1, y1, z1] = boxed.as_slice() else {
        return Err(Error::Field("BB length"));
    };
    Ok(Bounds {
        min: [x, y, z],
        max: [x1, y1, z1],
    })
}

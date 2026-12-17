//! Buried treasure scan and common single chest placement.

use super::{
    Bounds, Compound, Effect, Error, HeightSource, Kind, OreWorld, Pos, RandomSource, Stage, Tag,
    TemplateEffect,
};

const SIDES: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];

// Neighbor repair iterates Direction.values(), which differs from the
// horizontal plane's north, east, south, west order used by reorient.
const NEIGHBORS: [Pos; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Stage<'_, W, F> {
    pub(super) fn treasure(&mut self, piece: &mut Compound, bounds: Bounds) -> Result<(), Error> {
        if piece.get("id").and_then(Tag::as_str) != Some("minecraft:btp")
            || bounds.min != bounds.max
        {
            return Err(Error::Field("buried treasure"));
        }
        let [x, _, z] = bounds.min;
        let top = self.height(HeightSource::OceanFloorWg, [x, z])?;
        for y in (-63..=top).rev() {
            let at = [x, y, z];
            let (state, material) = self.read(at)?;
            let (base, below) = self.read([x, y - 1, z])?;
            if below.kind != Kind::Foundation {
                continue;
            }
            let cover = if material.kind == Kind::Open {
                self.table.sand
            } else {
                state
            };
            for [dx, dy, dz] in NEIGHBORS {
                let pos = [x + dx, y + dy, z + dz];
                if self.read(pos)?.1.kind != Kind::Open {
                    continue;
                }
                let open = self.read([pos[0], pos[1] - 1, pos[2]])?.1.kind == Kind::Open;
                let fill = if open && dy != 1 { base } else { cover };
                self.world.set_block(pos, fill)?;
                // An existing center chest can itself be used as the cover.
                // Its contents are never copied to the new neighbors.
                if fill == cover && material.kind == Kind::Chest {
                    let nbt = Compound::from([(
                        "Items".into(),
                        Tag::List(crabgen_nbt::TagType::End, vec![]),
                    )]);
                    (self.sink)(
                        self.world,
                        Effect::Template(TemplateEffect::BlockEntity {
                            at: pos,
                            state: fill,
                            nbt: Box::new(nbt),
                        }),
                    )?;
                }
            }
            piece.insert("BB".into(), Tag::IntArray([at, at].concat()));
            self.chest(at, "minecraft:chests/buried_treasure")?;
            break;
        }
        Ok(())
    }

    pub(super) fn chest(&mut self, at: Pos, table: &'static str) -> Result<bool, Error> {
        if !self.inside(at) || self.read(at)?.1.kind == Kind::Chest {
            return Ok(false);
        }
        let face = self.facing(at)?;
        self.world.set_block(at, self.table.chests[face])?;
        (self.sink)(
            self.world,
            Effect::Template(TemplateEffect::Loot {
                at,
                table,
                loot_seed: self.random.next_long(),
            }),
        )?;
        Ok(true)
    }

    fn facing(&self, [x, y, z]: Pos) -> Result<usize, Error> {
        let side = |[dx, dz]: [i32; 2]| self.read([x + dx, y, z + dz]).map(|(_, m)| m);
        let mut solid = None;
        for (index, step) in SIDES.iter().enumerate() {
            let material = side(*step)?;
            if material.kind == Kind::Chest {
                return Ok(0);
            }
            if material.render && solid.replace(index).is_some() {
                solid = None;
                break;
            }
        }
        if let Some(side) = solid {
            return Ok((side + 2) % 4);
        }
        // Try north, its opposite, clockwise from south and finally east.
        for direction in [0, 2, 3] {
            if !side(SIDES[direction])?.render {
                return Ok(direction);
            }
        }
        Ok(1)
    }
}

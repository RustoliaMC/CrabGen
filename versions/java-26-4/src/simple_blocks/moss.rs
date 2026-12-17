//! Pale moss resolves support in horizontal plane order. A successful
//! topper causes a second write to the base with the tall sides restored.

use super::{
    BlockRegistry, Error, Pos, SIDES, SimpleWorld, StateId, Support, Surface, neighboring, states,
    support::{ATTACH, BASE, MOSS},
};

#[derive(Debug)]
pub(super) struct Carpet(Box<[StateId]>);

impl Carpet {
    pub(super) fn load(blocks: &BlockRegistry) -> Result<Self, Error> {
        let mut table = Vec::with_capacity(162);
        for bottom in ["false", "true"] {
            for mut code in 0..81 {
                let props = SIDES.map(|k| {
                    let v = ["none", "low", "tall"][code % 3];
                    code /= 3;
                    (k, v)
                });
                table.push(blocks.state_id(
                    "pale_moss_carpet",
                    props.into_iter().chain([("bottom", bottom)]),
                )?);
            }
        }
        Ok(Self(table.into_boxed_slice()))
    }

    fn id(&self, base: bool, faces: u8, tall: u8) -> StateId {
        let mut code = 0;
        for i in (0..4).rev() {
            let bit = 1 << i;
            let side = usize::from(faces & bit != 0) + usize::from(faces & tall & bit != 0);
            code = 3 * code + side;
        }
        self.0[code + usize::from(base) * 81]
    }

    pub(super) fn place(
        &self,
        world: &mut impl SimpleWorld,
        at: Pos,
        table: &Support,
    ) -> Result<(), Error> {
        let [x, y, z] = at;
        let top = [x, y + 1, z];
        let base = faces(world, at, table)?;
        let above = table.read(world, top)?;
        let tall = topper(above);
        world.set_block(at, self.id(true, base, tall))?;
        let current = table.read(world, top)?;
        if current.has(BASE) || !current.has(MOSS) && !current.info.has(states::REPLACEABLE) {
            return Ok(());
        }
        let mut sides = faces(world, top, table)? & base;
        if sides == 0 {
            return Ok(());
        }
        let tall = topper(table.read(world, [x, y + 2, z])?);
        for i in 0..4 {
            if sides & (1 << i) != 0 && !world.region_bool()? {
                sides &= !(1 << i);
            }
        }
        let chosen = self.id(false, sides, tall);
        if sides != 0 && current.id != chosen {
            world.set_block(top, chosen)?;
            world.set_block(at, self.id(true, base, sides))?;
        }
        Ok(())
    }
}

fn topper(surface: Surface) -> u8 {
    if surface.has(MOSS) && !surface.has(BASE) {
        surface.moss
    } else {
        0
    }
}

fn faces(world: &impl SimpleWorld, at: Pos, table: &Support) -> Result<u8, Error> {
    let mut mask = 0;
    for i in 0..4 {
        let other = table.read(world, neighboring(at, i))?;
        if other.has(ATTACH << ((i + 2) % 4)) {
            mask |= 1 << i;
        }
    }
    Ok(mask)
}

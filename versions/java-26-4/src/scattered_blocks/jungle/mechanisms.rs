//! Dispenser traps and piston-operated chamber.

use super::{
    BlockRegistry, Compound, Effect, Error, OreWorld, Pos, RandomSource, Stage, StateId, Tag,
    feature_values, oriented,
};
use crate::scattered_blocks::{Kind, loot_block};

const CHEST: &str = "minecraft:chests/jungle_temple";
const TRAP: &str = "minecraft:chests/jungle_temple_dispenser";
type Faces = [StateId; 4];

#[derive(Debug)]
pub(super) struct Traps {
    hooks: [Faces; 4],
    lines: [Faces; 2],
    dust: [Faces; 6],
    shooters: [Faces; 2],
    vines: [Faces; 2],
    pattern: StateId,
    lever: Faces,
    pistons: [Faces; 2],
    repeater: Faces,
}

impl Traps {
    pub(super) fn load(blocks: &BlockRegistry) -> Result<Self, Error> {
        let get = |name| blocks.default_state(name).ok_or(Error::Field(name));
        let states = |name, props: &[(&str, &str)]| {
            let mut id = get(name)?;
            for &(key, value) in props {
                id = feature_values::replace(blocks, id, key, value)?;
            }
            oriented(blocks, id)
        };
        let hook = |v| states("tripwire_hook", &[("facing", v), ("attached", "true")]);
        let line = |a, b| {
            states(
                "tripwire",
                &[(a, "true"), (b, "true"), ("attached", "true")],
            )
        };
        let wire = |a, b| states("redstone_wire", &[(a, "side"), (b, "side")]);
        let shooter = |v| states("dispenser", &[("facing", v)]);
        let piston = |v| states("sticky_piston", &[("facing", v)]);
        Ok(Self {
            hooks: [hook("east")?, hook("west")?, hook("north")?, hook("south")?],
            lines: [line("east", "west")?, line("north", "south")?],
            dust: [
                wire("north", "south")?,
                wire("north", "west")?,
                wire("east", "west")?,
                wire("west", "south")?,
                states("redstone_wire", &[("north", "side"), ("south", "up")])?,
                states(
                    "redstone_wire",
                    &[
                        ("north", "side"),
                        ("south", "side"),
                        ("east", "side"),
                        ("west", "side"),
                    ],
                )?,
            ],
            shooters: [shooter("north")?, shooter("west")?],
            vines: [
                states("vine", &[("south", "true")])?,
                states("vine", &[("east", "true")])?,
            ],
            pattern: get("chiseled_stone_bricks")?,
            lever: states("lever", &[("facing", "north"), ("face", "wall")])?,
            pistons: [piston("up")?, piston("west")?],
            repeater: states("repeater", &[("facing", "north")])?,
        })
    }
}

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Stage<'_, W, F> {
    pub(super) fn tripwires(&mut self, piece: &mut Compound) -> Result<(), Error> {
        let jungle = &self.table.jungle;
        let traps = &jungle.traps;
        let face = self.frame.face;
        let [east, west, north, south] = traps.hooks.map(|v| v[face]);
        let [across, along] = traps.lines.map(|v| v[face]);
        let [vertical, corner, horizontal, bend, slope, _] = traps.dust.map(|v| v[face]);
        self.put([1, -3, 8], east)?;
        self.put([4, -3, 8], west)?;
        self.fill([2, -3, 8], [3, -3, 8], across)?;
        for z in (2..=7).rev() {
            self.put([5, -3, z], vertical)?;
        }
        self.put([5, -3, 1], corner)?;
        self.put([4, -3, 1], horizontal)?;
        self.put([3, -3, 1], jungle.moss)?;
        self.dispenser(piece, "placedTrap1", [3, -2, 1], traps.shooters[0][face])?;
        self.put([3, -2, 2], traps.vines[0][face])?;
        self.put([7, -3, 1], north)?;
        self.put([7, -3, 5], south)?;
        self.fill([7, -3, 2], [7, -3, 4], along)?;
        self.put([8, -3, 6], horizontal)?;
        self.put([9, -3, 6], bend)?;
        self.put([9, -3, 5], slope)?;
        self.put([9, -3, 4], jungle.moss)?;
        self.put([9, -2, 4], vertical)?;
        self.dispenser(piece, "placedTrap2", [9, -2, 3], traps.shooters[1][face])?;
        self.put([8, -1, 3], traps.vines[1][face])?;
        self.put([8, -2, 3], traps.vines[1][face])?;
        self.flagged_chest(piece, "placedMainChest", [8, -3, 3], CHEST)?;
        for at in [
            [9, -3, 2],
            [8, -3, 1],
            [4, -3, 5],
            [5, -2, 5],
            [5, -1, 5],
            [6, -3, 5],
            [7, -2, 5],
            [7, -1, 5],
            [8, -3, 5],
        ] {
            self.put(at, jungle.moss)?;
        }
        self.weathered([9, -1, 1], [9, -1, 5])
    }

    fn dispenser(
        &mut self,
        piece: &mut Compound,
        key: &'static str,
        local: Pos,
        state: StateId,
    ) -> Result<(), Error> {
        match piece.get(key) {
            Some(Tag::Byte(1)) => return Ok(()),
            Some(Tag::Byte(0)) => (),
            _ => return Err(Error::Field(key)),
        }
        let at = self.frame.at(local);
        if self.inside(at) && self.read(at)?.1.kind != Kind::Dispenser {
            self.put(local, state)?;
            let seed = self.random.next_long();
            (self.sink)(self.world, loot_block(at, state, TRAP, seed))?;
            piece.insert(key.into(), Tag::Byte(1));
        }
        Ok(())
    }

    pub(super) fn levers(&mut self, piece: &mut Compound) -> Result<(), Error> {
        let jungle = &self.table.jungle;
        let traps = &jungle.traps;
        let face = self.frame.face;
        self.fill([8, -3, 8], [10, -1, 10], jungle.air)?;
        self.fill([8, -2, 11], [10, -2, 11], traps.pattern)?;
        self.fill([8, -2, 12], [10, -2, 12], traps.lever[face])?;
        for x in [8, 10] {
            self.weathered([x, -3, 8], [x, -3, 10])?;
        }
        self.put([10, -2, 9], jungle.moss)?;
        self.fill([8, -2, 9], [8, -2, 10], traps.dust[0][face])?;
        self.put([10, -1, 9], traps.dust[5][face])?;
        self.put([9, -2, 8], traps.pistons[0][face])?;
        self.fill([10, -2, 8], [10, -1, 8], traps.pistons[1][face])?;
        self.put([10, -2, 10], traps.repeater[face])?;
        self.flagged_chest(piece, "placedHiddenChest", [9, -3, 10], CHEST)
    }
}

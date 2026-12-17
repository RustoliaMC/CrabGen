//! Sculk patch growth during generation. The two 26.4 sequences use
//! identical cursor counts and costs, then apply different overlays.

use super::{
    DepositWorld, Error, FACES, Kind, Multiface, Pos, Random, RandomSource, State, StateId, UP,
    WATERLOGGED, shuffled,
};
use crate::feature_values::replace;
use crabgen_data::{DataPack, blocks::BlockRegistry};

const FACES_MASK: u8 = WATERLOGGED - 1;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Growth {
    pub(super) convert: bool,
    pub(super) prefer: bool,
    pub(super) inhibit: bool,
}

#[derive(Debug)]
pub(super) struct Rules {
    pub(super) dry: StateId,
    pub(super) wet: StateId,
    pub(super) solid: StateId,
    pub(super) sensors: [StateId; 2],
    pub(super) shriekers: [StateId; 2],
}

impl Rules {
    pub(super) fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        for id in [
            "minecraft:sculk_patch_deep_dark",
            "minecraft:sculk_patch_ancient_city",
        ] {
            let feature = data.worldgen("feature", id)?;
            let config = &feature["features"][0]["feature"];
            if config["type"] != "minecraft:sculk_patch"
                || config["amount_per_charge"] != 32
                || config["charge_count"] != 10
                || config["spread_attempts"] != 64
                || config["growth_rounds"] != 0
                || config["spread_rounds"] != 1
            {
                return Err(Error::Feature(id.into()));
            }
        }
        let get = |name: &str| {
            blocks
                .default_state(name)
                .ok_or_else(|| Error::Feature(name.into()))
        };
        let pair = |id| replace(blocks, id, "waterlogged", "true").map(|wet| [id, wet]);
        Ok(Self {
            dry: get("air")?,
            wet: get("water")?,
            solid: get("sculk")?,
            sensors: pair(get("sculk_sensor")?)?,
            shriekers: pair(replace(
                blocks,
                get("sculk_shrieker")?,
                "can_summon",
                "true",
            )?)?,
        })
    }
}

#[derive(Debug, Clone, Copy)]
struct Cursor {
    at: Pos,
    faces: Option<u8>,
    charge: i32,
    delay: bool,
}

impl State {
    fn carries_charge(self) -> bool {
        matches!(self.kind, Kind::Sculk | Kind::Vein)
    }
}

impl Multiface {
    /// Run the sculk patch step at absolute X, Y, Z. The caller owns the
    /// sequence's later catalyst and shrieker placements.
    ///
    /// # Errors
    ///
    /// Rejects invalid origins and propagates missing neighborhood reads,
    /// rejected writes, marks and invalid random bounds.
    pub fn patch(
        &self,
        world: &mut impl DepositWorld,
        origin: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        if origin
            .iter()
            .any(|v| !(i32::MIN + 40..=i32::MAX - 40).contains(v))
        {
            return Err(Error::Origin(origin));
        }
        if !self.can_start(world, origin)? {
            return Ok(false);
        }
        let mut cursors = [Cursor {
            at: origin,
            faces: None,
            charge: 32,
            delay: true,
        }; 10];
        // Each cursor skips every other update. No merging in worldgen mode.
        for _ in 0..32 {
            let mut active = false;
            for cursor in &mut cursors {
                if cursor.charge > 0 {
                    self.update_cursor(world, cursor, origin, random)?;
                    active = true;
                }
            }
            if !active {
                break;
            }
        }
        Ok(true)
    }

    fn can_start(&self, world: &impl DepositWorld, at: Pos) -> Result<bool, Error> {
        let state = self.read(world, at)?;
        if state.carries_charge() {
            return Ok(true);
        }
        if !matches!(state.kind, Kind::Air | Kind::Source) {
            return Ok(false);
        }
        for face in FACES {
            if self.read(world, face.offset(at))?.full_collision {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn update_cursor(
        &self,
        world: &mut impl DepositWorld,
        cursor: &mut Cursor,
        origin: Pos,
        random: &mut Random,
    ) -> Result<(), Error> {
        let at = cursor.at;
        let mut state = self.read(world, at)?;
        let spread = match (state.carries_charge(), cursor.faces) {
            (false, Some(mask)) if mask != 0 => self.regrow(world, state, at, mask)?,
            (false, None) => self.spread_all(world, state, at, true)?,
            _ => self.spread_all(world, state, at, false)?,
        };
        if spread && state.kind != Kind::Sculk {
            state = self.read(world, at)?;
        }
        match state.kind {
            Kind::Vein => {
                if self.convert(world, state, at, random)? {
                    cursor.charge -= 1;
                } else if random.next_int_bound(5)? == 0 {
                    cursor.charge /= 2;
                }
            }
            Kind::Sculk => self.grow(world, cursor, origin, random)?,
            _ if !cursor.delay => cursor.charge = 0,
            _ => {}
        }
        let next = if cursor.charge > 0 {
            self.movement(world, at, origin, random)?
        } else {
            None
        };
        self.discharge(world, state, at)?;
        if let Some(pos) = next {
            cursor.at = pos;
            let dest = self.read(world, pos)?;
            if dest.carries_charge() {
                cursor.faces = Some(dest.mask & FACES_MASK);
            }
            cursor.delay = state.carries_charge();
        } else {
            cursor.charge = 0;
        }
        Ok(())
    }

    fn regrow(
        &self,
        world: &mut impl DepositWorld,
        state: State,
        at: Pos,
        faces: u8,
    ) -> Result<bool, Error> {
        if state.kind != Kind::Air && state.mask & WATERLOGGED == 0 {
            return Ok(false);
        }
        let mut mask = state.mask & WATERLOGGED;
        for face in FACES {
            if faces & face.bit() != 0
                && self.read(world, face.offset(at))?.attach & face.opposite().bit() != 0
            {
                mask |= face.bit();
            }
        }
        if mask & FACES_MASK == 0 {
            return Ok(false);
        }
        write(world, at, self.vein.variants[usize::from(mask)])?;
        Ok(true)
    }

    fn spread_all(
        &self,
        world: &mut impl DepositWorld,
        state: State,
        at: Pos,
        same_space: bool,
    ) -> Result<bool, Error> {
        let mut spread = false;
        // Source faces are captured once, while every destination sees prior writes.
        for face in FACES {
            if state.kind == Kind::Vein && state.mask & face.bit() == 0 {
                continue;
            }
            for side in FACES {
                if side.0 / 2 == face.0 / 2
                    || (state.kind == Kind::Vein && state.mask & side.bit() != 0)
                {
                    continue;
                }
                let next = side.offset(at);
                let candidates = [
                    (at, side),
                    (next, face),
                    (face.offset(next), side.opposite()),
                ];
                for (pos, toward) in candidates.into_iter().take(if same_space { 1 } else { 3 }) {
                    if let Some(id) = self.spread_state(world, &self.vein, at, pos, toward)? {
                        if (-64..320).contains(&pos[1]) {
                            world.mark_postprocessing(pos)?;
                            world.set_block(pos, id)?;
                        }
                        spread = true;
                        break;
                    }
                }
            }
        }
        Ok(spread)
    }

    fn convert(
        &self,
        world: &mut impl DepositWorld,
        state: State,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        for face in shuffled(&FACES, None, random)? {
            let target = face.offset(at);
            if state.mask & face.bit() == 0 || !self.read(world, target)?.growth.convert {
                continue;
            }
            write(world, target, self.sculk.solid)?;
            self.spread_all(world, self.read(world, target)?, target, false)?;
            for side in FACES {
                if side != face.opposite() {
                    let pos = side.offset(target);
                    self.discharge(world, self.read(world, pos)?, pos)?;
                }
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn discharge(&self, world: &mut impl DepositWorld, state: State, at: Pos) -> Result<(), Error> {
        if state.kind != Kind::Vein {
            return Ok(());
        }
        let mut mask = state.mask;
        for face in FACES {
            if mask & face.bit() != 0 && self.read(world, face.offset(at))?.kind == Kind::Sculk {
                mask &= !face.bit();
            }
        }
        let next = if mask & FACES_MASK != 0 {
            self.vein.variants[usize::from(mask)]
        } else if self.read(world, at)?.mask & WATERLOGGED != 0 {
            self.sculk.wet
        } else {
            self.sculk.dry
        };
        write(world, at, next)
    }

    fn grow(
        &self,
        world: &mut impl DepositWorld,
        cursor: &mut Cursor,
        origin: Pos,
        random: &mut Random,
    ) -> Result<(), Error> {
        if random.next_int_bound(5)? != 0 {
            return Ok(());
        }
        let at = cursor.at;
        if at == origin || !self.can_grow(world, at)? {
            if random.next_int_bound(10)? == 0 {
                cursor.charge -= decay(at, origin, cursor.charge);
            }
        } else {
            if random.next_int_bound(50)? < cursor.charge {
                let pos = UP.offset(at);
                let states = if random.next_int_bound(11)? == 0 {
                    self.sculk.shriekers
                } else {
                    self.sculk.sensors
                };
                let wet = self.read(world, pos)?.kind == Kind::Source;
                write(world, pos, states[usize::from(wet)])?;
            }
            // Cost 50 always exhausts an unmerged cursor of at most 32.
            cursor.charge = 0;
        }
        Ok(())
    }

    fn can_grow(&self, world: &impl DepositWorld, at @ [x, y, z]: Pos) -> Result<bool, Error> {
        if !matches!(
            self.read(world, UP.offset(at))?.kind,
            Kind::Air | Kind::Source
        ) {
            return Ok(false);
        }
        let mut nearby = 0;
        for cz in z - 4..=z + 4 {
            for cy in y..=y + 2 {
                for cx in x - 4..=x + 4 {
                    if self.read(world, [cx, cy, cz])?.growth.inhibit {
                        nearby += 1;
                        if nearby > 2 {
                            return Ok(false);
                        }
                    }
                }
            }
        }
        Ok(true)
    }

    fn movement(
        &self,
        world: &impl DepositWorld,
        at: Pos,
        origin: Pos,
        random: &mut Random,
    ) -> Result<Option<Pos>, Error> {
        let mut order = MOVES;
        for i in (1..order.len()).rev() {
            let j = random.next_int_bound(i32::try_from(i + 1)?)?;
            order.swap(i, usize::try_from(j)?);
        }
        let mut best = None;
        for delta in order {
            let pos = std::array::from_fn(|i| at[i] + delta[i]);
            let dx = pos[0] - origin[0];
            let dz = pos[2] - origin[2];
            if dx * dx + dz * dz > 144 {
                continue;
            }
            let state = self.read(world, pos)?;
            if !state.carries_charge() || !self.clear_path(world, at, delta)? {
                continue;
            }
            best = Some(pos);
            if state.kind == Kind::Vein {
                for face in FACES {
                    if state.mask & face.bit() != 0
                        && self.read(world, face.offset(pos))?.growth.prefer
                    {
                        return Ok(best);
                    }
                }
            }
        }
        Ok(best)
    }

    fn clear_path(&self, world: &impl DepositWorld, at: Pos, delta: Pos) -> Result<bool, Error> {
        if delta.into_iter().map(i32::abs).sum::<i32>() == 1 {
            return Ok(true);
        }
        for face in FACES {
            let step = face.offset([0; 3]);
            if step.iter().zip(delta).any(|(&a, b)| a != 0 && a == b)
                && self.read(world, face.offset(at))?.sturdy & face.opposite().bit() == 0
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

// X advances fastest. Shuffle the six axial and twelve diagonal moves together.
const MOVES: [Pos; 18] = [
    [0, -1, -1],
    [-1, 0, -1],
    [0, 0, -1],
    [1, 0, -1],
    [0, 1, -1],
    [-1, -1, 0],
    [0, -1, 0],
    [1, -1, 0],
    [-1, 0, 0],
    [1, 0, 0],
    [-1, 1, 0],
    [0, 1, 0],
    [1, 1, 0],
    [0, -1, 1],
    [-1, 0, 1],
    [0, 0, 1],
    [1, 0, 1],
    [0, 1, 1],
];

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "26.4 narrows the distance to float before computing a bounded integer penalty"
)]
fn decay(at: Pos, origin: Pos, charge: i32) -> i32 {
    let d2 = at
        .iter()
        .zip(origin)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<i32>();
    let extra = f64::from(d2).sqrt() as f32 - 1.0;
    let penalty = charge as f32 * (extra * extra / 529.0).min(1.0) * 0.5;
    (penalty as i32).max(1)
}

fn write(world: &mut impl DepositWorld, at: Pos, id: StateId) -> Result<(), Error> {
    if (-64..320).contains(&at[1]) {
        world.set_block(at, id)?;
    }
    Ok(())
}

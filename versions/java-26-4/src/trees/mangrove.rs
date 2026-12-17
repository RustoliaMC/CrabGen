//! Mangrove root simulation precedes every write. Each arm has an
//! independent length budget and can branch as it nears the outer edge.

use super::{
    Attempt, BlockRegistry, DataPack, Error, Pos, RandomSource, Size, StateId, TreeWorld,
    config::small,
    decorators::{chance, probability, shuffle},
    trunk::{self, Attachment, SIDES},
    up,
};
use crate::{
    decoration::states,
    feature_values::{replace, state},
};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy)]
pub(super) struct Profile {
    pub(super) offset: Size,
    width: i32,
    limit: i32,
    skew: f32,
    roots: [StateId; 2],
    mud: StateId,
    carpet: StateId,
    carpet_chance: f32,
    branch_chance: f32,
    steps: Size,
    length: Size,
}

impl Profile {
    pub(super) fn parse(blocks: &BlockRegistry, raw: &Value) -> Result<Self, Error> {
        let root = &raw["root_placer"];
        let trunk = &raw["trunk_placer"];
        let above = &root["above_root_placement"];
        let config = &root["mangrove_root_placement"];
        if root["type"] != "minecraft:mangrove_root_placer"
            || config["can_grow_through"] != "#minecraft:mangrove_roots_can_grow_through"
            || trunk["can_grow_through"] != "#minecraft:mangrove_logs_can_grow_through"
            || config["muddy_roots_in"]
                .as_array()
                .is_none_or(|v| v.as_slice() != ["minecraft:mud", "minecraft:muddy_mangrove_roots"])
        {
            return Err(Error::Field("mangrove profile"));
        }
        let dry = state(blocks, &root["root_provider"])?;
        Ok(Self {
            offset: Size::parse(&root["trunk_offset_y"])?,
            width: small(&config["max_root_width"])?,
            limit: small(&config["max_root_length"])?,
            skew: chance(&config["random_skew_chance"])?,
            roots: [dry, replace(blocks, dry, "waterlogged", "true")?],
            mud: state(blocks, &config["muddy_roots_provider"])?,
            carpet: state(blocks, &above["above_root_provider"])?,
            carpet_chance: chance(&above["above_root_placement_chance"])?,
            branch_chance: chance(&trunk["place_branch_per_log_probability"])?,
            steps: Size::parse(&trunk["extra_branch_steps"])?,
            length: Size::parse(&trunk["extra_branch_length"])?,
        })
    }
}

#[derive(Debug)]
pub(super) struct Propagules {
    chance: f32,
    ages: [StateId; 5],
}

impl Propagules {
    pub(super) fn parse(
        data: &DataPack,
        blocks: &BlockRegistry,
        raw: &Value,
    ) -> Result<Self, Error> {
        if raw["directions"]
            .as_array()
            .is_none_or(|v| v.as_slice() != ["down"])
            || raw["block_provider"] != "minecraft:mangrove_propagule"
            || raw["exclusion_radius_xz"] != 1
            || raw["exclusion_radius_y"] != 0
            || raw["required_empty_blocks"] != 2
        {
            return Err(Error::Field("propagule attachment"));
        }
        let provider = data.worldgen("block_state_provider", "mangrove_propagule")?;
        if provider["type"] != "minecraft:randomized_int"
            || provider["property"] != "age"
            || !matches!(Size::parse(&provider["values"])?, Size::Uniform(0, 4))
        {
            return Err(Error::Field("propagule provider"));
        }
        let base = state(blocks, &provider["source"])?;
        let mut ages = [base; 5];
        for (entry, age) in ages.iter_mut().zip(["0", "1", "2", "3", "4"]) {
            *entry = replace(blocks, base, "age", age)?;
        }
        Ok(Self {
            chance: probability(raw)?,
            ages,
        })
    }
}

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn roots(
        &mut self,
        origin: Pos,
        base: Pos,
        profile: Profile,
    ) -> Result<bool, Error> {
        for dy in 0..base[1] - origin[1] {
            if !self.read(up(origin, dy))?.root_space() {
                return Ok(false);
            }
        }
        let mut roots = vec![up(base, -1)];
        for side @ [dx, dz] in SIDES {
            let start = [base[0] + dx, base[1], base[2] + dz];
            let mut arm = Vec::new();
            if !self.root_arm(profile, start, base, side, &mut arm, 0)? {
                return Ok(false);
            }
            roots.extend(arm);
            roots.push(start);
        }
        for pos in roots {
            let current = self.read(pos)?;
            if current.muddy() {
                self.root_block(pos, profile.mud)?;
            } else if current.root_space() {
                let id = profile.roots[usize::from(current.info.has(states::WATER))];
                self.root_block(pos, id)?;
                let above = up(pos, 1);
                if self.random.next_float() < profile.carpet_chance && self.read(above)?.air() {
                    self.root_block(above, profile.carpet)?;
                }
            }
        }
        Ok(true)
    }

    fn root_block(&mut self, at: Pos, id: StateId) -> Result<(), Error> {
        // Root positions are part of the shape, but never log-distance sources.
        self.extras.push(at);
        self.world.set_tree_block(at, id, 19)
    }

    fn root_arm(
        &mut self,
        profile: Profile,
        at: Pos,
        base: Pos,
        side @ [dx, dz]: [i32; 2],
        arm: &mut Vec<Pos>,
        depth: i32,
    ) -> Result<bool, Error> {
        if depth >= profile.limit || arm.len() > profile.limit.cast_unsigned() as usize {
            return Ok(false);
        }
        let dist = at.iter().zip(base).map(|(a, b)| (a - b).abs()).sum::<i32>();
        let below = up(at, -1);
        let next = [at[0] + dx, at[1], at[2] + dz];
        let (first, second) = if dist > profile.width {
            (below, None)
        } else if dist > profile.width - 3 {
            (
                below,
                (self.random.next_float() < profile.skew).then(|| up(next, -1)),
            )
        } else if self.random.next_float() >= profile.skew && self.random.next_bool() {
            (next, None)
        } else {
            (below, None)
        };
        for target in std::iter::once(first).chain(second) {
            if self.read(target)?.root_space() {
                arm.push(target);
                if !self.root_arm(profile, target, base, side, arm, depth + 1)? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    fn mangrove_log(&mut self, at: Pos, id: StateId) -> Result<bool, Error> {
        if !self.read(at)?.mangrove_space() {
            return Ok(false);
        }
        self.trunk_block(at, id)?;
        Ok(true)
    }

    pub(super) fn mangrove(
        &mut self,
        at: Pos,
        height: i32,
        log: StateId,
        profile: Profile,
    ) -> Result<Vec<Attachment>, Error> {
        let mut crowns = Vec::new();
        for dy in 0..height {
            let base = up(at, dy);
            if self.mangrove_log(base, log)?
                && dy < height - 1
                && self.random.next_float() < profile.branch_chance
            {
                let [dx, dz] = trunk::direction(self.random)?;
                let first =
                    (profile.length.sample(self.random)? - profile.length.sample(self.random)? - 1)
                        .max(0);
                let steps = profile.steps.sample(self.random)?;
                let mut tip = up(base, first);
                for level in first..(first + steps).min(height) {
                    if level == 0 {
                        continue;
                    }
                    let pos = [tip[0] + dx, base[1] + level, tip[2] + dz];
                    let placed = self.mangrove_log(pos, log)?;
                    tip = up(pos, i32::from(placed));
                    crowns.push(Attachment::single(pos, 0));
                }
                if tip[1] - base[1] > 1 {
                    crowns.push(Attachment::single(tip, 0));
                    crowns.push(Attachment::single(up(tip, -2), 0));
                }
            }
        }
        crowns.push(Attachment::single(up(at, height), 0));
        Ok(crowns)
    }

    pub(super) fn propagules(&mut self, profile: &Propagules) -> Result<(), Error> {
        let mut leaves = self.ordered_leaves();
        shuffle(self.random, &mut leaves)?;
        let mut excluded = BTreeSet::new();
        for pos in leaves {
            // The one-element direction list is sampled before the exclusion test.
            self.random.next_int_bound(1)?;
            let at = up(pos, -1);
            if excluded.contains(&at)
                || self.random.next_float() >= profile.chance
                || !self.read(at)?.air()
                || !self.read(up(at, -1))?.air()
            {
                continue;
            }
            for dx in -1..=1 {
                for dz in -1..=1 {
                    excluded.insert([at[0] + dx, at[1], at[2] + dz]);
                }
            }
            let age = self.random.next_int_bound(5)?.cast_unsigned() as usize;
            self.extras.push(at);
            self.world.set_tree_block(at, profile.ages[age], 19)?;
        }
        Ok(())
    }
}

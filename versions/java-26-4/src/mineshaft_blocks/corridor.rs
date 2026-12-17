//! Corridor excavation, decoration, support posts and rails.

use super::{Compound, Effect, Error, OreWorld, Piece, Pos, Progress, RandomSource, Tag, flag};

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Piece<'_, W, F> {
    pub(super) fn corridor(
        &mut self,
        tag: &Compound,
        progress: &mut Progress,
        key: ([i32; 2], usize),
    ) -> Result<(), Error> {
        let sections = tag
            .get("Num")
            .and_then(Tag::as_int)
            .filter(|n| (1..=4).contains(n))
            .ok_or(Error::Field("Num"))?;
        if self.frame.direction >= 4 {
            return Err(Error::Field("O"));
        }
        let end = sections * 5 - 1;
        let spiders = flag(tag, "sc")?;
        let mut placed = flag(tag, "hps")? || progress.spiders.contains(&key);
        self.carve([0, 0, 0], [2, 1, end])?;
        // The candidate box consumes draws across the whole corridor, even
        // for rows which will be clipped to a neighboring target.
        for x in 0..=2 {
            for z in 0..=end {
                if self.random.next_float() <= 0.8 {
                    self.place([x, 2, z], self.rules.palette.cave)?;
                }
            }
        }
        if spiders {
            for y in 0..=1 {
                for x in 0..=2 {
                    for z in 0..=end {
                        let pos = [x, y, z];
                        if self.random.next_float() <= 0.6 && self.interior(pos)? {
                            self.place(pos, self.rules.palette.web)?;
                        }
                    }
                }
            }
        }
        for section in 0..sections {
            let z = 2 + section * 5;
            self.support(z)?;
            for (offset, chance) in [(-1, 0.1), (1, 0.1), (-2, 0.05), (2, 0.05)] {
                for x in [0, 2] {
                    self.web([x, 2, z + offset], chance)?;
                }
            }
            for pos in [[2, 0, z - 1], [0, 0, z + 1]] {
                if self.random.next_int_bound(100)? == 0 {
                    self.chest(pos)?;
                }
            }
            if spiders && !placed {
                let pos = [1, 0, z - 1 + self.random.next_int_bound(3)?];
                let at = self.frame.world(pos);
                if self.inside(at) && self.interior(pos)? {
                    placed = true;
                    progress.spiders.insert(key);
                    self.world.set_block(at, self.rules.palette.spawner)?;
                    (self.sink)(self.world, Effect::CaveSpiderSpawner(at))?;
                }
            }
        }
        for x in 0..=2 {
            for z in 0..=end {
                self.planks([x, -1, z])?;
            }
        }
        self.pillars(2)?;
        if sections > 1 {
            self.pillars(end - 2)?;
        }
        if flag(tag, "hr")? {
            for z in 0..=end {
                let base = self.get([1, -1, z])?;
                if !base.air() && base.solid() {
                    let pos = [1, 0, z];
                    let chance = if self.interior(pos)? { 0.7 } else { 0.9 };
                    if self.random.next_float() < chance {
                        self.place(pos, self.rules.palette.rail[self.frame.direction])?;
                    }
                }
            }
        }
        Ok(())
    }

    fn support(&mut self, z: i32) -> Result<(), Error> {
        for x in 0..=2 {
            if self.get([x, 3, z])?.air() {
                return Ok(());
            }
        }
        let dir = self.frame.direction;
        for (x, id) in [(0, self.wood.left[dir]), (2, self.wood.right[dir])] {
            for y in 0..=1 {
                self.place([x, y, z], id)?;
            }
        }
        let corners = self.random.next_int_bound(4)? == 0;
        for x in 0..=2 {
            if x != 1 || !corners {
                self.place([x, 2, z], self.wood.planks)?;
            }
        }
        if !corners {
            let blocks = &self.rules.palette;
            for (at, id) in [
                (z - 1, blocks.torch_front[dir]),
                (z + 1, blocks.torch_back[dir]),
            ] {
                if self.random.next_float() < 0.05 {
                    self.place([1, 2, at], id)?;
                }
            }
        }
        Ok(())
    }

    fn web(&mut self, local: Pos, chance: f32) -> Result<(), Error> {
        if !self.interior(local)? || self.random.next_float() >= chance {
            return Ok(());
        }
        let [x, y, z] = self.frame.world(local);
        let mut count = 0;
        // Face indices point back toward the prospective web.
        for (pos, face) in [
            ([x, y - 1, z], 1),
            ([x, y + 1, z], 0),
            ([x, y, z - 1], 4),
            ([x, y, z + 1], 2),
            ([x - 1, y, z], 3),
            ([x + 1, y, z], 5),
        ] {
            if self.inside(pos) && self.read(pos)?.sturdy(face) {
                count += 1;
                if count == 2 {
                    self.place(local, self.rules.palette.web)?;
                    break;
                }
            }
        }
        Ok(())
    }

    fn chest(&mut self, local: Pos) -> Result<(), Error> {
        let at = self.frame.world(local);
        let [x, y, z] = at;
        if !self.inside(at) || !self.read(at)?.air() || self.read([x, y - 1, z])?.air() {
            return Ok(());
        }
        let palette = &self.rules.palette;
        let rail = if self.random.next_bool() {
            palette.rail
        } else {
            palette.cross_rail
        };
        self.place(local, rail[self.frame.direction])?;
        let loot_seed = self.random.next_long();
        (self.sink)(self.world, Effect::ChestMinecart { at, loot_seed })
    }

    fn pillars(&mut self, z: i32) -> Result<(), Error> {
        for x in [0, 2] {
            let local = [x, -1, z];
            if self.get(local)?.default == self.wood.planks {
                self.pillar(self.frame.world(local))?;
            }
        }
        Ok(())
    }

    fn pillar(&mut self, [x, y, z]: Pos) -> Result<(), Error> {
        // Search both ways at equal distance, preferring a floor anchor
        // on a tie. These writes bypass the regular piece replacement and
        // fence mark path.
        let mut down = true;
        let mut up = true;
        for distance in 1..=51 {
            if down {
                let bottom = y - distance;
                let state = self.read([x, bottom, z])?;
                let free = state.replaceable && state.default != self.rules.palette.lava;
                if !free && state.sturdy(1) {
                    for h in bottom + 1..y {
                        self.world.set_block([x, h, z], self.wood.log)?;
                    }
                    return Ok(());
                }
                down = distance <= 20 && free && bottom > -63;
            }
            if up {
                let top = y + distance;
                let state = self.read([x, top, z])?;
                if !state.replaceable && state.chain_anchor() {
                    self.world.set_block([x, y + 1, z], self.wood.fence)?;
                    for h in y + 2..top {
                        self.world.set_block([x, h, z], self.rules.palette.chain)?;
                    }
                    return Ok(());
                }
                up = distance <= 50 && state.replaceable && top < 319;
            }
            if !up && !down {
                break;
            }
        }
        Ok(())
    }
}

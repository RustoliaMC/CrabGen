//! Canopy dimensions are sampled before clearance. Crown offsets are
//! sampled after the trunk, once per foliage attachment.

use super::{
    Attempt, Error, Leaves, Pos, Random, RandomSource, Size, Tree, TreeWorld, trunk::Attachment,
};
use serde_json::Value;

#[derive(Debug, Clone, Copy)]
enum Style {
    Acacia,
    Cherry(Size, super::cherry::Crown),
    DarkOak,
    Fancy(Size),
    Spruce(Size),
    Pine(Size),
    Poplar(Size, f32),
    Blob(Size),
    Bush(Size),
    MegaPine(Size),
    MegaJungle(Size),
    Spread(Size, u8),
}

#[derive(Debug)]
enum Radius {
    Size(Size),
    Weighted(super::Weighted<i32>),
}

#[derive(Debug)]
pub(super) struct Crown {
    radius: Radius,
    offset: Size,
    style: Style,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Canopy {
    height: i32,
    radius: i32,
}

impl Crown {
    pub(super) fn parse(raw: &Value) -> Result<Self, Error> {
        let style = match raw["type"].as_str() {
            Some("minecraft:acacia_foliage_placer") => Style::Acacia,
            Some("minecraft:cherry_foliage_placer") => Style::Cherry(
                Size::parse(&raw["height"])?,
                super::cherry::Crown::parse(raw)?,
            ),
            Some("minecraft:dark_oak_foliage_placer") => Style::DarkOak,
            Some("minecraft:poplar_foliage_placer") => Style::Poplar(
                Size::parse(&raw["height"])?,
                super::decorators::chance(&raw["side_hole_chance"])?,
            ),
            Some("minecraft:fancy_foliage_placer") => Style::Fancy(Size::parse(&raw["height"])?),
            Some("minecraft:blob_foliage_placer") => Style::Blob(Size::parse(&raw["height"])?),
            Some("minecraft:bush_foliage_placer") => Style::Bush(Size::parse(&raw["height"])?),
            Some("minecraft:mega_pine_foliage_placer") => {
                Style::MegaPine(Size::parse(&raw["crown_height"])?)
            }
            Some("minecraft:jungle_foliage_placer") => {
                Style::MegaJungle(Size::parse(&raw["height"])?)
            }
            Some("minecraft:spruce_foliage_placer") => {
                Style::Spruce(Size::parse(&raw["trunk_height"])?)
            }
            Some("minecraft:pine_foliage_placer") => Style::Pine(Size::parse(&raw["height"])?),
            Some("minecraft:random_spread_foliage_placer") => Style::Spread(
                Size::parse(&raw["foliage_height"])?,
                raw["leaf_placement_attempts"]
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .ok_or(Error::Field("leaf attempts"))?,
            ),
            _ => return Err(Error::Field("foliage placer")),
        };
        Ok(Self {
            style,
            radius: if raw["radius"]["type"] == "minecraft:weighted_list" {
                Radius::Weighted(super::Weighted::parse(
                    &raw["radius"]["distribution"],
                    Error::Field,
                    super::config::small,
                )?)
            } else {
                Radius::Size(Size::parse(&raw["radius"])?)
            },
            offset: Size::parse(&raw["offset"])?,
        })
    }

    pub(super) fn dimensions(&self, wanted: i32, rng: &mut Random) -> Result<Canopy, Error> {
        let height = match self.style {
            Style::Spruce(trunk) => (wanted - trunk.sample(rng)?).max(4),
            Style::Acacia => 0,
            Style::DarkOak => 4,
            Style::Blob(h)
            | Style::Cherry(h, _)
            | Style::MegaPine(h)
            | Style::MegaJungle(h)
            | Style::Bush(h)
            | Style::Pine(h)
            | Style::Poplar(h, _)
            | Style::Fancy(h)
            | Style::Spread(h, _) => h.sample(rng)?,
        };
        let mut radius = match &self.radius {
            Radius::Size(size) => size.sample(rng)?,
            Radius::Weighted(values) => *values.sample(rng)?,
        };
        if matches!(self.style, Style::Pine(_)) {
            radius += rng.next_int_bound((wanted - height + 1).max(1))?;
        }
        Ok(Canopy { height, radius })
    }
}

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn canopy(
        &mut self,
        tree: &Tree,
        at @ Attachment {
            center,
            extra,
            double,
        }: Attachment,
        Canopy { height, radius }: Canopy,
    ) -> Result<(), Error> {
        let offset = tree.crown.offset.sample(self.random)?;
        match tree.crown.style {
            Style::MegaPine(_) => self.conifer_crown(tree, at, height, radius, offset)?,
            Style::Poplar(_, chance) => self.poplar_crown(
                tree,
                super::up(center, offset),
                height,
                radius + extra - 1,
                chance,
            )?,
            Style::Cherry(_, crown) => self.cherry_crown(
                tree,
                super::up(center, offset),
                height,
                radius + extra - 1,
                crown,
            )?,
            Style::MegaJungle(_) => self.jungle_crown(tree, at, height, radius, offset)?,
            Style::DarkOak => self.dark_crown(tree, super::up(center, offset), radius, double)?,
            Style::Spread(_, attempts) => self.scatter(tree, center, height, radius, attempts)?,
            Style::Acacia => {
                let top = super::up(center, offset);
                self.row(tree, top, radius + extra, -1)?;
                self.row(tree, top, radius - 1, 0)?;
                self.row(tree, top, radius + extra - 1, 0)?;
            }
            Style::Fancy(_) => {
                for dy in (offset - height..=offset).rev() {
                    let width = radius + i32::from(dy != offset && dy != offset - height);
                    self.row(tree, center, width, dy)?;
                }
            }
            Style::Spruce(_) => {
                let mut width = self.random.next_int_bound(2)?;
                let mut limit = 1;
                let mut reset = 0;
                for dy in (-height..=offset).rev() {
                    self.row(tree, center, width, dy)?;
                    if width >= limit {
                        width = reset;
                        reset = 1;
                        limit = (limit + 1).min(radius);
                    } else {
                        width += 1;
                    }
                }
            }
            Style::Pine(_) => {
                let mut width = 0;
                for dy in (offset - height..=offset).rev() {
                    self.row(tree, center, width, dy)?;
                    if width > 0 && dy == offset - height + 1 {
                        width -= 1;
                    } else if width < radius {
                        width += 1;
                    }
                }
            }
            Style::Bush(_) => {
                for dy in (offset - height..=offset).rev() {
                    self.row(tree, center, radius + extra - 1 - dy, dy)?;
                }
            }
            Style::Blob(_) => {
                for dy in (offset - height..=offset).rev() {
                    self.row(tree, center, (radius - 1 - dy / 2).max(0), dy)?;
                }
            }
        }
        Ok(())
    }

    fn scatter(
        &mut self,
        tree: &Tree,
        [x, y, z]: Pos,
        height: i32,
        radius: i32,
        attempts: u8,
    ) -> Result<(), Error> {
        for _ in 0..attempts {
            let mut offset = |limit| -> Result<i32, Error> {
                Ok(self.random.next_int_bound(limit)? - self.random.next_int_bound(limit)?)
            };
            let pos = [
                x + offset(radius)?,
                y + offset(height)?,
                z + offset(radius)?,
            ];
            self.leaf(tree, pos)?;
        }
        Ok(())
    }

    fn row(&mut self, tree: &Tree, [x, y, z]: Pos, radius: i32, dy: i32) -> Result<(), Error> {
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                let corner = dx.abs() == radius && dz.abs() == radius;
                let skip = match tree.crown.style {
                    Style::Bush(_) => corner && self.random.next_int_bound(2)? == 0,
                    // Even the top corners that never get leaves draw once.
                    Style::Blob(_) => corner && (self.random.next_int_bound(2)? == 0 || dy == 0),
                    Style::Acacia if dy == 0 => {
                        (dx.abs() > 1 || dz.abs() > 1) && dx != 0 && dz != 0
                    }
                    Style::Fancy(_) => {
                        let cx = 2 * dx.abs() + 1;
                        let cz = 2 * dz.abs() + 1;
                        cx * cx + cz * cz > 4 * radius * radius
                    }
                    _ => corner && radius > 0,
                };
                if skip {
                    continue;
                }
                self.leaf(tree, [x + dx, y + dy, z + dz])?;
            }
        }
        Ok(())
    }

    pub(super) fn leaf(&mut self, tree: &Tree, pos: Pos) -> Result<(), Error> {
        let current = self.read(pos)?;
        if current.leaf_space() {
            let variants = match &tree.leaves {
                Leaves::Fixed(pair) => pair,
                Leaves::Weighted(source) => source.sample(self.random)?,
            };
            let id = variants[usize::from(current.source())];
            self.foliage.push(pos);
            self.world.set_tree_block(pos, id, 19)?;
        }
        Ok(())
    }
}

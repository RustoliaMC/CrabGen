//! Bind selected diagnostic slots to their configured algorithms.

use super::{Error, Features, Pass, Window};
use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

const SELECTORS: [&str; 30] = [
    "minecraft:cherry_bees_005",
    "minecraft:mangrove_vegetation",
    "minecraft:pale_garden_vegetation",
    "minecraft:trees_dappled_forest",
    "minecraft:seagrass_mid",
    "minecraft:seagrass_tall",
    "minecraft:birch_tall",
    "minecraft:dark_forest_vegetation",
    "minecraft:mushroom_island_vegetation",
    "minecraft:trees_flower_forest",
    "minecraft:trees_badlands",
    "minecraft:trees_grove",
    "minecraft:meadow_trees",
    "minecraft:trees_windswept_hills",
    "minecraft:swamp_oak",
    "minecraft:trees_sparse_jungle",
    "minecraft:trees_jungle",
    "minecraft:bamboo_vegetation",
    "minecraft:trees_old_growth_pine_taiga",
    "minecraft:trees_old_growth_spruce_taiga",
    "minecraft:trees_snowy",
    "minecraft:trees_taiga",
    "minecraft:trees_water",
    "minecraft:trees_birch",
    "minecraft:trees_birch_and_oak_leaf_litter",
    "minecraft:trees_plains",
    "minecraft:trees_savanna",
    "minecraft:forest_flowers",
    "minecraft:seagrass_short",
    "minecraft:seagrass_slightly_less_short",
];

#[derive(Clone, Copy)]
pub(super) enum Handler {
    Ore,
    Pile,
    Branch,
    Tree,
    Caves,
    Lush,
    Vine,
    Multiface,
    Sculk,
    Outcrop,
    Fossil,
    Coral,
    Well,
    Magma,
    Geode,
    Simple,
    Column,
    Ice,
    Room,
    Lake,
    Sulfur,
    Spring,
    Deposit,
    Freeze,
}

impl Features<'_> {
    pub(super) fn handler(&self, id: &str, pass: Pass) -> Option<Handler> {
        let underground = pass >= Pass::Lakes;
        let plants = pass >= Pass::Plants;
        Some(match id {
            _ if self.ores.supports(id) => Handler::Ore,
            _ if pass != Pass::Ores && self.deposits.supports(id) => Handler::Deposit,
            "minecraft:freeze_top_layer" if pass >= Pass::Freeze => Handler::Freeze,
            "minecraft:lake_lava" if underground => Handler::Lake,
            _ if underground && id.starts_with("minecraft:ice_cave_ore_") => Handler::Branch,
            "minecraft:amethyst_geode" if plants => Handler::Geode,
            "minecraft:underwater_magma" if plants => Handler::Magma,
            _ if plants && self.simple.supports(id) => Handler::Simple,
            "minecraft:monster_room" if pass >= Pass::Rooms => Handler::Room,
            _ if pass >= Pass::Ocean && self.icebergs.supports(id) => Handler::Ice,
            _ if pass >= Pass::Ocean && self.columns.supports(id) => Handler::Column,
            _ if pass >= Pass::Vegetation && self.multiface.supports(id) => Handler::Multiface,
            "minecraft:bamboo_no_podzol" | "minecraft:bamboo_some_podzol"
                if pass >= Pass::Vegetation =>
            {
                Handler::Tree
            }
            _ if pass >= Pass::Vegetation && SELECTORS.contains(&id) => Handler::Branch,
            _ if pass >= Pass::Caves && self.caves.supports(id) => Handler::Caves,
            "minecraft:vines" if pass >= Pass::Caves => Handler::Vine,
            "minecraft:pointed_dripstone"
            | "minecraft:sulfur_spike"
            | "minecraft:lush_caves_clay"
                if pass >= Pass::Caves =>
            {
                Handler::Branch
            }
            _ if pass >= Pass::Caves
                && id != "minecraft:rooted_sulfur_spring"
                && self.lush.supports(id) =>
            {
                Handler::Lush
            }
            _ if pass == Pass::AllFeatures && crate::fossils::Fossils::supports(id) => {
                Handler::Fossil
            }
            "minecraft:ice_spike" | "minecraft:forest_rock" if pass == Pass::AllFeatures => {
                Handler::Outcrop
            }
            "minecraft:desert_well"
            | "minecraft:warm_ocean_vegetation"
            | "minecraft:sculk_patch_deep_dark"
            | "minecraft:sulfur_pool"
                if pass == Pass::AllFeatures =>
            {
                Handler::Branch
            }
            "minecraft:rooted_sulfur_spring" if pass == Pass::AllFeatures => Handler::Lush,
            _ => return None,
        })
    }

    pub(super) fn place(
        &self,
        world: &mut Window<'_>,
        handler: Handler,
        id: &str,
        at: Pos,
        stream: &mut Random,
    ) -> Result<bool, Error> {
        Ok(match handler {
            Handler::Branch => {
                return self.branches.visit(
                    &self.modifiers,
                    world,
                    id,
                    at,
                    stream,
                    |world, leaf, at, random| self.terminal(world, leaf, at, random),
                );
            }
            Handler::Caves => self.caves.place(world, id, at, stream)?,
            Handler::Vine => self.multiface.vine(world, at)?,
            Handler::Lush => {
                return self.lush.place(world, id, at, stream, |w, child, p, rng| {
                    self.child(w, child, p, rng)
                });
            }
            Handler::Coral => {
                return self
                    .corals
                    .place(world, id, at, stream, |w, child, p, rng| {
                        self.child(w, child, p, rng)
                    });
            }
            Handler::Fossil => {
                self.fossils
                    .place_with(world, id, at, stream, super::templates::effect)?
            }
            Handler::Outcrop => self.outcrops.place(world, id, at, stream)?,
            Handler::Well => self.scattered.desert_well_with(
                world,
                id,
                at,
                stream,
                super::templates::scattered_effect,
            )?,
            Handler::Tree => self.trees.place(world, id, at, stream)?,
            Handler::Sculk => self.multiface.patch(world, at, stream)?,
            Handler::Multiface => self.multiface.place(world, id, at, stream)?,
            Handler::Geode => self.geode.place(world, at, stream)?,
            Handler::Column => self.columns.place(world, id, at, stream)?,
            Handler::Room => self.rooms.place(world, at, stream)?,
            Handler::Ice => self.icebergs.place(world, id, at, stream)?,
            Handler::Magma => self.magma.place(world, at, stream)?,
            Handler::Simple => self.simple.place(world, id, at, stream)?,
            Handler::Lake => self.lake.place(world, at, stream)?,
            Handler::Sulfur => self.lake.place_sulfur(world, at, stream, &self.freeze)?,
            Handler::Spring => self.springs.place(world, id, at, stream)?,
            Handler::Pile => self.piles.place(world, id, at, stream)?,
            Handler::Ore => self.ores.place(world, id, at, stream)?,
            Handler::Deposit => self.deposits.place(world, id, at, stream)?,
            Handler::Freeze => self.freeze.place(world, at)?,
        })
    }

    fn child(
        &self,
        world: &mut Window<'_>,
        id: &str,
        at: Pos,
        stream: &mut Random,
    ) -> Result<bool, Error> {
        self.branches.visit_placed(
            &self.modifiers,
            world,
            id,
            at,
            stream,
            |world, leaf, pos, random| self.terminal(world, leaf, pos, random),
        )
    }

    pub(super) fn terminal(
        &self,
        world: &mut Window<'_>,
        leaf: crate::branches::Terminal<'_>,
        at: Pos,
        stream: &mut Random,
    ) -> Result<bool, Error> {
        // The weighted coral overlay's empty branch succeeds without a draw.
        if leaf.kind == "minecraft:no_op" {
            return Ok(true);
        }
        let handler = self
            .leaf_handler(leaf.id)
            .ok_or_else(|| Error::Leaf(leaf.id.to_owned()))?;
        self.place(world, handler, leaf.id, at, stream)
    }

    pub(super) fn leaf_handler(&self, id: &str) -> Option<Handler> {
        Some(if self.scattered.supports_well(id) {
            Handler::Well
        } else if self.corals.supports(id) {
            Handler::Coral
        } else if self.trees.supports(id) {
            Handler::Tree
        } else if matches!(
            id,
            "minecraft:sculk_patch_deep_dark#/features/0/feature"
                | "minecraft:sculk_patch_ancient_city#/features/0/feature"
        ) {
            Handler::Sculk
        } else if id == "minecraft:sulfur_pool#/features/0/feature" {
            Handler::Sulfur
        } else if self.springs.supports(id) {
            Handler::Spring
        } else if self.lush.supports(id) {
            Handler::Lush
        } else if self.caves.supports(id) {
            Handler::Caves
        } else if self.piles.supports(id) {
            Handler::Pile
        } else if self.ores.supports(id) {
            Handler::Ore
        } else if self.simple.supports(id) {
            Handler::Simple
        } else if self.columns.supports(id) {
            Handler::Column
        } else {
            // A named terminal can also appear as a top-level placement.
            // Never re-enter a selector from its terminal callback.
            return self
                .handler(id, Pass::AllFeatures)
                .filter(|h| !matches!(h, Handler::Branch));
        })
    }
}

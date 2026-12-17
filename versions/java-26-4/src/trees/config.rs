//! Compile the pinned Overworld's supported tree profiles.

use super::{
    BTreeMap, BlockRegistry, Branches, Clearance, Crown, DataPack, Decorator, Error, Fallen,
    Leaves, Logs, Profile, Size, Tree, Trunk, Weighted,
};
use crate::feature_values::{replace, state};
use serde_json::Value;

const SUPPORTED: [&str; 47] = [
    "acacia",
    "azalea_tree",
    "bamboo_no_podzol",
    "bamboo_some_podzol",
    "birch",
    "birch_bees_0002",
    "birch_bees_0002_leaf_litter",
    "birch_bees_002",
    "birch_leaf_litter",
    "cherry_bees_005",
    "dark_oak_leaf_litter",
    "fallen_birch_tree",
    "fallen_jungle_tree",
    "fallen_oak_tree",
    "fallen_poplar_tree",
    "fallen_spruce_tree",
    "fallen_super_birch_tree",
    "fancy_oak",
    "fancy_oak_bees",
    "fancy_oak_bees_0002_leaf_litter",
    "fancy_oak_bees_002",
    "fancy_oak_bees_005",
    "fancy_oak_leaf_litter",
    "huge_brown_mushroom",
    "huge_red_mushroom",
    "jungle_bush",
    "jungle_tree",
    "mangrove",
    "mega_jungle_tree",
    "mega_pine",
    "mega_spruce",
    "oak",
    "oak_bees_0002_leaf_litter",
    "oak_bees_002",
    "oak_bees_005",
    "oak_leaf_litter",
    "orange_poplar_leaf_litter",
    "pale_oak",
    "pale_oak_creaking",
    "pine",
    "red_poplar_leaf_litter",
    "spruce",
    "super_birch_bees",
    "super_birch_bees_0002",
    "swamp_oak",
    "tall_mangrove",
    "yellow_poplar_leaf_litter",
];

pub(super) fn profiles(
    data: &DataPack,
    blocks: &BlockRegistry,
    graph: &Branches,
) -> Result<BTreeMap<String, Profile>, Error> {
    let soil = data.worldgen("block_state_provider", "soil_beneath_tree")?;
    let rule = &soil["rules"][0];
    let test = &rule["if_true"];
    if soil["type"] != "minecraft:rule_based"
        || test["type"] != "minecraft:not"
        || test["predicate"]["type"] != "minecraft:matching_block_tag"
        || test["predicate"]["tag"] != "minecraft:cannot_replace_below_tree_trunk"
        || rule["then"]["id"] != "minecraft:dirt"
    {
        return Err(Error::Field("soil provider"));
    }
    let mut features = BTreeMap::new();
    for leaf in graph.terminals() {
        let id = leaf.id.trim_start_matches("minecraft:");
        if SUPPORTED.contains(&id) {
            let profile = match leaf.kind {
                "minecraft:bamboo" => {
                    Profile::Bamboo(super::decorators::probability(leaf.definition)?)
                }
                "minecraft:tree" => Profile::Standing(Tree::parse(data, blocks, leaf.definition)?),
                "minecraft:fallen_tree" => Profile::Fallen(Fallen::parse(blocks, leaf.definition)?),
                "minecraft:huge_brown_mushroom" | "minecraft:huge_red_mushroom" => {
                    Profile::Mushroom(super::mushroom::Mushroom::parse(blocks, leaf.definition)?)
                }
                _ => return Err(Error::Field("tree type")),
            };
            features.insert(leaf.id.to_owned(), profile);
        }
    }
    Ok(features)
}

pub(super) fn small(raw: &Value) -> Result<i32, Error> {
    raw.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| (0..=24).contains(n))
        .ok_or(Error::Field("tree dimension"))
}

impl Size {
    pub(super) fn parse(raw: &Value) -> Result<Self, Error> {
        if raw["type"] == "minecraft:uniform" {
            let min = small(&raw["min_inclusive"])?;
            let max = small(&raw["max_inclusive"])?;
            if min > max {
                return Err(Error::Field("dimension interval"));
            }
            Ok(Self::Uniform(min, max))
        } else {
            Ok(Self::Fixed(small(raw)?))
        }
    }
}

impl Clearance {
    fn parse(raw: &Value, ignore_vines: bool) -> Result<Self, Error> {
        let middle = match raw["type"].as_str() {
            Some("minecraft:two_layers_feature_size") => None,
            Some("minecraft:three_layers_feature_size") => Some((
                raw.get("upper_limit").map_or(Ok(1), small)?,
                raw.get("middle_size").map_or(Ok(1), small)?,
            )),
            _ => return Err(Error::Field("minimum size")),
        };
        Ok(Self {
            middle,
            ignore_vines,
            limit: raw.get("limit").map_or(Ok(1), small)?,
            lower: raw.get("lower_size").map_or(Ok(0), small)?,
            upper: raw.get("upper_size").map_or(Ok(1), small)?,
            clip: raw.get("min_clipped_height").map(small).transpose()?,
        })
    }
}

impl Tree {
    fn parse(data: &DataPack, blocks: &BlockRegistry, raw: &Value) -> Result<Self, Error> {
        if raw["type"] != "minecraft:tree"
            || raw.get("root_placer").is_some()
                && raw["trunk_placer"]["type"] != "minecraft:upwards_branching_trunk_placer"
        {
            return Err(Error::Field("tree definition"));
        }
        let trunk = &raw["trunk_placer"];
        let ignore_vines = raw["ignore_vines"]
            .as_bool()
            .ok_or(Error::Field("ignore vines"))?;
        let ground = &raw["below_trunk_provider"];
        let ground = if ground == "minecraft:soil_beneath_tree" {
            None
        } else if ground["id"] == "minecraft:rooted_dirt" {
            Some(state(blocks, ground)?)
        } else {
            return Err(Error::Field("ground provider"));
        };
        let shape = match trunk["type"].as_str() {
            Some("minecraft:straight_trunk_placer") if trunk.get("trunk_width").is_none() => {
                Trunk::Straight
            }
            Some("minecraft:forking_trunk_placer") => Trunk::Forked,
            Some("minecraft:cherry_trunk_placer") => {
                Trunk::Cherry(super::cherry::Branches::parse(trunk)?)
            }
            Some("minecraft:dark_oak_trunk_placer") => Trunk::DarkOak,
            Some("minecraft:upwards_branching_trunk_placer") => {
                Trunk::Mangrove(super::mangrove::Profile::parse(blocks, raw)?)
            }
            Some("minecraft:poplar_trunk_placer") => Trunk::Poplar {
                above: Size::parse(&trunk["trunk_height_above_branches"])?,
                branches: Size::parse(&trunk["branch_amount"])?,
            },
            Some("minecraft:giant_trunk_placer") => Trunk::Giant { jungle: false },
            Some("minecraft:mega_jungle_trunk_placer") => Trunk::Giant { jungle: true },
            Some("minecraft:fancy_trunk_placer") => Trunk::Fancy,
            Some("minecraft:bending_trunk_placer") => Trunk::Bending {
                first: small(&trunk["min_height_for_leaves"])?,
                length: Size::parse(&trunk["bend_length"])?,
            },
            _ => return Err(Error::Field("trunk placer")),
        };
        let provider = &raw["foliage_provider"];
        let variants = |raw: &Value| -> Result<_, Error> {
            let leaf = state(blocks, raw)?;
            Ok([leaf, replace(blocks, leaf, "waterlogged", "true")?])
        };
        let leaves = if provider["type"] == "minecraft:weighted" {
            Leaves::Weighted(Weighted::parse(
                &provider["entries"],
                Error::Field,
                variants,
            )?)
        } else {
            Leaves::Fixed(variants(provider)?)
        };
        Ok(Self {
            height: [
                small(&trunk["base_height"])?,
                small(&trunk["height_rand_a"])?,
                small(&trunk["height_rand_b"])?,
            ],
            clearance: Clearance::parse(&raw["minimum_size"], ignore_vines)?,
            trunk: shape,
            logs: Logs::resolve(blocks, state(blocks, &raw["trunk_provider"])?)?,
            ground,
            leaves,
            crown: Crown::parse(&raw["foliage_placer"])?,
            decorators: raw["decorators"]
                .as_array()
                .filter(|v| v.len() <= 8)
                .ok_or(Error::Field("decorators"))?
                .iter()
                .map(|entry| Decorator::parse(data, blocks, entry))
                .collect::<Result<_, _>>()?,
        })
    }
}

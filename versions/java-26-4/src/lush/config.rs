//! Decode the bounded 26.4 profiles once from the verified graph.

use super::{
    Algorithm, BTreeMap, BlockRegistry, Branches, Error, Patch, Profile, Root,
    patch::Size,
    states::{CLAY, MOSS},
};
use crate::feature_values::state;
use serde_json::Value;

pub(super) fn profiles(
    blocks: &BlockRegistry,
    branches: &Branches,
) -> Result<BTreeMap<String, Profile>, Error> {
    let mut profiles = BTreeMap::new();
    for leaf in branches.terminals() {
        let raw = leaf.definition;
        let algorithm = match leaf.kind {
            "minecraft:vegetation_patch" | "minecraft:waterlogged_vegetation_patch" => {
                Algorithm::Patch(Patch::parse(
                    blocks,
                    raw,
                    leaf.kind == "minecraft:waterlogged_vegetation_patch",
                )?)
            }
            "minecraft:root_system" => Algorithm::Root(Root::parse(blocks, raw)?),
            _ => continue,
        };
        let child = leaf
            .child
            .ok_or(Error::Field("nested placed feature"))?
            .to_owned();
        profiles.insert(leaf.id.to_owned(), Profile { algorithm, child });
    }
    Ok(profiles)
}

fn number(raw: &Value, min: i32, max: i32) -> Result<i32, Error> {
    raw.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| (min..=max).contains(n))
        .ok_or(Error::Field("dimension"))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "vanilla decodes these probabilities as single precision"
)]
fn chance(raw: &Value) -> Result<f32, Error> {
    raw.as_f64()
        .filter(|n| (0.0..=1.0).contains(n))
        .map(|n| n as f32)
        .ok_or(Error::Field("probability"))
}

impl Size {
    pub(super) fn parse(raw: &Value) -> Result<Self, Error> {
        // A radius up to seven plus one boundary column keeps the
        // X/Z span under 31. Distinct columns then have distinct hashes.
        if raw["type"] == "minecraft:uniform" {
            let min = number(&raw["min_inclusive"], 1, 7)?;
            Ok(Self::Uniform(min, number(&raw["max_inclusive"], min, 7)?))
        } else {
            Ok(Self::Fixed(number(raw, 1, 7)?))
        }
    }
}

impl Patch {
    fn parse(blocks: &BlockRegistry, raw: &Value, pool: bool) -> Result<Self, Error> {
        let replaceable = match raw["replaceable"].as_str() {
            Some("#minecraft:moss_replaceable") => MOSS,
            Some("#minecraft:lush_ground_replaceable") => CLAY,
            _ => return Err(Error::Field("patch replaceable tag")),
        };
        let direction = match raw["surface"].as_str() {
            Some("floor") => -1,
            Some("ceiling") if !pool => 1,
            _ => return Err(Error::Field("patch surface")),
        };
        Ok(Self {
            pool,
            direction,
            radius: Size::parse(&raw["xz_radius"])?,
            depth: Size::parse(&raw["depth"])?,
            range: number(&raw["vertical_range"], 1, 5)?,
            edge: chance(&raw["extra_edge_column_chance"])?,
            extra: chance(&raw["extra_bottom_block_chance"])?,
            vegetation: chance(&raw["vegetation_chance"])?,
            replaceable,
            material: state(blocks, &raw["ground_state"])?,
        })
    }
}

fn azalea_predicate(predicate: &Value) -> Result<bool, Error> {
    if predicate
        == &serde_json::json!({"type":"minecraft:matching_block_tag","tag":"minecraft:air"})
    {
        return Ok(false);
    }
    let tests = &predicate["predicates"];
    let start = &tests[0];
    if predicate["type"] != "minecraft:all_of"
        || tests.as_array().map(Vec::len) != Some(2)
        || start["type"] != "minecraft:any_of"
        || start["predicates"].as_array().map(Vec::len) != Some(2)
        || start["predicates"][0]["type"] != "minecraft:matching_block_tag"
        || start["predicates"][0]["tag"] != "minecraft:air"
        || start["predicates"][1]["type"] != "minecraft:matching_block_tag"
        || start["predicates"][1]["tag"] != "minecraft:replaceable_by_trees"
        || tests[1]["type"] != "minecraft:matching_block_tag"
        || tests[1]["tag"] != "minecraft:azalea_grows_on"
        || tests[1]["offset"] != serde_json::json!([0, -1, 0])
    {
        return Err(Error::Field("allowed tree position"));
    }
    Ok(true)
}

impl Root {
    fn parse(blocks: &BlockRegistry, raw: &Value) -> Result<Self, Error> {
        if raw["root_replaceable"] != "#minecraft:azalea_root_replaceable" {
            return Err(Error::Field("root replaceable tag"));
        }
        Ok(Self {
            azalea: azalea_predicate(&raw["allowed_tree_position"])?,
            height: number(&raw["root_column_max_height"], 1, 256)?,
            clearance: number(&raw["required_vertical_space_for_tree"], 1, 32)?,
            water: number(&raw["allowed_vertical_water_for_tree"], 0, 32)?,
            distance: number(&raw["level_test_distance"], 0, 16)?,
            deviation: number(&raw["max_level_deviation"], 0, 16)?,
            radius: number(&raw["root_radius"], 1, 16)?,
            attempts: number(&raw["root_placement_attempts"], 1, 64)?,
            material: state(blocks, &raw["root_state_provider"])?,
            hanging: state(blocks, &raw["hanging_root_state_provider"])?,
            span: number(&raw["hanging_roots_vertical_span"], 1, 16)?,
            spread: number(&raw["hanging_root_radius"], 1, 16)?,
            tries: number(&raw["hanging_root_placement_attempts"], 1, 64)?,
        })
    }
}

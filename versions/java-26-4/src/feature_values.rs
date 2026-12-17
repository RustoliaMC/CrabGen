//! Shared 26.4 feature codecs and deterministic position ordering.

use crabgen_data::blocks::{BlockRegistry, Error, StateId};
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};
use serde_json::Value;

// Java iterates HashSet<BlockPos> by bucket, keeping insertion order in
// each list. This models non-treeified buckets of unique positions.
pub(crate) fn order_positions(points: &mut [[i32; 3]]) {
    let capacity = (points.len() * 4).div_ceil(3).next_power_of_two().max(16);
    points.sort_by_key(|&[x, y, z]| {
        let hash = z
            .wrapping_mul(31)
            .wrapping_add(y)
            .wrapping_mul(31)
            .wrapping_add(x)
            .cast_unsigned();
        ((hash ^ (hash >> 16)) as usize) & (capacity - 1)
    });
}

/// Resolve a state encoded as a bare block ID or a record with properties.
pub(crate) fn state(blocks: &BlockRegistry, raw: &Value) -> Result<StateId, Error> {
    let name = raw
        .as_str()
        .or_else(|| raw["id"].as_str())
        .ok_or(Error::InvalidReport)?;
    let Some(props) = raw.get("properties") else {
        return blocks
            .default_state(name)
            .ok_or_else(|| Error::UnknownBlock(name.to_owned()));
    };
    let invalid = || Error::InvalidProperties(name.to_owned());
    let pairs = props
        .as_object()
        .ok_or_else(invalid)?
        .iter()
        .map(|(k, v)| Ok((k, v.as_str().ok_or_else(invalid)?)))
        .collect::<Result<Vec<_>, Error>>()?;
    blocks.state_id(name, pairs)
}

/// Replace a single property during setup and preserve all other values.
pub(crate) fn replace(
    blocks: &BlockRegistry,
    id: StateId,
    key: &str,
    value: &str,
) -> Result<StateId, Error> {
    let output = blocks.state(id).ok_or(Error::InvalidReport)?;
    if !output.properties().any(|(k, _)| k == key) {
        return Err(Error::InvalidProperties(output.name().to_owned()));
    }
    let props = output
        .properties()
        .map(|(k, v)| (k, if k == key { value } else { v }));
    blocks.state_id(output.name(), props)
}

/// Cumulative weights keep declaration order and consume one bounded draw.
#[derive(Debug)]
pub(crate) struct Weighted<T> {
    entries: Vec<(i32, T)>,
    total: i32,
}

impl<T> Weighted<T> {
    pub(crate) fn parse<E>(
        raw: &Value,
        field: fn(&'static str) -> E,
        mut parse: impl FnMut(&Value) -> Result<T, E>,
    ) -> Result<Self, E> {
        let list = raw
            .as_array()
            .filter(|v| (1..=32).contains(&v.len()))
            .ok_or_else(|| field("weighted list"))?;
        let mut total = 0_i32;
        let mut entries = Vec::with_capacity(list.len());
        for item in list {
            let weight = item["weight"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or_else(|| field("weight"))?;
            total = total
                .checked_add(weight)
                .ok_or_else(|| field("weight sum"))?;
            entries.push((total, parse(&item["data"])?));
        }
        Ok(Self { entries, total })
    }

    pub(crate) fn sample(
        &self,
        random: &mut WorldgenRandom<Xoroshiro>,
    ) -> Result<&T, InvalidBound> {
        let ticket = random.next_int_bound(self.total)?;
        // Every generated ticket is below the last inclusive sum.
        let index = self.entries.partition_point(|(limit, _)| *limit <= ticket);
        Ok(&self.entries[index].1)
    }
}

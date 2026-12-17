//! Compare freshly generated start identities and reference arrays with saves.

use super::{Result, field, read};
use crabgen_data::DataPack;
use crabgen_java_26_4::{
    placement::Placements,
    structures::{Structures, Tile},
    terrain::Terrain,
};
use crabgen_nbt::{Compound, Tag};
use std::path::Path;

pub(super) fn compare(data: &DataPack, terrain: &Terrain, folder: &Path) -> Result<Tile> {
    let low = match terrain.seed() {
        12345 => 1008,
        0 => -16,
        seed => return Err(format!("no pilot for seed {seed}").into()),
    };
    let placements = Placements::overworld(data)?;
    let provider = Structures::overworld(data, terrain, &placements)?;
    // Include all eight adjacent rings of saved starts, then let the provider
    // add the complete eight-chunk reference dependency border.
    let tile = provider.tile([low - 8; 2], [low + 39; 2])?;
    let mut links = 0;
    let mut owners = 0;
    let mut changed = std::collections::BTreeMap::new();
    let mut children = 0;
    for z in low - 8..low + 40 {
        for x in low - 8..low + 40 {
            let at = [x, z];
            let expected = read(folder, at)?;
            let expected = field(&expected, "structures")?;
            let actual = tile.tag(at)?;
            if (low..low + 32).contains(&x) && (low..low + 32).contains(&z) {
                links += check_references(&actual, expected, at)?;
            }
            let starts = field(&actual, "starts")?;
            let saved = field(expected, "starts")?;
            if !starts.keys().eq(saved.keys()) {
                return Err(format!("start identity mismatch at {at:?}").into());
            }
            for id in starts.keys() {
                let count = pieces(starts, id)?;
                if count != pieces(saved, id)? {
                    return Err(format!("piece count mismatch at {at:?} for {id}").into());
                }
                if starts[id] != saved[id] {
                    *changed.entry(id.clone()).or_insert(0_usize) += 1;
                }
                children += count;
                owners += 1;
            }
        }
    }
    println!(
        "Seed {} matched all 1,024 reference tables ({links} links), {owners} starts over 2,304 chunks and their child counts ({children} children)",
        terrain.seed()
    );
    println!("Starts with saved fields differing from initial layout {changed:?}");
    Ok(tile)
}

fn pieces(root: &Compound, id: &str) -> Result<usize> {
    Ok(root
        .get(id)
        .and_then(Tag::as_compound)
        .and_then(|s| s.get("Children"))
        .and_then(Tag::as_list)
        .ok_or("missing children")?
        .len())
}

fn check_references(actual: &Compound, expected: &Compound, at: [i32; 2]) -> Result<usize> {
    let mut links = 0;
    let refs = field(actual, "References")?;
    let saved = field(expected, "References")?;
    if refs != saved {
        return Err(format!("reference mismatch at {at:?}: {refs:?} vs {saved:?}").into());
    }
    for tag in refs.values() {
        let Tag::LongArray(items) = tag else {
            return Err("invalid reference array".into());
        };
        links += items.len();
    }
    Ok(links)
}

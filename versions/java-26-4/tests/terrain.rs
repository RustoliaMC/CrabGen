//! Full materialized state and postprocessing comparison using `TerrainVectors`.
use crabgen_data::{DataPack, blocks::StateId};
use crabgen_java_26_4::{heightmaps::VOLUME, terrain::Terrain};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader},
};

#[test]
#[ignore = "requires pinned data and TerrainVectors output"]
fn stock_terrain() {
    compare(false).unwrap();
}

#[test]
#[ignore = "requires pinned data and carved TerrainVectors output"]
fn stock_carved() {
    compare(true).unwrap();
}

fn compare(carved: bool) -> Result<(), Box<dyn std::error::Error>> {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").ok_or("missing input path")?)?;
    let reference = File::open(std::env::var_os("CRABGEN_TERRAIN").ok_or("missing input path")?)?;
    let mut rows = BufReader::new(reference).lines().peekable();
    let mut chunks = 0;
    let mut totals = BTreeMap::new();
    while let Some(row) = rows.peek() {
        let seed = seed_of(row)?;
        let terrain = Terrain::overworld(&data, seed)?;
        let mut worker = terrain.worker();
        let name = |id: StateId| {
            terrain
                .blocks()
                .state(id)
                .map_or("<unknown>", |state| state.name())
        };
        while let Some(row) = rows.peek() {
            let mut fields = row
                .as_ref()
                .map_err(ToString::to_string)?
                .split_whitespace();
            if fields.next().ok_or("missing seed")?.parse::<i64>()? != seed {
                break;
            }
            let cx = fields.next().ok_or("missing X")?.parse::<i32>()?;
            let cz = fields.next().ok_or("missing Z")?.parse::<i32>()?;
            let chunk = if carved {
                worker.generate_terrain([cx, cz])
            } else {
                worker.uncarved([cx, cz])
            }?;
            let mut count = 0;
            for (n, field) in fields.enumerate() {
                assert!(n < VOLUME);
                let expected = field.parse::<u32>()?;
                let (x, y, z) = (n / (16 * 384), n % 384, (n / 384) % 16);
                let i = y * 256 + z * 16 + x;
                let state = chunk.blocks[i];
                let actual = u32::from(state.get()) * 2 + u32::from(chunk.updates[i]);
                count += 1;
                if expected == actual {
                    continue;
                }
                let want = StateId::new(u16::try_from(expected >> 1)?);
                let entry = totals
                    .entry((name(want).to_string(), name(state).to_string()))
                    .or_insert(0);
                if *entry == 0 {
                    let at = [
                        cx * 16 + i32::try_from(x)?,
                        i32::try_from(y)? - 64,
                        cz * 16 + i32::try_from(z)?,
                    ];
                    let biome = terrain
                        .biomes()
                        .name(chunk.biomes[i])
                        .ok_or("missing biome")?;
                    eprintln!(
                        "{seed} {at:?} {biome} expected {}({expected}) got {}({actual})",
                        name(want),
                        name(state)
                    );
                }
                *entry += 1;
            }
            assert_eq!(count, VOLUME);
            chunks += 1;
            rows.next();
        }
    }
    assert!(chunks > 0);
    eprintln!(
        "{chunks} chunks, {} states and update flags",
        chunks * VOLUME
    );
    assert!(totals.is_empty(), "{totals:?}");
    Ok(())
}

fn seed_of(row: &std::io::Result<String>) -> Result<i64, Box<dyn std::error::Error>> {
    Ok(row
        .as_ref()
        .map_err(ToString::to_string)?
        .split_whitespace()
        .next()
        .ok_or("missing seed")?
        .parse()?)
}

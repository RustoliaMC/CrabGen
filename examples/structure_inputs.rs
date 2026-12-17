//! Test-only generation and recovery of structure terrain inputs for the stopped 26.4 pilots.
//! Saved references are independent checks when --fresh is selected.

#[path = "structure_inputs/extract.rs"]
mod extract;
#[path = "structure_inputs/fresh.rs"]
mod fresh;
#[path = "structure_inputs/measure.rs"]
mod measure;

use clap::Parser;
use crabgen::{
    profile::{JAVA_26_4, WorldSettings},
    save,
};
use crabgen_anvil::{ChunkPos, Region};
use crabgen_data::DataPack;
use crabgen_java_26_4::{beardifier::Beardifier, terrain::Terrain};
use crabgen_nbt::{Compound, Tag};
use measure::Metrics;
use std::{
    error::Error,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, Parser)]
struct Args {
    /// Pinned offline data with reports.
    data: PathBuf,
    /// A stopped frozen pilot world for seed 12345 or, with --fresh, seed 0.
    world: PathBuf,
    /// Optional binary reference from the stock 26.4 `StructureInputs` probe.
    #[arg(long)]
    density: Option<PathBuf>,
    /// Generate structure geometry from the seed and check all 1,024 tables.
    #[arg(long)]
    fresh: bool,
}

fn field<'a>(root: &'a Compound, key: &str) -> Result<&'a Compound> {
    root.get(key)
        .and_then(Tag::as_compound)
        .ok_or_else(|| format!("missing {key} compound").into())
}

fn integer(root: &Compound, key: &str) -> Result<i32> {
    root.get(key)
        .and_then(Tag::as_int)
        .ok_or_else(|| format!("missing {key} integer").into())
}

fn read(folder: &Path, [x, z]: [i32; 2]) -> Result<Compound> {
    let position = ChunkPos::new(x, z);
    let path = folder.join(position.region().file_name());
    let mut region = Region::open(path)?;
    let payload = region
        .read(position, crabgen_anvil::Limits::default())?
        .ok_or_else(|| format!("missing chunk ({x}, {z})"))?;
    let root = crabgen_nbt::decode(&payload, crabgen_nbt::Limits::default())?.root;
    JAVA_26_4.check_data_version(integer(&root, "DataVersion")?)?;
    if integer(&root, "xPos")? != x || integer(&root, "zPos")? != z {
        return Err("stored coordinates disagree with slot".into());
    }
    Ok(root)
}

fn neighbors() -> impl Iterator<Item = [i32; 2]> {
    (1004..=1043).flat_map(|x| {
        (1004..=1043)
            .filter(move |&z| x == 1004 || x == 1043 || z == 1004 || z == 1043)
            .map(move |z| [x, z])
    })
}

fn word(input: &mut impl Read) -> Result<[u8; 4]> {
    let mut bytes = [0; 4];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn verify_density(
    input: &mut impl Read,
    position: [i32; 2],
    sampler: &Beardifier,
) -> Result<usize> {
    let chunk = [
        i32::from_be_bytes(word(input)?),
        i32::from_be_bytes(word(input)?),
    ];
    if position != chunk {
        return Err(format!("expected density for {position:?}, got {chunk:?}").into());
    }
    let [x, z] = position.map(|c| c * 16);
    let mut checked = 0;
    for y in -64..320 {
        for dz in 0..16 {
            for dx in 0..16 {
                let at = [x + dx, y, z + dz];
                let expected = u32::from_be_bytes(word(input)?);
                let got = sampler.sample(at).to_bits();
                if got != expected {
                    return Err(format!(
                        "density at {at:?}: expected {expected:08x}, got {got:08x}"
                    )
                    .into());
                }
                checked += 1;
            }
        }
    }
    Ok(checked)
}

fn main() -> Result<()> {
    let args = Args::try_parse()?;
    let settings = save::inspect(&args.world)?.settings;
    let zero = args.fresh && args.density.is_none() && settings == WorldSettings::normal(0);
    if settings != WorldSettings::normal(12_345) && !zero {
        return Err("expected the seed 12345 pilot or seed 0 with --fresh and no --density".into());
    }
    let folder = args.world.join(save::OVERWORLD).join("region");
    let data = DataPack::open(args.data)?;
    let provider = Terrain::overworld(&data, settings.seed)?;
    let tile = args
        .fresh
        .then(|| fresh::compare(&data, &provider, &folder))
        .transpose()?;
    if zero {
        return Ok(());
    }
    check_perimeter(&data, &provider, &folder, tile.as_ref(), args.density)
}

fn check_perimeter(
    data: &DataPack,
    provider: &Terrain,
    folder: &Path,
    tile: Option<&crabgen_java_26_4::structures::Tile>,
    density: Option<PathBuf>,
) -> Result<()> {
    let mut worker = provider.worker();
    let mut no_starts = Metrics::default();
    let mut baseline = Metrics::default();
    let mut adjusted = Metrics::default();
    let mut ordered_changes = 0;
    let mut density = density.map(File::open).transpose()?.map(BufReader::new);
    let mut checked = 0;
    for position in neighbors() {
        let root = read(folder, position)?;
        if root.get("status").and_then(Tag::as_str) != Some("minecraft:terrain") {
            return Err(format!("expected terrain stage at {position:?}").into());
        }
        let selection = extract::select(data, folder, position, &root)?;
        let [starts, boxes, joints] = selection.counts();
        let empty = worker.generate_terrain(position)?;
        let before = measure::measure(&root, provider, &empty)?;
        if starts == 0 {
            if let Some(tile) = tile
                && !tile.density(position)?.is_empty()
            {
                return Err(format!("unexpected fresh structure influence at {position:?}").into());
            }
            no_starts.accumulate(&before);
            continue;
        }
        baseline.accumulate(&before);
        let inputs = match tile {
            Some(tile) => tile.density(position)?,
            None => selection.sampler(),
        };
        if let Some(input) = &mut density {
            checked += verify_density(input, position, &inputs)?;
        }
        let chunk = worker.with_structures(position, &inputs)?;
        let after = measure::measure(&root, provider, &chunk)?;
        if starts > 1 {
            let alternate = worker.with_structures(position, &selection.reversed())?;
            if alternate.blocks != chunk.blocks || alternate.updates != chunk.updates {
                ordered_changes += 1;
            }
        }
        println!(
            "{position:?} {starts} starts, {boxes} rigid, {joints} junctions, block differences {} -> {}, non-prefix lists {} -> {}",
            before.states, after.states, before.non_prefix, after.non_prefix
        );
        adjusted.accumulate(&after);
    }
    if let Some(mut input) = density {
        if !input.fill_buf()?.is_empty() {
            return Err("unexpected trailing density samples".into());
        }
        println!("Matched {checked} stock density samples bit for bit");
    }
    println!("No adjusted starts {no_starts:?}");
    println!("Referenced, no density adjustment {baseline:?}");
    println!("Referenced, with structure inputs {adjusted:?}");
    println!("Start reversal changed {ordered_changes} chunks");
    if adjusted.chunks != 19 || no_starts.chunks != 137 {
        return Err("unexpected structure references on the pilot terrain ring".into());
    }
    if adjusted.biomes + no_starts.biomes != 0 || adjusted.non_prefix + no_starts.non_prefix != 0 {
        return Err("biomes or ordered terrain requests differ from the pilot".into());
    }
    Ok(())
}

//! Replay the initial normal Overworld spawn scan from stopped vanilla chunks.

use clap::Parser;
use crabgen::{
    palette::{CELLS, Kind, Palette},
    profile::JAVA_26_4,
    save,
};
use crabgen_anvil::{ChunkPos, Region};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_java_26_4::{
    density::Router,
    heightmaps::VOLUME,
    spawn::{Origin, Rules},
};
use crabgen_nbt::Tag;
use std::{
    error::Error,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, Parser)]
struct Args {
    /// Verified 26.4 cache including reports.
    data: PathBuf,
    /// Stopped normal Overworld saves with automatically selected spawn positions.
    #[arg(required = true)]
    worlds: Vec<PathBuf>,
}

fn read(root: &Path, blocks: &BlockRegistry, [x, z]: [i32; 2]) -> Result<Vec<StateId>> {
    let position = ChunkPos::new(x, z);
    let path = root
        .join(save::OVERWORLD)
        .join("region")
        .join(position.region().file_name());
    let data = Region::open(&path)?
        .read(position, crabgen_anvil::Limits::default())?
        .ok_or_else(|| format!("missing spawn chunk at ({x},{z}) in {}", path.display()))?;
    let fields = crabgen_nbt::decode(&data, crabgen_nbt::Limits::default())?.root;
    if fields.get("DataVersion").and_then(Tag::as_int) != Some(JAVA_26_4.data_version())
        || fields.get("xPos").and_then(Tag::as_int) != Some(x)
        || fields.get("zPos").and_then(Tag::as_int) != Some(z)
        || fields.get("status").and_then(Tag::as_str) != Some("minecraft:full")
    {
        return Err(format!("invalid spawn chunk ({x},{z})").into());
    }
    let mut result = vec![StateId::new(0); VOLUME];
    let mut seen = [false; 24];
    for tag in fields
        .get("sections")
        .and_then(Tag::as_list)
        .ok_or("missing sections")?
    {
        let section = tag.as_compound().ok_or("invalid section")?;
        let y = section
            .get("Y")
            .and_then(Tag::as_byte)
            .ok_or("missing section Y")?;
        if matches!(y, -5 | 20) && !section.contains_key("block_states") {
            continue;
        }
        if !(-4..20).contains(&y) {
            return Err("unexpected material section".into());
        }
        let i = usize::try_from(y + 4)?;
        if std::mem::replace(&mut seen[i], true) {
            return Err("duplicate material section".into());
        }
        let palette = Palette::decode(
            section.get("block_states").ok_or("missing block states")?,
            Kind::BlockStates,
        )?;
        let entries = palette
            .entries()
            .iter()
            .map(|s| blocks.state_id(&s.id, &s.properties))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for (output, &index) in result[i * CELLS..(i + 1) * CELLS]
            .iter_mut()
            .zip(palette.indices())
        {
            *output = entries[usize::from(index)];
        }
    }
    if seen.contains(&false) {
        return Err("incomplete material sections".into());
    }
    Ok(result)
}

fn main() -> Result<()> {
    let args = Args::try_parse()?;
    let pack = DataPack::open(args.data)?;
    let blocks = BlockRegistry::load(&pack)?;
    let rules = Rules::load(&pack, &blocks)?;
    for root in args.worlds {
        let metadata = save::inspect(&root)?;
        let seed = metadata.settings.seed;
        let router = Router::overworld(&pack, seed)?;
        let origin = Origin::find(&pack, &router)?;
        let spawn = rules.search(origin, |p| read(&root, &blocks, p))?;
        let level = metadata
            .level
            .root
            .get("Data")
            .and_then(Tag::as_compound)
            .ok_or("missing level metadata")?;
        let saved = level
            .get("spawn")
            .and_then(Tag::as_compound)
            .ok_or("missing spawn")?;
        if saved.get("dimension").and_then(Tag::as_str) != Some("minecraft:overworld") {
            return Err("expected Overworld spawn".into());
        }
        let Some(Tag::IntArray(expected)) = saved.get("pos") else {
            return Err("missing spawn position".into());
        };
        println!(
            "{} seed {seed} origin {:?} chunk {:?} {spawn:?} saved {expected:?}",
            root.display(),
            origin.block(),
            origin.chunk()
        );
        if expected.as_slice() != spawn.block {
            return Err("spawn differs from saved value".into());
        }
    }
    Ok(())
}

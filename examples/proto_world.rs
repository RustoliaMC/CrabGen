//! Create a private, incomplete terrain checkpoint for the 26.4 stock probe.
//! No output path is accepted. This example never updates an existing save.

use clap::Parser;
use crabgen::{
    palette::State,
    profile::WorldSettings,
    save::{
        self, fresh, proto,
        terrain::{Heightmaps, Input},
    },
};
use crabgen_anvil::{ChunkPos, Compression, RegionWriter};
use crabgen_data::DataPack;
use crabgen_java_26_4::{
    biomes::BiomeId,
    heightmaps::{Kind, Rules},
    terrain::{Chunk, Terrain},
};
use crabgen_nbt::{Document, Limits, encode, encode_gzip};
use std::{
    error::Error,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, Parser)]
struct Args {
    /// Local 26.4 cache with reports.
    data: PathBuf,
}

fn new_world() -> Result<PathBuf> {
    let mut parent = Path::new(env!("CARGO_MANIFEST_DIR")).canonicalize()?;
    for name in ["test", "runs", "proto-dev"] {
        parent.push(name);
        match fs::create_dir(&parent) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
        let metadata = parent.symlink_metadata()?;
        if !metadata.is_dir() || metadata.is_symlink() || parent.canonicalize()? != parent {
            return Err(format!("expected an ordinary directory at {}", parent.display()).into());
        }
    }

    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let trial = parent.join(format!("run-{stamp}-{}", std::process::id()));
    fs::create_dir(&trial)?;
    let world = trial.join("world");
    fs::create_dir(&world)?;
    Ok(world)
}

fn record(
    settings: WorldSettings,
    source: &Terrain,
    rules: &Rules,
    chunk: &Chunk,
    quarts: &[[BiomeId; 64]],
) -> Result<Document> {
    let computed = rules.compute(&chunk.blocks)?;
    let maps = Heightmaps {
        world_surface: computed.get(Kind::WorldSurface).packed(),
        ocean_floor: computed.get(Kind::OceanFloor).packed(),
        motion_blocking: computed.get(Kind::MotionBlocking).packed(),
        motion_blocking_no_leaves: computed.get(Kind::MotionBlockingNoLeaves).packed(),
    };
    let input = Input {
        position: chunk.position,
        blocks: &chunk.blocks,
        biomes: &chunk.biomes,
        updates: &chunk.updates,
        heightmaps: &maps,
    };
    Ok(proto::terrain(
        settings,
        input,
        quarts,
        |id| {
            let entry = source.blocks().state(id)?;
            Some(State {
                id: entry.name().to_owned(),
                properties: entry
                    .palette_properties()
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect(),
            })
        },
        |id| source.biomes().name(id),
    )?)
}

fn main() -> Result<()> {
    let args = Args::try_parse()?;
    let settings = WorldSettings {
        structures: false,
        ..WorldSettings::normal(12_345)
    };
    let data = DataPack::open(args.data)?;
    let source = Terrain::overworld(&data, settings.seed)?;
    let rules = Rules::load(&data, source.blocks())?;
    let mut biomes = source.biomes().sampler();
    let mut worker = source.worker();
    // The unadorned surface at the center of chunk (1004, 1020) is Y=70.
    let metadata = fresh::metadata(settings, "CrabGen terrain probe", [16_072, 70, 16_328])?;
    let world = new_world()?;
    let folder = world.join(save::OVERWORLD).join("region");
    fs::create_dir_all(&folder)?;
    let file = ChunkPos::new(1004, 1020).region().file_name();
    let mut writer = RegionWriter::create(folder.join(file))?;
    for x in 1003..=1005 {
        for z in 1019..=1021 {
            let chunk = worker.generate_terrain([x, z])?;
            let quarts = (-4..20)
                .map(|y| biomes.noise_section([x, y, z]))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let doc = record(settings, &source, &rules, &chunk, &quarts)?;
            let bytes = encode(&doc, Limits::default())?;
            writer.write(ChunkPos::new(x, z), 0, Compression::Zlib, &bytes)?;
        }
    }
    writer.finish()?;
    fs::create_dir_all(world.join("data/minecraft"))?;
    for (name, doc) in [
        (save::GENERATION, metadata.generation),
        (save::LEVEL, metadata.level),
    ] {
        let mut file = File::create_new(world.join(name))?;
        file.write_all(&encode_gzip(&doc, Limits::default())?)?;
        file.sync_all()?;
    }
    if save::inspect(&world)?.settings != settings {
        return Err("checkpoint settings changed".into());
    }
    println!("Created 9 partial terrain records in {}", world.display());
    Ok(())
}

//! Metadata anchors and bounded coverage inspection of a stopped 26.4 world.
use super::{Anchor, Cancellation, Dimension, Error, Existing, Selection, WorldSettings};
use crate::{
    profile::JAVA_26_4,
    save::{
        self, Metadata, RecordError, SaveError, Store,
        fresh::{BORDERS, WorldBorder},
    },
};
use crabgen_anvil::{ChunkPos, Limits, Region, RegionPos};
use crabgen_nbt::Tag;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(in crate::action) fn resolve(
    root: &Path,
    dimension: Dimension,
    anchor: Anchor,
) -> Result<(Selection, WorldSettings), Error> {
    let metadata = save::inspect(root)?;
    save::check_dimension(&metadata, dimension)?;
    let area = match anchor {
        Anchor::Area(area) => area,
        Anchor::Spawn { shape, size } => {
            Selection::spawn(shape, spawn(&metadata, dimension)?, size)?
        }
        Anchor::Border(shape) => {
            let border = border(root, dimension)?;
            Selection::border(shape, border.center(), border.size())?
        }
    };
    Ok((area, metadata.settings))
}

fn spawn(metadata: &Metadata, dimension: Dimension) -> Result<[i32; 3], SaveError> {
    let data = metadata
        .level
        .root
        .get("Data")
        .and_then(Tag::as_compound)
        .and_then(|data| data.get("spawn"))
        .and_then(Tag::as_compound)
        .ok_or(SaveError::Field("Data.spawn"))?;
    let expected = match dimension {
        Dimension::Overworld => "minecraft:overworld",
        Dimension::Nether => "minecraft:the_nether",
        Dimension::End => "minecraft:the_end",
    };
    if data.get("dimension").and_then(Tag::as_str) != Some(expected) {
        return Err(SaveError::Field(
            "Data.spawn.dimension (must match selected dimension)",
        ));
    }
    let Some(Tag::IntArray(pos)) = data.get("pos") else {
        return Err(SaveError::Field("Data.spawn.pos"));
    };
    pos.as_slice()
        .try_into()
        .map_err(|_| SaveError::Field("Data.spawn.pos"))
}

fn border(root: &Path, dimension: Dimension) -> Result<WorldBorder, SaveError> {
    let path = root.join(match dimension {
        Dimension::Overworld => BORDERS[0],
        Dimension::Nether => BORDERS[1],
        Dimension::End => BORDERS[2],
    });
    let doc = match save::read_metadata(&path) {
        Err(SaveError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
            return Ok(WorldBorder::default());
        }
        other => other?,
    };
    let version = doc
        .root
        .get("DataVersion")
        .and_then(Tag::as_int)
        .ok_or(SaveError::Field("world_border.DataVersion"))?;
    JAVA_26_4.check_data_version(version)?;
    let data = doc
        .root
        .get("data")
        .and_then(Tag::as_compound)
        .ok_or(SaveError::Field("world_border.data"))?;
    if data.get("lerp_time").and_then(Tag::as_long) != Some(0) {
        return Err(SaveError::Field(
            "world_border.lerp_time (stationary borders only)",
        ));
    }
    let value = |field: &'static str| match data.get(field) {
        Some(Tag::Double(n)) => Ok(*n),
        _ => Err(SaveError::Field(field)),
    };
    WorldBorder::new([value("center_x")?, value("center_z")?], value("size")?)
        .map_err(|_| SaveError::Field("world_border"))
}

pub(super) fn coverage(
    path: PathBuf,
    dimension: Dimension,
    area: &Selection,
    total: u64,
    stop: &Cancellation,
) -> Result<Existing, Error> {
    let folder = path
        .join(dimension.directory())
        .join(Store::Terrain.directory());
    let mut result = Existing {
        path,
        full: 0,
        partial: 0,
        missing: total,
    };
    let io_error = |source| SaveError::Io {
        path: folder.clone(),
        source,
    };
    // Visit existing files rather than probing every empty region in a
    // world-sized selection. No directory entries are retained.
    let files = match fs::read_dir(&folder) {
        Ok(files) => files,
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(result),
        Err(source) => return Err(io_error(source).into()),
    };
    for file in files {
        if stop.cancelled() {
            return Err(Error::Cancelled);
        }
        let path = file.map_err(&io_error)?.path();
        let Ok(position) = RegionPos::parse(&path) else {
            continue;
        };
        let rows = area.rows(position);
        if rows == [0; 32] {
            continue;
        }
        let mut region = Region::open(&path).map_err(SaveError::Region)?;
        for (z, mut row) in (position.z() * 32..).zip(rows) {
            while row != 0 {
                if stop.cancelled() {
                    return Err(Error::Cancelled);
                }
                let x = position.x() * 32 + row.trailing_zeros().cast_signed();
                row &= row - 1;
                let pos = ChunkPos::new(x, z);
                let Some(bytes) = region
                    .read(pos, Limits::default())
                    .map_err(SaveError::Region)?
                else {
                    continue;
                };
                match save::decode_record(&bytes, pos, Store::Terrain, dimension) {
                    Ok(_) => result.full += 1,
                    Err(RecordError::Incomplete(status)) if partial(&status) => result.partial += 1,
                    Err(source) => return Err(SaveError::Record { path, pos, source }.into()),
                }
                result.missing -= 1;
            }
        }
    }
    Ok(result)
}

// Earlier values from the 26.4 minecraft:chunk_status registry. Unknown
// stages fail the plan rather than being reported as safely reusable.
fn partial(status: &str) -> bool {
    matches!(
        status,
        "minecraft:empty"
            | "minecraft:structure_starts"
            | "minecraft:structure_references"
            | "minecraft:biomes"
            | "minecraft:noise_biomes"
            | "minecraft:terrain"
            | "minecraft:features"
            | "minecraft:initialize_light"
            | "minecraft:light"
            | "minecraft:spawn"
    )
}

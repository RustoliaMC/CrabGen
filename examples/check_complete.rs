//! Rebuild full terrain records from a stopped 26.4 save. This
//! read-only check exercises the NBT codec and counts any palette drift.

use clap::Parser;
use crabgen::{
    ChunkPlan,
    palette::{CELLS, Kind, Palette, State},
    profile::{Dimension, JAVA_26_4, Preset, WorldSettings},
    save::{
        self, Store,
        complete::{self, BlockEntity, Packing, Tick},
        terrain,
    },
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_java_26_4::{heightmaps::Rules, light};
use crabgen_nbt::{Compound, Document, Limits, Tag};
use std::{collections::BTreeMap, error::Error, path::PathBuf};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, Parser)]
struct Args {
    /// Pinned 26.4 cache with registry reports.
    data: PathBuf,
    /// Stopped 26.4 world.
    world: PathBuf,
    /// Use dimension-local coordinates.
    #[arg(long, default_value_t = Dimension::default())]
    dimension: Dimension,
    /// Expected Overworld generator.
    #[arg(long, default_value_t = Preset::default())]
    preset: Preset,
    /// Expected signed world seed.
    #[arg(long, allow_negative_numbers = true, default_value_t = 12345)]
    seed: i64,
    /// Recompute interior lighting from saved blocks. At most 1024 chunks.
    #[arg(long)]
    relight: bool,
    /// Side in blocks.
    #[arg(long, default_value_t = 512)]
    side: u32,
    /// Absolute center block X and Z.
    #[arg(long,num_args=2,allow_negative_numbers=true,default_values_t=[16_384,16_384])]
    center: Vec<i32>,
}

struct Registry {
    blocks: BlockRegistry,
    biomes: Vec<String>,
    dimension: Dimension,
    heights: Rules,
}

#[derive(Default)]
struct Stats {
    sky: usize,
    block: usize,
    boundaries: usize,
    block_ticks: usize,
    fluid_ticks: usize,
    loaded: usize,
    pending: usize,
    marks: usize,
    starts: usize,
    references: usize,
    reordered_blocks: usize,
    reordered_biomes: usize,
    exact: usize,
}

struct Volume {
    blocks: Vec<StateId>,
    biomes: Vec<usize>,
    light: Vec<light::Section>,
}

fn list<'a>(fields: &'a Compound, key: &str) -> Result<&'a [Tag]> {
    fields
        .get(key)
        .and_then(Tag::as_list)
        .ok_or_else(|| format!("missing list {key}").into())
}

fn layer(tag: Option<&Tag>) -> Result<Option<light::Layer>> {
    match tag {
        None => Ok(None),
        Some(Tag::ByteArray(bytes)) => Ok(Some(
            bytes
                .clone()
                .into_boxed_slice()
                .try_into()
                .map_err(|_| "invalid light length")?,
        )),
        _ => Err("invalid light type".into()),
    }
}

fn volume(root: &Compound, registry: &Registry, stats: &mut Stats) -> Result<Volume> {
    let range = JAVA_26_4.sections(registry.dimension);
    let mut cells = Volume {
        blocks: Vec::with_capacity(range.len() * CELLS),
        biomes: Vec::with_capacity(range.len() * CELLS),
        light: vec![light::Section::default(); range.len() + 2],
    };
    // visit_dimension has already verified unique sections, Y range and palettes.
    for row in list(root, "sections")? {
        let fields = row.as_compound().ok_or("invalid section")?;
        let y = fields
            .get("Y")
            .and_then(Tag::as_byte)
            .ok_or("missing section Y")?;
        let data = &mut cells.light[usize::try_from(y - range.start + 1)?];
        data.sky = layer(fields.get("SkyLight"))?;
        data.block = layer(fields.get("BlockLight"))?;
        stats.sky += usize::from(data.sky.is_some());
        stats.block += usize::from(data.block.is_some());
        if !range.contains(&y) {
            stats.boundaries += 1;
            continue;
        }
        if cells.blocks.len() != usize::try_from(y - range.start)? * CELLS {
            return Err("sections out of save order".into());
        }
        let blocks = Palette::decode(&fields["block_states"], Kind::BlockStates)?;
        let biomes = Palette::decode(&fields["biomes"], Kind::Biomes)?;
        let ids = blocks
            .entries()
            .iter()
            .map(|item| registry.blocks.state_id(&item.id, &item.properties))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let names = biomes
            .entries()
            .iter()
            .map(|item| {
                registry
                    .biomes
                    .binary_search(&item.id)
                    .map_err(|_| "unknown biome")
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        cells
            .blocks
            .extend(blocks.indices().iter().map(|&i| ids[usize::from(i)]));
        cells
            .biomes
            .extend(biomes.indices().iter().map(|&i| names[usize::from(i)]));
    }
    Ok(cells)
}

fn ticks<'a>(root: &'a Compound, key: &str) -> Result<Vec<Tick<'a>>> {
    list(root, key)?
        .iter()
        .map(|row| {
            let fields = row.as_compound().ok_or("invalid tick")?;
            let integer = |k| {
                fields
                    .get(k)
                    .and_then(Tag::as_int)
                    .ok_or("invalid tick integer")
            };
            Ok(Tick {
                id: fields
                    .get("i")
                    .and_then(Tag::as_str)
                    .ok_or("missing tick type")?,
                at: [integer("x")?, integer("y")?, integer("z")?],
                priority: integer("p")?,
                delay: integer("t")?,
            })
        })
        .collect()
}

fn entities(root: &Compound, stats: &mut Stats) -> Result<Vec<BlockEntity>> {
    list(root, "block_entities")?
        .iter()
        .map(|row| {
            let mut fields = row.as_compound().ok_or("invalid block entity")?.clone();
            let packing = match fields.remove("keepPacked") {
                Some(Tag::Byte(0)) => {
                    stats.loaded += 1;
                    Packing::Loaded
                }
                Some(Tag::Byte(1)) => {
                    stats.pending += 1;
                    Packing::Pending
                }
                _ => return Err("invalid keepPacked".into()),
            };
            Ok(BlockEntity { fields, packing })
        })
        .collect()
}

fn marks(root: &Compound, dimension: Dimension) -> Result<Vec<terrain::Update>> {
    let mut out = Vec::new();
    let sections = list(root, "PostProcessing")?;
    let range = JAVA_26_4.sections(dimension);
    if sections.len() != range.len() {
        return Err("invalid mark section count".into());
    }
    for (index, row) in sections.iter().enumerate() {
        let base = (i16::try_from(index)? + i16::from(range.start)) * 16;
        for tag in row.as_list().ok_or("invalid marks")? {
            let Tag::Short(value) = tag else {
                return Err("invalid mark".into());
            };
            out.push(terrain::Update {
                x: u8::try_from(value & 15)?,
                y: base + ((value >> 4) & 15),
                z: u8::try_from(value >> 8)?,
            });
        }
    }
    Ok(out)
}

fn rebuild(
    root: &Compound,
    position: [i32; 2],
    registry: &Registry,
    stats: &mut Stats,
    cells: &Volume,
) -> Result<Document> {
    let heights = match registry.dimension {
        Dimension::Overworld => registry.heights.compute(&cells.blocks)?,
        Dimension::Nether | Dimension::End => registry.heights.compute_256(&cells.blocks)?,
    };
    let maps = complete::packed_heightmaps(&heights);
    let updates = marks(root, registry.dimension)?;
    let block_ticks = ticks(root, "block_ticks")?;
    let fluid_ticks = ticks(root, "fluid_ticks")?;
    let structures = root
        .get("structures")
        .and_then(Tag::as_compound)
        .ok_or("missing structures")?;
    let parts = |k| {
        structures
            .get(k)
            .and_then(Tag::as_compound)
            .ok_or("invalid structures")
    };
    stats.starts += parts("starts")?.len();
    for tag in parts("References")?.values() {
        let Tag::LongArray(refs) = tag else {
            return Err("bad reference array".into());
        };
        stats.references += refs.len();
    }
    stats.marks += updates.len();
    stats.block_ticks += block_ticks.len();
    stats.fluid_ticks += fluid_ticks.len();
    let time = |k| root.get(k).and_then(Tag::as_long).ok_or("invalid clock");
    let input = complete::Input {
        terrain: terrain::Input {
            position,
            blocks: &cells.blocks,
            biomes: &cells.biomes,
            heightmaps: &maps,
            updates: &updates,
        },
        light: &cells.light,
        structures: structures.clone(),
        block_ticks: &block_ticks,
        fluid_ticks: &fluid_ticks,
        block_entities: entities(root, stats)?,
        last_update: time("LastUpdate")?,
        inhabited_time: time("InhabitedTime")?,
    };
    let document = complete::encode_dimension(
        registry.dimension,
        input,
        |id| {
            let block = registry.blocks.state(id)?;
            Some(State {
                id: block.name().to_owned(),
                properties: block
                    .palette_properties()
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect(),
            })
        },
        |id| registry.biomes.get(id).map(String::as_str),
    )?;
    let bytes = crabgen_nbt::encode(&document, Limits::default())?;
    Ok(crabgen_nbt::decode(&bytes, Limits::default())?)
}

// Distinguish palette representation differences from changed block or
// biome values. All other fields must agree exactly, including list order.
fn compare(expected: &Document, actual: &Document, stats: &mut Stats) -> Result<()> {
    if expected == actual {
        stats.exact += 1;
        return Ok(());
    }
    if expected.name != actual.name || expected.root.keys().ne(actual.root.keys()) {
        return Err("root name or fields differ".into());
    }
    for (key, value) in &expected.root {
        if key != "sections" && *value != actual.root[key] {
            return Err(format!("different field {key}").into());
        }
    }
    let wanted = list(&expected.root, "sections")?;
    let saved = list(&actual.root, "sections")?;
    if wanted.len() != saved.len() {
        return Err("section count differs".into());
    }
    for (i, (a, b)) in wanted.iter().zip(saved).enumerate() {
        if a == b {
            continue;
        }
        let a = a.as_compound().ok_or("invalid saved section")?;
        let b = b.as_compound().ok_or("invalid rebuilt section")?;
        if a.keys().ne(b.keys()) {
            return Err(format!("section {i} fields differ").into());
        }
        for (key, entry) in a {
            if *entry == b[key] {
                continue;
            }
            let kind = match key.as_str() {
                "block_states" => {
                    stats.reordered_blocks += 1;
                    Kind::BlockStates
                }
                "biomes" => {
                    stats.reordered_biomes += 1;
                    Kind::Biomes
                }
                _ => return Err(format!("section {i} {key} differs").into()),
            };
            if Palette::decode(entry, kind)?
                .states()
                .ne(Palette::decode(&b[key], kind)?.states())
            {
                return Err(format!("section {i} {key} values differ").into());
            }
        }
    }
    Ok(())
}

struct Saved {
    blocks: Vec<StateId>,
    light: Vec<light::Section>,
}

fn relight(data: &DataPack, registry: &Registry, saved: &BTreeMap<[i32; 2], Saved>) -> Result<()> {
    let rules = light::Rules::load(data, &registry.blocks)?;
    let mut worker = rules.worker();
    let mut checked = 0;
    let mut mismatch = [0; 2];
    for (&[x, z], target) in saved {
        let mut neighborhood = Vec::with_capacity(9);
        for nz in z - 1..=z + 1 {
            for nx in x - 1..=x + 1 {
                if let Some(cells) = saved.get(&[nx, nz]) {
                    neighborhood.push(cells.blocks.as_slice());
                }
            }
        }
        let Ok(chunks) = neighborhood.try_into() else {
            continue;
        };
        let actual = match registry.dimension {
            Dimension::Overworld => worker.compute(chunks)?.to_vec(),
            Dimension::Nether => worker.nether(chunks)?.to_vec(),
            Dimension::End => worker.end(chunks)?.to_vec(),
        };
        checked += 1;
        for (computed, original) in actual.iter().zip(&target.light) {
            mismatch[0] += usize::from(computed.block != original.block);
            mismatch[1] += usize::from(computed.sky != original.sky);
        }
    }
    if checked == 0 {
        return Err("relighting needs at least a 3 by 3 selection".into());
    }
    println!(
        "{checked} relit, {} block and {} sky arrays differ",
        mismatch[0], mismatch[1]
    );
    Ok(())
}

fn registry(data: &DataPack, dimension: Dimension) -> Result<Registry> {
    let blocks = BlockRegistry::load(data)?;
    let mut biomes: Vec<_> = data
        .paths()
        .filter_map(|path| {
            let id = path
                .strip_prefix("data/minecraft/worldgen/biome/")?
                .strip_suffix(".json")?;
            Some(format!("minecraft:{id}"))
        })
        .collect();
    biomes.sort_unstable();
    Ok(Registry {
        heights: Rules::load(data, &blocks)?,
        blocks,
        biomes,
        dimension,
    })
}

fn main() -> Result<()> {
    let args = Args::try_parse()?;
    let [x, z] = *args.center.as_slice() else {
        return Err("expected center X and Z".into());
    };
    let plan = ChunkPlan::square(args.side, x, z)?;
    let data = DataPack::open(args.data)?;
    let registry = registry(&data, args.dimension)?;
    if args.relight && plan.chunk_count() > 1024 {
        return Err("too many chunks for relighting".into());
    }
    let mut saved = BTreeMap::new();
    let mut stats = Stats::default();
    let coverage = save::visit_dimension(
        &args.world,
        WorldSettings {
            preset: args.preset,
            ..WorldSettings::normal(args.seed)
        },
        args.dimension,
        &plan,
        |record| -> Result<()> {
            if record.store == Store::Terrain {
                let position = [record.entry.pos.x, record.entry.pos.z];
                let cells = volume(&record.document.root, &registry, &mut stats)?;
                rebuild(
                    &record.document.root,
                    position,
                    &registry,
                    &mut stats,
                    &cells,
                )
                .and_then(|rebuilt| compare(&record.document, &rebuilt, &mut stats))
                .map_err(|e| format!("chunk {position:?}: {e}"))?;
                if args.relight {
                    saved.insert(
                        position,
                        Saved {
                            blocks: cells.blocks,
                            light: cells.light,
                        },
                    );
                }
            }
            Ok(())
        },
    )?;
    if args.relight {
        relight(&data, &registry, &saved)?;
    }
    println!(
        "{} matched, {} exact NBT, {} block and {} biome palette encodings differed",
        coverage.terrain, stats.exact, stats.reordered_blocks, stats.reordered_biomes
    );
    println!(
        "{} sky and {} block light arrays, {} boundary sections, {} marks",
        stats.sky, stats.block, stats.boundaries, stats.marks
    );
    println!(
        "{} block and {} fluid ticks, {} loaded and {} pending block entities, {} starts and {} references",
        stats.block_ticks,
        stats.fluid_ticks,
        stats.loaded,
        stats.pending,
        stats.starts,
        stats.references
    );
    Ok(())
}

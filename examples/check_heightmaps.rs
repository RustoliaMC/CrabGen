//! Recompute all four heightmaps from a stopped 26.4 normal Overworld.
//! Requires a local cache with reports. The saved states are the input.

use clap::Parser;
use crabgen::{
    ChunkPlan,
    palette::{CELLS, Kind as PaletteKind, Palette},
    profile::{JAVA_26_4, WorldSettings},
    save::{self, Store},
};
use crabgen_anvil::ChunkPos;
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_java_26_4::heightmaps::{Heightmap, Heightmaps, Kind, Rules, VOLUME};
use crabgen_nbt::{Compound, Tag};
use std::{error::Error, path::PathBuf};

#[derive(Debug, Parser)]
struct Args {
    /// Cache prepared with reports.
    data: PathBuf,
    /// Stopped reference world.
    world: PathBuf,
    #[arg(long, default_value_t = 12345, allow_negative_numbers = true)]
    seed: i64,
    #[arg(long, default_value_t = 512)]
    side: u32,
    #[arg(long, default_value_t = 16384, allow_negative_numbers = true)]
    x: i32,
    #[arg(long, default_value_t = 16384, allow_negative_numbers = true)]
    z: i32,
}

// visit_records has already validated complete, distinct Overworld sections.
fn resolve(
    registry: &BlockRegistry,
    root: &Compound,
    output: &mut [StateId],
) -> Result<(), Box<dyn Error>> {
    let sections = root
        .get("sections")
        .and_then(Tag::as_list)
        .ok_or("missing sections")?;
    let range = JAVA_26_4.overworld_sections();
    for section in sections {
        let fields = section.as_compound().ok_or("invalid section")?;
        let y = fields.get("Y").and_then(Tag::as_byte).ok_or("missing Y")?;
        if !range.contains(&y) {
            continue;
        }
        let start = usize::try_from(y - range.start)? * CELLS;
        let data = fields.get("block_states").ok_or("missing block_states")?;
        let palette = Palette::decode(data, PaletteKind::BlockStates)?;
        let ids = palette
            .entries()
            .iter()
            .map(|state| registry.state_id(&state.id, &state.properties))
            .collect::<Result<Vec<_>, _>>()?;
        for (slot, &index) in output[start..start + CELLS]
            .iter_mut()
            .zip(palette.indices())
        {
            *slot = ids[usize::from(index)];
        }
    }
    Ok(())
}

#[derive(Debug, Default)]
struct Counts {
    arrays: u64,
    differing_arrays: u64,
    differing_heights: u64,
}

impl Counts {
    fn compare(
        &mut self,
        pos: ChunkPos,
        root: &Compound,
        computed: &Heightmaps,
    ) -> Result<(), Box<dyn Error>> {
        let maps = root
            .get("Heightmaps")
            .and_then(Tag::as_compound)
            .ok_or("missing Heightmaps")?;
        if maps.len() != Kind::ALL.len() {
            return Err(format!("unexpected heightmap count at {pos:?}").into());
        }
        for kind in Kind::ALL {
            let Some(Tag::LongArray(words)) = maps.get(kind.key()) else {
                return Err(format!("missing or invalid {} at {pos:?}", kind.key()).into());
            };
            let actual = computed.get(kind);
            self.arrays += 1;
            if actual.packed().as_slice() == words {
                continue;
            }
            self.differing_arrays += 1;
            let saved = Heightmap::decode(words)?;
            for z in 0..16 {
                for x in 0..16 {
                    let got = actual.first_available(x, z);
                    let expected = saved.first_available(x, z);
                    if expected != got {
                        self.differing_heights += 1;
                        if self.differing_heights <= 10 {
                            eprintln!(
                                "{} chunk {pos:?} local ({x}, {z}) saved {expected:?}, computed {got:?}",
                                kind.key()
                            );
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::try_parse()?;
    let chunks = ChunkPlan::square(args.side, args.x, args.z)?;
    let pack = DataPack::open(&args.data)?;
    let registry = BlockRegistry::load(&pack)?;
    let rules = Rules::load(&pack, &registry)?;
    let mut states = vec![StateId::new(0); VOLUME];
    let mut counts = Counts::default();
    let coverage = save::visit_records(
        &args.world,
        WorldSettings::normal(args.seed),
        &chunks,
        |record| -> Result<(), Box<dyn Error>> {
            if record.store == Store::Terrain {
                let root = &record.document.root;
                resolve(&registry, root, &mut states)?;
                let computed = rules.compute(&states)?;
                counts.compare(record.entry.pos, root, &computed)?;
            }
            Ok(())
        },
    )?;
    println!(
        "{} chunks, {} packed arrays, {} heights, {} differing arrays, {} differing heights",
        coverage.terrain,
        counts.arrays,
        counts.arrays * 256,
        counts.differing_arrays,
        counts.differing_heights
    );
    if counts.arrays != chunks.chunk_count() * 4 || counts.differing_arrays > 0 {
        return Err("Heightmap comparison failed".into());
    }
    Ok(())
}

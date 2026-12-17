//! Recompute the lighting of the stopped 26.4 pilot from its saved states.
//! The reader keeps three rows, including one full chunk outside each edge.

use clap::Parser;
use crabgen::{
    palette::{CELLS, Kind, Palette},
    profile::{Dimension, JAVA_26_4, WorldSettings},
    save,
};
use crabgen_anvil::{ChunkPos, Region};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_java_26_4::light::{Layer, Rules, Section};
use crabgen_nbt::Tag;
use std::{
    error::Error,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, Parser)]
struct Args {
    /// Pinned 26.4 cache including block reports.
    data: PathBuf,
    /// Stopped pilot world with a full one-chunk halo.
    world: PathBuf,
    /// Require agreement with a clean stock relight and report saved differences separately.
    #[arg(long)]
    fresh: Option<PathBuf>,
    /// Check the 6×6 End origin interior instead of the 32×32 Overworld pilot.
    #[arg(long)]
    end: bool,
}

struct Saved {
    states: Vec<StateId>,
    sections: Vec<Section>,
}

fn read(
    folder: &Path,
    blocks: &BlockRegistry,
    dimension: Dimension,
    x: i32,
    z: i32,
) -> Result<Saved> {
    let range = JAVA_26_4.sections(dimension);
    let first = range.start - 1;
    let pos = ChunkPos::new(x, z);
    let mut region = Region::open(folder.join(pos.region().file_name()))?;
    let data = region
        .read(pos, crabgen_anvil::Limits::default())?
        .ok_or("missing slot")?;
    let root = crabgen_nbt::decode(&data, crabgen_nbt::Limits::default())?.root;
    if root.get("xPos").and_then(Tag::as_int) != Some(x)
        || root.get("zPos").and_then(Tag::as_int) != Some(z)
        || root.get("DataVersion").and_then(Tag::as_int) != Some(JAVA_26_4.data_version())
        || root.get("status").and_then(Tag::as_str) != Some("minecraft:full")
        || root.get("isLightOn").and_then(Tag::as_byte) != Some(1)
    {
        return Err(format!("expected a fully lit 26.4 slot at {x},{z}").into());
    }
    let mut saved = Saved {
        states: vec![StateId::new(0); range.len() * CELLS],
        sections: vec![Section::default(); range.len() + 2],
    };
    let mut seen = vec![false; saved.sections.len()];
    for tag in root
        .get("sections")
        .and_then(Tag::as_list)
        .ok_or("sections")?
    {
        let section = tag.as_compound().ok_or("invalid section")?;
        let y = section.get("Y").and_then(Tag::as_byte).ok_or("section Y")?;
        if !(first..=range.end).contains(&y) {
            return Err("invalid light section".into());
        }
        let index = usize::try_from(y - first)?;
        if std::mem::replace(&mut seen[index], true) {
            return Err("repeated section".into());
        }
        let layer = |name| -> Result<Option<Layer>> {
            match section.get(name) {
                None => Ok(None),
                Some(Tag::ByteArray(bytes)) => Ok(Some(Box::new(bytes.as_slice().try_into()?))),
                _ => Err("invalid light array".into()),
            }
        };
        saved.sections[index] = Section {
            sky: layer("SkyLight")?,
            block: layer("BlockLight")?,
        };
        if range.contains(&y) {
            let states = Palette::decode(
                section.get("block_states").ok_or("missing block palette")?,
                Kind::BlockStates,
            )?;
            let entries = states
                .entries()
                .iter()
                .map(|block| blocks.state_id(&block.id, &block.properties))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let start = (index - 1) * CELLS;
            for (output, &id) in saved.states[start..start + CELLS]
                .iter_mut()
                .zip(states.indices())
            {
                *output = entries[usize::from(id)];
            }
        }
    }
    if seen[1..=range.len()].contains(&false) {
        return Err("incomplete chunk".into());
    }
    Ok(saved)
}

#[derive(Debug, Default)]
struct Counts {
    present: usize,
    presence_changes: usize,
    array_changes: usize,
    nibble_changes: usize,
}

impl Counts {
    fn check(&mut self, got: Option<&Layer>, saved: Option<&Layer>) {
        self.present += usize::from(saved.is_some());
        if got == saved {
            return;
        }
        let (Some(a), Some(b)) = (got, saved) else {
            self.presence_changes += 1;
            return;
        };
        self.array_changes += 1;
        for (&x, &y) in a.iter().zip(b.iter()) {
            self.nibble_changes += usize::from(x >> 4 != y >> 4) + usize::from(x & 15 != y & 15);
        }
    }
}

fn layer(input: &mut impl Read) -> Result<Option<Layer>> {
    let mut flag = [0];
    input.read_exact(&mut flag)?;
    match flag {
        [0] => Ok(None),
        [1] => {
            let mut bytes = Box::new([0; 2048]);
            input.read_exact(bytes.as_mut_slice())?;
            Ok(Some(bytes))
        }
        _ => Err("invalid stock light presence flag".into()),
    }
}

fn check_stock(
    input: &mut impl Read,
    actual: &[Section],
    sky: &mut Counts,
    block: &mut Counts,
) -> Result<bool> {
    let mut differs = false;
    for section in actual {
        let target = Section {
            sky: layer(input)?,
            block: layer(input)?,
        };
        differs |= *section != target;
        sky.check(section.sky.as_ref(), target.sky.as_ref());
        block.check(section.block.as_ref(), target.block.as_ref());
    }
    Ok(differs)
}

fn report_saved(
    [x, z]: [i32; 2],
    first: i8,
    saved: &Saved,
    actual: &[Section],
    blocks: &BlockRegistry,
) -> Result<()> {
    for (index, (computed, original)) in actual.iter().zip(&saved.sections).enumerate() {
        let y = first + i8::try_from(index)?;
        for (name, got, stored) in [
            ("sky", &computed.sky, &original.sky),
            ("block", &computed.block, &original.block),
        ] {
            if got == stored {
                continue;
            }
            let (Some(got), Some(stored)) = (got, stored) else {
                println!("Chunk {x},{z} section {y} differs in {name} light presence");
                continue;
            };
            let value = |bytes: &Layer, i: usize| (bytes[i / 2] >> ((i % 2) * 4)) & 15;
            let Some(i) = (0..CELLS).find(|&i| value(got, i) != value(stored, i)) else {
                continue;
            };
            let offset = i32::try_from(i)?;
            let at = [
                16 * x + offset % 16,
                16 * i32::from(y) + offset / 256,
                16 * z + offset / 16 % 16,
            ];
            let state = index
                .checked_sub(1)
                .and_then(|j| saved.states.get(j * CELLS + i))
                .and_then(|&id| blocks.state(id))
                .map_or("outside build height", |state| state.name());
            println!(
                "Chunk {x},{z} section {y} first differing {name} value at {at:?} ({state}), saved {}, computed {}",
                value(stored, i),
                value(got, i)
            );
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let args = Args::try_parse()?;
    if save::inspect(&args.world)?.settings != WorldSettings::normal(12_345) {
        return Err("expected normal seed 12345 pilot".into());
    }
    let (dimension, first, last) = if args.end {
        (Dimension::End, -4, 3)
    } else {
        (Dimension::Overworld, 1007, 1040)
    };
    let range = JAVA_26_4.sections(dimension);
    let width = usize::try_from(last - first - 1)?;
    let folder = args.world.join(dimension.directory()).join("region");
    let pack = DataPack::open(args.data)?;
    let blocks = BlockRegistry::load(&pack)?;
    let rules = Rules::load(&pack, &blocks)?;
    let mut worker = rules.worker();
    let mut sky = Counts::default();
    let mut block = Counts::default();
    let mut affected = 0;
    let mut fresh = args.fresh.map(File::open).transpose()?.map(BufReader::new);
    let mut sky_fresh = Counts::default();
    let mut block_fresh = Counts::default();
    let mut relit = 0;
    let row = |z| {
        (first..=last)
            .map(|x| read(&folder, &blocks, dimension, x, z))
            .collect::<Result<Vec<_>>>()
    };
    let mut rows = [row(first)?, row(first + 1)?, Vec::new()];
    for z in first + 1..last {
        rows[2] = row(z + 1)?;
        for col in 1..=width {
            let neighbors = std::array::from_fn(|i| rows[i / 3][col - 1 + i % 3].states.as_slice());
            let actual = if args.end {
                Vec::from(worker.end(neighbors)?)
            } else {
                Vec::from(worker.compute(neighbors)?)
            };
            let expected = &rows[1][col].sections;
            if &actual != expected {
                affected += 1;
                if affected <= 5 {
                    let pos = [first + i32::try_from(col)?, z];
                    report_saved(pos, range.start - 1, &rows[1][col], &actual, &blocks)?;
                }
            }
            for (a, b) in actual.iter().zip(expected) {
                sky.check(a.sky.as_ref(), b.sky.as_ref());
                block.check(a.block.as_ref(), b.block.as_ref());
            }
            if let Some(input) = &mut fresh {
                relit += usize::from(check_stock(
                    input,
                    &actual,
                    &mut sky_fresh,
                    &mut block_fresh,
                )?);
            }
        }
        rows.rotate_left(1);
    }
    println!(
        "{} chunks, {affected} differing, sky {sky:?}, block {block:?}",
        width * width
    );
    if let Some(mut input) = fresh {
        if !input.fill_buf()?.is_empty() {
            return Err("trailing stock light data".into());
        }
        println!("Stock relight, {relit} differing, sky {sky_fresh:?}, block {block_fresh:?}");
        if relit != 0 {
            return Err("stock relight differs".into());
        }
    } else if affected != 0 {
        return Err("stored light differs".into());
    }
    Ok(())
}

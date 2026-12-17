//! Recompute the lighting of the stopped 26.4 pilot from its saved states.
//! The reader keeps three rows, including one full chunk outside each edge.

use clap::Parser;
use crabgen::{
    palette::{CELLS, Kind, Palette},
    profile::{JAVA_26_4, WorldSettings},
    save,
};
use crabgen_anvil::{ChunkPos, Region};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_java_26_4::light::{Layer, MIN_SECTION, Rules, SECTIONS, Section};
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
}

struct Saved {
    states: Vec<StateId>,
    sections: [Section; SECTIONS],
}

fn read(folder: &Path, blocks: &BlockRegistry, x: i32, z: i32) -> Result<Saved> {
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
        states: vec![StateId::new(0); 24 * CELLS],
        sections: std::array::from_fn(|_| Section::default()),
    };
    let mut seen = [false; SECTIONS];
    for tag in root
        .get("sections")
        .and_then(Tag::as_list)
        .ok_or("sections")?
    {
        let section = tag.as_compound().ok_or("invalid section")?;
        let y = section.get("Y").and_then(Tag::as_byte).ok_or("section Y")?;
        if !(MIN_SECTION..=20).contains(&y) {
            return Err("invalid light section".into());
        }
        let index = usize::try_from(y - MIN_SECTION)?;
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
        if (-4..20).contains(&y) {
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
    if seen[1..25].contains(&false) {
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

fn main() -> Result<()> {
    let args = Args::try_parse()?;
    if save::inspect(&args.world)?.settings != WorldSettings::normal(12_345) {
        return Err("expected normal seed 12345 pilot".into());
    }
    let folder = args.world.join(save::OVERWORLD).join("region");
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
        (1007..=1040)
            .map(|x| read(&folder, &blocks, x, z))
            .collect::<Result<Vec<_>>>()
    };
    let mut rows = [row(1007)?, row(1008)?, Vec::new()];
    for z in 1008..=1039 {
        rows[2] = row(z + 1)?;
        for col in 1..=32 {
            let neighbors = std::array::from_fn(|i| rows[i / 3][col - 1 + i % 3].states.as_slice());
            let actual = worker.compute(neighbors)?;
            let expected = &rows[1][col].sections;
            if &actual != expected {
                affected += 1;
                if affected <= 5 {
                    let ys = (MIN_SECTION..=20)
                        .zip(actual.iter().zip(expected))
                        .filter_map(|(y, (a, b))| (a != b).then_some(y))
                        .collect::<Vec<_>>();
                    println!("Chunk {},{z} differs in sections {ys:?}", 1007 + col);
                }
            }
            for (a, b) in actual.iter().zip(expected) {
                sky.check(a.sky.as_ref(), b.sky.as_ref());
                block.check(a.block.as_ref(), b.block.as_ref());
            }
            if let Some(input) = &mut fresh {
                let mut differs = false;
                for section in &actual {
                    let target = Section {
                        sky: layer(input)?,
                        block: layer(input)?,
                    };
                    differs |= *section != target;
                    sky_fresh.check(section.sky.as_ref(), target.sky.as_ref());
                    block_fresh.check(section.block.as_ref(), target.block.as_ref());
                }
                relit += usize::from(differs);
            }
        }
        rows.rotate_left(1);
    }
    println!("1,024 chunks, {affected} differing, sky {sky:?}, block {block:?}");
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

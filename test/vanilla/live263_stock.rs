//! Independent reader for LiveTerrain.java's three big-endian streams.

use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::{
    biomes::{BiomeId, Biomes},
    heightmaps::VOLUME,
};
use std::{
    fs::{self, File},
    io::{BufReader, Read},
    path::Path,
};

pub(super) const SECTIONS: usize = 24;
pub(super) type Marks = [Vec<u16>; SECTIONS];

fn dictionary(directory: &Path, name: &str) -> String {
    let path = directory.join(format!("{name}.tsv"));
    assert!(path.metadata().unwrap().len() < 4 * 1024 * 1024);
    fs::read_to_string(path).unwrap()
}

pub(super) fn check_blocks(directory: &Path, blocks: &BlockRegistry) {
    let table = dictionary(directory, "blocks");
    assert_eq!(table.lines().count(), blocks.state_count());
    for (index, line) in table.lines().enumerate() {
        let id = StateId::new(u16::try_from(index).unwrap());
        let state = blocks.state(id).unwrap();
        let mut props = state
            .properties()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>();
        props.sort_unstable();
        assert_eq!(
            line,
            format!("{index}\t{}\t{}", state.name(), props.join(","))
        );
    }
}

pub(super) fn biome_table(
    directory: &Path,
    pack: &DataPack,
    source: &Biomes,
) -> Vec<Option<BiomeId>> {
    let table = dictionary(directory, "biomes");
    let names = pack
        .paths()
        .filter_map(|path| {
            let biome = path
                .strip_prefix("data/minecraft/worldgen/biome/")?
                .strip_suffix(".json")?;
            Some(format!("minecraft:{biome}"))
        })
        .collect::<Vec<_>>();
    assert_eq!(table.lines().count(), names.len());
    table
        .lines()
        .zip(names)
        .enumerate()
        .map(|(i, (line, name))| {
            assert_eq!(line, format!("{i}\t{name}"));
            source.id(&name)
        })
        .collect()
}

pub(super) struct Expected {
    pub(super) blocks: Vec<u16>,
    pub(super) quarts: Vec<u16>,
    pub(super) zoom: Vec<u16>,
    pub(super) flags: Vec<u8>,
    pub(super) heights: [Vec<u16>; 6],
    pub(super) marks: Marks,
}

pub(super) struct Streams {
    raw: BufReader<File>,
    live: BufReader<File>,
    zoom: BufReader<File>,
}

fn bytes<const N: usize>(stream: &mut impl Read) -> [u8; N] {
    let mut row = [0; N];
    stream.read_exact(&mut row).unwrap();
    row
}

fn words(stream: &mut impl Read, count: usize) -> Vec<u16> {
    assert!(count <= VOLUME);
    let mut buffer = vec![0; count * 2];
    stream.read_exact(&mut buffer).unwrap();
    buffer
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_be_bytes)
        .collect()
}

impl Streams {
    pub(super) fn open(directory: &Path, name: &str, count: i32) -> Self {
        let open = |suffix: &str| {
            let path = directory.join(format!("{name}{suffix}.bin"));
            BufReader::new(
                File::open(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display())),
            )
        };
        let mut raw = open("");
        assert_eq!(&bytes::<8>(&mut raw), b"CG263TER");
        assert_eq!(i32::from_be_bytes(bytes(&mut raw)), 5023);
        assert_eq!(i32::from_be_bytes(bytes(&mut raw)), count);
        Self {
            raw,
            live: open(".live"),
            zoom: open(".zoom"),
        }
    }

    pub(super) fn next(&mut self, seed: i64, position: [i32; 2]) -> Expected {
        let raw = &mut self.raw;
        assert_eq!(i64::from_be_bytes(bytes(raw)), seed);
        let observed = std::array::from_fn(|_| i32::from_be_bytes(bytes(raw)));
        assert_eq!(position, observed);
        let blocks = words(raw, VOLUME);
        let quarts = words(raw, VOLUME / 64);
        let zoom = words(&mut self.zoom, VOLUME);
        let mut flags = vec![0; VOLUME];
        raw.read_exact(&mut flags).unwrap();
        let heights = std::array::from_fn(|i| {
            if i < 2 {
                words(raw, 256)
            } else {
                words(&mut self.live, 256)
            }
        });
        let mut projected = vec![0; VOLUME];
        let marks = std::array::from_fn(|section| {
            let count = u32::from_be_bytes(bytes(raw));
            let offsets = words(raw, usize::try_from(count).unwrap());
            for &word in &offsets {
                assert!(word < 4096);
                let offset = usize::from(word);
                let (x, y, z) = (offset & 15, offset >> 4 & 15, offset >> 8);
                projected[section * 4096 + x + 16 * z + 256 * y] = 1;
            }
            offsets
        });
        assert!(
            projected == flags,
            "Stock mark projection at {seed} {position:?}"
        );
        Expected {
            blocks,
            quarts,
            zoom,
            flags,
            heights,
            marks,
        }
    }

    pub(super) fn finish(self) {
        for mut stream in [self.raw, self.zoom, self.live] {
            assert_eq!(stream.read(&mut [0]).unwrap(), 0, "Trailing stock data");
        }
    }
}

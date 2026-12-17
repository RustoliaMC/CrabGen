//! Full materialized state and postprocessing comparison using `TerrainVectors`.
use crabgen_data::{DataPack, blocks::StateId};
use crabgen_java_26_4::{
    density::NoisePreset,
    heightmaps::VOLUME,
    terrain::{Chunk, Terrain},
};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader},
};

#[test]
#[ignore = "requires pinned data and TerrainVectors output"]
fn stock_terrain() {
    compare(false, NoisePreset::Normal).unwrap();
}

#[test]
#[ignore = "requires pinned data and carved TerrainVectors output"]
fn stock_carved() {
    compare(true, NoisePreset::Normal).unwrap();
}

#[test]
#[ignore = "requires CRABGEN_PRESETS with amplified.txt and large_biomes.txt"]
fn stock_noise_presets() {
    for preset in [NoisePreset::Amplified, NoisePreset::LargeBiomes] {
        compare(true, preset).unwrap();
    }
}

#[test]
fn noise_settings_keys_are_distinct() {
    for preset in [
        NoisePreset::Normal,
        NoisePreset::Amplified,
        NoisePreset::LargeBiomes,
    ] {
        assert_eq!(NoisePreset::from_settings(preset.settings()), Some(preset));
    }
    assert_eq!(NoisePreset::from_settings("minecraft:flat"), None);
    assert_eq!(NoisePreset::from_settings("minecraft:nether"), None);
}

fn compare_biomes(
    terrain: &Terrain,
    chunk: &Chunk,
    row: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut fields = row.split_whitespace();
    let preset = terrain.biomes().router().preset();
    assert_eq!(
        format!("minecraft:{}", fields.next().ok_or("truncated biome row")?),
        preset.settings()
    );
    let mut seen = 0;
    while let Some(count) = fields.next() {
        let count = count.parse::<usize>()?;
        assert!((1..=VOLUME - seen).contains(&count));
        let name = fields.next().ok_or("truncated biome row")?;
        let expected = terrain.biomes().id(name).ok_or("unknown biome")?;
        for (index, &actual) in chunk.biomes[seen..seen + count].iter().enumerate() {
            assert_eq!(
                actual,
                expected,
                "{preset:?} {:?} index {} expected {name}",
                chunk.position,
                seen + index
            );
        }
        seen += count;
    }
    assert_eq!(seen, VOLUME);
    Ok(())
}

fn transcript(preset: NoisePreset) -> Result<File, Box<dyn std::error::Error>> {
    let path = if preset == NoisePreset::Normal {
        std::path::PathBuf::from(std::env::var_os("CRABGEN_TERRAIN").ok_or("missing input path")?)
    } else {
        let dir = std::env::var_os("CRABGEN_PRESETS").ok_or("missing preset fixtures")?;
        let key = preset
            .settings()
            .strip_prefix("minecraft:")
            .ok_or("wrong namespace")?;
        std::path::PathBuf::from(dir).join(format!("{key}.txt"))
    };
    Ok(File::open(path)?)
}

fn compare(carved: bool, preset: NoisePreset) -> Result<(), Box<dyn std::error::Error>> {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").ok_or("missing input path")?)?;
    let reference = transcript(preset)?;
    let mut rows = BufReader::new(reference).lines().peekable();
    let mut chunks = 0;
    let mut totals = BTreeMap::new();
    while let Some(row) = rows.peek() {
        let seed = seed_of(row)?;
        let terrain = Terrain::with_preset(&data, seed, preset)?;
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
            if preset != NoisePreset::Normal {
                compare_biomes(&terrain, &chunk, &rows.next().ok_or("missing biomes")??)?;
            }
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

//! The stricter writer profile. Read-only inspection retains its existing
//! behavior even for metadata that cannot safely be used for expansion.
use super::{Error, Identity, Metadata, check_file, lock, present};
use crate::{
    profile::{Dimension, JAVA_26_4},
    save::{self, GENERATION, LEVEL},
};
use crabgen_nbt::{Compound, Tag};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

const DIMENSIONS: [Dimension; 3] = [Dimension::Overworld, Dimension::Nether, Dimension::End];
const IDS: [&str; 3] = [
    "minecraft:overworld",
    "minecraft:the_nether",
    "minecraft:the_end",
];

#[derive(Debug)]
pub(super) struct Snapshot {
    pub(super) metadata: Metadata,
    identities: BTreeMap<PathBuf, Identity>,
}

impl Snapshot {
    pub(super) fn read(root: &Path) -> Result<Self, Error> {
        let mut identities = BTreeMap::new();
        identities.insert(root.to_owned(), check_file(root, true)?);
        layout(root, &mut identities)?;
        for file in [LEVEL, GENERATION] {
            let path = root.join(file);
            identities.insert(path.clone(), check_file(&path, false)?);
        }
        let metadata = save::inspect(root).map_err(|e| Error::save(root, e))?;
        check_level(&root.join(LEVEL), &metadata.level.root)?;
        check_generation(&root.join(GENERATION), &metadata)?;
        Ok(Self {
            metadata,
            identities,
        })
    }

    pub(super) fn verify(&self, root: &Path) -> Result<(), Error> {
        let current = Self::read(root)?;
        for (path, id) in &self.identities {
            if current.identities.get(path) != Some(id) {
                return Err(Error::Changed(path.clone()));
            }
        }
        if current.metadata.level != self.metadata.level {
            return Err(Error::Changed(root.join(LEVEL)));
        }
        if current.metadata.generation != self.metadata.generation {
            return Err(Error::Changed(root.join(GENERATION)));
        }
        Ok(())
    }
}

fn reject(path: &Path) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(Error::unsupported(
            path,
            "Conflicting world layout. Select a single native Java 26.4 world",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::io("Check conflicting path", path, e)),
    }
}

fn children(path: &Path, allowed: &[&str]) -> Result<(), Error> {
    if !present(path, true)? {
        return Ok(());
    }
    let error = |e| Error::io("Read world layout", path, e);
    for entry in fs::read_dir(path).map_err(error)? {
        let entry = entry.map_err(error)?;
        let child = entry.path();
        if allowed.iter().any(|&name| entry.file_name() == name) {
            lock::directory(&child)?;
        } else if entry.file_name() != ".DS_Store" && entry.file_name() != "desktop.ini" {
            return Err(Error::unsupported(
                &child,
                "Unsupported dimension or data pack. Use a vanilla 26.4 save",
            ));
        }
    }
    Ok(())
}

fn layout(root: &Path, identities: &mut BTreeMap<PathBuf, Identity>) -> Result<(), Error> {
    for name in [
        "DIM-1",
        "DIM1",
        "region",
        "entities",
        "poi",
        "world_gen_settings.dat",
    ] {
        reject(&root.join(name))?;
    }
    let mut pin = |relative: &str| -> Result<(), Error> {
        let path = root.join(relative);
        if present(&path, true)? {
            identities.insert(path.clone(), check_file(&path, true)?);
        }
        Ok(())
    };
    pin("data")?;
    pin("data/minecraft")?;
    reject(&root.join("data/world_gen_settings.dat"))?;
    children(&root.join("datapacks"), &[])?;
    children(&root.join("dimensions"), &["minecraft"])?;
    children(
        &root.join("dimensions/minecraft"),
        &["overworld", "the_nether", "the_end"],
    )?;
    pin("dimensions")?;
    pin("dimensions/minecraft")?;
    for dimension in DIMENSIONS {
        let directory = dimension.directory();
        pin(directory)?;
        for name in ["level.dat", "session.lock", "DIM-1", "DIM1"] {
            reject(&root.join(directory).join(name))?;
        }
        for name in ["region", "entities", "poi", "data", "data/minecraft"] {
            pin(&format!("{directory}/{name}"))?;
        }
        reject(&root.join(directory).join(GENERATION))?;
    }
    Ok(())
}

fn compound<'a>(path: &Path, parent: &'a Compound, key: &str) -> Result<&'a Compound, Error> {
    parent
        .get(key)
        .and_then(Tag::as_compound)
        .ok_or_else(|| Error::unsupported(path, format!("Missing or malformed {key}")))
}

fn check_level(path: &Path, root: &Compound) -> Result<(), Error> {
    let level = compound(path, root, "Data")?;
    let version = compound(path, level, "Version")?;
    if version.get("Series").and_then(Tag::as_str) != Some("main")
        || version.get("Snapshot").and_then(Tag::as_byte) != Some(0)
        || level.get("version").and_then(Tag::as_int) != Some(19_133)
    {
        return Err(Error::unsupported(
            path,
            "Expected the Java 26.4 release and Anvil format 19133",
        ));
    }
    if !matches!(level.get("version_history").and_then(Tag::as_list),Some([Tag::Int(v)]) if *v==JAVA_26_4.data_version())
    {
        return Err(Error::unsupported(
            path,
            "Missing or mixed version_history. Upgrades and old terrain blending are unsupported",
        ));
    }
    if level.get("WasModded").and_then(Tag::as_byte) != Some(0)
        || !level
            .get("ServerBrands")
            .and_then(Tag::as_list)
            .is_some_and(|list| list.iter().all(|v| v.as_str() == Some("vanilla")))
    {
        return Err(Error::unsupported(
            path,
            "WasModded or ServerBrands does not identify an unmodified save",
        ));
    }
    for name in [
        "WorldGenSettings",
        "RandomSeed",
        "generatorName",
        "generatorOptions",
        "DimensionData",
    ] {
        if level.contains_key(name) {
            return Err(Error::unsupported(
                path,
                format!("Conflicting legacy field Data.{name}"),
            ));
        }
    }
    if let Some(features) = level.get("enabled_features")
        && !matches!(features.as_list(),Some([Tag::String(id)]) if id=="minecraft:vanilla")
    {
        return Err(Error::unsupported(
            path,
            "Unexpected enabled_features. Use built-in vanilla features only",
        ));
    }
    if let Some(removed) = level.get("removed_features")
        && !matches!(removed.as_list(), Some([]))
    {
        return Err(Error::unsupported(
            path,
            "This world has removed_features and may require migration",
        ));
    }
    Ok(())
}

fn keys(path: &Path, fields: &Compound, allowed: &[&str], context: &str) -> Result<(), Error> {
    if let Some(name) = fields.keys().find(|name| !allowed.contains(&name.as_str())) {
        return Err(Error::unsupported(
            path,
            format!("Unsupported generation setting {context}.{name}"),
        ));
    }
    Ok(())
}

fn check_generation(path: &Path, metadata: &Metadata) -> Result<(), Error> {
    let data = compound(path, &metadata.generation.root, "data")?;
    keys(
        path,
        data,
        &["seed", "generate_structures", "bonus_chest", "dimensions"],
        "data",
    )?;
    if !matches!(data.get("bonus_chest"), Some(Tag::Byte(0 | 1))) {
        return Err(Error::unsupported(
            path,
            "Missing or invalid bonus_chest flag",
        ));
    }
    let dims = compound(path, data, "dimensions")?;
    keys(path, dims, &IDS, "dimensions")?;
    for (id, dimension) in IDS.into_iter().zip(DIMENSIONS) {
        save::check_dimension(metadata, dimension).map_err(|e| Error::save(path, e))?;
        let world = compound(path, dims, id)?;
        keys(path, world, &["type", "generator"], id)?;
        let generator = compound(path, world, "generator")?;
        // The read-only parser already compares the complete flat generator.
        if generator.get("type").and_then(Tag::as_str) == Some("minecraft:flat") {
            continue;
        }
        keys(path, generator, &["settings", "biome_source", "type"], id)?;
        let biomes = compound(path, generator, "biome_source")?;
        let allowed: &[&str] = if dimension == Dimension::End {
            &["type"]
        } else {
            &["type", "preset"]
        };
        keys(path, biomes, allowed, id)?;
    }
    Ok(())
}

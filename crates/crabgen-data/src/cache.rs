//! Validate a fixed extractor schema and snapshot its files.

use super::{DATA_VERSION, DataPack, Error, VERSION, valid_path, valid_segment};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

const MANIFEST: &str = "manifest.json";
const MANIFEST_LIMIT: u64 = 512 * 1024;
const MEMBER_LIMIT: u64 = 8 * 1024 * 1024;

// Pin the extractor's canonical JSON bytes. This binds the outer and inner JAR
// hashes, file set, digest of every member and report mode before we trust
// even a single path. Whitespace changes and duplicate keys fail closed.
pub(super) const PROFILES: [Profile; 4] = [
    Profile {
        version: "26.3",
        data_version: 5023,
        manifest: "3c71077ffc49a170c9997d6242b8d9ea75d38470b97b3015543a47f42e80d1ab",
        reports: false,
    },
    Profile {
        version: "26.3",
        data_version: 5023,
        manifest: "9e7a14c896efc71b28abb833f2b94c63ae94c64d84677b4c821560b8ade120b2",
        reports: true,
    },
    Profile {
        version: VERSION,
        data_version: DATA_VERSION,
        manifest: "813d93870979d6a6288e08398ea038f1e7732c568ea0fa6c7c2a91a586da0842",
        reports: false,
    },
    Profile {
        version: VERSION,
        data_version: DATA_VERSION,
        manifest: "f182f5f253d63fc3d8c604060c214fa3710c4fcf76a339b2b1ec2e9a3022d457",
        reports: true,
    },
];

pub(super) struct Profile<'a> {
    version: &'static str,
    data_version: i32,
    manifest: &'a str,
    reports: bool,
}

fn digest(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(2 * bytes.len());
    for &byte in bytes {
        output.push(char::from(DIGITS[usize::from(byte >> 4)]));
        output.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
    output
}

fn io_error(path: &Path, source: io::Error) -> Error {
    Error::Io {
        path: path.to_owned(),
        source,
    }
}

fn metadata(path: &Path) -> Result<fs::Metadata, Error> {
    let meta = fs::symlink_metadata(path).map_err(|e| io_error(path, e))?;
    if meta.is_symlink() {
        return Err(Error::Unexpected(path.to_owned()));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Windows junctions and other reparse points can also redirect reads.
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(Error::Unexpected(path.to_owned()));
        }
    }
    Ok(meta)
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>, Error> {
    let meta = metadata(path)?;
    if !meta.is_file() {
        return Err(Error::Unexpected(path.to_owned()));
    }
    if meta.len() > limit {
        return Err(Error::TooLarge(path.to_owned()));
    }
    let mut bytes = Vec::new();
    let input = File::open(path).map_err(|e| io_error(path, e))?;
    input
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| io_error(path, e))?;
    if bytes.len() as u64 > limit {
        return Err(Error::TooLarge(path.to_owned()));
    }
    Ok(bytes)
}

pub(super) fn load(
    root: &Path,
    release: &str,
    profiles: &[Profile<'_>],
) -> Result<DataPack, Error> {
    if !profiles.iter().any(|profile| profile.version == release) {
        return Err(Error::UnsupportedVersion(release.to_owned()));
    }
    if !metadata(root)?.is_dir() {
        return Err(Error::Unexpected(root.to_owned()));
    }
    let path = root.join(MANIFEST);
    let invalid = || Error::Manifest(path.clone());
    let bytes = read(&path, MANIFEST_LIMIT)?;
    let hash = digest(&bytes);
    let profile = profiles
        .iter()
        .find(|p| p.manifest == hash)
        .ok_or_else(invalid)?;
    if release != profile.version {
        return Err(Error::VersionMismatch {
            expected: release.to_owned(),
            found: profile.version,
        });
    }
    let data: Value = serde_json::from_slice(&bytes).map_err(|source| Error::Json {
        path: MANIFEST.to_owned(),
        source,
    })?;
    if data.get("schema").and_then(Value::as_u64) != Some(1)
        || data.get("version").and_then(Value::as_str) != Some(profile.version)
        || data.get("data_version").and_then(Value::as_i64) != Some(i64::from(profile.data_version))
        || data.get("reports").and_then(Value::as_bool) != Some(profile.reports)
    {
        return Err(invalid());
    }
    let entries = data
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(invalid)?;
    let mut dirs = BTreeSet::new();
    let mut expected = BTreeMap::new();
    for (name, value) in entries {
        if !valid_path(name) {
            return Err(Error::InvalidPath(name.clone()));
        }
        let sha = value.as_str().ok_or_else(invalid)?;
        expected.insert(name.as_str(), sha);
        for (i, _) in name.match_indices('/') {
            dirs.insert(&name[..i]);
        }
    }
    let mut hasher = Sha256::new();
    for (name, sha) in &expected {
        hasher.update(format!("{sha}  {name}\n").as_bytes());
    }
    let fingerprint = hex(&hasher.finalize());
    if data.get("fingerprint").and_then(Value::as_str) != Some(&fingerprint) {
        return Err(invalid());
    }

    let mut files = BTreeMap::new();
    scan(root, "", &dirs, &mut expected, &mut files)?;
    if let Some(name) = expected.keys().next() {
        return Err(Error::Integrity((*name).to_owned()));
    }
    Ok(DataPack {
        version: profile.version,
        data_version: profile.data_version,
        fingerprint,
        reports: profile.reports,
        files,
    })
}

// Only descend into directories implied by the already authenticated index.
// This bounds traversal depth without following links or untrusted subtrees.
fn scan(
    directory: &Path,
    prefix: &str,
    dirs: &BTreeSet<&str>,
    expected: &mut BTreeMap<&str, &str>,
    files: &mut BTreeMap<String, Box<[u8]>>,
) -> Result<(), Error> {
    for entry in fs::read_dir(directory).map_err(|e| io_error(directory, e))? {
        let entry = entry.map_err(|e| io_error(directory, e))?;
        let path = entry.path();
        let name = entry.file_name();
        let segment = name
            .to_str()
            .filter(|s| valid_segment(s))
            .ok_or_else(|| Error::Unexpected(path.clone()))?;
        let relative = format!("{prefix}{segment}");
        if relative == MANIFEST {
            continue;
        }
        if dirs.contains(relative.as_str()) {
            if !metadata(&path)?.is_dir() {
                return Err(Error::Unexpected(path));
            }
            scan(&path, &format!("{relative}/"), dirs, expected, files)?;
        } else {
            let sha = expected
                .remove(relative.as_str())
                .ok_or_else(|| Error::Unexpected(path.clone()))?;
            let contents = read(&path, MEMBER_LIMIT)?;
            if digest(&contents) != sha {
                return Err(Error::Integrity(relative));
            }
            files.insert(relative, contents.into_boxed_slice());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

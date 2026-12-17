//! Stable content digests and separate local file identity checks.

use super::{Dimension, Error, Metadata, SaveError, fields::Fields};
use crate::save::{
    GENERATION, LEVEL, read_metadata,
    session::{Identity, check_file, present},
};
use crabgen_nbt::{Document, Limits, encode};
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Input {
    path: &'static str,
    state: Option<(Identity, [u8; 32])>,
}

impl Input {
    fn document(root: &Path, relative: &'static str, doc: &Document) -> Result<Self, Error> {
        let path = root.join(relative);
        let id = check_file(&path, false)?;
        let bytes = encode(doc, Limits::default())
            .map_err(|source| SaveError::Metadata { path, source })?;
        Ok(Self {
            path: relative,
            state: Some((id, Sha256::digest(bytes).into())),
        })
    }

    pub(super) fn optional<T>(
        root: &Path,
        relative: &'static str,
        parse: impl FnOnce(Fields<'_>) -> Result<T, Error>,
    ) -> Result<(Self, Option<T>), Error> {
        let path = root.join(relative);
        if !present(&path, false)? {
            return Ok((
                Self {
                    path: relative,
                    state: None,
                },
                None,
            ));
        }
        let before = check_file(&path, false)?;
        let doc = read_metadata(&path)?;
        let input = Self::document(root, relative, &doc)?;
        if input.state.map(|(id, _)| id) != Some(before) {
            return Err(Error::Changed(path));
        }
        let fields = Fields::data(relative, &doc)?;
        Ok((input, Some(parse(fields)?)))
    }
}

#[derive(Clone, Debug)]
pub(super) struct Inputs {
    root: Identity,
    files: [Input; 5],
}

impl Inputs {
    pub(super) fn new(
        root: &Path,
        metadata: &Metadata,
        [rules, border, clocks]: [Input; 3],
    ) -> Result<Self, Error> {
        Ok(Self {
            root: check_file(root, true)?,
            files: [
                Input::document(root, LEVEL, &metadata.level)?,
                Input::document(root, GENERATION, &metadata.generation)?,
                rules,
                border,
                clocks,
            ],
        })
    }

    pub(super) fn fingerprint(&self, dimension: Dimension) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(b"crabgen/26.4/inherit/v1\0");
        hash.update(dimension.directory().as_bytes());
        hash.update([0]);
        for input in &self.files {
            hash.update(input.path.as_bytes());
            hash.update([0]);
            if let Some((_, digest)) = input.state {
                hash.update([1]);
                hash.update(digest);
            } else {
                hash.update([0]);
            }
        }
        hash.finalize().into()
    }

    pub(super) fn verify(&self, root: &Path, current: &Self) -> Result<(), Error> {
        if self.root != current.root {
            return Err(Error::Changed(root.to_owned()));
        }
        for (expected, found) in self.files.iter().zip(&current.files) {
            if expected != found {
                return Err(Error::Changed(root.join(expected.path)));
            }
        }
        Ok(())
    }
}

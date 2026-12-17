//! Java Edition 26.3 and 26.4 block states, resolved once from the local blocks report.
//!
//! Resolve names before generation and use [`StateId`] in hot loops. When
//! serializing a section, look up each distinct ID once per palette.
//!
//! ```no_run
//! use crabgen_data::{DataPack, blocks::BlockRegistry};
//!
//! let pack = DataPack::open_for("test/runs/data-dev/26.3", "26.3")?;
//! let registry = BlockRegistry::load(&pack)?;
//! assert!(registry.is_for(&pack));
//! let id = registry.state_id("minecraft:oak_log", [("axis", "x")])?;
//! let state = registry.state(id).expect("resolved in this registry");
//! assert_eq!(state.name(), "minecraft:oak_log");
//! assert!(!state.is_default());
//! # Ok::<(), crabgen_data::blocks::Error>(())
//! ```

use crate::{DataPack, valid_path, valid_segment};
use serde_json::Value;

const NAMESPACE: &str = "minecraft:";
const MAX_STATES: usize = u16::MAX as usize + 1;

/// An absolute state ID in a particular game version's block report.
/// This is distinct from both a block's registry ID and a local palette index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StateId(u16);

impl StateId {
    /// Wrap a raw state number. [`BlockRegistry::state`] checks membership.
    #[must_use]
    pub const fn new(id: u16) -> Self {
        Self(id)
    }

    /// Return the numeric ID from the report.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// Failure to load a registry or resolve an exact state.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Missing, unreadable or malformed JSON report.
    #[error(transparent)]
    Data(#[from] crate::Error),
    /// The report must describe a dense set of at most 65,536 states.
    #[error("invalid block report or state ID range")]
    InvalidReport,
    /// State rows, default state or property domains are inconsistent.
    #[error("invalid block definition for {0}")]
    InvalidBlock(String),
    /// The requested block name is unknown.
    #[error("unknown block {0}")]
    UnknownBlock(String),
    /// An unknown, duplicate or incomplete property set.
    #[error("invalid properties for block {0}")]
    InvalidProperties(String),
}

#[derive(Debug)]
struct Property {
    name: String,
    values: Vec<String>,
    stride: usize,
}

#[derive(Debug)]
struct Block {
    name: String,
    properties: Vec<Property>,
    // The order of state IDs need not follow the order of properties in JSON.
    by_combination: Box<[StateId]>,
    default: StateId,
}

#[derive(Debug, Clone, Copy)]
struct Location {
    block: usize,
    combination: usize,
}

/// A resolved state borrowing its block name and property vocabulary.
#[derive(Debug, Clone, Copy)]
pub struct BlockState<'a> {
    block: &'a Block,
    combination: usize,
    id: StateId,
}

impl<'a> BlockState<'a> {
    /// Numeric state identifier.
    #[must_use]
    pub const fn id(self) -> StateId {
        self.id
    }

    /// Fully qualified vanilla block name.
    #[must_use]
    pub fn name(self) -> &'a str {
        &self.block.name
    }

    /// Whether this row is its block's default in the loaded report.
    #[must_use]
    pub fn is_default(self) -> bool {
        self.id == self.block.default
    }

    /// Complete property set, including properties of default states.
    pub fn properties(self) -> impl ExactSizeIterator<Item = (&'a str, &'a str)> {
        self.block.properties.iter().map(move |property| {
            // All domains are nonempty and strides are positive by construction.
            let index = (self.combination / property.stride) % property.values.len();
            (property.name.as_str(), property.values[index].as_str())
        })
    }

    /// Compact palette properties. Default states use no properties.
    pub fn palette_properties(self) -> impl ExactSizeIterator<Item = (&'a str, &'a str)> {
        let count = if self.is_default() {
            0
        } else {
            self.block.properties.len()
        };
        self.properties().take(count)
    }
}

#[derive(Debug)]
struct RegistrySource {
    release: &'static str,
    data_version: i32,
    fingerprint: String,
}

/// Immutable bidirectional block state lookup for a single report.
#[derive(Debug)]
pub struct BlockRegistry {
    source: Option<RegistrySource>,
    blocks: Vec<Block>,
    locations: Box<[Location]>,
}

impl BlockRegistry {
    /// Read and validate a cache prepared with `--reports`.
    ///
    /// # Errors
    ///
    /// Returns an error when the block report is missing or invalid.
    pub fn load(pack: &DataPack) -> Result<Self, Error> {
        let mut registry = Self::from_report(&pack.json("reports/blocks.json")?)?;
        registry.source = Some(RegistrySource {
            release: pack.version(),
            data_version: pack.data_version(),
            fingerprint: pack.fingerprint().to_owned(),
        });
        Ok(registry)
    }

    /// True only for a registry loaded from this exact verified release and
    /// cache fingerprint. Reports parsed with [`Self::from_report`] are unbound.
    #[must_use]
    pub fn is_for(&self, pack: &DataPack) -> bool {
        self.source.as_ref().is_some_and(|origin| {
            origin.release == pack.version()
                && origin.data_version == pack.data_version()
                && origin.fingerprint == pack.fingerprint()
        })
    }

    /// `DataVersion` of the verified cache, or `None` for a standalone report.
    /// Use [`Self::is_for`] when the originating cache is available.
    #[must_use]
    pub fn data_version(&self) -> Option<i32> {
        self.source.as_ref().map(|origin| origin.data_version)
    }

    /// Validate a parsed block report. This checks consistency but does not
    /// authenticate the source. Use [`Self::load`] with a pinned cache in production.
    ///
    /// # Errors
    ///
    /// Rejects unknown namespaces, missing or duplicate IDs, inconsistent
    /// property domains, missing combinations and missing or multiple defaults.
    pub fn from_report(report: &Value) -> Result<Self, Error> {
        let object = report.as_object().ok_or(Error::InvalidReport)?;
        if object.is_empty() || object.len() > MAX_STATES {
            return Err(Error::InvalidReport);
        }
        let mut entries: Vec<_> = object.iter().collect();
        entries.sort_unstable_by_key(|&(name, _)| name);
        let mut blocks = Vec::with_capacity(entries.len());
        let mut locations = Vec::new();
        for (name, definition) in entries {
            let block =
                parse_block(name, definition).ok_or_else(|| Error::InvalidBlock(name.clone()))?;
            if locations.len() + block.by_combination.len() > MAX_STATES {
                return Err(Error::InvalidReport);
            }
            for (combination, &id) in block.by_combination.iter().enumerate() {
                locations.push((
                    id,
                    Location {
                        block: blocks.len(),
                        combination,
                    },
                ));
            }
            blocks.push(block);
        }
        locations.sort_unstable_by_key(|&(id, _)| id);
        let locations = locations
            .into_iter()
            .enumerate()
            .map(|(i, (id, location))| {
                if usize::from(id.get()) == i {
                    Ok(location)
                } else {
                    Err(Error::InvalidReport)
                }
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            source: None,
            blocks,
            locations,
        })
    }

    /// Number of distinct named blocks.
    #[must_use]
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// Number of states. IDs are contiguous from zero up to this count, exclusive.
    #[must_use]
    pub fn state_count(&self) -> usize {
        self.locations.len()
    }

    /// Resolve a raw state ID in constant time.
    #[must_use]
    pub fn state(&self, id: StateId) -> Option<BlockState<'_>> {
        let location = self.locations.get(usize::from(id.get()))?;
        Some(BlockState {
            block: &self.blocks[location.block],
            combination: location.combination,
            id,
        })
    }

    /// Resolve a block's default state. The `minecraft:` prefix is optional.
    #[must_use]
    pub fn default_state(&self, name: &str) -> Option<StateId> {
        Some(self.block(name)?.default)
    }

    /// Match a block name and an unordered set of property pairs to its ID.
    /// An empty property set selects the default state. An explicit set must
    /// contain every property once. The `minecraft:` prefix is optional.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownBlock`] for unregistered names and
    /// [`Error::InvalidProperties`] for invalid, duplicate or partial values.
    pub fn state_id<K: AsRef<str>, V: AsRef<str>>(
        &self,
        name: &str,
        properties: impl IntoIterator<Item = (K, V)>,
    ) -> Result<StateId, Error> {
        let block = self
            .block(name)
            .ok_or_else(|| Error::UnknownBlock(name.to_owned()))?;
        let mut values = properties.into_iter().peekable();
        if values.peek().is_none() {
            return Ok(block.default);
        }
        let key = combination(&block.properties, values)
            .ok_or_else(|| Error::InvalidProperties(name.to_owned()))?;
        Ok(block.by_combination[key])
    }

    fn block(&self, name: &str) -> Option<&Block> {
        let path = name.strip_prefix(NAMESPACE).unwrap_or(name);
        let index = self
            .blocks
            .binary_search_by(|block| block.name[NAMESPACE.len()..].cmp(path))
            .ok()?;
        self.blocks.get(index)
    }
}

fn combination<K: AsRef<str>, V: AsRef<str>>(
    domain: &[Property],
    values: impl IntoIterator<Item = (K, V)>,
) -> Option<usize> {
    let mut present = 0_u64;
    let mut index = 0;
    for (key, value) in values {
        let i = domain.iter().position(|p| p.name == key.as_ref())?;
        let bit = 1_u64 << i;
        if present & bit != 0 {
            return None;
        }
        present |= bit;
        let property = &domain[i];
        let value = property.values.iter().position(|v| v == value.as_ref())?;
        index += property.stride * value;
    }
    (present.count_ones() as usize == domain.len()).then_some(index)
}

fn domains(definition: &Value, count: usize) -> Option<Vec<Property>> {
    let Some(properties) = definition.get("properties") else {
        return (count == 1).then(Vec::new);
    };
    let object = properties.as_object()?;
    if object.len() > u64::BITS as usize {
        return None;
    }
    let mut result = Vec::with_capacity(object.len());
    let mut stride: usize = 1;
    for (name, raw) in object {
        let options = raw.as_array()?;
        if !valid_segment(name) || options.is_empty() || stride.checked_mul(options.len())? > count
        {
            return None;
        }
        let mut values = Vec::with_capacity(options.len());
        let mut unique = std::collections::BTreeSet::new();
        for option in options {
            let text = option.as_str()?;
            if text.is_empty() || !unique.insert(text) {
                return None;
            }
            values.push(text.to_owned());
        }
        result.push(Property {
            name: name.clone(),
            values,
            stride,
        });
        stride *= options.len();
    }
    (stride == count).then_some(result)
}

fn parse_block(name: &str, definition: &Value) -> Option<Block> {
    if !valid_path(name.strip_prefix(NAMESPACE)?) {
        return None;
    }
    let states = definition.get("states")?.as_array()?;
    if !(1..=MAX_STATES).contains(&states.len()) {
        return None;
    }
    let properties = domains(definition, states.len())?;
    let mut default = None;
    let mut by_combination = vec![None; states.len()];
    for state in states {
        let id = StateId(u16::try_from(state.get("id")?.as_u64()?).ok()?);
        let key = match state.get("properties") {
            None if properties.is_empty() => 0,
            Some(raw) => {
                let values = raw
                    .as_object()?
                    .iter()
                    .map(|(k, v)| Some((k, v.as_str()?)))
                    .collect::<Option<Vec<_>>>()?;
                combination(&properties, values)?
            }
            None => return None,
        };
        if by_combination.get_mut(key)?.replace(id).is_some() {
            return None;
        }
        if let Some(flag) = state.get("default")
            && flag.as_bool()?
            && default.replace(id).is_some()
        {
            return None;
        }
    }
    Some(Block {
        name: name.to_owned(),
        properties,
        by_combination: by_combination.into_iter().collect::<Option<_>>()?,
        default: default?,
    })
}

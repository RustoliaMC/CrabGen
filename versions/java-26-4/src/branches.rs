//! Recursive selector and composite feature dispatch for the 26.4 Overworld.
//!
//! An immutable catalog resolves named and inline children. Callbacks run
//! depth first on one mutable world and one counted stream, without reseeding.
//!
//! ```no_run
//! use crabgen_data::{DataPack, blocks::BlockRegistry};
//! use crabgen_java_26_4::{branches::Branches, decoration::Modifiers};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let data = DataPack::open("test/runs/data-dev/26.4")?;
//! let blocks = BlockRegistry::load(&data)?;
//! let modifiers = Modifiers::with_blocks(&data, &blocks)?;
//! let graph = Branches::load(&data, &blocks, &modifiers)?;
//! assert_eq!(graph.terminals().count(), 230);
//! # Ok(())
//! # }
//! ```

mod load;
#[cfg(test)]
mod tests;

use crate::decoration::{self, Modifiers, Nested, PlacementContext};
use crabgen_worldgen::random::{RandomSource, WorldgenRandom, Xoroshiro};
use serde_json::Value;
use std::collections::BTreeMap;

type Random = WorldgenRandom<Xoroshiro>;
type Pos = [i32; 3];

/// A malformed graph, invalid request or failed nested placement.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Required cache data was absent.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Placement compilation or traversal failed.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// An unsupported or malformed branch definition.
    #[error("invalid configured feature field {0}")]
    Field(&'static str),
    /// A placement or configured child could not be located.
    #[error("unknown nested feature {0}")]
    Unknown(String),
    /// A cycle or excessive nesting was detected.
    #[error("cyclic or excessively deep feature graph at {0}")]
    Depth(String),
    /// An origin was too close to the signed coordinate limits for offsets.
    #[error("invalid branch origin {0:?}")]
    Origin(Pos),
}

/// A configured algorithm delegated to the caller.
#[derive(Debug, Clone, Copy)]
pub struct Terminal<'a> {
    /// Namespaced ID or stable inline ID containing a `#/` field path.
    pub id: &'a str,
    /// The namespaced configured type, such as `minecraft:tree`.
    pub kind: &'a str,
    /// Pinned configured definition. Resolve this once during setup.
    pub definition: &'a Value,
    /// Optional nested placement owned by a context-sensitive terminal.
    /// The terminal decides when and where to call [`Branches::visit_placed`].
    pub child: Option<&'a str>,
}

#[derive(Debug)]
enum Action {
    Ordered(Vec<(f32, String)>, String),
    Uniform(Vec<String>),
    Boolean {
        yes: String,
        no: String,
    },
    Weighted(Vec<(i32, String)>, i32),
    Sequence(Vec<String>),
    Overlay(Vec<String>),
    Leaf {
        definition: Value,
        child: Option<String>,
    },
}

#[derive(Debug)]
struct Node {
    kind: String,
    action: Action,
}

impl Node {
    fn terminal<'a>(&'a self, id: &'a str) -> Option<Terminal<'a>> {
        if let Action::Leaf { definition, child } = &self.action {
            Some(Terminal {
                id,
                kind: &self.kind,
                definition,
                child: child.as_deref(),
            })
        } else {
            None
        }
    }
}

/// Reachable configured features and their nested placements.
#[derive(Debug)]
pub struct Branches {
    nodes: BTreeMap<String, Node>,
    children: BTreeMap<String, Nested>,
}

impl Branches {
    /// Enumerate every delegated definition, including inline children,
    /// once in deterministic ID order.
    pub fn terminals(&self) -> impl Iterator<Item = Terminal<'_>> {
        self.nodes.iter().filter_map(|(id, node)| node.terminal(id))
    }

    /// Enumerate the names and inline paths of all nested placements.
    pub fn placed_ids(&self) -> impl Iterator<Item = &str> {
        self.children.keys().map(String::as_str)
    }

    /// Enumerate all configured IDs and their namespaced types.
    pub fn configured(&self) -> impl Iterator<Item = (&str, &str)> {
        self.nodes
            .iter()
            .map(|(id, node)| (id.as_str(), node.kind.as_str()))
    }

    /// Dispatch a configured ID or inline path at absolute X, Y, Z.
    /// Pass the full modifier catalog and the stream already in use by the
    /// calling placement. Each terminal sees earlier mutations and draws.
    ///
    /// # Errors
    ///
    /// Returns the first traversal or callback failure. Prior effects remain.
    pub fn visit<C: PlacementContext, E>(
        &self,
        modifiers: &Modifiers,
        world: &mut C,
        id: &str,
        at: Pos,
        random: &mut Random,
        mut terminal: impl FnMut(&mut C, Terminal<'_>, Pos, &mut Random) -> Result<bool, E>,
    ) -> Result<bool, E>
    where
        E: From<Error> + From<decoration::Error>,
    {
        check_origin(at)?;
        Runner {
            graph: self,
            modifiers,
            terminal: &mut terminal,
        }
        .node(world, id, at, random, 0)
    }

    /// Enter a nested placed feature in its parent's stream and position
    /// context, without the chunk-level reseed or top-level biome filter.
    ///
    /// # Errors
    ///
    /// Rejects unknown placements and invalid origins and propagates errors
    /// from live queries and delegated terminal callbacks.
    pub fn visit_placed<C: PlacementContext, E>(
        &self,
        modifiers: &Modifiers,
        world: &mut C,
        id: &str,
        at: Pos,
        random: &mut Random,
        mut terminal: impl FnMut(&mut C, Terminal<'_>, Pos, &mut Random) -> Result<bool, E>,
    ) -> Result<bool, E>
    where
        E: From<Error> + From<decoration::Error>,
    {
        check_origin(at)?;
        Runner {
            graph: self,
            modifiers,
            terminal: &mut terminal,
        }
        .placed(world, id, at, random, 0)
    }
}

fn check_origin(at: Pos) -> Result<(), Error> {
    // At most 16 levels of eight stages, each offset bounded by 4096.
    if at
        .iter()
        .any(|v| !(i32::MIN + 1_000_000..=i32::MAX - 1_000_000).contains(v))
    {
        return Err(Error::Origin(at));
    }
    Ok(())
}

fn draw(random: &mut Random, bound: i32) -> Result<i32, Error> {
    Ok(random
        .next_int_bound(bound)
        .map_err(decoration::Error::from)?)
}

struct Runner<'a, F> {
    graph: &'a Branches,
    modifiers: &'a Modifiers,
    terminal: &'a mut F,
}

impl<F> Runner<'_, F> {
    fn placed<C: PlacementContext, E>(
        &mut self,
        world: &mut C,
        id: &str,
        at: Pos,
        random: &mut Random,
        depth: u8,
    ) -> Result<bool, E>
    where
        E: From<Error> + From<decoration::Error>,
        F: FnMut(&mut C, Terminal<'_>, Pos, &mut Random) -> Result<bool, E>,
    {
        let child = self
            .graph
            .children
            .get(id)
            .ok_or_else(|| Error::Unknown(id.into()))?;
        child.run(
            self.modifiers,
            world,
            at,
            random,
            |world, next, pos, rng| self.node(world, next, pos, rng, depth + 1),
        )
    }

    fn node<C: PlacementContext, E>(
        &mut self,
        world: &mut C,
        id: &str,
        at: Pos,
        random: &mut Random,
        depth: u8,
    ) -> Result<bool, E>
    where
        E: From<Error> + From<decoration::Error>,
        F: FnMut(&mut C, Terminal<'_>, Pos, &mut Random) -> Result<bool, E>,
    {
        if depth > 16 {
            return Err(Error::Depth(id.into()).into());
        }
        let (id, node) = self
            .graph
            .nodes
            .get_key_value(id)
            .ok_or_else(|| Error::Unknown(id.into()))?;
        let selected = match &node.action {
            Action::Ordered(items, fallback) => {
                let mut choice = fallback;
                for (chance, child) in items {
                    if random.next_float() < *chance {
                        choice = child;
                        break;
                    }
                }
                choice
            }
            Action::Uniform(items) => {
                let bound =
                    i32::try_from(items.len()).map_err(|_| Error::Field("selector size"))?;
                let index = draw(random, bound)?.cast_unsigned() as usize;
                &items[index]
            }
            Action::Boolean { yes, no } => {
                if random.next_bool() {
                    yes
                } else {
                    no
                }
            }
            Action::Weighted(items, total) => {
                let ticket = draw(random, *total)?;
                &items
                    .iter()
                    .find(|(limit, _)| ticket < *limit)
                    .ok_or(Error::Field("weight sum"))?
                    .1
            }
            Action::Sequence(items) => {
                for child in items {
                    if !self.placed(world, child, at, random, depth)? {
                        return Ok(false);
                    }
                }
                return Ok(true);
            }
            Action::Overlay(items) => {
                let mut result = false;
                for child in items {
                    result |= self.placed(world, child, at, random, depth)?;
                }
                return Ok(result);
            }
            Action::Leaf { .. } => {
                let leaf = node.terminal(id).ok_or(Error::Field("terminal"))?;
                return (self.terminal)(world, leaf, at, random);
            }
        };
        self.placed(world, selected, at, random, depth)
    }
}

//! Preserve the Java reference order within each structure ID.
//! A terrain pass spanning multiple IDs also needs their manager order.

use super::{Error, Start, Structures};
use crabgen_worldgen::{beardifier::Inputs, placement};
use std::collections::{BTreeMap, BTreeSet};

/// Family-specific reference arrays and selected density contributions.
#[derive(Debug)]
pub struct Linked {
    /// Nonempty serialized reference arrays by namespaced structure ID.
    pub references: BTreeMap<String, Vec<i64>>,
    /// Typed inputs for the families in [`super::SUPPORTED_SETS`].
    pub inputs: Inputs,
}

impl Structures {
    /// Link all accepted owners in a target's radius-eight neighborhood.
    /// Extra distant starts are harmless. This entry point can infer the
    /// terrain traversal only for zero or one terrain-affecting ID.
    ///
    /// # Errors
    /// Rejects invalid targets, duplicate owners, mixed seeds or invalid
    /// geometry. Multiple influencing IDs return [`Error::AmbiguousOrder`].
    pub fn linked(&self, target: [i32; 2], owners: &[Start]) -> Result<Linked, Error> {
        self.linked_from(target, owners, None)
    }

    /// Link a target using the observed structure manager traversal.
    /// Supply each referenced terrain-affecting structure ID once, in order.
    /// The provider reconstructs the packed owner order within each ID.
    ///
    /// # Errors
    /// Returns the validation errors of [`Self::linked`] and rejects unknown,
    /// repeated or missing IDs instead of guessing an accumulation order.
    pub fn linked_in_order(
        &self,
        target: [i32; 2],
        owners: &[Start],
        order: &[&str],
    ) -> Result<Linked, Error> {
        self.linked_from(target, owners, Some(order))
    }

    /// Link shared start records from independently cached owner chunks.
    /// Pass a known traversal only when observed in the structure manager.
    ///
    /// # Errors
    /// Applies the checks of [`Self::linked`] or [`Self::linked_in_order`]
    /// depending on whether an order was supplied.
    pub fn linked_from<'a>(
        &self,
        target: [i32; 2],
        owners: impl IntoIterator<Item = &'a Start>,
        order: Option<&[&str]>,
    ) -> Result<Linked, Error> {
        let mut inputs = Inputs::new(target).map_err(|_| Error::Chunk(target))?;
        let mut grouped = BTreeMap::<_, Vec<_>>::new();
        let mut seen = BTreeSet::new();
        let mut matching = BTreeMap::new();
        for start in owners {
            if start.seed != self.seed || !seen.insert((start.id(), start.chunk)) {
                return Err(Error::Owner(start.id().to_owned(), start.chunk));
            }
            let bounds = start.bounds();
            if placement::intersects(target, bounds.min, bounds.max) {
                grouped.entry(start.id()).or_default().push(start.chunk);
                matching.insert((start.id(), placement::pack(start.chunk)), start);
            }
        }
        let mut references = BTreeMap::new();
        let mut affecting = BTreeSet::new();
        for (id, positions) in grouped {
            let links = placement::references(target, positions);
            if links.is_empty() {
                continue;
            }
            if links.iter().any(|&packed| {
                matching
                    .get(&(id, packed))
                    .is_some_and(|s| s.adjusts_terrain())
            }) {
                affecting.insert(id);
            }
            references.insert(id.to_owned(), links);
        }
        for id in traversal(target, &affecting, order)? {
            let links = references.get(id).ok_or(Error::InvalidOrder(target))?;
            for &link in links {
                let start = matching
                    .get(&(id, link))
                    .ok_or_else(|| Error::Owner(id.to_owned(), target))?;
                start.contribute(&mut inputs)?;
            }
        }
        Ok(Linked { references, inputs })
    }
}

fn traversal<'a>(
    target: [i32; 2],
    affecting: &BTreeSet<&'a str>,
    order: Option<&[&'a str]>,
) -> Result<Vec<&'a str>, Error> {
    if let Some(ids) = order {
        if ids.len() != affecting.len()
            || &ids.iter().copied().collect::<BTreeSet<_>>() != affecting
        {
            return Err(Error::InvalidOrder(target));
        }
        return Ok(ids.to_vec());
    }
    if affecting.len() > 1 {
        return Err(Error::AmbiguousOrder(target));
    }
    Ok(affecting.iter().copied().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_ids_require_a_complete_order() {
        let names = BTreeSet::from(["first", "second"]);
        let at = [0, -1];
        assert!(matches!(
            traversal(at, &names, None),
            Err(Error::AmbiguousOrder(_))
        ));
        assert_eq!(
            traversal(at, &names, Some(&["second", "first"])).unwrap(),
            ["second", "first"]
        );
        for invalid in [
            &["first"][..],
            &["first", "first"][..],
            &["first", "third"][..],
        ] {
            assert!(matches!(
                traversal(at, &names, Some(invalid)),
                Err(Error::InvalidOrder(_))
            ));
        }
    }
}

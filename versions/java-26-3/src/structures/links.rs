//! Preserve the Java reference order within each structure ID.
//! Only use unknown manager order if every possible traversal agrees.

use super::{Error, Start, Structures};
use crabgen_worldgen::{
    beardifier::{Beardifier, Inputs},
    placement,
};
use std::collections::{BTreeMap, BTreeSet};

/// Evidence for ordering the terrain-adjusting families of one target.
#[derive(Debug, Clone, Copy)]
pub enum Traversal<'a> {
    /// Require zero or one adjusting family.
    Unique,
    /// Use a complete observed structure-manager order.
    Observed(&'a [&'a str]),
    /// For two or three families, check every order over the full column.
    /// The resulting input sequence is representative, not an observation.
    Invariant,
}

/// Family-specific reference arrays and selected density contributions.
#[derive(Debug)]
pub struct Linked {
    /// Nonempty serialized reference arrays by namespaced structure ID.
    pub references: BTreeMap<String, Vec<i64>>,
    /// Typed inputs for the families in [`super::SUPPORTED_SETS`].
    pub inputs: Inputs,
}

// Both discovery and linking must apply the same intersection, owner-radius
// and structure-family checks, even if no individual piece changes density.
struct Groups<'a> {
    references: BTreeMap<String, Vec<i64>>,
    matching: BTreeMap<(&'a str, i64), &'a Start>,
    affecting: BTreeSet<&'a str>,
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
        self.linked_from(target, owners, Traversal::Unique)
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
        self.linked_from(target, owners, Traversal::Observed(order))
    }

    fn groups<'a>(
        &self,
        target: [i32; 2],
        owners: impl IntoIterator<Item = &'a Start>,
    ) -> Result<Groups<'a>, Error> {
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
        Ok(Groups {
            references,
            matching,
            affecting,
        })
    }

    /// Unique IDs needed for an observed density traversal of this target.
    /// Supply every accepted start in the radius-eight neighborhood. Set
    /// iteration order has no relationship to structure-manager traversal.
    ///
    /// # Errors
    /// Rejects out-of-range targets, duplicate owners and mixed seeds.
    pub fn adjustment_ids<'a>(
        &self,
        target: [i32; 2],
        owners: impl IntoIterator<Item = &'a Start>,
    ) -> Result<BTreeSet<&'a str>, Error> {
        Inputs::new(target).map_err(|_| Error::Chunk(target))?;
        Ok(self.groups(target, owners)?.affecting)
    }

    /// Link shared start records from independently cached owner chunks.
    /// For [`Traversal::Invariant`], the selected inputs are valid only for
    /// density sampling inside this normal Overworld column.
    ///
    /// # Errors
    /// Rejects invalid owners, geometry or order as in [`Self::linked`] and
    /// [`Self::linked_in_order`]. Invariance fails with [`Error::AmbiguousOrder`]
    /// on any differing density bit or more than three adjusting IDs.
    pub fn linked_from<'a>(
        &self,
        target: [i32; 2],
        owners: impl IntoIterator<Item = &'a Start>,
        order: Traversal<'_>,
    ) -> Result<Linked, Error> {
        let empty = Inputs::new(target).map_err(|_| Error::Chunk(target))?;
        let Groups {
            references,
            matching,
            affecting,
        } = self.groups(target, owners)?;
        let collect = |mut inputs: Inputs, ids: &[&str]| -> Result<Inputs, Error> {
            for &id in ids {
                let links = references.get(id).ok_or(Error::InvalidOrder(target))?;
                for &link in links {
                    let start = matching
                        .get(&(id, link))
                        .ok_or_else(|| Error::Owner(id.to_owned(), target))?;
                    start.contribute(&mut inputs)?;
                }
            }
            Ok(inputs)
        };
        let ids = traversal(target, &affecting, order)?;
        let inputs = collect(empty, &ids)?;
        if matches!(order, Traversal::Invariant) && ids.len() > 1 {
            verify(target, &ids, &inputs, |permutation| {
                collect(
                    Inputs::new(target).map_err(|_| Error::Chunk(target))?,
                    permutation,
                )
            })?;
        }
        Ok(Linked { references, inputs })
    }
}

fn traversal<'a>(
    target: [i32; 2],
    affecting: &BTreeSet<&'a str>,
    order: Traversal<'a>,
) -> Result<Vec<&'a str>, Error> {
    if let Traversal::Observed(ids) = order {
        if ids.len() != affecting.len()
            || &ids.iter().copied().collect::<BTreeSet<_>>() != affecting
        {
            return Err(Error::InvalidOrder(target));
        }
        return Ok(ids.to_vec());
    }
    if affecting.len() > 3 || (affecting.len() > 1 && matches!(order, Traversal::Unique)) {
        return Err(Error::AmbiguousOrder(target));
    }
    Ok(affecting.iter().copied().collect())
}

// The first order was already evaluated. Limit work to five additional
// samplers even for adversarial requests. Compare every block, since
// terrain uses individual f32 values, including signed zero.
fn verify(
    target: [i32; 2],
    ids: &[&str],
    first: &Inputs,
    collect: impl Fn(&[&str]) -> Result<Inputs, Error>,
) -> Result<(), Error> {
    let sampler = Beardifier::new(first.pieces().to_vec(), first.junctions().to_vec());
    let compare = |order: &[&str]| {
        let other = collect(order)?;
        if first.pieces() == other.pieces() && first.junctions() == other.junctions() {
            return Ok(());
        }
        let alternative = other.finish();
        let [x, z] = target.map(|v| v * 16);
        for y in -64..320 {
            for dz in 0..16 {
                for dx in 0..16 {
                    let pos = [x + dx, y, z + dz];
                    if sampler.sample(pos).to_bits() != alternative.sample(pos).to_bits() {
                        return Err(Error::AmbiguousOrder(target));
                    }
                }
            }
        }
        Ok(())
    };
    match *ids {
        [a, b] => compare(&[b, a]),
        [a, b, c] => {
            for order in [[a, c, b], [b, a, c], [b, c, a], [c, a, b], [c, b, a]] {
                compare(&order)?;
            }
            Ok(())
        }
        _ => Err(Error::AmbiguousOrder(target)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_even_one_rounding_bit_of_order_dependence() {
        use crabgen_worldgen::beardifier::Adjustment;

        let target = [-1, 0];
        let sample = |offsets: [i32; 3]| {
            let mut inputs = Inputs::new(target).unwrap();
            for dx in offsets {
                let p = [-16 + dx, -64, 0];
                inputs
                    .piece(p, p)
                    .unwrap()
                    .unwrap()
                    .rigid(Adjustment::Bury, 0);
            }
            inputs
        };
        // At the very first block this sums 1, 2/3 and 1/3 in f32.
        let first = sample([0, 2, 4]);
        let result = verify(target, &["a", "b"], &first, |order| {
            assert_eq!(order, ["b", "a"]);
            Ok(sample([4, 0, 2]))
        });
        assert!(matches!(result, Err(Error::AmbiguousOrder(at)) if at == target));
    }

    #[test]
    fn bound_work_and_visit_every_permutation() {
        let target = [-1, 0];
        let names = BTreeSet::from(["a", "b", "c", "d"]);
        assert!(matches!(
            traversal(target, &names, Traversal::Invariant),
            Err(Error::AmbiguousOrder(_))
        ));
        let first = Inputs::new(target).unwrap();
        let visited = std::cell::RefCell::new(BTreeSet::new());
        verify(target, &["a", "b", "c"], &first, |order| {
            let name = order.concat();
            assert_ne!(name, "abc");
            assert!(visited.borrow_mut().insert(name));
            Ok(Inputs::new(target).unwrap())
        })
        .unwrap();
        assert_eq!(visited.into_inner().len(), 5);
    }

    #[test]
    fn mixed_ids_require_a_complete_order() {
        let names = BTreeSet::from(["first", "second"]);
        let at = [0, -1];
        assert!(matches!(
            traversal(at, &names, Traversal::Unique),
            Err(Error::AmbiguousOrder(_))
        ));
        assert_eq!(
            traversal(at, &names, Traversal::Observed(&["second", "first"])).unwrap(),
            ["second", "first"]
        );
        for invalid in [
            &["first"][..],
            &["first", "first"][..],
            &["first", "third"][..],
        ] {
            assert!(matches!(
                traversal(at, &names, Traversal::Observed(invalid)),
                Err(Error::InvalidOrder(_))
            ));
        }
    }
}

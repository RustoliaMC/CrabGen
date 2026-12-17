//! `StructureSet` retries in descriptor order after removing a failed draw.
use super::Error;
use crate::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};

/// An ordered, nonempty set of positive-weight structure choices.
#[derive(Debug)]
pub struct Choices<T> {
    entries: Vec<(i32, T)>,
    total: i32,
}

impl<T> Choices<T> {
    /// Validate entries in their registry order.
    ///
    /// # Errors
    /// Rejects empty sets, nonpositive weights and totals above `i32::MAX`.
    pub fn new(entries: Vec<(i32, T)>) -> Result<Self, Error> {
        if entries.is_empty() {
            return Err(Error::Field("structures"));
        }
        let mut total = 0_i32;
        for &(weight, _) in &entries {
            if weight < 1 {
                return Err(Error::Field("weight"));
            }
            total = total.checked_add(weight).ok_or(Error::Field("weight"))?;
        }
        Ok(Self { entries, total })
    }

    /// Try a single candidate directly. Otherwise draw without replacement,
    /// preserving the order of rejected entries' neighbors. Each attempt
    /// manages its own independent layout stream.
    ///
    /// # Errors
    /// Stops immediately on a failed draw or an error from the candidate.
    pub fn try_select<U, E: From<InvalidBound>>(
        &self,
        seed: i64,
        [cx, cz]: [i32; 2],
        mut attempt: impl FnMut(&T) -> Result<Option<U>, E>,
    ) -> Result<Option<U>, E> {
        if let [(_, entry)] = self.entries.as_slice() {
            return attempt(entry);
        }
        let mut random = WorldgenRandom::new(LegacyRandom::new(0));
        random.set_large_feature_seed(seed, cx, cz);
        let mut remaining: Vec<_> = self.entries.iter().collect();
        let mut total = self.total;
        while !remaining.is_empty() {
            let mut roll = random.next_int_bound(total)?;
            let index = remaining
                .iter()
                .position(|(weight, _)| {
                    roll -= weight;
                    roll < 0
                })
                .ok_or(InvalidBound(total))?;
            // Removing by swapping would alter the intervals of later rolls.
            let (weight, entry) = remaining.remove(index);
            if let Some(result) = attempt(entry)? {
                return Ok(Some(result));
            }
            total -= weight;
        }
        Ok(None)
    }
}

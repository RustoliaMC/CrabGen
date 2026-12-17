//! Evaluate only marked patch mushrooms. Other decorators may deliberately
//! leave an unmarked mushroom on a bright surface.

use super::{
    Change, DOWN, Error, Kind, Overlay, Pass, Pos, Rules, SHAPES, StateId, Trace, Transition, add,
};

#[cfg(test)]
mod tests;

/// Support predicates verified in the 26.3 placement and shape controls.
#[derive(Debug, Clone, Copy)]
pub(super) enum Support {
    Override,
    Solid,
    Invalid,
    Unknown,
}

impl Support {
    pub(super) fn of(name: &str) -> Self {
        match name {
            "minecraft:podzol" => Self::Override,
            "minecraft:packed_ice"
            | "minecraft:stone"
            | "minecraft:grass_block"
            | "minecraft:spruce_log" => Self::Solid,
            "minecraft:ice" => Self::Invalid,
            _ => Self::Unknown,
        }
    }
}

impl Rules {
    /// Survival on a verified support at the maximum of sky and block light,
    /// without weather or time attenuation. Unknown supports and invalid
    /// light return `None` so callers can preserve the pending work.
    #[must_use]
    pub fn mushroom_survives(&self, support: StateId, raw_light: u8) -> Option<bool> {
        if raw_light > 15 {
            return None;
        }
        match self.supports.get(usize::from(support.get()))? {
            Support::Override => Some(true),
            Support::Solid => Some(raw_light < 13),
            Support::Invalid => Some(false),
            Support::Unknown => None,
        }
    }

    /// Plan [`Self::transition`] with final raw brightness for marked
    /// mushrooms. `raw_light` supplies the maximum sky and block light at
    /// an absolute block position on the same immutable neighborhood.
    /// Revalidate all light dependencies along with the block snapshots.
    ///
    /// # Errors
    /// Returns the input errors of [`Self::transition`]. A sampled light level above
    /// 15 returns [`Error::Brightness`]. Unavailable light returns [`Error::Missing`].
    /// Unknown support returns [`Error::Deferred`].
    pub fn transition_with_light(
        &self,
        chunk: [i32; 2],
        marks: &[Vec<u16>; 24],
        read: impl FnMut(Pos) -> Option<StateId>,
        pending: impl FnMut(Kind, Pos) -> bool,
        mut raw_light: impl FnMut(Pos) -> Option<u8>,
    ) -> Result<Transition, Error> {
        let overlay = Overlay {
            raw_light: Some(&mut raw_light),
            ..Overlay::default()
        };
        self.evaluate(chunk, marks, read, pending, &mut (), Some(overlay))
    }
}

impl<R, P, T> Pass<'_, R, P, T>
where
    R: FnMut(Pos) -> Option<StateId>,
    P: FnMut(Kind, Pos) -> bool,
    T: Trace,
{
    pub(super) fn mushroom(&mut self, pos: Pos, before: StateId) -> Result<(), Error> {
        let Some(overlay) = &self.overlay else {
            return Err(Error::Deferred(pos));
        };
        if overlay.raw_light.is_none() {
            return Err(Error::Deferred(pos));
        }
        // Shape evaluation still reads every neighbor after the first
        // failed check. Support and light are immutable across the six faces.
        let below = add(pos, DOWN);
        let mut survives = true;
        let mut light = None;
        for face in SHAPES {
            self.neighbor(add(pos, face))?;
            if !survives {
                continue;
            }
            self.trace.read(below);
            let support = self.lookup(below)?.0;
            let kind = self
                .rules
                .supports
                .get(usize::from(support.get()))
                .ok_or(Error::Registry)?;
            if matches!(kind, Support::Override) {
                continue;
            }
            let raw = if let Some(value) = light {
                value
            } else {
                let sample = self
                    .overlay
                    .as_mut()
                    .and_then(|o| o.raw_light.as_mut())
                    .ok_or(Error::Deferred(pos))?;
                let value = sample(pos).ok_or(Error::Missing(pos))?;
                if value > 15 {
                    return Err(Error::Brightness {
                        position: pos,
                        value,
                    });
                }
                light = Some(value);
                value
            };
            survives = self
                .rules
                .mushroom_survives(support, raw)
                .ok_or(Error::Deferred(pos))?;
        }
        if survives {
            return Ok(());
        }
        // Java uses flags 276, including the known-shape flag (16).
        // There is no recursive shape callback or scheduled tick.
        let change = Change {
            position: pos,
            before,
            after: self.rules.air,
        };
        let overlay = self.overlay.as_mut().ok_or(Error::Deferred(pos))?;
        overlay.replacements.insert(pos, change.after);
        overlay.changes.push(change);
        self.trace.change(change);
        Ok(())
    }
}

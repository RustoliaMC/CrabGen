//! Apply optional linked starts at their registry slots.
use super::{Error, FOSSIL, Generated, NetherRuins, PORTAL, pieces, validate};
use crate::{
    nether_features::Window,
    ores::OreWorld,
    template_blocks::{Effect, Error as PlacementError},
    template_entities,
};
use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};

impl NetherRuins<'_> {
    /// Place the linked starts for one of [`FOSSIL`] or [`PORTAL`].
    /// The caller supplies the already seeded structure-slot stream.
    /// Returns whether any linked starts existed including terrain-only links.
    ///
    /// # Errors
    /// Rejects an unrelated structure, incomplete window or unsupported
    /// template effect. Earlier writes and draws remain visible.
    pub fn place_linked(
        &self,
        world: &mut Window<'_>,
        id: &str,
        starts: &[Generated],
        random: &mut WorldgenRandom<Xoroshiro>,
    ) -> Result<bool, Error> {
        let center = world.center();
        validate(center)?;
        if !matches!(id, FOSSIL | PORTAL) {
            return Err(Error::Field("Nether ruin structure"));
        }
        let linked = pieces::linked(center, starts, id);
        for start in &linked {
            self.place(world, center, start, random, |world, effect| {
                self.effect(world, effect)
            })?;
        }
        Ok(!linked.is_empty())
    }

    pub(super) fn place<W: OreWorld>(
        &self,
        world: &mut W,
        center: [i32; 2],
        start: &Generated,
        random: &mut WorldgenRandom<Xoroshiro>,
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), PlacementError>,
    ) -> Result<(), Error> {
        // The shared template shape pass uses Overworld delays. Fast lava
        // requests ten ticks here before the protochunk stores delay zero.
        let emit = |world: &mut W, mut effect: Effect| {
            if let Effect::FluidTick { state, delay, .. } = &mut effect
                && *state == self.lava
            {
                *delay = 10;
            }
            sink(world, effect)
        };
        match start.structure() {
            FOSSIL => self.place_fossil(world, center, start, random, emit),
            PORTAL => Ok(self
                .portal_blocks
                .place_with(world, center, start, random, emit)?),
            _ => Err(Error::Field("Nether ruin structure")),
        }
    }

    fn effect(&self, world: &mut Window<'_>, effect: Effect) -> Result<(), PlacementError> {
        match effect {
            Effect::BlockEntity { at, state, nbt } => {
                let fields = template_entities::block(self.source.blocks(), at, state, Some(*nbt))?
                    .ok_or(PlacementError::Effect(at))?;
                world.set_block_entity(at, fields)?;
            }
            Effect::FluidTick { at, state, .. } if state == self.lava => world.schedule_lava(at)?,
            Effect::BlockTick { at, state, .. } => world.schedule_block(at, state)?,
            Effect::Changed(_) | Effect::Neighbors { .. } => (),
            _ => return Err(PlacementError::Field("Nether ruin effect")),
        }
        Ok(())
    }
}

//! Shape flags and support tags compiled from the pinned block report.
//! Verify all states against the stock world reader when changing versions.

pub(crate) mod faces;

use super::{BlockRegistry, DataPack, Error, Pos, SimpleWorld, StateId, heightmaps, states};
use crate::spawn::full_top;
use crabgen_data::blocks::BlockState;

pub(super) const CENTER_UP: u32 = 1;
pub(crate) const CENTER_DOWN: u32 = 2;
pub(super) const PICKLE: u32 = 4;
pub(super) const SNOW: u32 = 8;
pub(crate) const STURDY: u32 = 16;
pub(super) const ATTACH: u32 = 256;
pub(super) const DRY: u32 = 1 << 12;
pub(super) const AZALEA: u32 = 1 << 13;
pub(super) const DRIPLEAF: u32 = 1 << 14;
pub(super) const LILY: u32 = 1 << 15;
pub(super) const NO_GRASS: u32 = 1 << 16;
pub(super) const FULL_WATER: u32 = 1 << 17;
pub(super) const MOSS: u32 = 1 << 18;
pub(super) const BASE: u32 = 1 << 19;
const DENY_SNOW: u32 = 1 << 20;
const ALLOW_SNOW: u32 = 1 << 21;
const MOTION: u32 = 1 << 22;

const TAGS: [(&str, u32); 8] = [
    ("supports_dry_vegetation", DRY),
    ("supports_azalea", AZALEA),
    ("supports_small_dripleaf", DRIPLEAF),
    ("supports_lily_pad", LILY),
    ("cannot_support_seagrass", NO_GRASS),
    ("cannot_support_snow_layer", DENY_SNOW),
    ("support_override_snow_layer", ALLOW_SNOW),
    ("blocks_motion_in_heightmap", MOTION),
];

#[derive(Debug, Clone, Copy)]
pub(super) struct Surface {
    pub(super) id: StateId,
    pub(super) info: states::Info,
    pub(super) flags: u32,
    pub(super) moss: u8,
}

impl Surface {
    pub(super) fn has(self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    fn new(state: BlockState<'_>, info: states::Info, mut flags: u32) -> Self {
        let name = state.name().trim_start_matches("minecraft:");
        let has = |key, value| state.properties().any(|p| p == (key, value));
        if flags & DENY_SNOW == 0
            && (flags & ALLOW_SNOW != 0
                || name == "snow" && has("layers", "8")
                || full_top(state, flags & MOTION != 0))
        {
            flags |= SNOW;
        }
        if info.has(states::WATER_SOURCE)
            || name == "water"
                && state
                    .properties()
                    .any(|(k, v)| k == "level" && v.parse::<u8>().is_ok_and(|level| level >= 8))
        {
            flags |= FULL_WATER;
        }
        let mut moss = 0;
        if name == "pale_moss_carpet" {
            flags |= MOSS;
            if has("bottom", "true") {
                flags |= BASE;
            }
            for (i, key) in super::SIDES.into_iter().enumerate() {
                if !has(key, "none") {
                    moss |= 1 << i;
                }
            }
        }
        flags |= faces::classify(name, state, info);
        Self {
            id: state.id(),
            info,
            flags,
            moss,
        }
    }
}

#[derive(Debug)]
pub(super) struct Support(pub(super) Box<[Surface]>);

impl Support {
    pub(super) fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let states = states::States::load(data, blocks)?;
        let tags = TAGS
            .into_iter()
            .map(|(tag, flag)| Ok((heightmaps::tag(data, blocks, tag)?, flag)))
            .collect::<Result<Vec<_>, Error>>()?;
        let mut entries = Vec::with_capacity(blocks.state_count());
        for n in (0..=u16::MAX).take(blocks.state_count()) {
            let id = StateId::new(n);
            let state = blocks.state(id).ok_or(Error::Field("state"))?;
            let mut flags = 0;
            for (names, flag) in &tags {
                if names.contains(state.name()) {
                    flags |= flag;
                }
            }
            entries.push(Surface::new(state, states.get(id)?, flags));
        }
        Ok(Self(entries.into_boxed_slice()))
    }

    pub(super) fn read(&self, world: &impl SimpleWorld, at: Pos) -> Result<Surface, Error> {
        let id = world.block(at).ok_or(Error::Read(at))?;
        self.0
            .get(usize::from(id.get()))
            .copied()
            .ok_or(Error::Read(at))
    }
}

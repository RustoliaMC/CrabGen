//! Block-specific effects of mirroring then rotating a 26.4 state.

use super::{Error, Mirror, Rotation, Transform};
use crabgen_data::blocks::{BlockRegistry, StateId};
use std::borrow::Cow;

const CARDINAL: [&str; 4] = ["north", "east", "south", "west"];

impl Transform {
    /// Resolve the state produced by mirroring, then rotating. Origin and
    /// pivot affect coordinates only. Use this once per palette entry.
    ///
    /// # Errors
    ///
    /// Rejects state IDs outside this registry and transformed properties
    /// that cannot be represented by the 26.4 block registry.
    pub fn state(self, registry: &BlockRegistry, id: StateId) -> Result<StateId, Error> {
        let state = registry.state(id).ok_or(Error::State(id))?;
        let name = state.name();
        if (self.mirror == Mirror::None && self.rotation == Rotation::None)
            || matches!(name, "minecraft:fire" | "minecraft:chorus_plant")
        {
            return Ok(id);
        }

        // Anvils implement rotation but leave their facing alone on mirrors.
        let mut transform = self;
        if matches!(
            name,
            "minecraft:anvil" | "minecraft:chipped_anvil" | "minecraft:damaged_anvil"
        ) {
            transform.mirror = Mirror::None;
        }
        let facing = state
            .properties()
            .find(|(k, _)| *k == "facing")
            .map(|(_, v)| v);
        let mut properties = Vec::with_capacity(state.properties().len());
        for (key, value) in state.properties() {
            let adjusted = transform.property(key, value, facing)?;
            // Fences, walls, vines and similar blocks use direction as the
            // property name. Preserve the corresponding connection value.
            properties.push((transform.direction(key), adjusted));
        }
        Ok(registry.state_id(name, properties)?)
    }

    fn direction(self, value: &str) -> &str {
        let Some(i) = CARDINAL.iter().position(|&d| d == value) else {
            return value;
        };
        let reflected = match self.mirror {
            Mirror::None => i,
            Mirror::LeftRight => 6 - i,
            Mirror::FrontBack => 4 - i,
        };
        CARDINAL[(reflected + self.rotation.turns()) % 4]
    }

    fn property<'a>(
        self,
        key: &str,
        value: &'a str,
        facing: Option<&str>,
    ) -> Result<Cow<'a, str>, Error> {
        let result = match key {
            "axis" if self.rotation.turns() % 2 == 1 => match value {
                "x" => "z",
                "z" => "x",
                _ => value,
            },
            "facing" => self.direction(value),
            "hinge" if self.mirror != Mirror::None => match value {
                "left" => "right",
                "right" => "left",
                _ => return Err(Error::Field("hinge")),
            },
            "shape" => return self.shape(value, facing),
            "orientation" => {
                let (front, top) = value.split_once('_').ok_or(Error::Field("orientation"))?;
                return Ok(Cow::Owned(format!(
                    "{}_{}",
                    self.direction(front),
                    self.direction(top)
                )));
            }
            "rotation" => {
                let n = value
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n < 16)
                    .ok_or(Error::Field("rotation"))?;
                let reflected = match self.mirror {
                    Mirror::None => n,
                    Mirror::LeftRight => 24 - n,
                    Mirror::FrontBack => 16 - n,
                };
                let angle = (reflected + self.rotation.turns() * 4) % 16;
                return Ok(Cow::Owned(angle.to_string()));
            }
            _ => value,
        };
        Ok(Cow::Borrowed(result))
    }

    fn shape<'a>(self, value: &'a str, facing: Option<&str>) -> Result<Cow<'a, str>, Error> {
        if let Some(facing) = facing {
            return Ok(Cow::Borrowed(stairs(value, facing, self.mirror)));
        }
        // Rail shapes encode both directions in a canonical order.
        if let Some(slope) = value.strip_prefix("ascending_") {
            return Ok(Cow::Owned(format!("ascending_{}", self.direction(slope))));
        }
        let (a, b) = value.split_once('_').ok_or(Error::Field("shape"))?;
        let (a, b) = (self.direction(a), self.direction(b));
        Ok(match (a, b) {
            ("north", "south") | ("south", "north") => Cow::Borrowed("north_south"),
            ("east", "west") | ("west", "east") => Cow::Borrowed("east_west"),
            ("north" | "south", "east" | "west") => Cow::Owned(format!("{a}_{b}")),
            ("east" | "west", "north" | "south") => Cow::Owned(format!("{b}_{a}")),
            _ => return Err(Error::Field("shape")),
        })
    }
}

// The two mirrors have different inner-corner behavior. A generic handedness
// swap would also change stairs whose facing is parallel to the mirror plane.
fn stairs<'a>(shape: &'a str, facing: &str, mirror: Mirror) -> &'a str {
    match (mirror, facing, shape) {
        (Mirror::LeftRight, "north" | "south", "inner_left") => "inner_right",
        (Mirror::LeftRight, "north" | "south", "inner_right") => "inner_left",
        (Mirror::LeftRight, "north" | "south", "outer_left")
        | (Mirror::FrontBack, "east" | "west", "outer_left") => "outer_right",
        (Mirror::LeftRight, "north" | "south", "outer_right")
        | (Mirror::FrontBack, "east" | "west", "outer_right") => "outer_left",
        _ => shape,
    }
}

//! A static world border stored per dimension.
use super::Error;
use crabgen_nbt::{Compound, Tag};

/// Relative paths in Overworld, Nether and End order.
pub const BORDERS: [&str; 3] = [
    "dimensions/minecraft/overworld/data/minecraft/world_border.dat",
    "dimensions/minecraft/the_nether/data/minecraft/world_border.dat",
    "dimensions/minecraft/the_end/data/minecraft/world_border.dat",
];

const LIMIT: f64 = 29_999_984.0;

/// Validated stationary square, measured in a dimension's own blocks.
/// The center may have fractional X and Z coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldBorder {
    center: [f64; 2],
    size: f64,
    damage_per_block: f64,
    safe_zone: f64,
    warning_blocks: i32,
    warning_time: i32,
}

// Constructors accept finite numbers only, so equality is reflexive.
impl Eq for WorldBorder {}

impl Default for WorldBorder {
    fn default() -> Self {
        Self {
            center: [0.0; 2],
            size: LIMIT * 2.0,
            damage_per_block: 0.2,
            safe_zone: 5.0,
            warning_blocks: 5,
            warning_time: 300,
        }
    }
}

impl WorldBorder {
    /// Create a fixed world border using stock damage and warning settings.
    ///
    /// # Errors
    ///
    /// Rejects nonfinite numbers, a center beyond ±29,999,984 blocks and
    /// sizes outside 1 to 59,999,968 blocks.
    pub fn new(center: [f64; 2], size: f64) -> Result<Self, Error> {
        if !center.iter().all(|v| (-LIMIT..=LIMIT).contains(v)) {
            return Err(Error::BorderCenter);
        }
        if !(1.0..=2.0 * LIMIT).contains(&size) {
            return Err(Error::BorderSize);
        }
        Ok(Self {
            center: center.map(canonical),
            size,
            ..Self::default()
        })
    }

    /// Configure the damage per block beyond the safe distance.
    ///
    /// # Errors
    ///
    /// Rejects negative or nonfinite values.
    pub fn with_damage(mut self, damage_per_block: f64, safe_zone: f64) -> Result<Self, Error> {
        if ![damage_per_block, safe_zone]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0)
        {
            return Err(Error::BorderDamage);
        }
        self.damage_per_block = canonical(damage_per_block);
        self.safe_zone = canonical(safe_zone);
        Ok(self)
    }

    /// Configure the warning distance in blocks and warning time in ticks.
    ///
    /// # Errors
    ///
    /// Rejects negative distances or times.
    pub const fn with_warning(mut self, blocks: i32, ticks: i32) -> Result<Self, Error> {
        if blocks < 0 || ticks < 0 {
            return Err(Error::BorderWarning);
        }
        self.warning_blocks = blocks;
        self.warning_time = ticks;
        Ok(self)
    }

    /// Center X and Z.
    #[must_use]
    pub const fn center(self) -> [f64; 2] {
        self.center
    }

    /// Full side length in blocks.
    #[must_use]
    pub const fn size(self) -> f64 {
        self.size
    }

    /// Damage applied per block beyond the safe zone.
    #[must_use]
    pub const fn damage_per_block(self) -> f64 {
        self.damage_per_block
    }

    /// Number of blocks outside the border before damage begins.
    #[must_use]
    pub const fn safe_zone(self) -> f64 {
        self.safe_zone
    }

    /// Warning distance in blocks.
    #[must_use]
    pub const fn warning_blocks(self) -> i32 {
        self.warning_blocks
    }

    /// Warning time in ticks.
    #[must_use]
    pub const fn warning_time(self) -> i32 {
        self.warning_time
    }

    /// Stock block position test with the global limits applied. Lower
    /// coordinates are inclusive and upper coordinates are exclusive.
    #[must_use]
    pub fn contains(self, at: [i32; 2]) -> bool {
        let half = self.size / 2.0;
        self.center.into_iter().zip(at).all(|(origin, coordinate)| {
            let range = (origin - half).max(-LIMIT)..(origin + half).min(LIMIT);
            range.contains(&f64::from(coordinate))
        })
    }

    pub(super) fn data(self) -> Compound {
        Compound::from([
            ("center_x".into(), Tag::Double(self.center[0])),
            ("center_z".into(), Tag::Double(self.center[1])),
            ("size".into(), Tag::Double(self.size)),
            ("lerp_time".into(), Tag::Long(0)),
            ("lerp_target".into(), Tag::Double(self.size)),
            (
                "damage_per_block".into(),
                Tag::Double(self.damage_per_block),
            ),
            ("safe_zone".into(), Tag::Double(self.safe_zone)),
            ("warning_blocks".into(), Tag::Int(self.warning_blocks)),
            ("warning_time".into(), Tag::Int(self.warning_time)),
        ])
    }
}

// Ensure equivalent requests also produce identical gzip input bytes.
fn canonical(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}

//! Quantized trigonometry and clipping against the target chunk.

use super::CarvingMask;
use std::sync::LazyLock;

/// The 26.3 Mth lookup truncates a signed phase. The 26.4 table
/// rounds the absolute angle and explicitly corrects cardinal values.
#[derive(Debug, Clone, Copy)]
pub(super) enum Angles {
    Truncated,
    Nearest,
}

impl Angles {
    pub(super) fn for_data(data: &crabgen_data::DataPack) -> Self {
        if data.version() == "26.3" {
            Self::Truncated
        } else {
            Self::Nearest
        }
    }

    pub(super) fn sin(self, angle: f32) -> f32 {
        match self {
            Self::Truncated => truncated(angle, 0.0),
            Self::Nearest => sin(angle),
        }
    }

    pub(super) fn cos(self, angle: f32) -> f32 {
        match self {
            Self::Truncated => truncated(angle, 16384.0),
            Self::Nearest => cos(angle),
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Java truncates the phase toward zero before masking"
)]
fn truncated(angle: f32, phase: f64) -> f32 {
    let index = (f64::from(angle) * SCALE + phase) as i64;
    let index = (index & 65535).cast_unsigned() as usize;
    // sin(pi) is the only cardinal whose single-precision value changed.
    if index == 32768 {
        1.224_646_9e-16
    } else {
        SINE[index]
    }
}

// Mth builds this table from double-precision sine, then explicitly
// corrects all four cardinal values. See the complete-table JVM test.
const SCALE: f64 = 65_536.0 / std::f64::consts::TAU;

#[expect(
    clippy::cast_possible_truncation,
    reason = "Mth stores each table element as float"
)]
pub(super) static SINE: LazyLock<Box<[f32]>> = LazyLock::new(|| {
    let mut table: Box<[_]> = (0..65536)
        .map(|i| (f64::from(i) / SCALE).sin() as f32)
        .collect();
    table[0] = 0.0;
    table[16384] = 1.0;
    table[32768] = 0.0;
    table[49152] = -1.0;
    table
});

#[expect(
    clippy::cast_possible_truncation,
    reason = "round the nonnegative phase to the nearest table entry"
)]
fn lookup(angle: f32, phase: f64) -> f32 {
    let index = (f64::from(angle.abs()) * SCALE + phase + 0.5) as i64;
    SINE[(index & 65535).cast_unsigned() as usize]
}

/// Quantized sine of an angle in radians.
#[must_use]
pub fn sin(angle: f32) -> f32 {
    let value = lookup(angle, 0.0);
    if angle < 0.0 { -value } else { value }
}

/// Quantized cosine of an angle in radians.
#[must_use]
pub fn cos(angle: f32) -> f32 {
    lookup(angle, 16384.0)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "block bounds are floored before clipping to the chunk"
)]
fn floor(n: f64) -> i32 {
    n.floor() as i32
}

impl CarvingMask {
    pub(super) fn reachable(&self, [x, _, z]: [f64; 3], remaining: i32, thickness: f32) -> bool {
        let dx = x - f64::from(self.origin[0] + 8);
        let dz = z - f64::from(self.origin[1] + 8);
        let length = f64::from(remaining);
        let radius = f64::from(thickness + 2.0 + 16.0);
        dx * dx + dz * dz - length * length <= radius * radius
    }

    pub(super) fn ellipsoid(
        &mut self,
        [x, y, z]: [f64; 3],
        horizontal: f64,
        vertical: f64,
        inside: impl Fn(f64, f64, f64, i32) -> bool,
    ) {
        let [x0, z0] = self.origin;
        let reach = 16.0 + horizontal * 2.0;
        if (x - f64::from(x0 + 8)).abs() > reach || (z - f64::from(z0 + 8)).abs() > reach {
            return;
        }
        let column_range = |center: f64, origin: i32| {
            let low = floor(center - horizontal).saturating_sub(1).max(origin);
            let high = floor(center + horizontal).min(origin + 15);
            low..=high
        };
        // The generator's lower bound is exclusive. The upper seven
        // blocks are excluded in fresh chunks of either profile.
        let low = floor(y - vertical).max(self.limits[0]);
        let high = floor(y + vertical).saturating_add(1).min(self.limits[1]);
        let zs = column_range(z, z0);
        for bx in column_range(x, x0) {
            let dx = (f64::from(bx) + 0.5 - x) / horizontal;
            for bz in zs.clone() {
                let dz = (f64::from(bz) + 0.5 - z) / horizontal;
                if dx * dx + dz * dz >= 1.0 {
                    continue;
                }
                let column = ((bx - x0) * 16 + bz - z0).cast_unsigned() as usize;
                for by in (low..=high).rev() {
                    // Unlike the horizontal axes the vertical center is Y - 0.5.
                    let dy = (f64::from(by) - 0.5 - y) / vertical;
                    if inside(dx, dy, dz, by) {
                        let bit = (by + 64).cast_unsigned() as usize;
                        self.columns[column][bit >> 6] |= 1_u64 << (bit & 63);
                        self.empty = false;
                    }
                }
            }
        }
    }
}

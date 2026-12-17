//! The world stream draws the ring coordinates and forks once per search.

use super::{Error, LegacyRandom, RandomSource};
use crate::placement::Rings;
use std::f64::consts::{PI, TAU};

pub(super) fn generate(
    seed: i64,
    settings: &Rings,
    mut search: impl FnMut([i32; 2], &mut LegacyRandom) -> Result<[i32; 2], Error>,
) -> Result<Vec<[i32; 2]>, Error> {
    let mut positions = Vec::new();
    let distance = settings.distance;
    let mut spread = settings.spread;
    if (distance, spread, settings.count) != (32, 3, 128) {
        return Err(Error::Field("concentric_rings"));
    }
    let mut random = LegacyRandom::new(seed);
    let mut angle = random.next_double() * PI * 2.0;
    let mut ring = 0;
    let mut index = 0;
    for i in 0..settings.count {
        let radius = f64::from(4 * distance + distance * ring * 6)
            + (random.next_double() - 0.5) * (f64::from(distance) * 2.5);
        let pos = [rounded(angle.cos() * radius), rounded(angle.sin() * radius)];
        positions.push(search(pos, &mut random.fork())?);
        angle += TAU / f64::from(spread);
        index += 1;
        if index == spread {
            ring += 1;
            index = 0;
            spread += 2 * spread / (ring + 1);
            spread = spread.min(settings.count - i);
            angle += random.next_double() * PI * 2.0;
        }
    }
    Ok(positions)
}

// With the pinned ring count and distance both coordinates fit in an i32.
// Java Math.round chooses the larger integer at a half, even below zero.
#[expect(clippy::cast_possible_truncation, reason = "bounded 26.4 rings")]
fn rounded(n: f64) -> i32 {
    let low = n.floor();
    (low + f64::from(n - low >= 0.5)) as i32
}

pub(super) fn relocate(
    [x, z]: [i32; 2],
    random: &mut LegacyRandom,
    mut preferred: impl FnMut([i32; 3]) -> bool,
) -> Result<[i32; 2], Error> {
    let mut target = [x, z];
    let mut count = 0;
    // The resolver sees block positions corresponding to quarts. Iterate
    // X fastest over the 112-block radius and reservoir-sample matching
    // quarts. The first match needs no random draw.
    for dz in -28..=28 {
        for dx in -28..=28 {
            let bx = x * 16 + 8 + dx * 4;
            let bz = z * 16 + 8 + dz * 4;
            if preferred([bx, 0, bz]) {
                count += 1;
                if count == 1 || random.next_int_bound(count)? == 0 {
                    target = [bx >> 4, bz >> 4];
                }
            }
        }
    }
    Ok(target)
}

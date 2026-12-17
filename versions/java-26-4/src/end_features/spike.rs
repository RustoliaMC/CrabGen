//! World-seeded End spikes and their two guarded crystal cages.
use super::{Entity, Error, Features, OreWorld, Pos, Random, RandomSource, Window};
use crabgen_worldgen::random::LegacyRandom;

#[derive(Debug, Clone, Copy)]
pub(super) struct Spike {
    center: [i32; 2],
    height: i32,
    radius: i32,
    guarded: bool,
}

// Floor the Cartesian points at radius 42 and angles 2 * (-pi + k*pi/10).
// The tiny negative sine of -pi puts the west center one block north of Z=0.
const CENTERS: [[i32; 2]; 10] = [
    [42, 0],
    [33, 24],
    [12, 39],
    [-13, 39],
    [-34, 24],
    [-42, -1],
    [-34, -25],
    [-13, -40],
    [12, -40],
    [33, -25],
];

pub(super) fn layout(seed: i64) -> Result<[Spike; 10], Error> {
    let key = LegacyRandom::new(seed).next_long() & 0xffff;
    let mut random = LegacyRandom::new(key);
    let mut order = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
    for n in (2..=10).rev() {
        let index = random.next_int_bound(n)?.cast_unsigned() as usize;
        order.swap((n - 1).cast_unsigned() as usize, index);
    }
    Ok(std::array::from_fn(|i| {
        let rank = order[i];
        Spike {
            center: CENTERS[i],
            height: 76 + 3 * rank,
            radius: 2 + rank / 3,
            guarded: matches!(rank, 1 | 2),
        }
    }))
}

impl Features<'_> {
    pub(super) fn spikes(
        &self,
        world: &mut Window<'_>,
        at: Pos,
        random: &mut Random,
    ) -> Result<(), Error> {
        for spike in self.spikes {
            let [x, z] = spike.center;
            if x >> 4 != at[0] >> 4 || z >> 4 != at[2] >> 4 {
                continue;
            }
            let r = spike.radius;
            let top = spike.height;
            for dz in -r..=r {
                for y in 0..=top + 10 {
                    for dx in -r..=r {
                        let state = if dx * dx + dz * dz <= r * r + 1 && y < top {
                            self.palette.obsidian
                        } else if y > 65 {
                            self.palette.air
                        } else {
                            continue;
                        };
                        world.set_block([x + dx, y, z + dz], state)?;
                    }
                }
            }
            if spike.guarded {
                self.cage(world, [x, top, z])?;
            }
            let at = [x, top + 1, z];
            world.spawn(Entity::Crystal {
                at,
                yaw: random.next_float() * 360.0,
            })?;
            world.set_block([x, top, z], self.palette.bedrock)?;
            world.set_block(at, self.palette.fire)?;
        }
        Ok(())
    }

    fn cage(&self, world: &mut Window<'_>, [x, y, z]: Pos) -> Result<(), Error> {
        for dx in -2_i32..=2 {
            for dz in -2_i32..=2 {
                for dy in 0..=3 {
                    let along_z = dx.abs() == 2 || dy == 3;
                    let along_x = dz.abs() == 2 || dy == 3;
                    if !along_z && !along_x {
                        continue;
                    }
                    let mask = usize::from(along_z && dz != -2)
                        | (usize::from(along_x && dx != 2) << 1)
                        | (usize::from(along_z && dz != 2) << 2)
                        | (usize::from(along_x && dx != -2) << 3);
                    world.set_block([x + dx, y + dy, z + dz], self.palette.bars[mask])?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_rank_occurs_once_and_only_two_crystals_are_guarded() {
        for seed in [0, 12_345, i64::MIN, i64::MAX] {
            let mut spikes = layout(seed).unwrap();
            spikes.sort_unstable_by_key(|spike| spike.height);
            for (rank, spike) in (0..10).zip(spikes) {
                assert_eq!(spike.height, 76 + rank * 3);
                assert_eq!(spike.radius, 2 + rank / 3);
                assert_eq!(spike.guarded, matches!(rank, 1 | 2));
            }
        }
    }
}

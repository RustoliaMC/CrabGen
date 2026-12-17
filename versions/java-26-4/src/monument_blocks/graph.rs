//! Room connections and the owner-seeded interior plan.

use super::{Error, Pos, RandomSource, WorldgenRandom};
use crabgen_worldgen::random::LegacyRandom;

type Stream = WorldgenRandom<LegacyRandom>;

// Face numbers follow the block direction encoding. Local north advances
// into the building along positive Z. The two low layers have 5 by 4 rooms,
// the top just 3 by 2, all using a stride of 25.
pub(super) const DOWN: u8 = 1;
pub(super) const UP: u8 = 2;
pub(super) const NORTH: u8 = 4;
pub(super) const SOUTH: u8 = 8;
pub(super) const WEST: u8 = 16;
pub(super) const EAST: u8 = 32;
const SOURCE: usize = 2;
const OFFSETS: [isize; 6] = [-25, 25, 5, -5, -1, 1];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Entry,
    Core,
    WideTall,
    DeepTall,
    Deep,
    Wide,
    Tall,
    Sponge,
    Simple(i32),
    Wing(bool),
    Penthouse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Room {
    pub origin: Pos,
    pub size: Pos,
    pub cell: usize,
    pub kind: Kind,
}

impl Room {
    fn grid(cell: usize, kind: Kind) -> Result<Self, Error> {
        let index = i32::try_from(cell).map_err(|_| Error::Field("room"))?;
        let size = match kind {
            Kind::Core => [16, 8, 16],
            Kind::WideTall => [16, 8, 8],
            Kind::DeepTall => [8, 8, 16],
            Kind::Deep => [8, 4, 16],
            Kind::Wide => [16, 4, 8],
            Kind::Tall => [8, 8, 8],
            _ => [8, 4, 8],
        };
        Ok(Self {
            origin: [9 + index % 5 * 8, index / 25 * 4, 22 + index / 5 % 5 * 8],
            size,
            cell,
            kind,
        })
    }

    fn wing(x: i32, design: bool) -> Self {
        Self {
            origin: [x, 1, 1],
            size: [23, 8, 21],
            cell: 0,
            kind: Kind::Wing(design),
        }
    }
}

pub(super) struct Plan {
    pub doors: [u8; 75],
    pub rooms: Vec<Room>,
}

fn active(i: usize) -> bool {
    matches!(i,0..=19 | 25..=44 | 51..=53 | 56..=58)
}

pub(super) fn has_ceiling(i: usize) -> bool {
    !active(i + 25) && i != 52
}

fn links(i: usize) -> u8 {
    let mut mask = 0;
    for (direction, offset) in OFFSETS.into_iter().enumerate() {
        if let Some(j) = i.checked_add_signed(offset)
            && active(j)
            && (direction < 4 || i / 5 == j / 5)
        {
            mask |= 1 << direction;
        }
    }
    mask
}

fn reaches_entry(doors: &[u8; 75], i: usize, visited: &mut u128) -> bool {
    if i == SOURCE {
        return true;
    }
    *visited |= 1 << i;
    for (direction, offset) in OFFSETS.into_iter().enumerate() {
        if doors[i] & (1 << direction) == 0 {
            continue;
        }
        let j = i.wrapping_add_signed(offset);
        if *visited & (1 << j) == 0 && reaches_entry(doors, j, visited) {
            return true;
        }
    }
    false
}

fn draw(random: &mut Stream, bound: i32) -> Result<usize, Error> {
    usize::try_from(random.next_int_bound(bound)?).map_err(|_| Error::Field("room draw"))
}

fn prune(order: &[usize], random: &mut Stream) -> Result<[u8; 75], Error> {
    let mut doors = [0; 75];
    for &i in order {
        doors[i] = links(i);
    }
    for &i in order {
        let mut removed = 0;
        for _ in 0..5 {
            let direction = draw(random, 6)?;
            let mask = 1 << direction;
            if doors[i] & mask == 0 {
                continue;
            }
            let j = i.wrapping_add_signed(OFFSETS[direction]);
            let reverse = 1 << (direction ^ 1);
            doors[i] ^= mask;
            doors[j] ^= reverse;
            if reaches_entry(&doors, i, &mut 0) && reaches_entry(&doors, j, &mut 0) {
                removed += 1;
                if removed == 2 {
                    break;
                }
            } else {
                doors[i] |= mask;
                doors[j] |= reverse;
            }
        }
    }
    // Each exterior connector is a leaf. Removing its only edge would
    // always fail the reachability test and cost exactly one direction draw.
    doors[25] |= SOUTH;
    doors[29] |= SOUTH;
    doors[52] |= UP;
    Ok(doors)
}

fn fit(
    i: usize,
    doors: &[u8; 75],
    used: &mut [bool; 75],
    random: &mut Stream,
) -> Result<Kind, Error> {
    used[i] = true;
    let free = |cell: usize, mask: u8, offset: usize| {
        doors[cell] & mask != 0 && used.get(cell + offset) == Some(&false)
    };
    let wide = free(i, EAST, 1);
    let deep = free(i, NORTH, 5);
    let tall = free(i, UP, 25);
    let kind = if wide && tall && free(i + 1, UP, 25) {
        used[i + 1] = true;
        used[i + 25] = true;
        used[i + 26] = true;
        Kind::WideTall
    } else if deep && tall && free(i + 5, UP, 25) {
        used[i + 5] = true;
        used[i + 25] = true;
        used[i + 30] = true;
        Kind::DeepTall
    } else if deep {
        used[i + 5] = true;
        Kind::Deep
    } else if wide {
        used[i + 1] = true;
        Kind::Wide
    } else if tall {
        used[i + 25] = true;
        Kind::Tall
    } else if doors[i] & !DOWN == 0 {
        Kind::Sponge
    } else {
        Kind::Simple(random.next_int_bound(3)?)
    };
    Ok(kind)
}

impl Plan {
    pub(super) fn new(seed: i64, [x, z]: [i32; 2]) -> Result<Self, Error> {
        let mut random = WorldgenRandom::new(LegacyRandom::new(0));
        random.set_large_feature_seed(seed, x, z);
        // Loading a start consumes the orientation draw before retaining
        // the direction from its NBT.
        random.next_int_bound(4)?;
        let core = 10 + draw(&mut random, 4)?;
        let mut order: Vec<_> = (0..75).filter(|&i| active(i)).collect();
        for end in (1..order.len()).rev() {
            let bound = i32::try_from(end + 1).map_err(|_| Error::Field("room index"))?;
            let j = draw(&mut random, bound)?;
            order.swap(end, j);
        }
        let doors = prune(&order, &mut random)?;
        let mut rooms = vec![
            Room::grid(SOURCE, Kind::Entry)?,
            Room::grid(core, Kind::Core)?,
        ];
        let mut used = [false; 75];
        used[SOURCE] = true;
        for offset in [0, 1, 5, 6, 25, 26, 30, 31] {
            used[core + offset] = true;
        }
        for i in order {
            if !used[i] {
                let kind = fit(i, &doors, &mut used, &mut random)?;
                rooms.push(Room::grid(i, kind)?);
            }
        }
        let first = random.next_int() & 1 != 0;
        rooms.extend([
            Room::wing(1, first),
            Room::wing(34, !first),
            Room {
                origin: [22, 13, 22],
                size: [14, 5, 14],
                cell: 0,
                kind: Kind::Penthouse,
            },
        ]);
        Ok(Self { doors, rooms })
    }
}

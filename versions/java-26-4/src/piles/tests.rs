use super::*;
use crate::decoration::{HeightSource, PlacementContext};
use std::{cell::RefCell, collections::BTreeSet};

struct Region<'a> {
    blocks: &'a BlockRegistry,
    origin: Pos,
    ground: &'a str,
    writes: BTreeMap<Pos, StateId>,
    log: RefCell<Vec<String>>,
}

impl Region<'_> {
    fn initial(&self, [x, y, z]: Pos) -> &'static str {
        if !(-64..320).contains(&y) {
            return "void_air";
        }
        let band = (x + 3 * z).rem_euclid(8);
        let dy = y - self.origin[1];
        match (dy, self.ground) {
            (0.., "blocked") => "packed_ice",
            (0, "mixed") => match band {
                0 => "water",
                1 => "fern",
                2 => "snow",
                3 => "cave_air",
                4 => "dirt_path",
                _ => "air",
            },
            (0.., _) => "air",
            (_, "path") => "dirt_path",
            (_, "mixed") if band < 4 => "dirt_path",
            (_, "mixed") => "grass_block",
            (_, "powder") => "powder_snow",
            (_, "leaves") => "spruce_leaves",
            (_, "gaps") if band < 3 => "air",
            (_, "gaps") => "snow_block",
            _ => "stone",
        }
    }

    fn record(&self, kind: &str, [x, y, z]: Pos, state: StateId) {
        self.log
            .borrow_mut()
            .push(format!("{kind} {x} {y} {z} {}", state.get()));
    }
}

impl PlacementContext for Region<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        let state = self
            .writes
            .get(&at)
            .copied()
            .or_else(|| self.blocks.default_state(self.initial(at)))?;
        self.record("read", at, state);
        Some(state)
    }
}

impl OreWorld for Region<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        self.record("write", at, state);
        self.writes.insert(at, state);
        Ok(())
    }
}

#[test]
#[ignore = "requires verified CRABGEN_DATA and CRABGEN_PILES from PileVectors.java"]
fn placed_piles_match_live_reads_writes_and_stream() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let piles = Piles::load(&data, &blocks).unwrap();
    assert!(!piles.supports("minecraft:spruce"));
    let text = std::fs::read_to_string(std::env::var_os("CRABGEN_PILES").unwrap()).unwrap();
    let mut lines = text.lines();
    let mut ids = BTreeSet::new();
    let mut states = BTreeSet::new();
    let (mut trials, mut successes, mut writes, mut reads) = (0, 0, 0, 0);
    while let Some(header) = lines.next() {
        let mut row = header.split_ascii_whitespace();
        assert_eq!(row.next(), Some("attempt"));
        let id = row.next().unwrap();
        ids.insert(id);
        assert!(piles.supports(id));
        let ground = row.next().unwrap();
        let seed = row.next().unwrap().parse().unwrap();
        let prior: usize = row.next().unwrap().parse().unwrap();
        let origin = std::array::from_fn(|_| row.next().unwrap().parse().unwrap());
        assert!(row.next().is_none());
        let mut world = Region {
            origin,
            blocks: &blocks,
            ground,
            writes: BTreeMap::new(),
            log: RefCell::default(),
        };
        let mut random = Random::new(Xoroshiro::new(seed));
        for _ in 0..prior {
            random.next_int();
        }
        let placed = piles.place(&mut world, id, origin, &mut random).unwrap();
        trials += 1;
        successes += usize::from(placed);
        writes += world.writes.len();
        states.extend(world.writes.values().copied());
        for event in world.log.into_inner() {
            reads += usize::from(event.starts_with("read "));
            assert_eq!(event, lines.next().unwrap(), "{header}");
        }
        let result = format!("end {placed} {} {}", random.count(), random.next_long());
        assert_eq!(result, lines.next().unwrap(), "{header}");
    }
    assert_eq!(ids, IDS.into_iter().collect());
    assert_eq!(states.len(), 9);
    assert_eq!(
        (trials, successes, reads, writes),
        (3360, 2520, 82748, 10930)
    );
}

struct Unavailable;

impl PlacementContext for Unavailable {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
}

impl OreWorld for Unavailable {
    fn set_block(&mut self, at: Pos, _: StateId) -> Result<(), ores::Error> {
        Err(ores::Error::Write(at))
    }
}

#[test]
fn minimum_and_invalid_origins_consume_no_draws() {
    let id = "minecraft:pile_snow";
    let piles = Piles {
        providers: BTreeMap::from([(id, Provider::Constant(StateId::new(1)))]),
        path: StateId::new(2),
        states: states::States::from_test_flags(&[states::AIR, 0, 0]),
    };
    let mut random = Random::new(Xoroshiro::new(12345));
    let mut world = Unavailable;
    assert!(
        !piles
            .place(&mut world, id, [0, -60, 0], &mut random)
            .unwrap()
    );
    for at in [[i32::MIN, 0, 0], [0, i32::MAX, 0], [0, 63, i32::MAX - 2]] {
        assert!(matches!(piles.place(&mut world,id,at,&mut random),Err(Error::Origin(p)) if p==at));
    }
    assert!(matches!(
        piles.place(&mut world, "minecraft:oak", [0, 0, 0], &mut random),
        Err(Error::Unknown(_))
    ));
    assert_eq!(random.count(), 0);
    assert!(matches!(
        piles.place(&mut world, id, [0, -59, 0], &mut random),
        Err(Error::Read(_))
    ));
}

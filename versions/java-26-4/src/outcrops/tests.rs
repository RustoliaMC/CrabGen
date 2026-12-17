use super::*;
use crate::decoration::{HeightSource, PlacementContext};
use std::collections::BTreeMap;

struct World<'a> {
    floor: i32,
    ground: &'a str,
    blocks: Option<&'a BlockRegistry>,
    changes: BTreeMap<Pos, StateId>,
    writes: Vec<(Pos, StateId)>,
}

impl PlacementContext for World<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
    fn block(&self, at @ [x, y, z]: Pos) -> Option<StateId> {
        if let Some(&id) = self.changes.get(&at) {
            return Some(id);
        }
        let dy = y - self.floor;
        let name = match self.ground {
            "leaves" if dy <= 0 => "grass_block",
            "leaves" if dy < 4 => "oak_leaves",
            "packed" if dy > 0 => "cave_air",
            "air" => return Some(StateId::new(0)),
            _ if dy > 0 => "air",

            "stone" => "stone",
            "mixed" if dy < 0 && (x + y * 3 + z).rem_euclid(13) == 0 => "stone",
            _ if dy == 0 => "snow_block",
            "snow" => "dirt",
            "packed" => "packed_ice",
            "mixed" => "ice",
            _ => panic!("unknown fixture"),
        };
        if let Some(registry) = self.blocks {
            return registry.default_state(name);
        }
        Some(StateId::new(match name {
            "air" => 0,
            "stone" => 1,
            "snow_block" => 2,
            "dirt" => 3,
            _ => panic!("unexpected test state"),
        }))
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at: Pos, id: StateId) -> Result<(), ores::Error> {
        assert!((-64..320).contains(&at[1]));
        self.writes.push((at, id));
        self.changes.insert(at, id);
        Ok(())
    }
}

#[test]
fn empty_columns_and_invalid_origins_never_consume_random() {
    let rules = Outcrops {
        states: Box::new([State {
            material: Material::Air,
            supports_rock: false,
        }]),
        mossy: StateId::new(1),
        packed: StateId::new(2),
    };
    let mut world = World {
        floor: 0,
        ground: "air",
        blocks: None,
        writes: vec![],
        changes: BTreeMap::new(),
    };
    let mut stream = Random::new(Xoroshiro::new(-1));
    for id in [ROCK, SPIKE] {
        assert!(
            !rules
                .place(&mut world, id, [0, 320, 0], &mut stream)
                .unwrap()
        );
        for origin in [[i32::MAX, 1, 0], [0, 321, 0], [0, -65, 0], [0, 0, i32::MIN]] {
            assert!(matches!(
                rules.place(&mut world, id, origin, &mut stream),
                Err(Error::Origin(_))
            ));
        }
    }
    assert_eq!(stream.count(), 0);
    assert_eq!(world.writes, []);
}

#[test]
fn repeated_writes_and_stream_continuation() {
    use Material::{Air, Ice, Other, Replaceable, Snow};
    let rules = Outcrops {
        states: [Air, Other, Snow, Replaceable, Ice, Other]
            .map(|material| State {
                material,
                supports_rock: material == Other,
            })
            .into(),
        mossy: StateId::new(5),
        packed: StateId::new(4),
    };
    let cases = [
        (
            ROCK,
            "stone",
            25,
            18,
            6_500_945_586_373_109_491,
            [-16, 83, 511],
            [-17, 83, 511],
        ),
        (
            SPIKE,
            "snow",
            303,
            80,
            -6_720_189_380_293_574_217,
            [-18, 83, 510],
            [-15, 51, 512],
        ),
    ];
    for (id, ground, count, draws, next, first, last) in cases {
        let mut world = World {
            floor: 82,
            ground,
            blocks: None,
            writes: vec![],
            changes: BTreeMap::new(),
        };
        let mut stream = Random::new(Xoroshiro::new(-2_691_343_689_449_520_122));
        assert!(
            rules
                .place(&mut world, id, [-16, 88, 511], &mut stream)
                .unwrap()
        );
        assert_eq!(world.writes.len(), count);
        assert_eq!(world.writes.first().unwrap().0, first);
        assert_eq!(world.writes.last().unwrap().0, last);
        assert_eq!(stream.count(), draws);
        assert_eq!(stream.next_long(), next);
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_OUTCROPS from OutcropVectors"]
fn stock_outcrops() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let rules = Outcrops::load(&data, &blocks).unwrap();
    let trace = std::fs::read_to_string(std::env::var_os("CRABGEN_OUTCROPS").unwrap()).unwrap();
    let mut lines = trace.lines();
    let mut counts = [[0_i64; 4]; 2];
    while let Some(row) = lines.next() {
        let mut header = row.split_whitespace();
        assert_eq!(header.next(), Some("start"));
        let id = format!("minecraft:{}", header.next().unwrap());
        let ground = header.next().unwrap();
        let floor = header.next().unwrap().parse::<i32>().unwrap();
        let seed = header.next().unwrap().parse().unwrap();
        let mut world = World {
            ground,
            floor,
            blocks: Some(&blocks),
            writes: vec![],
            changes: BTreeMap::new(),
        };
        let mut stream = Random::new(Xoroshiro::new(seed));
        let at = [-16, (floor + 6).min(320), 511];
        let ok = rules.place(&mut world, &id, at, &mut stream).unwrap();
        let stat = &mut counts[usize::from(id == SPIKE)];
        stat[0] += 1;
        stat[1] += i64::from(ok);
        stat[2] += i64::try_from(world.writes.len()).unwrap();
        stat[3] += i64::from(stream.count());
        for ([x, y, z], state) in world.writes {
            assert_eq!(
                lines.next().unwrap(),
                format!("write {x} {y} {z} {}", state.get()),
                "{row}"
            );
        }
        assert_eq!(
            lines.next().unwrap(),
            format!("end {ok} {} {}", stream.count(), stream.next_long()),
            "{row}"
        );
    }
    assert_eq!(
        counts,
        [[768, 464, 7045, 8352], [768, 384, 112_033, 39_692]]
    );
}

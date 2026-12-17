//! JVM dispatcher and nested placement checks.

use super::*;
use crate::decoration::HeightSource;
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use serde_json::json;
use std::collections::BTreeSet;

struct View<'a> {
    blocks: &'a BlockRegistry,
    profile: u8,
    changed: BTreeMap<Pos, StateId>,
}

impl PlacementContext for View<'_> {
    fn biome(&self, _: Pos) -> Option<&str> {
        None
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        Some(64)
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        if let Some(id) = self.changed.get(&at) {
            return Some(*id);
        }
        let dy = at[1] - 64;
        let name = match self.profile {
            _ if !(-64..=319).contains(&at[1]) => "void_air",
            0 | 9 if dy < 0 => "grass_block",
            1 if dy < 0 => "stone",
            2 if (-2..=3).contains(&dy) => "cave_air",
            3 if dy <= 0 => "powder_snow",
            4 if dy < 0 => "clay",
            5 if dy < 0 => "podzol",
            6 if dy == 0 => "tube_coral",
            8 if dy < 0 => "sand",
            9 if dy == 0 => "snow",
            1 | 6 => "water",
            0 | 3..=5 | 8 | 9 => "air",
            _ => "stone",
        };
        self.blocks.default_state(name)
    }
}

#[test]
fn sequence_stops_at_failure_and_overlay_runs_every_child() {
    let blocks = BlockRegistry::from_report(&json!({
        "minecraft:air":{"states":[{"id":0,"default":true}]}
    }))
    .unwrap();
    let modifiers = Modifiers::empty_for_test();
    let mut world = View {
        blocks: &blocks,
        profile: 0,
        changed: BTreeMap::new(),
    };
    let mut random = Random::new(Xoroshiro::new(i64::MIN));
    let children = ["a", "b", "c"].map(str::to_owned);
    let mut graph = Branches {
        nodes: BTreeMap::new(),
        children: BTreeMap::new(),
    };
    for name in &children {
        let chain = Nested::compile(&json!({"placement":[]}), name.clone(), &blocks).unwrap();
        graph.children.insert(name.clone(), chain);
        graph.nodes.insert(
            name.clone(),
            Node {
                kind: "leaf".into(),
                action: Action::Leaf {
                    definition: Value::Null,
                    child: None,
                },
            },
        );
    }
    for (action, expected, order) in [
        (Action::Sequence(children.to_vec()), false, "ab"),
        (Action::Overlay(children.to_vec()), true, "abc"),
        (
            Action::Ordered(vec![(1.0, "b".into())], "c".into()),
            false,
            "b",
        ),
    ] {
        graph.nodes.insert(
            "root".into(),
            Node {
                kind: "group".into(),
                action,
            },
        );
        let mut trace = String::new();
        let success = graph
            .visit(
                &modifiers,
                &mut world,
                "root",
                [-17, 64, 15],
                &mut random,
                |_, leaf, at, _| {
                    assert_eq!(at, [-17, 64, 15]);
                    trace.push_str(leaf.id);
                    Ok::<_, Error>(leaf.id != "b")
                },
            )
            .unwrap();
        assert_eq!(success, expected);
        assert_eq!(trace, order);
    }
    assert_eq!(random.count(), 1);
}

#[test]
fn invalid_origins_and_unavailable_nodes_fail_without_drawing() {
    let blocks = BlockRegistry::from_report(&json!({
        "minecraft:air":{"states":[{"id":0,"default":true}]}
    }))
    .unwrap();
    let modifiers = Modifiers::empty_for_test();
    let mut world = View {
        blocks: &blocks,
        profile: 0,
        changed: BTreeMap::new(),
    };
    let mut random = Random::new(Xoroshiro::new(0));
    let graph = Branches {
        nodes: BTreeMap::new(),
        children: BTreeMap::new(),
    };
    for at in [[i32::MIN, 64, 0], [0, 0, i32::MAX], [0; 3]] {
        let err = graph.visit(
            &modifiers,
            &mut world,
            "missing",
            at,
            &mut random,
            |_, _, _, _| Ok::<_, Error>(true),
        );
        if at == [0; 3] {
            assert!(matches!(err, Err(Error::Unknown(_))));
        } else {
            assert!(matches!(err, Err(Error::Origin(_))));
        }
    }
    assert_eq!(random.count(), 0);
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_BRANCHES from BranchVectors.java"]
fn stock_branches() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let modifiers = Modifiers::with_blocks(&data, &blocks).unwrap();
    let graph = Branches::load(&data, &blocks, &modifiers).unwrap();
    let catalog = graph.configured().collect::<BTreeMap<_, _>>();
    assert_eq!(catalog.len(), 291);
    assert_eq!(catalog.keys().filter(|id| !id.contains('#')).count(), 203);
    assert_eq!(graph.placed_ids().count(), 164);
    assert_eq!(
        graph.placed_ids().filter(|id| !id.contains('#')).count(),
        39
    );
    assert_eq!(graph.terminals().count(), 230);
    assert_eq!(
        graph
            .terminals()
            .filter(|t| t.id.contains('#') && t.kind == "minecraft:ore")
            .count(),
        26
    );
    let transcript =
        std::fs::read_to_string(std::env::var_os("CRABGEN_BRANCHES").unwrap()).unwrap();
    let mut lines = transcript.lines();
    assert_eq!(lines.next(), Some("inventory 291 164"));
    let (counts, terminals, placements) = compare(&graph, &modifiers, &blocks, lines, false);
    assert_eq!(terminals, 230);
    assert_eq!(placements.len(), 164);
    assert_eq!(counts, [4134, 1312, 34_493, 1776]);
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_SETTLEMENTS from BranchVectors.java settlements"]
fn stock_settlement_placements() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let blocks = BlockRegistry::load(&data).unwrap();
    let modifiers = Modifiers::with_blocks(&data, &blocks).unwrap();
    let graph = Branches::load(&data, &blocks, &modifiers)
        .unwrap()
        .with_settlement_placements(&data, &blocks)
        .unwrap();
    assert_eq!(graph.placed_ids().count(), 184);
    assert_eq!(graph.configured().count(), 301);
    let transcript =
        std::fs::read_to_string(std::env::var_os("CRABGEN_SETTLEMENTS").unwrap()).unwrap();
    let mut lines = transcript.lines();
    assert_eq!(lines.next(), Some("inventory 301 184"));
    let (counts, terminals, placements) = compare(&graph, &modifiers, &blocks, lines, true);
    assert_eq!(counts, [0, 1360, 2161, 321]);
    assert_eq!(terminals, 29);
    assert_eq!(placements.len(), 34);
    for id in [
        "minecraft:oak_checked",
        "minecraft:spruce",
        "minecraft:birch_checked",
        "minecraft:pile_ice",
        "minecraft:pile_snow",
    ] {
        assert!(placements.contains(id));
    }
    let piles = crate::piles::Piles::load(&data, &blocks).unwrap();
    let mut world = View {
        blocks: &blocks,
        profile: 0,
        changed: BTreeMap::new(),
    };
    let mut random = Random::new(Xoroshiro::new(12_345));
    let mut calls = 0;
    for id in placements.iter().filter(|id| piles.supports(id)) {
        let at = [-17, 64, 15];
        let placed = graph
            .visit_placed(
                &modifiers,
                &mut world,
                id,
                at,
                &mut random,
                |_, leaf, pos, _| {
                    assert_eq!(leaf.id, *id);
                    assert_eq!(leaf.kind, "minecraft:block_pile");
                    assert_eq!(pos, at);
                    calls += 1;
                    Ok::<_, Error>(true)
                },
            )
            .unwrap();
        assert!(placed);
    }
    assert_eq!((calls, random.count()), (5, 0));
}

fn compare<'a>(
    graph: &Branches,
    modifiers: &Modifiers,
    blocks: &BlockRegistry,
    mut lines: std::str::Lines<'a>,
    advanced: bool,
) -> ([usize; 4], usize, BTreeSet<&'a str>) {
    let catalog = graph.configured().collect::<BTreeMap<_, _>>();
    let mut placements = BTreeSet::new();
    let mut counts = [0; 4];
    let mut observed = BTreeSet::new();
    let stone = blocks.default_state("stone").unwrap();
    while let Some(header) = lines.next() {
        let mut fields = header.split_ascii_whitespace();
        let operation = fields.next().unwrap();
        let id = fields.next().unwrap();
        let profile = fields.next().unwrap().parse().unwrap();
        let seed = fields.next().unwrap().parse().unwrap();
        let prior: usize = if advanced {
            fields.next().unwrap().parse().unwrap()
        } else {
            0
        };
        let at = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
        assert!(fields.next().is_none());
        let mut world = View {
            blocks,
            profile,
            changed: BTreeMap::new(),
        };
        let mut random = Random::new(Xoroshiro::new(seed));
        for _ in 0..prior {
            random.next_int();
        }
        counts[0] += usize::from(operation == "node");
        counts[1] += usize::from(operation == "placed");
        let record = |world: &mut View<'_>, leaf: Terminal<'_>, pos: Pos, rng: &mut Random| {
            let [x, y, z] = pos;
            let previous = world.block(pos).unwrap().get();
            let draw = rng.next_int();
            let row = format!("call {} {x} {y} {z} {previous} {draw}", leaf.id);
            assert_eq!(row, lines.next().unwrap(), "{header}");
            assert_eq!(catalog[leaf.id], leaf.kind);
            assert_eq!(leaf.definition["type"], leaf.kind);
            observed.insert(leaf.id.to_owned());
            counts[2] += 1;
            if draw < 0 {
                world.changed.insert(pos, stone);
            }
            Ok::<_, Error>(draw < 0)
        };
        let result = if operation == "node" {
            graph.visit(modifiers, &mut world, id, at, &mut random, record)
        } else {
            assert_eq!(operation, "placed");
            placements.insert(id);
            graph.visit_placed(modifiers, &mut world, id, at, &mut random, record)
        }
        .unwrap();
        counts[3] += usize::from(result);
        let end = format!("end {result} {} {}", random.count(), random.next_long());
        assert_eq!(end, lines.next().unwrap(), "{header}");
    }
    (counts, observed.len(), placements)
}

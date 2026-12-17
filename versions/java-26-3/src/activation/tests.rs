mod edge;
mod lichen;
mod shapes;
mod water;
mod window;

use super::*;
use crabgen_data::{DataPack, blocks::BlockRegistry};
use serde_json::{Value, json};
use std::{collections::BTreeMap, env, fs, path::PathBuf};

fn rules() -> Rules {
    Rules {
        dragging: StateId::new(6),
        dry_lichen: [None; 64],
        polished_tuff: None,
        water: None,
        air: StateId::new(0),
        supports: vec![mushrooms::Support::Unknown, mushrooms::Support::Solid],
        states: vec![
            Cell::Air,
            Cell::Solid,
            Cell::Gravel,
            Cell::Source,
            Cell::Lichen {
                attached: 1,
                wet: true,
            },
            Cell::Magma,
            Cell::Other,
            Cell::Sand,
            Cell::Mushroom,
            Cell::Grass { snowy: true },
            Cell::Grass { snowy: false },
            Cell::Snow,
            Cell::Ice,
            Cell::Lichen {
                attached: 1,
                wet: false,
            },
            Cell::Lava,
        ],
    }
}

fn input(row: &[u16]) -> [Vec<u16>; 24] {
    let mut sections = [const { Vec::new() }; 24];
    sections[0].extend_from_slice(row);
    sections
}

#[test]
fn preserve_attempt_order_and_prior_keys() {
    let plan = rules()
        .plan(
            [-1, -2],
            &input(&[0, 0, 1, 2]),
            |_| Some(StateId::new(2)),
            |kind, [x, ..]| kind == Kind::Gravel && x == -15,
        )
        .unwrap();
    assert_eq!(plan.attempts, 24);
    assert_eq!(
        plan.ticks,
        [
            Tick {
                position: [-16, -64, -32],
                kind: Kind::Gravel,
                order: 0
            },
            Tick {
                position: [-14, -64, -32],
                kind: Kind::Gravel,
                order: 18
            },
        ]
    );
    let empty = rules()
        .plan(
            [0, 0],
            &input(&[]),
            |_| unreachable!(),
            |_, _| unreachable!(),
        )
        .unwrap();
    assert_eq!(empty, Plan::default());
}

#[test]
fn later_missing_or_unsupported_work_yields_no_plan() {
    let marks = input(&[0, 4]);
    let read = |[x, ..]: Pos| (x != 4).then_some(StateId::new(2));
    assert_eq!(
        rules().plan([0, 0], &marks, read, |_, _| false),
        Err(Error::Missing([4, -64, 0]))
    );
    for other in [0, 5] {
        let read = |pos: Pos| {
            Some(StateId::new(match pos {
                [0, -64, 0] => 2,
                [4, -64, 0] => 3,
                [4, -65, 0] => other,
                _ => 1,
            }))
        };
        assert_eq!(
            rules().plan([0, 0], &marks, read, |_, _| false),
            Err(Error::Deferred([4, -64, 0]))
        );
    }
    assert_eq!(marks, input(&[0, 4]));
}

#[test]
fn bound_requests_before_coordinates_or_scheduling() {
    for (chunk, row, error) in [
        ([i32::MAX, 0], vec![0], Error::Chunk([i32::MAX, 0])),
        ([0, 0], vec![4096], Error::Offset(4096)),
        ([0, 0], vec![1; 24 * 4096 + 1], Error::Count),
    ] {
        assert_eq!(
            rules().plan(
                chunk,
                &input(&row),
                |_| unreachable!(),
                |_, _| unreachable!()
            ),
            Err(error)
        );
    }
}

#[test]
fn unsupported_attachment_and_unknown_state() {
    let pos = [0, -64, 0];
    let read = |at| Some(StateId::new(if at == pos { 4 } else { 3 }));
    assert_eq!(
        rules().plan([0, 0], &input(&[0]), read, |_, _| false),
        Err(Error::Deferred(pos))
    );
    assert_eq!(
        rules().plan(
            [0, 0],
            &input(&[0]),
            |_| Some(StateId::new(u16::MAX)),
            |_, _| false
        ),
        Err(Error::Registry)
    );
}

#[derive(Default)]
struct Events {
    marks: Vec<Pos>,
    reads: Vec<Value>,
    writes: Vec<Value>,
    changes: Vec<Value>,
    callbacks: Vec<Value>,
    attempts: Vec<Value>,
}

fn saved(tick: Tick) -> Value {
    let [x, y, z] = tick.position;
    json!([tick.kind.id(), x, y, z, tick.kind.delay(), 0])
}

impl Trace for Events {
    fn mark(&mut self, at: Pos) {
        self.marks.push(at);
    }

    fn read(&mut self, [x, y, z]: Pos) {
        self.reads.push(json!([self.marks.len() - 1, x, y, z]));
    }

    fn write(&mut self, [x, y, z]: Pos, state: StateId) {
        self.writes
            .push(json!([self.marks.len() - 1, x, y, z, state.get(), 2]));
    }

    fn callback(&mut self, [x, y, z]: Pos, state: StateId, face: usize) {
        let direction = ["west", "east", "north", "south", "down", "up"][face];
        self.callbacks.push(json!([
            self.marks.len() - 1,
            x,
            y,
            z,
            state.get(),
            direction,
            2,
            511
        ]));
    }

    fn change(&mut self, change: Change) {
        let [x, y, z] = change.position;
        self.changes.push(json!([
            self.marks.len() - 1,
            x,
            y,
            z,
            change.before.get(),
            change.after.get(),
            2
        ]));
    }

    fn schedule(&mut self, tick: Tick, accepted: bool) {
        assert_eq!(tick.order as usize, self.attempts.len());
        self.attempts.push(json!([
            self.marks.len() - 1,
            matches!(tick.kind, Kind::Water | Kind::FlowingWater),
            accepted,
            saved(tick)
        ]));
    }
}

fn matches_queue(tick: &Value, pos: Pos, kind: Kind) -> bool {
    tick[0] == kind.id() && pos.into_iter().enumerate().all(|(i, v)| tick[i + 1] == v)
}

fn check_case(rules: &Rules, chunk: [i32; 2], case: &Value) -> Option<Plan> {
    let mutable = case["version"] == 2;
    assert!(mutable || case["version"] == 1);
    assert_eq!(case["data_version"], 5023);
    assert_eq!(case["seed"], 12345);
    assert_eq!(case["chunk"], json!(chunk));
    let marks: [Vec<u16>; 24] = serde_json::from_value(case["marks"].clone()).unwrap();
    let cells: Vec<[i32; 5]> = serde_json::from_value(case["cells"].clone()).unwrap();
    let states = cells
        .iter()
        .map(|&[x, y, z, id, _]| ([x, y, z], StateId::new(u16::try_from(id).unwrap())))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(states.len(), cells.len());
    let read = |at| states.get(&at).copied();
    let pending = |kind: Kind, at| {
        let key = if matches!(kind, Kind::Water | Kind::FlowingWater) {
            "fluid_ticks"
        } else {
            "block_ticks"
        };
        case[key]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| matches_queue(t, at, kind))
    };
    let mut events = Events::default();
    let overlay = mutable.then(Overlay::default);
    let result = rules.evaluate(chunk, &marks, read, pending, &mut events, overlay);
    if mutable {
        assert_eq!(rules.transition(chunk, &marks, read, pending), result);
    } else {
        assert_eq!(
            rules.plan(chunk, &marks, read, pending).as_ref(),
            result.as_ref().map(|t| &t.queues)
        );
    }
    if case["resolved"] == false {
        assert!(matches!(result, Err(Error::Deferred(_))));
        return None;
    }
    let transition = result.unwrap();
    verify_changes(case, &events, &transition.changes, states, &cells);
    let plan = transition.queues;
    assert_eq!(
        events.marks.len(),
        marks.iter().map(Vec::len).sum::<usize>()
    );
    assert_eq!(case["reads"], Value::Array(events.reads));
    assert_eq!(case["writes"], Value::Array(events.writes));
    assert_eq!(case["attempts"], Value::Array(events.attempts));
    for (queue, fluid) in [("block_ticks", false), ("fluid_ticks", true)] {
        let mut saved_ticks = case[queue].as_array().unwrap().clone();
        saved_ticks.extend(
            plan.ticks
                .iter()
                .filter(|t| matches!(t.kind, Kind::Water | Kind::FlowingWater) == fluid)
                .copied()
                .map(saved),
        );
        assert_eq!(case[format!("final_{queue}")], Value::Array(saved_ticks));
    }
    Some(plan)
}

fn verify_changes(
    case: &Value,
    events: &Events,
    changes: &[Change],
    mut states: BTreeMap<Pos, StateId>,
    cells: &[[i32; 5]],
) {
    if case["version"] == 2 {
        assert_eq!(case["changes"], Value::Array(events.changes.clone()));
        assert_eq!(case["callbacks"], Value::Array(events.callbacks.clone()));
    } else {
        assert_eq!(changes, []);
    }
    for change in changes {
        assert_eq!(
            states.insert(change.position, change.after),
            Some(change.before)
        );
    }
    for &[x, y, z, _, after] in cells {
        assert_eq!(i32::from(states[&[x, y, z]].get()), after);
    }
}

#[test]
#[ignore = "requires stock CRABGEN_DATA_263 and CRABGEN_ACTIVATION_263 captures"]
fn stock_activation() {
    check_folder("CRABGEN_ACTIVATION_263", false);
}

#[test]
#[ignore = "requires stock CRABGEN_DATA_263 and CRABGEN_BUBBLE_263 captures"]
fn stock_bubbles() {
    check_folder("CRABGEN_BUBBLE_263", true);
}

#[test]
#[ignore = "requires stock CRABGEN_DATA_263 and CRABGEN_BUBBLE_WINDOW_263 captures"]
fn stock_window() {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let rules = Rules::load(&BlockRegistry::load(&pack).unwrap()).unwrap();
    let folder = PathBuf::from(env::var_os("CRABGEN_BUBBLE_WINDOW_263").unwrap());
    let mut changes = 0;
    for x in 1023..=1025 {
        for z in 1023..=1025 {
            let bytes = fs::read(folder.join(format!("{x}.{z}.json"))).unwrap();
            let case: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(case["version"], 2);
            changes += case["changes"].as_array().unwrap().len();
            let plan = check_case(&rules, [x, z], &case).unwrap();
            assert_eq!(
                plan.attempts as usize,
                case["attempts"].as_array().unwrap().len()
            );
        }
    }
    assert_eq!(changes, 32);
}

#[test]
#[ignore = "requires stock CRABGEN_DATA_263 and CRABGEN_BUBBLE_STONE_263 captures"]
fn stock_stone() {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let rules = Rules::load(&BlockRegistry::load(&pack).unwrap()).unwrap();
    let folder = PathBuf::from(env::var_os("CRABGEN_BUBBLE_STONE_263").unwrap());
    for (z, visits) in [(1022, 262), (1023, 60)] {
        let bytes = fs::read(folder.join(format!("1027.{z}.json"))).unwrap();
        let case: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(case["version"], 2);
        let marks: [Vec<u16>; 24] = serde_json::from_value(case["marks"].clone()).unwrap();
        assert_eq!(marks.iter().map(Vec::len).sum::<usize>(), visits);
        assert_eq!(case["changes"], json!([]));
        assert_eq!(check_case(&rules, [1027, z], &case), Some(Plan::default()));
    }
}

#[test]
#[ignore = "requires stock CRABGEN_DATA_263 and CRABGEN_WET_263 traces"]
fn stock_wet_and_ground() {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let rules = Rules::load(&BlockRegistry::load(&pack).unwrap()).unwrap();
    let folder = PathBuf::from(env::var_os("CRABGEN_WET_263").unwrap());
    for (name, reads, attempts, accepted) in [
        ("wet", 360, 144, 17),
        ("ground", 111, 18, 3),
        ("snow", 144, 0, 0),
    ] {
        let bytes = fs::read(folder.join(format!("{name}.json"))).unwrap();
        let case: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(case["version"], 1);
        assert_eq!(case["synthetic"], true);
        assert_eq!(case["reads"].as_array().unwrap().len(), reads);
        let plan = check_case(&rules, [-1, -1], &case).unwrap();
        assert_eq!((plan.attempts, plan.ticks.len()), (attempts, accepted));
    }
}

#[test]
fn reject_snow_changes_and_unconfined_water() {
    let rules = rules();
    let pos = [4, -60, 4];
    let marks = input(&[0x444]);
    let plan = |center, side, below, above| {
        rules.plan(
            [0, 0],
            &marks,
            |at| {
                Some(StateId::new(match at {
                    [4, -60, 4] => center,
                    [4, -61, 4] => below,
                    [4, -59, 4] => above,
                    _ => side,
                }))
            },
            |_, _| false,
        )
    };
    for values in [[9, 0, 1, 0], [10, 0, 1, 11], [11, 0, 12, 0], [3, 13, 1, 0]] {
        let [center, side, below, above] = values;
        assert_eq!(plan(center, side, below, above), Err(Error::Deferred(pos)));
    }
    assert_eq!(plan(9, 0, 1, 11), Ok(Plan::default()));
    assert_eq!(plan(11, 0, 9, 0), Ok(Plan::default()));
    assert_eq!(plan(3, 4, 1, 0), Ok(Plan::default()));
}

fn check_folder(variable: &str, mutable: bool) {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let rules = Rules::load(&BlockRegistry::load(&pack).unwrap()).unwrap();
    let folder = PathBuf::from(env::var_os(variable).unwrap());
    for [x, z] in [
        [1024, 1023],
        [1024, 1024],
        [1024, 1025],
        [1026, 1023],
        [1026, 1024],
        [1026, 1025],
    ] {
        let bytes = fs::read(folder.join(format!("{x}.{z}.json"))).unwrap();
        let case: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(case["version"], if mutable { 2 } else { 1 });
        let result = check_case(&rules, [x, z], &case);
        assert_eq!(result.is_none(), !mutable && [x, z] == [1026, 1023]);
        if mutable && [x, z] == [1026, 1023] {
            let plan = result.as_ref().unwrap();
            assert_eq!((plan.attempts, plan.ticks.len()), (24, 19));
            assert_eq!(case["changes"].as_array().unwrap().len(), 5);
        }
        if [x, z] == [1024, 1024] {
            let plan = result.unwrap();
            assert_eq!(plan.attempts, 60);
            assert_eq!(
                plan.ticks.iter().map(|t| t.order).collect::<Vec<_>>(),
                [0, 12, 18, 24, 30, 36, 42, 48, 54]
            );
        }
    }
}

fn column([x, y, z]: Pos) -> Option<StateId> {
    if !(-64..320).contains(&y) {
        return None;
    }
    let id = match (x, y, z) {
        (-14, -63, -14) => 5,
        (-14, -62 | -61, -14) | (-15, -62, -14) => 3,
        _ => 1,
    };
    Some(StateId::new(id))
}

#[test]
fn bubble_callbacks_use_the_overlay_and_existing_queue() {
    let rules = rules();
    let marks = input(&[0x222]);
    let chunk = [-1, -1];
    let pending = |kind, pos| kind == Kind::Water && pos == [-15, -62, -14];
    assert_eq!(
        rules.plan(chunk, &marks, column, pending),
        Err(Error::Deferred([-14, -62, -14]))
    );
    let output = rules.transition(chunk, &marks, column, pending).unwrap();
    assert_eq!(
        output
            .changes
            .iter()
            .map(|c| c.position)
            .collect::<Vec<_>>(),
        [[-14, -62, -14], [-14, -61, -14]]
    );
    assert_eq!(output.queues.attempts, 3);
    assert_eq!(
        output.queues.ticks,
        [
            Tick {
                kind: Kind::Water,
                position: [-14, -61, -14],
                order: 1
            },
            Tick {
                kind: Kind::Water,
                position: [-14, -62, -14],
                order: 2
            },
        ]
    );
}

#[test]
fn bubble_refuses_an_edge_and_discards_partial_writes() {
    let rules = rules();
    let chunk = [-1, -1];
    let no_ticks = |_, _| false;
    let edge = |[x, y, z]: Pos| column([x + 2, y, z]);
    assert_eq!(
        rules.transition(chunk, &input(&[0x220]), edge, no_ticks),
        Err(Error::Deferred([-16, -62, -14]))
    );
    for state in [None, Some(StateId::new(11))] {
        let read = |pos| {
            if pos == [-13, -61, -14] {
                state
            } else {
                column(pos)
            }
        };
        let error = rules
            .transition(chunk, &input(&[0x222]), read, no_ticks)
            .unwrap_err();
        assert!(matches!(error, Error::Missing(_) | Error::Deferred(_)));
    }
    let duplicate = input(&[0x222, 0x222]);
    let result = rules
        .transition(chunk, &duplicate, column, no_ticks)
        .unwrap();
    assert_eq!(result.changes.len(), 2);
    assert_eq!(result.queues.attempts, 10);
    assert_eq!(result.queues.ticks.last().unwrap().kind, Kind::BubbleColumn);
}

#[test]
fn sand_uses_a_separate_block_key() {
    let rules = rules();
    let pos = [1, -63, 1];
    let read = |at| Some(StateId::new(if at == pos { 7 } else { 1 }));
    let marks = input(&[0x111, 0x111]);
    let plan = rules
        .plan([0, 0], &marks, read, |kind, _| kind == Kind::Gravel)
        .unwrap();
    assert_eq!(plan.attempts, 12);
    assert_eq!(
        plan.ticks,
        [Tick {
            kind: Kind::Sand,
            position: pos,
            order: 0
        }]
    );
    let existing = rules
        .plan([0, 0], &marks, read, |kind, at| {
            kind == Kind::Sand && at == pos
        })
        .unwrap();
    assert_eq!(existing.ticks, []);
}

#[test]
#[ignore = "requires stock CRABGEN_DATA_263 and CRABGEN_BUBBLE_SAND_263 captures"]
fn stock_sand() {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let rules = Rules::load(&BlockRegistry::load(&pack).unwrap()).unwrap();
    let folder = PathBuf::from(env::var_os("CRABGEN_BUBBLE_SAND_263").unwrap());
    let case: Value =
        serde_json::from_slice(&fs::read(folder.join("1023.1026.json")).unwrap()).unwrap();
    assert_eq!(case["version"], 2);
    let plan = check_case(&rules, [1023, 1026], &case).unwrap();
    assert_eq!(
        plan.ticks.iter().filter(|t| t.kind == Kind::Sand).count(),
        21
    );
}

#[test]
fn only_marked_mushrooms_with_complete_light_may_change() {
    let rules = rules();
    let pos = [2, -62, 2];
    let marks = input(&[0x222, 0x222]);
    let read = |at| Some(StateId::new(if at == pos { 8 } else { 1 }));
    let empty = |_, _| false;
    assert_eq!(
        rules.transition([0, 0], &marks, read, empty),
        Err(Error::Deferred(pos))
    );
    assert_eq!(
        rules.transition_with_light([0, 0], &marks, read, empty, |_| None),
        Err(Error::Missing(pos))
    );
    for value in [16, u8::MAX] {
        assert_eq!(
            rules.transition_with_light([0, 0], &marks, read, empty, |_| Some(value)),
            Err(Error::Brightness {
                position: pos,
                value
            })
        );
    }
    let mut calls = 0;
    let changed = rules
        .transition_with_light([0, 0], &marks, read, empty, |at| {
            assert_eq!(at, pos);
            calls += 1;
            Some(13)
        })
        .unwrap();
    assert_eq!(calls, 1);
    assert_eq!(
        changed.changes,
        [Change {
            position: pos,
            before: StateId::new(8),
            after: rules.air
        }]
    );
    assert_eq!(changed.queues, Plan::default());
    assert_eq!(
        rules
            .transition_with_light([0, 0], &marks, read, empty, |_| Some(12))
            .unwrap(),
        Transition::default()
    );
    assert_eq!(
        rules.transition_with_light(
            [0, 0],
            &input(&[0x222, 0x223]),
            |at| { (at != [4, -62, 2]).then(|| read(at)).flatten() },
            empty,
            |_| Some(15)
        ),
        Err(Error::Missing([4, -62, 2]))
    );
    assert_eq!(rules.mushroom_survives(StateId::new(0), 0), None);
}

mod supports;

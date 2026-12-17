use super::*;
use crabgen_data::{DataPack, blocks::BlockRegistry};
use serde_json::{Value, json};
use std::{collections::BTreeMap, env, fs, path::PathBuf};

fn rules() -> Rules {
    Rules {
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

    fn unchanged(&mut self, [x, y, z]: Pos, state: StateId) {
        self.writes
            .push(json!([self.marks.len() - 1, x, y, z, state.get(), 2]));
    }

    fn schedule(&mut self, tick: Tick, accepted: bool) {
        assert_eq!(tick.order as usize, self.attempts.len());
        self.attempts.push(json!([
            self.marks.len() - 1,
            tick.kind == Kind::Water,
            accepted,
            saved(tick)
        ]));
    }
}

fn matches_queue(tick: &Value, pos: Pos, kind: Kind) -> bool {
    tick[0] == kind.id() && pos.into_iter().enumerate().all(|(i, v)| tick[i + 1] == v)
}

fn check_case(rules: &Rules, chunk: [i32; 2], case: &Value) -> Option<Plan> {
    assert_eq!(case["version"], 1);
    assert_eq!(case["data_version"], 5023);
    assert_eq!(case["seed"], 12345);
    assert_eq!(case["chunk"], json!(chunk));
    let marks: [Vec<u16>; 24] = serde_json::from_value(case["marks"].clone()).unwrap();
    let cells: Vec<[i32; 5]> = serde_json::from_value(case["cells"].clone()).unwrap();
    let states = cells
        .iter()
        .map(|&[x, y, z, id, after]| {
            if case["resolved"] == true {
                assert_eq!(id, after);
            }
            ([x, y, z], StateId::new(u16::try_from(id).unwrap()))
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(states.len(), cells.len());
    let read = |at| states.get(&at).copied();
    let pending = |kind: Kind, at| {
        let key = if kind == Kind::Water {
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
    let result = rules.evaluate(chunk, &marks, read, pending, &mut events);
    assert_eq!(rules.plan(chunk, &marks, read, pending), result);
    if case["resolved"] == false {
        assert!(matches!(result, Err(Error::Deferred(_))));
        return None;
    }
    let plan = result.unwrap();
    assert_eq!(
        events.marks.len(),
        marks.iter().map(Vec::len).sum::<usize>()
    );
    assert_eq!(case["reads"], Value::Array(events.reads));
    assert_eq!(case["writes"], Value::Array(events.writes));
    assert_eq!(case["attempts"], Value::Array(events.attempts));
    for (queue, kind) in [("block_ticks", Kind::Gravel), ("fluid_ticks", Kind::Water)] {
        let mut saved_ticks = case[queue].as_array().unwrap().clone();
        saved_ticks.extend(
            plan.ticks
                .iter()
                .filter(|t| t.kind == kind)
                .copied()
                .map(saved),
        );
        assert_eq!(case[format!("final_{queue}")], Value::Array(saved_ticks));
    }
    Some(plan)
}

#[test]
#[ignore = "requires stock CRABGEN_DATA_263 and CRABGEN_ACTIVATION_263 captures"]
fn stock_activation() {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let rules = Rules::load(&BlockRegistry::load(&pack).unwrap()).unwrap();
    let folder = PathBuf::from(env::var_os("CRABGEN_ACTIVATION_263").unwrap());
    for [x, z] in [
        [1024, 1023],
        [1024, 1024],
        [1024, 1025],
        [1026, 1023],
        [1026, 1024],
        [1026, 1025],
    ] {
        let bytes = fs::read(folder.join(format!("{x}.{z}.json"))).unwrap();
        let case = serde_json::from_slice(&bytes).unwrap();
        let result = check_case(&rules, [x, z], &case);
        assert_eq!(result.is_none(), [x, z] == [1026, 1023]);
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

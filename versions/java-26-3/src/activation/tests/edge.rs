//! Ordered two-column replay of the stock Java 26.3 edge probe.

use super::*;

const SOURCE: [i32; 2] = [1036, 1015];
const RECEIVER: [i32; 2] = [1037, 1015];
const SOURCE_ATTEMPTS: u32 = 80;
type States = BTreeMap<Pos, StateId>;

fn snapshot(case: &Value, field: usize) -> States {
    let mut states = States::new();
    for cell in case["cells"].as_array().unwrap() {
        let at = std::array::from_fn(|i| i32::try_from(cell[i].as_i64().unwrap()).unwrap());
        let state = StateId::new(u16::try_from(cell[field].as_u64().unwrap()).unwrap());
        assert!(states.insert(at, state).is_none(), "duplicate {at:?}");
    }
    states
}

fn original(edge: &Value) -> States {
    let mut states = snapshot(&edge["source"], 3);
    let before = snapshot(&edge["receiver_before"], 3);
    assert_eq!((states.len(), before.len()), (672, 544));
    for (at, state) in before {
        if let Some(previous) = states.insert(at, state) {
            assert_eq!(previous, state, "inconsistent original state at {at:?}");
        }
    }
    assert_eq!(states.len(), 1141);
    states
}

fn check_states(edge: &Value, mut states: States, changes: &[Change], events: &Events) {
    assert_eq!(changes.len(), 7);
    assert_eq!(changes.len(), events.changes.len());
    for (change, event) in changes.iter().zip(&events.changes) {
        let [x, y, z] = change.position;
        assert_eq!(
            *event,
            json!([
                event[0],
                x,
                y,
                z,
                change.before.get(),
                change.after.get(),
                2
            ])
        );
        assert_eq!(
            states.insert(change.position, change.after),
            Some(change.before)
        );
    }

    // Only the source writes. The receiver observes three changed cells on its west border.
    let mut handoff = snapshot(&edge["receiver_before"], 3);
    let mut updated_overlap = 0;
    for (at, state) in &mut handoff {
        let current = states[at];
        updated_overlap += usize::from(current != *state);
        *state = current;
    }
    assert_eq!(updated_overlap, 3);
    assert_eq!(handoff, snapshot(&edge["receiver"], 3));
    assert_eq!(handoff, snapshot(&edge["receiver"], 4));
    let final_source = snapshot(&edge["source"], 4);
    assert_eq!(final_source.len(), 672);
    for (at, state) in final_source {
        assert_eq!(states[&at], state, "source final state at {at:?}");
    }
}

fn check_marks(columns: &[Column<'_>; 2], events: &Events) {
    let mut positions = events.marks.iter();
    for (column, count) in columns.iter().zip([209, 172]) {
        assert_eq!(column.marks.iter().map(Vec::len).sum::<usize>(), count);
        for (section, marks) in (-4..20).zip(column.marks) {
            for &packed in marks {
                let value = i32::from(packed);
                let at = [
                    column.chunk[0] * 16 + (value & 0xf),
                    section * 16 + ((value >> 4) & 0xf),
                    column.chunk[1] * 16 + (value >> 8),
                ];
                assert_eq!(positions.next(), Some(&at));
            }
        }
    }
    assert_eq!(positions.next(), None);
}

fn check_trace(edge: &Value, events: &Events) {
    for (name, actual, source, receiver) in [
        ("reads", &events.reads, 1729, 1387),
        ("writes", &events.writes, 343, 293),
        ("changes", &events.changes, 7, 0),
        ("callbacks", &events.callbacks, 42, 0),
        ("attempts", &events.attempts, 80, 30),
    ] {
        let mut observed = actual.iter();
        // The JVM records visit IDs locally in each column. The window has one timeline.
        for (side, offset, count) in [("source", 0, source), ("receiver", 209, receiver)] {
            let rows = edge[side][name].as_array().unwrap();
            assert_eq!(rows.len(), count);
            for (index, row) in rows.iter().enumerate() {
                let mut expected = row.clone();
                expected[0] = json!(row[0].as_u64().unwrap() + offset);
                assert_eq!(observed.next(), Some(&expected), "{side} {name} {index}");
            }
        }
        assert_eq!(observed.next(), None, "extra {name}");
    }
}

fn check_queues(edge: &Value, plan: &Plan, events: &Events) {
    assert_eq!((plan.attempts, plan.ticks.len()), (110, 43));
    let mut accepted = plan.ticks.iter();
    for (order, attempt) in events.attempts.iter().enumerate() {
        if attempt[2] == true {
            let tick = *accepted.next().unwrap();
            assert_eq!(tick.order as usize, order);
            assert_eq!(saved(tick), attempt[3]);
        }
    }
    assert_eq!(accepted.next(), None);

    let mut crossings = Vec::new();
    for (key, fluid) in [("block_ticks", false), ("fluid_ticks", true)] {
        let mut west = edge["source"][key].as_array().unwrap().clone();
        let mut east = edge["receiver_before"][key].as_array().unwrap().clone();
        assert!(west.is_empty() && east.is_empty());
        for &tick in &plan.ticks {
            if matches!(tick.kind, Kind::Water | Kind::FlowingWater) != fluid {
                continue;
            }
            let [x, _, z] = tick.position;
            let destination = [x.div_euclid(16), z.div_euclid(16)];
            if destination == SOURCE {
                assert!(tick.order < SOURCE_ATTEMPTS);
                west.push(saved(tick));
            } else {
                assert_eq!(destination, RECEIVER);
                if tick.order < SOURCE_ATTEMPTS {
                    assert!(fluid);
                    crossings.push(tick.order);
                }
                east.push(saved(tick));
            }
        }
        let incoming = if fluid { 3 } else { 0 };
        assert_eq!(&east[..incoming], edge["receiver"][key].as_array().unwrap());
        let final_key = format!("final_{key}");
        assert_eq!(Value::Array(west), edge["source"][&final_key]);
        assert_eq!(Value::Array(east), edge["receiver"][&final_key]);
    }
    assert_eq!(crossings, [1, 5, 11]);
    assert_eq!(edge["crossings"], json!(crossings));
}

#[test]
#[ignore = "requires stock CRABGEN_DATA_263 and CRABGEN_EDGE_263 replay directory"]
fn stock_edge() {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let rules = Rules::load(&BlockRegistry::load(&pack).unwrap()).unwrap();
    let folder = PathBuf::from(env::var_os("CRABGEN_EDGE_263").unwrap());
    let edge: Value = serde_json::from_slice(&fs::read(folder.join("edge.json")).unwrap()).unwrap();
    assert_eq!(edge["version"], 3);
    assert_eq!(edge["data_version"], 5023);
    assert_eq!(edge["seed"], 12345);
    assert_eq!(edge["time"], 1);
    assert_eq!(edge["order"], json!([SOURCE, RECEIVER]));
    let source = &edge["source"];
    let before = &edge["receiver_before"];
    let receiver = &edge["receiver"];
    assert_eq!(source["chunk"], json!(SOURCE));
    assert_eq!(before["chunk"], json!(RECEIVER));
    assert_eq!(receiver["chunk"], before["chunk"]);
    assert_eq!(receiver["marks"], before["marks"]);
    for case in [source, receiver] {
        assert_eq!(case["version"], 2);
        assert_eq!(case["resolved"], true);
        for key in ["seed", "data_version", "time"] {
            assert_eq!(case[key], edge[key]);
        }
    }

    let west = serde_json::from_value(source["marks"].clone()).unwrap();
    let east = serde_json::from_value(before["marks"].clone()).unwrap();
    let columns = [
        Column {
            chunk: SOURCE,
            marks: &west,
        },
        Column {
            chunk: RECEIVER,
            marks: &east,
        },
    ];
    let states = original(&edge);
    let read = |at| states.get(&at).copied();
    let pending = |kind, at| {
        let key = if matches!(kind, Kind::Water | Kind::FlowingWater) {
            "fluid_ticks"
        } else {
            "block_ticks"
        };
        [source, before].iter().any(|case| {
            case[key]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| matches_queue(t, at, kind))
        })
    };
    let light = |_| None;
    let result = rules
        .transition_window(&columns, read, pending, light)
        .unwrap();
    let mut events = Events::default();
    let traced = rules
        .window_trace(&columns, read, pending, light, &mut events)
        .unwrap();
    assert_eq!(result, traced);
    check_marks(&columns, &events);
    check_trace(&edge, &events);
    check_states(&edge, states, &result.changes, &events);
    check_queues(&edge, &result.queues, &events);
}

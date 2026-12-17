use super::super::water::Palette;
use super::*;

fn simulated() -> Rules {
    let mut r = rules();
    r.states.push(Cell::Other);
    r.water = Some(Palette {
        walls: [StateId::new(1); 2],
        flowing: StateId::new(15),
    });
    r
}

fn pocket([x, y, z]: Pos) -> Option<StateId> {
    if !(-64..320).contains(&y) {
        return None;
    }
    Some(StateId::new(match (x, y, z) {
        (8 | 9, -56, 8) => 3,
        (7, -56, 8) | (7 | 8, -55, 8) => 0,
        _ => 1,
    }))
}

#[test]
fn requires_original_enclosed_interior_and_complete_column() {
    let r = simulated();
    let mark = 0x888;
    let source = [8, -56, 8];
    let pending = |_, _| false;
    let marks = input(&[mark]);
    let run = |row: &[u16]| r.transition([0, 0], &input(row), pocket, pending);
    let t = run(&[mark]).unwrap();
    assert_eq!(t.queues.attempts, 3);
    assert_eq!(
        t.queues
            .ticks
            .iter()
            .copied()
            .map(saved)
            .collect::<Vec<_>>(),
        [
            json!(["minecraft:flowing_water", 7, -56, 8, 5, 0]),
            json!(["minecraft:water", 8, -56, 8, 5, 0]),
        ]
    );
    assert_eq!(
        t.changes,
        [Change {
            position: [7, -56, 8],
            before: StateId::new(0),
            after: StateId::new(15),
        }]
    );
    let deferred = Err(Error::Deferred(source));
    assert_eq!(
        r.plan([0, 0], &marks, pocket, pending),
        Err(Error::Deferred(source))
    );
    assert_eq!(run(&[mark, mark]), deferred);
    assert_eq!(run(&[mark, mark - 1]), deferred);
    assert_eq!(run(&[mark - 1, mark]), deferred);
    for at in [[7, -57, 8], [7, -56, 9], [8, -55, 8], [9, -56, 8]] {
        let read = |pos| if pos == at { None } else { pocket(pos) };
        assert_eq!(
            r.transition([0, 0], &marks, read, pending),
            Err(Error::Missing(at))
        );
    }
    let read = |[x, y, z]: Pos| pocket([x + 7, y, z]);
    assert!(matches!(
        r.transition([0, 0], &input(&[mark - 7]), read, pending),
        Err(Error::Deferred(_))
    ));
    let read = |at| if at == [9, -56, 9] { None } else { pocket(at) };
    assert_eq!(
        r.transition([0, 0], &input(&[mark, 0x989]), read, pending),
        Err(Error::Missing([9, -56, 9]))
    );
}

fn positions(case: &Value) -> BTreeMap<Pos, StateId> {
    let cells: Vec<[i32; 4]> = serde_json::from_value(case["cells"].clone()).unwrap();
    let n = cells.len();
    let map: BTreeMap<_, _> = cells
        .into_iter()
        .map(|[x, y, z, id]| ([x, y, z], StateId::new(u16::try_from(id).unwrap())))
        .collect();
    assert_eq!(map.len(), n);
    map
}

fn verify_pocket(r: &Rules, case: &Value) -> bool {
    let cells = positions(case);
    let source @ [x, y, z]: Pos = serde_json::from_value(case["source"].clone()).unwrap();
    let target: Pos = serde_json::from_value(case["target"].clone()).unwrap();
    let chunk = [x >> 4, z >> 4];
    let mut marks = input(&[]);
    let offset = (x & 15) | ((y & 15) << 4) | ((z & 15) << 8);
    marks[usize::try_from((y >> 4) + 4).unwrap()].push(u16::try_from(offset).unwrap());
    let prior = case["prior"] == true;
    let read = |at| cells.get(&at).copied();
    let pending = |kind, pos| prior && matches_queue(&case["packed"][0], pos, kind);
    let mut trace = Events::default();
    let result = r.evaluate(
        chunk,
        &marks,
        read,
        pending,
        &mut trace,
        Some(Overlay::default()),
    );
    assert_eq!(result, r.transition(chunk, &marks, read, pending));
    if case["accepted"] == false {
        assert!(
            matches!(result, Err(Error::Deferred(_))),
            "{} {result:?}",
            case["name"]
        );
        return false;
    }
    let t = result.unwrap();
    assert_eq!(trace.marks, [source]);
    assert_eq!(t.changes.len(), 1);
    assert_eq!(t.changes[0].position, target);
    assert_eq!(t.changes[0].before, cells[&target]);
    assert_eq!(case["result"], t.changes[0].after.get());
    let events = case["events"].as_array().unwrap();
    let schedules = events
        .iter()
        .filter(|e| e[0] == "schedule")
        .map(|e| json!([0, true, e[7] == 1, [e[4], e[1], e[2], e[3], e[5], 0]]));
    assert_eq!(trace.attempts, schedules.collect::<Vec<_>>());
    let shapes = events.iter().filter(|e| e[0] == "shape").map(|e| {
        let at: Pos = serde_json::from_value(json!([e[1], e[2], e[3]])).unwrap();
        json!([0, e[1], e[2], e[3], cells[&at].get(), e[4], e[5], e[6]])
    });
    assert_eq!(trace.callbacks, shapes.collect::<Vec<_>>());
    let mut packed = Vec::new();
    if prior {
        packed.push(case["packed"][0].clone());
    }
    packed.extend(t.queues.ticks.into_iter().map(saved));
    assert_eq!(case["packed"], Value::Array(packed));
    true
}

fn verify_owner(r: &Rules, owner: &Value) {
    let cells = positions(owner);
    let read = |at| cells.get(&at).copied();
    let chunk = [1027, 1031];
    assert_eq!(owner["chunk"], json!(chunk));
    let marks: [Vec<u16>; 24] = serde_json::from_value(owner["marks"].clone()).unwrap();
    assert_eq!(marks.iter().map(Vec::len).sum::<usize>(), 21);
    let t = r.transition(chunk, &marks, read, |_, _| false).unwrap();
    assert_eq!(t.changes.len(), 1);
    assert_eq!(t.changes[0].position, [16443, -24, 16502]);
    assert_eq!(t.changes[0].after.get(), 90);
    assert_eq!(
        owner["local_fluid_ticks"],
        Value::Array(t.queues.ticks.iter().copied().map(saved).collect())
    );
    let mut east = input(&[]);
    assert_eq!(owner["east_mark"], json!([0, 896]));
    east[4].push(896);
    let columns = [
        Column {
            chunk,
            marks: &marks,
        },
        Column {
            chunk: [1028, 1031],
            marks: &east,
        },
    ];
    let both = r
        .transition_window(&columns, read, |_, _| false, |_| None)
        .unwrap();
    assert_eq!(both.changes.len(), 6);
    assert_eq!(both.changes[0], t.changes[0]);
    let mut ticks = Vec::new();
    for tick in both.queues.ticks {
        let [x, _, z] = tick.position;
        if [x >> 4, z >> 4] == chunk {
            assert!(matches!(tick.kind, Kind::Water | Kind::FlowingWater));
            ticks.push(saved(tick));
        }
    }
    assert_eq!(owner["final_fluid_ticks"], Value::Array(ticks));
    assert_eq!(owner["final_block_ticks"], json!([]));
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and CRABGEN_WATER_263"]
fn stock_water_placement_and_frozen_owner() {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let r = Rules::load(&BlockRegistry::load(&pack).unwrap()).unwrap();
    let dir = PathBuf::from(env::var_os("CRABGEN_WATER_263").unwrap());
    let fixture: Value =
        serde_json::from_slice(&fs::read(dir.join("water.json")).unwrap()).unwrap();
    assert_eq!(fixture["data_version"], 5023);
    let cases = fixture["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 13);
    assert_eq!(cases.iter().filter(|c| verify_pocket(&r, c)).count(), 6);
    verify_owner(&r, &fixture["column"]);
}

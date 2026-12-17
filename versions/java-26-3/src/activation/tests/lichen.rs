use super::*;

#[test]
fn unsupported_dry_face_changes_once_and_needs_all_reads() {
    let rules = rules();
    let pos = [0, -64, 0];
    let read = |at| Some(StateId::new(if at == pos { 13 } else { 0 }));
    let pending = |_, _| false;
    let marks = input(&[0, 0]);
    // The old queue-only caller cannot apply a block mutation.
    assert_eq!(
        rules.plan([0, 0], &marks, read, pending),
        Err(Error::Deferred(pos))
    );
    let result = rules.transition([0, 0], &marks, read, pending).unwrap();
    assert_eq!(
        result.changes,
        [Change {
            position: pos,
            before: StateId::new(13),
            after: rules.air
        }]
    );
    assert_eq!(result.queues, Plan::default());
    // Losing the last face at the first read still needs the sixth neighbor.
    let up = add(pos, UP);
    let incomplete = |at| if at == up { None } else { read(at) };
    assert_eq!(
        rules.transition([0, 0], &marks, incomplete, pending),
        Err(Error::Missing(up))
    );
}

#[test]
fn partial_loss_requires_a_bound_state_and_never_guesses_support() {
    let mut rules = rules();
    let pos = [0, -64, 0];
    rules.states.push(Cell::Lichen {
        attached: 3,
        wet: false,
    });
    let attempt = |rules: &Rules, east| {
        rules.transition(
            [0, 0],
            &input(&[0, 0]),
            |at| {
                Some(StateId::new(if at == pos {
                    15
                } else if at == add(pos, EAST) {
                    east
                } else {
                    1
                }))
            },
            |_, _| false,
        )
    };
    assert_eq!(attempt(&rules, 0), Err(Error::Registry));
    rules.dry_lichen[1] = Some(StateId::new(13));
    assert_eq!(attempt(&rules, 6), Err(Error::Deferred(pos)));
    let result = attempt(&rules, 0).unwrap();
    assert_eq!(
        result.changes,
        [Change {
            position: pos,
            before: StateId::new(15),
            after: StateId::new(13)
        }]
    );
    assert_eq!(result.queues, Plan::default());
}

fn replay(rules: &Rules, case: &Value) -> (usize, usize) {
    let pos: Pos = serde_json::from_value(case["pos"].clone()).unwrap();
    let [x, y, z] = pos;
    let before = StateId::new(serde_json::from_value(case["initial"].clone()).unwrap());
    let neighbors: [u16; 6] = serde_json::from_value(case["neighbors"].clone()).unwrap();
    let results: Vec<u16> = serde_json::from_value(case["results"].clone()).unwrap();
    let mut marks = input(&[]);
    let packed = u16::try_from((x & 15) | ((y & 15) << 4) | ((z & 15) << 8)).unwrap();
    marks[usize::try_from((y + 64) / 16).unwrap()] = vec![packed; results.len()];
    let read = |at| {
        if at == pos {
            return Some(before);
        }
        SHAPES
            .iter()
            .position(|&face| add(pos, face) == at)
            .map(|i| StateId::new(neighbors[i]))
    };
    let mut events = Events::default();
    let result = rules
        .evaluate(
            [x >> 4, z >> 4],
            &marks,
            read,
            |_, _| false,
            &mut events,
            Some(Overlay::default()),
        )
        .unwrap();
    assert_eq!(case["marks"], results.len());
    assert_eq!(case["ticks"], 0);
    assert_eq!(result.queues, Plan::default());
    assert_eq!(events.marks, vec![pos; results.len()]);
    let mut expected_reads = Vec::new();
    for visit in 0..results.len() {
        for face in SHAPES {
            let [nx, ny, nz] = add(pos, face);
            expected_reads.push(json!([visit, nx, ny, nz]));
        }
    }
    assert_eq!(events.reads, expected_reads);
    let after = StateId::new(results[0]);
    assert!(results.iter().all(|&id| id == after.get()));
    let changed = before != after;
    assert_eq!(result.changes.len(), usize::from(changed));
    if changed {
        assert_eq!(
            result.changes,
            [Change {
                position: pos,
                before,
                after
            }]
        );
    }
    (results.len(), usize::from(changed))
}

#[test]
#[ignore = "requires local CRABGEN_DATA_263 and CRABGEN_LICHEN_263"]
fn stock_dry_lichen_faces() {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let rules = Rules::load(&BlockRegistry::load(&pack).unwrap()).unwrap();
    let folder = PathBuf::from(env::var_os("CRABGEN_LICHEN_263").unwrap());
    let data: Value =
        serde_json::from_slice(&fs::read(folder.join("lichen.json")).unwrap()).unwrap();
    assert_eq!(data["version"], 1);
    assert_eq!(data["data_version"], 5023);
    assert_eq!(
        data["faces"],
        json!(["west", "east", "north", "south", "down", "up"])
    );
    let cases = data["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 730);
    let mut visits = 0;
    let mut changes = 0;
    for case in cases {
        let (count, updates) = replay(&rules, case);
        visits += count;
        changes += updates;
    }
    assert_eq!((visits, changes), (1459, 667));
}

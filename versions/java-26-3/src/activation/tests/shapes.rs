use super::*;

#[test]
fn callback_targets_get_distinct_falling_ticks_and_keep_prior_keys() {
    for (id, kind) in [(2, Kind::Gravel), (7, Kind::Sand)] {
        let side = [-13, -61, -14];
        let cap = [-14, -60, -14];
        let read = |pos| {
            if pos == side || pos == cap {
                Some(StateId::new(id))
            } else {
                column(pos)
            }
        };
        let transition = rules()
            .transition([-1, -1], &input(&[0x222, 0x232, 0x233]), read, |k, pos| {
                k == kind && pos == cap
            })
            .unwrap();
        assert_eq!(transition.changes.len(), 2);
        let ticks = transition.queues.ticks;
        let falling = ticks.iter().filter(|t| t.kind == kind).collect::<Vec<_>>();
        assert_eq!(falling.len(), 1);
        assert_eq!(falling[0].position, side);
        assert_eq!(falling[0].order, 2);
        assert_eq!(ticks.last().unwrap().kind, Kind::BubbleColumn);
        assert_eq!(transition.queues.attempts, 18);
    }
}

#[test]
fn inert_ice_cap_and_unsupported_snow_cap() {
    for (id, supported) in [(12, true), (11, false)] {
        let cap = [-14, -60, -14];
        let read = |pos| {
            if pos == cap {
                Some(StateId::new(id))
            } else {
                column(pos)
            }
        };
        let result = rules().transition([-1, -1], &input(&[0x222]), read, |_, _| false);
        if supported {
            let output = result.unwrap();
            assert_eq!(output.changes.len(), 2);
            assert_eq!(output.queues.attempts, 3);
        } else {
            assert_eq!(result, Err(Error::Deferred(cap)));
        }
    }
}

fn replay(name: &str, chunk: [i32; 2], changes: usize, attempts: u32) {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let rules = Rules::load(&BlockRegistry::load(&pack).unwrap()).unwrap();
    let folder = PathBuf::from(env::var_os("CRABGEN_BUBBLE_SHAPES_263").unwrap());
    let bytes = fs::read(folder.join(format!("{name}.json"))).unwrap();
    let case: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(case["case"], name);
    assert_eq!(case["version"], 2);
    assert_eq!(case["synthetic"], chunk == [-1, -1]);
    assert_eq!(case["changes"].as_array().unwrap().len(), changes);
    assert_eq!(case["callbacks"].as_array().unwrap().len(), 6 * changes);
    let plan = check_case(&rules, chunk, &case).unwrap();
    assert_eq!(plan.attempts, attempts);
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and synthetic CRABGEN_BUBBLE_SHAPES_263"]
fn stock_caps() {
    for name in ["gravel", "sand", "pending"] {
        replay(name, [-1, -1], 3, 37);
    }
    for name in ["ice", "air", "stone"] {
        replay(name, [-1, -1], 3, 32);
    }
    replay("single", [-1, -1], 1, 17);
}

#[test]
#[ignore = "requires CRABGEN_DATA_263 and natural CRABGEN_BUBBLE_SHAPES_263"]
fn stock_natural_neighbors() {
    replay("1028.1016", [1028, 1016], 16, 116);
    replay("1031.1015", [1031, 1015], 10, 83);
}

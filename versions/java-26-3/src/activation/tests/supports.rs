//! Ordered stock visits and conservative handling of possible fluid spread.

use super::*;

#[test]
fn confined_lava_defers_mixing_flow_and_missing_faces() {
    let rules = rules();
    let pos = [4, -60, 4];
    let marks = input(&[0x444]);
    let run = |center, other: Option<u16>| {
        rules.plan(
            [0, 0],
            &marks,
            |at| match at {
                [4, -60, 4] => Some(StateId::new(center)),
                [4, -60, 5] => other.map(StateId::new),
                _ => Some(StateId::new(1)),
            },
            |_, _| false,
        )
    };
    assert_eq!(run(14, Some(1)), Ok(Plan::default()));
    assert_eq!(run(14, Some(14)), Ok(Plan::default()));
    for other in [0, 3, 4, 6] {
        assert_eq!(run(14, Some(other)), Err(Error::Deferred(pos)));
    }
    assert_eq!(run(3, Some(14)), Err(Error::Deferred(pos)));
    assert_eq!(run(14, None), Err(Error::Missing([4, -60, 5])));
}

#[test]
#[ignore = "requires stock CRABGEN_DATA_263 and CRABGEN_SUPPORTS_263 probes"]
fn stock_supports_and_lava() {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let rules = Rules::load(&BlockRegistry::load(&pack).unwrap()).unwrap();
    let folder = PathBuf::from(env::var_os("CRABGEN_SUPPORTS_263").unwrap());
    let fixture = |name: &str| -> Value {
        let bytes = fs::read(folder.join(format!("{name}.json"))).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    };
    for (name, reads, attempts, accepted) in [("supports", 2400, 1080, 180), ("lava", 240, 0, 0)] {
        let case = fixture(name);
        assert_eq!(case["case"], name);
        assert_eq!(case["synthetic"], true);
        assert_eq!(case["reads"].as_array().unwrap().len(), reads);
        let plan = check_case(&rules, [-1, -1], &case).unwrap();
        assert_eq!((plan.attempts, plan.ticks.len()), (attempts, accepted));
    }
    let negative = fixture("lava-controls");
    assert_eq!(negative["version"], 1);
    assert_eq!(negative["data_version"], 5023);
    assert_eq!(negative["chunk"], json!([-1, -1]));
    let controls = negative["controls"].as_array().unwrap();
    assert_eq!(controls.len(), 27);
    for case in controls {
        check_lava_control(&rules, case);
    }
}

fn check_lava_control(rules: &Rules, case: &Value) {
    let marks: [Vec<u16>; 24] = serde_json::from_value(case["marks"].clone()).unwrap();
    let cells: Vec<[i32; 4]> = serde_json::from_value(case["cells"].clone()).unwrap();
    let states = cells
        .into_iter()
        .map(|[x, y, z, id]| ([x, y, z], StateId::new(u16::try_from(id).unwrap())))
        .collect::<BTreeMap<_, _>>();
    let mut lookups = Vec::new();
    let result = rules.transition(
        [-1, -1],
        &marks,
        |at| {
            let id = states.get(&at).copied()?;
            lookups.push(at);
            Some(id)
        },
        |_, _| panic!("rejected lava scheduled a tick"),
    );
    assert_eq!(case["resolved"], false);
    if case["reason"] == "missing" {
        assert!(matches!(result, Err(Error::Missing(_))));
    } else {
        assert_eq!(result, Err(Error::Deferred([-8, -60, -8])));
    }
    assert_eq!(lookups.first(), Some(&[-8, -60, -8]));
    assert_eq!(case["reads"], json!(lookups[1..]), "{}", case["case"]);
}

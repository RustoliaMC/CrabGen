use super::*;

// A two-high column over magma at X=-1 reaches across the origin.
// The neighboring mark uses a separate gravel tick key.
fn water_edge(pos: Pos) -> Option<StateId> {
    if !(-64..320).contains(&pos[1]) {
        return None;
    }
    Some(StateId::new(match pos {
        [-1, -63, 2] => 5,
        [-1, -62 | -61, 2] | [0, -62, 2] => 3,
        [2, -62, 2] => 2,
        _ => 1,
    }))
}

#[test]
fn require_the_destination_and_preserve_global_callback_order() {
    let rules = rules();
    let left = Column {
        chunk: [-1, 0],
        marks: &input(&[0x22f, 0x23f]),
    };
    let right = Column {
        chunk: [0, 0],
        marks: &input(&[0x222]),
    };
    let run = |columns: &[Column<'_>], existing| {
        rules.transition_window(
            columns,
            water_edge,
            |kind, pos| existing && kind == Kind::Water && pos == [0, -62, 2],
            |_| None,
        )
    };
    assert_eq!(run(&[left], false), Err(Error::Destination([0, 0])));
    let result = run(&[left, right], false).unwrap();
    assert_eq!(result.changes.len(), 2);
    let queue = result.queues;
    assert_eq!(queue.attempts, 16);
    assert_eq!(
        queue
            .ticks
            .iter()
            .map(|t| (t.kind, t.position, t.order))
            .collect::<Vec<_>>(),
        [
            (Kind::Water, [0, -62, 2], 0),
            (Kind::Water, [-1, -61, 2], 1),
            (Kind::Water, [-1, -62, 2], 2),
            (Kind::BubbleColumn, [-1, -61, 2], 8),
            (Kind::Gravel, [2, -62, 2], 10),
        ]
    );
    let prior = run(&[left, right], true).unwrap().queues;
    assert_eq!(prior.ticks, queue.ticks[1..]);
    assert_eq!(prior.attempts, queue.attempts);
    let reversed = run(&[right, left], false).unwrap();
    assert_eq!(reversed.queues.ticks[0].kind, Kind::Gravel);
    assert_eq!(reversed.queues.ticks[1].order, 6);
    assert_eq!(reversed.changes, result.changes);
}

#[test]
fn reject_invalid_windows_and_discard_a_successful_prefix() {
    let rules = rules();
    let left = Column {
        chunk: [-1, 0],
        marks: &input(&[0x22f]),
    };
    let right = Column {
        chunk: [0, 0],
        marks: &input(&[4096]),
    };
    let far = Column {
        chunk: [2, 0],
        ..right
    };
    let run = |columns: &[Column<'_>]| {
        rules.transition_window(columns, water_edge, |_, _| false, |_| None)
    };
    assert_eq!(run(&[]), Err(Error::Window));
    assert_eq!(run(&[left, left]), Err(Error::Window));
    assert_eq!(run(&[left, far]), Err(Error::Window));
    assert_eq!(run(&[left; 10]), Err(Error::Window));
    assert_eq!(run(&[left, right]), Err(Error::Offset(4096)));
    let missing = |p| {
        if p == [0, -61, 2] {
            None
        } else {
            water_edge(p)
        }
    };
    assert_eq!(
        rules.transition_window(&[left, right], missing, |_, _| false, |_| None),
        Err(Error::Missing([0, -61, 2]))
    );
}

#[test]
fn edge_mushroom_needs_the_read_border_but_adds_no_neighbor_work() {
    let pos = [-1, -62, 2];
    let neighbor = [0, -62, 2];
    let run = |missing| {
        rules().transition_with_light(
            [-1, 0],
            &input(&[0x22f]),
            |at| {
                if at == neighbor && missing {
                    None
                } else {
                    Some(StateId::new(if at == pos { 8 } else { 1 }))
                }
            },
            |_, _| unreachable!(),
            |_| Some(13),
        )
    };
    assert_eq!(run(true), Err(Error::Missing(neighbor)));
    let output = run(false).unwrap();
    assert_eq!(
        output.changes,
        [Change {
            position: pos,
            before: StateId::new(8),
            after: StateId::new(0),
        }]
    );
    assert_eq!(output.queues, Plan::default());
}

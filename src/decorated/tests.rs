use super::*;

#[test]
fn halos_cross_the_origin_without_adding_targets() {
    let plan = ChunkPlan::square(512, 0, 0).unwrap();
    let grid = Grid::new(&plan).unwrap();
    assert_eq!(grid.first, [-19, -19]);
    assert_eq!(grid.last, [18, 18]);
    assert_eq!(grid.positions().count(), 38 * 38);
    assert_eq!(grid.positions().nth(38), Some([-19, -18]));
    assert_eq!(plan.chunk_count(), 1024);
    let mut counts = [0; 3];
    for at in grid.positions() {
        let slot = match grid.stage(at) {
            Some(record::Stage::Terrain) => 0,
            Some(record::Stage::InitializeLight) => 1,
            Some(record::Stage::Full(..)) => panic!("lighting is unavailable on partial records"),
            None => 2,
        };
        counts[slot] += 1;
    }
    assert_eq!(counts, [148, 272, 1024]);
}

#[test]
fn rejects_oversize_and_world_boundary_before_allocating() {
    for plan in [
        ChunkPlan::square(512, 1, 0),
        ChunkPlan::square(1, 29_999_983, 0),
        ChunkPlan::square(1, -29_999_984, 0),
    ] {
        assert!(matches!(Grid::new(&plan.unwrap()), Err(Error::Bounds)));
    }
}

#[test]
fn collection_preserves_input_order_and_rejects_missing_results() {
    let mut pool = Pool::new(3, 1, 3).unwrap();
    let stop = Cancellation::default();
    let run =
        |pool: &mut Pool, n| parallel(pool, &stop, (0..17).rev(), n, 1, |_| (), |(), i| Ok(i));
    assert_eq!(
        run(&mut pool, 17).unwrap(),
        (0..17).rev().collect::<Vec<_>>()
    );
    assert!(matches!(run(&mut pool, 18), Err(Error::Incomplete(_))));
    stop.cancel();
    assert!(matches!(run(&mut pool, 17), Err(Error::Cancelled)));
}

#[test]
#[ignore = "requires the verified 26.4 cache with reports"]
fn camp_dispatch_saves_both_cushions() {
    use crabgen_nbt::{Limits, Tag, decode};
    let pack = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let mut pool = Pool::new(2, 1, 16 << 20).unwrap();
    let result = Trial {
        plan: ChunkPlan::square(16, 184, -184).unwrap(),
        seed: 0,
        structures: true,
    }
    .run(&pack, &mut pool, &Cancellation::default())
    .unwrap();
    assert!(result.missing.is_empty());
    assert_eq!(result.records.len(), 1);
    let chunk = &result.records[0];
    assert_eq!(chunk.position, [11, -12]);
    assert_eq!(chunk.residents, 2);
    let doc = decode(chunk.entities.as_deref().unwrap(), Limits::default()).unwrap();
    let entities = doc.root["Entities"].as_list().unwrap();
    let cushions = entities
        .iter()
        .filter_map(Tag::as_compound)
        .filter(|e| e["id"].as_str() == Some("minecraft:cushion"))
        .collect::<Vec<_>>();
    assert_eq!(cushions.len(), 2);
    assert_ne!(cushions[0]["UUID"], cushions[1]["UUID"]);
}

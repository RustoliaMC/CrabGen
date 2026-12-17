//! Small, cache-independent checks that run without a private profile.
use super::*;
use crabgen_worldgen::random::{RandomSource, Xoroshiro};

#[test]
fn influence_contexts_never_share_results() {
    use crate::beardifier::{Adjustment, Beardifier, Rigid};
    let mut graph = example();
    graph.final_density = Id(graph.nodes.len());
    graph.nodes.push(Node::Beardifier);
    let rigid = Rigid::new([0, 0, 0], [4, 7, 4], Adjustment::Bury, 0).unwrap();
    let pieces = Beardifier::new(vec![rigid], Vec::new());
    let fresh = graph.volume_sampler();
    let adjusted = graph.volume_with_structures(&pieces);
    let at = [0, 0, 0];
    assert_eq!(fresh.density(at).to_bits(), 0);
    assert!(adjusted.density(at) > 0.0);
    assert_eq!(adjusted.density(at).to_bits(), pieces.sample(at).to_bits());
    assert_eq!(fresh.density(at).to_bits(), 0);
}

fn example() -> Router {
    let nodes = vec![
        Node::Gradient {
            from: -1024,
            to: 1024,
            base: -1024.0,
            slope: 1.0,
        },
        Node::Constant(-1.0),
        Node::Constant(1.0),
        Node::Range {
            input: Id(0),
            min: -8.0,
            max: 8.0,
            inside: Id(2),
            outside: Id(1),
        },
        Node::Upscale(Grid::new([4, 8, 4]).unwrap(), Id(0)),
        Node::Surface {
            density: Id(3),
            upper: Id(2),
            lower: -64,
            step: 8,
        },
        Node::Interval {
            input: Id(0),
            thresholds: vec![0.0],
            choices: vec![Id(1), Id(2)],
        },
    ];
    Router {
        preset: super::NoisePreset::Normal,
        key: Xoroshiro::new(0).fork_positional(),
        nodes,
        names: BTreeMap::new(),
        climate: [Id(3); 6],
        aquifer: [Id(6); 6],
        final_density: Id(4),
        surface: Id(5),
    }
}

#[test]
fn inclusive_lower_bounds_and_cell_search() {
    let graph = example();
    let point = graph.sampler();
    let sign = |y| point.climate([-1, y, 100])[0].is_sign_positive();
    assert!(!sign(-9));
    assert!(sign(-8));
    assert!(sign(7));
    assert!(!sign(8));
    assert!(
        point
            .aquifer(AquiferField::Barrier, [0, -1, 0])
            .is_sign_negative()
    );
    assert!(
        point
            .aquifer(AquiferField::Barrier, [0, 0, 0])
            .is_sign_positive()
    );
    assert_eq!(point.surface([0, 4, 0]).to_bits(), 0.0f32.to_bits());
}

#[test]
fn colliding_grid_coordinates_and_worker_histories() {
    let graph = example();
    let heights = [-63_i16, 329, -455, 329, -63];
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let worker = graph.volume_sampler();
            for y in heights {
                assert_eq!(
                    worker.density([-3, i32::from(y), -5]).to_bits(),
                    f32::from(y).to_bits()
                );
            }
        });
        let worker = graph.sampler();
        for y in heights.into_iter().rev() {
            assert_eq!(
                worker.density([-3, i32::from(y), -5]).to_bits(),
                f32::from(y).to_bits()
            );
        }
    });
}

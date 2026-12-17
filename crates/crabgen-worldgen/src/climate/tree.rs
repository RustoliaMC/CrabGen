//! Stable bulk loading for the Java climate R-tree.

use super::Parameters;

const AXES: usize = 7;
const FANOUT: usize = 19;

#[derive(Debug)]
pub(super) struct Node {
    bounds: Parameters,
    children: Children,
}

#[derive(Debug)]
enum Children {
    Row(usize),
    Branch(Box<[Node]>),
}

impl Parameters {
    fn cover(rows: &[Self], indices: &[usize]) -> Self {
        // Every bucket is a nonempty slice of validated row indices.
        let mut bounds = rows[indices[0]];
        for &index in &indices[1..] {
            for (target, axis) in bounds.0.iter_mut().zip(&rows[index].0) {
                target.min = target.min.min(axis.min);
                target.max = target.max.max(axis.max);
            }
        }
        bounds
    }

    fn cost(&self) -> i64 {
        self.0.iter().map(|axis| axis.max - axis.min).sum()
    }

    fn centers(&self) -> [i64; AXES] {
        self.0.map(|axis| axis.min.midpoint(axis.max))
    }

    fn sort_key(&self, axis: usize) -> [i64; AXES] {
        let mut key = self.centers();
        key.rotate_left(axis);
        key
    }
}

impl Node {
    pub(super) fn build(rows: &[Parameters]) -> Self {
        let indices = (0..rows.len()).collect::<Vec<_>>();
        Self::branch(rows, indices)
    }

    fn leaf(rows: &[Parameters], index: usize) -> Self {
        Self {
            bounds: rows[index],
            children: Children::Row(index),
        }
    }

    fn branch(rows: &[Parameters], mut indices: Vec<usize>) -> Self {
        if indices.len() == 1 {
            return Self::leaf(rows, indices[0]);
        }
        let bounds = Parameters::cover(rows, &indices);
        let children = if indices.len() <= FANOUT {
            // Stable ordering preserves the incoming order of distinct rows
            // with the same Manhattan distance of their centers to the origin.
            indices
                .sort_by_key(|&index| rows[index].centers().into_iter().map(i64::abs).sum::<i64>());
            indices
                .into_iter()
                .map(|index| Self::leaf(rows, index))
                .collect()
        } else {
            buckets(rows, &mut indices)
                .into_iter()
                .map(|bucket| Self::branch(rows, bucket.indices))
                .collect()
        };
        Self {
            bounds,
            children: Children::Branch(children),
        }
    }

    pub(super) fn search<const MAX_BIAS: i64>(&self, point: &[i64; AXES], best: &mut (i64, usize)) {
        match &self.children {
            Children::Row(index) => *best = (self.bounds.distance::<MAX_BIAS>(point), *index),
            Children::Branch(children) => {
                for child in children {
                    let distance = child.bounds.distance::<MAX_BIAS>(point);
                    // Strict comparison preserves both historical and in-tree ties.
                    if distance < best.0 {
                        if let Children::Row(index) = child.children {
                            *best = (distance, index);
                        } else {
                            child.search::<MAX_BIAS>(point, best);
                        }
                    }
                }
            }
        }
    }
}

struct Bucket {
    bounds: Parameters,
    indices: Vec<usize>,
}

fn buckets(rows: &[Parameters], indices: &mut [usize]) -> Vec<Bucket> {
    // Largest power of 19 strictly smaller than the number of children.
    let size = FANOUT.pow((indices.len() - 1).ilog(FANOUT));
    let mut best = Vec::new();
    let mut best_cost = i64::MAX;
    let mut best_axis = 0;
    for axis in 0..AXES {
        indices.sort_by_key(|&index| rows[index].sort_key(axis));
        let mut cost = 0;
        let mut candidate = Vec::with_capacity(indices.len().div_ceil(size));
        for group in indices.chunks(size) {
            let bounds = Parameters::cover(rows, group);
            cost += bounds.cost();
            candidate.push(Bucket {
                bounds,
                indices: group.to_vec(),
            });
        }
        if cost < best_cost {
            best = candidate;
            best_cost = cost;
            best_axis = axis;
        }
    }
    best.sort_by_key(|bucket| bucket.bounds.sort_key(best_axis).map(i64::abs));
    best
}

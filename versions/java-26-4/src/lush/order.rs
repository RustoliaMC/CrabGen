//! Iteration order of a default Java position set with dense buckets.
//!
//! A patch adds at most one point in each X/Z column. Some sparse patterns
//! collide repeatedly at capacity 64. The resulting red-black tree affects
//! iteration even if the bucket becomes a list again at the next resize.

use super::Pos;

fn spread([x, y, z]: Pos) -> u32 {
    let hash = z
        .wrapping_mul(31)
        .wrapping_add(y)
        .wrapping_mul(31)
        .wrapping_add(x)
        .cast_unsigned();
    hash ^ (hash >> 16)
}

pub(super) fn order_positions(points: &mut [Pos]) {
    if points.len() <= 8 {
        crate::feature_values::order_positions(points);
        return;
    }
    let mut bins = Vec::new();
    bins.resize_with(16, Bin::default);
    for (index, &pos) in points.iter().enumerate() {
        let size = bins.len();
        let slot = spread(pos) as usize & (size - 1);
        let dense = bins[slot].add(pos, size);
        if dense || index + 1 > size * 3 / 4 {
            bins.resize_with(size * 2, Bin::default);
            let (lower, upper) = bins.split_at_mut(size);
            for (before, after) in lower.iter_mut().zip(upper) {
                before.split(after, size);
            }
        }
    }
    for (pos, value) in points.iter_mut().zip(bins.into_iter().flat_map(|b| b.list)) {
        *pos = value;
    }
}

#[derive(Default)]
struct Bin {
    list: Vec<Pos>,
    tree: Option<Box<Tree>>,
}

impl Bin {
    fn add(&mut self, pos: Pos, size: usize) -> bool {
        if let Some(tree) = &mut self.tree {
            // New keys in a tree bucket follow their insertion parent.
            let parent = tree.insert(pos);
            let at = self
                .list
                .iter()
                .position(|&p| p == parent)
                .map_or(self.list.len(), |i| i + 1);
            self.list.insert(at, pos);
            self.promote();
        } else {
            self.list.push(pos);
            if self.list.len() > 8 {
                if size < 64 {
                    return true;
                }
                self.build();
            }
        }
        false
    }

    fn build(&mut self) {
        let mut tree = Box::<Tree>::default();
        for &pos in &self.list {
            tree.insert(pos);
        }
        self.tree = Some(tree);
        self.promote();
    }

    fn promote(&mut self) {
        if let Some(tree) = &self.tree {
            let root = tree.nodes[tree.root].pos;
            if let Some(i) = self.list.iter().position(|&p| p == root) {
                self.list[..=i].rotate_right(1);
            }
        }
    }

    fn split(&mut self, other: &mut Self, bit: usize) {
        let high = |&pos: &Pos| spread(pos) as usize & bit != 0;
        if !self.list.iter().any(high) {
            return;
        }
        if self.list.iter().all(high) {
            std::mem::swap(self, other);
            return;
        }
        self.list.retain(|&pos| {
            if high(&pos) {
                other.list.push(pos);
                false
            } else {
                true
            }
        });
        if self.tree.take().is_some() {
            for bin in [self, other] {
                if bin.list.len() > 6 {
                    bin.build();
                }
            }
        }
    }
}

#[derive(Default)]
struct Tree {
    root: usize,
    nodes: Vec<Node>,
}

struct Node {
    pos: Pos,
    hash: i32,
    parent: Option<usize>,
    child: [Option<usize>; 2],
    red: bool,
}

impl Tree {
    // Links refer only to indices allocated by this tree. For the stock
    // patch dimensions distinct columns have distinct full signed hashes.
    fn insert(&mut self, pos: Pos) -> Pos {
        let hash = spread(pos).cast_signed();
        let index = self.nodes.len();
        self.nodes.push(Node {
            pos,
            hash,
            parent: None,
            child: [None; 2],
            red: index != 0,
        });
        if index == 0 {
            return pos;
        }
        let mut parent = self.root;
        loop {
            let side = usize::from(hash > self.nodes[parent].hash);
            if let Some(next) = self.nodes[parent].child[side] {
                parent = next;
            } else {
                self.nodes[parent].child[side] = Some(index);
                self.nodes[index].parent = Some(parent);
                break;
            }
        }
        self.balance(index);
        self.nodes[parent].pos
    }

    fn balance(&mut self, mut current: usize) {
        while let Some(mut parent) = self.nodes[current].parent {
            if !self.nodes[parent].red {
                break;
            }
            let Some(grand) = self.nodes[parent].parent else {
                break;
            };
            let side = usize::from(self.nodes[grand].child[1] == Some(parent));
            if let Some(uncle) = self.nodes[grand].child[1 - side]
                && self.nodes[uncle].red
            {
                self.nodes[uncle].red = false;
                self.nodes[parent].red = false;
                self.nodes[grand].red = true;
                current = grand;
                continue;
            }
            if self.nodes[parent].child[1 - side] == Some(current) {
                self.rotate(parent, current, 1 - side);
                parent = current;
            }
            self.nodes[parent].red = false;
            self.nodes[grand].red = true;
            self.rotate(grand, parent, side);
            break;
        }
        self.nodes[self.root].red = false;
    }

    fn rotate(&mut self, base: usize, pivot: usize, side: usize) {
        let parent = self.nodes[base].parent;
        let middle = self.nodes[pivot].child[1 - side];
        self.nodes[base].child[side] = middle;
        if let Some(child) = middle {
            self.nodes[child].parent = Some(base);
        }
        self.nodes[pivot].parent = parent;
        if let Some(top) = parent {
            let link = usize::from(self.nodes[top].child[1] == Some(base));
            self.nodes[top].child[link] = Some(pivot);
        } else {
            self.root = pivot;
        }
        self.nodes[pivot].child[1 - side] = Some(base);
        self.nodes[base].parent = Some(pivot);
    }
}

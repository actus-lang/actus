//! The dominator tree of the blocks of a function: which blocks every path
//! from the entry to a block passes through.

use std::collections::{BTreeMap, BTreeSet};

use super::super::{BackendBlock, BackendBlockId};
use super::BackendInstruction;

/// The dominator tree, as the interval that each block spans in a walk of the
/// tree: a block dominates another when its interval holds the other's.
pub(super) struct DominatorTree {
    intervals: BTreeMap<BackendBlockId, (usize, usize)>,
}

impl DominatorTree {
    /// The immediate dominators by the algorithm of Cooper, Harvey and
    /// Kennedy, which visits the blocks in reverse postorder until none
    /// changes.
    pub(super) fn of(entry: BackendBlockId, blocks: &[BackendBlock]) -> Self {
        let order = reverse_postorder(entry, blocks);
        let place: BTreeMap<BackendBlockId, usize> =
            order.iter().enumerate().map(|(place, id)| (*id, place)).collect();
        let predecessors = predecessors(blocks, &place);
        let mut dominator: Vec<Option<usize>> = vec![None; order.len()];
        if let Some(root) = dominator.first_mut() {
            *root = Some(0);
        }
        let mut changed = true;
        while changed {
            changed = false;
            for block in 1..order.len() {
                let nearest = predecessors[block]
                    .iter()
                    .copied()
                    .filter(|predecessor| dominator[*predecessor].is_some())
                    .reduce(|left, right| common_dominator(&dominator, left, right));
                if dominator[block] != nearest {
                    dominator[block] = nearest;
                    changed = true;
                }
            }
        }
        Self { intervals: intervals(&order, &dominator) }
    }

    /// Whether every path from the entry to `block` passes through
    /// `dominator`; no path reaches a block that is not in the tree.
    pub(super) fn dominates(&self, dominator: BackendBlockId, block: BackendBlockId) -> bool {
        let Some((start, end)) = self.intervals.get(&block) else { return true };
        self.intervals
            .get(&dominator)
            .is_some_and(|(outer_start, outer_end)| outer_start <= start && end <= outer_end)
    }
}

/// The blocks that the entry reaches, each before those it dominates.
fn reverse_postorder(entry: BackendBlockId, blocks: &[BackendBlock]) -> Vec<BackendBlockId> {
    let successors: BTreeMap<BackendBlockId, Vec<BackendBlockId>> =
        blocks.iter().map(|block| (block.id, block_targets(block))).collect();
    let mut visited = BTreeSet::from([entry]);
    let mut order = Vec::with_capacity(blocks.len());
    let mut open = vec![(entry, 0)];
    while let Some((block, next)) = open.last_mut() {
        let target = successors.get(block).and_then(|targets| targets.get(*next)).copied();
        *next += 1;
        match target {
            Some(target) if successors.contains_key(&target) && visited.insert(target) => {
                open.push((target, 0));
            }
            Some(_) => {}
            None => {
                order.push(*block);
                open.pop();
            }
        }
    }
    order.reverse();
    order
}

/// The predecessors of each block that has a place in the order, by place.
fn predecessors(
    blocks: &[BackendBlock],
    place: &BTreeMap<BackendBlockId, usize>,
) -> Vec<Vec<usize>> {
    let mut predecessors = vec![Vec::new(); place.len()];
    for block in blocks {
        let Some(from) = place.get(&block.id) else { continue };
        for target in block_targets(block) {
            if let Some(to) = place.get(&target) {
                predecessors[*to].push(*from);
            }
        }
    }
    predecessors
}

/// The nearest block that dominates both `left` and `right`.
fn common_dominator(dominator: &[Option<usize>], mut left: usize, mut right: usize) -> usize {
    while left != right {
        let later = if left > right { &mut left } else { &mut right };
        *later = dominator[*later].expect("a visited block has a dominator");
    }
    left
}

/// The interval of each block in a walk of the tree that `dominator` gives.
fn intervals(
    order: &[BackendBlockId],
    dominator: &[Option<usize>],
) -> BTreeMap<BackendBlockId, (usize, usize)> {
    // A block comes after its dominator in the order, so the blocks it
    // dominates are counted from the last one.
    let mut dominated = vec![1; order.len()];
    for block in (1..order.len()).rev() {
        if let Some(parent) = dominator[block] {
            dominated[parent] += dominated[block];
        }
    }
    let mut start = vec![0; order.len()];
    let mut next = vec![1; order.len()];
    for block in 1..order.len() {
        if let Some(parent) = dominator[block] {
            start[block] = start[parent] + next[parent];
            next[parent] += dominated[block];
        }
    }
    order
        .iter()
        .enumerate()
        .map(|(block, id)| (*id, (start[block], start[block] + dominated[block] - 1)))
        .collect()
}

fn block_targets(block: &BackendBlock) -> Vec<BackendBlockId> {
    block.instructions.last().map_or_else(Vec::new, |instruction| match instruction {
        BackendInstruction::Branch { then_block, else_block, .. } => vec![*then_block, *else_block],
        BackendInstruction::Jump { target, .. } => vec![*target],
        _ => Vec::new(),
    })
}

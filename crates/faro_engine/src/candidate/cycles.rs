//! Iterative Kosaraju traversal with canonical shortest return paths.
//! The caller owns the edge tape, including distinct parallel occurrences.

use super::identity::DeclId;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// A dependency with a written ordinal and caller-specific evidence handle.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Edge<T> {
    /// Structural destination.
    pub to: DeclId,
    /// Position in the body, even when the target repeats.
    pub ordinal: usize,
    /// Reference into the corresponding source or dependency graph.
    pub evidence: T,
}

/// Every vertex has a row, including leaves and unused definitions.
pub(super) type Edges<T> = BTreeMap<DeclId, Vec<Edge<T>>>;

/// Finishing order gives prerequisites first outside cyclic components.
pub(super) struct Order<'a, T> {
    /// Structural IDs, each visited exactly once.
    pub finished: Vec<&'a DeclId>,
    /// All vertices belonging to a cycle, not just those on the witness.
    pub cyclic: BTreeSet<&'a DeclId>,
    /// Canonical start and shortest return path for each cyclic component.
    pub witnesses: Vec<(&'a DeclId, Vec<&'a Edge<T>>)>,
}

/// Display order is byte order of the *whole* qualified spelling. It is
/// never used as the key of a declaration or reference.
pub(super) fn qualified(id: &DeclId) -> String {
    id.namespace
        .iter()
        .chain(id.owners.iter().map(|o| &o.name))
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("::")
}

fn finish<T>(edges: &Edges<T>) -> Vec<&DeclId> {
    let mut order = vec![];
    let mut visited = BTreeSet::new();
    for root in edges.keys() {
        let mut stack = vec![(root, false)];
        while let Some((id, returning)) = stack.pop() {
            if returning {
                order.push(id);
            } else if visited.insert(id) {
                stack.push((id, true));
                if let Some(row) = edges.get(id) {
                    stack.extend(row.iter().rev().map(|edge| (&edge.to, false)));
                }
            }
        }
    }
    order
}

type Reverse<'a> = BTreeMap<&'a DeclId, Vec<&'a DeclId>>;

/// Find all cyclic SCCs and one ordered witness per component. The reverse
/// BFS and path reconstruction inspect edges only within the current SCC.
pub(super) fn analyze<T>(edges: &Edges<T>) -> Order<'_, T> {
    let finished = finish(edges);
    let mut reverse = Reverse::new();
    let mut names = BTreeMap::new();
    for (id, row) in edges {
        names.insert(id, qualified(id));
        for edge in row {
            reverse.entry(&edge.to).or_default().push(id);
        }
    }
    let mut visited = BTreeSet::new();
    let mut cyclic = BTreeSet::new();
    let mut witnesses = vec![];
    for &root in finished.iter().rev() {
        if visited.contains(root) {
            continue;
        }
        let mut members = BTreeSet::new();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if visited.insert(node) {
                members.insert(node);
                stack.extend(reverse.get(node).into_iter().flatten().copied());
            }
        }
        if members.len() == 1
            && !edges
                .get(root)
                .is_some_and(|row| row.iter().any(|e| &e.to == root))
        {
            continue;
        }
        if let Some(&start) = members.iter().min_by_key(|id| names.get(**id)) {
            let mut queue = VecDeque::from([start]);
            let mut distances = BTreeMap::from([(start, 0usize)]);
            while let Some(node) = queue.pop_front() {
                let d = distances
                    .get(node)
                    .copied()
                    .unwrap_or_default()
                    .saturating_add(1);
                for &parent in reverse.get(node).into_iter().flatten() {
                    if members.contains(parent) && !distances.contains_key(parent) {
                        distances.insert(parent, d);
                        queue.push_back(parent);
                    }
                }
            }
            // Minimize remaining distance first. On ties choose the smallest
            // destination/ordinal pair, then repeat for the suffix.
            let mut cursor = start;
            let mut path = vec![];
            while let Some((_, edge)) = edges
                .get(cursor)
                .into_iter()
                .flatten()
                .filter_map(|edge| Some((distances.get(&edge.to)?, edge)))
                .min_by_key(|(d, e)| (*d, names.get(&e.to), e.ordinal))
            {
                path.push(edge);
                cursor = &edge.to;
                if cursor == start {
                    break;
                }
            }
            witnesses.push((start, path));
            cyclic.extend(members);
        }
    }
    witnesses.sort_by_key(|(start, _)| names.get(*start));
    Order {
        finished,
        cyclic,
        witnesses,
    }
}

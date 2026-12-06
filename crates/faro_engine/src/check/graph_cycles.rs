//! AST-independent deterministic elementary cycle detector over ordered adjacency graphs.

use std::collections::{BTreeMap, BTreeSet};

/// Deterministic cycle finder returning canonical witness paths (`A -> B -> A`), deduplicated.
#[must_use]
pub fn find_elementary_cycles(edges: &BTreeMap<String, BTreeSet<String>>) -> Vec<Vec<String>> {
    let mut cycles = Vec::new();
    let mut seen_keys: BTreeSet<String> = BTreeSet::new();
    let mut state: BTreeMap<&str, u8> = BTreeMap::new(); // 0=unvisited, 1=visiting, 2=done
    let mut stack: Vec<String> = Vec::new();

    for node in edges.keys() {
        if state.get(node.as_str()).copied().unwrap_or(0) == 0 {
            dfs_cycles(
                node,
                edges,
                &mut state,
                &mut stack,
                &mut seen_keys,
                &mut cycles,
            );
        }
    }
    cycles
}

fn dfs_cycles<'a>(
    u: &'a str,
    edges: &'a BTreeMap<String, BTreeSet<String>>,
    state: &mut BTreeMap<&'a str, u8>,
    stack: &mut Vec<String>,
    seen_keys: &mut BTreeSet<String>,
    cycles: &mut Vec<Vec<String>>,
) {
    state.insert(u, 1);
    stack.push(u.to_owned());
    if let Some(neighbors) = edges.get(u) {
        for v in neighbors {
            match state.get(v.as_str()).copied().unwrap_or(0) {
                0 => dfs_cycles(v, edges, state, stack, seen_keys, cycles),
                1 => {
                    if let Some(pos) = stack.iter().position(|x| x == v) {
                        let mut cycle: Vec<String> = stack[pos..].to_vec();
                        cycle.push(v.clone());
                        let key = cycle.join("->");
                        if seen_keys.insert(key) {
                            cycles.push(cycle);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    stack.pop();
    state.insert(u, 2);
}

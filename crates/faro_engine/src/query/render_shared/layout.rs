//! Deterministic pure-Rust layered DAG layout engine for inline SVG rendering.
//!
//! Uses `BTreeMap`/`BTreeSet` exclusively, fixed ASCII character width estimation (zero OS font
//! queries), Kahn topological layering with lexicographic cycle breaking, 2-pass barycenter
//! crossing reduction, and hard [`MAX_SVG_NODES_PER_DIAGRAM`] / [`MAX_SVG_EDGES_PER_DIAGRAM`] caps.

use std::collections::{BTreeMap, BTreeSet};

use super::{MAX_SVG_EDGES_PER_DIAGRAM, MAX_SVG_NODES_PER_DIAGRAM};

/// Direction of a layered layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutDirection {
    LeftToRight,
    TopToBottom,
}

/// Input node fed to [`compute_layered_layout`].
#[derive(Debug, Clone)]
pub struct LayoutNodeInput {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub group: Option<String>,
    pub lane: usize,
}

/// Input edge fed to [`compute_layered_layout`].
#[derive(Debug, Clone)]
pub struct LayoutEdgeInput {
    pub from: String,
    pub to: String,
}

/// Computed deterministic rectangle for a node.
#[derive(Debug, Clone)]
pub struct PlacedNode {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub layer: usize,
    pub group: Option<String>,
}

/// Computed deterministic bounding box for a cluster group (e.g. namespace container).
#[derive(Debug, Clone)]
pub struct PlacedGroup {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Computed deterministic SVG path for an edge.
#[derive(Debug, Clone)]
pub struct PlacedEdge {
    pub index: usize,
    pub path_d: String,
    pub label_x: i32,
    pub label_y: i32,
    pub is_back_edge: bool,
}

/// Complete deterministic layout output for a diagram.
#[derive(Debug, Clone)]
pub struct LayoutOutput {
    pub width: i32,
    pub height: i32,
    pub nodes: BTreeMap<String, PlacedNode>,
    pub groups: Vec<PlacedGroup>,
    pub edges: Vec<PlacedEdge>,
    pub truncated_nodes: Option<(usize, usize)>,
    pub truncated_edges: Option<(usize, usize)>,
}

/// Deterministic fixed-metric width estimator (pure integer math, platform-independent).
#[must_use]
pub fn estimate_box_width(title: &str, subtitle: &str, min_w: i32, max_w: i32) -> i32 {
    let title_chars = i32::try_from(title.chars().count()).unwrap_or(64);
    let sub_chars = i32::try_from(subtitle.chars().count()).unwrap_or(64);
    let needed = (title_chars * 8).max(sub_chars * 7) + 28;
    needed.clamp(min_w, max_w)
}

/// Computes a deterministic layered DAG layout for `raw_nodes` and `raw_edges`.
#[allow(clippy::too_many_lines)]
#[must_use]
pub fn compute_layered_layout(
    raw_nodes: &[LayoutNodeInput],
    raw_edges: &[LayoutEdgeInput],
    direction: LayoutDirection,
) -> LayoutOutput {
    let mut truncated_nodes = None;
    let nodes_slice = if raw_nodes.len() > MAX_SVG_NODES_PER_DIAGRAM {
        truncated_nodes = Some((MAX_SVG_NODES_PER_DIAGRAM, raw_nodes.len()));
        &raw_nodes[..MAX_SVG_NODES_PER_DIAGRAM]
    } else {
        raw_nodes
    };

    let kept_ids: BTreeSet<&str> = nodes_slice.iter().map(|n| n.id.as_str()).collect();
    let filtered_edges: Vec<(usize, &LayoutEdgeInput)> = raw_edges
        .iter()
        .enumerate()
        .filter(|(_, e)| kept_ids.contains(e.from.as_str()) && kept_ids.contains(e.to.as_str()))
        .collect();

    let mut truncated_edges = None;
    let edges_slice = if filtered_edges.len() > MAX_SVG_EDGES_PER_DIAGRAM {
        truncated_edges = Some((MAX_SVG_EDGES_PER_DIAGRAM, filtered_edges.len()));
        &filtered_edges[..MAX_SVG_EDGES_PER_DIAGRAM]
    } else {
        &filtered_edges[..]
    };

    if nodes_slice.is_empty() {
        return LayoutOutput {
            width: 320,
            height: 96,
            nodes: BTreeMap::new(),
            groups: Vec::new(),
            edges: Vec::new(),
            truncated_nodes,
            truncated_edges,
        };
    }

    let node_by_id: BTreeMap<&str, &LayoutNodeInput> =
        nodes_slice.iter().map(|n| (n.id.as_str(), n)).collect();

    // 1. Kahn topological layering with deterministic lexicographic cycle-breaking.
    let mut in_deg: BTreeMap<&str, usize> =
        nodes_slice.iter().map(|n| (n.id.as_str(), 0)).collect();
    let mut adj: BTreeMap<&str, BTreeSet<&str>> = nodes_slice
        .iter()
        .map(|n| (n.id.as_str(), BTreeSet::new()))
        .collect();
    let mut rev_adj: BTreeMap<&str, BTreeSet<&str>> = nodes_slice
        .iter()
        .map(|n| (n.id.as_str(), BTreeSet::new()))
        .collect();

    for (_, e) in edges_slice {
        if e.from != e.to
            && adj
                .entry(e.from.as_str())
                .or_default()
                .insert(e.to.as_str())
        {
            *in_deg.entry(e.to.as_str()).or_insert(0) += 1;
            rev_adj
                .entry(e.to.as_str())
                .or_default()
                .insert(e.from.as_str());
        }
    }

    let mut remaining: BTreeSet<&str> = kept_ids;
    let mut ready: BTreeSet<&str> = in_deg
        .iter()
        .filter_map(|(&id, &d)| (d == 0).then_some(id))
        .collect();
    let mut topo_order: Vec<&str> = Vec::with_capacity(nodes_slice.len());
    let mut layer_of: BTreeMap<&str, usize> = BTreeMap::new();

    while !remaining.is_empty() {
        let next = if let Some(&u) = ready.first() {
            ready.remove(u);
            u
        } else if let Some(&u) = remaining.first() {
            // Deterministic cycle break: smallest remaining ID.
            u
        } else {
            break;
        };
        if !remaining.remove(next) {
            continue;
        }
        topo_order.push(next);
        let u_layer = layer_of.get(next).copied().unwrap_or(0);
        layer_of.entry(next).or_insert(u_layer);
        if let Some(nbrs) = adj.get(next) {
            for &v in nbrs {
                if remaining.contains(v) {
                    let entry = layer_of.entry(v).or_insert(0);
                    *entry = (*entry).max(u_layer + 1);
                    if let Some(d) = in_deg.get_mut(v) {
                        *d = d.saturating_sub(1);
                        if *d == 0 {
                            ready.insert(v);
                        }
                    }
                }
            }
        }
    }

    let max_layer = layer_of.values().copied().max().unwrap_or(0);
    let mut layers: Vec<Vec<&str>> = vec![Vec::new(); max_layer + 1];
    for id in topo_order {
        let l = layer_of.get(id).copied().unwrap_or(0);
        layers[l].push(id);
    }

    // Initial deterministic sort within each layer by (lane, group, id).
    for layer in &mut layers {
        layer.sort_by(|a, b| {
            let na = node_by_id[a];
            let nb = node_by_id[b];
            na.lane
                .cmp(&nb.lane)
                .then_with(|| na.group.cmp(&nb.group))
                .then_with(|| a.cmp(b))
        });
    }

    // 2. Two-pass deterministic barycenter crossing reduction (preserving lane grouping).
    for _ in 0..2 {
        // Forward sweep
        for l in 1..layers.len() {
            let prev_pos: BTreeMap<&str, usize> = layers[l - 1]
                .iter()
                .enumerate()
                .map(|(i, &id)| (id, i))
                .collect();
            layers[l].sort_by(|a, b| {
                let na = node_by_id[a];
                let nb = node_by_id[b];
                let ba = barycenter_key(rev_adj.get(a), &prev_pos);
                let bb = barycenter_key(rev_adj.get(b), &prev_pos);
                na.lane
                    .cmp(&nb.lane)
                    .then_with(|| ba.cmp(&bb))
                    .then_with(|| a.cmp(b))
            });
        }
        // Backward sweep
        for l in (0..layers.len().saturating_sub(1)).rev() {
            let next_pos: BTreeMap<&str, usize> = layers[l + 1]
                .iter()
                .enumerate()
                .map(|(i, &id)| (id, i))
                .collect();
            layers[l].sort_by(|a, b| {
                let na = node_by_id[a];
                let nb = node_by_id[b];
                let ba = barycenter_key(adj.get(a), &next_pos);
                let bb = barycenter_key(adj.get(b), &next_pos);
                na.lane
                    .cmp(&nb.lane)
                    .then_with(|| ba.cmp(&bb))
                    .then_with(|| a.cmp(b))
            });
        }
    }

    // 3. Assign concrete coordinates.
    let mut placed: BTreeMap<String, PlacedNode> = BTreeMap::new();
    let pad_x = 32i32;
    let pad_y = 40i32;
    let gap_major = 68i32;
    let gap_minor = 28i32;
    let node_h = 56i32;

    let mut max_x = 360i32;
    let mut max_y = 140i32;

    match direction {
        LayoutDirection::LeftToRight => {
            let mut cursor_x = pad_x;
            for (l_idx, layer) in layers.iter().enumerate() {
                let mut col_w = 160i32;
                for &id in layer {
                    let n = node_by_id[id];
                    col_w = col_w.max(estimate_box_width(&n.title, &n.subtitle, 150, 260));
                }
                let mut cursor_y = pad_y;
                for &id in layer {
                    let n = node_by_id[id];
                    let w = estimate_box_width(&n.title, &n.subtitle, 150, 260);
                    placed.insert(
                        id.to_owned(),
                        PlacedNode {
                            x: cursor_x,
                            y: cursor_y,
                            w,
                            h: node_h,
                            layer: l_idx,
                            group: n.group.clone(),
                        },
                    );
                    max_x = max_x.max(cursor_x + w + pad_x);
                    max_y = max_y.max(cursor_y + node_h + pad_y);
                    cursor_y += node_h + gap_minor;
                }
                cursor_x += col_w + gap_major;
            }
        }
        LayoutDirection::TopToBottom => {
            let mut cursor_y = pad_y;
            for (l_idx, layer) in layers.iter().enumerate() {
                let mut cursor_x = pad_x;
                for &id in layer {
                    let n = node_by_id[id];
                    let w = estimate_box_width(&n.title, &n.subtitle, 160, 270);
                    placed.insert(
                        id.to_owned(),
                        PlacedNode {
                            x: cursor_x,
                            y: cursor_y,
                            w,
                            h: node_h,
                            layer: l_idx,
                            group: n.group.clone(),
                        },
                    );
                    max_x = max_x.max(cursor_x + w + pad_x);
                    max_y = max_y.max(cursor_y + node_h + pad_y);
                    cursor_x += w + gap_minor;
                }
                cursor_y += node_h + gap_major;
            }
        }
    }

    // 4. Compute deterministic group bounding boxes (e.g. namespace clusters).
    let mut group_bounds: BTreeMap<String, (i32, i32, i32, i32)> = BTreeMap::new();
    for node in placed.values() {
        if let Some(ref g) = node.group {
            let entry = group_bounds.entry(g.clone()).or_insert((
                node.x,
                node.y,
                node.x + node.w,
                node.y + node.h,
            ));
            entry.0 = entry.0.min(node.x);
            entry.1 = entry.1.min(node.y);
            entry.2 = entry.2.max(node.x + node.w);
            entry.3 = entry.3.max(node.y + node.h);
        }
    }
    let groups: Vec<PlacedGroup> = group_bounds
        .into_iter()
        .map(|(name, (x0, y0, x1, y1))| PlacedGroup {
            name,
            x: (x0 - 14).max(4),
            y: (y0 - 24).max(4),
            w: (x1 - x0) + 28,
            h: (y1 - y0) + 36,
        })
        .collect();

    // 5. Route edges deterministically (cubic bezier forward, arched back-edge / self-loop).
    let mut placed_edges = Vec::with_capacity(edges_slice.len());
    for &(orig_idx, e) in edges_slice {
        let (Some(src), Some(dst)) = (placed.get(&e.from), placed.get(&e.to)) else {
            continue;
        };
        let is_self = e.from == e.to;
        let is_back_edge = is_self || dst.layer <= src.layer;
        let (path_d, label_x, label_y) = if is_self {
            let sx = src.x + src.w;
            let sy = src.y + src.h / 3;
            let ex = src.x + src.w;
            let ey = src.y + (src.h * 2) / 3;
            let cx = sx + 42;
            max_x = max_x.max(cx + 56);
            (
                format!("M {sx} {sy} C {cx} {sy}, {cx} {ey}, {ex} {ey}"),
                cx + 6,
                src.y + src.h / 2,
            )
        } else {
            match direction {
                LayoutDirection::LeftToRight => {
                    if is_back_edge {
                        let sx = src.x + src.w / 2;
                        let sy = src.y;
                        let ex = dst.x + dst.w / 2;
                        let ey = dst.y;
                        let arch_y = (sy.min(ey) - 28).max(16);
                        (
                            format!("M {sx} {sy} C {sx} {arch_y}, {ex} {arch_y}, {ex} {ey}"),
                            sx.midpoint(ex),
                            (arch_y - 4).max(12),
                        )
                    } else {
                        let sx = src.x + src.w;
                        let sy = src.y + src.h / 2;
                        let ex = dst.x;
                        let ey = dst.y + dst.h / 2;
                        let mx = sx.midpoint(ex);
                        (
                            format!("M {sx} {sy} C {mx} {sy}, {mx} {ey}, {ex} {ey}"),
                            mx,
                            sy.midpoint(ey) - 6,
                        )
                    }
                }
                LayoutDirection::TopToBottom => {
                    if is_back_edge {
                        let sx = src.x + src.w;
                        let sy = src.y + src.h / 2;
                        let ex = dst.x + dst.w;
                        let ey = dst.y + dst.h / 2;
                        let arch_x = sx.max(ex) + 34;
                        max_x = max_x.max(arch_x + 56);
                        (
                            format!("M {sx} {sy} C {arch_x} {sy}, {arch_x} {ey}, {ex} {ey}"),
                            arch_x + 6,
                            sy.midpoint(ey),
                        )
                    } else {
                        let sx = src.x + src.w / 2;
                        let sy = src.y + src.h;
                        let ex = dst.x + dst.w / 2;
                        let ey = dst.y;
                        let my = sy.midpoint(ey);
                        (
                            format!("M {sx} {sy} C {sx} {my}, {ex} {my}, {ex} {ey}"),
                            sx.midpoint(ex),
                            my - 4,
                        )
                    }
                }
            }
        };
        placed_edges.push(PlacedEdge {
            index: orig_idx,
            path_d,
            label_x,
            label_y,
            is_back_edge,
        });
    }

    LayoutOutput {
        width: max_x + 24,
        height: max_y + 24,
        nodes: placed,
        groups,
        edges: placed_edges,
        truncated_nodes,
        truncated_edges,
    }
}

fn barycenter_key(neighbors: Option<&BTreeSet<&str>>, pos: &BTreeMap<&str, usize>) -> usize {
    let Some(nbrs) = neighbors else {
        return usize::MAX;
    };
    let mut sum = 0usize;
    let mut count = 0usize;
    for &n in nbrs {
        if let Some(&p) = pos.get(n) {
            sum += p * 1000;
            count += 1;
        }
    }
    sum.checked_div(count).unwrap_or(usize::MAX)
}

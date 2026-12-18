//! Independent maximum depth per lock. Keep one numeric scratch row for
//! the whole CFG, then reuse it for the next lock. There is no step × lock
//! matrix of declarations, and joins take maxima rather than adding paths.
use super::{DeclId, Effective, Facts, Retry};
use crate::check::e0_resolve::flows_cfg::{FlatFlowIndex, build_flow_step_adj};
use faro_syntax::syntax::ast_flow::FlowDecl;
use std::collections::{BTreeMap, VecDeque};

#[derive(Default, Clone, Copy)]
struct Depth {
    held: usize,
    hops: usize,
    source: usize,
    queued: bool,
}

struct Node {
    step: usize,
    next: Vec<usize>,
}

pub(super) struct Depths<'a> {
    nodes: Vec<Node>,
    // Only nonzero net changes need storage. An atomic pair has zero effect.
    changes: BTreeMap<&'a DeclId, Vec<(usize, isize)>>,
    // The last unreleased acquisition at a unique predecessor is a bridge
    // from every earlier held lock to the next ordered list.
    pub bridge: Vec<Option<&'a DeclId>>,
}

impl<'a> Depths<'a> {
    pub fn new(
        flow: &FlowDecl,
        flat: &FlatFlowIndex<'_>,
        ports: &[&DeclId],
        facts: &Facts,
        id: &DeclId,
        effective: &'a Effective,
    ) -> Self {
        let retries = &facts.retries[id];
        let adj = build_flow_step_adj(flow, flat);
        let mut changes = BTreeMap::<_, Vec<_>>::new();
        let mut step_ids = BTreeMap::new();
        let mut last = vec![];
        let mut tx = vec![];
        for (i, (info, port)) in flat.steps.iter().zip(ports).enumerate() {
            step_ids.insert(info.step.name.as_str(), i);
            let f = effective.get(port);
            let acquire = f.resources("acquires");
            let release = f.resources("releases");
            let retry = retries.get(&info.step.span.end);
            let attempts = retry
                .filter(|r| {
                    r.tags
                        .iter()
                        .any(|tag| facts.signatures[*port].env.contains_key(tag))
                })
                .and_then(|r| isize::try_from(r.attempts).ok())
                .unwrap_or(1);
            let mut deltas = acquire
                .iter()
                .map(|l| (l, attempts))
                .collect::<BTreeMap<_, _>>();
            for l in release {
                deltas.entry(l).and_modify(|v| *v = 0).or_insert(-1);
            }
            last.push(
                acquire
                    .last()
                    .filter(|l| deltas.get(*l).is_some_and(|d| *d > 0)),
            );
            for (lock, delta) in deltas {
                if delta != 0 {
                    changes.entry(lock).or_default().push((i, delta));
                }
            }
            tx.push(
                info.enclosing_blocks
                    .iter()
                    .rev()
                    .find(|b| info.enclosing_txns.contains(&&b.target))
                    .map(|b| b.span.end),
            );
        }

        if changes.is_empty() {
            return Self {
                nodes: vec![],
                changes,
                bridge: vec![],
            };
        }
        // Step retries are repetitions of just that operation. Transaction
        // retries instead re-enter the block, retaining explicit lock depths.
        // Keep the attempt dimension local to a retrying transaction.
        let mut starts = vec![];
        let mut nodes = vec![];
        for (step, t) in tx.iter().enumerate() {
            let count = t
                .and_then(|end| retries.get(&end))
                .and_then(|r| usize::try_from(r.attempts).ok())
                .unwrap_or(1);
            starts.push(nodes.len());
            nodes.extend((0..count).map(|_| Node { step, next: vec![] }));
        }
        let mut bridge = vec![None; ports.len()];
        let mut predecessor = vec![None; ports.len()];
        for (i, info) in flat.steps.iter().enumerate() {
            let name = info.step.name.as_str();
            let next = adj
                .get(name)
                .into_iter()
                .flatten()
                .filter_map(|s| step_ids.get(s))
                .copied()
                .collect::<Vec<_>>();
            for &n in &next {
                bridge[n] = if predecessor[n].is_none() {
                    last[i]
                } else {
                    None
                };
                predecessor[n] = Some(i);
            }
            let end = starts.get(i + 1).copied().unwrap_or(nodes.len());
            for (attempt, node) in nodes[starts[i]..end].iter_mut().enumerate() {
                node.next.extend(
                    next.iter()
                        .map(|&n| starts[n] + if tx[n] == tx[i] { attempt } else { 0 }),
                );
            }
        }
        let mut out = Self {
            nodes,
            changes,
            bridge,
        };
        out.transactions(flat, ports, facts, retries, &tx, &starts);
        out
    }

    fn transactions(
        &mut self,
        flat: &FlatFlowIndex<'_>,
        ports: &[&DeclId],
        facts: &Facts,
        retries: &BTreeMap<usize, Retry>,
        tx: &[Option<usize>],
        starts: &[usize],
    ) {
        for b in flat.blocks.iter().filter(|b| b.is_transaction) {
            let Some(retry) = retries.get(&b.block.span.end).filter(|r| r.attempts > 1) else {
                continue;
            };
            let members = tx
                .iter()
                .enumerate()
                .filter(|(_, end)| **end == Some(b.block.span.end))
                .map(|(i, _)| i)
                .collect::<Vec<_>>();
            let Some(&first) = members.first() else {
                continue;
            };
            if b.first_step != Some(flat.steps[first].step.name.as_str()) {
                continue;
            }
            for &i in &members {
                let step = flat.steps[i].step;
                let signature = &facts.signatures[ports[i]];
                let may_retry = retry.tags.iter().any(|tag| {
                    (tag == crate::check::e0_resolve::flows::CONFLICT && members.last() == Some(&i))
                        || (signature.env.contains_key(tag)
                            && !step
                                .catch
                                .iter()
                                .chain(
                                    flat.steps[i]
                                        .enclosing_blocks
                                        .iter()
                                        .rev()
                                        .take_while(|inner| inner.span.end != b.block.span.end)
                                        .filter_map(|inner| inner.catch.as_ref()),
                                )
                                .flat_map(|c| &c.arms)
                                .any(|a| a.tags.contains(tag)))
                });
                if may_retry {
                    self.bridge[first] = None;
                    let count = usize::try_from(retry.attempts).unwrap_or(1);
                    for attempt in 1..count {
                        self.nodes[starts[i] + attempt - 1]
                            .next
                            .push(starts[first] + attempt);
                    }
                }
            }
        }
    }
    /// The visitor gets each possible incoming lock once per step, with
    /// one acquisition witness. A strictly improving path revisiting a
    /// node contains a positive cycle and has no finite depth maximum.
    pub fn visit(&self, mut visit: impl FnMut(usize, &'a DeclId, usize)) {
        let mut depths = vec![Depth::default(); self.nodes.len()];
        let mut delta = vec![0isize; self.bridge.len()];
        let mut seen = vec![false; self.bridge.len()];
        let mut queue = VecDeque::new();
        for (lock, events) in &self.changes {
            delta.fill(0);
            seen.fill(false);
            depths.fill(Depth::default());
            for &(i, d) in events {
                delta[i] = d;
            }
            for (n, node) in self.nodes.iter().enumerate() {
                if delta[node.step] > 0 {
                    depths[n].queued = true;
                    queue.push_back(n);
                }
            }
            while let Some(n) = queue.pop_front() {
                depths[n].queued = false;
                let Depth {
                    mut held,
                    hops,
                    mut source,
                    ..
                } = depths[n];
                let node = &self.nodes[n];
                let d = delta[node.step];
                if held != usize::MAX {
                    if held == 0 {
                        source = node.step;
                    }
                    held = held.saturating_add_signed(d);
                }
                for &next in &node.next {
                    let row = &mut depths[next];
                    if held > row.held {
                        row.hops = hops + 1;
                        row.held = if row.hops >= self.nodes.len() {
                            usize::MAX
                        } else {
                            held
                        };
                        row.source = source;
                        if !row.queued {
                            row.queued = true;
                            queue.push_back(next);
                        }
                    }
                }
            }
            for (node, d) in self.nodes.iter().zip(&depths) {
                let step = node.step;
                if !seen[step] && (d.held > 0 || delta[step] > 1) {
                    seen[step] = true;
                    visit(step, lock, if d.held > 0 { d.source } else { step });
                }
            }
        }
    }
}

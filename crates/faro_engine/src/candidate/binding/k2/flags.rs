//! Pass-local positive producers and independent causes of uncertainty.
//! Every link points backwards into a flat arena, including those for cycles.
#[cfg(test)]
use super::tests::cases::measure;
use super::{Refusal, batch::Handle, written::Index};
use std::collections::{BTreeMap, VecDeque};

// Pass only values already used by the walk. The observer never supplies a result.
macro_rules! observe {
    ($event:ident($($arg:ident),*)) => {
        #[cfg(test)]
        observation::$event($($arg),*);
        #[cfg(not(test))]
        let _ = ($(&$arg),*);
    };
}

#[derive(Clone, Copy)]
pub(super) enum Flag {
    Primary,
    Deferred,
}

#[derive(Clone, Copy)]
pub(super) enum Item {
    Present(Flag),
    Invalid(Flag),
    Failed,
    Pending,
    Call(usize),
    Other,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Summary {
    pub first: [Option<usize>; 2],
    failed: Option<usize>,
    pending: Option<usize>,
    cyclic: Option<usize>,
    indeterminate: Option<usize>,
}

impl Summary {
    #[cfg(test)]
    pub(super) const fn witnesses(self) -> [Option<usize>; 4] {
        [self.failed, self.pending, self.cyclic, self.indeterminate]
    }
    pub const fn failed(self) -> bool {
        self.failed.is_some() || self.cyclic.is_some() || self.indeterminate.is_some()
    }

    pub const fn pending(self) -> bool {
        self.pending.is_some()
    }

    fn add(&mut self, head: usize) {
        if let Some(slot) = self.first.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(head);
        }
    }

    const fn cause(&mut self, cause: Cause) -> &mut Option<usize> {
        match cause {
            Cause::Present => &mut self.first[0],
            Cause::Failed => &mut self.failed,
            Cause::Pending => &mut self.pending,
        }
    }

    const fn causes(&mut self) -> [&mut Option<usize>; 4] {
        [
            &mut self.failed,
            &mut self.pending,
            &mut self.cyclic,
            &mut self.indeterminate,
        ]
    }
}

#[derive(Clone, Copy)]
enum Cause {
    Present,
    Failed,
    Pending,
}

type Row = [Summary; 2];
type Edge = (usize, Handle);

#[derive(Default)]
pub(super) struct Flags {
    pub rows: Vec<Row>,
    pub sites: BTreeMap<Handle, usize>,
    pub origins: BTreeMap<Handle, (usize, usize)>,
    // Each entry contains the dense item handle and optional suffix.
    pub(super) links: Vec<(Handle, Option<usize>)>,
}

impl Flags {
    fn link(&mut self, at: Handle, suffix: Option<usize>) -> usize {
        // At most twelve retained heads for this item. Share identical causes.
        for (index, &(item, next)) in self.links.iter().enumerate().rev() {
            if item != at {
                break;
            }
            if next == suffix {
                return index;
            }
        }
        let index = self.links.len();
        #[cfg(test)]
        measure::link(index);
        self.links.push((at, suffix));
        index
    }

    pub fn leaf(&self, mut head: usize) -> Option<(usize, usize)> {
        loop {
            let &(item, next) = self.links.get(head)?;
            #[cfg(test)]
            measure::link_read(head);
            let Some(suffix) = next else {
                return self.origins.get(&item).copied();
            };
            if suffix >= head {
                return None;
            }
            head = suffix;
        }
    }

    fn merge(&mut self, at: Handle, row: &mut Row, child: usize) {
        for (to, mut from) in row.iter_mut().zip(self.rows[child]) {
            for suffix in from.first.into_iter().flatten() {
                if to.first[1].is_none() {
                    to.add(self.link(at, Some(suffix)));
                }
            }
            for (slot, &mut cause) in to.causes().into_iter().zip(from.causes()) {
                if slot.is_none()
                    && let Some(suffix) = cause
                {
                    *slot = Some(self.link(at, Some(suffix)));
                }
            }
        }
    }

    fn summarize(
        &mut self,
        site: usize,
        index: &Index<'_>,
        graph: &Components,
    ) -> Result<(), Refusal> {
        let items = index.items.get(site).ok_or(Refusal::Index)?;
        let location = index.locations.get(site).ok_or(Refusal::Index)?;
        let mut calls = 0usize;
        let condensed = graph.condensed.get(site);
        #[cfg(test)]
        observation::begin_summary(site, condensed);
        let list = index.batch.resolve(location.site)?;
        #[cfg(test)]
        measure::summary_start(site, list.0);
        if self.sites.insert(list, site).is_some() {
            return Err(Refusal::Index);
        }
        let mut row = Row::default();
        for (ordinal, &item) in items.iter().enumerate() {
            let at = index
                .batch
                .resolve(*location.items.get(ordinal).ok_or(Refusal::Index)?)?;
            #[cfg(test)]
            measure::visit("visit.item", at.0);
            self.origins.insert(at, (site, ordinal));
            match item {
                Item::Present(flag) => {
                    if row[flag as usize].first[1].is_none() {
                        row[flag as usize].add(self.link(at, None));
                    }
                }
                Item::Invalid(flag) => {
                    row[flag as usize]
                        .failed
                        .get_or_insert_with(|| self.link(at, None));
                }
                Item::Failed | Item::Pending => {
                    for flag in &mut row {
                        let slot = if matches!(item, Item::Failed) {
                            &mut flag.failed
                        } else {
                            &mut flag.pending
                        };
                        slot.get_or_insert_with(|| self.link(at, None));
                    }
                }
                Item::Call(child) => {
                    let child_component = *graph.id.get(child).ok_or(Refusal::Index)?;
                    if let Some(line) = condensed {
                        let edge = line.get(calls).ok_or(Refusal::Index)?;
                        #[cfg(test)]
                        measure::pair_slots("read", "condensation", site, calls);
                        calls = calls.checked_add(1).ok_or(Refusal::Index)?;
                        if *edge != (child_component, at) {
                            return Err(Refusal::Index);
                        }
                        if edge.0 == graph.id[site] {
                            for flag in &mut row {
                                let head = *flag.cyclic.get_or_insert_with(|| self.link(at, None));
                                flag.indeterminate.get_or_insert(head);
                            }
                            continue;
                        }
                    }
                    #[cfg(test)]
                    measure::merge(index, site, at.0, child);
                    self.merge(at, &mut row, child);
                }
                Item::Other => {}
            }
        }
        if condensed.is_some_and(|row| row.len() != calls) {
            return Err(Refusal::Index);
        }
        self.rows[site] = row;
        #[cfg(test)]
        measure::summary_end(site);
        Ok(())
    }

    fn propagate(&mut self, graph: &Components, members: &[usize], flag: usize, cause: Cause) {
        let mut queue = VecDeque::new();
        for &member in members {
            let head = *self.rows[member][flag].cause(cause);
            if let Some(head) = head {
                queue.push_back((member, head));
            }
            observe!(seed(member, flag, cause, head));
        }
        while let Some((child, suffix)) = queue.pop_front() {
            for (caller, at) in graph.local_callers(child, flag) {
                let seen = self.rows[caller][flag].cause(cause).is_some();
                observe!(candidate(graph, caller, flag, seen));
                if !seen {
                    let head = self.link(at, Some(suffix));
                    *self.rows[caller][flag].cause(cause) = Some(head);
                    queue.push_back((caller, head));
                    #[cfg(test)]
                    measure::cell("positive", true);
                }
            }
        }
    }

    // Definitions occupy the first n rows in declaration order. Calls are
    // admitted only after a checked join to a definition in that prefix.
    pub fn build(index: &Index<'_>) -> Result<Self, Refusal> {
        let items = &index.items;
        let n = index.definitions;
        let graph = Components::new(index)?;
        let mut flags = Self::default();
        flags.rows.resize(items.len(), Row::default());
        for (component, members) in graph.members.iter().enumerate().rev() {
            for member in graph.component_members(component) {
                flags.summarize(member, index, &graph)?;
            }
            if graph.cyclic[component] {
                for flag in 0..2 {
                    for cause in [Cause::Present, Cause::Failed, Cause::Pending] {
                        flags.propagate(&graph, members, flag, cause);
                    }
                }
            }
        }
        for site in n..items.len() {
            flags.summarize(site, index, &graph)?;
        }
        drop(graph);
        #[cfg(test)]
        if n > 0 {
            measure::graph_close();
        }
        #[cfg(test)]
        measure::suffix(index, &flags);
        Ok(flags)
    }
}

#[cfg(test)]
impl Drop for Flags {
    fn drop(&mut self) {
        if !self.rows.is_empty() {
            measure::release_flags();
        }
    }
}

struct Components {
    incoming: Vec<Vec<Edge>>,
    id: Vec<usize>,
    members: Vec<Vec<usize>>,
    cyclic: Vec<bool>,
    condensed: Vec<Vec<Edge>>,
    #[cfg(test)]
    vertices: Vec<Handle>,
}

impl Components {
    fn component_members(&self, component: usize) -> impl Iterator<Item = usize> {
        #[cfg(test)]
        measure::access("read", "members", component, 0);
        self.members[component]
            .iter()
            .copied()
            .enumerate()
            .map(move |(position, member)| {
                observe!(member(component, position));
                member
            })
    }

    fn local_callers(&self, child: usize, flag: usize) -> impl Iterator<Item = Edge> {
        let incoming = &self.incoming[child];
        observe!(reached(self, child, flag, incoming));
        incoming
            .iter()
            .copied()
            .enumerate()
            .filter_map(move |(position, edge)| {
                let external = self.id[edge.0] != self.id[child];
                observe!(follow(self, child, flag, position, edge, external));
                (!external).then_some(edge)
            })
    }

    fn new(index: &Index<'_>) -> Result<Self, Refusal> {
        let n = index.definitions;
        let definitions = index.items.get(..n).ok_or(Refusal::Index)?;
        let mut vertices = Vec::with_capacity(n);
        let mut positions = BTreeMap::new();
        #[cfg(test)]
        observation::open(n);
        for (i, site) in index.sites.iter().take(n).enumerate() {
            let vertex = index.declaration(&site.owner)?;
            if positions.insert(vertex, i).is_some() {
                return Err(Refusal::Index);
            }
            vertices.push(vertex);
            #[cfg(test)]
            measure::access("write", "vertices", 0, i + 1);
        }
        let mut outgoing = Vec::with_capacity(n);
        let mut degrees = vec![0usize; n];
        for (caller, list) in definitions.iter().enumerate() {
            let location = index.locations.get(caller).ok_or(Refusal::Index)?;
            let mut row = Vec::with_capacity(location.calls);
            #[cfg(test)]
            measure::vector("forward", caller, location.calls, 2);
            for (ordinal, item) in list.iter().enumerate() {
                if let Item::Call(child) = item {
                    let at = index
                        .batch
                        .resolve(*location.items.get(ordinal).ok_or(Refusal::Index)?)?;
                    let target = vertices.get(*child).ok_or(Refusal::Index)?;
                    let dest = *positions.get(target).ok_or(Refusal::Index)?;
                    degrees[dest] = degrees[dest].checked_add(1).ok_or(Refusal::Index)?;
                    #[cfg(test)]
                    measure::pair_slots("write", "forward", caller, row.len());
                    row.push((dest, at));
                }
            }
            if row.len() != location.calls {
                return Err(Refusal::Index);
            }
            outgoing.push(row);
        }
        let finish = Self::forward(&vertices, &outgoing);
        let incoming = Self::transpose(&vertices, &outgoing, &degrees);
        let (id, counts) = Self::reverse(&vertices, &incoming, &finish);
        let mut graph = Self {
            incoming,
            id,
            members: vec![Vec::new(); counts.len()],
            cyclic: vec![false; counts.len()],
            condensed: Vec::with_capacity(n),
            #[cfg(test)]
            vertices,
        };
        graph.condense(&outgoing, &counts);
        Ok(graph)
    }

    fn transpose(vertices: &[Handle], outgoing: &[Vec<Edge>], degrees: &[usize]) -> Vec<Vec<Edge>> {
        let mut incoming = vec![vec![]; vertices.len()];
        for (caller, list) in outgoing.iter().enumerate() {
            #[cfg(test)]
            observation::transpose_start(caller);
            for (position, &(child, at)) in list.iter().enumerate() {
                let row = &mut incoming[child];
                if row.is_empty() {
                    row.reserve_exact(degrees[child]);
                }
                row.push((caller, at));
                observe!(transpose_edge(
                    vertices, caller, position, child, at, row, degrees
                ));
            }
        }
        incoming
    }

    fn condense(&mut self, outgoing: &[Vec<Edge>], counts: &[usize]) {
        for (caller, list) in outgoing.iter().enumerate() {
            let group = self.id[caller];
            let bucket = &mut self.members[group];
            if bucket.is_empty() {
                bucket.reserve_exact(counts[group]);
            }
            bucket.push(caller);
            let mut row = Vec::with_capacity(list.len());
            observe!(group_member(caller, group, bucket, counts, list));
            for &(child, at) in list {
                let target = self.id[child];
                self.cyclic[group] |= group == target;
                row.push((target, at));
                #[cfg(test)]
                observation::condense_edge(&self.vertices, caller, child, at, row.len() - 1);
            }
            self.condensed.push(row);
        }
    }

    fn forward(vertices: &[Handle], outgoing: &[Vec<Edge>]) -> Vec<usize> {
        let n = vertices.len();
        let mut seen = scratch(n, false, "seen");
        let mut finish = Vec::with_capacity(n);
        #[cfg(test)]
        observation::allocate("finish", n);
        let mut stack = Vec::new();
        for root in 0..n {
            #[cfg(test)]
            observation::forward_root(root);
            if seen[root] {
                continue;
            }
            stack.push((root, false));
            #[cfg(test)]
            measure::cell("forward-pop", true);
            while let Some((node, returning)) = stack.pop() {
                let entered = seen[node];
                observe!(forward_pop(vertices, node, entered));
                if returning {
                    debug_assert!(entered);
                    finish.push(node);
                    #[cfg(test)]
                    observation::finish(vertices, node, finish.len());
                } else if !entered {
                    seen[node] = true;
                    stack.push((node, true));
                    #[cfg(test)]
                    observation::enter(vertices, node);
                    for (position, &(child, at)) in outgoing[node].iter().enumerate().rev() {
                        stack.push((child, false));
                        observe!(forward_edge(vertices, node, position, child, at));
                    }
                }
            }
        }
        finish
    }

    fn reverse(
        vertices: &[Handle],
        incoming: &[Vec<Edge>],
        finish: &[usize],
    ) -> (Vec<usize>, Vec<usize>) {
        let mut id = scratch(vertices.len(), usize::MAX, "component");
        let mut counts = vec![];
        let mut pending = Vec::new();
        for (position, &root) in finish.iter().enumerate().rev() {
            let assigned = id[root] != usize::MAX;
            observe!(reverse_root(vertices, position, root, assigned));
            if assigned {
                continue;
            }
            let mut size = 0;
            pending.push(root);
            #[cfg(test)]
            measure::cell("reverse-pop", true);
            while let Some(node) = pending.pop() {
                let visited = id[node] != usize::MAX;
                observe!(reverse_pop(vertices, node, visited));
                if visited {
                    continue;
                }
                id[node] = counts.len();
                size += 1;
                #[cfg(test)]
                observation::assign(vertices, node, &incoming[node]);
                for (offset, &(parent, at)) in incoming[node].iter().enumerate() {
                    pending.push(parent);
                    observe!(reverse_edge(vertices, node, offset, parent, at));
                }
            }
            counts.push(size);
        }
        (id, counts)
    }
}

fn scratch<T: Copy>(count: usize, value: T, name: &'static str) -> Vec<T> {
    let mut row = Vec::with_capacity(count);
    observe!(allocate(name, count));
    for _ in 0..count {
        row.push(value);
        #[cfg(test)]
        measure::access("write", name, 0, row.len());
    }
    row
}

// Translate completed graph operations into the frozen work fields. Only the
// walk decides which edges to follow and whether a member has been seen.
#[cfg(test)]
mod observation {
    use super::measure::{
        access, cell, edge, flag_read, graph_open, node, pair_slots, summary, vector, visit,
    };
    use super::{Cause, Components, Edge, Handle};

    pub(super) fn begin_summary(site: usize, calls: Option<&Vec<Edge>>) {
        if calls.is_some_and(|row| !row.is_empty()) {
            access("read", "condensation", site, 0);
        }
        summary(site);
    }

    pub(super) fn seed(member: usize, flag: usize, cause: Cause, head: Option<usize>) {
        if matches!(cause, Cause::Present) {
            flag_read(member, flag);
        }
        if head.is_some() {
            cell("positive", true);
        }
    }

    pub(super) fn reached(graph: &Components, child: usize, flag: usize, incoming: &[Edge]) {
        cell("positive", false);
        node("visit.reached", graph.vertices[child].0, Some(flag), None);
        if !incoming.is_empty() {
            access("read", "reverse", child, 0);
        }
    }

    pub(super) fn follow(
        graph: &Components,
        child: usize,
        flag: usize,
        position: usize,
        (caller, at): Edge,
        external: bool,
    ) {
        let from = graph.vertices[caller].0;
        let to = graph.vertices[child].0;
        pair_slots("read", "reverse", child, position);
        edge("edge.cyclic", from, at.0, to, Some(flag), None);
        access("read", "component", 0, caller + 1);
        edge("test.external", from, at.0, to, Some(flag), Some(external));
    }

    pub(super) fn candidate(graph: &Components, caller: usize, flag: usize, seen: bool) {
        flag_read(caller, flag);
        node(
            "test.seen",
            graph.vertices[caller].0,
            Some(flag),
            Some(seen),
        );
    }

    pub(super) fn member(group: usize, position: usize) {
        access("read", "members", group, position + 1);
    }

    pub(super) fn open(n: usize) {
        if n > 0 {
            graph_open();
            vector("vertices", 0, n, 1);
        }
    }

    pub(super) fn transpose_start(caller: usize) {
        access("read", "vertices", 0, caller + 1);
        access("read", "forward", caller, 0);
    }

    pub(super) fn transpose_edge(
        vertices: &[Handle],
        caller: usize,
        position: usize,
        child: usize,
        at: Handle,
        row: &[Edge],
        degrees: &[usize],
    ) {
        pair_slots("read", "forward", caller, position);
        if row.len() == 1 {
            vector("reverse", child, degrees[child], 2);
        }
        pair_slots("write", "reverse", child, row.len() - 1);
        edge(
            "edge.reverse-build",
            vertices[caller].0,
            at.0,
            vertices[child].0,
            None,
            None,
        );
    }

    pub(super) fn group_member(
        caller: usize,
        group: usize,
        members: &[usize],
        counts: &[usize],
        calls: &[Edge],
    ) {
        access("read", "component", 0, caller + 1);
        if members.len() == 1 {
            vector("members", group, counts[group], 1);
        }
        access("write", "members", group, members.len());
        access("read", "forward", caller, 0);
        if !calls.is_empty() {
            vector("condensation", caller, calls.len(), 2);
        }
    }

    pub(super) fn condense_edge(
        vertices: &[Handle],
        caller: usize,
        child: usize,
        at: Handle,
        position: usize,
    ) {
        pair_slots("read", "forward", caller, position);
        access("read", "component", 0, child + 1);
        pair_slots("write", "condensation", caller, position);
        edge(
            "edge.component",
            vertices[caller].0,
            at.0,
            vertices[child].0,
            None,
            None,
        );
    }

    pub(super) fn allocate(name: &'static str, count: usize) {
        if count > 0 {
            vector(name, 0, count, 1);
        }
    }

    pub(super) fn forward_root(root: usize) {
        access("read", "vertices", 0, root + 1);
        access("read", "seen", 0, root + 1);
    }

    pub(super) fn forward_pop(vertices: &[Handle], site: usize, entered: bool) {
        cell("forward-pop", false);
        access("read", "seen", 0, site + 1);
        node("test.seen", vertices[site].0, None, Some(entered));
    }

    pub(super) fn finish(vertices: &[Handle], site: usize, position: usize) {
        access("write", "finish", 0, position);
        visit("visit.finish", vertices[site].0);
    }

    pub(super) fn enter(vertices: &[Handle], site: usize) {
        access("write", "seen", 0, site + 1);
        visit("visit.forward", vertices[site].0);
        cell("forward-pop", true);
        access("read", "forward", site, 0);
    }

    pub(super) fn forward_edge(
        vertices: &[Handle],
        caller: usize,
        position: usize,
        child: usize,
        at: Handle,
    ) {
        pair_slots("read", "forward", caller, position);
        cell("forward-pop", true);
        edge(
            "edge.forward",
            vertices[caller].0,
            at.0,
            vertices[child].0,
            None,
            None,
        );
    }

    pub(super) fn reverse_root(vertices: &[Handle], position: usize, root: usize, assigned: bool) {
        access("read", "finish", 0, position + 1);
        access("read", "component", 0, root + 1);
        node("test.seen", vertices[root].0, None, Some(assigned));
    }

    pub(super) fn reverse_pop(vertices: &[Handle], site: usize, assigned: bool) {
        cell("reverse-pop", false);
        access("read", "component", 0, site + 1);
        node("test.seen", vertices[site].0, None, Some(assigned));
    }

    pub(super) fn assign(vertices: &[Handle], site: usize, incoming: &[Edge]) {
        access("write", "component", 0, site + 1);
        visit("visit.reverse", vertices[site].0);
        if !incoming.is_empty() {
            access("read", "reverse", site, 0);
        }
    }

    pub(super) fn reverse_edge(
        vertices: &[Handle],
        child: usize,
        position: usize,
        caller: usize,
        at: Handle,
    ) {
        pair_slots("read", "reverse", child, position);
        cell("reverse-pop", true);
        edge(
            "edge.reverse",
            vertices[caller].0,
            at.0,
            vertices[child].0,
            None,
            None,
        );
    }
}

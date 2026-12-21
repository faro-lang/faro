//! Lexical identities belong to the checked flow, independently of a path's
//! available values. Neither a short circuit nor a missing value moves a cursor.
use super::{
    BTreeMap, CheckedModel, Context, DeclId, Engine, Eval, Mark, Reason, Value,
    values::{MISSING, Result, THEORY},
};
use crate::{
    candidate::{
        calls::flow_nodes,
        identity::{File, Kind, Top},
    },
    check::e0_resolve::flows_cfg::{FlatStepInfo, collect_flat_flow},
};
use faro_syntax::syntax::{
    ast::{AttrItem, AttrVal, Expr, FieldPath, TopEntryKind},
    ast_flow::{CatchAction, StepDecl, StepTransfer, TerminalTransfer as Terminal},
    authored::{NodeId, Role},
    token::TokenKind,
};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Use {
    Argument(usize),
    Catch(usize),
    Guard(usize),
    Return(usize),
}

/// Item ordinals are normal-first executable steps followed by blocks.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ReadSite {
    flow: Rc<DeclId>,
    item: usize,
    owner: NodeId,
    role: Use,
    expression: NodeId,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operand {
    Input,
    Result,
    Local(usize),
    History(usize),
    Machine,
    Unsupported,
    Unresolved,
}

type Paths = BTreeMap<Vec<String>, BTreeMap<Vec<String>, Operand>>;

#[derive(Default)]
struct Writers {
    producers: BTreeMap<DeclId, usize>,
    steps: BTreeMap<String, usize>,
    binds: BTreeMap<String, Vec<usize>>,
}

impl Writers {
    fn before(&self, name: &str, end: usize) -> Option<usize> {
        let list = self.binds.get(name)?;
        list.get(list.partition_point(|&i| i < end).checked_sub(1)?)
            .copied()
    }

    fn classify(&self, path: &FieldPath, link: Option<&DeclId>, end: usize, role: Use) -> Operand {
        let [name] = path.path.segments.as_slice() else {
            return Operand::Unsupported;
        };
        // The flow checker gives input precedence. Only a contract has
        // an implicit result; a flow can bind a local with that spelling.
        if name == "input" {
            return Operand::Input;
        }
        // A genuine local shadows during reference resolution. A settled
        // reference must never be rebound from the caller's spelling.
        if let Some(id) = link {
            return if id.kind() == Kind::Top(Top::Machine)
                && path.fields.last().is_some_and(|field| field == "state")
            {
                Operand::Machine
            } else {
                Operand::Unsupported
            };
        }
        if let Some(i) = self.before(name, end) {
            return Operand::Local(i);
        }
        if name == "result" {
            return Operand::Unresolved;
        }
        if matches!(role, Use::Guard(_) | Use::Return(_) | Use::Catch(_))
            && matches!(path.fields.as_slice(), [f] if f == "outcome")
            && let Some(&i) = self.steps.get(name)
        {
            return Operand::History(i);
        }
        Operand::Unresolved
    }
}

struct Plan {
    mark: Mark,
    writers: Rc<Writers>,
    paths: Paths,
    // Source order includes the callee of every nested call. The position
    // in this vector is the operand ordinal, even on a short circuit.
    occurrences: Vec<(NodeId, Mark)>,
}

#[derive(Clone)]
pub(super) struct Reads {
    plan: Rc<Plan>,
    // Exclusive upper bound on the possible supplying step.
    end: usize,
}

impl Reads {
    pub(super) fn mark(&self) -> &Mark {
        &self.plan.mark
    }

    fn operand(&self, path: &FieldPath) -> Result<Operand> {
        let operand = self
            .plan
            .paths
            .get(&path.path.segments)
            .and_then(|fields| fields.get(&path.fields))
            .copied()
            .ok_or(MISSING)?;
        // Roots and dispatch start empty. Success overwrites and failure
        // removes. route/advance clears crossed writes (including both
        // endpoints on a back edge), and rollback only removes. Waits,
        // peers and merges cannot supply a different resident writer.
        if let Operand::Local(expected) = operand
            && self
                .plan
                .writers
                .before(path.path.segments.first().ok_or(MISSING)?, self.end)
                != Some(expected)
        {
            return Err(MISSING);
        }
        Ok(operand)
    }
}

impl Eval<'_> {
    pub(super) fn field(
        &self,
        path: &FieldPath,
        reads: Option<&Reads>,
        read: &mut dyn FnMut(&str),
    ) -> Result<Value> {
        let [name] = path.path.segments.as_slice() else {
            return Err(THEORY);
        };
        let mut fields = path.fields.iter();
        let kind = if let Some(reads) = reads {
            reads.operand(path)?
        } else {
            match name.as_str() {
                "input" => Operand::Input,
                "result" => Operand::Result,
                _ if path.fields.last().is_some_and(|f| f == "state") => Operand::Machine,
                _ => Operand::Unresolved,
            }
        };
        let mut value = match kind {
            Operand::Input => self.input.get(fields.next().ok_or(MISSING)?),
            Operand::Result => self.result,
            Operand::Local(_) => self.world.locals.get(name),
            Operand::History(_) => return self.world.history.get(name).cloned().ok_or(MISSING),
            Operand::Machine => {
                let (_, parents) = path.fields.split_last().ok_or(MISSING)?;
                let key = std::iter::once(name)
                    .chain(parents)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(".");
                let value = self
                    .machines
                    .get(&key)
                    .ok_or(Reason::MissingEvidence("state"))?;
                read(&key);
                return Ok(value.clone());
            }
            Operand::Unsupported => return Err(THEORY),
            Operand::Unresolved => return Err(MISSING),
        }
        .ok_or(MISSING)?;
        for field in fields {
            let Value::Record(record) = value else {
                return Err(MISSING);
            };
            value = record.get(field).ok_or(MISSING)?;
        }
        Ok(value.clone())
    }
}

#[derive(Default)]
pub(super) struct FlowReads<'a> {
    steps: Vec<&'a StepDecl>,
    catches: BTreeMap<usize, (usize, Use)>,
    sites: BTreeMap<(usize, Use), ReadSite>,
    expressions: BTreeMap<ReadSite, Reads>,
    returns: BTreeMap<usize, ReadSite>,
    items: BTreeMap<usize, usize>,
}

impl FlowReads<'_> {
    pub(super) fn step(&self, pc: usize) -> Result<&StepDecl> {
        self.steps.get(pc).copied().ok_or(MISSING)
    }

    fn select(&self, site: &ReadSite) -> Result<&Reads> {
        if self.sites.get(&(site.item, site.role)) != Some(site) {
            return Err(MISSING);
        }
        self.expressions.get(site).ok_or(MISSING)
    }

    fn get(&self, item: usize, role: Use) -> Result<&Reads> {
        let site = self.sites.get(&(item, role)).ok_or(MISSING)?;
        if site.item != item || site.role != role {
            return Err(MISSING);
        }
        self.select(site)
    }

    pub(super) fn argument(&self, pc: usize, index: usize) -> Result<&Reads> {
        self.get(pc, Use::Argument(index))
    }

    pub(super) fn guards<'a>(
        &self,
        info: &FlatStepInfo<'a>,
        pc: usize,
        count: usize,
    ) -> Result<Vec<(&'a Expr, Reads)>> {
        let (transfer, span) = info
            .step
            .transfer
            .as_ref()
            .map(|t| (t, info.step.span))
            .or_else(|| {
                info.enclosing_blocks
                    .iter()
                    .rev()
                    .find_map(|block| block.transfer.as_ref().map(|t| (t, block.span)))
            })
            .ok_or(MISSING)?;
        let StepTransfer::IfElse { branches, .. } = transfer else {
            return Err(MISSING);
        };
        if branches.len() != count {
            return Err(MISSING);
        }
        let item = *self.items.get(&span.end).ok_or(MISSING)?;
        branches
            .iter()
            .enumerate()
            .map(|(arm, (expr, _))| {
                let mut reads = self.get(item, Use::Guard(arm))?.clone();
                reads.end = pc.checked_add(1).ok_or(MISSING)?;
                Ok((expr, reads))
            })
            .collect()
    }

    pub(super) fn terminal(
        &self,
        scope_end: Option<usize>,
        arm: usize,
        catch_start: Option<usize>,
    ) -> Result<&Mark> {
        let (item, role) = if let Some(start) = catch_start {
            *self.catches.get(&start).ok_or(MISSING)?
        } else {
            (
                *self.items.get(&scope_end.ok_or(MISSING)?).ok_or(MISSING)?,
                Use::Return(arm),
            )
        };
        Ok(self.get(item, role)?.mark())
    }

    pub(super) fn returned(&self, mark: &Mark, pc: usize, success: bool) -> Result<Reads> {
        let mut reads = self
            .select(self.returns.get(&mark.location.span.start).ok_or(MISSING)?)?
            .clone();
        if reads.mark() != mark {
            return Err(MISSING);
        }
        reads.end = pc.checked_add(usize::from(success)).ok_or(MISSING)?;
        Ok(reads)
    }
}

fn paths(expr: &Expr) -> Vec<(&FieldPath, bool)> {
    enum Node<'a> {
        Expr(&'a Expr),
        Arg(&'a AttrVal),
    }
    let mut stack = vec![Node::Expr(expr)];
    let mut out = vec![];
    while let Some(node) = stack.pop() {
        match node {
            Node::Expr(Expr::FieldPath(p)) => out.push((p, false)),
            Node::Expr(Expr::Call { callee, args }) => {
                out.push((callee, true));
                stack.extend(args.iter().rev().map(|arg| match arg {
                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => Node::Arg(v),
                }));
            }
            Node::Expr(Expr::Record(fields)) => {
                stack.extend(fields.iter().rev().map(|(_, e)| Node::Expr(e)));
            }
            Node::Arg(AttrVal::Record(fields)) => {
                stack.extend(fields.iter().rev().map(|(_, v)| Node::Arg(v)));
            }
            Node::Arg(AttrVal::List { items, .. }) => {
                stack.extend(items.iter().rev().map(Node::Arg));
            }
            Node::Expr(Expr::Binary { left, right, .. }) => {
                stack.push(Node::Expr(right));
                stack.push(Node::Expr(left));
            }
            Node::Arg(AttrVal::Expr(e)) => stack.push(Node::Expr(e)),
            Node::Expr(
                Expr::Paren(e)
                | Expr::Some(e)
                | Expr::Unary { expr: e, .. }
                | Expr::InList { expr: e, .. }
                | Expr::InRange { expr: e, .. },
            ) => stack.push(Node::Expr(e)),
            _ => {}
        }
    }
    out
}

fn pair(
    ctx: &Context<'_>,
    file: &File<'_>,
    site: &ReadSite,
    expr: &Expr,
    writers: &Rc<Writers>,
    end: usize,
) -> Result<Reads> {
    let node = site.expression;
    let production = file.doc.source.nodes.get(node.0).ok_or(MISSING)?;
    let role = if matches!(site.role, Use::Argument(_)) {
        Role::StepArgument
    } else {
        Role::Expression
    };
    if production.parent != Some(site.owner) || production.role != role {
        return Err(MISSING);
    }
    let mark = file.node(node);
    let span = mark.location.span;
    let mut tape = file
        .doc
        .source
        .nodes
        .iter()
        .enumerate()
        .skip(node.0 + 1)
        .take_while(|(_, n)| n.span.start < span.end)
        .filter(|(_, n)| n.role == Role::FieldPath);
    let mut plan = Plan {
        mark,
        writers: Rc::clone(writers),
        paths: Paths::new(),
        occurrences: vec![],
    };
    for (path, callee) in paths(expr) {
        let (i, n) = tape.next().ok_or(MISSING)?;
        let id = NodeId(i);
        let mut tokens = file.tokens(id).iter();
        if n.span.start < span.start || n.span.end > span.end {
            return Err(MISSING);
        }
        for (index, segment) in path.path.segments.iter().enumerate() {
            if index > 0 && tokens.next().ok_or(MISSING)?.kind != TokenKind::ColonColon {
                return Err(MISSING);
            }
            if tokens.next().ok_or(MISSING)?.text != *segment {
                return Err(MISSING);
            }
        }
        for field in &path.fields {
            if tokens.next().ok_or(MISSING)?.kind != TokenKind::Dot
                || tokens.next().ok_or(MISSING)?.text != *field
            {
                return Err(MISSING);
            }
        }
        if tokens.next().is_some() {
            return Err(MISSING);
        }
        let at = file.node(id);
        if !callee {
            let kind = writers.classify(path, ctx.reference(&at), end, site.role);
            if plan
                .paths
                .entry(path.path.segments.clone())
                .or_default()
                .insert(path.fields.clone(), kind)
                .is_some_and(|old| old != kind)
            {
                return Err(MISSING);
            }
        }
        plan.occurrences.push((id, at));
    }
    if tape.next().is_some() {
        return Err(MISSING);
    }
    Ok(Reads {
        plan: Rc::new(plan),
        end,
    })
}

#[allow(clippy::too_many_lines)]
pub(super) fn bind<'a>(
    input: &CheckedModel,
    ctx: &Context<'a>,
    flow: &DeclId,
) -> Result<FlowReads<'a>> {
    let d = ctx.declarations.entries.get(flow).ok_or(MISSING)?;
    let TopEntryKind::Flow(body) = &d.body.kind else {
        return Err(MISSING);
    };
    let flat = collect_flat_flow(body);
    let file = d.file;
    let nodes = flow_nodes(file, d.node);
    let mut writers = Writers::default();
    let calls = input
        .lowered
        .calls
        .iter()
        .filter(|c| c.step.parent().as_ref() == Some(flow))
        .map(|c| (&c.step, &c.target))
        .collect::<BTreeMap<_, _>>();
    for (pc, info) in flat.steps.iter().enumerate() {
        let step = info.step;
        let id = input
            .graph
            .source
            .table
            .member(flow, &step.name)
            .ok_or(MISSING)?;
        let target = input.facts.callees.get(id).ok_or(MISSING)?;
        if id.kind() != Kind::Step
            || calls.get(id) != Some(&target)
            || !input.facts.signatures.contains_key(target)
            || writers.steps.insert(step.name.clone(), pc).is_some()
            || writers.producers.insert(id.clone(), pc).is_some()
        {
            return Err(MISSING);
        }
        if let Some(name) = step.bind.as_ref().filter(|name| name.as_str() != "_") {
            writers.binds.entry(name.clone()).or_default().push(pc);
        }
    }
    let writers = Rc::new(writers);
    let mut index = FlowReads {
        steps: flat.steps.iter().map(|s| s.step).collect(),
        ..FlowReads::default()
    };
    let flow = Rc::new(flow.clone());
    for (item, (span, catch, transfer, step)) in flat
        .steps
        .iter()
        .map(|s| (s.step.span, &s.step.catch, &s.step.transfer, Some(s.step)))
        .chain(
            flat.blocks
                .iter()
                .map(|b| (b.block.span, &b.block.catch, &b.block.transfer, None)),
        )
        .enumerate()
    {
        let owner = *nodes.get(&span.end).ok_or(MISSING)?;
        if index.items.insert(span.end, item).is_some() {
            return Err(MISSING);
        }
        let mut add = |role: Use, expression: NodeId, expr: &Expr, end: usize| -> Result<()> {
            let site = ReadSite {
                flow: Rc::clone(&flow),
                item,
                owner,
                role,
                expression,
            };
            let reads = pair(ctx, file, &site, expr, &writers, end)?;
            if matches!(role, Use::Catch(_) | Use::Return(_))
                && index
                    .returns
                    .insert(reads.mark().location.span.start, site.clone())
                    .is_some()
            {
                return Err(MISSING);
            }
            if index.sites.insert((item, role), site.clone()).is_some() {
                return Err(MISSING);
            }
            index.expressions.insert(site, reads);
            Ok(())
        };
        let before = item.min(flat.steps.len());
        let after = if step.is_some() { before + 1 } else { before };
        let mut args = file.children(owner, Role::StepArgument);
        if let Some(step) = step {
            for (i, arg) in step.args.iter().enumerate() {
                add(
                    Use::Argument(i),
                    args.next().ok_or(MISSING)?,
                    &arg.value,
                    before,
                )?;
            }
        }
        if args.next().is_some() {
            return Err(MISSING);
        }
        let mut tape = file.children(owner, Role::Expression);
        for (i, arm) in catch.iter().flat_map(|c| &c.arms).enumerate() {
            if let CatchAction::Transfer(Terminal::ReturnOk(Some(e))) = &arm.action {
                if index
                    .catches
                    .insert(arm.span.start, (item, Use::Catch(i)))
                    .is_some()
                {
                    return Err(MISSING);
                }
                add(Use::Catch(i), tape.next().ok_or(MISSING)?, e, before)?;
            }
        }
        let terminal = |i,
                        term: &Terminal,
                        node: &mut dyn Iterator<Item = NodeId>,
                        add: &mut dyn FnMut(Use, NodeId, &Expr, usize) -> Result<()>|
         -> Result<()> {
            if let Terminal::ReturnOk(Some(e)) = term {
                add(Use::Return(i), node.next().ok_or(MISSING)?, e, after)?;
            }
            Ok(())
        };
        match transfer {
            Some(StepTransfer::IfElse {
                branches,
                else_branch,
            }) => {
                for (i, (expr, term)) in branches.iter().enumerate() {
                    add(Use::Guard(i), tape.next().ok_or(MISSING)?, expr, after)?;
                    terminal(i, term, &mut tape, &mut add)?;
                }
                terminal(branches.len(), else_branch, &mut tape, &mut add)?;
            }
            Some(StepTransfer::Terminal(t)) => terminal(0, t, &mut tape, &mut add)?,
            None => {}
        }
        if tape.next().is_some() {
            return Err(MISSING);
        }
    }
    Ok(index)
}

impl<'a> Engine<'a> {
    pub(super) fn flow_reads(&mut self, flow: &DeclId) -> Result<Rc<FlowReads<'a>>> {
        self.bindings
            .entry(flow.clone())
            .or_insert_with(|| bind(self.input, self.ctx, flow).map(Rc::new))
            .clone()
    }
}

use super::{
    Site, Tuple, World,
    paths::{Alternative, Frame},
};

impl Reads {
    /// Determine demand before constructing either sign. An unavailable
    /// operand behind a short circuit must not be read to populate a slot.
    pub(super) fn demand(
        &self,
        expr: &Expr,
        space: &[World],
        machines: &Tuple,
    ) -> Result<Vec<bool>> {
        let mut results = Vec::with_capacity(space.len());
        let mut gap = None;
        for world in space {
            let eval = Eval {
                input: &world.inputs,
                world,
                result: None,
                machines,
            };
            match eval
                .observed_in(expr, self, &mut |_| {})
                .and_then(|v| v.boolean())
            {
                Ok(bit) => results.push(bit),
                Err(MISSING) => return Err(MISSING),
                Err(reason) => gap = Some(reason),
            }
        }
        gap.map_or(Ok(results), Err)
    }

    fn representable(&self, present: impl Fn(&str) -> bool) -> Result<()> {
        for (root, fields) in &self.plan.paths {
            let [name] = root.as_slice() else {
                return Err(THEORY);
            };
            for kind in fields.values() {
                match kind {
                    Operand::Input => (),
                    Operand::Local(i)
                        if self.plan.writers.before(name, self.end) == Some(*i)
                            && present(name) => {}
                    Operand::Machine => return Err(Reason::MissingEvidence("state")),
                    _ => return Err(THEORY),
                }
            }
        }
        Ok(())
    }

    pub(super) fn columns(&self, space: &[World]) -> Result<Vec<(usize, String)>> {
        let present = |name: &str| space.iter().all(|world| world.locals.contains_key(name));
        self.representable(present)?;
        let mut out = vec![];
        for name in self.plan.writers.binds.keys() {
            if let Some(i) = self.plan.writers.before(name, self.end)
                && present(name)
            {
                out.push((i, name.clone()));
            }
        }
        out.sort();
        Ok(out)
    }

    /// The output being projected is the only additional resident. Other
    /// visible results must already be in the incoming assignment.
    pub(super) fn projected(&self, prior: Option<(&World, &DeclId, &str)>) -> Result<Self> {
        let mut scoped = self.clone();
        scoped.end = if let Some((_, step, _)) = prior {
            self.plan
                .writers
                .producers
                .get(step)
                .ok_or(THEORY)?
                .checked_add(1)
                .ok_or(THEORY)?
        } else {
            0
        };
        scoped.representable(|name| {
            prior.is_some_and(|(w, _, output)| name == output || w.locals.contains_key(name))
        })?;
        Ok(scoped)
    }
}

impl FlowReads<'_> {
    pub(super) fn observer(&self, item: usize, arm: usize) -> Result<&Reads> {
        self.get(item, Use::Guard(arm))
    }
    pub(super) fn exit_observer(&self, mark: &Mark) -> Result<&Reads> {
        let reads = self.select(self.returns.get(&mark.location.span.start).ok_or(MISSING)?)?;
        if reads.mark() != mark {
            return Err(MISSING);
        }
        Ok(reads)
    }
}

// One opt-in test injection, local to this execution thread. None of the
// observation or routing structures carry controls into another assessment.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    Actual,
    Arm,
    AddRead(usize),
    RemoveRead(usize),
    Negative,
}
struct Injection {
    site: Site,
    group: usize,
    row: usize,
    fault: Fault,
}
thread_local! {
    static INJECTION: std::cell::RefCell<Option<Injection>> = const {std::cell::RefCell::new(None)};
}
fn with_fault<T>(
    site: &Site,
    group: usize,
    row: usize,
    fault: Fault,
    run: impl FnOnce() -> T,
) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            INJECTION.with(std::cell::RefCell::take);
        }
    }
    INJECTION.with_borrow_mut(|state| {
        assert!(state.is_none());
        *state = Some(Injection {
            site: site.clone(),
            group,
            row,
            fault,
        });
    });
    let _reset = Reset;
    let value = run();
    assert!(
        INJECTION.with_borrow(Option::is_none),
        "fault was never consumed"
    );
    value
}
fn inject(frame: &Frame<'_>, apply: impl FnOnce(&Injection) -> bool) {
    INJECTION.with_borrow_mut(|state| {
        if let Some(injection) = state
            && injection.site.family == frame.site.family
            && injection.site.node == frame.site.node
            && injection.site.actor == frame.site.actor
            && injection.site.step == frame.site.step
            && injection.site.mark == frame.site.mark
            && apply(injection)
        {
            *state = None;
        }
    });
}
pub(super) fn emitted(frame: &Frame<'_>, choices: &mut [Alternative]) {
    inject(frame, |fault| {
        if fault.fault == Fault::Negative {
            return false;
        }
        let Some(alt) = choices.get_mut(fault.group) else {
            return false;
        };
        let Some(row) = alt.bindings.get_mut(fault.row) else {
            return false;
        };
        match fault.fault {
            Fault::Actual => {
                let Some(v) = row.actuals.values_mut().next() else {
                    return false;
                };
                assert_eq!(*v, Value::Bool(true));
                *v = Value::Bool(false);
            }
            Fault::Arm => {
                assert_eq!(alt.arm, 0);
                alt.arm = 1;
            }
            Fault::AddRead(slot) => {
                assert!(frame.model.machines.get(slot).is_some() && alt.flow_reads.is_empty());
                assert!(alt.flow_reads.insert(slot));
            }
            Fault::RemoveRead(slot) => assert!(alt.flow_reads.remove(&slot)),
            Fault::Negative => return false,
        }
        true
    });
}
pub(super) fn negative(frame: &Frame<'_>, row: usize, tuple: &mut Tuple) {
    inject(frame, |fault| {
        if fault.fault != Fault::Negative || fault.row != row || fault.group != 0 {
            return false;
        }
        let Some(v) = tuple.values_mut().next() else {
            return false;
        };
        assert_eq!(*v, Value::Int(0));
        *v = Value::Int(1);
        true
    });
}

#[cfg(test)]
mod tests;

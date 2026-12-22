//! Admission for the staged compiler. The shared tracker operates on names.
//! Resolve operands on the checked expression tape before invoking it, then
//! account for every bit it produced before publishing a model.
use super::{
    BTreeMap, BTreeSet, Bindings, CheckedModel, DeclId, File, Gap, Kind, LINK, Result, Site, Top,
    ambiguous, count, successors,
};
use crate::{
    candidate::calls::flow_nodes,
    check::{
        e0_resolve::flows_cfg::FlatFlowIndex,
        e3::model::{CompiledFlow, CompiledSimpleTarget as Target, CompiledStepTarget as Next},
    },
};
use faro_syntax::syntax::{
    ast::{AttrItem, AttrVal, BinaryOp, Expr, FieldPath, Literal},
    ast_flow::{CatchAction, StepTransfer, TerminalTransfer as Terminal},
    authored::{NodeId, Role},
    token::TokenKind,
};

const GUARD: &str = "unsupported_step_guard";
const TX: &str = "transaction_outcome_history";
const BYPASS: &str = "ambiguous_outcome_history";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Use {
    Argument(usize),
    Catch(usize),
    Guard(usize),
    Return(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Operand {
    Input,
    Local(usize),
    Machine(DeclId),
    Other,
    History(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Read {
    site: Site,
    role: Use,
    operand: Operand,
    // Separate evidence from the shared simple predicate and typed trackers.
    simple: Option<usize>,
    typed: Option<usize>,
    #[cfg(test)]
    origin: Origin,
    #[cfg(test)]
    producer: Option<DeclId>,
}
impl Read {
    const fn producer(&self) -> Option<usize> {
        if let Operand::History(i) = self.operand {
            Some(i)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Shape,
    Binding,
    Lowered,
    Transaction(usize),
    Bypass,
}

impl Read {
    fn decision(&self, stage: Stage, error: Option<&'static str>) -> Result<()> {
        #[cfg(test)]
        capture::decision(Some(self), stage, error, None);
        #[cfg(not(test))]
        let _ = (self, stage);
        error.map_or(Ok(()), |reason| Err(Gap::Unsupported(reason)))
    }
}

#[derive(Default)]
pub(super) struct Guards {
    pub(super) calls: Vec<(usize, Vec<usize>)>,
    steps: BTreeMap<String, usize>,
    labels: BTreeMap<String, usize>,
    locals: BTreeMap<String, usize>,
    ids: Vec<DeclId>,
    reads: Vec<Read>,
    // Reference arm -> corresponding bound read and full ordered domain.
    arms: BTreeMap<(usize, usize), (usize, Vec<String>)>,
}

fn peel(mut expr: &Expr) -> &Expr {
    while let Expr::Paren(inner) = expr {
        expr = inner;
    }
    expr
}

// The common collector accepts a first segment and silently filters lists.
// Keep that allocation test distinct from the strict Reference admission.
fn simple(expr: &Expr) -> Option<(&FieldPath, &[Literal])> {
    let (left, tags) = match peel(expr) {
        Expr::Binary {
            op: BinaryOp::Eq,
            left,
            right,
        } => {
            let Expr::Literal(tag @ Literal::Tag(_)) = &**right else {
                return None;
            };
            (&**left, std::slice::from_ref(tag))
        }
        Expr::InList { expr, items } => (&**expr, items.as_slice()),
        _ => return None,
    };
    let Expr::FieldPath(path) = peel(left) else {
        return None;
    };
    Some((path, tags))
}

fn tags(expr: &Expr) -> Option<Vec<String>> {
    let (path, items) = simple(expr)?;
    if items.is_empty() || path.path.segments.len() != 1 || path.fields != ["outcome"] {
        return None;
    }
    items
        .iter()
        .map(|lit| match lit {
            Literal::Tag(key) => Some(key.clone()),
            _ => None,
        })
        .collect()
}

struct Path<'a> {
    value: &'a FieldPath,
    callee: bool,
    // The private collector descends through operators but not containers.
    typed: bool,
}

fn paths(expr: &Expr) -> Vec<Path<'_>> {
    enum Item<'a> {
        Expr(&'a Expr, bool),
        Arg(&'a AttrVal),
    }
    let mut stack = vec![Item::Expr(expr, true)];
    let mut out = vec![];
    while let Some(item) = stack.pop() {
        match item {
            Item::Expr(Expr::FieldPath(value), typed) => out.push(Path {
                value,
                callee: false,
                typed,
            }),
            Item::Expr(Expr::Call { callee, args }, _) => {
                out.push(Path {
                    value: callee,
                    callee: true,
                    typed: false,
                });
                stack.extend(args.iter().rev().map(|arg| match arg {
                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => Item::Arg(v),
                }));
            }
            Item::Expr(Expr::Record(fields), _) => {
                stack.extend(fields.iter().rev().map(|(_, e)| Item::Expr(e, false)));
            }
            Item::Arg(AttrVal::Record(fields)) => {
                stack.extend(fields.iter().rev().map(|(_, v)| Item::Arg(v)));
            }
            Item::Arg(AttrVal::List { items, .. }) => {
                stack.extend(items.iter().rev().map(Item::Arg));
            }
            Item::Expr(Expr::Binary { left, right, .. }, t) => {
                stack.push(Item::Expr(right, t));
                stack.push(Item::Expr(left, t));
            }
            Item::Arg(AttrVal::Expr(e)) => stack.push(Item::Expr(e, false)),
            Item::Expr(
                Expr::Paren(e)
                | Expr::Some(e)
                | Expr::Unary { expr: e, .. }
                | Expr::InList { expr: e, .. }
                | Expr::InRange { expr: e, .. },
                t,
            ) => stack.push(Item::Expr(e, t)),
            _ => {}
        }
    }
    out
}

fn verify_tokens(file: &File<'_>, node: NodeId, path: &FieldPath) -> Result<()> {
    let mut tokens = file.tokens(node).iter();
    for (i, word) in path.path.segments.iter().enumerate() {
        if i > 0 && tokens.next().ok_or(LINK)?.kind != TokenKind::ColonColon {
            return Err(LINK);
        }
        if tokens.next().ok_or(LINK)?.text != *word {
            return Err(LINK);
        }
    }
    for field in &path.fields {
        if tokens.next().ok_or(LINK)?.kind != TokenKind::Dot
            || tokens.next().ok_or(LINK)?.text != *field
        {
            return Err(LINK);
        }
    }
    if tokens.next().is_some() {
        return Err(LINK);
    }
    Ok(())
}

impl Guards {
    fn classify(&self, path: &FieldPath, link: Option<&DeclId>, role: Use) -> Operand {
        let [root] = path.path.segments.as_slice() else {
            return Operand::Other;
        };
        if root == "input" {
            return Operand::Input;
        }
        if let Some(id) = link {
            return if id.kind() == Kind::Top(Top::Machine)
                && path.fields.last().is_some_and(|field| field == "state")
            {
                Operand::Machine(id.clone())
            } else {
                Operand::Other
            };
        }
        if let Some(&writer) = self.locals.get(root) {
            return Operand::Local(writer);
        }
        if root != "result"
            && !matches!(role, Use::Argument(_))
            && path.fields == ["outcome"]
            && let Some(&step) = self.steps.get(root)
        {
            return Operand::History(step);
        }
        Operand::Other
    }
    fn label(&self, path: &FieldPath) -> Option<usize> {
        self.labels.get(path.path.segments.first()?).copied()
    }
    fn target(&self, term: &Terminal) -> Result<Target> {
        Ok(match term {
            Terminal::Goto(name) => Target::Step(*self.labels.get(name).ok_or(LINK)?),
            Terminal::ReturnOk(_) => Target::Ok,
            Terminal::ReturnLogicErr(tag) => Target::LogicErr(tag.clone()),
            Terminal::ReturnEnvErr(tag) => Target::EnvErr(tag.clone()),
        })
    }
}

struct Consumer<'a> {
    file: &'a File<'a>,
    owner: NodeId,
    site: Site,
    #[cfg(test)]
    id: Option<DeclId>,
}

impl Bindings<'_> {
    /// Bind checked calls and consume each authored expression exactly once.
    ///
    /// # Errors
    /// Missing declarations, tape mismatches and unsupported guards block admission.
    pub(super) fn guards(&self, id: &DeclId, flat: &FlatFlowIndex<'_>) -> Result<Guards> {
        count("steps", flat.steps.len(), usize::from(u16::MAX))?;
        count("blocks", flat.blocks.len(), usize::from(u16::MAX))?;
        let mut guards = self.index_guards(id, flat)?;
        let d = self.ctx.declarations.entries.get(id).ok_or(LINK)?;
        #[cfg(test)]
        let table = &self.checked.graph.source.table;
        let mut nodes = flow_nodes(d.file, d.node);
        let steps = flat.steps.iter().enumerate().map(|(pc, row)| {
            let step = row.step;
            (
                Site::Step(pc),
                step.span,
                &step.catch,
                &step.transfer,
                Some(step),
            )
        });
        let blocks = flat.blocks.iter().enumerate().map(|(index, row)| {
            let b = row.block;
            (Site::Block(index), b.span, &b.catch, &b.transfer, None)
        });
        for (site, span, catch, transfer, step) in steps.chain(blocks) {
            let owner = nodes.remove(&span.end).ok_or(LINK)?;
            let c = Consumer {
                file: d.file,
                owner,
                site,
                #[cfg(test)]
                id: match site {
                    Site::Step(pc) => guards.ids.get(pc).cloned(),
                    Site::Block(i) => flat
                        .blocks
                        .get(i)
                        .and_then(|b| b.block.label.as_ref())
                        .and_then(|label| table.member(id, label))
                        .cloned(),
                },
            };
            let mut args = d.file.children(owner, Role::StepArgument);
            if let Some(step) = step {
                for (i, arg) in step.args.iter().enumerate() {
                    self.expression(
                        &mut guards,
                        &c,
                        Use::Argument(i),
                        args.next().ok_or(LINK)?,
                        &arg.value,
                    )?;
                }
            }
            if args.next().is_some() {
                return Err(LINK);
            }
            let mut tape = d.file.children(owner, Role::Expression);
            for (i, arm) in catch.iter().flat_map(|catch| &catch.arms).enumerate() {
                if let CatchAction::Transfer(Terminal::ReturnOk(Some(e))) = &arm.action {
                    self.expression(&mut guards, &c, Use::Catch(i), tape.next().ok_or(LINK)?, e)?;
                }
            }
            // Catches see the incoming environment. The transfer sees success,
            // including this result. Blocks come after *all* executable steps.
            if let (Site::Step(i), Some(name)) = (site, step.and_then(|s| s.bind.as_ref()))
                && name != "_"
            {
                guards.locals.insert(name.clone(), i);
            }
            if let Some(transfer) = transfer {
                self.transfer(&mut guards, &c, transfer, &mut tape)?;
            }
            if tape.next().is_some() {
                return Err(LINK);
            }
        }
        if !nodes.is_empty() {
            return Err(LINK);
        }
        Ok(guards)
    }

    fn index_guards(&self, id: &DeclId, flat: &FlatFlowIndex<'_>) -> Result<Guards> {
        let owner = self.ctx.mark(id).ok_or(LINK)?;
        let table = &self.checked.graph.source.table;
        let facts = &self.checked.facts;
        let calls = self
            .checked
            .lowered
            .calls
            .iter()
            .filter(|c| c.step.parent().as_ref() == Some(id))
            .map(|c| (&c.step, c))
            .collect::<BTreeMap<_, _>>();
        let mut guards = Guards::default();
        for (i, info) in flat.steps.iter().enumerate() {
            let name = &info.step.name;
            let step = table.member(id, name).ok_or(LINK)?;
            let call = calls.get(step).ok_or(LINK)?;
            if step.kind() != Kind::Step
                || step.parent().as_ref() != Some(id)
                || self.ctx.mark(step).ok_or(LINK)?.location.path != owner.location.path
                || facts.callees.get(step) != Some(&call.target)
                || !facts.signatures.contains_key(&call.target)
                || guards.steps.insert(name.clone(), i).is_some()
            {
                return Err(LINK);
            }
            guards.ids.push(step.clone());
            guards.calls.push((
                self.slots.get(&call.target)?,
                call.actuals.iter().map(|(i, _)| *i).collect(),
            ));
        }
        for (&label, &name) in &flat.label_to_entry_step {
            guards
                .labels
                .insert(label.into(), *guards.steps.get(name).ok_or(LINK)?);
        }
        Ok(guards)
    }
    fn transfer(
        &self,
        guards: &mut Guards,
        c: &Consumer<'_>,
        transfer: &StepTransfer,
        tape: &mut impl Iterator<Item = NodeId>,
    ) -> Result<()> {
        let mut add =
            |role, expr: &Expr| self.expression(guards, c, role, tape.next().ok_or(LINK)?, expr);
        let (index, last) = match transfer {
            StepTransfer::Terminal(t) => (0, t),
            StepTransfer::IfElse {
                branches,
                else_branch,
            } => {
                if branches.is_empty() {
                    return Err(LINK);
                }
                for (i, (expr, term)) in branches.iter().enumerate() {
                    add(Use::Guard(i), expr)?;
                    if let Terminal::ReturnOk(Some(e)) = term {
                        add(Use::Return(i), e)?;
                    }
                }
                (branches.len(), else_branch)
            }
        };
        if let Terminal::ReturnOk(Some(e)) = last {
            add(Use::Return(index), e)?;
        }
        Ok(())
    }

    fn expression(
        &self,
        g: &mut Guards,
        c: &Consumer<'_>,
        role: Use,
        node: NodeId,
        expr: &Expr,
    ) -> Result<()> {
        let file = c.file;
        let nodes = &file.doc.source.nodes;
        let production = nodes.get(node.0).ok_or(LINK)?;
        let expected = if matches!(role, Use::Argument(_)) {
            Role::StepArgument
        } else {
            Role::Expression
        };
        if production.parent != Some(c.owner) || production.role != expected {
            return Err(LINK);
        }
        let span = production.span;
        let mut tape = nodes
            .iter()
            .enumerate()
            .skip(node.0.checked_add(1).ok_or(LINK)?)
            .take_while(|(_, n)| n.span.start < span.end)
            .filter(|(_, n)| n.role == Role::FieldPath);
        let guard = matches!(role, Use::Guard(_));
        let simple = guard
            .then(|| simple(expr))
            .flatten()
            .and_then(|(path, _)| g.label(path));
        let start = g.reads.len();
        let add = |operand: Operand, typed, ordinal| {
            #[cfg(not(test))]
            let _: usize = ordinal;
            Read {
                site: c.site,
                role,
                #[cfg(test)]
                producer: if let Operand::History(p) = &operand {
                    g.ids.get(*p).cloned()
                } else {
                    None
                },
                operand,
                simple,
                typed,
                #[cfg(test)]
                origin: Origin {
                    consumer: c.id.clone(),
                    node,
                    mark: file.node(node),
                    ordinal,
                },
            }
        };
        for (ordinal, path) in paths(expr).into_iter().enumerate() {
            let (i, n) = tape.next().ok_or(LINK)?;
            let at = NodeId(i);
            if n.span.start < span.start
                || n.span.end > span.end
                || !file.parents(at).any(|p| p == node)
            {
                return Err(LINK);
            }
            verify_tokens(file, at, path.value)?;
            if !path.callee {
                let operand = g.classify(path.value, self.ctx.reference(&file.node(at)), role);
                let typed = if guard
                    && self.operational()
                    && path.typed
                    && path.value.path.segments.len() == 1
                    && path.value.fields == ["outcome"]
                {
                    g.label(path.value)
                } else {
                    None
                };
                g.reads.push(add(operand, typed, ordinal));
            }
        }
        if tape.next().is_some() {
            return Err(LINK);
        }
        if guard && g.reads.len() == start {
            g.reads.push(add(Operand::Other, None, 0));
        }
        if let Use::Guard(arm) = role
            && !self.operational()
        {
            reference_arm(self.checked, g, start, arm, expr)?;
        } else {
            for read in g.reads.get(start..).ok_or(LINK)? {
                read.decision(Stage::Binding, None)?;
            }
        }
        Ok(())
    }
}
fn reference_arm(
    checked: &CheckedModel,
    g: &mut Guards,
    index: usize,
    arm: usize,
    expr: &Expr,
) -> Result<()> {
    let read = g.reads.get(index).ok_or(LINK)?;
    let (Site::Step(pc), Some(tags)) = (read.site, tags(expr)) else {
        return read.decision(Stage::Shape, Some(GUARD));
    };
    let Some(p) = read.producer().filter(|p| *p < pc) else {
        return read.decision(Stage::Binding, Some(GUARD));
    };
    let step = g.ids.get(p).ok_or(LINK)?;
    let facts = &checked.facts;
    let signature = facts
        .signatures
        .get(facts.callees.get(step).ok_or(LINK)?)
        .ok_or(LINK)?;
    if tags.iter().any(|tag| {
        tag != "'ok'" && !signature.logic.contains_key(tag) && !signature.env.contains_key(tag)
    }) {
        return read.decision(Stage::Binding, Some(GUARD));
    }
    if g.arms.insert((pc, arm), (index, tags)).is_some() {
        return Err(LINK);
    }
    read.decision(Stage::Binding, None)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mismatch {
    Step,
    Arm(usize),
    Else(usize),
    Flag,
}

impl Guards {
    // Unexpected flags have an exact step identity but need not have an
    // expression. Never manufacture a read to explain such a discrepancy.
    #[cfg(not(test))]
    const fn mismatch(&self, _: usize, _: Mismatch) -> Gap {
        let _ = self;
        LINK
    }
    #[cfg(test)]
    fn mismatch(&self, pc: usize, fault: Mismatch) -> Gap {
        let read = self.reads.iter().find(|r| match fault {
            Mismatch::Arm(i) => r.site == Site::Step(pc) && r.role == Use::Guard(i),
            Mismatch::Else(i) => r.site == Site::Step(pc) && r.role == Use::Return(i),
            Mismatch::Flag => r.simple == Some(pc) || r.typed == Some(pc),
            Mismatch::Step => false,
        });
        capture::decision(
            read,
            Stage::Lowered,
            Some("missing_checked_operand"),
            Some((pc, self.ids.get(pc).cloned(), fault)),
        );
        LINK
    }
    fn check_condition(
        &self,
        pc: usize,
        i: usize,
        producer: usize,
        actual: &[String],
    ) -> Result<()> {
        let missing = || self.mismatch(pc, Mismatch::Arm(i));
        let (idx, tags) = self.arms.get(&(pc, i)).ok_or_else(missing)?;
        let read = self.reads.get(*idx).ok_or_else(missing)?;
        if read.site != Site::Step(pc)
            || read.role != Use::Guard(i)
            || read.producer() != Some(producer)
            || producer >= pc
            || pc >= usize::from(u16::MAX)
            || tags != actual
        {
            return read.decision(Stage::Lowered, Some("missing_checked_operand"));
        }
        Ok(())
    }
    fn lowered(
        &self,
        flat: &FlatFlowIndex<'_>,
        program: &CompiledFlow,
        operational: bool,
    ) -> Result<()> {
        for (pc, step) in program.steps.iter().enumerate() {
            let bad_step = || self.mismatch(pc, Mismatch::Step);
            let src = flat.steps.get(pc).ok_or_else(bad_step)?.step;
            if self.calls.get(pc).ok_or_else(bad_step)?.0 != step.callee_port {
                return Err(bad_step());
            }
            match (&src.transfer, &step.next) {
                (
                    Some(StepTransfer::IfElse {
                        branches,
                        else_branch,
                    }),
                    Next::Conditional { arms, else_target },
                ) => {
                    if arms.len() != branches.len() {
                        return Err(
                            self.mismatch(pc, Mismatch::Arm(arms.len().min(branches.len())))
                        );
                    }
                    if self.target(else_branch).as_ref() != Ok(else_target) {
                        return Err(self.mismatch(pc, Mismatch::Else(branches.len())));
                    }
                    for (i, ((condition, target), (_, term))) in
                        arms.iter().zip(branches).enumerate()
                    {
                        if self.target(term).as_ref() != Ok(target) {
                            return Err(self.mismatch(pc, Mismatch::Arm(i)));
                        }
                        if !operational {
                            self.check_condition(pc, i, condition.step_idx, &condition.tags)?;
                        }
                    }
                }
                (Some(StepTransfer::Terminal(t)), Next::Simple(actual))
                    if self.target(t).as_ref() == Ok(actual) => {}
                (None, Next::Simple(_)) => {}
                (None, Next::Conditional { .. }) if operational => {}
                (Some(StepTransfer::IfElse { .. }), _) => {
                    return Err(self.mismatch(pc, Mismatch::Arm(0)));
                }
                _ => return Err(bad_step()),
            }
            if operational
                && let Next::Conditional { arms, .. } = &step.next
                && let Some(i) = arms
                    .iter()
                    .position(|(c, _)| c.step_idx != usize::MAX || !c.tags.is_empty())
            {
                return Err(self.mismatch(pc, Mismatch::Arm(i)));
            }
        }
        Ok(())
    }
}

impl Bindings<'_> {
    /// Account for shared tracking and verify surviving reads before publication.
    ///
    /// # Errors
    /// Inconsistent lowering, transaction writers and ambiguous bypasses are rejected.
    pub(super) fn check_history(
        &self,
        flat: &FlatFlowIndex<'_>,
        program: &mut CompiledFlow,
        guards: &Guards,
    ) -> Result<()> {
        let old = program
            .steps
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.track_outcome.then_some(i))
            .collect::<BTreeSet<_>>();
        #[cfg(test)]
        capture::original(&old);
        guards.lowered(flat, program, self.operational())?;
        let edges = successors(flat, program)?;
        let mut causes = BTreeSet::new();
        let mut retain = BTreeSet::new();
        for read in &guards.reads {
            causes.extend(read.simple);
            causes.extend(read.typed);
            if let Some(i) = read.producer() {
                if matches!(read.role, Use::Guard(_)) {
                    if !old.contains(&i) {
                        return read.decision(Stage::Lowered, Some("missing_checked_operand"));
                    }
                    retain.insert(i);
                } else if self.operational() && old.contains(&i) {
                    // Exit reads protect existing evidence but cannot allocate it.
                    retain.insert(i);
                }
            }
        }
        let unexplained = old.symmetric_difference(&causes).next().or_else(|| {
            if self.operational() {
                None
            } else {
                old.symmetric_difference(&retain).next()
            }
        });
        if let Some(&pc) = unexplained {
            return Err(guards.mismatch(pc, Mismatch::Flag));
        }
        for i in old.difference(&retain) {
            program.steps.get_mut(*i).ok_or(LINK)?.track_outcome = false;
        }
        #[cfg(test)]
        capture::tracking(&retain);
        guards.check_producers(program, &edges, &retain, self.operational())
    }
}
impl Guards {
    fn check_producers(
        &self,
        program: &CompiledFlow,
        edges: &super::Successors,
        retain: &BTreeSet<usize>,
        operational: bool,
    ) -> Result<()> {
        for read in &self.reads {
            if let Some(p) = read.producer().filter(|p| retain.contains(p))
                && (operational || matches!(read.role, Use::Guard(_)))
                && let Some(tx) = program.steps.get(p).ok_or(LINK)?.enclosing_tx
            {
                return read.decision(Stage::Transaction(tx), Some(TX));
            }
            read.decision(Stage::Lowered, None)?;
        }
        if !operational {
            let stale = ambiguous(edges, retain)?;
            for read in &self.reads {
                if matches!(read.role, Use::Guard(_))
                    && let Some(p) = read.producer()
                    && stale.contains(&p)
                {
                    #[cfg(test)]
                    capture::crossings(super::offending(edges, p));
                    return read.decision(Stage::Bypass, Some(BYPASS));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
use super::FlowModel;
#[cfg(test)]
use capture::Origin;
#[cfg(test)]
pub(super) use capture::{begin, finish, participate};
#[cfg(test)]
mod capture {
    use super::{BTreeSet, DeclId, FlowModel, Gap, Mismatch, NodeId, Read, Result, Stage};
    use crate::candidate::{identity::Mark, operational::Edition};
    use std::cell::RefCell;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(super) struct Origin {
        pub consumer: Option<DeclId>,
        pub node: NodeId,
        pub mark: Mark,
        pub ordinal: usize,
    }
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(super) struct Decision {
        pub read: Option<Read>,
        pub mismatch: Option<(usize, Option<DeclId>, Mismatch)>,
        pub stage: Stage,
        pub error: Option<&'static str>,
    }
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(super) struct Check {
        pub flow: DeclId,
        pub decisions: Vec<Decision>,
        pub original: Option<BTreeSet<usize>>,
        pub sets: Option<(BTreeSet<usize>, BTreeSet<usize>)>,
        pub crossings: Option<super::super::Crossings>,
    }
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(super) struct Attempt {
        pub sequence: usize,
        pub entry: DeclId,
        pub family: Option<DeclId>,
        pub edition: Option<Edition>,
        pub active: Vec<DeclId>,
        pub checks: Vec<Check>,
        pub result: Option<Result<()>>,
    }
    #[derive(Default)]
    struct Log {
        attempts: Vec<Attempt>,
        decisions: usize,
        incomplete: bool,
    }
    thread_local! {
        static RECORD:RefCell<Option<Log>>=const{RefCell::new(None)};
    }

    pub(super) fn observe<T>(run: impl FnOnce() -> T) -> (T, Option<Vec<Attempt>>) {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                RECORD.with(RefCell::take);
            }
        }
        RECORD.with_borrow_mut(|state| {
            assert!(state.is_none());
            *state = Some(Log::default());
        });
        let _reset = Reset;
        let result = run();
        let log = RECORD
            .with(RefCell::take)
            .filter(|l| !l.incomplete && l.attempts.iter().all(|a| a.result.is_some()));
        (result, log.map(|l| l.attempts))
    }
    fn update(f: impl FnOnce(&mut Log) -> Option<()>) {
        RECORD.with_borrow_mut(|state| {
            if let Some(log) = state
                && !log.incomplete
                && f(log).is_none()
            {
                log.incomplete = true;
            }
        });
    }
    pub(in super::super) fn begin(
        entry: &DeclId,
        family: Option<&DeclId>,
        edition: Edition,
        active: &[DeclId],
    ) {
        update(|l| {
            if l.attempts.len() >= 256 {
                return None;
            }
            l.attempts.push(Attempt {
                sequence: l.attempts.len(),
                entry: entry.clone(),
                family: family.cloned(),
                edition: family.map(|_| edition),
                active: active.to_vec(),
                checks: vec![],
                result: None,
            });
            Some(())
        });
    }
    pub(in super::super) fn participate(flow: &DeclId) {
        update(|l| {
            l.attempts.last_mut()?.checks.push(Check {
                flow: flow.clone(),
                decisions: vec![],
                original: None,
                sets: None,
                crossings: None,
            });
            Some(())
        });
    }
    pub(in super::super) fn finish(result: &Result<FlowModel>) {
        update(|l| {
            l.attempts.last_mut()?.result = Some(result.as_ref().map(|_| ()).map_err(Gap::clone));
            Some(())
        });
    }
    pub(super) fn decision(
        read: Option<&Read>,
        stage: Stage,
        error: Option<&'static str>,
        mismatch: Option<(usize, Option<DeclId>, Mismatch)>,
    ) {
        update(|l| {
            if l.decisions >= 4096 {
                return None;
            }
            l.decisions += 1;
            l.attempts
                .last_mut()?
                .checks
                .last_mut()?
                .decisions
                .push(Decision {
                    read: read.cloned(),
                    mismatch,
                    stage,
                    error,
                });
            Some(())
        });
    }
    pub(super) fn original(old: &BTreeSet<usize>) {
        update(|l| {
            l.attempts.last_mut()?.checks.last_mut()?.original = Some(old.clone());
            Some(())
        });
    }
    pub(super) fn tracking(new: &BTreeSet<usize>) {
        update(|l| {
            let check = l.attempts.last_mut()?.checks.last_mut()?;
            check.sets = Some((check.original.take()?, new.clone()));
            Some(())
        });
    }
    pub(super) fn crossings(pair: Option<super::super::Crossings>) {
        update(|l| {
            l.attempts.last_mut()?.checks.last_mut()?.crossings = Some(pair?);
            Some(())
        });
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod outcome_tests;

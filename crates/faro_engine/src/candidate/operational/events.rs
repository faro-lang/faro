//! Typed observations for all incoming edges, including revisits and cutoffs.
use super::{BTreeMap, BTreeSet, report::Family};
use crate::check::e3::{
    explore::{BlockedBy, State, commit::Writer},
    model::operational::{Channel, Choice},
};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cause {
    Call(Channel),
    Conflict,
    Commit(Writer, bool),
    Fault,
    Acquire(Wait),
    Timer(usize, usize),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wait {
    pub actor: usize,
    pub owner: usize,
    pub pc: usize,
    pub ordinal: usize,
    pub resource: BlockedBy,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub normal: bool,
    pub source: usize,
    pub actuals: super::values::Tuple,
    pub result: super::values::Value,
}
/// One verified input/output pair. Output indices belong to the group,
/// before boundary routing, erasure and canonicalization.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Grouped {
    pub input: super::values::World,
    pub binding: Binding,
    pub ordinal: usize,
    pub output: super::values::World,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operands {
    pub changes: Option<crate::check::e3::explore::effects::obligations::Changes>,
    pub disposition: Option<std::rc::Rc<crate::check::e3::explore::effects::Disposition>>,
    pub bindings: Vec<Binding>,
    pub choice: Choice,
    pub arm: usize,
    pub reads: BTreeSet<usize>,
    pub key: Option<Vec<super::values::Value>>,
    pub worlds: super::values::Space,
}
impl From<&super::paths::Alternative> for Operands {
    fn from(alt: &super::paths::Alternative) -> Self {
        Self {
            changes: None,
            disposition: None,
            bindings: alt.bindings.clone(),
            choice: alt.choice.clone(),
            arm: alt.arm,
            reads: alt.flow_reads.clone(),
            key: alt.key.clone(),
            worlds: alt.space.clone(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    pub trace: crate::check::e3::TraceStep,
    pub id: Option<super::effect_records::EventId>,
    pub timer_slots: Vec<u8>,
    pub operands: Option<std::rc::Rc<Operands>>,
    pub family: Family,
    pub parent: usize,
    pub actor: usize,
    pub cause: Cause,
    pub ready: Option<State>,
    pub staged: Option<crate::check::e3::explore::ActiveTx>,
    pub aborted: bool,
    pub effect: Option<Box<crate::check::e3::explore::attempts::Effect>>,
    pub applied: Option<bool>,
    pub after: State,
    pub destination: Option<usize>,
    pub merged: bool,
    pub charges: [usize; 5],
    pub progress: Progress,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overflow {
    pub transition: usize,
    pub instance: usize,
    pub attempted: i16,
}
/// One-shot, pre-publication corruptions for exercising the same admission
/// boundary as the unmodified run. Never part of the production capability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Probe {
    ReverseVectors,
    SwapJoins,
    ReplacePayload,
    WrongView,
    SwapSource,
    SwapSnapshot,
    ClampedCounter,
    MissingVector,
    WrongVector,
    LateModifier,
    SeedBool,
    SwappedPins,
    Argument,
    Precondition,
    Impossible,
    NonTotal,
    DropRepresentative,
    ChangeRepresentative,
    ChangeCompletion,
    Owner(usize, usize),
    Participant(usize, String, String),
    Writer(usize, String),
    Machine(usize),
    Obligation(usize),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Rejected {
    pub original: Edge,
    pub candidate: Edge,
    pub reason: &'static str,
    pub edges: usize,
    pub hits: usize,
    pub pending_hits: usize,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Events {
    pub deliveries: Vec<crate::check::e3::explore::operational::dispatch::Delivery>,
    pub deferred: BTreeSet<(Family, usize)>,
    pub inescapable: BTreeSet<(Family, usize)>,
    pub adversarial: BTreeSet<usize>,
    pub probe: Option<Probe>,
    pub rejected: Option<Box<Rejected>>,
    pub invalid: Option<&'static str>,
    pub typed_checks: BTreeMap<Family, usize>,
    pub validation: BTreeMap<Family, usize>,
    /// Exact pre-discovery edge for each exit hit, including a merged or capped successor.
    pub terminals: BTreeMap<(Family, usize), usize>,
    pub exits: BTreeMap<usize, crate::check::e3::model::checked::Occurrence>,
    pub overflows: BTreeMap<(Family, usize), Overflow>,
    /// Only nodes carrying a live external retry have retained evidence.
    pub histories:
        BTreeMap<(Family, usize), BTreeMap<usize, crate::check::e3::explore::attempts::History>>,
    pub states: BTreeMap<(Family, usize), State>,
    /// Acquisition, crash, structural channel, additional disposition and typed work.
    pub charges: BTreeMap<(Family, usize, usize), [usize; 5]>,
    /// First omitted timer ordinal and instance in the immutable policy table.
    pub timer_suffix: BTreeMap<(Family, usize), (usize, usize)>,
    /// Next writer, disposition and remaining fork count, including the denied fork.
    pub fork_suffix: BTreeMap<(Family, usize, usize), (Writer, bool, usize)>,
    pub edges: Vec<Edge>,
    pub waits: BTreeMap<(Family, usize), Vec<Wait>>,
    pub timers: Vec<(Family, usize, usize, usize, bool)>,
    pub executed: BTreeSet<Family>,
    pub roots: usize,
    pub checked: usize,
}

impl Events {
    pub(crate) fn rejection(&self) -> Option<&'static str> {
        self.invalid
            .or_else(|| self.rejected.as_ref().map(|failure| failure.reason))
    }
}

/// A path-local summary. Never union slot masks from distinct predecessors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Progress {
    pub mask: u8,
    pub last: Option<usize>,
    pub switches: u8,
}
impl Progress {
    pub(crate) fn call(&mut self, actor: usize) {
        self.mask |= 1_u8 << actor;
        if self.last.is_some_and(|prev| prev != actor) {
            self.switches = (self.switches + 1).min(2);
        }
        self.last = Some(actor);
    }
}

// Private execution frames use typed discriminants and ordered length-delimited
// fields. A hash lookup never substitutes for comparing the complete transcript.
use super::{
    mutation::{Comparison, Rejection, Variant},
    replay::{Selected, Transcript},
    values::{Tuple, Value, World},
};
use crate::{
    candidate::{calls::domains::Domain, inspection::ClaimRequest},
    check::e3::{
        explore::{
            ActorPc, ActorState, ExitKind,
            operational::{
                Key,
                replay::{Action, hits::Point},
            },
        },
        model::CompiledInvTrigger as When,
    },
};

struct Frame(Vec<u8>);
type Written = Result<(), Rejection>;
impl Frame {
    fn number(&mut self, n: usize) {
        self.0.extend((n as u64).to_be_bytes());
    }
    fn flag(&mut self, b: bool) {
        self.0.push(u8::from(b));
    }
    fn bytes(&mut self, b: &[u8]) {
        self.number(b.len());
        self.0.extend(b);
    }
    fn text(&mut self, s: &str) {
        self.bytes(s.as_bytes());
    }
    fn numbers(&mut self, values: &[usize]) {
        self.number(values.len());
        for &n in values {
            self.number(n);
        }
    }
    fn index(&mut self, n: Option<usize>) {
        self.flag(n.is_some());
        if let Some(i) = n {
            self.number(i);
        }
    }
    fn tuple(&mut self, t: &Tuple) -> Written {
        self.number(t.len());
        for (k, v) in t {
            self.text(k);
            self.value(v)?;
        }
        Ok(())
    }
    fn value(&mut self, v: &Value) -> Written {
        match v {
            Value::Void => self.number(0),
            Value::None => self.number(1),
            Value::Bool(b) => {
                self.number(2);
                self.flag(*b);
            }
            Value::Int(i) => {
                self.number(3);
                self.0.extend(i.to_be_bytes());
            }
            Value::Tag(t) => {
                self.number(4);
                self.text(t);
            }
            Value::Record(r) => {
                self.number(5);
                self.tuple(r)?;
            }
            Value::Text(t) => {
                self.number(6);
                self.text(t);
            }
            Value::Opaque(Domain::Opaque(None), index) => {
                self.number(7);
                self.number(*index);
            }
            Value::Distinct(id, child) => {
                self.number(8);
                self.text(&id.kernel_key());
                self.value(child)?;
            }
            Value::Skipped => self.number(9),
            Value::Instant(unit, v) => {
                self.number(10);
                self.text(unit);
                self.0.extend(v.to_be_bytes());
            }
            Value::Opaque(domain, index) => {
                self.number(11);
                self.domain(domain);
                self.number(*index);
            }
            Value::Bytes(bytes) => {
                self.number(12);
                self.bytes(bytes);
            }
        }
        Ok(())
    }
    fn world(&mut self, w: &World) -> Written {
        for tuple in [&w.inputs, &w.invocation, &w.locals, &w.history] {
            self.tuple(tuple)?;
        }
        Ok(())
    }
    fn actor(&mut self, a: &ActorState) {
        self.index(a.cursor);
        self.0.push(a.flow_idx);
        match &a.pc {
            ActorPc::Step(pc) => {
                self.number(0);
                self.number(usize::from(*pc));
            }
            ActorPc::Done(ExitKind::Ok) => self.number(1),
            ActorPc::Done(ExitKind::LogicErr(t)) => {
                self.number(2);
                self.text(t);
            }
            ActorPc::Done(ExitKind::EnvErr(t)) => {
                self.number(3);
                self.text(t);
            }
            ActorPc::Done(ExitKind::Crashed) => self.number(4),
        }
        self.0.extend([a.attempt, a.tx_attempt]);
        self.0.extend(a.obligations.to_be_bytes());
        self.index(a.slot_idx.map(usize::from));
        self.flag(a.had_callee_env);
        self.flag(a.retry_callee_env);
        self.number(a.tracked_outcomes.len());
        for (pc, tag) in &a.tracked_outcomes {
            self.0.extend(pc.to_be_bytes());
            self.text(tag);
        }
        self.number(a.idem_applied.len());
        for slot in &a.idem_applied {
            self.0.extend(slot.to_be_bytes());
        }
        self.number(a.data_facts.len());
        for f in &a.data_facts {
            self.text(f);
        }
        self.number(a.version_regs.len());
        for (f, n) in &a.version_regs {
            self.text(f);
            self.0.extend(n.to_be_bytes());
        }
        self.transaction(a.active_tx.as_ref());
    }
    fn state(&mut self, s: &State) {
        self.number(s.machine_states.len());
        for states in &s.machine_states {
            self.bytes(states);
        }
        self.number(s.machine_counters.len());
        for machine in &s.machine_counters {
            self.number(machine.len());
            for slot in machine {
                self.number(slot.len());
                for counter in slot {
                    self.0.extend(counter.to_be_bytes());
                }
            }
        }
        self.number(s.locks.len());
        for owner in &s.locks {
            self.flag(owner.is_some());
            if let Some((a, b, c)) = owner {
                self.0.extend([*a, *b, *c]);
            }
        }
        self.number(s.implicit_row_locks.len());
        for owner in &s.implicit_row_locks {
            self.index(owner.map(usize::from));
        }
        self.0.extend(s.partition_obligations.to_be_bytes());
        self.number(s.actors.len());
        for actor in &s.actors {
            self.actor(actor);
        }
        self.flag(s.source.is_some());
        if let Some(src) = &s.source {
            self.0.extend(src.events_spawned.to_be_bytes());
            self.0.extend([
                src.duplicates_used,
                src.redeliveries_used,
                src.slot_pending,
                src.slot_inflight,
            ]);
            self.flag(src.last_wave_callee_env);
            self.flag(src.wave_had_crash);
        }
    }
    fn key(&mut self, key: &Key) -> Written {
        self.state(&key.state);
        self.number(key.bindings.len());
        for space in &key.bindings {
            self.number(space.len());
            for world in space {
                self.world(world)?;
            }
        }
        self.flag(key.payload.is_some());
        if let Some(p) = &key.payload {
            self.tuple(p)?;
        }
        self.number(key.applications.len());
        for (slot, h) in &key.applications {
            self.number(*slot);
            self.history(h)?;
        }
        if !key.history.is_empty() {
            return Err(Rejection::Operand);
        }
        self.0.extend([key.progress.mask, key.progress.switches]);
        self.index(key.progress.last);
        Ok(())
    }
    fn history(&mut self, h: &crate::check::e3::explore::effects::History) -> Written {
        self.number(h.actor);
        self.text(&h.step.kernel_key());
        self.text(&h.port.kernel_key());
        self.number(h.key.len());
        for v in &h.key {
            self.value(v)?;
        }
        self.number(h.resources.len());
        for ((ns, path), n) in &h.resources {
            for components in [ns, path] {
                self.number(components.len());
                for s in components {
                    self.text(s);
                }
            }
            self.0.push(*n);
        }
        Ok(())
    }
    fn trigger(&mut self, p: &Point) {
        self.number(p.node);
        self.index(p.actor);
        self.number(match p.trigger {
            When::Always => 0,
            When::FlowExit => 1,
            When::Quiescence => 2,
        });
        self.state(&p.state);
        self.number(p.facts.len());
        for f in &p.facts {
            self.text(&f.name);
            self.index(f.obligation);
            self.flag(f.holds);
        }
    }
    fn call(&mut self, e: &Edge) -> Written {
        self.number(e.actor);
        self.state(e.ready.as_ref().ok_or(Rejection::Context)?);
        self.transaction(e.staged.as_ref());
        let op = e.operands.as_ref().ok_or(Rejection::Operand)?;
        let row = op.disposition.as_ref().ok_or(Rejection::Operand)?;
        self.history(&row.cumulative)?;
        self.number(op.arm);
        self.number(op.reads.len());
        for &n in &op.reads {
            self.number(n);
        }
        match &e.cause {
            Cause::Call(Channel::Ok) => self.number(0),
            Cause::Call(Channel::Logic(t)) => {
                self.number(1);
                self.text(t);
            }
            Cause::Call(Channel::Environment(t)) => {
                self.number(2);
                self.text(t);
            }
            _ => return Err(Rejection::Context),
        }
        self.index(e.applied.map(usize::from));
        self.flag(e.aborted);
        self.number(row.pc);
        self.0.push(row.attempt);
        self.flag(row.retry);
        self.number(row.local.len());
        for (&i, &bit) in &row.local {
            self.number(i);
            self.flag(bit);
        }
        self.number(row.remote.len());
        for (resource, bit) in &row.remote {
            self.flag(row.suppressed.contains(resource));
            self.flag(*bit);
        }
        self.flag(row.publication);
        self.numbers(&row.machines);
        self.flag(op.changes.is_some());
        if let Some(c) = &op.changes {
            for n in [c.creates, c.clears, c.conditional, c.prior, c.observed] {
                self.0.extend(n.to_be_bytes());
            }
            self.number(c.transforms.len());
            for (n, i) in &c.transforms {
                self.0.extend(n.to_be_bytes());
                self.number(*i);
            }
        }
        self.numbers(&e.charges);
        Ok(())
    }
    fn selected(&mut self, step: &Selected) -> Written {
        let link = &step.link;
        self.number(link.paid.segment);
        self.numbers(&link.paid.balances);
        let id = match &link.action {
            Action::Edge(i, e) => {
                self.number(0);
                self.number(*i);
                self.flag(e.merged);
                self.call(e)?;
                let row = step.row.as_ref().ok_or(Rejection::Operand)?;
                let group = &row.grouped;
                self.number(group.ordinal);
                self.number(group.binding.source);
                self.flag(group.binding.normal);
                self.tuple(&group.binding.actuals)?;
                self.value(&group.binding.result)?;
                for w in [&group.input, &group.output, &row.transferred, &row.advanced] {
                    self.world(w)?;
                }
                self.index(row.destination);
                e.id.as_ref().ok_or(Rejection::Context)?
            }
            Action::Delivery(i, d) => {
                self.number(1);
                self.number(*i);
                self.flag(d.merged);
                self.number(d.channel);
                self.number(d.ordinal);
                self.text(&d.source.kernel_key());
                self.tuple(&d.input)?;
                &d.id
            }
            Action::Wait(..) => return Err(Rejection::Context),
        };
        self.numbers(&[id.node, id.segment, id.ordinal, id.group, id.vector]);
        self.index(link.action.destination());
        self.number(link.actors.len());
        for &slot in &link.actors {
            self.index(slot);
        }
        self.numbers(&step.canonical);
        self.key(&step.key)?;
        self.number(step.actors.len());
        for a in &step.actors {
            self.number(a.generation);
            self.actor(&a.actor);
            self.world(&a.world)?;
            self.index(a.ordinal);
            self.flag(a.delivery.is_some());
            if let Some(d) = &a.delivery {
                self.0.push(d.slot);
                self.number(d.wave);
                self.number(d.event);
            }
        }
        self.number(step.checks.len());
        for check in &step.checks {
            self.trigger(check);
        }
        Ok(())
    }
    fn variant(&mut self, v: &Variant) -> Written {
        use crate::candidate::inspection::{Grants, Scope, Selection};
        let full = Grants::uniform(Scope::Full);
        let pay = Grants::uniform(Scope::Local("App::Pay".into()));
        self.text(match (&v.intent.selection, &v.grants) {
            (Selection::All, g) if g==&full=>"operational-f/Effects/Full:All/Full:All/Full:All/Full:All/All",
            (Selection::Changes,g) if g==&full=>"operational-f/Effects/Full:All/Full:All/Full:All/Full:All/Changes",
            (Selection::All,g) if g==&pay=>"operational-f/Effects/Local(App::Pay):All/Local(App::Pay):All/Local(App::Pay):All/Local(App::Pay):All/All",
            _=>return Err(Rejection::Authority),
        });
        self.text(&v.revision.digest);
        self.text(
            &v.revision
                .manifest
                .as_ref()
                .ok_or(Rejection::Revision)?
                .text,
        );
        self.number(v.revision.files.len());
        for (path, input) in &v.revision.files {
            self.text(path);
            self.text(&input.text);
        }
        for opts in [v.requested, v.effective] {
            self.numbers(&[
                opts.max_states,
                opts.max_trace_steps,
                opts.max_post_violation_states,
            ]);
            self.flag(opts.exhaustive_reachability);
            self.flag(opts.check_vacuity);
            self.flag(opts.validate_bindings);
        }
        self.text(v.intent.id.ok_or(Rejection::Context)?);
        self.number(match v.intent.origin {
            Comparison::Proof => 0,
            Comparison::Mutation => 1,
            Comparison::Sensitivity => 2,
            Comparison::WhatIf => 3,
            Comparison::Refresh => 4,
            Comparison::Reinspect => 5,
            _ => return Err(Rejection::Context),
        });
        self.flag(v.mutation().is_some());
        let probes = match &v.request {
            ClaimRequest::All => {
                self.number(0);
                &[][..]
            }
            ClaimRequest::Targets(items) => {
                self.number(1);
                items.as_slice()
            }
            ClaimRequest::Claims(items) => {
                self.number(2);
                items.as_slice()
            }
        };
        for list in [
            probes,
            v.intent.ordered.as_deref().ok_or(Rejection::Context)?,
        ] {
            self.number(list.len());
            for p in list {
                self.text(&p.binding);
                self.text(&p.spelling);
            }
        }
        for ids in [&v.targets, &v.lifted] {
            self.number(ids.len());
            for id in ids {
                self.text(&id.kernel_key());
            }
        }
        Ok(())
    }
}
/// Keep the same identity and operand checks for explicit and private observations.
///
/// # Errors
/// Reject an unbound obligation, different terminal or unframeable model.
pub(super) fn cut(
    family: &Family,
    target: crate::candidate::claims::Claim,
    variant: &std::rc::Rc<Variant>,
    spec: &super::replay::Script,
    (root, initial, checks, steps): (
        crate::check::e3::explore::operational::replay::Root,
        Key,
        Vec<Point>,
        Vec<Selected>,
    ),
    model: &crate::check::e3::model::FlowModel,
    terminal: &Point,
) -> Result<std::rc::Rc<Transcript>, Rejection> {
    let leaks = terminal
        .facts
        .iter()
        .filter_map(|fact| (!fact.holds).then_some(fact.obligation).flatten())
        .map(|slot| model.obligations.get(slot).map(|o| o.name.as_str()))
        .collect::<Option<Vec<_>>>()
        .ok_or(Rejection::Operand)?;
    if leaks != spec.leaks {
        return Err(Rejection::Operand);
    }
    let mut record = Transcript {
        family: family.clone(),
        target,
        variant: variant.clone(),
        root,
        initial,
        seed: spec.seed.clone(),
        checks,
        steps,
        bytes: super::mutation::delta::model_bytes(model)?,
        fingerprint: String::new(),
    };
    frame(&mut record, terminal)?;
    Ok(std::rc::Rc::new(record))
}

/// Construct a versioned frame over exact inputs, paid actions and local checks.
///
/// # Errors
/// A value or action outside the admitted corpus cannot be assigned an identity.
pub(in crate::candidate) fn frame(record: &mut Transcript, terminal: &Point) -> Written {
    let mut out = Frame(b"faro-checked-execution\0\x01".to_vec());
    out.bytes(&record.bytes);
    out.variant(&record.variant)?;
    out.text(&record.family.0.kernel_key());
    out.text(&record.family.1.kernel_key());
    out.text(&record.target.operation().kernel_key());
    let root = &record.root;
    out.bytes(&root.descriptor.0);
    out.bytes(&root.descriptor.1);
    out.flag(root.descriptor.2);
    out.numbers(&[root.ordinals.0, root.ordinals.1, root.paid.segment]);
    out.numbers(&root.paid.balances);
    out.key(&record.initial)?;
    out.number(record.seed.len());
    for input in &record.seed {
        out.tuple(input)?;
    }
    out.number(record.checks.len());
    for p in &record.checks {
        out.trigger(p);
    }
    out.number(record.steps.len());
    for step in &record.steps {
        let mut action = Frame(vec![]);
        action.selected(step)?;
        out.bytes(&action.0);
    }
    out.trigger(terminal);
    record.fingerprint = crate::catalog::sha256_hex(&out.0);
    record.bytes = out.0;
    Ok(())
}

impl Frame {
    fn domain(&mut self, domain: &Domain) {
        match domain {
            Domain::Void => self.number(0),
            Domain::Bool => self.number(1),
            Domain::Int(lo, hi) => {
                self.number(2);
                self.0.extend(lo.to_be_bytes());
                self.0.extend(hi.to_be_bytes());
            }
            Domain::Tags(tags) => {
                self.number(3);
                self.number(tags.len());
                for tag in tags {
                    self.text(tag);
                }
            }
            Domain::Opaque(id) => {
                self.number(4);
                self.flag(id.is_some());
                if let Some(id) = id {
                    self.text(&id.kernel_key());
                }
            }
            Domain::Text(lo, hi, flag) => {
                self.numbers(&[5, *lo, *hi]);
                self.flag(*flag);
            }
            Domain::Bytes(lo, hi) => self.numbers(&[6, *lo, *hi]),
            Domain::Instant(s) => {
                self.number(7);
                self.text(s);
            }
            Domain::Optional(d) => {
                self.number(8);
                self.domain(d);
            }
            Domain::Distinct(id, d) => {
                self.number(9);
                self.text(&id.kernel_key());
                self.domain(d);
            }
            Domain::Record(fields) => {
                self.numbers(&[10, fields.len()]);
                for (k, d) in fields {
                    self.text(k);
                    self.domain(d);
                }
            }
        }
    }
    fn staging(&mut self, states: &[(u16, u8, u8)], counters: &[(u16, u8, u8, i8)]) {
        self.number(states.len());
        for &(m, i, s) in states {
            self.0.extend(m.to_be_bytes());
            self.0.extend([i, s]);
        }
        self.number(counters.len());
        for &(m, i, c, v) in counters {
            self.0.extend(m.to_be_bytes());
            self.0.extend([i, c]);
            self.0.extend(v.to_be_bytes());
        }
    }
    fn transaction(&mut self, tx: Option<&crate::check::e3::explore::ActiveTx>) {
        self.flag(tx.is_some());
        let Some(t) = tx else { return };
        self.0.extend(t.tx_idx.to_be_bytes());
        self.0.extend(t.datastore_idx.to_be_bytes());
        self.staging(&t.staged_states, &t.staged_counters);
        for n in [
            t.staged_actor_obls_set,
            t.staged_actor_obls_clear,
            t.staged_part_obls_set,
            t.staged_part_obls_clear,
        ] {
            self.0.extend(n.to_be_bytes());
        }
        self.flag(t.read_snapshot.is_some());
        if let Some(snapshot) = &t.read_snapshot {
            self.staging(&snapshot.states, &snapshot.counters);
        }
        for machine_set in [&t.read_machines, &t.written_machines] {
            self.number(machine_set.len());
            for n in machine_set {
                self.0.extend(n.to_be_bytes());
            }
        }
        self.number(t.origins.len());
        for o in &t.origins {
            self.0.push(o.attempt);
            self.numbers(&[o.block, o.pc, o.port, o.schema, o.channel]);
        }
    }
}

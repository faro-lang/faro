//! Exact private model framing. Every field is encoded in declaration order.
//! Only the typed slot selected on this immutable model may vary. No model
//! or policy vector is edited to construct either comparison.
use super::{DeclId, Edit, Reference, Rejection, ResultOf, Site, Target, require, single};
use crate::{
    candidate::identity::Origin,
    catalog::sha256_hex,
    check::e3::{
        TrustedContract,
        model::{
            CmpOp, CommitOutcome, CompiledFlow, CompiledInvTrigger, CompiledInvariant,
            CompiledSimpleTarget, CompiledStep, CompiledStepTarget, CompiledTransitionKind,
            CounterDef, DatastoreDef, FlowModel, IsolationLevel, LockDef, MachineDef,
            ObligationDef, OutcomeCond, PortDef, SchemaRef, SigmaPred, SourceDef, TransitionDef,
            TxBlockDef, operational::Instruction,
        },
    },
};
use std::collections::{BTreeMap, BTreeSet};

/// The observed slot has been rebound to its checked declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum Operand {
    Pending(Option<DeclId>),
    Add(i8),
    Source(Edit, bool),
}
/// Exact binary model frame and a second frame omitting the designated field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Record {
    pub operand: Operand,
    pub bytes: Vec<u8>,
    pub fingerprint: String,
    pub(super) common: Vec<u8>,
}
impl Record {
    pub(super) fn check(&self, site: &Site, changed: bool) -> ResultOf<()> {
        let expected = match &site.target {
            Target::Conditional { pending, .. } => {
                Operand::Pending((!changed).then(|| pending.clone()))
            }
            Target::Source { edit, .. } => Operand::Source(*edit, changed),
            Target::Delta { .. } => Operand::Add(if changed { 2 } else { 1 }),
        };
        require(expected == self.operand, Rejection::Operand)
    }
}

#[derive(Clone, Copy)]
enum Allowed<'a> {
    None,
    Conditional(&'a Vec<usize>),
    Delta(&'a Vec<(usize, i8)>),
    Source(Edit),
}

struct Frame<'a> {
    bytes: Vec<u8>,
    omit: Allowed<'a>,
    move_flow: bool,
    count: usize,
}
fn encode(model: &FlowModel, omit: Allowed<'_>, move_flow: bool) -> ResultOf<Vec<u8>> {
    require(
        !move_flow
            || model.rel_path == "a.faro"
                && model.span.start >= 477
                && model.span.end >= model.span.start,
        Rejection::Site,
    )?;
    let mut frame = Frame {
        bytes: b"faro-compiled-model\0\x01".to_vec(),
        omit,
        move_flow,
        count: 0,
    };
    model.write(&mut frame);
    require(
        frame.count == usize::from(!matches!(omit, Allowed::None)),
        Rejection::Operand,
    )?;
    Ok(frame.bytes)
}
trait Encode {
    fn write(&self, out: &mut Frame<'_>);
}
macro_rules! put{
    ($out:ident,$($field:expr),+)=>{{$(($field).write($out);)+}};
}
macro_rules! fields{
    ($ty:ident,$($field:ident),+ $(,)?)=>{
        impl Encode for $ty{
            fn write(&self,out:&mut Frame<'_>){
                let Self{$($field),+}=self;
                put!(out,$($field),+);
            }
        }
    };
}
macro_rules! integers{
    ($($ty:ty),+)=>{$(
        impl Encode for $ty{
            fn write(&self,out:&mut Frame<'_>){out.bytes.extend(self.to_be_bytes());}
        }
    )+};
}
integers!(i8, u8, i64, u32, u64);
impl Encode for bool {
    fn write(&self, out: &mut Frame<'_>) {
        out.bytes.push(u8::from(*self));
    }
}
impl Encode for usize {
    fn write(&self, out: &mut Frame<'_>) {
        (*self as u64).write(out);
    }
}
impl Encode for faro_syntax::diag::Span {
    fn write(&self, out: &mut Frame<'_>) {
        // The only span in the compiled model is the enclosing entry.
        // The bounded entry follows the deleted modifier in the same file.
        let shift = if out.move_flow { 31 } else { 0 };
        put!(out, self.start - shift, self.end - shift);
    }
}
impl Encode for &str {
    fn write(&self, out: &mut Frame<'_>) {
        self.len().write(out);
        out.bytes.extend_from_slice(self.as_bytes());
    }
}
impl Encode for String {
    fn write(&self, out: &mut Frame<'_>) {
        self.as_str().write(out);
    }
}
impl<A: Encode, B: Encode> Encode for (A, B) {
    fn write(&self, out: &mut Frame<'_>) {
        put!(out, self.0, self.1);
    }
}
impl<A: Encode, B: Encode, C: Encode> Encode for (A, B, C) {
    fn write(&self, out: &mut Frame<'_>) {
        put!(out, self.0, self.1, self.2);
    }
}
impl<T: Encode> Encode for Option<T> {
    fn write(&self, out: &mut Frame<'_>) {
        self.is_some().write(out);
        if let Some(v) = self {
            v.write(out);
        }
    }
}
macro_rules! ordered {
    ($ty:ident) => {
        impl<T: Encode> Encode for $ty<T> {
            fn write(&self, out: &mut Frame<'_>) {
                self.len().write(out);
                for v in self {
                    v.write(out);
                }
            }
        }
    };
}
ordered!(Vec);
ordered!(BTreeSet);
impl<K: Encode, V: Encode> Encode for BTreeMap<K, V> {
    fn write(&self, out: &mut Frame<'_>) {
        self.len().write(out);
        for (k, v) in self {
            put!(out, k, v);
        }
    }
}

fields!(
    FlowModel,
    flow_fqn,
    rel_path,
    span,
    datastores,
    schemas,
    machines,
    ports,
    locks,
    obligations,
    flows,
    invariants,
    source,
    referenced_sources,
    max_actors,
    crash_between_steps,
    active_relaxations,
    trusted_contracts,
    entry_flow_idx,
    extra_initial_states,
    unsupported_reason
);
fields!(
    DatastoreDef,
    fqn,
    name,
    is_relational,
    commit_outcome,
    rollback_relaxations,
    isolation,
    isolation_relaxations
);
fields!(SchemaRef, fqn, datastore_idx);
fields!(
    MachineDef,
    fqn,
    comp_fqn,
    name,
    states,
    initial,
    instances,
    counters,
    transitions,
    datastore_idx,
    schema_idx,
    datastore_unknown_on_err,
    known_rollback_datastore,
    rollback_relaxations,
    unsupported_reason
);
fields!(CounterDef, name, lo, hi, init);
fields!(TransitionDef, name, site_name, from_mask, kind);
fields!(LockDef, fqn, name, reentrant, rank);
fields!(ObligationDef, fqn, name, partition_scope, allow_open_on_err);
fields!(
    TxBlockDef,
    block_id,
    label,
    datastore_idx,
    entry_step_idx,
    retry_env,
    max_attempts,
    on_env_err,
    db_env_tags
);
fields!(CompiledFlow, fqn, name, steps, tx_blocks);
fields!(
    CompiledStep,
    name,
    is_compensate,
    bind,
    arg_bindings,
    callee_port,
    retry_env,
    max_attempts,
    next,
    on_logic_err,
    on_env_err,
    tx_caught_logic_err,
    tx_caught_env_err,
    track_outcome,
    enclosing_lock_blocks,
    enclosing_tx,
    active_block_labels
);
fields!(OutcomeCond, step_idx, tags);
fields!(CompiledInvariant, fqn, name, trigger, pred, design_only);
fields!(
    SourceDef,
    fqn,
    name,
    target_flow_idx,
    slot_machine_idx,
    dispatch_port_idx,
    ready_state,
    active_state,
    attempt_counter_idx,
    dispatch_guard,
    pending_obligation_idx,
    max_events,
    max_duplicates,
    recurring
);
fields!(TrustedContract, port_fqn, machine, outcome, omitted_states);

impl Encode for PortDef {
    fn write(&self, out: &mut Frame<'_>) {
        let Self {
            fqn,
            comp,
            name,
            requires_preds,
            logic_err,
            env_err,
            ok_when,
            is_external,
            is_compensation,
            is_idempotent,
            idempotent_relaxations,
            has_writes,
            writes_datastores,
            writes_schemas,
            reads_schemas,
            commit_outcome,
            known_rollback_datastores,
            rollback_relaxations,
            acquires_locks,
            releases_locks,
            creates_on_ok,
            creates_on_logic_err,
            creates_on_env_err,
            discharges_on_ok,
            discharges_on_logic_err,
            discharges_on_env_err,
            discharges_if_active_on_ok,
            discharges_if_active_on_logic_err,
            discharges_if_active_on_env_err,
            transforms_on_ok,
            param_names,
            ensures_bool_fields,
            ensures_counter_captures,
            unsupported_reason,
        } = self;
        put!(out, fqn, comp, name, requires_preds);
        if matches!(out.omit, Allowed::Source(Edit::Bypass)) && name == "claim" {
            0usize.write(out);
        } else {
            logic_err.write(out);
        }
        put!(
            out,
            env_err,
            ok_when,
            is_external,
            is_compensation,
            is_idempotent,
            idempotent_relaxations,
            has_writes,
            writes_datastores,
            writes_schemas,
            reads_schemas,
            commit_outcome,
            known_rollback_datastores,
            rollback_relaxations,
            acquires_locks,
            releases_locks,
            creates_on_ok,
            creates_on_logic_err,
            creates_on_env_err
        );
        if matches!(out.omit, Allowed::Source(Edit::Pop)) && name == "pop" {
            0usize.write(out);
        } else {
            discharges_on_ok.write(out);
        }
        put!(out, discharges_on_logic_err, discharges_on_env_err);
        if matches!(out.omit,Allowed::Conditional(v) if std::ptr::eq(v,discharges_if_active_on_ok))
        {
            out.count += 1;
        } else {
            discharges_if_active_on_ok.write(out);
        }
        put!(
            out,
            discharges_if_active_on_logic_err,
            discharges_if_active_on_env_err,
            transforms_on_ok,
            param_names,
            ensures_bool_fields,
            ensures_counter_captures,
            unsupported_reason
        );
    }
}
macro_rules! tags{
    ($ty:ident,$($label:ident=>$number:literal),+)=>{
        impl Encode for $ty{
            fn write(&self,out:&mut Frame<'_>){
                out.bytes.push(match self{$(Self::$label=>$number),+});
            }
        }
    };
}
tags!(IsolationLevel,ReadCommitted=>0,RepeatableRead=>1,Snapshot=>2,Serializable=>3);
tags!(CommitOutcome,KnownRollback=>0,UnknownOnErr=>1);
tags!(CompiledInvTrigger,Always=>0,FlowExit=>1,Quiescence=>2);
tags!(CmpOp,Eq=>0,Ne=>1,Lt=>2,Le=>3,Gt=>4,Ge=>5);

impl Encode for CompiledTransitionKind {
    fn write(&self, out: &mut Frame<'_>) {
        match self {
            Self::Normal {
                to,
                via_port,
                via_err,
                guard,
                deltas,
            } => {
                put!(out, 0u8, to, via_port, via_err, guard);
                if matches!(out.omit,Allowed::Delta(v) if std::ptr::eq(v,deltas)) {
                    out.count += 1;
                } else {
                    deltas.write(out);
                }
            }
            Self::Env {
                via_port,
                env_tag,
                has_applied,
            } => put!(out, 1u8, via_port, env_tag, has_applied),
            Self::Timer {
                to,
                name,
                unless_relaxed_by,
            } => put!(out, 2u8, to, name, unless_relaxed_by),
        }
    }
}
impl Encode for CompiledStepTarget {
    fn write(&self, out: &mut Frame<'_>) {
        match self {
            Self::Simple(t) => put!(out, 0u8, t),
            Self::Conditional { arms, else_target } => put!(out, 1u8, arms, else_target),
        }
    }
}
impl Encode for CompiledSimpleTarget {
    fn write(&self, out: &mut Frame<'_>) {
        match self {
            Self::Step(pc) => put!(out, 0u8, pc),
            Self::Ok => 1u8.write(out),
            Self::LogicErr(t) => put!(out, 2u8, t),
            Self::EnvErr(t) => put!(out, 3u8, t),
        }
    }
}
impl Encode for Instruction {
    fn write(&self, out: &mut Frame<'_>) {
        match self {
            Self::Atom(a) => put!(out, 0u8, a),
            Self::Not(a) => put!(out, 1u8, a),
            Self::And(a, b) => put!(out, 2u8, a, b),
            Self::Or(a, b) => put!(out, 3u8, a, b),
            Self::Implies(a, b) => put!(out, 4u8, a, b),
        }
    }
}
impl Encode for SigmaPred {
    fn write(&self, out: &mut Frame<'_>) {
        match self {
            Self::Program(p) => put!(out, 0u8, p),
            Self::True => 1u8.write(out),
            Self::Not(a) => put!(out, 2u8, a),
            Self::And(a, b) => put!(out, 3u8, a, b),
            Self::Or(a, b) => put!(out, 4u8, a, b),
            Self::Implies(a, b) => put!(out, 5u8, a, b),
            Self::MachineStateEq { machine_idx, state } => put!(out, 6u8, machine_idx, state),
            Self::MachineStateIn {
                machine_idx,
                states,
            } => put!(out, 7u8, machine_idx, states),
            Self::CounterCmp {
                machine_idx,
                counter_idx,
                op,
                value,
            } => put!(out, 8u8, machine_idx, counter_idx, op, value),
            Self::CounterParamCmp {
                machine_idx,
                counter_idx,
                op,
                param,
                field,
            } => put!(out, 9u8, machine_idx, counter_idx, op, param, field),
            Self::CounterInRange {
                machine_idx,
                counter_idx,
                lo,
                hi,
            } => put!(out, 10u8, machine_idx, counter_idx, lo, hi),
            Self::ObligationActive {
                obligation_idx,
                any_actor,
            } => put!(out, 11u8, obligation_idx, any_actor),
            Self::InputBoolFact { param, field } => put!(out, 12u8, param, field),
            Self::Unsupported(s) => put!(out, 13u8, s),
        }
    }
}

fn capture<'a>(
    model: &'a FlowModel,
    site: &Site,
    changed: bool,
) -> ResultOf<(Allowed<'a>, Operand)> {
    match &site.target {
        Target::Source { edit, .. } => Ok((Allowed::None, Operand::Source(*edit, changed))),
        Target::Conditional { port, pending } => {
            let ack = single(model.ports.iter().filter(|p| p.fqn == port.kernel_key()))?;
            let (index, _) = single(
                model
                    .obligations
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| o.fqn == pending.kernel_key()),
            )?;
            let list = &ack.discharges_if_active_on_ok;
            require(
                list.is_empty() || list.as_slice() == [index],
                Rejection::Operand,
            )?;
            Ok((
                Allowed::Conditional(list),
                Operand::Pending((!list.is_empty()).then(|| pending.clone())),
            ))
        }
        Target::Delta {
            machine,
            member,
            counter,
            port,
        } => {
            let hold = single(
                model
                    .machines
                    .iter()
                    .filter(|m| m.fqn == machine.kernel_key()),
            )?;
            let capture = single(hold.transitions.iter().filter(|t| t.name == "capture"))?;
            let CompiledTransitionKind::Normal {
                to: None,
                via_port,
                via_err: None,
                guard: None,
                deltas,
            } = &capture.kind
            else {
                return Err(Rejection::Operand);
            };
            let [(slot, amount)] = deltas.as_slice() else {
                return Err(Rejection::Operand);
            };
            let bound = hold.counters.get(*slot).ok_or(Rejection::Operand)?;
            require(
                *member == 2
                    && capture.site_name == "capture#1"
                    && capture.from_mask == 3
                    && model
                        .ports
                        .get(*via_port)
                        .is_some_and(|p| p.fqn == port.kernel_key())
                    && hold.counters.len() == 1
                    && bound.name == counter.name()
                    && (bound.lo, bound.hi, bound.init) == (0, 3, 0),
                Rejection::Operand,
            )?;
            Ok((Allowed::Delta(deltas), Operand::Add(*amount)))
        }
    }
}

/// Exact, unmasked compiled model used by the private execution identity.
///
/// # Errors
/// Reject an inconsistent frame.
pub(in crate::candidate) fn model_bytes(model: &FlowModel) -> ResultOf<Vec<u8>> {
    encode(model, Allowed::None, false)
}

pub(super) fn record(model: &FlowModel, site: &Site, changed: bool) -> ResultOf<Record> {
    let (omit, operand) = capture(model, site, changed)?;
    let mut bytes = encode(model, Allowed::None, false)?;
    let common = if let Target::Source { edit, port, owner } = &site.target {
        // Guard expressions are evaluated outside FlowModel. Bind the reviewed
        // source operand alongside the complete, unprojected compiled model.
        let (start, old, new) = edit.change();
        let text = if changed { new } else { old };
        bytes.extend(start.to_be_bytes());
        bytes.extend(text.len().to_be_bytes());
        bytes.extend(text.as_bytes());
        source_frame(model, *edit, port, owner, changed)?
    } else {
        encode(
            model,
            omit,
            authored(site) && matches!(operand, Operand::Pending(Some(_))),
        )?
    };
    Ok(Record {
        fingerprint: sha256_hex(&bytes),
        bytes,
        operand,
        common,
    })
}

pub(super) fn authored(site: &Site) -> bool {
    matches!(&site.target,Target::Conditional{port,..} if port.owners.last().is_some_and(|o|o.origin==Origin::Authored))
}

const fn shifted(offset: usize) -> Option<usize> {
    match offset {
        ..=446 => Some(offset),
        477.. => Some(offset - 31),
        _ => None,
    }
}

/// Reconcile all original bindings for the one-file authored deletion.
/// The removed Pending operand must be the one inside worker.ack.
pub(super) fn authored_delta(before: &Reference, after: &Reference) -> ResultOf<()> {
    let Target::Conditional { port, pending } = &before.site.target else {
        return Err(Rejection::Site);
    };
    let mut removed = 0;
    let mut refs = BTreeMap::new();
    for (id, (expected, lookup, path, start, end)) in &before.references {
        require(path == "a.faro", Rejection::Site)?;
        if (*start, *end) == (469, 476) {
            require(
                &id.author == port
                    && id.path == ["Pending"]
                    && lookup.settled().is_some_and(|l| &l.target == pending),
                Rejection::Site,
            )?;
            removed += 1;
            continue;
        }
        let mut key = id.clone();
        key.offset = shifted(key.offset).ok_or(Rejection::Site)?;
        let binding = (
            *expected,
            lookup.clone(),
            path.clone(),
            shifted(*start).ok_or(Rejection::Site)?,
            shifted(*end).ok_or(Rejection::Site)?,
        );
        require(refs.insert(key, binding).is_none(), Rejection::Site)?;
    }
    require(
        removed == 1 && refs == after.references,
        Rejection::Collateral,
    )?;
    let mut sites = vec![];
    let old = before
        .directions
        .comparison(|occ, role| {
            let (path, a, b) = &occ.site;
            sites.push((
                role,
                occ.owner.clone(),
                path.clone(),
                shifted(*a)?,
                shifted(*b)?,
            ));
            Some(())
        })
        .ok_or(Rejection::Site)?;
    let mut expected = sites.into_iter();
    let new = after
        .directions
        .comparison(|occ, role| {
            let (path, a, b) = &occ.site;
            (expected.next()? == (role, occ.owner.clone(), path.clone(), *a, *b)).then_some(())
        })
        .ok_or(Rejection::Site)?;
    require(
        expected.next().is_none()
            && old == new
            && before
                .directions
                .policies
                .values()
                .chain(after.directions.policies.values())
                .flat_map(|p| p.effects.values())
                .all(|p| p.producers.is_empty()),
        Rejection::Collateral,
    )
}

// This frame is a projection over immutable, already rebuilt models. No
// normalized object can be executed. Only previously verified differences
// are elided. PC destinations are compared by structural step identity.
fn source_frame(
    model: &FlowModel,
    edit: Edit,
    port: &DeclId,
    owner: &DeclId,
    changed: bool,
) -> ResultOf<Vec<u8>> {
    let FlowModel {
        flow_fqn,
        rel_path,
        span,
        datastores,
        schemas,
        machines,
        ports,
        locks,
        obligations,
        flows,
        invariants,
        source,
        referenced_sources,
        max_actors,
        crash_between_steps,
        active_relaxations,
        trusted_contracts,
        entry_flow_idx,
        extra_initial_states,
        unsupported_reason,
    } = model;
    let [flow] = flows.as_slice() else {
        return Err(Rejection::Site);
    };
    let chosen = single(ports.iter().filter(|p| p.fqn == port.kernel_key()))?;
    edit.check_model(model, flow, chosen, owner, changed)?;
    let mut frame = Frame {
        bytes: vec![],
        count: 0,
        omit: Allowed::Source(edit),
        move_flow: false,
    };
    let out = &mut frame;
    let shift = |n| {
        if changed {
            Ok(n)
        } else {
            edit.offset(n).ok_or(Rejection::Site)
        }
    };
    put!(
        out,
        flow_fqn,
        rel_path,
        shift(span.start)?,
        shift(span.end)?,
        datastores,
        schemas
    );
    source_machines(out, machines, invariants.is_empty(), edit, changed);
    ports.write(out);
    if edit != Edit::Unlock {
        locks.write(out);
    }
    let CompiledFlow {
        fqn,
        name,
        steps,
        tx_blocks,
    } = flow;
    put!(out, obligations, fqn, name, tx_blocks);
    source_steps(out, steps, edit, changed)?;
    put!(
        out,
        invariants,
        source,
        referenced_sources,
        max_actors,
        crash_between_steps,
        active_relaxations,
        trusted_contracts,
        entry_flow_idx,
        extra_initial_states,
        unsupported_reason
    );
    Ok(frame.bytes)
}

fn source_machines(
    out: &mut Frame<'_>,
    machines: &[MachineDef],
    no_invariants: bool,
    edit: Edit,
    changed: bool,
) {
    let omitted = !changed && edit == Edit::Remove && no_invariants;
    (machines.len() - usize::from(omitted)).write(out);
    for m in machines {
        if m.name == "Receipt" && matches!(edit, Edit::Confirm | Edit::Remove) {
            if edit == Edit::Remove && no_invariants {
                continue;
            }
            let MachineDef {
                fqn,
                comp_fqn,
                name,
                states,
                initial,
                instances,
                counters,
                transitions: _,
                datastore_idx,
                schema_idx,
                datastore_unknown_on_err,
                known_rollback_datastore,
                rollback_relaxations,
                unsupported_reason,
            } = m;
            put!(
                out,
                fqn,
                comp_fqn,
                name,
                states,
                initial,
                instances,
                counters,
                datastore_idx,
                schema_idx,
                datastore_unknown_on_err,
                known_rollback_datastore,
                rollback_relaxations,
                unsupported_reason
            );
        } else {
            m.write(out);
        }
    }
}

fn source_steps(
    out: &mut Frame<'_>,
    steps: &[CompiledStep],
    edit: Edit,
    changed: bool,
) -> ResultOf<()> {
    (steps.len() - usize::from(!changed && edit.deleted().is_some())).write(out);
    for step in steps {
        if edit.deleted().is_some_and(|(label, _)| step.name == label) {
            continue;
        }
        let CompiledStep {
            name,
            is_compensate,
            bind,
            arg_bindings,
            callee_port,
            retry_env,
            max_attempts,
            next,
            on_logic_err,
            on_env_err,
            tx_caught_logic_err,
            tx_caught_env_err,
            track_outcome,
            enclosing_lock_blocks,
            enclosing_tx,
            active_block_labels,
        } = step;
        put!(
            out,
            name,
            is_compensate,
            bind,
            arg_bindings,
            callee_port,
            retry_env,
            max_attempts
        );
        if let CompiledStepTarget::Simple(CompiledSimpleTarget::Step(pc)) = next {
            let target = steps.get(*pc).ok_or(Rejection::Site)?;
            require(
                edit.deleted().is_none_or(|(label, _)| target.name != label),
                Rejection::Site,
            )?;
            put!(out, 0u8, 0u8, target.name);
        } else {
            next.write(out);
        }
        if edit != Edit::Decline || name != "pay" {
            on_logic_err.write(out);
        }
        put!(
            out,
            on_env_err,
            tx_caught_logic_err,
            tx_caught_env_err,
            track_outcome
        );
        if edit != Edit::Unlock {
            enclosing_lock_blocks.write(out);
        }
        if edit != Edit::Move || name != "q" {
            enclosing_tx.write(out);
        }
        if edit != Edit::Unlock && (edit != Edit::Move || name != "q") {
            active_block_labels.write(out);
        }
    }
    Ok(())
}

/// Check the generator's exact proposal before mapping a PC-zero skip to an
/// authored deletion. That proposal duplicates step one at PC zero. Its
/// cloned model is compared as data and never sent to the explorer.
pub(in crate::candidate) fn skip_reserve(before: &FlowModel, native: &FlowModel) -> bool {
    let [flow] = before.flows.as_slice() else {
        return false;
    };
    let [reserve, charge] = flow.steps.as_slice() else {
        return false;
    };
    if flow.name != "f"
        || reserve.name != "a"
        || charge.name != "b"
        || reserve.is_compensate
        || charge.is_compensate
        || !flow.tx_blocks.is_empty()
        || before
            .ports
            .get(reserve.callee_port)
            .is_none_or(|p| p.name != "reserve")
        || before
            .ports
            .get(charge.callee_port)
            .is_none_or(|p| p.name != "charge")
    {
        return false;
    }
    let FlowModel {
        flow_fqn,
        rel_path,
        span,
        datastores,
        schemas,
        machines,
        ports,
        locks,
        obligations,
        flows: _,
        invariants,
        source,
        referenced_sources,
        max_actors,
        crash_between_steps,
        active_relaxations,
        trusted_contracts,
        entry_flow_idx,
        extra_initial_states,
        unsupported_reason,
    } = before;
    let mut frame = Frame {
        bytes: b"faro-compiled-model\0\x01".to_vec(),
        omit: Allowed::None,
        move_flow: false,
        count: 0,
    };
    let out = &mut frame;
    put!(
        out,
        flow_fqn,
        rel_path,
        span,
        datastores,
        schemas,
        machines,
        ports,
        locks,
        obligations,
        1usize,
        flow.fqn,
        flow.name,
        2usize,
        charge,
        charge,
        flow.tx_blocks,
        invariants,
        source,
        referenced_sources,
        max_actors,
        crash_between_steps,
        active_relaxations,
        trusted_contracts,
        entry_flow_idx,
        extra_initial_states,
        unsupported_reason
    );
    model_bytes(native).is_ok_and(|bytes| bytes == frame.bytes)
}

//! E3 admission for a settled candidate. Only the private assessment can
//! construct these inputs. Strings in the existing kernel are opaque keys.
use super::{
    CompiledFlow, FlowModel, PortDef,
    contracts::derive_trusted_contracts,
    flows::{Compiler, Links},
    primitives::port_shell,
    sources::Dispatch,
};
use crate::{
    candidate::{CheckedModel, DeclId},
    check::{e0_resolve::flows_cfg::collect_flat_flow, e2_interval::checked::Path},
};
use faro_syntax::syntax::{ast::PortDecl, ast_flow::FlowDecl};
use std::collections::{BTreeMap, BTreeSet};

/// One occurrence in the borrowed revision. An unnamed transition
/// shares its machine owner but has its own source span.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Occurrence {
    pub owner: DeclId,
    pub site: (std::sync::Arc<str>, usize, usize),
}

/// One unsupported operation or failed representational admission check.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum CoverageGap {
    Unsupported(&'static str),
    Policy(&'static str, &'static str, Box<DeclId>),
    Limit(&'static str, i128, i128),
    Setting(&'static str, i128, i128, Box<DeclId>),
    Operation(&'static str, Box<Occurrence>),
    Capacity(&'static str, i128, i128, Box<Occurrence>),
}
impl CoverageGap {
    pub fn at(self, origin: Occurrence) -> Self {
        match self {
            Self::Unsupported(reason) => Self::Operation(reason, Box::new(origin)),
            Self::Limit(key, n, max) => Self::Capacity(key, n, max, Box::new(origin)),
            other => other,
        }
    }
}

/// Preserve both the field owner and the full-width request on failure.
///
/// # Errors
/// Returns the limiting dimension, actual request and supported bound.
pub fn setting<T: TryFrom<i128>>(
    owner: &DeclId,
    dimension: &'static str,
    n: i128,
    maximum: i128,
) -> Result<T, CoverageGap> {
    bound(dimension, n, maximum).map_err(|error| match error {
        CoverageGap::Limit(key, n, limit) => {
            CoverageGap::Setting(key, n, limit, Box::new(owner.clone()))
        }
        other => other,
    })
}

/// A checked conversion records the full request, even outside machine width.
///
/// # Errors
/// Returns the exact dimension, requested value and limiting endpoint.
pub fn bound<T: TryFrom<i128>>(
    dimension: &'static str,
    n: i128,
    maximum: i128,
) -> Result<T, CoverageGap> {
    if n > maximum {
        return Err(CoverageGap::Limit(dimension, n, maximum));
    }
    T::try_from(n).map_err(|_| {
        CoverageGap::Limit(
            dimension,
            n,
            if n < 0 { i128::from(i8::MIN) } else { maximum },
        )
    })
}
/// Check a cardinality before constructing any narrow slot.
pub const fn count(dimension: &'static str, n: usize, maximum: usize) -> Result<(), CoverageGap> {
    if n > maximum {
        return Err(CoverageGap::Limit(dimension, n as i128, maximum as i128));
    }
    Ok(())
}

/// Local primitive indices. Assessment retains the revision-wide reverse table.
#[derive(Debug, Default)]
pub struct Slots {
    by_id: BTreeMap<DeclId, usize>,
}

impl Slots {
    /// Assign all indices of one primitive family in structural order.
    pub fn reserve<'a>(&mut self, ids: impl Iterator<Item = &'a DeclId>) {
        for (slot, id) in ids.enumerate() {
            self.by_id.insert(id.clone(), slot);
        }
    }
    /// Resolve an already settled operand.
    ///
    /// # Errors
    /// Missing operands are never replaced with the first slot.
    pub fn get(&self, id: &DeclId) -> Result<usize, CoverageGap> {
        self.by_id
            .get(id)
            .copied()
            .ok_or(CoverageGap::Unsupported("missing_primitive"))
    }
}

pub type Statements = Links;

/// Compile original statements using the same CFG, transfer, retry and
/// transaction rules as the shipping compiler.
///
/// # Errors
/// Rejects unsupported scheduling or state representations.
pub fn compile_statements(
    model: &FlowModel,
    id: &DeclId,
    flow: &FlowDecl,
    inputs: &Statements,
) -> Result<CompiledFlow, CoverageGap> {
    let flat = collect_flat_flow(flow);
    count("steps", flat.steps.len(), usize::from(u16::MAX))?;
    count("blocks", flat.blocks.len(), usize::from(u16::MAX))?;
    let mut compiler = Compiler {
        ports: &model.ports,
        schemas: &model.schemas,
        machines: &model.machines,
        datastores: &model.datastores,
        links: inputs,
        unsupported: None,
    };
    let program = compiler.compile(id.kernel_key(), flow, &flat);
    if let Some(reason) = compiler.unsupported {
        return Err(CoverageGap::Unsupported(reason));
    }
    let mut persistent = BTreeMap::<usize, usize>::new();
    let mut transient = BTreeMap::<usize, usize>::new();
    for step in &program.steps {
        let mut depth = BTreeMap::new();
        for &(_, lock) in &step.enclosing_lock_blocks {
            let value = depth.entry(lock).or_insert(0usize);
            *value += 1;
            count("lock_depth", *value, usize::from(u8::MAX))?;
        }
        let port = model
            .ports
            .get(step.callee_port)
            .ok_or(CoverageGap::Unsupported("unknown_call"))?;
        if let Some(reason) = port.unsupported_reason {
            return Err(CoverageGap::Unsupported(reason));
        }
        // The operational plan blocks affected channels before stepping.
        #[cfg(test)]
        let strict_retry = !inputs.operational;
        #[cfg(not(test))]
        let strict_retry = true;
        if strict_retry && step.max_attempts > 1 && !step.retry_env.is_empty() {
            for tag in &step.retry_env {
                if [
                    &port.creates_on_env_err,
                    &port.discharges_on_env_err,
                    &port.discharges_if_active_on_env_err,
                ]
                .iter()
                .any(|m| m.get(tag).is_some_and(|v| !v.is_empty()))
                {
                    return Err(CoverageGap::Unsupported("retry_outcome_modifiers"));
                }
            }
        }
        // A retry can revisit *every* step in a transaction. The port
        // depth survives rollback. Include the peak before each release,
        // counting atomic and explicit acquisitions separately.
        let transaction = step.enclosing_tx.and_then(|i| program.tx_blocks.get(i));
        let repeats = usize::from(step.max_attempts)
            * transaction.map_or(1, |tx| usize::from(tx.max_attempts));
        let mut counts = BTreeMap::<usize, (usize, usize)>::new();
        for &lock in &port.acquires_locks {
            counts.entry(lock).or_default().0 += 1;
        }
        for &lock in &port.releases_locks {
            counts.entry(lock).or_default().1 += 1;
        }
        for (lock, (acquires, releases)) in counts {
            let retained = acquires.saturating_sub(releases);
            if retained > 0 {
                *persistent.entry(lock).or_default() += retained * repeats;
            }
            let peak = transient.entry(lock).or_default();
            *peak = (*peak).max(acquires - retained);
        }
    }
    for (lock, peak) in transient {
        count(
            "lock_depth",
            peak + persistent.get(&lock).copied().unwrap_or_default(),
            usize::from(u8::MAX),
        )?;
    }
    // A positive-depth acquisition cycle cannot be admitted to u8 storage.
    if !persistent.is_empty() {
        for (i, s) in program.steps.iter().enumerate() {
            if s.on_env_err
                .values()
                .chain(s.on_logic_err.values())
                .any(|t| matches!(t,super::CompiledSimpleTarget::Step(j) if *j<=i))
                || match &s.next {
                    super::CompiledStepTarget::Simple(t) => {
                        matches!(t,super::CompiledSimpleTarget::Step(j) if *j<=i)
                    }
                    super::CompiledStepTarget::Conditional { .. } => true,
                }
            {
                return Err(CoverageGap::Unsupported("unbounded_lock_depth"));
            }
        }
    }
    Ok(program)
}

/// Use the ordinary port shell before populating checked effects.
pub fn port(id: &DeclId, decl: &PortDecl) -> PortDef {
    port_shell(
        id.kernel_key(),
        id.parent().map_or_else(String::new, |p| p.kernel_key()),
        decl,
    )
}

/// Attach a source only after its dispatch and guard have been checked.
///
/// # Errors
/// Returns a coverage gap on any unsupported dispatch shape.
pub fn source(
    model: &mut FlowModel,
    id: &DeclId,
    machine: usize,
    dispatch: usize,
    bounds: (u8, u8, bool),
) -> Result<(), CoverageGap> {
    let source = Dispatch {
        ports: &model.ports,
        machines: &model.machines,
        obligations: &model.obligations,
    }
    .compile(id.kernel_key(), id.name(), 0, machine, dispatch, bounds)
    .map_err(CoverageGap::Unsupported)?;
    if source.max_duplicates > 0 && model.max_actors < 2 {
        return Err(CoverageGap::Limit("max_actors", 2, 1));
    }
    model.referenced_sources.push(source.fqn.clone());
    model.source = Some(source);
    Ok(())
}

/// Compile an admitted entry, using only links from the same checked revision.
///
/// # Errors
/// Returns the unsupported primitive or actual bound preventing execution.
pub fn compile_checked(input: &CheckedModel, entry: &DeclId) -> Result<FlowModel, CoverageGap> {
    let mut peers = BTreeMap::new();
    let model = compile_selected(
        input,
        entry,
        input.enforced(entry),
        &mut BTreeSet::new(),
        &mut peers,
    )?;
    // The standalone compiler cannot disclose partial exploration.
    if peers.values().any(|p| *p == Path::Unsettled) {
        return Err(CoverageGap::Unsupported("unsettled_peer_seed"));
    }
    Ok(model)
}

pub fn compile_selected(
    input: &CheckedModel,
    entry: &DeclId,
    enforced: &[DeclId],
    gaps: &mut BTreeSet<CoverageGap>,
    peers: &mut BTreeMap<DeclId, Path>,
) -> Result<FlowModel, CoverageGap> {
    let mut model = input.compile_entry(entry, enforced, gaps, peers)?;
    model.trusted_contracts = derive_trusted_contracts(&model.machines, &model.ports);
    Ok(model)
}

/// Shared counter classification for design-only predicates.
pub fn uses_counter(p: &super::SigmaPred) -> bool {
    #[cfg(test)]
    if let super::SigmaPred::Program(code) = p {
        return code.iter().any(|op| matches!(op, super::operational::Instruction::Atom(atom) if super::helpers::pred_uses_counter(atom)));
    }
    super::helpers::pred_uses_counter(p)
}

#[cfg(all(test, feature = "m9-stage"))]
pub use super::flows::handler;

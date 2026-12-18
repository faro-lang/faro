//! Actor-local contributions, gate choices and common timer inhibitors.
use super::{
    consent::Gate,
    destination::{Context, Data, Lowered},
    effective::Effective,
    identity::{DeclId, Mark},
};
use crate::check::e0_resolve::relaxations::exclude;
use std::collections::{BTreeMap, BTreeSet};

/// Requested and fallback behaviour at one actual operation.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Decision {
    pub operation: DeclId,
    pub site: Mark,
    pub owner: DeclId,
    pub field: &'static str,
    pub request: Option<Gate>,
    pub missing: BTreeSet<DeclId>,
    pub veto: BTreeSet<DeclId>,
    pub fallback: &'static str,
    pub used: String,
    /// Permitted effects on retries, conditional on the actual history.
    pub repeats: Option<Repeats>,
}
impl Decision {
    /// True only when this specific operation can rely on the authorization.
    pub fn active(&self) -> bool {
        self.request.is_some() && self.missing.is_empty() && self.veto.is_empty()
    }
    /// Suppression applies only to the same actor retrying this operation
    /// after an established application with a proved equal complete key.
    pub fn suppresses(
        &self,
        same_retry: bool,
        applied: Option<bool>,
        same_key: Option<bool>,
    ) -> bool {
        self.field == "retry_effect"
            && self.active()
            && same_retry
            && applied == Some(true)
            && same_key == Some(true)
    }
}

/// Application evidence for the same actor retrying this operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum History {
    Unapplied,
    AppliedEqual,
    AppliedDifferent,
    AppliedUnknownKey,
    UnknownApplication,
}

/// Cases where the external effect remains possible. Local writes and channel
/// modifiers are independent of this choice.
type Repeats = BTreeSet<History>;
fn alternatives(d: &Decision) -> Repeats {
    [
        (History::Unapplied, Some(false), Some(true)),
        (History::AppliedEqual, Some(true), Some(true)),
        (History::AppliedDifferent, Some(true), Some(false)),
        (History::AppliedUnknownKey, Some(true), None),
        (History::UnknownApplication, None, Some(true)),
    ]
    .into_iter()
    .filter_map(|(case, applied, same)| (!d.suppresses(true, applied, same)).then_some(case))
    .collect()
}

/// Ordered ledgers are retained separately from effective membership.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Ledger {
    pub positives: Option<Vec<DeclId>>,
    pub negatives: Vec<DeclId>,
    pub members: BTreeSet<DeclId>,
}

impl Effective {
    fn ledger(&self, owner: &DeclId, inherit: impl FnOnce() -> BTreeSet<DeclId>) -> Ledger {
        let fields = self.get(owner);
        let positives = fields
            .values
            .get("relaxed_by")
            .map(|v| self.expand(owner, Some(v)));
        let negatives = self.expand(owner, fields.values.get("without_relaxations"));
        let members = positives
            .as_ref()
            .map_or_else(inherit, |list| list.iter().cloned().collect());
        Ledger {
            members: exclude(members, &negatives),
            positives,
            negatives,
        }
    }
}

/// One executing actor definition, independent of which actor was the entry.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Actor {
    pub flow: DeclId,
    pub target: DeclId,
    pub local: Vec<DeclId>,
    pub contribution: Ledger,
    pub ledger: Ledger,
    pub lifted: BTreeSet<DeclId>,
    pub active: BTreeSet<DeclId>,
    pub decisions: Vec<Decision>,
}
impl Actor {
    pub fn new(e: &Effective, flow: &DeclId, target: &DeclId, lifted: &BTreeSet<DeclId>) -> Self {
        let local = e.locals.get(&flow.namespace).cloned().unwrap_or_default();
        let contribution = e.ledger(target, BTreeSet::new);
        let ledger = e.ledger(flow, || {
            local.iter().chain(&contribution.members).cloned().collect()
        });
        let active = exclude(ledger.members.clone(), lifted);
        Self {
            flow: flow.clone(),
            target: target.clone(),
            local,
            contribution,
            ledger,
            lifted: lifted.clone(),
            active,
            decisions: vec![],
        }
    }

    /// Determine the gate for this occurrence, including an omitted authorization.
    pub fn choose(
        &mut self,
        ctx: &mut Context<'_>,
        e: &Effective,
        operation: &DeclId,
        site: &Mark,
        owner: &DeclId,
        key: &'static str,
    ) -> bool {
        let f = e.get(owner);
        let request = if let Some(Data::Gate(g)) = f.values.get(key) {
            Some(g.clone())
        } else {
            None
        };
        let fallback = match key {
            "isolation" => "read_committed",
            "commit_outcome" => "unknown_on_err",
            "ordering" => "unordered",
            "consistency" => "eventual",
            "crash_model" => "crash_between_steps",
            "liveness" => "unfair",
            "retry_effect" => "repeat_possible",
            _ => "failure_possible",
        };
        let vetoed = e.expand(
            operation,
            e.get(operation).values.get("without_relaxations"),
        );
        let premises = request
            .iter()
            .flat_map(|g| g.premises.iter())
            .collect::<BTreeSet<_>>();
        let missing = premises
            .iter()
            .filter(|id| !self.active.contains(**id))
            .map(|&id| id.clone())
            .collect();
        let veto = vetoed
            .into_iter()
            .filter(|p| premises.contains(p))
            .collect();
        let mut decision = Decision {
            operation: operation.clone(),
            site: site.clone(),
            owner: owner.clone(),
            field: key,
            request,
            repeats: None,
            missing,
            veto,
            fallback,
            used: f.word(key).unwrap_or(fallback).into(),
        };
        if key == "retry_effect" {
            decision.repeats = Some(alternatives(&decision));
        }
        let active = decision.active();
        if let Some(gate) = &decision.request {
            if active {
                decision.used.clone_from(&gate.choice);
            } else {
                let mut related = vec![site.clone()];
                related.extend(ctx.mark(&self.flow));
                for p in &gate.premises {
                    related.extend(ctx.mark(p));
                }
                for id in [&self.flow, operation, &self.target] {
                    if let Some(mark) = exclusion(ctx, e, id, &gate.premises)
                        && !related.contains(&mark)
                    {
                        related.push(mark);
                    }
                }
                if let Some(mark) = field_mark(ctx, e, owner, key) {
                    ctx.error(&mark, "W_INACTIVE_GATE", related);
                    if let Some(issue) = ctx.errors.last_mut() {
                        issue.remedy = super::diagnostics::Remedy::Inactive(Box::new(
                            super::diagnostics::Inactive {
                                flow: self.flow.clone(),
                                decision: self.decisions.len(),
                                fallback,
                            },
                        ));
                    }
                }
            }
        }
        self.decisions.push(decision);
        active
    }

    pub fn port(
        &mut self,
        ctx: &mut Context<'_>,
        e: &Effective,
        l: &Lowered,
        port: &DeclId,
        site: &Mark,
    ) {
        let fields = e.get(port);
        if let Some(generator) = port.parent()
            && l.products
                .get(&generator)
                .and_then(|p| p.ports.get(port))
                .is_some_and(|p| p.failure_gap)
        {
            self.choose(ctx, e, port, site, &generator, "dead_letter_failure");
        }
        if matches!(fields.values.get("external"),Some(Data::Labels(labels)) if !labels.is_empty())
        {
            self.choose(ctx, e, port, site, port, "retry_effect");
            if l.ports
                .get(port)
                .and_then(|p| p.env.as_ref())
                .is_some_and(Vec::is_empty)
            {
                self.choose(ctx, e, port, site, port, "external_failure");
            }
        }
        let mut stores = BTreeSet::new();
        for id in fields
            .resources("reads")
            .iter()
            .chain(fields.resources("writes"))
        {
            stores.extend(id.parent());
        }
        if let Some(Data::Atomic(mode, Some(resource))) = fields.values.get("atomic") {
            match mode.as_str() {
                "db_txn" => {
                    stores.insert(resource.clone());
                }
                "single_writer" => stores.extend(resource.parent()),
                _ => {}
            }
        }
        for store in stores {
            self.choose(ctx, e, port, site, &store, "commit_outcome");
            if e.get(&store).values.contains_key("consistency") {
                self.choose(ctx, e, port, site, &store, "consistency");
            }
        }
    }
}

fn exclusion(ctx: &Context<'_>, e: &Effective, id: &DeclId, premises: &[DeclId]) -> Option<Mark> {
    let negative = e.expand(id, e.get(id).values.get("without_relaxations"));
    negative
        .iter()
        .any(|p| premises.contains(p))
        .then(|| field_mark(ctx, e, id, "without_relaxations"))
        .flatten()
}

pub(super) fn field_mark(ctx: &Context<'_>, e: &Effective, id: &DeclId, key: &str) -> Option<Mark> {
    match e.get(id).producers.get(key)? {
        super::destination::Source::Generated(origin) => Some(origin.operand.clone()),
        super::destination::Source::Written(index) => {
            let o = ctx.expansion.arena.fields.get(*index)?;
            let frame = ctx.expansion.arena.frames.get(o.frame)?;
            let body = ctx.expansion.arena.sites.get(frame.site)?;
            let (file, items) = ctx.index.input(body)?;
            let node = match items.get(o.ordinal)? {
                faro_syntax::syntax::authored::Setting::Named { node, .. }
                | faro_syntax::syntax::authored::Setting::Flag { node, .. } => *node,
                faro_syntax::syntax::authored::Setting::Spread { .. } => return None,
            };
            Some(file.node(file.child(node, faro_syntax::syntax::authored::Role::Value)))
        }
    }
}

/// The participant set includes actors before their first step and after exit.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Joint {
    pub participants: BTreeSet<DeclId>,
    pub resolved: bool,
    pub inhibitors: BTreeSet<DeclId>,
}
pub(super) fn joint(
    actors: &BTreeMap<DeclId, Actor>,
    participants: BTreeSet<DeclId>,
    listed: &[DeclId],
) -> Joint {
    let resolved =
        !participants.is_empty() && participants.iter().all(|id| actors.contains_key(id));
    let inhibitors = listed
        .iter()
        .filter(|p| {
            resolved
                && participants
                    .iter()
                    .all(|id| actors.get(id).is_some_and(|a| a.active.contains(*p)))
        })
        .cloned()
        .collect();
    Joint {
        participants,
        resolved,
        inhibitors,
    }
}

/// Count only explicit semantic wiring, never implicit flow inheritance.
pub(super) fn unwired(ctx: &mut Context<'_>, e: &Effective) {
    let mut wired = BTreeSet::new();
    for (id, fields) in &e.fields {
        let ledger = e.ledger(id, BTreeSet::new);
        wired.extend(ledger.members);
        for v in fields.values.values() {
            if let Data::Gate(gate) = v {
                wired.extend(gate.premises.iter().cloned());
            }
        }
    }
    wired.extend(e.timers.values().flatten().cloned());
    for id in e.locals.values().flatten() {
        if !wired.contains(id)
            && let Some(at) = ctx.mark(id)
        {
            ctx.error(&at, "W_ASSUMPTION_UNWIRED", []);
        }
    }
}

//! Versioned per-claim input records. They explain equivalence. There is no
//! lookup, deserialization or cached-result path for these records.
use super::{
    DeclId,
    model::{Key, Model},
};
use crate::{
    M9_PAIR,
    candidate::{ClaimRequest, ProofOptions, evidence::Assessment},
    check::e2_interval::checked::Path,
};
use std::collections::{BTreeMap, BTreeSet};

/// Reserved profile identity. No profile is enabled or selected by the host.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Profile {
    pub product: String,
    pub version: String,
    pub implementation: String,
    pub semantics: String,
    pub capabilities: BTreeSet<String>,
    pub configuration: BTreeMap<String, String>,
    pub resource: DeclId,
    pub lowering: Vec<DeclId>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Context {
    pub version: u16,
    pub language: &'static str,
    pub library: &'static str,
    pub kernel: &'static str,
    pub solver: &'static str,
    pub solver_version: Option<String>,
    pub available: bool,
    pub requested: ProofOptions,
    pub effective: ProofOptions,
    pub capabilities: &'static [&'static str],
    pub profile: Option<Profile>,
}
#[derive(Debug, Eq, PartialEq)]
struct Execution {
    available: BTreeSet<DeclId>,
    selected: BTreeSet<DeclId>,
    eligibility: BTreeMap<DeclId, Path>,
    active: BTreeSet<String>,
    actors: Option<usize>,
    crash: Option<bool>,
    initial: Vec<Vec<Vec<u8>>>,
    machines: Vec<String>,
    limitations: BTreeSet<crate::candidate::evidence::Reason>,
    excluded: BTreeMap<DeclId, BTreeSet<crate::candidate::evidence::Reason>>,
}
/// Ordered execution operands shared by all claims from the same revision.
/// The inventory key includes the exact owner, entry, trigger type and exit.
#[derive(Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Inputs {
    pub(super) context: Context,
    pub(super) model: Model,
    scope: &'static str,
    targets: BTreeSet<DeclId>,
    requested: BTreeSet<Key>,
    entries: BTreeMap<DeclId, Execution>,
    #[cfg(test)]
    directions: Option<crate::candidate::operational::report::Directions>,
    // Not recoverable from the actor list for a requirements-only revision.
    #[cfg(test)]
    lifted: BTreeSet<DeclId>,
}
impl Inputs {
    /// Record the actual proof scope and bindings, excluding verdicts, paths
    /// taken and positions, which are always computed afresh.
    pub(in crate::candidate) fn capture(
        raw: &Assessment<'_>,
        request: &ClaimRequest,
        targets: &BTreeSet<DeclId>,
        solver: &'static str,
        version: Option<String>,
    ) -> Self {
        let keys = Key::claims(&raw.inventory.requested);
        let mut entries = BTreeMap::new();
        for (entry, run) in &raw.runs {
            let model = run.admission.as_ref().ok();
            let initial = run
                .audit
                .roots
                .iter()
                .filter_map(|root| run.audit.nodes.get(root))
                .map(|n| n.machines.clone())
                .collect();
            entries.insert(
                entry.clone(),
                Execution {
                    available: run.available.clone(),
                    selected: run.selected.clone(),
                    eligibility: run.peer_seeds.clone(),
                    actors: model.map(|m| m.max_actors),
                    crash: model.map(|m| m.crash_between_steps),
                    active: model
                        .map(|m| m.active_relaxations.clone())
                        .unwrap_or_default(),
                    machines: model
                        .into_iter()
                        .flat_map(|m| &m.machines)
                        .map(|m| m.fqn.clone())
                        .collect(),
                    initial,
                    limitations: run.gaps.iter().map(Into::into).collect(),
                    excluded: run
                        .excluded
                        .iter()
                        .map(|(id, gaps)| (id.clone(), gaps.iter().map(Into::into).collect()))
                        .collect(),
                },
            );
        }
        let context = Context {
            version: 1,
            language: M9_PAIR.0,
            library: M9_PAIR.1,
            kernel: concat!("faro_engine/", env!("CARGO_PKG_VERSION"), "/checked-m9i-1"),
            solver,
            solver_version: version,
            available: solver != "none",
            requested: raw.requested,
            effective: raw.effective,
            capabilities: &[
                "checked-interval-1",
                "smt-lib2-1",
                "explicit-bfs-1",
                "mutation-1",
            ],
            profile: None,
        };
        #[cfg(test)]
        let context = operational_context(raw, context);
        Self {
            #[cfg(test)]
            directions: raw.operational.as_ref().map(|r| r.directions.identity()),
            #[cfg(test)]
            lifted: raw.lifted.clone(),
            context,
            model: Model::capture(raw.input),
            scope: match request {
                ClaimRequest::All => "all",
                ClaimRequest::Targets(_) => "targets",
                ClaimRequest::Claims(_) => "claims",
            },
            targets: targets.clone(),
            requested: keys
                .into_iter()
                .filter(|(claim, _)| !raw.not_checked.contains(*claim))
                .map(|(_, key)| key)
                .collect(),
            entries,
        }
    }

    /// Backend and execution implementation of this run.
    pub(in crate::candidate) fn versions(&self) -> (&'static str, Option<&str>) {
        (self.context.kernel, self.context.solver_version.as_deref())
    }

    /// Completeness describes the identity of the inputs, not the proof.
    /// A known absent solver is a definite backend state. A present solver
    /// needs a version. An unanswered SMT obligation remains unknown in
    /// either case and every assessment still performs fresh proof work.
    pub(in crate::candidate) const fn complete(&self) -> bool {
        !self.model.unresolved && (!self.context.available || self.context.solver_version.is_some())
    }
    /// Does any selected claim have equivalent verification inputs?
    #[cfg(test)]
    pub(in crate::candidate) fn shares_claim(&self, other: &Self) -> bool {
        self.requested.iter().any(|key| self.equivalent(other, key))
    }

    // A real consumer of affirmative equality is deferred until M11. This
    // comparator is deliberately exercised by evidence only, never by assess.
    #[cfg(test)]
    pub(super) fn equivalent(&self, other: &Self, key: &Key) -> bool {
        self.complete()
            && other.complete()
            && self.context == other.context
            && self.lifted == other.lifted
            && (self.directions.as_ref().is_none_or(|d| !d.edition.actors())
                || self.directions == other.directions)
            && self.scope == other.scope
            && self.targets == other.targets
            && self.requested.contains(key)
            && other.requested.contains(key)
            && self.entries == other.entries
            && self.model.equivalent(&other.model, key)
    }
}

#[cfg(test)]
fn operational_context(raw: &Assessment<'_>, context: Context) -> Context {
    if raw
        .operational
        .as_ref()
        .is_some_and(|r| r.directions.edition.effects())
    {
        Context {
            kernel: concat!("faro_engine/", env!("CARGO_PKG_VERSION"), "/operational-e"),
            capabilities: &[
                "operational",
                "framed-smt",
                "ordered-bfs",
                "actors",
                "effects",
            ],
            ..context
        }
    } else if raw
        .operational
        .as_ref()
        .is_some_and(|r| r.directions.edition.actors())
    {
        Context {
            kernel: concat!("faro_engine/", env!("CARGO_PKG_VERSION"), "/operational-d"),
            capabilities: &["operational", "framed-smt", "ordered-bfs", "actors"],
            ..context
        }
    } else if raw.operational.is_some() {
        Context {
            kernel: concat!("faro_engine/", env!("CARGO_PKG_VERSION"), "/operational-c"),
            capabilities: &["operational", "framed-smt", "ordered-bfs"],
            ..context
        }
    } else {
        context
    }
}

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

#[cfg(test)]
use crate::candidate::operational::report::{Directions, Operand};
#[cfg(test)]
use crate::candidate::{
    CheckedModel,
    identity::{Kind, Origin},
};
#[cfg(test)]
use crate::check::e3::model::checked::Occurrence;
#[cfg(test)]
use faro_syntax::syntax::{
    authored::{Document, NodeId, Role},
    token::TokenKind,
};

/// Relative location within a checked declaration, independent of path,
/// formatting, comments and all preceding declarations. The bound owner
/// and the author can differ, particularly at a generated operation.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct OperationKey {
    owner: DeclId,
    author: DeclId,
    role: Operand,
    members: Vec<(Role, usize)>,
    tokens: (usize, usize),
}

#[cfg(test)]
impl OperationKey {
    fn resolve(input: &CheckedModel, occurrence: &Occurrence, role: Operand) -> Option<Self> {
        let (path, start, end) = &occurrence.site;
        if start >= end {
            return None;
        }
        let doc = input.graph.catalog.1.get(path.as_ref())?;
        let table = &input.graph.source.table;
        if !table.declarations.contains_key(&occurrence.owner) {
            return None;
        }
        let nodes = &doc.source.nodes;
        // A span can coincide with several nested productions. It cannot
        // belong to unrelated siblings. Reject those ties rather than using
        // traversal order as authority.
        let containing = nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.span.start <= *start && n.span.end >= *end)
            .map(|(i, _)| NodeId(i))
            .collect::<Vec<_>>();
        let leaf = Self::unique_leaf(doc, &containing)?;
        let node = nodes.get(leaf.0)?;
        let tokens = doc
            .source
            .tokens
            .get(node.tokens.clone())?
            .iter()
            .filter(|t| t.kind != TokenKind::DocComment);
        let first = tokens.clone().position(|t| t.span.start == *start)?;
        let last = tokens.clone().position(|t| t.span.end == *end)?;
        if first > last {
            return None;
        }
        let mut current = leaf;
        let mut members = vec![];
        let author = loop {
            let n = nodes.get(current.0)?;
            if let Some(id) = table.owners.get(&(doc.namespace.segments.clone(), current)) {
                if id.kind() == Kind::Namespace {
                    return None;
                }
                members.push((n.role, 0));
                break id.clone();
            }
            let parent = n.parent?;
            let ordinal = nodes
                .get(..current.0)?
                .iter()
                .filter(|s| s.parent == Some(parent) && s.role == n.role)
                .count();
            members.push((n.role, ordinal));
            current = parent;
        };
        members.reverse();
        Some(Self {
            owner: occurrence.owner.clone(),
            author,
            role,
            members,
            tokens: (first, last),
        })
    }

    fn unique_leaf(doc: &Document, nodes: &[NodeId]) -> Option<NodeId> {
        let mut candidates = nodes.iter().copied().filter(|id| {
            !nodes.iter().any(|other| {
                doc.source
                    .nodes
                    .get(other.0)
                    .is_some_and(|n| n.parent == Some(*id))
            })
        });
        let leaf = candidates.next()?;
        candidates.next().is_none().then_some(leaf)
    }
}

#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
enum Variant {
    Baseline,
    Lift,
}

#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
struct Operational {
    kind: Variant,
    mutation: Option<crate::candidate::operational::mutation::Site>,
    managed: bool,
    occurrences: Vec<OperationKey>,
}

#[cfg(test)]
impl Operational {
    fn capture(raw: &Assessment<'_>) -> Option<(Directions, Self)> {
        let mut occurrences = vec![];
        let normalized = raw
            .operational
            .as_ref()?
            .directions
            .comparison(|occurrence, role| {
                occurrences.push(OperationKey::resolve(raw.input, occurrence, role)?);
                Some(())
            })?;
        Some((
            normalized,
            Self {
                mutation: crate::candidate::operational::mutation::trace(raw)
                    .ok()?
                    .variant
                    .mutation(),
                kind: if raw.lifted.is_empty() {
                    Variant::Baseline
                } else {
                    Variant::Lift
                },
                managed: raw.input.graph.catalog.0.manifest.is_some(),
                occurrences,
            },
        ))
    }
}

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
    #[cfg(test)]
    operational: Option<Operational>,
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
        #[cfg(test)]
        let (directions, operational) = if raw.operational_grants.is_some() {
            Operational::capture(raw).unzip()
        } else {
            (
                raw.operational.as_ref().map(|r| r.directions.identity()),
                None,
            )
        };
        Self {
            #[cfg(test)]
            directions,
            #[cfg(test)]
            operational,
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
            && self.operational == other.operational
            && (self.directions.as_ref().is_none_or(|d| !d.edition.actors())
                || self.directions == other.directions)
            && self.scope == other.scope
            && self.targets == other.targets
            && self.requested.contains(key)
            && other.requested.contains(key)
            && self.entries == other.entries
            && self.model.equivalent(&other.model, key)
    }

    /// Validate the occurrence index before publishing any operational proof.
    #[cfg(test)]
    pub(in crate::candidate) const fn identified(&self) -> bool {
        self.operational.is_some()
    }

    /// Compare all requested keys in both directions. Empty intersections
    /// cannot certify an operational identity.
    #[cfg(test)]
    pub(in crate::candidate) fn same_claims(&self, other: &Self) -> bool {
        !self.requested.is_empty()
            && self.requested == other.requested
            && self
                .requested
                .iter()
                .all(|key| self.equivalent(other, key) && other.equivalent(self, key))
    }
}

#[cfg(test)]
impl Inputs {
    /// Two transitions under one machine have distinct authored ordinal paths.
    /// Check real machine positions and an intentionally ambiguous selection.
    pub(in crate::candidate) fn transition_controls(old: &CheckedModel, new: &CheckedModel) {
        let keys = |m: &CheckedModel| {
            let doc = &m.graph.catalog.1["a.faro"];
            let table = &m.graph.source.table;
            let machine = table
                .declarations
                .keys()
                .find(|id| id.name() == "M")
                .expect("checked machine");
            let members = doc
                .source
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.role == Role::MachineMember)
                .map(|(i, _)| NodeId(i))
                .collect::<Vec<_>>();
            assert_eq!(members.len(), 2);
            assert!(OperationKey::unique_leaf(doc, &members).is_none());
            let mut keys = vec![];
            for id in members {
                let at = doc.source.nodes[id.0].span;
                let mut occurrence = Occurrence {
                    owner: machine.clone(),
                    site: ("a.faro".into(), at.start, at.end),
                };
                keys.push(
                    OperationKey::resolve(m, &occurrence, Operand::Update).expect("transition key"),
                );
                occurrence.site.0 = "missing.faro".into();
                assert!(OperationKey::resolve(m, &occurrence, Operand::Update).is_none());
            }
            assert_eq!(keys[0].owner, keys[1].owner);
            assert_eq!(keys[0].author, keys[1].author);
            assert_ne!(keys[0].members, keys[1].members);
            keys
        };
        assert_eq!(keys(old), keys(new));
    }

    /// Comparison-only controls. No profile or alternate solver is selected.
    pub(in crate::candidate) fn context_controls(
        &mut self,
        other: &mut Self,
        resource: &DeclId,
    ) -> ([bool; 3], [bool; 3]) {
        assert!(self.same_claims(other));
        let saved = self.context.clone();
        let reset = other.context.clone();
        let absent = Context {
            solver: "none",
            available: false,
            solver_version: None,
            ..saved.clone()
        };
        self.context = absent.clone();
        other.context = absent;
        assert!(self.complete() && self.same_claims(other));
        let unidentified = Context {
            solver: "z3",
            available: true,
            solver_version: None,
            ..saved.clone()
        };
        other.context = unidentified.clone();
        let incomplete = [other.complete(), self.shares_claim(other)];
        assert!(!other.complete() && !self.shares_claim(other));
        self.context = unidentified;
        let unknown = [incomplete[0], incomplete[1], self.shares_claim(other)];
        assert!(!self.shares_claim(other));
        self.context = saved.clone();
        other.context = reset.clone();
        let profile = Profile {
            product: "reserved".into(),
            version: "1".into(),
            implementation: "comparison".into(),
            semantics: "unselected".into(),
            capabilities: BTreeSet::new(),
            configuration: BTreeMap::new(),
            resource: resource.clone(),
            lowering: vec![resource.clone()],
        };
        self.context.profile = Some(profile.clone());
        let introduced = self.shares_claim(other);
        assert!(!self.shares_claim(other));
        other.context.profile = Some(profile);
        let identical = self.same_claims(other);
        assert!(self.same_claims(other));
        other
            .context
            .profile
            .as_mut()
            .expect("comparison profile")
            .version = "2".into();
        let profile_checks = [introduced, identical, self.shares_claim(other)];
        assert!(!self.shares_claim(other));
        self.context = saved;
        other.context = reset;
        let change = |o: &mut Self, role| {
            let member = o
                .operational
                .as_mut()
                .expect("operational keys")
                .occurrences
                .iter_mut()
                .flat_map(|k| &mut k.owner.owners)
                .find(|m| matches!(m.origin,Origin::Product{role:r,..} if r==role))
                .expect("generated role");
            let Origin::Product { rule, version, .. } = member.origin else {
                unreachable!()
            };
            member.origin = Origin::Product {
                rule,
                version,
                role: if role == "ack" { "nack" } else { "ack" },
            };
        };
        change(other, "ack");
        assert!(!self.shares_claim(other));
        change(other, "nack");
        assert!(self.same_claims(other));
        (unknown, profile_checks)
    }
}

#[cfg(test)]
fn operational_context(raw: &Assessment<'_>, context: Context) -> Context {
    if raw.operational_grants.is_some() {
        Context {
            kernel: concat!("faro_engine/", env!("CARGO_PKG_VERSION"), "/operational-f"),
            capabilities: &[
                "operational",
                "framed-smt",
                "ordered-bfs",
                "actors",
                "effects",
                "inspection",
            ],
            ..context
        }
    } else if raw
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

//! Diagnostic-only authority, retained without a model after rejection.
use super::{Access, DeclId, Diagnostic, Identity, Inspection, Origin, Site, UNRESOLVED, settings};
use crate::candidate::{
    diagnostics::{Issue, Location, Remedy},
    failure::Failure,
    headers::Table,
    identity::Audience,
};
use std::collections::BTreeMap;
use std::sync::Arc;

/// File membership and audience predicates on failed routes, never bindings.
#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::candidate) struct Permissions {
    files: BTreeMap<Arc<str>, Vec<String>>,
    routes: BTreeMap<DeclId, Audience>,
}

impl Permissions {
    /// Retain constraints for already-diagnosed source only.
    pub(in crate::candidate) fn capture(table: &Table, issues: &[Issue]) -> Self {
        if issues.is_empty() {
            return Self::default();
        }
        let mut routes = BTreeMap::new();
        for issue in issues {
            for id in issue
                .routes
                .iter()
                .flat_map(|route| route.hops.iter().chain([&route.target]))
                .chain(
                    issue
                        .first_generated
                        .iter()
                        .chain(&issue.generated)
                        .map(|o| &o.owner),
                )
            {
                for part in std::iter::successors(Some(id.clone()), DeclId::parent) {
                    if let Some(d) = table.declarations.get(&part) {
                        routes.insert(part, d.audience.clone());
                    }
                }
            }
        }
        let files = table
            .declarations
            .iter()
            .filter(|(id, _)| id.owners.is_empty() && !table.invalid.contains(*id))
            .map(|(id, d)| (d.mark.location.path.clone(), id.namespace.clone()))
            .collect();
        Self { files, routes }
    }
    fn site(&self, a: &Access<'_>, l: &Location) -> Option<Site> {
        let ns = self.files.get(&l.path).map_or(&[][..], Vec::as_slice);
        if matches!(a.selection, super::Selection::Targets(_)) {
            return None;
        }
        a.site(l, ns)
    }
    fn route(&self, a: &Access<'_>, id: &DeclId) -> bool {
        std::iter::successors(Some(id.clone()), DeclId::parent).all(|part| {
            self.routes
                .get(&part)
                .is_some_and(|rule| a.admits(&part.namespace, rule))
        })
    }
}

fn message(issue: &Issue, full: bool) -> String {
    match &issue.remedy {
        Remedy::Binding { expected } | Remedy::Parameter(expected) => (*expected).into(),
        Remedy::Syntax(s) if full => s.clone(),
        Remedy::Selector {
            key,
            expected,
            observed,
        } if full => format!(
            "{key} requires {expected}, observed {}",
            observed.as_deref().unwrap_or("<missing>")
        ),
        Remedy::Selector { key, expected, .. } => format!("{key} requires {expected}"),
        Remedy::Expansion { key, number } if full => number.map_or_else(
            || format!("Duplicate {key}"),
            |n| format!("{key} value {n} is outside the domain"),
        ),
        Remedy::Destination(d) if full => format!("Check {} on {}", d.field, d.owner.name()),
        Remedy::Inactive(i) => format!("Fallback to {}", i.fallback),
        _ if issue.code == "E_DUPLICATE_ATTR" => "Remove the duplicate setting.".into(),
        _ => "Check the indicated declaration.".into(),
    }
}

fn producers(
    a: &Access<'_>,
    i: &Issue,
    p: &Permissions,
    restricted: &mut bool,
) -> Vec<Vec<Origin>> {
    let mut producers = vec![];
    let generated = |o: &crate::candidate::library::Origin| {
        (a.full() || a.selected(&o.owner) && p.route(a, &o.owner))
            .then(|| settings::generated(a, o))
    };
    if let Some(first) = i.first_generated.as_deref() {
        if let Some(chain) = generated(first) {
            producers.push(chain);
        } else {
            *restricted = true;
        }
    }
    let mut add = |producer| {
        let chain = settings::chain(a, producer, restricted);
        if !chain.is_empty() {
            producers.push(chain);
        }
    };
    match i.expansion.as_deref() {
        Some(Failure::Collision { first, later }) => {
            add(first);
            add(later);
        }
        Some(Failure::Output(producer)) => add(producer),
        _ => {}
    }
    i.suppliers.iter().for_each(add);
    if let Some(later) = i.generated.as_deref() {
        if let Some(chain) = generated(later) {
            producers.push(chain);
        } else {
            *restricted = true;
        }
    }
    if let Some(Failure::Binding { frame, .. }) = i.expansion.as_deref() {
        let path = settings::path(a, frame, restricted);
        if !path.is_empty() {
            producers.push(path);
        }
    }
    for route in &i.routes {
        let chain = route
            .hops
            .iter()
            .chain([&route.target])
            .filter(|id| a.full() || p.route(a, id))
            .map(|id| Origin {
                role: "candidate",
                owner: Identity::from(id),
                site: None,
                spelling: None,
            })
            .collect::<Vec<_>>();
        if !chain.is_empty() {
            producers.push(chain);
        }
    }
    producers
}

fn project(a: &Access<'_>, i: &Issue, p: &Permissions) -> Option<Diagnostic> {
    // Select the diagnosed occurrence before traversing any of its
    // producers. A public producer in another file is not a selected root.
    if matches!(a.selection, super::Selection::Boundary(ns) if ns.as_str()!=i.namespace.as_ref()) {
        return None;
    }
    let primary = p.site(a, &i.primary);
    let hidden_candidate = i
        .routes
        .iter()
        .any(|r| !r.hops.iter().chain([&r.target]).all(|id| p.route(a, id)));
    if !a.full()
        && (matches!(
            i.code,
            "E_UNRESOLVED_SYMBOL"
                | "E_VISIBILITY_VIOLATION"
                | "E_UNKNOWN_MACRO"
                | "E_UNKNOWN_PATTERN"
        ) || i.code == "E_WRONG_KIND" && (hidden_candidate || i.routes.is_empty())
            || hidden_candidate && i.code == "E_AMBIGUOUS_ROUTE")
    {
        return Some(Diagnostic {
            code: UNRESOLVED.code,
            message: UNRESOLVED.message.into(),
            primary,
            related: vec![],
            producers: vec![],
            restricted: false,
        });
    }
    let mut restricted = primary.is_none();
    let producers = producers(a, i, p, &mut restricted);
    let related = i
        .related_sites()
        .filter_map(|l| {
            let site = p.site(a, l);
            restricted |= site.is_none();
            site
        })
        .collect::<Vec<_>>();
    if primary.is_none() && related.is_empty() && producers.is_empty() {
        return None;
    }
    if primary.is_none() {
        return Some(Diagnostic {
            code: "restricted",
            message: "Evidence withheld. Visible sites provide context only.".into(),
            primary,
            related,
            producers,
            restricted: true,
        });
    }
    Some(Diagnostic {
        code: i.code,
        message: message(i, a.full()),
        primary,
        related,
        producers,
        restricted,
    })
}
/// Re-order only after normalizing and filtering every diagnostic.
pub(super) fn issues(a: &Access<'_>, issues: &[Issue], p: &Permissions, out: &mut Inspection) {
    let mut rows = vec![];
    for issue in issues {
        if let Some(row) = project(a, issue, p) {
            out.restricted |= row.restricted;
            rows.push(row);
        } else {
            out.restricted = true;
        }
    }
    // A full view already has the specific canonical cycle and witness order.
    if !a.full() {
        rows.sort_by(|x, y| {
            (&x.primary, x.code, &x.related, &x.producers, &x.message).cmp(&(
                &y.primary,
                y.code,
                &y.related,
                &y.producers,
                &y.message,
            ))
        });
        rows.dedup();
    }
    out.details.diagnostics.extend(rows);
}

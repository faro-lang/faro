//! Logical work belongs to occurrences. A shared subtree summary can skip
//! traversal, never the charge for entering that subtree again.

use super::{
    diagnostics::Issue,
    graph::Index,
    identity::{DeclId, Kind, Mark, RefId, SiteId, Top},
    signatures::{Atom, Fact},
};
use faro_syntax::syntax::{
    ast::{AttrItem, AttrKey, AttrVal, Expr, FieldPath},
    authored::{Role, Setting, SiteRole},
};
use std::collections::BTreeMap;

const DEPTH: usize = 33;
const WORK: usize = 4097;
const CATALOG: usize = 1_000_001;

/// Bounded quantities, including the first disallowed value.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Summary {
    /// Number of simultaneously active set definitions.
    pub depth: usize,
    /// Logical units, counting every repeated edge.
    pub work: usize,
}

/// Per-site totals retained for the checked revision.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Totals {
    /// One row for every symbolic and concrete root, including empty sites.
    pub roots: BTreeMap<SiteId, Summary>,
    /// Sum of logical units across all roots.
    pub catalog: usize,
}

/// Test-only counters. A warm pass reuses summaries computed on this exact
/// input during the same call. No cache handle can cross a revision boundary.
#[cfg(test)]
#[derive(Default)]
pub(super) struct Probe {
    /// Prime the local summary map before checking roots.
    pub warm: bool,
    /// Number of root summaries constructed during priming.
    pub primed: usize,
    /// Number constructed during the measured pass.
    pub built: usize,
    /// Warm roots skipped entirely during the measured pass.
    pub hits: usize,
    /// Spread charges taken from previously computed child summaries.
    pub children: usize,
    /// Subtrees skipped while locating the crossing occurrence.
    pub skipped: usize,
    /// Number of roots visited while descending to the crossing.
    pub descents: usize,
    /// Includes saturated values when the check fails.
    pub totals: Totals,
    /// Selector work measured on this revision only.
    pub selection: super::selectors::Work,
}

fn path_bytes(path: &FieldPath) -> usize {
    let mut bytes = path.path.segments.len().saturating_sub(1).saturating_mul(2);
    bytes = bytes.saturating_add(path.fields.len());
    path.path
        .segments
        .iter()
        .chain(&path.fields)
        .fold(bytes, |n, s| n.saturating_add(s.len()))
}

fn absolute(id: &DeclId) -> usize {
    let mut bytes = id
        .namespace
        .iter()
        .fold(0usize, |n, s| n.saturating_add(s.len()).saturating_add(2));
    for (index, owner) in id.owners.iter().enumerate() {
        if index > 0 {
            let product = matches!(
                owner.kind,
                Kind::Top(Top::Obligation | Top::Invariant | Top::Type)
            );
            bytes = bytes.saturating_add(if product { 2 } else { 1 });
        }
        bytes = bytes.saturating_add(owner.name.len());
    }
    bytes
}

const fn blocks(bytes: usize) -> usize {
    bytes.saturating_sub(1) / 64 + 1
}

fn charge(index: &Index<'_>, site: &SiteId, mark: &Mark, atom: &Atom) -> Option<usize> {
    let bytes = match atom {
        Atom::Flag => return Some(0), // charged as the key
        Atom::Scalar(_) | Atom::Formal(_) => return Some(1),
        Atom::Tag(t) => t.strip_prefix('\'')?.strip_suffix('\'')?.len(),
        Atom::Keyword(t) => t.len(),
        Atom::Label(p) | Atom::Context(_, p) => path_bytes(p),
        Atom::Resource(_, p) => {
            let id = RefId {
                author: site.owner.clone(),
                offset: mark.location.span.start,
                path: p.path.segments.clone(),
                fields: p.fields.clone(),
            };
            let route = index
                .source
                .references
                .get(&id)
                .and_then(|r| r.lookup.settled())?;
            absolute(&route.target)
        }
    };
    Some(blocks(bytes))
}

enum Step<'a> {
    Units(Mark, usize),
    Spread(&'a Mark, &'a SiteId),
}

fn field(
    out: &mut Vec<Step<'_>>,
    index: &Index<'_>,
    site: &SiteId,
    item: &Setting,
    fact: &Fact,
) -> Option<()> {
    out.push(Step::Units(fact.key_mark.clone(), blocks(fact.key.len())));
    let Setting::Named { node, value, .. } = item else {
        return Some(());
    };
    let (file, _) = index.input(site)?;
    let node = file.child(*node, Role::Value);
    let mut atoms = fact.values.iter();
    let mut emit = |out: &mut Vec<_>| {
        let (mark, atom) = atoms.next()?;
        out.push(Step::Units(mark.clone(), charge(index, site, mark, atom)?));
        Some(())
    };
    match value {
        AttrVal::List { items, .. } => {
            out.push(Step::Units(file.key(node), 1));
            for _ in items {
                emit(out)?;
            }
        }
        AttrVal::Expr(Expr::Call { args, .. }) => {
            // The call container precedes its callee in logical order.
            let open = file
                .tokens(node)
                .iter()
                .find(|t| t.text == "(")
                .map_or_else(|| file.node(node), |t| file.mark(t.span));
            out.push(Step::Units(open, 1));
            emit(out)?;
            let mut labels = file.tokens(node).windows(2).filter_map(|pair| match pair {
                [label, colon] if colon.text == ":" => Some(label),
                _ => None,
            });
            for arg in args {
                if let AttrItem::Named {
                    key: AttrKey::Word(name),
                    ..
                } = arg
                    && let Some(label) = labels.next()
                {
                    out.push(Step::Units(file.mark(label.span), blocks(name.len())));
                }
                emit(out)?;
            }
        }
        _ => emit(out)?,
    }
    atoms.next().is_none().then_some(())
}

// One tape per written list, not one per logical expansion. Locations share
// revision data, including large literals, labels and alias spellings.
fn steps<'a>(index: &Index<'a>, site: &SiteId) -> Option<Vec<Step<'a>>> {
    let mut row = vec![];
    let definition = site.role == SiteRole::Definition;
    if definition {
        row.push(Step::Units(index.source.table.mark(&site.owner)?, 1));
        let signature = index.source.table.signatures.get(&site.owner)?;
        row.extend(signature.iter().map(|p| Step::Units(p.mark.clone(), 1)));
    }
    let (_, items) = index.input(site)?;
    for (i, item) in items.iter().enumerate() {
        if matches!(item, Setting::Spread { .. }) {
            let (spread, target) = index.spread(site, i)?;
            row.push(Step::Spread(&spread.written, index.bodies.get(target)?));
        } else if definition {
            let fact = index.source.fields.get(&(site.clone(), i))?;
            field(&mut row, index, site, item, fact)?;
        }
    }
    Some(row)
}

fn summarize(
    index: &Index<'_>,
    site: &SiteId,
    totals: &mut Totals,
    #[cfg(test)] probe: &mut Probe,
) {
    if totals.roots.contains_key(site) {
        #[cfg(test)]
        {
            probe.hits += 1;
        }
        return;
    }
    #[cfg(test)]
    {
        probe.built += 1;
    }
    let own = usize::from(site.role == SiteRole::Definition);
    let mut summary = Summary {
        depth: own,
        work: 0,
    };
    // A missing binding or child omits the entire summary, which is an
    // error in the completeness check below. Never undercharge a list.
    let Some(row) = steps(index, site) else {
        return;
    };
    for step in row {
        let cost = match step {
            Step::Units(_, n) => n,
            Step::Spread(_, child) => {
                #[cfg(test)]
                {
                    probe.children += 1;
                }
                let Some(child) = totals.roots.get(child) else {
                    return;
                };
                summary.depth = summary
                    .depth
                    .max(own.saturating_add(child.depth))
                    .min(DEPTH);
                child.work
            }
        };
        summary.work = summary.work.saturating_add(cost).min(WORK);
    }
    totals.roots.insert(site.clone(), summary);
}

/// Shared root traversal order for preflight and materialization.
pub(super) fn root_key(site: &SiteId) -> (String, &str, usize) {
    (
        site.owner.namespace.join("::"),
        site.owner.owners.first().map_or("", |o| o.name.as_str()),
        site.ordinal,
    )
}

struct Failure<'a> {
    site: &'a SiteId,
    code: &'static str,
    remaining: usize,
}

fn first<'a>(roots: &[&'a SiteId], totals: &mut Totals) -> Option<Failure<'a>> {
    let mut depth = None;
    let mut work = None;
    let mut catalog = None;
    for &site in roots {
        let summary = totals.roots.get(site)?;
        if summary.depth >= DEPTH {
            depth.get_or_insert(Failure {
                site,
                code: "E_POLICY_DEPTH",
                remaining: DEPTH,
            });
        }
        if summary.work >= WORK {
            work.get_or_insert(Failure {
                site,
                code: "E_POLICY_ROOT_WORK",
                remaining: WORK,
            });
        }
        let before = totals.catalog;
        totals.catalog = before.saturating_add(summary.work).min(CATALOG);
        if totals.catalog >= CATALOG {
            catalog.get_or_insert_with(|| Failure {
                site,
                code: "E_POLICY_CATALOG_WORK",
                remaining: CATALOG.saturating_sub(before),
            });
        }
    }
    depth.or(work).or(catalog)
}

fn crossing<'a>(
    index: &Index<'a>,
    totals: &Totals,
    mut failure: Failure<'a>,
    #[cfg(test)] probe: &mut Probe,
) -> Option<Box<Issue>> {
    let root = failure.site;
    let depth = failure.code == "E_POLICY_DEPTH";
    let mut related = vec![if root.role == SiteRole::Definition {
        index.source.table.mark(&root.owner)?
    } else {
        index.source.sites.get(root)?.clone()
    }];
    let primary = 'descend: loop {
        #[cfg(test)]
        {
            probe.descents += 1;
        }
        if depth && failure.site.role == SiteRole::Definition {
            if failure.remaining == 1 {
                break index.source.table.mark(&failure.site.owner)?;
            }
            failure.remaining = failure.remaining.saturating_sub(1);
        }
        for step in steps(index, failure.site)? {
            match step {
                Step::Units(at, n) if !depth => {
                    if n >= failure.remaining {
                        break 'descend at;
                    }
                    failure.remaining = failure.remaining.saturating_sub(n);
                }
                Step::Units(..) => {}
                Step::Spread(mark, site) => {
                    let summary = totals.roots.get(site)?;
                    let charge = if depth { summary.depth } else { summary.work };
                    if charge >= failure.remaining {
                        related.push(mark.clone());
                        failure.site = site;
                        continue 'descend;
                    }
                    #[cfg(test)]
                    {
                        probe.skipped += 1;
                    }
                    if !depth {
                        failure.remaining = failure.remaining.saturating_sub(charge);
                    }
                }
            }
        }
        return None;
    };
    let mut issue = primary.error(failure.code, "within logical expansion limits", related);
    let (ns, name, i) = root_key(root);
    issue.witness = Some((ns, name.to_owned(), i));
    Some(Box::new(issue))
}

/// Charge all roots in dependency order, then check global precedence.
///
/// # Errors
/// Returns the unique first crossing, including its exact occurrence.
pub(super) fn check(
    index: &Index<'_>,
    order: &[DeclId],
    #[cfg(test)] probe: &mut Probe,
) -> Result<Totals, Box<Issue>> {
    let mut roots: Vec<_> = index.source.sites.keys().collect();
    roots.sort_by_cached_key(|s| root_key(s));
    let schedule = order
        .iter()
        .filter_map(|id| index.bodies.get(id).copied())
        .chain(
            roots
                .iter()
                .copied()
                .filter(|s| s.role != SiteRole::Definition),
        );
    let mut totals = Totals::default();
    #[cfg(test)]
    if probe.warm {
        let mut prime = Probe::default();
        for site in schedule.clone() {
            summarize(index, site, &mut totals, &mut prime);
        }
        probe.primed = prime.built;
    }
    for site in schedule {
        summarize(
            index,
            site,
            &mut totals,
            #[cfg(test)]
            probe,
        );
    }
    if let Some((_, mark)) = index
        .source
        .sites
        .iter()
        .find(|(site, _)| !totals.roots.contains_key(*site))
    {
        return Err(Box::new(mark.error(
            "E_UNRESOLVED_SYMBOL",
            "complete root summary",
            [],
        )));
    }
    let failure = first(&roots, &mut totals);
    #[cfg(test)]
    {
        probe.totals = totals.clone();
    }
    if let Some(failure) = failure {
        let root = failure.site;
        let code = failure.code;
        if let Some(issue) = crossing(
            index,
            &totals,
            failure,
            #[cfg(test)]
            probe,
        ) {
            return Err(issue);
        }
        // Never allow a broken occurrence link to turn an exceeded limit into success.
        if let Some(at) = index.source.sites.get(root) {
            return Err(Box::new(at.error(code, "bounded expansion", [])));
        }
    }
    Ok(totals)
}

/// Count atoms actually reached by the instrumented expansion walk.
/// This never reads a summary or visits any other item.
#[cfg(test)]
pub(super) fn item_work(
    index: &Index<'_>,
    site: &SiteId,
    item: &Setting,
    fact: &Fact,
) -> Option<usize> {
    let mut row = vec![];
    field(&mut row, index, site, item, fact)?;
    row.into_iter().try_fold(0usize, |total, step| match step {
        Step::Units(_, n) => total.checked_add(n),
        Step::Spread(..) => None,
    })
}

//! One immutable authored revision, from collected names to preflight.
//! Edges and selector summaries refer to sites, never to copied bodies.

#[cfg(test)]
use super::binding::k2::tests::cases::measure;
use super::{
    CheckResult, Refusal, Stage,
    binding::{self, SourceGraph as Bindings, Spread},
    budget,
    cycles::{self, Edge, Edges},
    diagnostics::{Diagnostics, Issue},
    identity::{DeclId, File, Mark, SiteId},
    selectors,
};
use crate::catalog::versions::VersionedCatalog;
use faro_syntax::syntax::authored::{Setting, SiteRole};
use std::collections::BTreeMap;

type SourceGraph = (VersionedCatalog, Bindings);

/// Only a graph with completed membership, call and limit checks can reach
/// the next private stage. The authored tree and checked facts stay together.
#[derive(Debug)]
pub(super) struct CheckedGraph {
    /// Original immutable revision and syntax.
    pub catalog: VersionedCatalog,
    /// Settled routes, signatures, generator decisions and source identities.
    pub source: Bindings,
    /// Logical charges for every definition and concrete root.
    pub budget: budget::Totals,
}

/// Borrowed index relating structural sites to the unchanged syntax tape.
pub(super) struct Index<'a> {
    /// Original source bindings.
    pub source: &'a Bindings,
    /// Exact declaration and generator settings, including unused definitions.
    pub bodies: BTreeMap<&'a DeclId, &'a SiteId>,
    /// Immutable file and syntax handles.
    pub files: &'a [File<'a>],
}

impl<'a> Index<'a> {
    /// Index only declarations with a unique selector-bearing list.
    pub fn new(source: &'a Bindings, files: &'a [File<'a>]) -> Self {
        let bodies = source
            .sites
            .keys()
            .filter(|s| {
                s.role == SiteRole::Definition || source.table.generators.contains_key(&s.owner)
            })
            .map(|s| (&s.owner, s))
            .collect();
        Self {
            source,
            bodies,
            files,
        }
    }
    /// Recover a parser-owned list without copying its items.
    pub fn input(&self, site: &SiteId) -> Option<(&'a File<'a>, &'a [Setting])> {
        let &(f, s) = self.source.inputs.get(site)?;
        let file = self.files.get(f)?;
        Some((file, &file.doc.source.sites.get(s)?.items))
    }
    /// Return a written occurrence and its unambiguous set candidate. This
    /// does not grant authority to instantiate a deferred call.
    pub fn spread(&self, site: &SiteId, ordinal: usize) -> Option<(&'a Spread, &'a DeclId)> {
        let spread = self.source.spreads.get(&(site.clone(), ordinal))?;
        let target = self
            .source
            .references
            .get(&spread.reference)?
            .lookup
            .provisional_set()?;
        Some((spread, target))
    }
}

fn sets(source: &Bindings) -> Edges<&Mark> {
    let mut edges: Edges<_> = source
        .table
        .signatures
        .keys()
        .map(|id| (id.clone(), vec![]))
        .collect();
    for ((site, ordinal), spread) in &source.spreads {
        if let Some(row) = edges.get_mut(&site.owner)
            && let Some(target) = source
                .references
                .get(&spread.reference)
                .and_then(|r| r.lookup.provisional_set())
        {
            row.push(Edge {
                to: target.clone(),
                ordinal: *ordinal,
                evidence: &spread.written,
            });
        }
    }
    edges
}

/// Bind an ordered set or generator cycle to its closing occurrence.
pub(super) fn cycle(
    start: &DeclId,
    primary: &Mark,
    code: &'static str,
    related: Vec<Mark>,
) -> Issue {
    let mut issue = primary.error(code, "acyclic dependency", related);
    issue.witness = Some((cycles::qualified(start), String::new(), 0));
    issue
}

fn set_order(source: &Bindings) -> Result<Vec<DeclId>, Diagnostics> {
    let edges = sets(source);
    let order = cycles::analyze(&edges);
    #[cfg(test)]
    measure::set_order(&edges, &order);
    let mut errors = vec![];
    for (start, path) in order.witnesses {
        if let Some(last) = path.last() {
            let mut related = vec![];
            related.extend(source.table.mark(start));
            for (position, edge) in path.iter().enumerate() {
                if position + 1 < path.len() {
                    related.push(edge.evidence.clone());
                }
                related.extend(source.table.mark(&edge.to));
            }
            errors.push(cycle(start, last.evidence, "E_POLICY_CYCLE", related));
        }
    }
    if errors.is_empty() {
        Ok(order.finished.into_iter().cloned().collect())
    } else {
        Err(diagnostics(errors))
    }
}

fn diagnostics(mut errors: Vec<Issue>) -> Diagnostics {
    for issue in &mut errors {
        issue.stage = Stage::Preflight;
    }
    Diagnostics::new(Stage::Preflight, errors)
}

/// Validate this collected graph without constructing contributions.
///
/// # Errors
/// Returns diagnostics alone at the first failing preflight step.
pub(super) fn preflight(input: SourceGraph) -> CheckResult<CheckedGraph> {
    preflight_with(
        input,
        #[cfg(test)]
        &mut budget::Probe::default(),
    )
}

/// Use the production path with optional revision-local test counters.
///
/// # Errors
/// Returns the same ordered evidence as `preflight`.
pub(super) fn preflight_with(
    (catalog, source): SourceGraph,
    #[cfg(test)] probe: &mut budget::Probe,
) -> CheckResult<CheckedGraph> {
    let order = set_order(&source).map_err(|d| d.with_access(&source.table))?;
    let files = File::all(&catalog);
    let mut source = replay_demands(
        source,
        &files,
        &order,
        #[cfg(test)]
        probe,
    )?;
    #[cfg(test)]
    measure::residual(&mut source);
    if !source.holds.is_empty() {
        return Err(Refusal::ResidualHold.into());
    }
    source.table.settle_products();
    if let Some(mark) = source
        .references
        .values()
        .find(|r| r.lookup.settled().is_none())
        .map(|r| r.mark.clone())
        .or_else(|| {
            source
                .table
                .uses
                .iter()
                .find(|(_, r)| r.settled().is_none())
                .and_then(|(id, _)| source.table.mark(id))
        })
        .or_else(|| {
            source
                .table
                .shapes
                .iter()
                .find(|(_, shape)| shape.is_none())
                .and_then(|(id, _)| source.table.mark(id))
        })
    {
        return Err(
            diagnostics(vec![mark.error("E_UNRESOLVED_SYMBOL", "settled graph", [])])
                .with_access(&source.table)
                .into(),
        );
    }
    let budget = budget::check(
        &Index::new(&source, &files),
        &order,
        #[cfg(test)]
        probe,
    );
    #[cfg(test)]
    measure::budget(probe);
    let budget = budget.map_err(|issue| diagnostics(vec![*issue]).with_access(&source.table))?;
    let checked = CheckedGraph {
        catalog,
        source,
        budget,
    };
    debug_assert_eq!(checked.source.sites.len(), checked.budget.roots.len());
    debug_assert!(
        checked
            .source
            .inputs
            .values()
            .all(|(f, _)| *f < checked.catalog.1.len())
    );
    Ok(checked)
}

fn replay_demands(
    mut source: Bindings,
    files: &[File<'_>],
    order: &[DeclId],
    #[cfg(test)] probe: &mut budget::Probe,
) -> CheckResult<Bindings> {
    let mut errors = vec![];
    let mut failures = selectors::Failures::default();
    let mut replay_errors = vec![];
    let mut fault = None;
    // Each replay can expose new hook operands. Discover demands on that
    // replay, but keep the original provisional graph for every decision.
    // Failed spreads disappear from replay and cannot imply omission.
    let mut demands = selectors::demands(&source);
    #[cfg(test)]
    measure::demands(&demands);
    while !demands.is_empty() {
        #[cfg(test)]
        let before = measure::selection_work(&probe.selection);
        let shapes = selectors::select(
            &Index::new(&source, files),
            order,
            &demands,
            &mut errors,
            &mut failures,
            #[cfg(test)]
            &mut probe.selection,
        );
        #[cfg(test)]
        let shapes = measure::inject_first_demand(
            &demands,
            &source.table,
            shapes,
            before,
            measure::selection_work(&probe.selection),
        );
        let progress = demands
            .iter()
            .any(|id| shapes.contains_key(id) && !source.table.shapes.contains_key(id));
        #[cfg(test)]
        measure::progress(&demands, progress);
        if !progress {
            if errors.is_empty() {
                return Err(Refusal::StalledReplay.into());
            }
            // Preserve selector diagnostics and their affected uses.
            fault = Some(Refusal::StalledReplay);
            replay_errors.clear();
            break;
        }
        // Each demanded generator gets a decision or a poisoned entry.
        // Transfer the same header table without copying the syntax or
        // losing the provisional alternatives of grouped item aliases.

        let mut table = std::mem::take(&mut source.table);
        let provisional = std::mem::take(&mut table.uses);
        table.shapes.extend(shapes);
        #[cfg(test)]
        measure::installed(&demands, &table, &provisional);
        #[cfg(test)]
        drop(source.evidence.take());
        table.records.clear();
        table.pending_records.clear();
        table.selections.clear();
        table.invalid.clear();
        replay_errors.clear();
        #[cfg(test)]
        measure::replay_start();
        let (replay, failure) = binding::replay(
            table,
            files,
            &mut replay_errors,
            #[cfg(test)]
            &source,
        );
        demands = selectors::demands(&replay);
        #[cfg(test)]
        measure::demands(&demands);
        if failure.is_some() && !demands.is_empty() {
            replay_errors.clear();
        }
        if failure.is_some() || demands.is_empty() {
            fault = failure;
            source = replay;
            break;
        }
        #[cfg(test)]
        {
            source.evidence = replay.evidence;
        }
        source.table = replay.table;
        source.table.uses = provisional;
    }
    #[cfg(test)]
    let mut affected = binding::Work::default();
    source.affected_uses(
        &failures.definitions,
        &mut errors,
        #[cfg(test)]
        &mut affected,
    );
    #[cfg(test)]
    measure::affected(&affected);
    errors.extend(replay_errors);
    if !errors.is_empty() {
        return Err(diagnostics(errors).with_access(&source.table).into());
    }
    if let Some(reason) = fault {
        return Err(reason.into());
    }
    Ok(source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{
        snapshot::{Snapshot, Source},
        versions,
    };

    fn run(files: &[&str]) -> CheckResult<CheckedGraph> {
        run_with(files, &mut budget::Probe::default())
    }

    fn run_with(files: &[&str], probe: &mut budget::Probe) -> CheckResult<CheckedGraph> {
        let sources: Vec<_> = files
            .iter()
            .map(|text| Source {
                text: (*text).into(),
                path: format!(
                    "{}.faro",
                    text.split_whitespace()
                        .nth(1)
                        .unwrap()
                        .to_lowercase()
                        .replace("::", "/")
                ),
            })
            .collect();
        let snapshot = Snapshot::synthetic(&sources).unwrap();
        let catalog = versions::validate(&snapshot).unwrap();
        let source = binding::collect(&catalog).unwrap();
        preflight_with((catalog, source), probe)
    }

    fn codes(files: &[&str]) -> Vec<&'static str> {
        run(files)
            .unwrap_err()
            .language()
            .issues
            .into_iter()
            .map(|i| i.code)
            .collect()
    }

    const SET: &str = "namespace Topic\npub attrs Pending(stop: Bool = false) = [terminal: stop]";

    #[test]
    fn replay_projects_through_the_selected_type() {
        let src = "namespace App\n[terminal: true] @std::bus::message Topic\ntype Alias = Topic::Pending\nattrs key = [per: Alias.x]";
        let record = "namespace Topic\npub struct Pending { x: Uuid }";
        let result = run(&[src, record]).unwrap();
        assert_eq!(result.source.table.records.len(), 1);
        assert!(result.source.table.pending_records.is_empty());
        assert_eq!(
            codes(&[&src.replace("true", "false"), record]),
            ["E_AMBIGUOUS_ROUTE"]
        );
        assert_eq!(
            codes(&[&src.replace("Alias.x", "Alias.y"), record]),
            ["E_UNRESOLVED_SYMBOL"]
        );
    }

    #[test]
    fn deferred_uses_check_the_written_call_and_forwarding() {
        let src = "namespace App\nuse Topic::Pending as choose\n[terminal: true] @std::bus::message Topic\nattrs helper(n: Bool = false) = [...choose(stop: n)]\n[...helper()] @std::bus::message Next\ninvariant i { obligation.active(Next::Pending) }";
        let checked = run(&[src, SET]).unwrap();
        assert_eq!(checked.source.table.shapes.len(), 2);
        assert!(
            checked
                .source
                .table
                .uses
                .values()
                .all(|r| r.settled().is_some())
        );
        assert!(checked.source.spreads.values().all(|s| s.args.len() == 1));
        assert_eq!(
            codes(&[&src.replace("stop: n", "stop: true"), SET]),
            ["E_UNRESOLVED_SYMBOL"]
        );
        for (replacement, expected) in [
            ("choose", "E_POLICY_CALL"),
            ("choose(other: n)", "E_ARGUMENT_UNKNOWN"),
            ("choose(stop: 1)", "E_ARGUMENT_TYPE"),
            ("choose(stop: true, stop: n)", "E_ARGUMENT_DUPLICATE"),
        ] {
            assert_eq!(
                codes(&[&src.replace("choose(stop: n)", replacement), SET]),
                [expected]
            );
        }
    }

    #[test]
    fn shape_errors_suppress_dependents_only() {
        let s = "namespace App\n[terminal: 1] @std::bus::message Topic\n[...Topic::Pending()] @std::bus::message Next\ninvariant i { obligation.active(Next::Pending) }\n@std::http::webhook Hook\nattrs check_it = [dispatch: Hook.verify_signature]";
        assert_eq!(codes(&[s, SET]), ["E_ATTR_TYPE", "E_ATTR_REQUIRED"]);
        let s = "namespace App\n[signature: none, replay_window_ms: 0] @std::http::webhook Hook\nattrs check_it = [dispatch: Hook.verify_signature]";
        assert_eq!(codes(&[s]), ["E_ATTR_RANGE"]);
        let s = "namespace App\nattrs wait(ms: Int) = [replay_window_ms: ms]\n[signature: none, ...wait(ms: 0)] @std::http::webhook Hook\nattrs check_it = [dispatch: Hook.verify_signature]";
        assert_eq!(codes(&[s]), ["E_ATTR_RANGE"]);
    }

    #[test]
    fn invalid_use_rolls_back_its_group() {
        let s = "namespace App\nuse Topic::{Pending, helper}\n@std::bus::message Topic\n[...helper] lock gate";
        let sets = format!("{SET}\npub attrs helper(n: Int) = [rank: n]");
        assert_eq!(codes(&[s, &sets]), ["E_AMBIGUOUS_ROUTE"]);
    }

    #[test]
    fn account_containers_and_trivia_free_paths() {
        let many = "x".repeat(64);
        let s = format!(
            "namespace App\nlock gate\nattrs group = [pure, atomic: lock(gate), external: [{many}, a :: {many}], rank: 1]"
        );
        assert_eq!(
            run(&[&s]).unwrap().budget.catalog,
            1 + 1 + 4 + 2 + 1 + 2 + 2
        );
    }
    #[test]
    fn grouped_alias_shape_depends_on_publication_of_its_sibling() {
        let src = "namespace App
use Topic::{Pending, helper}
[...helper] @std::bus::message Topic";
        let sets = format!(
            "{SET}
pub attrs helper = [terminal: true]"
        );
        assert_eq!(codes(&[src, &sets]), ["E_SHAPE_CYCLE"]);
    }

    #[test]
    fn invalid_fixed_selector_call_does_not_remove_a_member() {
        let src = "namespace App
[terminal: true] @std::bus::message Topic
[...Topic::Pending()] @std::bus::message Next
invariant i { obligation.active(Next::Pending) }";
        let set = "namespace Topic
pub attrs Pending(x: Int) = [terminal: true]";
        assert_eq!(codes(&[src, set]), ["E_ARGUMENT_MISSING"]);
    }

    #[test]
    fn cyclic_imported_selector_retains_intermediate_spreads() {
        let src = "namespace App
use Topic::Pending as choose
attrs wrapper = [...choose]
[...wrapper] @std::bus::message Topic";
        let set = "namespace Topic
attrs helper = [terminal: true]
pub attrs Pending = [...helper]";
        let errors = run(&[src, set]).unwrap_err().language();
        let issue = &errors.issues[0];
        let text = |at: &super::super::diagnostics::Location| {
            at.revision.files[at.path.as_ref()].text[at.span.start..at.span.end].to_string()
        };
        assert_eq!(issue.code, "E_SHAPE_CYCLE");
        assert_eq!(text(&issue.primary), "Topic::Pending");
        assert_eq!(
            issue.related_sites().map(text).collect::<Vec<_>>(),
            [
                "Topic",
                "...wrapper",
                "...choose",
                "...helper",
                "terminal",
                "Topic"
            ]
        );
    }

    #[test]
    fn warm_reuse_retains_a_repeated_crossing_and_detects_missing_bindings() {
        use std::fmt::Write as _;
        let mut text = String::from(
            "namespace A
attrs w0 = [pure]
",
        );
        for i in 1..=11 {
            writeln!(text, "attrs w{i} = [...w{0}, ...w{0}]", i - 1).unwrap();
        }
        let snapshot = Snapshot::synthetic(&[Source {
            path: "a.faro".into(),
            text,
        }])
        .unwrap();
        let make = || {
            let catalog = versions::validate(&snapshot).unwrap();
            let source = binding::collect(&catalog).unwrap();
            (catalog, source)
        };
        let mut cold = budget::Probe::default();
        let first = preflight_with(make(), &mut cold).unwrap_err().language();
        let mut warm = budget::Probe {
            warm: true,
            ..budget::Probe::default()
        };
        let second = preflight_with(make(), &mut warm).unwrap_err().language();
        assert_eq!(first, second);
        assert_eq!(first.issues[0].code, "E_POLICY_ROOT_WORK");
        assert_eq!(cold.totals, warm.totals);
        assert_eq!((cold.built, cold.children, cold.hits), (12, 22, 0));
        assert_eq!((warm.built, warm.primed, warm.hits), (0, 12, 12));
        assert!(cold.skipped > 0 && cold.skipped == warm.skipped && warm.descents <= 12);
        let (catalog, mut source) = make();
        source.fields.clear();
        let failed = preflight((catalog, source)).unwrap_err().language();
        assert_eq!(failed.issues[0].code, "E_UNRESOLVED_SYMBOL");
    }

    fn spelling(site: &super::super::diagnostics::Location) -> &str {
        &site.revision.files[site.path.as_ref()].text[site.span.start..site.span.end]
    }

    #[test]
    fn tag_charges_exclude_apostrophes_even_at_the_crossing() {
        for warm in [false, true] {
            let run = |text: &str| {
                run_with(
                    &[text],
                    &mut budget::Probe {
                        warm,
                        ..budget::Probe::default()
                    },
                )
            };
            for (size, work) in [(63, 4), (64, 4), (65, 5)] {
                let text = format!("namespace A\nattrs tags = [on: ['{}']]", "T".repeat(size));
                assert_eq!(run(&text).unwrap().budget.catalog, work);
            }
            let prefix = "'T',".repeat(4092);
            let name = "Z".repeat(64);
            let text = format!("namespace A\nattrs tags = [on: [{prefix}'{name}']]");
            assert_eq!(run(&text).unwrap().budget.catalog, 4096);
            let too_long = text.replace(&name, &format!("{name}Z"));
            let errors = run(&too_long).unwrap_err().language();
            assert_eq!(errors.issues.len(), 1);
            assert_eq!(errors.issues[0].code, "E_POLICY_ROOT_WORK");
            assert_eq!(spelling(&errors.issues[0].primary), format!("'{name}Z'"));
        }
    }

    #[test]
    fn grouped_hook_and_conditional_set_publish_together() {
        let std = "namespace std\n[terminal: true] pub @std::bus::message bus";
        let sets = "namespace std::bus\npub attrs Pending = [terminal: false]";
        let app = "namespace App\nuse std::bus::{message, Pending}\n[...Pending] @message Other\ninvariant i { obligation.active(Other::Pending) }";
        for text in [
            app.to_owned(),
            app.replace(
                "use std::bus::{message, Pending}",
                "use std::bus::message\nuse std::bus::Pending",
            ),
        ] {
            let checked = run(&[std, sets, &text]).unwrap();
            assert_eq!(checked.source.table.uses.len(), 2);
            assert_eq!(checked.source.table.shapes.len(), 2);
            assert_eq!(checked.budget.catalog, 6);
        }
        assert_eq!(
            codes(&[&std.replace("true", "false"), sets, app]),
            ["E_AMBIGUOUS_ROUTE"]
        );
    }

    #[test]
    fn replay_discovers_new_demands_only_for_successful_hooks() {
        let std = "namespace std\n[terminal: true] pub @std::bus::message props";
        let sets = "namespace std::props\npub attrs Pending = [pure]";
        let app = "namespace App\nuse std::props::{no_active_obligations, Pending}\n@std::bus::message Topic\ninvariant i { no_active_obligations([Topic::Pending]) }";
        let checked = run(&[std, sets, app]).unwrap();
        assert_eq!(checked.source.table.shapes.len(), 2);
        assert!(
            checked
                .source
                .references
                .iter()
                .any(|(id, r)| id.path == ["Topic", "Pending"]
                    && r.lookup.settled().unwrap().target.name() == "Pending")
        );
        let missing = app.replace("@std::bus", "[terminal: true] @std::bus");
        assert_eq!(codes(&[std, sets, &missing]), ["E_UNRESOLVED_SYMBOL"]);
        let failed = std.replace("true", "false");
        assert_eq!(codes(&[&failed, sets, &missing]), ["E_AMBIGUOUS_ROUTE"]);
    }

    #[test]
    fn repeated_group_prerequisites_are_indexed_once() {
        let n = 256;
        let aliases = (1..=n)
            .map(|i| format!("Pending as p{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let calls = "...p1(),".repeat(n);
        let text = format!(
            "namespace App\nuse Topic::{{{aliases}}}\n[terminal: true] @std::bus::message Topic\n[{calls}] @std::bus::message Other\ninvariant i {{ obligation.active(Other::Pending) }}"
        );
        let mut probe = budget::Probe::default();
        let err = run_with(&[SET, &text], &mut probe).unwrap_err().language();
        assert_eq!(err.issues.len(), 1);
        assert_eq!(err.issues[0].code, "E_DUPLICATE_ATTR");
        let work = probe.selection;
        assert_eq!(
            (work.edges, work.members, work.dependencies, work.calls),
            (1, n, n, n)
        );
        let bad = text.replacen("...p1(),", "...p1(stop: 1),", 1);
        assert_eq!(codes(&[SET, &bad]), ["E_ARGUMENT_TYPE"]);
    }

    #[test]
    fn shared_duplicate_definition_and_intermediate_links_are_retained_once() {
        use std::fmt::Write as _;
        let n = 128;
        let mut text = String::from(
            "namespace App\n[terminal: true] @std::bus::message Topic\nattrs base = [...Topic::Pending(), ...Topic::Pending()]\nattrs p0 = [...base]\n",
        );
        for i in 1..n {
            writeln!(text, "attrs p{i} = [...p{}]", i - 1).unwrap();
        }
        for i in 0..n {
            writeln!(text,"[...p{}] @std::bus::message M{i}\ninvariant i{i} {{ obligation.active(M{i}::Pending) }}",n-1).unwrap();
        }
        for inline in [false, true] {
            let src = if inline {
                text.replace(
                    "...Topic::Pending(), ...Topic::Pending()",
                    "terminal: true, terminal: false",
                )
            } else {
                text.clone()
            };
            let mut probe = budget::Probe::default();
            let errors = run_with(&[SET, &src], &mut probe).unwrap_err().language();
            assert_eq!(errors.issues.len(), 1);
            let issue = &errors.issues[0];
            assert_eq!(issue.code, "E_DUPLICATE_ATTR");
            assert_eq!(
                spelling(&issue.primary),
                if inline {
                    "terminal"
                } else {
                    "...Topic::Pending()"
                }
            );
            assert_eq!(issue.related.len(), if inline { 1 } else { 3 });
            assert_eq!(issue.related_sites().count(), 2 * n + issue.related.len());
            assert_eq!(issue.uses.as_ref().unwrap().1.len(), n + 1);
            let work = probe.selection;
            assert!(work.links <= 4 * n + 4);
            assert_eq!(work.dependencies, if inline { 0 } else { 2 });
            assert_eq!(work.edges, if inline { 0 } else { n });
            assert_eq!(work.calls, if inline { 0 } else { 2 });
        }
    }

    #[test]
    fn nested_selected_window_preserves_wrappers_past_literal_and_default() {
        for call in ["...wait(ms: 0)", "...wait()"] {
            let src = format!(
                "namespace App\nattrs wait(ms: Int = 0) = [replay_window_ms: ms]\nattrs mid = [{call}]\nattrs outer = [...mid]\n[signature: none, ...outer] @std::http::webhook Hook\nattrs check_it = [dispatch: Hook.verify_signature]"
            );
            let errors = run(&[&src]).unwrap_err().language();
            assert_eq!(errors.issues.len(), 1);
            let issue = &errors.issues[0];
            assert_eq!(issue.code, "E_ATTR_RANGE");
            assert_eq!(spelling(&issue.primary), "...outer");
            assert_eq!(
                issue.related_sites().map(spelling).collect::<Vec<_>>(),
                [
                    "Hook",
                    "replay_window_ms",
                    "ms",
                    call,
                    "0",
                    "ms: Int = 0",
                    "...mid"
                ]
            );
        }
    }

    #[test]
    fn blocked_webhook_selector_does_not_hide_unrelated_sibling_error() {
        for (supplied, other, code) in [
            ("signature: none", "replay_window_ms: 0", "E_ATTR_RANGE"),
            ("replay_window_ms: 1", "signature: 1", "E_ATTR_TYPE"),
        ] {
            let sets = format!("namespace Topic\npub attrs Pending = [{supplied}]");
            let app = format!(
                "namespace App\n@std::bus::message Topic\n[...Topic::Pending, {other}] @std::http::webhook Hook\nattrs chk = [dispatch: Hook.verify_signature]"
            );
            assert_eq!(codes(&[&sets, &app]), ["E_AMBIGUOUS_ROUTE", code]);
        }
    }

    #[test]
    fn later_depth_failure_outranks_earlier_root_work() {
        use std::fmt::Write as _;
        let mut src = String::from("namespace App\nattrs a0 = [pure]\nattrs z0 = [pure]\n");
        for i in 1..=32 {
            if i <= 11 {
                writeln!(src, "attrs a{i} = [...a{0}, ...a{0}]", i - 1).unwrap();
            }
            writeln!(src, "attrs z{i} = [...z{}]", i - 1).unwrap();
        }
        let mut probe = budget::Probe::default();
        let errors = run_with(&[&src], &mut probe).unwrap_err().language();
        assert!(
            probe
                .totals
                .roots
                .iter()
                .any(|(id, s)| id.owner.name() == "a11" && s.work == 4097)
        );
        assert_eq!(errors.issues[0].code, "E_POLICY_DEPTH");
        assert_eq!(spelling(&errors.issues[0].primary), "z0");
    }
    #[test]
    fn one_definition_error_across_hook_replay_passes() {
        let std = "namespace std
[terminal: true] pub @std::bus::message props";
        let sets = "namespace std::props
pub attrs Pending = [pure]";
        let app = "namespace App
use std::props::{no_active_obligations, Pending}
attrs bad = [terminal: true, terminal: false]
[...bad] @std::bus::message Early
[...bad] @std::bus::message Late
invariant i { no_active_obligations([Late::Pending]) }
invariant j { obligation.active(Early::Pending) }";
        let errors = run(&[std, sets, app]).unwrap_err().language();
        assert_eq!(errors.issues.len(), 1);
        assert_eq!(errors.issues[0].code, "E_DUPLICATE_ATTR");
        assert_eq!(
            errors.issues[0]
                .related_sites()
                .map(spelling)
                .collect::<Vec<_>>(),
            ["terminal", "...bad", "...bad"]
        );
    }
    #[test]
    fn duplicate_webhook_fields_keep_both_leaf_keys_at_the_same_spreads() {
        for (middle, call) in [
            ("", "...both, ...both"),
            ("attrs shared = [...both, ...both]", "...shared"),
        ] {
            let text = format!(
                "namespace App
attrs both = [signature: none, replay_window_ms: 10]
{middle}
[{call}] @std::http::webhook Hook
attrs chk = [dispatch: Hook.verify_signature]"
            );
            let errors = run(&[&text]).unwrap_err().language();
            assert_eq!(errors.issues.len(), 2);
            for (issue, key) in errors.issues.iter().zip(["signature", "replay_window_ms"]) {
                assert_eq!(issue.code, "E_DUPLICATE_ATTR");
                assert_eq!(spelling(&issue.primary), "...both");
                assert_eq!(
                    issue.related.iter().map(spelling).collect::<Vec<_>>(),
                    ["...both", key, key]
                );
                assert!(issue.primary.span.start > issue.related[0].span.start);
                assert_eq!(issue.uses.is_some(), !middle.is_empty());
            }
        }
    }

    const HOOK_OWNER: &str = "namespace std
[terminal: true] pub @std::bus::message props";
    const IMPORTS: [&str; 2] = [
        "use std::props::{no_active_obligations, Pending}",
        "use std::props::no_active_obligations
use std::props::Pending",
    ];

    #[test]
    fn replay_preserves_failed_arguments_when_a_hook_exposes_an_operand() {
        let sets = "namespace std::props
pub attrs Pending(x: Int) = [terminal: true]";
        for imports in IMPORTS {
            let app = format!(
                "namespace App
{imports}
[...Pending()] @std::bus::message Topic
invariant i {{ no_active_obligations([Topic::Pending]) }}"
            );
            assert_eq!(codes(&[HOOK_OWNER, sets, &app]), ["E_ARGUMENT_MISSING"]);
            let valid = app.replace("Pending()", "Pending(x: 1)");
            assert_eq!(codes(&[HOOK_OWNER, sets, &valid]), ["E_UNRESOLVED_SYMBOL"]);
        }
    }

    #[test]
    fn replay_preserves_ambiguous_spread_when_a_hook_exposes_an_operand() {
        let sets = "namespace std::props
pub attrs Pending = [pure]";
        let policy = "namespace Topic
pub attrs Pending = [terminal: true]";
        let nested = "namespace Other
pub obligation Pending";
        for imports in IMPORTS {
            let app = format!(
                "namespace App
{imports}
@std::bus::message Topic
[...Topic::Pending] @std::bus::message Other
invariant i {{ no_active_obligations([Other::Pending]) }}"
            );
            let errors = run(&[HOOK_OWNER, sets, &app, policy, nested])
                .unwrap_err()
                .language();
            assert_eq!(errors.issues.len(), 1);
            assert_eq!(errors.issues[0].code, "E_AMBIGUOUS_ROUTE");
            assert_eq!(spelling(&errors.issues[0].primary), "Topic::Pending");
            let valid = app.replace(
                "@std::bus::message Topic",
                "[terminal: true] @std::bus::message Topic",
            );
            let checked = run(&[HOOK_OWNER, sets, &valid, policy, nested]).unwrap();
            assert_eq!(checked.source.table.shapes.len(), 3);
        }
    }
}

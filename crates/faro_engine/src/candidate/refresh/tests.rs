use super::{cases::*, *};
use crate::candidate::{
    Assessment, ClaimRequest, ProofOptions, Scope, Selection, Validation, Verdict, analyze,
    fixtures::Temp,
};
use crate::catalog::snapshot::{Change, Source};
use std::fs;

fn loaded(sources: &[Source]) -> Snapshot {
    Snapshot::synthetic(sources).unwrap()
}
fn all(input: &Analysis) -> Inspection {
    input
        .inspect(&Scope::Full, &Selection::All, usize::MAX)
        .unwrap()
}
fn changes(input: &Analysis) -> Inspection {
    input
        .inspect(&Scope::Full, &Selection::Changes, usize::MAX)
        .unwrap()
}
fn checked(input: &Analysis, opts: ProofOptions) -> Assessment<'_> {
    let view = all(input);
    assert_eq!(
        view.status,
        Validation::Checked,
        "{:?}",
        view.details.diagnostics
    );
    input
        .assess(&Scope::Full, &ClaimRequest::All, opts)
        .unwrap()
}
fn evidence(proof: &Assessment<'_>) -> Inspection {
    proof
        .inspect(&Scope::Full, &Selection::All, usize::MAX)
        .unwrap()
}
fn variations(label: &str, inputs: &mut Inputs) {
    let ctx = &mut inputs.context;
    match label {
        "solver" => ctx.solver = "alternate",
        "solver-availability" => ctx.available = !ctx.available,
        "kernel" => ctx.kernel = "different checking code",
        "library" => ctx.library = "another library",
        "profile" => {
            let owner = inputs.model.available.first().unwrap().clone();
            ctx.profile = Some(verification::Profile {
                product: "offline".into(),
                version: "7".into(),
                implementation: "1".into(),
                semantics: "4".into(),
                capabilities: ["delivery".into()].into(),
                configuration: [("mode".into(), "strict".into())].into(),
                resource: owner.clone(),
                lowering: vec![owner],
            });
        }
        _ => {}
    }
}
/// Compare the complete private record independently of external projection.
pub(in crate::candidate) fn comparison(label: &str) {
    let pair = pair(label);
    let initial = loaded(&pair.before);
    let final_input = loaded(&pair.after);
    assert_eq!(
        initial.revision == final_input.revision,
        pair.same_source,
        "{label}"
    );
    let first = analyze(initial);
    let old = checked(&first, pair.old);
    let mut reversed = pair.after.clone();
    reversed.reverse();
    let last = analyze(loaded(&reversed));
    let cold = checked(&last, pair.new);
    let old_report = evidence(&old);
    if label == "inline-spread" {
        inline_pair(&first, &last, &old_report, &cold);
    }
    let old_keys = old.inputs.model.claims.clone();
    let old_inputs = old.inputs;
    let warm = first.refresh(Ok(final_input)).unwrap();
    let new = checked(&warm, pair.new);
    assert_eq!(all(&warm), all(&last), "{label}");
    let report = evidence(&new);
    assert_eq!(report, evidence(&cold), "{label}");
    assert_eq!(new.inputs, cold.inputs, "{label}");
    let delta = changes(&warm);
    let info = delta.details.refresh.unwrap();
    assert_eq!(info.same_source, Some(pair.same_source), "{label}");
    assert_eq!(info.same_ownership, Some(pair.same_ownership), "{label}");
    assert_eq!(info.same_model, Some(pair.same_model), "{label}");
    assert_eq!(
        old_inputs.model == new.inputs.model,
        pair.same_model,
        "{label}"
    );
    let mut current = new.inputs;
    variations(label, &mut current);
    assert_eq!(
        current == old_inputs,
        pair.same_model && !pair.same_source,
        "{label}"
    );
    for key in old_keys {
        let expected = pair.same_model && !pair.same_source
            || label == "default" && key.0.operation().name() == "OrderCreated";
        assert_eq!(
            old_inputs.equivalent(&current, &key),
            expected,
            "{label} {key:?}"
        );
    }
    if label == "profile" {
        let mut another = cold.inputs;
        variations(label, &mut another);
        assert_eq!(another, current);
        another
            .context
            .profile
            .as_mut()
            .unwrap()
            .semantics
            .push('2');
        assert_ne!(another, current);
    }
    if label == "state-budget" {
        assert!(
            old_report.details.coverage[0]
                .search
                .as_ref()
                .unwrap()
                .capped
        );
        assert!(!report.details.coverage[0].search.as_ref().unwrap().capped);
    }
    membership(label, &old_report, &report, &delta.details.impacts);
}
fn membership(label: &str, old_report: &Inspection, report: &Inspection, impacts: &[Impact]) {
    if label == "owner-switch" {
        let selected = |view: &Inspection| {
            view.details
                .dependencies
                .iter()
                .find(|r| r.target.path.last().is_some_and(|p| p.name == "Pending"))
                .unwrap()
                .target
                .clone()
        };
        let (a, b) = (selected(old_report), selected(report));
        assert_eq!(
            (a.namespace.as_str(), b.namespace.as_str()),
            ("App", "App::Topic")
        );
        assert_ne!(a, b);
    }
    if matches!(label, "terminal" | "webhook-removal") {
        let missing = if label == "terminal" {
            "Pending"
        } else {
            "verify_signature"
        };
        assert!(impacts.iter().any(|r| r.kind == ChangeKind::Removed
            && r.consumer.path.last().is_some_and(|p| p.name == missing)));
    }
}

#[test]
fn comparisons() {
    for label in [
        "inline-spread",
        "alias-only",
        "owner-switch",
        "header",
        "comments",
        "unicode",
        "path",
        "newline",
        "whitespace",
        "documentation",
        "selector",
        "default",
        "explicit3",
        "explicit6",
        "gate",
        "premise",
        "exclusion",
        "lock-order",
        "solver",
        "solver-availability",
        "kernel",
        "library",
        "profile",
        "membership",
        "options",
        "state-budget",
        "terminal",
        "webhook-removal",
        "evidence-only",
    ] {
        comparison(label);
    }
}

pub(in crate::candidate) fn bounds(input: &CheckedModel, name: &str, expected: i128) {
    use faro_syntax::syntax::ast::{
        BaseType, Expr, Literal, MachineMember, MachineTail, TransitionRhs,
    };
    let (id, product) = input
        .lowered
        .products
        .iter()
        .find(|(id, _)| id.name() == name)
        .unwrap();
    assert_eq!(
        input.effective.get(id).number("max_attempts"),
        Some(expected)
    );
    assert_eq!(product.attempts, expected);
    let MachineTail::Inline { members, .. } = &product.lifecycle.tail else {
        panic!()
    };
    let MachineMember::Counter(c) = &members[0] else {
        panic!()
    };
    let BaseType::Int(Some(limit)) = &c.ty.base else {
        panic!()
    };
    assert_eq!(limit.lo.as_deref(), Some("0"));
    assert_eq!(limit.hi, Some(expected.to_string()));
    let mut guards = 0;
    for member in members {
        if let MachineMember::Transition(t) = member
            && matches!(t.name.as_deref(), Some("t_nack" | "t_nack_cap"))
        {
            let TransitionRhs::Normal {
                guard: Some(Expr::Binary { right, .. }),
                ..
            } = &t.rhs
            else {
                panic!("{t:?}")
            };
            assert!(
                matches!(right.as_ref(),Expr::Literal(Literal::Int(n)) if *n==expected.to_string())
            );
            guards += 1;
        }
    }
    assert_eq!(guards, 2);
}
/// Exact two-file example and both consumer-specific contrasts.
pub(in crate::candidate) fn impact(label: &str) {
    let pair = pair("default");
    let before = analyze(loaded(&pair.before));
    let updated = before.refresh(Ok(loaded(&pair.after))).unwrap();
    let details = changes(&updated).details;
    let inherited = label == "inherited3-to4";
    let name = if inherited {
        "OrderUpdated"
    } else {
        "OrderCreated"
    };
    let rows = details
        .impacts
        .iter()
        .filter(|r| {
            r.definition
                .path
                .last()
                .is_some_and(|p| p.name == "reliable_events")
                && r.consumer.path.last().is_some_and(|p| p.name == name)
        })
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 1);
    let row = rows[0];
    assert_eq!(row.effective_changed, Some(inherited));
    assert_eq!(row.revisit, inherited);
    for links in [&row.before, &row.after] {
        assert_eq!(links.len(), 1, "{links:?}");
        assert_eq!(links[0].selected.is_empty(), !inherited);
        assert_eq!(links[0].skipped.is_empty(), inherited);
    }
    let old = analyze(loaded(&pair.before));
    bounds(
        old.result.as_ref().unwrap(),
        name,
        if inherited { 3 } else { 5 },
    );
    bounds(
        updated.result.as_ref().unwrap(),
        name,
        if inherited { 4 } else { 5 },
    );
    let unordered = old
        .refresh(Ok(loaded(&example(
            &POLICIES.replace("partition_fifo", "unordered"),
            &format!("{ORDERS}{UPDATED}"),
        ))))
        .unwrap();
    assert!(changes(&unordered).details.impacts.iter().any(|row| {
        row.definition
            .path
            .last()
            .is_some_and(|p| p.name == "ordered_events")
            && row.consumer.path.last().is_some_and(|p| p.name == name)
            && row.lost == ["fifo"]
    }));
}
#[test]
fn both_consumers_and_original_example() {
    let original = analyze(loaded(&example(POLICIES, ORDERS)));
    let proof = checked(&original, ProofOptions::default());
    let visible = evidence(&proof);
    assert_eq!(visible.details.expansion.unwrap().0, 37);
    assert_eq!(visible.verdict, Some(Verdict::Unknown));
    assert_eq!(
        visible
            .details
            .claims
            .iter()
            .filter(|c| c.verdict == Some(Verdict::Unknown))
            .count(),
        2
    );
    let broken = analyze(loaded(&example(
        POLICIES,
        &ORDERS.replace("attempts: 5", "attempts: 17"),
    )));
    assert_eq!(all(&broken).details.diagnostics[0].code, "E_ATTR_RANGE");
    impact("explicit5");
    impact("inherited3-to4");
}

#[test]
fn refresh_consumes_success_and_reparses_only_changed_sources() {
    let temp = Temp::new();
    let dir = temp.dir.join(".faro");
    fs::write(dir.join("app.faro"), "namespace App lock busy").unwrap();
    fs::write(dir.join("b.faro"), "namespace B").unwrap();
    let disk = Snapshot::load(&temp.dir).unwrap();
    let successful = || {
        let input = analyze(disk.clone());
        assert_eq!(
            evidence(&checked(&input, ProofOptions::default())).verdict,
            Some(Verdict::Unknown)
        );
        input
    };
    let resident = successful();
    let next = resident.refresh(disk.with_changes(&[])).unwrap();
    let report = changes(&next).details.refresh.unwrap();
    assert_eq!(report.parses, Some((2, 0)));
    assert_eq!(report.same_source, Some(false));
    let changed = Change::Put(source(".faro/b.faro", "namespace B // Δ"));
    let overlay = disk.with_changes(&[changed]).unwrap();
    let next = next.refresh(Ok(overlay.clone())).unwrap();
    assert_eq!(changes(&next).details.refresh.unwrap().parses, Some((1, 1)));
    let broken = next
        .refresh(
            overlay.with_changes(&[Change::Put(source(".faro/b.faro", "faro 0.2 namespace B"))]),
        )
        .unwrap();
    assert!(broken.update.is_none());
    let repaired = broken.refresh(Ok(disk.clone())).unwrap();
    assert_eq!(all(&repaired), all(&successful()));
    let mut slot = Some(repaired);
    let manifest = temp.dir.join("faro.toml");
    let original = fs::read_to_string(&manifest).unwrap();
    fs::remove_file(&manifest).unwrap();
    assert_eq!(
        slot.take().unwrap().refresh(disk.with_changes(&[])).err(),
        Some(LoadError::Missing)
    );
    assert!(slot.is_none());
    fs::write(&manifest, original).unwrap();
    slot = Some(successful());
    fs::rename(&dir, temp.dir.join("safe")).unwrap();
    fs::write(&dir, "not a directory").unwrap();
    assert!(
        slot.take()
            .unwrap()
            .refresh(disk.with_changes(&[]))
            .is_err()
    );
    assert!(slot.is_none());
}

#[test]
fn forwarding_bypasses_the_inner_default_for_both_receivers() {
    let a=POLICIES.replace("pub attrs reliable_events(attempts: Int = 3)", "pub attrs retry_budget(attempts: Int = 3) = [max_attempts: attempts]\n\npub attrs reliable_events(attempts: Int = 5)")
        .replace("  max_attempts: attempts,", "  ...retry_budget(attempts: attempts),");
    let b = format!("{ORDERS}{UPDATED}");
    let before = analyze(loaded(&example(&a, &b)));
    let after = before
        .refresh(Ok(loaded(&example(&a.replace("Int = 3", "Int = 4"), &b))))
        .unwrap();
    let result = changes(&after);
    assert_eq!(result.details.refresh.unwrap().same_model, Some(true));
    for name in ["OrderCreated", "OrderUpdated"] {
        let row = result
            .details
            .impacts
            .iter()
            .find(|r| {
                r.definition
                    .path
                    .last()
                    .is_some_and(|p| p.name == "retry_budget")
                    && r.consumer.path.last().is_some_and(|p| p.name == name)
            })
            .unwrap();
        assert_eq!(row.effective_changed, Some(false));
        assert!(!row.revisit);
        assert!(
            row.before
                .iter()
                .any(|a| a.skipped.iter().any(|s| s == "attempts"))
        );
        bounds(after.result.as_ref().unwrap(), name, 5);
    }
}

#[test]
fn callers_cannot_bind_to_removed_products() {
    for (label, call) in [
        ("terminal", "OrderCreated.dead_letter()"),
        (
            "webhook-removal",
            "Paid.verify_signature(payload:1) catch {'ReplayWindowExpired'=>return ok()}",
        ),
    ] {
        let mut p = pair(label);
        let suffix =
            format!("\ncomponent c {{port run()}} flow f for c.run {{steps {{s:{call}}}}}");
        p.before.last_mut().unwrap().text.push_str(&suffix);
        p.after.last_mut().unwrap().text.push_str(&suffix);
        let before = analyze(loaded(&p.before));
        let _ = checked(&before, p.old);
        let after = before.refresh(Ok(loaded(&p.after))).unwrap();
        assert!(after.update.is_none());
        let installed = all(&after);
        assert_eq!(
            installed.details.diagnostics[0].code, "E_UNRESOLVED_SYMBOL",
            "{label}"
        );
        assert_eq!(installed, all(&analyze(loaded(&p.after))));
        assert!(
            after
                .assess(&Scope::Full, &ClaimRequest::All, p.new)
                .is_err()
        );
    }
}

#[test]
fn compared_owners_are_visible_in_both_revisions_or_neither() {
    let project = |left: &str, right: &str| {
        let old = analyze(loaded(&app(left)));
        let new = old.refresh(Ok(loaded(&app(right)))).unwrap();
        assert!(
            changes(&new).details.impacts.iter().any(|r| r
                .consumer
                .path
                .last()
                .is_some_and(|p| p.name == "secret"))
        );
        let view = new
            .inspect(&Scope::Public, &Selection::Changes, usize::MAX)
            .unwrap();
        assert!(view.restricted);
        assert!(!format!("{view:?}").contains("secret"));
        assert!(
            view.details.impacts.iter().any(|r| r
                .consumer
                .path
                .last()
                .is_some_and(|p| p.name == "shared"))
        );
        let limited = new
            .assess(&Scope::Public, &ClaimRequest::All, ProofOptions::default())
            .unwrap();
        let recovered = limited
            .inspect(&Scope::Full, &Selection::Changes, usize::MAX)
            .unwrap();
        assert_eq!(view.details, recovered.details);
        view
    };
    let a = "namespace App pub lock secret pub lock shared";
    let b = "namespace App lock secret [rank:2] pub lock shared";
    let c = "namespace App lock secret [rank:2] pub lock shared lock secret2";
    assert_eq!(project(a, b), project(a, c));
    project(b, a);
}

fn inline_pair(first: &Analysis, last: &Analysis, old_report: &Inspection, cold: &Assessment<'_>) {
    for input in [first, last] {
        let model = input.result.as_ref().unwrap();
        bounds(model, "OrderCreated", 5);
        let id = model
            .lowered
            .products
            .keys()
            .find(|id| id.name() == "OrderCreated")
            .unwrap();
        let fields = model.effective.get(id);
        let Some(crate::candidate::destination::Data::Projection(group)) = fields.values.get("per")
        else {
            panic!()
        };
        assert_eq!(group.fields.last().unwrap().name(), "order_id");
        assert_eq!(
            model.effective.expand(id, fields.values.get("relaxed_by"))[0].name(),
            "broker_durable"
        );
    }
    let guarantees = |v: &Inspection| {
        v.details
            .claims
            .iter()
            .map(|c| (c.kind, c.verdict))
            .collect::<Vec<_>>()
    };
    let expected = vec![
        ("delivery", Some(Verdict::Unknown)),
        ("fifo", Some(Verdict::Unknown)),
        ("unenforced", None),
    ];
    assert_eq!(guarantees(old_report), expected);
    assert_eq!(guarantees(&evidence(cold)), expected);
}

fn impact_name(id: &Identity) -> &str {
    id.path.last().map_or("", |o| o.name.as_str())
}

#[test]
fn separate_catalogs_cannot_reauthorize_the_previous_source() {
    let old = Temp::new();
    let new = Temp::new();
    fs::write(
        old.dir.join(".faro/app.faro"),
        "namespace App lock prior_secret",
    )
    .unwrap();
    fs::write(
        new.dir.join(".faro/app.faro"),
        "namespace App lock next_secret",
    )
    .unwrap();
    let resident = analyze(Snapshot::load(&old.dir).unwrap())
        .refresh(Snapshot::load(&new.dir))
        .unwrap();
    for scope in [Scope::Full, Scope::Local("App".into()), Scope::Public] {
        let v = resident
            .inspect(&scope, &Selection::Changes, usize::MAX)
            .unwrap();
        assert!(v.restricted);
        assert!(v.details.impacts.is_empty());
        assert!(!format!("{v:?}").contains("prior_secret"));
        let info = v.details.refresh.unwrap();
        assert_eq!(info.parses, (scope == Scope::Full).then_some((0, 1)));
        assert_eq!(
            (info.same_source, info.same_model, info.same_ownership),
            (None, None, None)
        );
    }
}

#[test]
fn premise_text_requires_review_across_inherited_and_explicit_references() {
    let text = r#"namespace App
relaxations {
 /// Historical description
 r:"Old premise."
}
component c { [relaxed_by:[...local]] port run() port work() port start() }
flow inherited for c.run {steps {s:c.work()}}
flow explicit for c.start {concurrency {relaxed_by:[r]} steps {s:c.work()}}"#;
    let original = analyze(loaded(&app(text)));
    let proof = checked(&original, ProofOptions::default());
    let old = proof.inputs;
    let updated = original
        .refresh(Ok(loaded(&app(&text
            .replace("Old premise.", "New premise.")
            .replace("Historical", "Current")))))
        .unwrap();
    let report = changes(&updated);
    let summary = report.details.refresh.unwrap();
    assert_eq!(summary.same_ownership, Some(false));
    assert_eq!(summary.same_model, Some(true));
    let now = checked(&updated, ProofOptions::default());
    assert_eq!(old, now.inputs);
    let meta = &all(&updated).details.premises[0];
    assert_eq!(meta.rationale, "New premise.");
    assert!(meta.description.as_ref().unwrap().contains("Current"));
    for name in ["r", "inherited", "explicit"] {
        assert!(
            report
                .details
                .impacts
                .iter()
                .any(|r| impact_name(&r.definition) == "r"
                    && impact_name(&r.consumer) == name
                    && r.review
                    && !r.revisit),
            "{name}"
        );
    }
    let public = updated
        .inspect(&Scope::Public, &Selection::All, usize::MAX)
        .unwrap();
    assert!(public.details.premises.is_empty());
    assert!(!format!("{public:?}").contains("New premise."));
}

#[test]
fn optional_generator_parentheses_have_no_execution_cost() {
    let initial = pair("inline-spread").after;
    let mut next = initial.clone();
    next[1].text = next[1]
        .text
        .replace("@message OrderCreated {", "@message OrderCreated() {");
    let input = analyze(loaded(&initial));
    let proof = checked(&input, ProofOptions::default());
    let before = proof.inputs;
    let current = input.refresh(Ok(loaded(&next))).unwrap();
    let info = changes(&current).details.refresh.unwrap();
    assert_eq!(info.same_model, Some(true));
    assert_eq!(info.same_ownership, Some(false));
    assert_eq!(before, checked(&current, ProofOptions::default()).inputs);
    let invalid = analyze(loaded(&app(
        "namespace App component c {port run() port work()} flow f for c.run {steps {s:c.work}}",
    )));
    assert!(matches!(
        invalid.result,
        Err(crate::candidate::CheckFailure::Language(_))
    ));
}

#[test]
fn joining_routes_and_unselected_peers_remain_impacts() {
    let source = "namespace App struct Root { x:Int } struct Left { base:Root } struct Right { base:Root } struct Join { left:Left right:Right } struct Outer { both:Join }";
    let initial = analyze(loaded(&app(source)));
    let current = initial
        .refresh(Ok(loaded(&app(&source.replace("x:Int", "x:Bool")))))
        .unwrap();
    let details = changes(&current).details;
    let effect = |name: &str| {
        details
            .impacts
            .iter()
            .find(|r| impact_name(&r.definition) == "Root" && impact_name(&r.consumer) == name)
            .unwrap_or_else(|| {
                panic!(
                    "{name} {:?}",
                    details
                        .impacts
                        .iter()
                        .map(|r| (impact_name(&r.definition), impact_name(&r.consumer)))
                        .collect::<Vec<_>>()
                )
            })
    };
    let join = effect("Join");
    for links in [&join.before, &join.after] {
        let mut names = links
            .iter()
            .filter_map(|l| l.upstream.as_ref().map(impact_name))
            .collect::<Vec<_>>();
        names.sort_unstable();
        assert_eq!(names, ["left", "right"]);
    }
    for (consumer, upstream) in [
        ("Outer", "both"),
        ("both", "Join"),
        ("left", "Left"),
        ("right", "Right"),
    ] {
        let row = effect(consumer);
        for links in [&row.before, &row.after] {
            assert!(links.iter().any(|l| {
                l.upstream
                    .as_ref()
                    .is_some_and(|id| impact_name(id) == upstream)
            }));
        }
    }
    let pair = pair("membership");
    for (a, b) in [(&pair.before, &pair.after), (&pair.after, &pair.before)] {
        let current = analyze(loaded(a)).refresh(Ok(loaded(b))).unwrap();
        let delta = changes(&current);
        let row = delta
            .details
            .impacts
            .iter()
            .find(|r| impact_name(&r.definition) == "g" && impact_name(&r.consumer) == "f")
            .unwrap();
        assert!(row.revisit && row.membership_changed);
        assert!(
            row.before
                .iter()
                .chain(&row.after)
                .any(|l| l.kind == "available peer")
        );
    }
}

#[test]
fn synthetic_and_manifest_versions_disclose_only_authorized_selectors() {
    let tmp = Temp::new();
    let file = tmp.dir.join(".faro/app.faro");
    let invalid = "faro 0.4\nnamespace App";
    fs::write(&file, invalid).unwrap();
    let disk = Snapshot::load(&tmp.dir).unwrap();
    for (input, synthetic) in [
        (loaded(&app(invalid)), true),
        (disk.clone(), false),
        (disk.with_changes(&[]).unwrap(), false),
    ] {
        let bad = analyze(input);
        let full = all(&bad);
        assert_eq!(full.synthetic_versions, synthetic);
        let msg = &full.details.diagnostics[0].message;
        assert!(msg.contains("0.3") && msg.contains("0.4"), "{msg}");
        assert!(
            !format!(
                "{:?}",
                bad.inspect(&Scope::Public, &Selection::All, usize::MAX)
                    .unwrap()
            )
            .contains("0.4")
        );
    }
    let manifest = tmp.dir.join("faro.toml");
    let original = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, original.replace("0.3", "0.2")).unwrap();
    let v = all(&analyze(Snapshot::load(&tmp.dir).unwrap()));
    assert_eq!(v.details.diagnostics.len(), 2);
    assert!(
        v.details
            .diagnostics
            .iter()
            .all(|d| d.message.contains("0.2") && d.message.contains("0.3"))
    );
}

fn scoped_comparison(a: &Analysis, b: &Analysis, scope: &Scope) -> Inspection {
    use crate::candidate::RequestError;
    let compare = |read: &dyn Fn(usize) -> Result<Inspection, RequestError>,
                   other: &dyn Fn(usize) -> Result<Inspection, RequestError>| {
        let v = read(usize::MAX).unwrap();
        assert_eq!(v.status, Validation::Checked);
        assert!(v.restricted && !v.truncated);
        assert_eq!(read(v.summary_cost - 1).unwrap_err().code, "E_BUDGET");
        assert!(read(v.summary_cost).unwrap().truncated);
        assert!(read(v.cost - 1).unwrap().truncated);
        assert_eq!(read(v.cost).unwrap(), v);
        for n in [
            0,
            v.summary_cost - 1,
            v.summary_cost,
            v.cost - 1,
            v.cost,
            usize::MAX,
        ] {
            assert_eq!(read(n), other(n), "{scope:?} {n}");
        }
        v
    };
    let v = compare(&|n| a.inspect(scope, &Selection::Changes, n), &|n| {
        b.inspect(scope, &Selection::Changes, n)
    });
    let [left, right] = [a, b].map(|input| {
        input
            .assess(scope, &ClaimRequest::All, ProofOptions::default())
            .unwrap()
    });
    for reader in [scope, &Scope::Full] {
        let proof = compare(&|n| left.inspect(reader, &Selection::Changes, n), &|n| {
            right.inspect(reader, &Selection::Changes, n)
        });
        assert_eq!(proof.details, v.details);
    }
    v
}

fn refreshed_sources(old: &[Source], new: &[Source]) -> Analysis {
    let a = analyze(loaded(old));
    let _ = a.result.as_ref().unwrap();
    let b = a.refresh(Ok(loaded(new))).unwrap();
    let _ = b.result.as_ref().unwrap();
    b
}

#[test]
fn scoped_impacts_ignore_unselected_peer_and_global_claim_changes() {
    const TEXT: &str = "namespace App pub component c {pub port run() pub port work()}\n/// Old prose\npub flow f for c.run { concurrency {max_actors:1} steps {s:c.work()} }";
    let project = |body: &str, count: usize| {
        let mut files = app(body);
        for i in 0..count {
            files.push(source(&format!("peer{i}.faro"), &format!("namespace Peer{i} component worker {{port run() port tick()}} flow g for worker.run {{steps {{s:worker.tick()}}}}")));
        }
        files
    };
    for prose in [false, true] {
        let next = if prose {
            TEXT.replace("Old", "New")
        } else {
            TEXT.replace("actors:1", "actors:2")
        };
        for (left, right) in [(TEXT, next.as_str()), (next.as_str(), TEXT)] {
            let baseline = refreshed_sources(&project(left, 0), &project(right, 0));
            for (prior, current) in [(0, 1), (2, 0), (1, 1), (1, 3), (3, 1)] {
                let mixed = refreshed_sources(&project(left, prior), &project(right, current));
                let whole = changes(&mixed);
                let actor = whole
                    .details
                    .impacts
                    .iter()
                    .find(|r| impact_name(&r.definition) == "f" && r.consumer == r.definition)
                    .unwrap();
                assert_eq!(actor.membership_changed, prior != current);
                assert_eq!(actor.revisit, !prose || prior != current);
                for scope in [
                    Scope::Public,
                    Scope::Local("Other".into()),
                    Scope::Local("App".into()),
                ] {
                    let view = scoped_comparison(&baseline, &mixed, &scope);
                    let [row] = &view.details.impacts[..] else {
                        panic!("{view:?}")
                    };
                    assert_eq!(impact_name(&row.consumer), "f");
                    assert!(
                        !row.membership_changed && row.gained.is_empty() && row.lost.is_empty()
                    );
                    assert_eq!(row.revisit, !prose);
                    assert_eq!(row.effective_changed, (!prose).then_some(true));
                }
            }
        }
    }
}

#[test]
fn scoped_parent_does_not_inherit_private_children() {
    let files = |body: &str, rank| {
        app(&format!(
            "namespace App pub component c {{ pub port api() {body} }} [rank:{rank}] pub lock shared"
        ))
    };
    for (old, new) in [
        ("port secret()", "port renamed()"),
        ("port renamed()", "port secret()"),
        ("port secret()", "port renamed() port another()"),
        ("port secret() port another()", "port renamed()"),
    ] {
        for rank in [2, 3] {
            let before = files(old, 2);
            let mixed = refreshed_sources(&before, &files(new, rank));
            let full = changes(&mixed);
            assert!(
                full.details
                    .impacts
                    .iter()
                    .any(|r| impact_name(&r.consumer) == "c"
                        && r.consumer == r.definition
                        && r.effective_changed == Some(true))
            );
            assert!(
                full.details
                    .impacts
                    .iter()
                    .any(|r| r.kind == ChangeKind::Removed)
            );
            assert!(
                full.details
                    .impacts
                    .iter()
                    .any(|r| r.kind == ChangeKind::Added)
            );
            for text in [old.to_owned(), format!("{old} // comment\n")] {
                let control = refreshed_sources(&before, &files(&text, rank));
                for scope in [
                    Scope::Public,
                    Scope::Local("Other".into()),
                    Scope::Local("App".into()),
                ] {
                    let v = scoped_comparison(&control, &mixed, &scope);
                    assert_eq!(v.details.impacts.len(), usize::from(rank == 3));
                    for row in &v.details.impacts {
                        assert_eq!(impact_name(&row.definition), "shared");
                        assert!(row.revisit && row.effective_changed == Some(true));
                    }
                }
            }
        }
    }
}

#[test]
fn solver_identity_is_independent_of_fresh_missing_evidence() {
    use crate::{
        candidate::evidence,
        check::smt_solver::{NullSolver, SmtResult, SmtSolver},
    };
    struct Missing(usize);
    impl SmtSolver for Missing {
        fn name(&self) -> &'static str {
            NullSolver.name()
        }
        fn check_script(&mut self, script: &str) -> SmtResult {
            assert!(script.contains("(assert "));
            self.0 += 1;
            NullSolver.check_script(script)
        }
    }
    let input = analyze(loaded(&app(
        "namespace App component svc { port take(x:Int(0..1)) { returns { ok:Int(0..1) } ensures: result == input.x } }",
    )));
    let model = input.result.as_ref().unwrap();
    let mut solver = Missing(0);
    let mut run = || {
        let raw = evidence::assess(model, None, ProofOptions::default(), &mut solver);
        let request = ClaimRequest::All;
        let targets = std::collections::BTreeSet::new();
        let inputs = Inputs::capture(&raw, &request, &targets, solver.name(), None);
        let proof = Assessment {
            raw,
            inputs,
            request,
            targets,
            update: None,
            ceiling: Scope::Full,
            solver: solver.name(),
        };
        let v = evidence(&proof);
        assert_eq!(v.verdict, Some(Verdict::Unknown));
        assert_eq!(v.reasons, ["missing_evidence"]);
        assert!(
            v.details.claims[0]
                .reasons
                .iter()
                .any(|r| r.dimension == Some("solver"))
        );
        let config = v.details.configuration.unwrap();
        assert!(
            config.inputs_complete && config.solver == "none" && config.solver_version.is_none()
        );
        proof.inputs
    };
    let absent = run();
    let mut other = run();
    assert_eq!(solver.0, 2);
    let key = absent.model.claims.first().unwrap();
    assert!(absent.complete() && absent.equivalent(&other, key));
    other.context.available = true;
    other.context.solver = "present";
    assert!(!other.complete());
    assert!(!other.equivalent(&other, key));
    assert_ne!(absent, other);
    other.context.solver_version = Some("1.2.3".into());
    assert!(other.complete() && other.equivalent(&other, key));
    assert!(!absent.equivalent(&other, key));
    assert!(!other.equivalent(&absent, key));
}

#[test]
fn scoped_consumer_paths_require_both_container_chains() {
    let files = |rank, visibility: &str, member: &str| {
        app(&format!(
            "namespace App [rank:{rank}] pub lock shared pub component c {{ [acquires:[shared]] {visibility} port api() {member} }}"
        ))
    };
    for (old, new) in [("pub", "pub"), ("pub", ""), ("", "pub")] {
        let start = files(2, old, "port hidden()");
        let control = refreshed_sources(&start, &files(3, new, "port hidden()"));
        let mixed = refreshed_sources(&start, &files(3, new, "port renamed() port hidden2()"));
        let has_route = |v: &Inspection| {
            v.details.impacts.iter().any(|r| {
                impact_name(&r.definition) == "shared"
                    && impact_name(&r.consumer) == "c"
                    && [&r.before, &r.after].iter().all(|links| {
                        links.iter().any(|l| {
                            l.upstream
                                .as_ref()
                                .is_some_and(|id| impact_name(id) == "api")
                        })
                    })
            })
        };
        assert!(has_route(&changes(&mixed)));
        for scope in [
            Scope::Public,
            Scope::Local("Other".into()),
            Scope::Local("App".into()),
        ] {
            let view = scoped_comparison(&control, &mixed, &scope);
            let visible = old == new || matches!(&scope, Scope::Local(ns) if ns=="App");
            assert_eq!(has_route(&view), visible, "{view:?}");
            assert_eq!(format!("{view:?}").contains("\"api\""), visible);
        }
    }
}

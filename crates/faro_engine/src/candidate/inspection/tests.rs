use super::*;
use crate::{
    candidate::analyze,
    catalog::snapshot::{Snapshot, Source},
};

fn catalog(a: &str, b: &str) -> Analysis {
    analyze(snapshot(a, b))
}
fn snapshot(a: &str, b: &str) -> Snapshot {
    let source = |ns: &str, body: &str| Source {
        path: format!("{}.faro", ns.to_lowercase()),
        text: format!("namespace {ns}\n{body}"),
    };
    Snapshot::synthetic(&[source("A", a), source("B", b)]).unwrap()
}
fn inspect(input: &Analysis, scope: &Scope) -> Inspection {
    input.inspect(scope, &Selection::All, usize::MAX).unwrap()
}
fn work() -> (usize, usize, usize) {
    (LOOKUPS.replace(0), COMPILES.replace(0), EXPLORES.replace(0))
}
const A: &str =
    "pub attrs serialized = [...guarded]\nattrs guarded = [atomic: lock(gate)]\npub lock gate";
const B: &str =
    "use A::serialized as protected_write\ncomponent ledger { [...protected_write] port write() }";
const FLOW: &str = "component c {port run() port work()} invariant bad {false} [enforces:[bad]] flow f for c.run {steps {s:c.work()}}";
#[test]
fn public_wrapper_withholds_private_origins_and_orders_cost_after_projection() {
    let input = catalog(A, B);
    let local = Scope::Local("B".into());
    let full = inspect(&input, &Scope::Full);
    assert_eq!(full.status, Validation::Checked, "{full:?}");
    assert!(!full.restricted);
    let find = |view: &Inspection| {
        view.details
            .settings
            .iter()
            .find(|f| f.key == "atomic" && f.owner.namespace == "B")
            .cloned()
            .unwrap()
    };
    let setting = find(&full);
    assert!(
        setting
            .chain
            .iter()
            .any(|o| o.spelling.as_deref() == Some("guarded"))
    );
    assert_eq!(setting.resources[0].namespace, "A");
    let projected = inspect(&input, &local);
    let public = find(&projected);
    assert!(projected.restricted && public.restricted);
    assert_eq!(setting.resources, public.resources);
    assert!(!format!("{projected:?}").contains("guarded"));
    assert!(
        public
            .chain
            .iter()
            .any(|o| o.owner.path.last().unwrap().name == "serialized" && o.site.is_none())
    );
    let boundary = input
        .inspect(&Scope::Full, &Selection::Boundary("A".into()), usize::MAX)
        .unwrap();
    assert!(boundary.restricted);
    let printed = format!("{boundary:?}");
    for hidden in ["guarded", "ledger", "protected_write", "a.faro", "b.faro"] {
        assert!(!printed.contains(hidden), "{printed}");
    }
    assert!(printed.contains("gate") && printed.contains("serialized"));
    let more = A
        .replace("...guarded", "...extra")
        .replace("attrs guarded", "attrs extra = [...guarded]\nattrs guarded");
    let other = catalog(&more, B);
    assert_eq!(projected, inspect(&other, &local));
    for (view, scope) in [(projected, local), (full, Scope::Full)] {
        let fit = input
            .inspect(&scope, &Selection::All, view.summary_cost)
            .unwrap();
        assert_eq!(fit.details, Details::default());
        assert_eq!(fit.restricted, view.restricted);
        assert!(fit.truncated && !view.truncated);
        assert_eq!(
            input
                .inspect(&scope, &Selection::All, view.summary_cost - 1)
                .unwrap_err()
                .code,
            "E_BUDGET"
        );
        assert_eq!(
            input.inspect(&scope, &Selection::All, view.cost).unwrap(),
            view
        );
    }
}
#[test]
fn duplicate_keeps_visible_application_context_without_private_sites() {
    let input = catalog(
        A,
        &B.replace("...protected_write", "...protected_write, atomic: none"),
    );
    let full = inspect(&input, &Scope::Full);
    let local = inspect(&input, &Scope::Local("B".into()));
    assert_eq!(full.details.diagnostics[0].producers.len(), 2);
    let duplicate = &local.details.diagnostics[0];
    assert_eq!(duplicate.code, "E_DUPLICATE_ATTR");
    assert_eq!(duplicate.primary.as_ref().unwrap().path, "b.faro");
    assert_eq!(duplicate.producers.len(), 2);
    let printed = format!("{local:?}");
    assert!(printed.contains("serialized") && duplicate.restricted);
    assert!(!printed.contains("guarded") && !printed.contains("a.faro"));
}

#[test]
fn authorize_all_namespaces_before_any_lookup_or_work() {
    let local = Scope::Local("B".into());
    let _ = work();
    for body in ["lock secret", "lock other", "[ broken"] {
        let input = catalog(body, FLOW);
        for binding in ["A", "B"] {
            let probes = vec![Probe::new("B", "f"), Probe::new(binding, "A::secret")];
            for request in [
                ClaimRequest::Targets(probes.clone()),
                ClaimRequest::Claims(probes.clone()),
            ] {
                let options = ProofOptions {
                    max_states: 0,
                    ..ProofOptions::default()
                };
                assert_eq!(
                    input.assess(&local, &request, options).err(),
                    Some(UNRESOLVED)
                );
                let expected = if binding == "A" || body == "[ broken" {
                    0
                } else {
                    2
                };
                assert_eq!(work(), (expected, 0, 0));
                for budget in [0, usize::MAX] {
                    assert_eq!(
                        input.inspect(&local, &Selection::Targets(probes.clone()), budget),
                        Err(UNRESOLVED)
                    );
                    assert_eq!(work(), (expected, 0, 0));
                }
            }
        }
    }
}

#[test]
fn ceiling_survives_wider_view_and_budget_does_not_run_proofs() {
    let local = Scope::Local("B".into());
    let input = catalog("lock secret", FLOW);
    let _ = work();
    let proof = input
        .assess(
            &local,
            &ClaimRequest::Claims(vec![Probe::new("B", "f")]),
            ProofOptions::default(),
        )
        .unwrap();
    let (lookups, compiles, explores) = work();
    assert_eq!(lookups, 1);
    assert!(compiles > 0 && explores > 0);
    let view = proof
        .inspect(&Scope::Full, &Selection::All, usize::MAX)
        .unwrap();
    assert!(!format!("{view:?}").contains("secret"));
    assert_eq!(view.verdict, Some(Verdict::Violated));
    assert!(view.presence.violations);
    assert!(view.details.claims.iter().any(|c| !c.witnesses.is_empty()));
    assert_eq!(
        proof.inspect(
            &Scope::Full,
            &Selection::Targets(vec![Probe::new("A", "secret")]),
            usize::MAX
        ),
        Err(UNRESOLVED)
    );
    let clipped = proof
        .inspect(&Scope::Full, &Selection::All, view.summary_cost)
        .unwrap();
    assert_eq!(clipped.verdict, view.verdict);
    assert_eq!(work(), (0, 0, 0));
    let proof = input
        .assess(&Scope::Full, &ClaimRequest::All, ProofOptions::default())
        .unwrap();
    let full = proof
        .inspect(&Scope::Full, &Selection::All, usize::MAX)
        .unwrap();
    let search = full.details.coverage[0].search.as_ref().unwrap();
    assert!(search.visited > 0 && search.frontier > 0);
    let empty = input
        .assess(
            &Scope::Full,
            &ClaimRequest::Targets(vec![Probe::new("A", "secret")]),
            ProofOptions::default(),
        )
        .unwrap();
    let empty = empty
        .inspect(&Scope::Public, &Selection::All, usize::MAX)
        .unwrap();
    assert_eq!(empty.verdict, Some(Verdict::Unknown));
    assert_eq!(empty.reasons, ["no_claims"]);
}

#[test]
fn inherited_contribution_is_not_a_lookup_grant() {
    let gateway = r#"relaxations {
 pub clock_ok: "clock"
 pub link_ok: "link"
 audit_ok: "audit"
}
pub component sender {
 [relaxed_by: [...local], without_relaxations: [clock_ok]]
 pub port submit(id: Uuid)
}"#;
    let billing = r#"import A as G
relaxations {clock_ok: "clock"}
attrs local = [max_actors: 1]
component ledger {
 [relaxed_by: [G::clock_ok]]
 port record(id: Uuid)
}
flow submit_bill for G::sender.submit {
 concurrency { ...local, }
 steps { record_bill: ledger.record(id: input.id) return ok() }
}"#;
    let scope = Scope::Local("B".into());
    let input = catalog(gateway, billing);
    let view = inspect(&input, &scope);
    assert_eq!(view.status, Validation::Checked, "{view:?}");
    let active = view
        .details
        .activation
        .iter()
        .find(|f| f.field == "active")
        .unwrap();
    assert!(active.restricted);
    assert!(!format!("{view:?}").contains("audit_ok"));
    let names = active
        .premises
        .iter()
        .map(|id| (id.namespace.as_str(), id.path.last().unwrap().name.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(names, [("A", "link_ok"), ("B", "clock_ok")]);
    let guess = billing.replace("...local,", "...local, relaxed_by:[G::audit_ok]");
    let denied = inspect(&catalog(gateway, &guess), &scope);
    let absent = inspect(
        &catalog(&gateway.replace("audit_ok", "other_ok"), &guess),
        &scope,
    );
    assert_eq!(denied, absent);
    assert!(!denied.restricted);
    assert_eq!(denied.details.diagnostics.len(), 1);
    let row = &denied.details.diagnostics[0];
    assert_eq!(row.code, UNRESOLVED.code);
    assert_eq!(row.message, UNRESOLVED.message);
    assert!(row.primary.is_some() && row.related.is_empty());
}

#[test]
fn proof_view_preserves_aggregate_without_private_counts() {
    let hidden = FLOW
        .replace("component c", "pub component c")
        .replace("flow f", "pub flow f");
    let extra = hidden
        .replace("invariant bad", "invariant another {false} invariant bad")
        .replace("enforces:[bad]", "enforces:[bad,another]");
    for request in [
        ClaimRequest::All,
        ClaimRequest::Targets(vec![Probe::new("B", "A::f")]),
        ClaimRequest::Claims(vec![Probe::new("B", "A::f")]),
    ] {
        let project = |source: &str| {
            let input = catalog(source, "lock visible");
            assert_eq!(
                input.status().expect("unexpected refusal"),
                crate::candidate::Status::Checked,
                "{:?}",
                inspect(&input, &Scope::Full)
            );
            let proof = input
                .assess(&Scope::Local("B".into()), &request, ProofOptions::default())
                .unwrap();
            proof
                .inspect(&Scope::Full, &Selection::All, usize::MAX)
                .unwrap()
        };
        let single = project(&hidden);
        assert!(single.restricted && single.presence.violations);
        assert_eq!(single.verdict, Some(Verdict::Violated));
        assert_eq!(single, project(&extra));
        let rendered = format!("{single:?}");
        assert!(!rendered.contains("bad") && !rendered.contains("another"));
    }
}

#[test]
fn ambiguity_stays_invalid_when_a_route_is_withheld() {
    let sources = [
        ("a", "namespace A pub attrs policy = [rank:2]"),
        ("c", "namespace C pub attrs policy = [rank:3]"),
        ("b", "namespace B import C as A [...A::policy] lock gate"),
    ]
    .map(|(name, text)| Source {
        path: format!("{name}.faro"),
        text: text.into(),
    });
    let input = analyze(Snapshot::synthetic(&sources).unwrap());
    let full = inspect(&input, &Scope::Full);
    assert_eq!(full.details.diagnostics[0].code, "E_AMBIGUOUS_ROUTE");
    let public = inspect(&input, &Scope::Public);
    assert_eq!(public.status, Validation::Invalid(None));
    assert_eq!(public.details.diagnostics[0].code, UNRESOLVED.code);
    assert!(!public.restricted);
    assert!(public.details.diagnostics[0].primary.is_none());
}

#[test]
fn public_invariant_cannot_probe_the_inventory_of_private_entries() {
    let hidden = FLOW.replace("invariant bad", "pub invariant bad");
    let scope = Scope::Local("B".into());
    let name = Probe::new("B", "A::bad");
    let _ = work();
    let mut baseline = None;
    for body in [&hidden[..], "pub invariant bad {false}"] {
        let input = catalog(body, "lock visible");
        let probe = ClaimRequest::Claims(vec![name.clone()]);
        assert_eq!(
            input.assess(&scope, &probe, ProofOptions::default()).err(),
            Some(UNRESOLVED)
        );
        assert_eq!(work(), (1, 0, 0));
        let requested = ClaimRequest::Targets(vec![name.clone()]);
        let proof = input
            .assess(&scope, &requested, ProofOptions::default())
            .unwrap();
        assert_eq!(work(), (1, 0, 0));
        let mut results = Vec::new();
        for selection in [Selection::All, Selection::Targets(vec![name.clone()])] {
            let v = proof.inspect(&scope, &selection, usize::MAX).unwrap();
            assert_eq!(v.reasons, ["no_claims"]);
            assert!(v.details.claims.is_empty());
            for cap in [v.summary_cost - 1, v.summary_cost, v.cost, usize::MAX] {
                results.push(proof.inspect(&scope, &selection, cap));
                results.push(input.inspect(&scope, &selection, cap));
            }
        }
        if let Some(first) = baseline.replace(results.clone()) {
            assert_eq!(first, results);
        }
        let _ = work();
    }
}

#[test]
fn wide_summary_includes_decimal_cost_growth() {
    let name = "a".repeat(8192);
    let input = catalog("", &format!("lock {name}"));
    let selection = Selection::Targets(vec![Probe::new("B", &name)]);
    let project = |budget| input.inspect(&Scope::Full, &selection, budget);
    let view = project(usize::MAX).unwrap();
    for budget in [view.summary_cost, view.cost - 1, view.cost] {
        let result = project(budget).unwrap();
        assert!(estimate_tokens(&format!("{result:?}")) <= result.cost);
        assert!(result.cost <= budget);
    }
    assert_eq!(project(view.summary_cost - 1).unwrap_err().code, "E_BUDGET");
}

#[test]
fn explicit_interface_ceiling_narrows_even_a_fully_authorized_viewer() {
    let input = catalog(&format!("{A}\npub(in B) lock extra"), B);
    let local = Scope::Local("B".into());
    assert!(format!("{:?}", inspect(&input, &local)).contains("extra"));
    for viewer in [local, Scope::Full] {
        let view = input
            .inspect(&viewer, &Selection::WithBoundary("A".into()), usize::MAX)
            .unwrap();
        let printed = format!("{view:?}");
        assert!(view.restricted && printed.contains("ledger") && printed.contains("serialized"));
        assert!(
            !printed.contains("guarded")
                && !printed.contains("extra")
                && !printed.contains("a.faro")
        );
    }
}

fn identical_scoped(left: &Analysis, right: &Analysis, scope: &Scope, selection: &Selection) {
    let v = left.inspect(scope, selection, usize::MAX).unwrap();
    for budget in [
        0,
        v.summary_cost - 1,
        v.summary_cost,
        v.cost - 1,
        v.cost,
        usize::MAX,
    ] {
        assert_eq!(
            left.inspect(scope, selection, budget),
            right.inspect(scope, selection, budget),
            "{scope:?} {selection:?} {budget}"
        );
    }
}

#[test]
fn private_dependency_witnesses_are_not_endpoint_grants() {
    let make = |imports: &str| catalog("pub lock shared", &format!("{imports} pub lock visible"));
    let one = make("import A as Hidden");
    let two = make("import A as Hidden import A as Again");
    for input in [&one, &two] {
        let full = inspect(input, &Scope::Full);
        assert_eq!(
            full.status,
            Validation::Checked,
            "{:?}",
            full.details.diagnostics
        );
        assert!(
            full.details
                .dependencies
                .iter()
                .any(|d| d.kind == "import edge")
        );
    }
    let edges = |extra: &str| {
        let a = format!(
            "pub lock first [rank:2] pub lock second component hidden {{ [acquires:[first,second]] port x() {extra} }}"
        );
        let b = "pub lock visible";
        catalog(&a, b)
            .refresh(Ok(snapshot(&a.replace("rank:2", "rank:3"), b)))
            .unwrap()
    };
    let first = edges("");
    let second = edges("[acquires:[first,second]] port y()");
    assert!(
        inspect(&first, &Scope::Full)
            .details
            .dependencies
            .iter()
            .any(|d| d.kind == "lock order")
    );
    let changes = |scope| {
        first
            .inspect(&scope, &Selection::Changes, usize::MAX)
            .unwrap()
            .details
            .impacts
    };
    let has_order = |scope| {
        changes(scope).iter().any(|r| {
            r.before
                .iter()
                .chain(&r.after)
                .any(|l| l.kind == "lock order")
        })
    };
    assert!(has_order(Scope::Full));
    for s in [Scope::Public, Scope::Local("B".into())] {
        identical_scoped(&first, &second, &s, &Selection::All);
        identical_scoped(&first, &second, &s, &Selection::Changes);
        assert!(!has_order(s.clone()));
        assert!(!changes(s.clone()).is_empty());
        assert!(
            !inspect(&first, &s)
                .details
                .dependencies
                .iter()
                .any(|d| d.kind == "lock order")
        );
    }
    for s in [Scope::Public, Scope::Local("A".into())] {
        identical_scoped(&one, &two, &s, &Selection::All);
        assert!(
            !inspect(&one, &s)
                .details
                .dependencies
                .iter()
                .any(|d| d.kind == "import edge")
        );
    }
}

#[test]
fn hidden_prefix_macro_and_pattern_match_absence() {
    for (usage, absent) in [
        ("[...A::secret::child] lock gate", "E_UNRESOLVED_SYMBOL"),
        ("@A::secret X", "E_UNKNOWN_MACRO"),
        ("invariant ok { A::secret() }", "E_UNKNOWN_PATTERN"),
    ] {
        let missing = catalog("", usage);
        let private = catalog("lock secret", usage);
        let scoped = Scope::Local("B".into());
        let full = inspect(&missing, &Scope::Full);
        assert_eq!(full.details.diagnostics[0].code, absent, "{usage}");
        for viewer in [&scoped, &Scope::Public] {
            identical_scoped(&missing, &private, viewer, &Selection::All);
        }
        let v = inspect(&private, &scoped);
        assert!(!v.restricted);
        assert_eq!(v.details.diagnostics.len(), 1);
        let d = &v.details.diagnostics[0];
        assert_eq!(
            (d.code, d.message.as_str()),
            (UNRESOLVED.code, UNRESOLVED.message)
        );
        assert!(d.primary.is_some() && d.producers.is_empty() && d.related.is_empty());
    }
}

#[test]
fn boundary_filters_the_diagnosed_receiver_before_producers() {
    let input = catalog(
        "pub attrs policy = [rank:2]",
        "[...A::policy,rank:3] pub lock target",
    );
    let full = inspect(&input, &Scope::Full);
    assert_eq!(full.details.diagnostics[0].code, "E_DUPLICATE_ATTR");
    assert_eq!(full.details.diagnostics[0].producers.len(), 2);
    let v = input
        .inspect(&Scope::Full, &Selection::Boundary("A".into()), usize::MAX)
        .unwrap();
    assert!(v.restricted && v.details.diagnostics.is_empty(), "{v:?}");
    assert!(!format!("{v:?}").contains("\"target\""));
}

#[test]
fn generated_collision_and_product_fields_keep_the_invocation() {
    let prefix = "datastore db: relational { schema t { [pk] id:Uuid } } attrs policy = [atomic: db_txn(db)]";
    for first in ["[...policy]", "@std::patterns::tx_ro(db.t)"] {
        let input = catalog(
            &format!(
                "{prefix} component c {{ @std::patterns::tx_ro(db.t) {first} port target() }}"
            ),
            "",
        );
        let v = inspect(&input, &Scope::Full);
        let d = &v.details.diagnostics[0];
        assert_eq!(d.code, "E_DUPLICATE_ATTR", "{d:?}");
        assert_eq!(d.producers.len(), 2, "{d:?}");
        let start = usize::from(first == "[...policy]");
        if start == 1 {
            assert_eq!(d.producers[0][0].role, "receiver");
        }
        for path in &d.producers[start..] {
            assert_eq!(path[0].role, "generated");
            assert!(path[0].spelling.as_ref().unwrap().contains("tx_ro"));
            assert_eq!(path[1].role, "operand");
            assert!(path.iter().all(|p| p.site.is_some()));
        }
        assert!(!format!("{:?}", inspect(&input, &Scope::Public)).contains("\"target\""));
    }
    let input = catalog(
        r#"relaxations {r:"Consent."} [relaxed_by:[r]] @std::bus::message Topic
        [signature:none,replay_window_ms:5000,relaxed_by:[r]] @std::http::webhook Paid {payload:Int}"#,
        "",
    );
    let v = inspect(&input, &Scope::Full);
    for (owner, key) in [
        ("Pending", "scope"),
        ("NoSilentDrop", "check"),
        ("verify_signature", "pure"),
        ("dead_letter", "compensation"),
    ] {
        let row = v
            .details
            .settings
            .iter()
            .find(|s| s.owner.path.last().unwrap().name == owner && s.key == key)
            .unwrap();
        assert_eq!(row.chain[0].role, "generated");
        assert_eq!(row.chain[1].role, "operand");
        assert!(row.owner.path.last().unwrap().generated.is_some());
    }
}

#[test]
fn effective_concurrency_is_projected_once() {
    let a = catalog(
        &FLOW.replace("steps", "concurrency { max_actors:1 } steps"),
        "",
    );
    for request in [None, Some(ClaimRequest::All)] {
        let report = request.map_or_else(
            || inspect(&a, &Scope::Full),
            |r| {
                a.assess(&Scope::Full, &r, ProofOptions::default())
                    .unwrap()
                    .inspect(&Scope::Full, &Selection::All, usize::MAX)
                    .unwrap()
            },
        );
        assert_eq!(
            report
                .details
                .settings
                .iter()
                .filter(|s| s.key == "max_actors")
                .count(),
            1
        );
    }
}

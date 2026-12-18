controls!(
    projection,
    "T15.projection",
    "visible facts only, independent restriction and truncation markers",
    check_projection,
    "public-wrapper",
    "private-helper",
    "public-lock",
    "billing",
    "duplicate",
    "failed",
    "hidden-primary",
    "hidden-ambiguity",
    "boundary-only",
    "clipping",
    "restriction",
    "both",
    "ordering"
);
controls!(
    probe_authorized,
    "T15.probe-authorized",
    "identical E_UNRESOLVED_SYMBOL, no compilation or exploration, denied namespace has zero lookups",
    |label| probe(label, false),
    "claim-hidden",
    "claim-absent",
    "target-hidden",
    "target-absent",
    "inspect-hidden",
    "inspect-absent",
    "tight-budget",
    "large-budget"
);
controls!(
    probe_privileged,
    "T15.probe-privileged",
    "identical E_UNRESOLVED_SYMBOL, no compilation or exploration, denied namespace has zero lookups",
    |label| probe(label, true),
    "claim-hidden",
    "claim-absent",
    "target-hidden",
    "target-absent",
    "inspect-hidden",
    "inspect-absent",
    "tight-budget",
    "large-budget"
);
controls!(budget, "T15.budget", "E_BUDGET", check_budget, "summary");
controls!(
    impact,
    "T15.impact",
    "both affected, only inherited effective value changes",
    check_impact,
    "explicit5",
    "inherited3-to4"
);
const SPEC: &str = include_str!("../../../../../docs/lang/04-faro-v0.3-syntax-spec.md");
const A: &str = "App::Platform::Policies";
const B: &str = "App::Orders";
const ERROR: RequestError = RequestError {
    code: "E_UNRESOLVED_SYMBOL",
    message: "No accessible binding. Check the spelling or use a visible export.",
};
const FLOW: &str = "namespace B component c {port run() port work()} invariant bad {false} [enforces:[bad]] flow f for c.run {steps {s:c.work()}}";
fn fence(heading: &str, index: usize) -> &'static str {
    SPEC.split_once(heading)
        .unwrap()
        .1
        .split("```faro\n")
        .nth(index + 1)
        .unwrap()
        .split_once("```")
        .unwrap()
        .0
}
fn file(ns: &str, text: &str) -> Source {
    Source {
        path: format!("{}.faro", ns.replace("::", "/").to_lowercase()),
        text: text.into(),
    }
}
fn catalog(files: &[Source]) -> Analysis {
    analyze(loaded(files))
}
fn policies(a: &str, b: &str) -> Analysis {
    catalog(&[file(A, a), file(B, b)])
}
fn ledger(more: bool, duplicate: bool) -> Analysis {
    let heading = "### Declaration, caller and target";
    let mut helper = fence(heading, 0).to_string();
    if more {
        helper = helper
            .replace("...guarded", "...extra")
            .replace("attrs guarded", "attrs extra = [...guarded]\nattrs guarded");
    }
    let mut ledger = fence(heading, 1).to_string();
    if duplicate {
        ledger = ledger.replace("...protected_write]", "...protected_write, atomic: none]");
    }
    policies(
        &format!("namespace {A}\n{helper}"),
        &format!("namespace {B}\n{ledger}"),
    )
}
fn name(id: &Identity) -> &str {
    &id.path.last().unwrap().name
}
fn write(v: &Inspection) -> &Setting {
    v.details
        .settings
        .iter()
        .find(|r| r.key == "atomic" && name(&r.owner) == "write")
        .unwrap()
}
fn wrapper() {
    let a = ledger(false, false);
    let full = view(&a, &Scope::Full);
    let local = a
        .inspect(
            &Scope::Local(B.into()),
            &Selection::WithBoundary(A.into()),
            usize::MAX,
        )
        .unwrap();
    let f = write(&full);
    assert_eq!(
        f.owner
            .path
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["ledger", "write"]
    );
    assert_eq!(f.value, "lock");
    assert_eq!(f.resources.len(), 1);
    assert_eq!(
        (f.resources[0].namespace.as_str(), name(&f.resources[0])),
        (A, "gate")
    );
    let chain = f
        .chain
        .iter()
        .map(|r| (r.role, name(&r.owner)))
        .collect::<Vec<_>>();
    assert_eq!(
        chain,
        [
            ("receiver", "write"),
            ("application", "write"),
            ("alias", "protected_write"),
            ("import", "protected_write"),
            ("definition", "serialized"),
            ("application", "serialized"),
            ("definition", "guarded"),
            ("field", "guarded"),
            ("value", "guarded"),
            ("reference", "guarded"),
            ("resource", "gate")
        ]
    );
    for (role, text) in [
        ("application", "...protected_write"),
        ("application", "...guarded"),
        ("field", "atomic"),
        ("reference", "gate"),
    ] {
        assert!(
            f.chain
                .iter()
                .any(|o| o.role == role && o.spelling.as_deref() == Some(text) && o.site.is_some()),
            "{:?}",
            f.chain
        );
    }
    let p = write(&local);
    assert!(p.restricted && local.restricted && !local.truncated && !full.restricted);
    assert_eq!(p.resources, f.resources);
    assert_eq!(p.value, f.value);
    assert_eq!(
        p.chain
            .iter()
            .map(|o| (o.role, name(&o.owner)))
            .collect::<Vec<_>>(),
        chain[..5]
    );
    assert!(p.chain.last().unwrap().site.is_none());
    assert!(!format!("{local:?}").contains("policies.faro"));
    assert!(
        local
            .details
            .settings
            .iter()
            .any(|s| name(&s.owner) == "preview" && s.key == "atomic" && s.value == "none")
    );
}
fn billing(failed: bool) {
    let heading = "### Two namespaces and an exclusion";
    let g = fence(heading, 0);
    let b = fence(heading, 1);
    let make = |gateway: &str, billing: &str| {
        catalog(&[file("App::Gateway", gateway), file("App::Billing", billing)])
    };
    let local = Scope::Local("App::Billing".into());
    if !failed {
        let a = make(g, b);
        let v = view(&a, &local);
        let row = v
            .details
            .activation
            .iter()
            .find(|r| r.field == "active")
            .unwrap();
        assert!(row.restricted && row.active && v.restricted);
        assert_eq!(
            row.premises
                .iter()
                .map(|i| (i.namespace.as_str(), name(i)))
                .collect::<Vec<_>>(),
            [("App::Billing", "clock_ok"), ("App::Gateway", "link_ok")]
        );
        assert!(!format!("{v:?}").contains("audit_ok"));
        return;
    }
    let guess = b.replace("...local,", "...local, relaxed_by:[G::audit_ok]");
    let denied = make(g, &guess);
    let absent = make(&g.replace("audit_ok", "other_ok"), &guess);
    let typo = make(g, &guess.replace("audit_ok", "audit_typo"));
    let v = view(&denied, &local);
    assert_eq!(v.status, Validation::Invalid(None));
    assert!(!v.restricted);
    assert_eq!(v.details.diagnostics.len(), 1);
    let d = &v.details.diagnostics[0];
    assert_eq!((d.code, d.message.as_str()), (ERROR.code, ERROR.message));
    assert!(d.primary.is_some() && d.related.is_empty() && d.producers.is_empty());
    let mut other = view(&typo, &local);
    other.details.diagnostics[0].primary.clone_from(&d.primary);
    assert_eq!(other, v);
    for cap in [0, v.summary_cost, v.cost - 1, v.cost, usize::MAX] {
        assert_eq!(
            denied.inspect(&local, &Selection::All, cap),
            absent.inspect(&local, &Selection::All, cap)
        );
    }
}
fn ambiguity() {
    let project = |policy: &str| {
        catalog(&[
            file("A", &format!("namespace A {policy}")),
            file("C", "namespace C pub attrs policy = [rank:3]"),
            file("B", "namespace B import C as A [...A::policy] lock gate"),
        ])
    };
    let input = project("pub attrs policy = [rank:2]");
    assert_eq!(
        view(&input, &Scope::Full).details.diagnostics[0].code,
        "E_AMBIGUOUS_ROUTE"
    );
    let public = view(&input, &Scope::Public);
    assert_eq!(public.status, Validation::Invalid(None));
    assert_eq!(public.details.diagnostics[0].code, ERROR.code);
    assert_eq!(public.details.diagnostics[0].message, ERROR.message);
    assert!(!public.restricted);
    let b = Scope::Local("B".into());
    let private = view(&project("attrs policy = [rank:2]"), &b);
    assert_eq!(private.status, Validation::Checked);
    assert_eq!(private, view(&project(""), &b));
}
fn check_projection(label: &str) {
    match label {
        "public-wrapper" | "private-helper" | "public-lock" => wrapper(),
        "billing" | "failed" => billing(label == "failed"),
        "hidden-ambiguity" => ambiguity(),
        "hidden-primary" => {
            let input = catalog(&[file("A", "namespace A lock secret lock secret")]);
            let hidden = view(&input, &Scope::Public);
            assert_eq!(hidden.status, Validation::Invalid(None));
            assert!(hidden.restricted && hidden.details.diagnostics.is_empty());
            assert!(!format!("{hidden:?}").contains("secret"));
        }
        "duplicate" => {
            let input = ledger(false, true);
            for s in [Scope::Full, Scope::Local(B.into())] {
                let v = view(&input, &s);
                let d = &v.details.diagnostics[0];
                assert_eq!(d.code, "E_DUPLICATE_ATTR");
                assert_eq!(d.producers.len(), 2);
                assert_eq!(d.primary.as_ref().unwrap().path, "app/orders.faro");
                assert_eq!(d.restricted, s != Scope::Full);
                assert!(
                    d.producers
                        .iter()
                        .flatten()
                        .any(|o| name(&o.owner) == "serialized")
                );
                assert_eq!(
                    d.producers
                        .iter()
                        .flatten()
                        .any(|o| name(&o.owner) == "guarded"),
                    s == Scope::Full
                );
            }
        }
        "boundary-only" => {
            let v = ledger(false, false)
                .inspect(&Scope::Full, &Selection::Boundary(A.into()), usize::MAX)
                .unwrap();
            let text = format!("{v:?}");
            assert!(v.restricted && text.contains("serialized") && text.contains("gate"));
            for hidden in ["ledger", "protected_write", "guarded", ".faro"] {
                assert!(!text.contains(hidden));
            }
        }
        "clipping" | "restriction" | "both" | "ordering" => {
            let input = ledger(false, false);
            let extra = ledger(true, false);
            let scope = if label == "clipping" {
                Scope::Full
            } else {
                Scope::Local(B.into())
            };
            let v = view(&input, &scope);
            assert_eq!(v.restricted, label != "clipping");
            assert!(!v.truncated);
            for cap in [v.summary_cost, v.summary_cost + 80, v.cost - 1, v.cost] {
                let clipped = input.inspect(&scope, &Selection::All, cap).unwrap();
                assert_eq!(clipped.truncated, cap < v.cost);
                assert_eq!(clipped.restricted, v.restricted);
                if v.restricted {
                    assert!(same(
                        &clipped,
                        &extra.inspect(&scope, &Selection::All, cap).unwrap()
                    ));
                }
            }
        }
        _ => unreachable!(),
    }
}
fn probe(label: &str, privileged: bool) {
    let local = Scope::Local("B".into());
    let probes = vec![
        Probe::new("B", "f"),
        Probe::new(if privileged { "A" } else { "B" }, "A::secret"),
    ];
    let budget = if label == "tight-budget" {
        0
    } else {
        usize::MAX
    };
    for present in [true, false] {
        for invalid in [true, false] {
            let hidden = if present { "secret" } else { "other" };
            let input = catalog(&[
                file(
                    "A",
                    &FLOW
                        .replace("namespace B", "namespace A")
                        .replace("flow f", &format!("flow {hidden}")),
                ),
                file("B", &format!("{FLOW}{}", if invalid { " [" } else { "" })),
            ]);
            assert_eq!(
                view(&input, &Scope::Full).status == Validation::Checked,
                !invalid
            );
            let lookups = if privileged || invalid { 0 } else { 2 };
            for max_states in [0, 10000] {
                measure(lookups, || {
                    if label.starts_with("claim") || label.starts_with("target") {
                        let request = if label.starts_with("claim") {
                            ClaimRequest::Claims(probes.clone())
                        } else {
                            ClaimRequest::Targets(probes.clone())
                        };
                        let options = ProofOptions {
                            max_states,
                            ..ProofOptions::default()
                        };
                        assert_eq!(input.assess(&local, &request, options).err(), Some(ERROR));
                    } else {
                        assert_eq!(
                            input.inspect(&local, &Selection::Targets(probes.clone()), budget),
                            Err(ERROR)
                        );
                    }
                });
            }
        }
    }
}
fn check_budget(_: &str) {
    let heading = "## Two-file example";
    let a = catalog(&[
        file("B", FLOW),
        file("A", "namespace A lock secret"),
        file(A, fence(heading, 0)),
        file(B, fence(heading, 1)),
    ]);
    let local = Scope::Local("B".into());
    let p = a
        .assess(&local, &ClaimRequest::All, ProofOptions::default())
        .unwrap();
    let project = |cap| p.inspect(&Scope::Full, &Selection::All, cap);
    let v = project(usize::MAX).unwrap();
    assert!(!format!("{v:?}").contains("secret"));
    assert_eq!(v.verdict, Some(Verdict::Violated));
    assert_eq!(project(v.summary_cost - 1).unwrap_err().code, "E_BUDGET");
    let clipped = project(v.summary_cost).unwrap();
    assert!(
        clipped.truncated
            && clipped.restricted
            && clipped.presence.violations
            && clipped.presence.unknowns
    );
    assert_eq!(clipped.reasons, v.reasons);
    assert!(!v.reasons.is_empty());
    assert_eq!(clipped.verdict, v.verdict);
    assert_eq!(clipped.details, Details::default());
    assert_eq!(project(v.cost).unwrap(), v);
    assert_eq!(
        p.inspect(
            &Scope::Full,
            &Selection::Targets(vec![Probe::new("A", "secret")]),
            usize::MAX
        ),
        Err(ERROR)
    );
}
fn check_impact(label: &str) {
    let h = "## Two-file example";
    let b = format!("{}{}", fence(h, 1), fence("### Complete impact preview", 0));
    let a = fence(h, 0);
    let original = policies(a, &b);
    let now = original
        .refresh(Ok(loaded(&[
            file(A, &a.replace("Int = 3", "Int = 4")),
            file(B, &b),
        ])))
        .unwrap();
    let delta = changes(&now);
    assert!(both_consumers(&delta));
    let inherited = label == "inherited3-to4";
    let owner = if inherited {
        "OrderUpdated"
    } else {
        "OrderCreated"
    };
    let result = proof(&now, ProofOptions::default());
    assert!(
        result
            .details
            .settings
            .iter()
            .any(|r| name(&r.owner) == owner
                && r.key == "max_attempts"
                && r.value == if inherited { "4" } else { "5" })
    );
    assert_eq!(
        result
            .details
            .claims
            .iter()
            .filter(|c| c.verdict == Some(Verdict::Unknown))
            .count(),
        4
    );
    impact_evidence(label, &delta);
}
fn both_consumers(details: &Details) -> bool {
    [("OrderCreated", false), ("OrderUpdated", true)]
        .iter()
        .all(|&(owner, inherited)| {
            let rows = details
                .impacts
                .iter()
                .filter(|r| name(&r.definition) == "reliable_events" && name(&r.consumer) == owner)
                .collect::<Vec<_>>();
            rows.len() == 1
                && rows[0].effective_changed == Some(inherited)
                && rows[0].revisit == inherited
                && [&rows[0].before, &rows[0].after].iter().all(|links| {
                    links.len() == 1
                        && links[0].selected.is_empty() != inherited
                        && links[0].skipped.is_empty() == inherited
                })
        })
}
include!("integration.rs");

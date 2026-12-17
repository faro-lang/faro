//! P06. Compare the same public workload with and without auxiliary capacity.
use super::*;
use crate::parallel::{
    Kind, TestPolicy,
    observer::{Record, Sample},
    with_policy,
};
use std::{
    path::Path,
    sync::{Arc, atomic::Ordering::Relaxed},
};

macro_rules! compare_fields {
    ($ty:ident,$left:ident,$right:ident,[$($field:ident),*],[$($special:ident),*])=>{
        let $ty{$($field,)*$($special,)*}=$left;
        $(assert_eq!($field,&$right.$field,stringify!($field));)*
    }
}

fn same_variant(left: &VariantOutcome, right: &VariantOutcome) {
    compare_fields!(
        VariantOutcome,
        left,
        right,
        [
            name,
            effective_ops,
            verdict,
            digest_after,
            evidence_id,
            block_count,
            warn_count,
            preexisting_count,
            asm_count,
            asm_new,
            states_explored,
            escalated_exits,
            terminal_exits,
            locks_over_io,
            impact_targets,
            cycles,
            findings,
            patch_errors,
            asm_rank,
            asm_sensitivity
        ],
        [escalation_share]
    );
    assert_eq!(escalation_share.to_bits(), right.escalation_share.to_bits());
}

fn same_result(left: &WhatIfResult, right: &WhatIfResult) {
    compare_fields!(
        WhatIfResult,
        left,
        right,
        [
            catalog_name,
            base_digest,
            depth,
            stale_base,
            stale_changed_ids,
            catalog_load_error,
            budget_error,
            truncated_count,
            compare,
            tok_used,
            tok_cap
        ],
        [variants, rendered]
    );
    assert_eq!(rendered.as_bytes(), right.rendered.as_bytes());
    assert_eq!(variants.len(), right.variants.len());
    for (a, b) in variants.iter().zip(&right.variants) {
        same_variant(a, b);
    }
}

struct Run {
    result: WhatIfResult,
    records: Vec<Arc<Record>>,
    starts: usize,
}

fn observed(limit: usize, run: impl FnOnce() -> WhatIfResult) -> Run {
    let sample = Sample::new(true);
    let _scope = sample.enter("baseline");
    let result = with_policy(Arc::new(TestPolicy::new(limit)), run);
    let records = sample.records();
    for row in &records {
        row.validate(row.launched.unwrap()).unwrap();
    }
    let starts = sample.activity.starts.load(Relaxed);
    if limit == 0 {
        assert_eq!(starts, 0);
    }
    Run {
        result,
        records,
        starts,
    }
}

fn direct(cat: &Catalog, req: &WhatIfRequest) -> Run {
    let serial = observed(0, || run_what_if_catalog(cat, req));
    let parallel = observed(7, || run_what_if_catalog(cat, req));
    same_result(&serial.result, &parallel.result);
    assert_eq!(
        format!("{:?}", serial.records),
        format!("{:?}", parallel.records)
    );
    if req.variants.len() > 1
        && !parallel.result.variants.is_empty()
        && cfg!(all(any(unix, windows), not(target_family = "wasm")))
    {
        assert!(parallel.starts > 0);
    }
    parallel
}

fn example(name: &str) -> Catalog {
    Catalog::load(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(name),
    )
    .unwrap()
}

#[test]
fn resident_miss_hit_and_rank_match_uncached_direct() {
    let cat = example("webhook-showcase");
    let req = WhatIfRequest {
        variants: discover_bench_targets(&cat).parallel_variants,
        assume_rank: true,
        max_tokens: 100_000,
        ..WhatIfRequest::default()
    };
    let reference = direct(&cat, &req);
    assert_eq!(reference.result.variants.len(), 3);
    for v in &reference.result.variants {
        assert!(!v.asm_sensitivity.is_empty() && v.evidence_id.is_some());
        assert!(reference.records.iter().any(|r| r.key.role == "sensitivity"
            && r.key.name == v.name
            && r.flows.get().is_some_and(|s| !s.is_empty())));
    }
    for limit in [0, 7] {
        let mut session = WorkbenchSession::new(cat.clone());
        for miss in [true, false] {
            let run = observed(limit, || session.what_if(&req));
            same_result(&reference.result, &run.result);
            let expected = reference
                .records
                .iter()
                .filter(|r| miss || r.key.role != "baseline")
                .collect::<Vec<_>>();
            assert_eq!(format!("{expected:?}"), format!("{:?}", run.records));
            assert_eq!(
                run.records
                    .iter()
                    .filter(|r| r.key.role == "baseline")
                    .count(),
                usize::from(miss)
            );
        }
    }
}

#[test]
fn acme_checked_repair_reaches_e3_with_full_budget() {
    let cat = example("acme-platform");
    let req = WhatIfRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        variants: [
            (
                "A_unhandled".to_owned(),
                vec!["set pkce.verifyS256.env_err += 'KmsUnavailable'".to_owned()],
            ),
            (
                "B_safe_col".to_owned(),
                vec![
                    "add column Tokens::auth_db.refresh_families.mfa_verified: Bool = false"
                        .to_owned(),
                ],
            ),
        ]
        .into(),
        check_repairs: CheckRepairsMode::All,
        max_tokens: 100_000,
        ..WhatIfRequest::default()
    };
    let run = direct(&cat, &req);
    assert_eq!(run.records.len(), 4);
    let row = run.records.iter().find(|r| r.key.role == "repair").unwrap();
    assert_eq!(row.key.repair, Some((0, vec![(0, 0)])));
    assert_eq!(row.flows().len(), 7);
    let v = &run.result.variants;
    assert_eq!(v[1].name, "A_unhandled+R1");
    assert_eq!(v[1].states_explored, 11_796);
    assert_eq!(v[2].states_explored, 11_795);
    assert_eq!(
        v[0].findings[0].repairs[0].checked.as_ref(),
        Some(&v[1].verdict)
    );
    assert!(v[1].evidence_id.is_some());
    assert!(!run.result.rendered.contains("audit_rollback_known"));
}

// The entry can already propagate the new tag. A single catch repairs it.
fn fixture() -> Catalog {
    fixture_with_rank(false)
}

fn fixture_with_rank(ranked: bool) -> Catalog {
    let src = r"faro 0.2
namespace App::Fixture

pub component svc {
  pub port entry() {
    returns {
      ok: void,
      env_err: ['Unavailable'],
    }
  }
  pub port step1()
  pub port idle()
}
flow confidential_run for svc.entry {
  steps {
    call1: svc.step1()
      return ok()
  }
}
flow independent for svc.idle {
  steps {
    call1: svc.idle()
  }
}
";
    let ranked_source;
    let src = if ranked {
        ranked_source = src
            .replace(
                "pub component svc",
                r#"relaxations {
  no_crash: "The idle worker completes without crashing."
}

pub component svc"#,
            )
            .replace(
                "flow independent for svc.idle {",
                "flow independent for svc.idle {
  concurrency { crash_model: none(relaxed_by: no_crash) }",
            );
        &ranked_source
    } else {
        src
    };
    let cat = Catalog::from_sources("fixture", &[("app/fixture.faro", src)]);
    let check = crate::check_catalog(&cat);
    assert!(check.is_ok(), "{:?}", check.diagnostics);
    cat
}

fn request(n: usize) -> WhatIfRequest {
    WhatIfRequest {
        default_ns: Some("App::Fixture".to_owned()),
        variants: (0..n)
            .map(|i| {
                (
                    format!("p{i}"),
                    vec!["set svc.step1.env_err += 'Unavailable'".to_owned()],
                )
            })
            .collect(),
        max_tokens: 100_000,
        ..WhatIfRequest::default()
    }
}

#[test]
fn checked_job_cap_and_promotion_name_collisions() {
    let cat = fixture();
    let mut req = request(7);
    req.variants.insert(
        "p0+R1".to_owned(),
        vec!["set confidential_run.description = Occupied".to_owned()],
    );
    req.variants.insert(
        "p0+F1_R1".to_owned(),
        vec!["set confidential_run.description = Also occupied".to_owned()],
    );
    for mode in [
        CheckRepairsMode::Off,
        CheckRepairsMode::First,
        CheckRepairsMode::All,
    ] {
        req.check_repairs = mode;
        let run = direct(&cat, &req);
        let jobs = run
            .records
            .iter()
            .filter(|r| r.key.role == "repair")
            .collect::<Vec<_>>();
        let count = if mode == CheckRepairsMode::Off { 0 } else { 6 };
        assert_eq!(jobs.len(), count);
        assert_eq!(run.result.variants.len(), 9 + count);
        for (i, job) in jobs.iter().enumerate() {
            assert_eq!(job.key.index, i);
            assert_eq!(job.flows().len(), 2);
            assert!(
                job.flows()
                    .iter()
                    .all(|slot| slot.result.get().unwrap().0 > 0)
            );
        }
        let outputs = &run.result.variants;
        assert_eq!(
            outputs
                .iter()
                .filter(|v| v
                    .findings
                    .iter()
                    .flat_map(|f| &f.repairs)
                    .any(|r| r.checked.is_some()))
                .count(),
            count
        );
        let last = outputs.iter().find(|v| v.name == "p6").unwrap();
        assert_eq!(last.findings[0].repairs[0].checked, None);
        if count > 0 {
            assert_eq!(outputs[1].name, "p0+F1_R1_2");
        }
    }
}

#[test]
fn scoped_caller_cannot_see_internal_flow_or_repairs() {
    let cat = fixture();
    let mut req = request(2);
    req.check_repairs = CheckRepairsMode::All;
    let local = direct(&cat, &req);
    assert!(local.result.rendered.contains("confidential_run"));
    req.default_ns = Some("External::Viewer".to_owned());
    for ops in req.variants.values_mut() {
        ops[0] = "set App::Fixture::svc.step1.env_err += 'Unavailable'".to_owned();
    }
    for format in [OutputFormat::Line, OutputFormat::Json] {
        req.format = format;
        let scoped = direct(&cat, &req);
        assert_eq!(scoped.result.variants.len(), 2);
        for v in &scoped.result.variants {
            assert!(v.patch_errors.is_empty());
            assert_eq!(v.findings[0].code, "E_UNHANDLED_PORT_OUTCOME");
            assert!(v.findings[0].repairs.is_empty());
            assert!(v.findings[0].cex.is_empty());
        }
        assert!(!format!("{:?}", scoped.result).contains("confidential_run"));
    }
}

#[test]
fn tight_rendering_impact_and_early_returns() {
    let cat = fixture();
    for format in [OutputFormat::Line, OutputFormat::Json] {
        for depth in [WhatIfDepth::Impact, WhatIfDepth::Prove] {
            let req = WhatIfRequest {
                format,
                depth,
                max_tokens: 80,
                check_repairs: CheckRepairsMode::First,
                ..request(3)
            };
            let run = direct(&cat, &req);
            assert!(run.result.tok_used <= 80);
            assert!(run.result.truncated_count > 0);
            if format == OutputFormat::Json {
                crate::json::parse_json(&run.result.rendered).unwrap();
            }
            if depth == WhatIfDepth::Impact {
                assert!(run.records.is_empty());
                assert!(
                    run.result
                        .variants
                        .iter()
                        .all(|v| v.states_explored == 0 && v.evidence_id.is_none())
                );
            } else {
                assert_eq!(
                    run.records
                        .iter()
                        .filter(|r| r.key.role == "repair")
                        .count(),
                    3
                );
            }
            let stale = direct(
                &cat,
                &WhatIfRequest {
                    base: Some("0000000".to_owned()),
                    ..req.clone()
                },
            );
            assert_eq!(stale.result.stale_base, Some(cat.semantic_digest()));
            let invalid = direct(
                &cat,
                &WhatIfRequest {
                    max_tokens: 1,
                    ..req
                },
            );
            assert!(invalid.result.budget_error);
            for skipped in [stale, invalid] {
                assert!(skipped.result.variants.is_empty());
                assert!(skipped.records.iter().all(|r| r.key.role == "baseline"));
            }
        }
    }
}

#[test]
fn repeated_targets_share_one_evaluation() {
    let cat = fixture();
    let mut req = request(1);
    let mut parent = run_what_if_catalog(&cat, &req).variants.remove(0);
    let mut duplicate = parent.findings[0].clone();
    duplicate.id = "F2".to_owned();
    duplicate.repairs[0].id = "R2".to_owned();
    parent.findings.push(duplicate);
    parent.block_count += 1;
    let check = crate::check_catalog(&cat);
    let sites = collect_wired_assumption_sites(
        &cat,
        &check.expanded,
        &check.resolved,
        req.default_ns.as_deref(),
    );
    let base = eval::BaselineCtx {
        origins: &check.expanded.origins,
        diag_keys: &diag_multiset(&check.diagnostics),
        cycles: &extract_cycle_set(&check.diagnostics),
        cyc_ns: &BTreeMap::new(),
        exp_resolved: &check.resolved,
        sites: &sites,
    };
    for mode in [CheckRepairsMode::First, CheckRepairsMode::All] {
        req.check_repairs = mode;
        let check = |limit| {
            let sample = Sample::new(true);
            let _ctx = sample.enter("baseline");
            let out = with_policy(Arc::new(TestPolicy::new(limit)), || {
                repairs::verify_and_promote_repairs(
                    vec![parent.clone()],
                    std::slice::from_ref(&req.variants["p0"]),
                    &cat,
                    &base,
                    &req,
                )
            });
            let rows = sample.records();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].key.repair, Some((0, vec![(0, 0), (1, 0)])));
            rows[0].validate(rows[0].launched.unwrap()).unwrap();
            assert_eq!(out.len(), 2);
            for f in &out[0].findings {
                assert_eq!(f.repairs[0].checked.as_ref(), Some(&out[1].verdict));
            }
            out
        };
        let serial = check(0);
        let parallel = check(7);
        for (a, b) in serial.iter().zip(&parallel) {
            same_variant(a, b);
        }
    }
}

#[test]
#[cfg(all(any(unix, windows), not(target_family = "wasm")))]
fn reversed_repairs_preserve_target_mapping_and_promotion() {
    use std::{
        sync::{Mutex, mpsc},
        time::Duration,
    };
    let cat = fixture();
    let req = WhatIfRequest {
        check_repairs: CheckRepairsMode::All,
        assume_rank: true,
        ..request(2)
    };
    let serial = observed(0, || run_what_if_catalog(&cat, &req));
    let (release, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let caller = std::thread::current().id();
    let policy = TestPolicy::new(7).on_job(move |kind, i, done| match (kind, i, done) {
        (Kind::Repairs, 0, false) => wait
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(30))
            .unwrap(),
        (Kind::Repairs, 1, true) => {
            assert_ne!(caller, std::thread::current().id());
            release.send(()).unwrap();
        }
        _ => {}
    });
    let sample = Sample::new(true);
    let _scope = sample.enter("baseline");
    let parallel = with_policy(Arc::new(policy), || run_what_if_catalog(&cat, &req));
    same_result(&serial.result, &parallel);
    let rows = sample.records();
    assert_eq!(format!("{:?}", serial.records), format!("{rows:?}"));
    assert_eq!(parallel.variants.len(), 4);
    for promoted in ["p0+R1", "p1+R1"] {
        assert!(rows.iter().any(|r| r.key.name == promoted
            && r.key.role == "promoted"
            && r.key.occurrence == 0
            && r.flows.get().is_some_and(|s| !s.is_empty())));
    }
}

#[test]
fn promoted_rank_uses_independent_sequences_on_cache_miss_and_hit() {
    let cat = fixture_with_rank(true);
    let req = WhatIfRequest {
        check_repairs: CheckRepairsMode::All,
        assume_rank: true,
        ..request(2)
    };
    for limit in [0, 7] {
        let mut session = WorkbenchSession::new(cat.clone());
        let cold = observed(limit, || session.what_if(&req));
        let warm = observed(limit, || session.what_if(&req));
        same_result(&cold.result, &warm.result);
        assert_eq!(cold.result.variants.len(), 4);
        let mut expected = cold.records.iter().collect::<Vec<_>>();
        expected.retain(|r| r.key.role != "baseline");
        assert_eq!(cold.records.len(), expected.len() + 1);
        assert_eq!(format!("{expected:?}"), format!("{:?}", warm.records));
        for name in ["p0+R1", "p1+R1"] {
            let variant = cold
                .result
                .variants
                .iter()
                .find(|v| v.name == name)
                .unwrap();
            assert_eq!(variant.asm_sensitivity.len(), 1);
            let sequence = cold
                .records
                .iter()
                .filter(|r| r.key.name == name && r.key.role != "repair")
                .collect::<Vec<_>>();
            // The rank base, single relaxation lift and runtime defaults bundle.
            assert_eq!(sequence.len(), 3);
            for (i, row) in sequence.iter().enumerate() {
                assert_eq!(row.key.role, "promoted");
                assert_eq!(row.key.occurrence, i);
                assert_eq!(row.flows().len(), 2);
            }
            assert_eq!(sequence[0].digest, variant.digest_after);
            assert_ne!(sequence[0].digest, sequence[1].digest);
        }
    }
}

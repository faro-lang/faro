//! P04–05. Compare the original sequential model iterator independently of
//! scheduler admission, then compare the complete public pipeline in both modes.
use super::*;
use crate::{
    check::{FullProofReport, e2_smt::NullSolver},
    parallel::{Kind, TestPolicy, observer::Sample, with_policy},
};
use std::{
    path::Path,
    sync::{Arc, Mutex, atomic::Ordering::Relaxed, mpsc},
    time::Duration,
};

fn same_verdict(expected: &FlowVerdict, actual: &FlowVerdict) {
    let FlowVerdict {
        flow_fqn,
        rel_path,
        status,
        states_explored,
        terminal_exits,
        escalated_exits,
        escalation_share,
        design_only_invariants,
        trusted_contracts,
        counterexamples,
        witness_trace,
        exercised_opt_out_sites,
    } = expected;
    assert_eq!(flow_fqn, &actual.flow_fqn);
    assert_eq!(rel_path, &actual.rel_path);
    assert_eq!(status, &actual.status);
    assert_eq!(*states_explored, actual.states_explored);
    assert_eq!(*terminal_exits, actual.terminal_exits);
    assert_eq!(*escalated_exits, actual.escalated_exits);
    assert_eq!(
        escalation_share.to_bits(),
        actual.escalation_share.to_bits()
    );
    assert_eq!(design_only_invariants, &actual.design_only_invariants);
    assert_eq!(trusted_contracts, &actual.trusted_contracts);
    // Derived structural Eq traverses each ordered step and its complete
    // TraceSnapshot, including counters, transient locks and obligations.
    assert_eq!(counterexamples, &actual.counterexamples);
    assert_eq!(witness_trace, &actual.witness_trace);
    assert_eq!(exercised_opt_out_sites, &actual.exercised_opt_out_sites);
}

fn same_report(expected: &FullProofReport, actual: &FullProofReport) {
    let FullProofReport {
        semantic_digest,
        expanded,
        e2,
        smt,
        e3,
        bindings,
        diagnostics,
    } = expected;
    assert_eq!(semantic_digest, &actual.semantic_digest);
    assert_eq!(format!("{expanded:?}"), format!("{:?}", actual.expanded));
    assert_eq!(format!("{e2:?}"), format!("{:?}", actual.e2));
    assert_eq!(format!("{bindings:?}"), format!("{:?}", actual.bindings));
    assert_eq!(smt, &actual.smt);
    assert_eq!(diagnostics, &actual.diagnostics);
    let ProofReport {
        flow_verdicts,
        vacuity,
        diagnostics,
    } = e3;
    assert_eq!(vacuity, &actual.e3.vacuity);
    assert_eq!(diagnostics, &actual.e3.diagnostics);
    assert_eq!(flow_verdicts.len(), actual.e3.flow_verdicts.len());
    for (name, expected) in flow_verdicts {
        same_verdict(expected, &actual.e3.flow_verdicts[name]);
    }
}

fn compare(cat: &Catalog, options: ProofOptions) -> FullProofReport {
    let serial = with_policy(Arc::new(TestPolicy::new(0)), || {
        crate::prove_catalog(cat, options)
    });
    let checked = crate::check_catalog(cat);
    assert!(checked.is_ok(), "{:?}", checked.diagnostics);
    let models = model::compile_catalog_models(&checked.expanded.catalog, &checked.resolved);
    assert!(!models.is_empty());
    let sample = Sample::new(true);
    let parallel = with_policy(Arc::new(TestPolicy::new(7)), || {
        let _scope = sample.enter("direct");
        crate::prove_catalog(cat, options)
    });
    same_report(&serial, &parallel);
    let records = sample.records();
    assert_eq!(records.len(), 1);
    let row = &records[0];
    row.validate(row.launched.unwrap()).unwrap();
    assert_eq!(row.options, options);
    assert_eq!(row.flows().len(), models.len());
    if models.len() == 1 {
        assert_eq!(sample.activity.starts.load(Relaxed), 0);
    } else if cfg!(all(any(unix, windows), not(target_family = "wasm"))) {
        assert!(sample.activity.starts.load(Relaxed) > 0);
    }
    for (i, m) in models.iter().enumerate() {
        let original = explore::explore_model(m, options);
        assert_eq!(row.flows()[i].name, m.flow_fqn);
        assert_eq!(
            row.flows()[i].result.get(),
            Some(&(original.states_explored, original.status.clone()))
        );
        same_verdict(&original, &parallel.e3.flow_verdicts[&m.flow_fqn]);
    }
    parallel
}

#[test]
fn canonical_evidence_and_vacuity() {
    for name in [
        "acme-platform",
        "faro-self",
        "iam-showcase",
        "webhook-showcase",
    ] {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(name);
        let cat = Catalog::load(&dir).unwrap();
        let report = compare(
            &cat,
            ProofOptions {
                check_vacuity: true,
                ..ProofOptions::default()
            },
        );
        assert!(!report.e3.vacuity.is_empty());
        assert!(report.e3.vacuity.iter().all(|v| v.killed_by.is_some()));
    }
}

// Two independent invariant violations, with declaration order deliberately
// opposite to BTreeMap order. The first step also exercises prefix clipping.
const PAIR: &str = r"faro 0.2
namespace App::Order

component svc {
  [initial: 'Good']
  machine M {
    'Good' -> 'Bad' on check when !input.flag
  }
  pub port check(flag: Bool)
  port start()
}

invariant stays_good {
  svc.M.state == 'Good'
}
invariant never_bad {
  svc.M.state != 'Bad'
}

[enforces: [stays_good, never_bad]]
flow z_last for svc.check {
  steps {
    first: svc.start()
    second: svc.check(input.flag)
  }
}
[enforces: [stays_good, never_bad]]
flow a_first for svc.check {
  steps {
    first: svc.start()
    second: svc.check(input.flag)
  }
}
";

#[test]
#[cfg(all(any(unix, windows), not(target_family = "wasm")))]
fn reversed_completion_keeps_authored_diagnostics() {
    let cat = Catalog::from_sources("order", &[("app/order.faro", PAIR)]);
    let opts = ProofOptions::default();
    let reference = compare(&cat, opts);
    let (release, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let caller = std::thread::current().id();
    let policy = TestPolicy::new(1).on_job(move |kind, i, finished| {
        assert_eq!(kind, Kind::Flows);
        match (i, finished) {
            (0, false) => wait
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(30))
                .unwrap(),
            (1, true) => {
                assert_ne!(std::thread::current().id(), caller);
                release.send(()).unwrap();
            }
            _ => {}
        }
    });
    let report = with_policy(Arc::new(policy), || crate::prove_catalog(&cat, opts));
    same_report(&reference, &report);
    let names = report
        .e3
        .diagnostics
        .iter()
        .map(|(_, d)| d.message.split_once(": ").unwrap().0)
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "App::Order::z_last",
            "App::Order::z_last",
            "App::Order::a_first",
            "App::Order::a_first"
        ]
    );
}

#[test]
fn caps_clipping_and_post_violation_budgets() {
    let cat = Catalog::from_sources("order", &[("app/order.faro", PAIR)]);
    for max_states in [0, 1] {
        let report = compare(
            &cat,
            ProofOptions {
                max_states,
                ..ProofOptions::default()
            },
        );
        for v in report.e3.flow_verdicts.values() {
            assert_eq!(v.states_explored, max_states);
            assert_eq!(v.status, VerdictStatus::Unknown("state_cap".to_owned()));
        }
    }
    for (max_post_violation_states, exhaustive_reachability) in [(0, false), (64, false), (0, true)]
    {
        let report = compare(
            &cat,
            ProofOptions {
                max_trace_steps: 1,
                max_post_violation_states,
                exhaustive_reachability,
                ..ProofOptions::default()
            },
        );
        for v in report.e3.flow_verdicts.values() {
            assert_eq!(v.status, VerdictStatus::Violated);
            assert!(v.counterexamples.iter().any(|c| c.truncated
                && c.dropped_prefix_steps > 0
                && c.steps.iter().any(|s| s.snapshot.is_some())));
        }
    }
}

#[test]
fn mixed_outcomes_and_uncovered_catalog_warning() {
    let extra = r"
[per: global, states: ['A', 'B']]
machine UnusedHuge {
  counter big: Int(0..500) = 0
  t_a: 'A' -> 'B' on other.unused { big += 1 }
}

component other {
  pub port run()
  port unused()
}
flow capped for other.run {
  concurrency {
    per: global,
    max_actors: 3,
  }
  steps {
    step1: other.run()
  }
}
flow passing for other.run {
  steps {
    step1: other.run()
  }
}
";
    let cat = Catalog::from_sources("mixed", &[("app/order.faro", &format!("{PAIR}{extra}"))]);
    let report = compare(&cat, ProofOptions::default());
    let flows = &report.e3.flow_verdicts;
    assert_eq!(flows["App::Order::passing"].status, VerdictStatus::Proved);
    assert_eq!(
        flows["App::Order::capped"].status,
        VerdictStatus::Unknown("actor_cap".to_owned())
    );
    assert_eq!(flows["App::Order::z_last"].status, VerdictStatus::Violated);
    let (_, last) = report.e3.diagnostics.last().unwrap();
    assert_eq!(last.code, "W_UNKNOWN_VERDICT");
    assert!(last.message.contains("counter_range_cap"));
    assert_eq!(last.span, Span::default());
}

#[test]
fn static_errors_never_launch_exploration() {
    let src = PAIR.replace("svc.start()", "svc.missing()");
    let cat = Catalog::from_sources("invalid", &[("app/order.faro", &src)]);
    let serial = with_policy(Arc::new(TestPolicy::new(0)), || {
        crate::prove_catalog(&cat, ProofOptions::default())
    });
    let p = TestPolicy::new(7).on_job(|_, _, _| panic!("unexpected E3 dispatch"));
    let sample = Sample::new(true);
    let _scope = sample.enter("direct");
    let parallel = with_policy(Arc::new(p), || {
        crate::prove_catalog(&cat, ProofOptions::default())
    });
    same_report(&serial, &parallel);
    assert!(!parallel.is_ok());
    assert!(parallel.e3.flow_verdicts.is_empty());
    assert_eq!(sample.activity.starts.load(Relaxed), 0);
    assert!(sample.records()[0].finished.get().unwrap().is_none());
}

#[test]
fn same_named_conflicts_and_explicit_null_solver() {
    let source = r"faro 0.2
namespace App::Local
import App::Peer

pub component svc {
  pub port check(x: Int(0..10)) {
    returns { ok: Int(0..10) }
    ensures: result == input.x
  }
}

pub flow run for svc.check {
  concurrency {
    per: global,
    conflicts: [run, Peer::run],
    max_actors: 2,
  }
  steps {
    call: let result1 = svc.check(input.x)
      return ok(result1)
  }
}
";
    let peer = r"faro 0.2
namespace App::Peer
pub component svc {
  pub port check()
}
pub flow run for svc.check {
  steps {
    call: svc.check()
  }
}
";
    let cat = Catalog::from_sources(
        "peers",
        &[("app/local.faro", source), ("app/peer.faro", peer)],
    );
    let opts = ProofOptions::default();
    let live = compare(&cat, opts);
    let st = crate::check_catalog(&cat);
    let models = model::compile_catalog_models(&st.expanded.catalog, &st.resolved);
    let local = models
        .iter()
        .find(|m| m.flow_fqn == "App::Local::run")
        .unwrap();
    assert_eq!(local.flows.len(), 2);
    assert_eq!(local.flows[0].name, local.flows[1].name);
    assert_ne!(local.flows[0].fqn, local.flows[1].fqn);
    let prove = |n| {
        with_policy(Arc::new(TestPolicy::new(n)), || {
            crate::check::prove_catalog_with_solver(&cat, opts, &mut NullSolver)
        })
    };
    let absent = prove(0);
    same_report(&absent, &prove(7));
    assert_eq!(absent.smt.solver, "none");
    assert_eq!(absent.smt.queries.len(), 1);
    assert_eq!(
        absent.smt.queries[0].result,
        crate::check::e2_smt::SmtResult::Unknown("no_solver".to_owned())
    );
    for (name, v) in &live.e3.flow_verdicts {
        same_verdict(v, &absent.e3.flow_verdicts[name]);
    }
}

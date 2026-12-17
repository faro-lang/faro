//! Separate processes keep stack aborts observable by the parent test.
use super::observer::Sample;
use crate::catalog::Catalog;
use crate::query::{
    WorkbenchSession,
    what_if::{WhatIfDepth, WhatIfRequest},
};
use std::{path::Path, process::Command};

#[test]
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn caller_stack() {
    for zero in ["0", "1"] {
        for case in ["rank", "predicate"] {
            let out = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "parallel::subprocess::stack_child",
                    "--test-threads=1",
                    "--nocapture",
                ])
                .env("M9P_STACK", case)
                .env("M9P_ZERO", zero)
                .env_remove("RUST_MIN_STACK")
                .output()
                .unwrap();
            let log = String::from_utf8(out.stdout).unwrap();
            println!("{log}");
            assert!(
                out.status.success(),
                "{case}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(log.contains("test result: ok. 1 passed"));
            assert_eq!(log.matches(&format!("STACK_OK {case}")).count(), 1);
        }
    }
}

#[test]
fn stack_child() {
    let Ok(case) = std::env::var("M9P_STACK") else {
        return;
    };
    assert!(matches!(case.as_str(), "rank" | "predicate"));
    let rank = case == "rank";
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || {
            let zero = std::env::var("M9P_ZERO").as_deref() == Ok("1");
            let observed = Arc::new(Counts::default());
            let _guard = track(Some(Watch::new(&observed, 0, zero)), false);
            if zero {
                super::with_policy(Arc::new(super::TestPolicy::new(0)), || exercise(rank));
                assert_eq!(observed.peak.load(Relaxed), 0);
            } else {
                exercise(rank);
            }
            assert_eq!(observed.first.load(Relaxed), 1);
            assert_eq!(observed.primary.load(Relaxed), 2);
            assert!(observed.flows.load(Relaxed) >= 6);
            assert_eq!(observed.active.load(Relaxed), 0);
        })
        .unwrap()
        .join()
        .unwrap();
    println!("STACK_OK {case}");
}

fn exercise(rank: bool) {
    let (catalog, ns, left, right) = if rank {
        (
            Catalog::load(
                &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/webhook-showcase"),
            )
            .unwrap(),
            "App::Payments::Settlement",
            format!(
                "set settlement_worker.handle_webhook.requires = {}true",
                "true implies ".repeat(24)
            ),
            "set settlement_worker.handle_webhook.description = Stack probe".to_owned(),
        )
    } else {
        (
            predicate_catalog(),
            "App::NegGuard",
            "set run.description = First probe".to_owned(),
            "set run_again.description = Second probe".to_owned(),
        )
    };
    assert!(catalog.diagnostics.is_empty(), "{:?}", catalog.diagnostics);
    let req = WhatIfRequest {
        depth: WhatIfDepth::Prove,
        assume_rank: rank,
        default_ns: Some(ns.to_owned()),
        variants: [("a".to_owned(), vec![left]), ("b".to_owned(), vec![right])].into(),
        max_tokens: 100_000,
        ..WhatIfRequest::default()
    };
    let sample = Sample::new(true);
    let _scope = sample.enter("baseline");
    let result = WorkbenchSession::new(catalog).what_if(&req);
    let records = sample.records();
    println!("STACK_EVIDENCE {req:?} {result:?} {records:?}");
    assert!(!result.budget_error);
    assert_eq!(result.variants.len(), 2);
    assert!(
        result
            .variants
            .iter()
            .all(|v| v.patch_errors.is_empty() && v.states_explored > 0)
    );
    for r in &records {
        r.validate(false).unwrap();
        if !rank {
            assert_eq!(r.flows().len(), 2);
        }
    }
    for name in ["a", "b"] {
        assert_eq!(
            records
                .iter()
                .filter(|r| r.key.name == name && r.key.role == "primary")
                .count(),
            1
        );
        if rank {
            assert!(records.iter().any(|r| r.key.name == name
                && r.key.role == "sensitivity"
                && r.flows.get().is_some_and(|s| !s.is_empty())));
        }
    }
}

pub(super) fn predicate_catalog() -> Catalog {
    let pred = ["svc.M.state == 'Good'"; 25].join(" && ");
    let mut source = format!(
        "faro 0.2
namespace App::NegGuard

component svc {{
    [initial: 'Good']
    machine M {{
        'Good' -> 'Bad' on check when !input.flag
    }}
    pub port check(flag: Bool)
}}
pub invariant stays_good {{
    {pred}
}}
"
    );
    for name in ["run", "run_again"] {
        use std::fmt::Write as _;
        writeln!(
            source,
            "[enforces: [stays_good]]
pub flow {name} for svc.check {{
    steps {{
        s1: svc.check(input.flag)
    }}
}}"
        )
        .unwrap();
    }
    Catalog::from_sources("neg-guard", &[("app/negguard.faro", &source)])
}

use super::{Budget, Kind, singleton};
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    thread,
};

#[derive(Default)]
struct Counts {
    active: AtomicUsize,
    peak: AtomicUsize,
    first: AtomicUsize,
    primary: AtomicUsize,
    flows: AtomicUsize,
    outer_admissions: [AtomicUsize; 2],
    flow_admissions: [AtomicUsize; 2],
    rendezvous: super::tests::Gate,
    caller_overlap: super::tests::Gate,
    together: bool,
}

#[derive(Clone)]
pub(super) struct Watch {
    counts: Arc<Counts>,
    caller: thread::ThreadId,
    index: usize,
    zero: bool,
}

impl Watch {
    fn new(counts: &Arc<Counts>, index: usize, zero: bool) -> Self {
        Self {
            counts: counts.clone(),
            caller: thread::current().id(),
            index,
            zero,
        }
    }
}

pub(super) type Monitor = Option<Watch>;

thread_local! {
    static WATCH: RefCell<Monitor> = const { RefCell::new(None) };
}

pub(super) fn monitor() -> Monitor {
    WATCH.with_borrow(Clone::clone)
}

pub(super) struct Tracking(Monitor, bool);

impl Drop for Tracking {
    fn drop(&mut self) {
        if let Some(w) = WATCH.replace(self.0.take())
            && self.1
        {
            w.counts.active.fetch_sub(1, Relaxed);
        }
    }
}

pub(super) fn track(watch: Monitor, helper: bool) -> Tracking {
    if let Some(w) = &watch
        && helper
    {
        let c = &w.counts;
        c.peak
            .fetch_max(c.active.fetch_add(1, Relaxed) + 1, Relaxed);
    }
    Tracking(WATCH.replace(watch), helper)
}

pub(super) fn admitted(budget: &Budget, kind: Kind) {
    if let Some(w) = monitor() {
        if w.zero {
            assert_eq!(budget.limit, 0);
        } else {
            assert!(std::ptr::eq(budget, singleton()));
        }
        let admissions = if kind == Kind::Flows {
            &w.counts.flow_admissions
        } else {
            &w.counts.outer_admissions
        };
        admissions[w.index].fetch_add(1, Relaxed);
    }
}

pub(super) fn job(kind: Kind, ordinal: usize, finished: bool) {
    if finished {
        return;
    }
    let Some(w) = monitor() else { return };
    let c = &w.counts;
    let caller = w.caller == thread::current().id();
    if w.zero {
        assert!(caller);
    }
    if kind == Kind::Variants {
        c.primary.fetch_add(1, Relaxed);
        if ordinal == 0 {
            assert!(caller);
            c.first.fetch_add(1, Relaxed);
        }
    }
    if kind == Kind::Flows {
        c.flows.fetch_add(1, Relaxed);
        if c.together && ordinal == 0 && caller {
            c.caller_overlap.arrive();
            c.caller_overlap.wait(2);
        }
        // Hold the first caller's baseline at ordinal zero until a helper owns
        // ordinal one. The second caller also enters its baseline before release.
        if c.together && w.index == 0 && singleton().limit > 0 && ordinal < 2 {
            if ordinal == 1 && c.rendezvous.count() < 2 {
                assert!(!caller);
            }
            c.rendezvous.arrive();
            c.rendezvous.wait(2);
        }
    }
}

#[test]
#[cfg(all(any(unix, windows), not(target_family = "wasm")))]
fn production_singleton() {
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "parallel::subprocess::singleton_child",
            "--test-threads=1",
            "--nocapture",
        ])
        .env("M9P_SINGLETON", "1")
        .output()
        .unwrap();
    let log = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{log}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(log.contains("test result: ok. 1 passed"));
    assert_eq!(log.matches("SINGLETON_OK").count(), 1);
    println!("{log}");
}

#[test]
fn singleton_child() {
    if std::env::var("M9P_SINGLETON").as_deref() != Ok("1") {
        return;
    }
    let c = Arc::new(Counts {
        together: true,
        ..Counts::default()
    });
    let run = |index| {
        let _guard = track(Some(Watch::new(&c, index, false)), false);
        exercise(false);
    };
    thread::scope(|s| {
        let first = s.spawn(|| run(0));
        c.caller_overlap.wait(1);
        let second = s.spawn(|| run(1));
        first.join().unwrap();
        second.join().unwrap();
    });
    let budget = singleton();
    let peak = c.peak.load(Relaxed);
    assert_eq!(c.first.load(Relaxed), 2);
    assert_eq!(c.primary.load(Relaxed), 4);
    assert_eq!(c.flows.load(Relaxed), 12);
    for i in 0..2 {
        assert_eq!(c.outer_admissions[i].load(Relaxed), 1);
        assert_eq!(c.flow_admissions[i].load(Relaxed), 3);
    }
    assert!(peak <= budget.limit);
    assert_eq!(peak > 0, budget.limit > 0);
    assert_eq!(budget.free.load(Relaxed), budget.limit);
    assert_eq!(c.active.load(Relaxed), 0);
    println!("SINGLETON_OK H={} peak={peak}", budget.limit);
}

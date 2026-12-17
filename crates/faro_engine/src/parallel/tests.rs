use super::*;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// One-shot rendezvous with a bounded watchdog, including on test failure.
#[derive(Default)]
pub(super) struct Gate(Mutex<usize>, Condvar);

impl Gate {
    /// Signal one participant and notify every waiter.
    pub(super) fn arrive(&self) {
        *self.0.lock().unwrap() += 1;
        self.1.notify_all();
    }

    /// Read the number of participants that have signaled.
    pub(super) fn count(&self) -> usize {
        *self.0.lock().unwrap()
    }

    /// Wait for the requested count or fail the bounded test watchdog.
    pub(super) fn wait(&self, n: usize) {
        let (value, _) = self
            .1
            .wait_timeout_while(self.0.lock().unwrap(), Duration::from_secs(30), |x| *x < n)
            .unwrap();
        let actual = *value;
        drop(value);
        assert!(actual >= n, "watchdog: {actual} of {n}");
    }
}

use crate::catalog::Catalog;
use crate::query::{
    WorkbenchSession,
    what_if::{CheckRepairsMode, WhatIfRequest, WhatIfResult},
};
use observer::Sample;
use std::path::Path;

#[test]
fn budget_edges_and_dense_results() {
    for (available, expected) in [
        (None, 0),
        (Some(0), 0),
        (Some(1), 0),
        (Some(2), 1),
        (Some(10), 7),
        (Some(usize::MAX), 7),
    ] {
        assert_eq!(helper_limit(available), expected);
    }
    let p = Arc::new(TestPolicy::new(1));
    with_policy(p.clone(), || {
        let caller = thread::current().id();
        let map = |items: &[usize]| {
            map_ordered(Kind::Flows, items, |i, item| {
                assert_eq!(thread::current().id(), caller);
                assert_eq!(*item, i);
                i
            })
            .into_iter()
            .map(Result::unwrap)
            .collect::<Vec<_>>()
        };
        assert!(map(&[]).is_empty());
        assert_eq!(map(&[0]), [0]);
        let all = p.budget.try_reserve(usize::MAX);
        assert_eq!(all.count, p.budget.limit);
        assert_eq!(p.budget.try_reserve(1).count, 0);
        assert_eq!(map(&[0, 1, 2]), [0, 1, 2]);
        drop(all);
        assert_eq!(p.budget.free.load(Relaxed), p.budget.limit);
    });
    for bad in [vec![0], vec![0, 0], vec![0, 2]] {
        assert!(
            catch_unwind(|| ordered(bad.into_iter().map(|i| (i, Ok(()))).collect(), 2)).is_err()
        );
    }
}

#[test]
fn first_and_partial_launch_failure_drain_once_in_order() {
    if !THREADED {
        return;
    }
    for (failure, started) in [(Some(0), 0), (Some(1), 1), (None, 3)] {
        let p = Arc::new(TestPolicy {
            fail_at: failure,
            ..TestPolicy::new(3)
        });
        let jobs = (0..32).collect::<Vec<_>>();
        let seen = jobs.iter().map(|_| AtomicUsize::new(0)).collect::<Vec<_>>();
        let sample = Sample::new(true);
        let _context = sample.enter("batch");
        let callers = thread::current().id();
        let held = Gate::default();
        let release = Gate::default();
        let results = with_policy(p.clone(), || {
            map_ordered(Kind::Variants, &jobs, |i, item| {
                assert_eq!(seen[i].fetch_add(1, Relaxed), 0);
                if i == 0 {
                    assert_eq!(thread::current().id(), callers);
                    held.wait(started);
                    assert_eq!(p.budget.free.load(Relaxed), 3 - started);
                    release.arrive();
                } else if i <= started {
                    assert_ne!(thread::current().id(), callers);
                    held.arrive();
                    release.wait(1);
                }
                *item
            })
        });
        assert_eq!(
            results.into_iter().map(Result::unwrap).collect::<Vec<_>>(),
            jobs
        );
        assert!(seen.iter().all(|v| v.load(Relaxed) == 1));
        assert_eq!(sample.activity.starts.load(Relaxed), started);
        assert_eq!(sample.activity.peak_helpers.load(Relaxed), started);
        assert_eq!(
            sample.activity.fallbacks.load(Relaxed),
            usize::from(failure.is_some())
        );
        assert_eq!(p.budget.try_reserve(3).count, 3);
    }
}

fn acme() -> Catalog {
    Catalog::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/acme-platform"))
        .unwrap()
}

fn repairs(n: usize) -> WhatIfRequest {
    let edit = "set pkce.verifyS256.env_err += 'KmsUnavailable'";
    WhatIfRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        variants: ["A_unhandled", "B_unhandled"]
            .iter()
            .take(n)
            .map(|name| ((*name).to_owned(), vec![edit.to_owned()]))
            .collect(),
        check_repairs: CheckRepairsMode::All,
        max_tokens: 100_000,
        ..WhatIfRequest::default()
    }
}

#[derive(Default)]
struct Saturation {
    held: Gate,
    release: Gate,
    primary_done: [AtomicUsize; 2],
    repair_done: [AtomicUsize; 2],
}

impl Saturation {
    fn schedule(&self, width: usize, kind: Kind, i: usize, done: bool) {
        let key = observer::current_key();
        let other = usize::from(key.role == "second" || key.name.starts_with("other"));
        match kind {
            Kind::Variants if done => {
                self.primary_done[other].fetch_add(1, Relaxed);
            }
            Kind::Repairs => {
                assert_eq!(self.primary_done[other].load(Relaxed), 6);
                if done {
                    self.repair_done[other].fetch_add(1, Relaxed);
                }
            }
            // Stagger entry into each proof so simultaneous single-shot
            // reservations cannot lose a CAS race before saturation.
            Kind::Variants if other == 0 && width == 8 => self.held.wait(2 * i),
            Kind::Flows if !done && key.role == "primary" && key.name.starts_with("0safe") => {
                self.held.arrive();
                self.release.wait(1);
            }
            _ => {}
        }
    }
}

struct Release<'a>(&'a Gate);
impl Drop for Release<'_> {
    fn drop(&mut self) {
        self.0.arrive();
    }
}

#[test]
fn concurrent_nested_requests_progress_while_saturated() {
    if !THREADED {
        return;
    }
    let cat = acme();
    for width in [1, 2, 4, 8] {
        let state = Arc::new(Saturation::default());
        let hook = state.clone();
        let p = Arc::new(
            TestPolicy::new(width - 1)
                .on_job(move |kind, i, done| hook.schedule(width, kind, i, done)),
        );
        let run = |role, prefix: &str| {
            let mut req = repairs(2);
            req.max_states = 64;
            req.variants = req
                .variants
                .into_iter()
                .map(|(n, ops)| (format!("{prefix}{n}"), ops))
                .collect();
            for i in 0..4 {
                req.variants.insert(
                    format!("{prefix}0safe{i}"),
                    vec![format!("set pkce.verifyS256.description = Safe edit {i}")],
                );
            }
            let sample = Sample::new(true);
            let _context = sample.enter(role);
            let output = with_policy(p.clone(), || {
                WorkbenchSession::new(cat.clone()).what_if(&req)
            });
            assert!(!output.budget_error && output.variants.len() >= 6);
            assert!(
                output.variants.iter().all(|v| v.patch_errors.is_empty()),
                "{output:?}"
            );
            let rows = sample.records();
            for row in &rows {
                row.validate(false).unwrap();
            }
            for (name, count) in [("primary", 6), ("repair", 2)] {
                assert_eq!(rows.iter().filter(|r| r.key.role == name).count(), count);
            }
            assert_eq!(
                rows.iter()
                    .filter(
                        |r| r.key.role == "repair" && r.flows.get().is_some_and(|v| v.len() == 7)
                    )
                    .count(),
                2
            );
            sample.activity.peak_helpers.load(Relaxed)
        };
        thread::scope(|s| {
            let first = s.spawn(|| run("first", ""));
            let release = Release(&state.release);
            state.held.wait(width);
            assert_eq!(p.budget.free.load(Relaxed), 0);
            let second = s.spawn(|| run("second", "other"));
            assert_eq!(second.join().unwrap(), 0);
            assert_eq!(p.budget.free.load(Relaxed), 0);
            drop(release);
            assert_eq!(first.join().unwrap(), width - 1);
        });
        assert_eq!(p.budget.free.load(Relaxed), width - 1);
        for count in &state.repair_done {
            assert_eq!(count.load(Relaxed), 2);
        }
    }
}

fn run_observed(
    policy: TestPolicy,
    session: &mut WorkbenchSession,
    req: &WhatIfRequest,
) -> (thread::Result<WhatIfResult>, Arc<Sample>) {
    let sample = Sample::new(true);
    let _scope = sample.enter("baseline");
    let policy = Arc::new(policy);
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_policy(policy.clone(), || session.what_if(req))
    }));
    assert!(POLICY.with_borrow(Option::is_none));
    assert_eq!(policy.budget.free.load(Relaxed), policy.budget.limit);
    let _joined = sample.records();
    (result, sample)
}

fn fail_at(limit: usize, role: &'static str, jobs: &'static [usize]) -> TestPolicy {
    TestPolicy::new(limit).on_job(move |kind, i, done| {
        if kind == Kind::Flows && i == 0 && !done {
            let key = observer::current_key();
            if key.role == role && jobs.contains(&key.index) {
                std::panic::panic_any(role);
            }
        }
    })
}

fn assert_payload<T: std::fmt::Debug>(result: thread::Result<T>, expected: &str) {
    let payload = result.unwrap_err();
    assert_eq!(*payload.downcast::<&str>().unwrap(), expected);
}

fn baseline_count(sample: &Sample) -> usize {
    sample
        .records()
        .iter()
        .filter(|r| r.key.role == "baseline")
        .count()
}

#[test]
fn first_flow_panic_is_selected_after_all_jobs_return() {
    for limit in [0, 7] {
        let caller = thread::current().id();
        let other = Arc::new(Gate::default());
        let next = other.clone();
        let p = Arc::new(TestPolicy::new(limit).on_job(move |kind, i, done| {
            assert_eq!(kind, Kind::Flows);
            if !done {
                let parallel = limit > 0 && THREADED;
                if i == 0 {
                    assert_eq!(thread::current().id(), caller);
                    if parallel {
                        next.wait(1);
                    }
                    std::panic::panic_any("first");
                }
                assert_eq!(thread::current().id() != caller, parallel);
                next.arrive();
                std::panic::panic_any("second");
            }
        }));
        let cat = super::subprocess::predicate_catalog();
        let result = catch_unwind(AssertUnwindSafe(|| {
            with_policy(p.clone(), || {
                crate::prove_catalog(&cat, crate::check::e3::ProofOptions::default())
            })
        }));
        assert_payload(result, "first");
        assert_eq!(other.count(), 1);
        assert_eq!(p.budget.free.load(Relaxed), p.budget.limit);
    }
}

fn primary_request(count: usize) -> WhatIfRequest {
    WhatIfRequest {
        default_ns: Some("App::NegGuard".to_owned()),
        max_tokens: 100_000,
        variants: (0..count)
            .map(|i| {
                (
                    format!("v{i}"),
                    vec![format!("set run.description = Test {i}")],
                )
            })
            .collect(),
        ..WhatIfRequest::default()
    }
}

#[test]
fn baseline_and_direct_single_propagate_without_corrupting_cache() {
    for limit in [0, 7] {
        for count in [0, 1] {
            let mut session = WorkbenchSession::new(super::subprocess::predicate_catalog());
            let req = primary_request(count);
            let (failed, cold) = run_observed(fail_at(limit, "baseline", &[0]), &mut session, &req);
            assert_payload(failed, "baseline");
            assert_eq!(baseline_count(&cold), 1);
            assert!(cold.records()[0].finished.get().is_none());

            let (failed, warmed) =
                run_observed(fail_at(limit, "primary", &[0]), &mut session, &req);
            assert_payload(failed, "primary");
            assert_eq!(baseline_count(&warmed), 1);
            warmed.records()[0].validate(false).unwrap();
            let (repeat, hit) = run_observed(TestPolicy::new(limit), &mut session, &req);
            assert_eq!(baseline_count(&hit), 0);
            let reply = repeat.unwrap();
            assert_eq!(reply.variants.len(), 1);
            assert_eq!(
                reply.variants[0].name,
                if count == 0 { "base" } else { "v0" }
            );
            assert!(reply.variants[0].states_explored > 0);
            assert_eq!(hit.records().len(), 1);
            hit.records()[0].validate(false).unwrap();
        }
    }
}

#[test]
fn primary_panics_in_first_and_singleton_tail_chunks_are_converted() {
    for limit in [0, 7] {
        let mut session = WorkbenchSession::new(super::subprocess::predicate_catalog());
        let req = primary_request(5);
        let (control, _) = run_observed(TestPolicy::new(0), &mut session, &req);
        let control = control.unwrap();
        let (failed, hit) = run_observed(fail_at(limit, "primary", &[0, 1, 4]), &mut session, &req);
        let reply = failed.unwrap();
        assert_eq!(baseline_count(&hit), 0);
        assert_eq!(reply.variants.len(), 5);
        for (i, outcome) in reply.variants.iter().enumerate() {
            assert_eq!(outcome.name, format!("v{i}"));
            if matches!(i, 0 | 1 | 4) {
                assert_eq!(outcome.verdict, "UNKNOWN(internal_panic)");
                assert_eq!(outcome.findings.len(), 1);
                assert_eq!(outcome.findings[0].code, "E_INTERNAL");
                assert_eq!(outcome.block_count, 1);
                assert_eq!(outcome.states_explored, 0);
                assert_eq!(outcome.digest_after, reply.base_digest);
                assert!(outcome.evidence_id.is_none());
            } else {
                assert!(outcome.states_explored > 0);
                assert_eq!(format!("{outcome:?}"), format!("{:?}", control.variants[i]));
            }
        }
    }
}

#[test]
fn repair_panics_never_promote() {
    for limit in [0, 7] {
        let mut session = WorkbenchSession::new(acme());
        for n in [1, 2] {
            let req = repairs(n);
            let (failed, sample) = run_observed(fail_at(limit, "repair", &[0]), &mut session, &req);
            let reply = failed.unwrap();
            assert_eq!(
                sample
                    .records()
                    .iter()
                    .filter(|r| r.key.role == "repair")
                    .count(),
                n
            );
            assert_eq!(reply.variants.len(), 2 * n - 1);
            let parent = &reply.variants[0];
            assert_eq!(parent.name, "A_unhandled");
            assert_eq!(
                parent.findings[0].repairs[0].checked.as_deref(),
                Some("UNKNOWN(internal_panic)")
            );
            if n == 2 {
                let sibling = &reply.variants[2];
                assert_eq!(sibling.name, "B_unhandled+R1");
                assert_eq!(sibling.states_explored, 11_796);
                assert!(sibling.verdict.starts_with("BOUNDED_OK"));
                assert_eq!(
                    reply.variants[1].findings[0].repairs[0].checked.as_ref(),
                    Some(&sibling.verdict)
                );
            }
        }
    }
}

#[test]
fn promoted_rank_panics_propagate_on_cold_and_warm_requests() {
    for limit in [0, 7] {
        let mut session = WorkbenchSession::new(acme());
        let mut req = repairs(1);
        req.assume_rank = true;
        let mut first = None;
        for cold in [true, false] {
            let finished = Arc::new(AtomicUsize::new(0));
            let done = finished.clone();
            let caller = thread::current().id();
            let policy = TestPolicy::new(limit).on_job(move |kind, ordinal, completed| {
                if kind == Kind::Repairs && completed {
                    done.fetch_add(1, Relaxed);
                }
                if kind == Kind::Flows
                    && ordinal == 0
                    && !completed
                    && observer::current_key().role == "promoted"
                {
                    assert_eq!(thread::current().id(), caller);
                    assert_eq!(done.load(Relaxed), 1);
                    std::panic::panic_any("promoted");
                }
            });
            let (failed, sample) = run_observed(policy, &mut session, &req);
            assert_payload(failed, "promoted");
            assert_eq!(baseline_count(&sample), usize::from(cold));
            assert_eq!(finished.load(Relaxed), 1);
            let rows = sample.records();
            let job = rows.iter().find(|r| r.key.role == "repair").unwrap();
            job.validate(false).unwrap();
            assert_eq!(job.flows().len(), 7);
            let rank = rows.iter().find(|r| r.key.role == "promoted").unwrap();
            assert_eq!(rank.key.name, "A_unhandled+R1");
            assert!(rank.finished.get().is_none());

            assert_eq!(rank.key.occurrence, 0);
            let identity = (&rank.key, &rank.digest);
            if let Some((key, digest)) = &first {
                assert_eq!(identity, (key, digest));
            } else {
                first = Some((rank.key.clone(), rank.digest.clone()));
            }
        }

        // Ranking is outside the baseline key. Repeat the same proof options.
        req.assume_rank = false;
        let (result, hit) = run_observed(TestPolicy::new(limit), &mut session, &req);
        assert_eq!(baseline_count(&hit), 0);
        let promoted = &result.unwrap().variants[1];
        assert_eq!(promoted.name, "A_unhandled+R1");
        assert_eq!(promoted.states_explored, 11_796);
    }
}

#[test]
#[cfg(all(any(unix, windows), not(target_family = "wasm")))]
fn helper_owned_repair_panic_preserves_the_viable_sibling() {
    let mut session = WorkbenchSession::new(acme());
    let req = repairs(2);
    let (control, _) = run_observed(TestPolicy::new(0), &mut session, &req);
    let mut expected = control.unwrap().variants;
    assert_eq!(expected.len(), 4);
    assert_eq!(expected.remove(3).name, "B_unhandled+R1");
    assert_eq!(expected[1].name, "A_unhandled+R1");
    assert_eq!(expected[1].states_explored, 11_796);
    expected[2].findings[0].repairs[0].checked = Some("UNKNOWN(internal_panic)".to_owned());

    let caller = thread::current().id();
    let owner = Arc::new(OnceLock::new());
    let helper = owner.clone();
    let failing_lane = Arc::new(OnceLock::new());
    let injected = failing_lane.clone();
    let claimed = Gate::default();
    let policy = TestPolicy::new(7).on_job(move |kind, i, done| {
        if done {
            return;
        }
        match (kind, i) {
            (Kind::Repairs, 0) => claimed.wait(1),
            (Kind::Repairs, 1) => {
                helper.set(thread::current().id()).unwrap();
                claimed.arrive();
            }
            (Kind::Flows, 0) => {
                let key = observer::current_key();
                if key.role == "repair" && key.index == 1 {
                    injected.set(thread::current().id()).unwrap();
                    std::panic::panic_any("second repair");
                }
            }
            _ => {}
        }
    });
    let (failed, sample) = run_observed(policy, &mut session, &req);
    assert_ne!(*owner.get().unwrap(), caller);
    assert_eq!(failing_lane.get(), owner.get());
    assert_eq!(baseline_count(&sample), 0);
    let rows = sample.records();
    let repairs = rows
        .iter()
        .filter(|r| r.key.role == "repair")
        .collect::<Vec<_>>();
    assert_eq!(repairs.len(), 2);
    repairs[0].validate(false).unwrap();
    assert_eq!(repairs[1].key.index, 1);
    assert_eq!(repairs[1].key.name, "B_unhandled+R1");
    assert!(repairs[1].finished.get().is_none());
    assert_eq!(
        format!("{:?}", failed.unwrap().variants),
        format!("{expected:?}")
    );
}

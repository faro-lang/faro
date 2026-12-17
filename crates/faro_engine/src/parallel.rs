//! Nonblocking placement of independent jobs. Only helpers consume permits.
//! A parent retains its entire reservation through every nested join.
use std::{
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    thread,
};

/// Independent units of work sharing the engine's thread allowance.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// One primary edit per job.
    Variants,
    /// One checked repair per job.
    Repairs,
    /// One complete model exploration per job.
    Flows,
}

impl Kind {
    const fn extra(self) -> usize {
        match self {
            Self::Flows => 1,
            Self::Variants | Self::Repairs => 3,
        }
    }
}

const THREADED: bool = cfg!(all(any(unix, windows), not(target_family = "wasm")));

fn helper_limit(available: Option<usize>) -> usize {
    available.unwrap_or(1).min(8).saturating_sub(1)
}

fn singleton() -> &'static Budget {
    static BUDGET: OnceLock<Budget> = OnceLock::new();
    BUDGET.get_or_init(|| {
        let available = if THREADED {
            thread::available_parallelism()
                .ok()
                .map(std::num::NonZeroUsize::get)
        } else {
            None
        };
        Budget::new(helper_limit(available))
    })
}

struct Budget {
    free: AtomicUsize,
    #[cfg(test)]
    limit: usize,
}

impl Budget {
    const fn new(limit: usize) -> Self {
        Self {
            free: AtomicUsize::new(limit),
            #[cfg(test)]
            limit,
        }
    }

    fn try_reserve(&self, wanted: usize) -> Reservation<'_> {
        // This counter carries no data between jobs. Spawning and joining
        // synchronize the immutable inputs and owned outputs separately.
        let free = self.free.load(Relaxed);
        let count = free.min(wanted);
        let acquired = count > 0
            && self
                .free
                .compare_exchange(free, free - count, Relaxed, Relaxed)
                .is_ok();
        Reservation {
            budget: self,
            count: if acquired { count } else { 0 },
        }
    }
}

struct Reservation<'a> {
    budget: &'a Budget,
    count: usize,
}

impl Reservation<'_> {
    fn retain(&mut self, started: usize) {
        let unused = self.count.checked_sub(started).expect("unreserved helper");
        self.count = started;
        if unused > 0 {
            self.budget.free.fetch_add(unused, Relaxed);
        }
    }
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        self.retain(0);
    }
}

/// Run each ordinal once and return results (including job panics) in input order.
/// The caller owns ordinal zero even when every helper starts immediately.
pub fn map_ordered<T: Sync, R: Send>(
    kind: Kind,
    items: &[T],
    job: impl Fn(usize, &T) -> R + Sync,
) -> Vec<thread::Result<R>> {
    let invoke = |i, item: &T| {
        // Each job owns its mutable scratch. A panic discards that scratch
        // before any outer reduction or publication takes place.
        catch_unwind(AssertUnwindSafe(|| {
            #[cfg(test)]
            event(kind, i, false);
            let result = job(i, item);
            #[cfg(test)]
            event(kind, i, true);
            result
        }))
    };
    let serial = || {
        items
            .iter()
            .enumerate()
            .map(|(i, item)| invoke(i, item))
            .collect()
    };
    let extra = kind.extra();
    #[cfg(test)]
    let policy = POLICY.with_borrow(Clone::clone);
    #[cfg(test)]
    let extra = policy.as_ref().map_or(extra, |p| p.width(kind));
    let wanted = items.len().saturating_sub(1).min(extra);
    if wanted == 0 {
        return serial();
    }

    #[cfg(not(test))]
    let budget = singleton();
    #[cfg(test)]
    let budget = policy.as_ref().map_or_else(|| singleton(), |p| &p.budget);
    let mut reservation = budget.try_reserve(wanted);
    #[cfg(test)]
    subprocess::admitted(budget, kind);
    if reservation.count == 0 {
        #[cfg(test)]
        observer::fallback();
        return serial();
    }

    let cursor = AtomicUsize::new(1);
    let lane = |caller: bool| {
        let mut rows = Vec::new();
        if caller && let Some(first) = items.first() {
            rows.push((0, invoke(0, first)));
        }
        while let Ok(i) = cursor.fetch_update(Relaxed, Relaxed, |i| {
            if i < items.len() {
                i.checked_add(1)
            } else {
                None
            }
        }) {
            let item = items.get(i).expect("claimed ordinal outside batch");
            rows.push((i, invoke(i, item)));
        }
        rows
    };

    let rows = thread::scope(|scope| {
        let mut handles = Vec::with_capacity(reservation.count);
        let lane = &lane;
        for _ in 0..reservation.count {
            let builder = thread::Builder::new().stack_size(8 * 1024 * 1024);
            #[cfg(test)]
            let context = HelperContext::capture();
            let start = || {
                builder.spawn_scoped(scope, move || {
                    #[cfg(test)]
                    let _context = context.install();
                    lane(false)
                })
            };
            #[cfg(test)]
            let start = || {
                if policy
                    .as_ref()
                    .is_some_and(|p| p.fail_at == Some(handles.len()))
                {
                    Err(std::io::Error::other("injected spawn failure"))
                } else {
                    start()
                }
            };
            let Ok(handle) = start() else {
                reservation.retain(handles.len());
                #[cfg(test)]
                observer::fallback();
                break;
            };
            handles.push(handle);
        }
        let mut rows = lane(true);
        for handle in handles {
            rows.extend(handle.join().unwrap_or_else(|panic| resume_unwind(panic)));
        }
        rows
    });
    ordered(rows, items.len())
}

fn ordered<R>(mut rows: Vec<(usize, thread::Result<R>)>, len: usize) -> Vec<thread::Result<R>> {
    assert_eq!(rows.len(), len, "incomplete batch");
    rows.sort_unstable_by_key(|row| row.0);
    rows.into_iter()
        .enumerate()
        .map(|(expected, (actual, result))| {
            assert_eq!(expected, actual, "missing or duplicate ordinal");
            result
        })
        .collect()
}

#[cfg(test)]
/// Test-only execution accounting.
pub mod observer;
#[cfg(test)]
mod probe;
#[cfg(test)]
mod subprocess;
#[cfg(test)]
mod tests;

#[cfg(test)]
use std::{cell::RefCell, sync::Arc};

#[cfg(test)]
thread_local! {
    static POLICY: RefCell<Option<Arc<TestPolicy>>> = const { RefCell::new(None) };
}

#[cfg(test)]
type JobHook = dyn Fn(Kind, usize, bool) + Sync + Send;

#[cfg(test)]
/// Local scheduling controls shared only by explicitly participating test threads.
pub struct TestPolicy {
    budget: Budget,
    outer: usize,
    flows: usize,
    fail_at: Option<usize>,
    hook: Option<Box<JobHook>>,
}

#[cfg(test)]
impl TestPolicy {
    /// Use the production widths with a test-owned helper allowance.
    pub const fn new(limit: usize) -> Self {
        Self {
            budget: Budget::new(if THREADED { limit } else { 0 }),
            outer: Kind::Variants.extra(),
            flows: Kind::Flows.extra(),
            fail_at: None,
            hook: None,
        }
    }

    /// Observe or interrupt an individual invocation at entry and normal return.
    pub fn on_job(mut self, hook: impl Fn(Kind, usize, bool) + Sync + Send + 'static) -> Self {
        self.hook = Some(Box::new(hook));
        self
    }

    const fn width(&self, kind: Kind) -> usize {
        match kind {
            Kind::Variants | Kind::Repairs => self.outer,
            Kind::Flows => self.flows,
        }
    }
}

#[cfg(test)]
fn event(kind: Kind, ordinal: usize, finished: bool) {
    subprocess::job(kind, ordinal, finished);
    POLICY.with_borrow(|policy| {
        if let Some(hook) = policy.as_ref().and_then(|p| p.hook.as_ref()) {
            hook(kind, ordinal, finished);
        }
    });
}

#[cfg(test)]
struct Restore(Option<Arc<TestPolicy>>);

#[cfg(test)]
impl Drop for Restore {
    fn drop(&mut self) {
        POLICY.set(self.0.take());
    }
}

#[cfg(test)]
/// Run one test call with an isolated budget, restoring prior state on unwind.
pub fn with_policy<R>(policy: Arc<TestPolicy>, run: impl FnOnce() -> R) -> R {
    let _guard = Restore(POLICY.replace(Some(policy)));
    run()
}

#[cfg(test)]
struct HelperContext(
    observer::Parent,
    Option<Arc<TestPolicy>>,
    subprocess::Monitor,
);

#[cfg(test)]
impl HelperContext {
    fn capture() -> Self {
        Self(
            observer::capture(),
            POLICY.with_borrow(Clone::clone),
            subprocess::monitor(),
        )
    }

    fn install(
        self,
    ) -> (
        (observer::Guard, observer::Active),
        Restore,
        subprocess::Tracking,
    ) {
        (
            self.0.install(),
            Restore(POLICY.replace(self.1)),
            subprocess::track(self.2, true),
        )
    }
}

#[cfg(test)]
fn configure(build: &str, policy: &str) {
    assert_eq!(build, "B");
    let mut p = TestPolicy::new(singleton().limit);
    match policy {
        "native" => return,
        "outer" => p.flows = 0,
        "serial" => p = TestPolicy::new(0),
        "wide" => p.flows = 7,
        _ => panic!("unknown policy"),
    }
    // The probe runs alone in a fresh test process.
    POLICY.set(Some(Arc::new(p)));
}

#[cfg(test)]
fn balanced(
    models: &[crate::check::e3::model::FlowModel],
    options: crate::check::e3::ProofOptions,
) -> Vec<crate::check::e3::FlowVerdict> {
    map_ordered(Kind::Flows, models, |i, model| {
        let _ordinal = observer::ordinal(i);
        crate::check::e3::explore::explore_model(model, options)
    })
    .into_iter()
    .map(Result::unwrap)
    .collect()
}

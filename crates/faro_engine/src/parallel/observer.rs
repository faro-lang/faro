//! Per-invocation evidence, independent of proof digests and helper completion order.
use crate::catalog::Catalog;
use crate::check::{
    e2_smt::{SmtReport, SmtResult},
    e3::{
        FlowVerdict, ProofOptions, VerdictStatus,
        model::{FlowModel, SigmaPred},
    },
};
use crate::query::what_if::{VerificationOutput, WhatIfRequest};
use crate::syntax::ast::TopEntryKind;
use std::cell::RefCell;
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

#[derive(Default)]
/// Untimed counts for the overlap and admission checks.
pub struct Activity {
    /// Total helpers that entered this sample.
    pub starts: AtomicUsize,
    helpers: AtomicUsize,
    /// Largest number of helpers active together.
    pub peak_helpers: AtomicUsize,
    bfs: AtomicUsize,
    /// Largest number of simultaneous entry explorations, including callers.
    pub peak_bfs: AtomicUsize,
    /// Batches that exhausted admission or encountered a launch failure.
    pub fallbacks: AtomicUsize,
}

#[derive(Default)]
/// One independent observed request.
pub struct Sample {
    /// Enable overlap accounting during untimed checks.
    pub detailed: bool,
    /// Concurrency counters shared by this request and its helpers.
    pub activity: Activity,
    records: Mutex<Vec<Arc<Record>>>,
    /// Saved scratch output for the deliberate replay control.
    pub replay: OnceLock<VerificationOutput>,
    /// Replace the second scratch solver in the negative solver test.
    pub substitute: bool,
    /// Capture the second scratch output for a later replay.
    pub save: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
/// Logical invocation identity, independent of completion order.
pub struct Key {
    /// Logical parent, such as a primary edit or a promoted rank sequence.
    pub role: &'static str,
    /// Sorted primary ordinal or checked repair job index, when applicable.
    pub index: usize,
    /// Variant name, including any disambiguation after promotion.
    pub name: String,
    /// Effective operation lines bound to the scratch catalog.
    pub ops: Vec<String>,
    /// Semantic digest of the scratch before sensitivity lifts, when applicable.
    pub digest: String,
    /// Parent variant index and every targeted finding and repair index.
    pub repair: Option<(usize, Vec<(usize, usize)>)>,
    /// Zero-based proof number within this logical parent.
    pub occurrence: usize,
}

#[derive(Debug)]
/// Proof inputs and evidence recorded at the actual execution boundaries.
pub struct Record {
    /// Parent and occurrence identifying the invocation.
    pub key: Key,
    /// Actual proof bounds and analysis settings at entry.
    pub options: ProofOptions,
    /// Semantic digest of the catalog entering this proof.
    pub digest: String,
    /// Whether the real solver launched, if a launch was attempted.
    pub launched: Option<bool>,
    /// Ordered solver scripts and responses before semantic remapping.
    pub raw: Mutex<Vec<(String, SmtResult)>>,
    /// Final solver report or a recorded static rejection. Unset on unwind.
    pub finished: OnceLock<Option<SmtReport>>,
    /// Compiled entry slots in source order for proofs that reached E3.
    pub flows: OnceLock<Vec<Slot>>,
}

#[derive(Debug)]
/// Completion of one compiled entry, keyed by ordinal.
pub struct Slot {
    /// Fully qualified entry name at this compile ordinal.
    pub name: String,
    /// Actual state count and verdict after the entry exploration returned.
    pub result: OnceLock<(usize, VerdictStatus)>,
}

impl Record {
    /// Return the ordered entry inventory for a proof that reached E3.
    pub fn flows(&self) -> &[Slot] {
        self.flows.get().unwrap()
    }
    /// Check proof completion, scratch identity, solver participation and flow coverage.
    ///
    /// # Errors
    /// Returns the first failed evidence check, including missing work or solver drift.
    pub fn validate(&self, live: bool) -> Result<(), &'static str> {
        if self.options.max_states == 0 && self.key.role == "e3" {
            return Err("zero states");
        }
        if self.key.occurrence == 0 && !self.key.digest.is_empty() && self.digest != self.key.digest
        {
            return Err("scratch");
        }
        if self.key.role != "e3" {
            if live && self.launched != Some(true) {
                return Err("launch");
            }
            let Some(smt) = self.finished.get().ok_or("unfinished")? else {
                return if self.flows.get().is_none() {
                    Ok(())
                } else {
                    Err("static")
                };
            };
            if live && smt.solver != "z3" {
                return Err("backend");
            }
            let raw = self.raw.lock().unwrap();
            if raw.len() != smt.queries.len() {
                return Err("query count");
            }
            for ((script, result), q) in raw.iter().zip(&smt.queries) {
                if script != &q.script {
                    return Err("script");
                }
                if live && matches!(result,SmtResult::Unknown(r) if r!="solver_unknown") {
                    return Err("raw");
                }
                if smt.solver == "none" && !matches!(result,SmtResult::Unknown(r) if r=="no_solver")
                {
                    return Err("absent");
                }
            }
        }
        let slots = self.flows.get().ok_or("inventory")?;
        if slots.iter().any(|s| s.result.get().is_none()) {
            return Err("incomplete");
        }
        Ok(())
    }
}

impl Sample {
    /// Allocate a fresh request observer with optional overlap counters.
    pub fn new(detailed: bool) -> Arc<Self> {
        Arc::new(Self {
            detailed,
            records: Mutex::new(Vec::with_capacity(12)),
            ..Self::default()
        })
    }
    /// Observe this logical request until the returned guard is dropped.
    pub fn enter(self: &Arc<Self>, role: &'static str) -> Guard {
        replace(Some(Context {
            sample: self.clone(),
            key: Key {
                role,
                ..Key::default()
            },
            launched: None,
            proof: None,
            ordinal: None,
        }))
    }
    /// Collect unique records in logical order after all workers have joined.
    pub fn records(&self) -> Vec<Arc<Record>> {
        assert_eq!(self.activity.helpers.load(Relaxed), 0);
        assert_eq!(self.activity.bfs.load(Relaxed), 0);
        let mut rows = self.records.lock().unwrap().clone();
        rows.sort_by(|a, b| a.key.cmp(&b.key));
        assert!(rows.windows(2).all(|pair| pair[0].key != pair[1].key));
        rows
    }
}
#[derive(Clone)]
struct Context {
    sample: Arc<Sample>,
    key: Key,
    launched: Option<bool>,
    proof: Option<Arc<Record>>,
    ordinal: Option<usize>,
}
thread_local! {static LOCAL: RefCell<Option<Context>>=const{RefCell::new(None)};}
/// Restores the outer logical invocation on return or unwind.
pub struct Guard(Option<Context>);
impl Drop for Guard {
    fn drop(&mut self) {
        LOCAL.set(self.0.take());
    }
}
fn replace(ctx: Option<Context>) -> Guard {
    Guard(LOCAL.replace(ctx))
}
fn update(f: impl FnOnce(&mut Context)) {
    LOCAL.with_borrow_mut(|ctx| {
        if let Some(c) = ctx {
            f(c);
        }
    });
}
/// Parent scope copied before spawning a helper.
pub struct Parent(Option<Context>);
/// Copy the calling thread's active observer.
pub fn capture() -> Parent {
    Parent(LOCAL.with_borrow(Clone::clone))
}
/// Attach repair index and all its targets before dispatch.
pub fn repair_context(index: usize, parent: usize, targets: &[(usize, usize)]) -> Guard {
    let mut context = capture();
    if let Some(c) = &mut context.0 {
        c.key.index = index;
        c.key.repair = Some((parent, targets.to_vec()));
    }
    replace(context.0)
}
impl Parent {
    /// Start a scoped helper and propagate the caller's proof context.
    pub fn install(self) -> (Guard, Active) {
        let guard = replace(self.0);
        (guard, active(true))
    }
}
/// Counts concurrent workers or BFS calls in the separate overlap pass.
pub struct Active(Option<Arc<Sample>>, bool);
impl Drop for Active {
    fn drop(&mut self) {
        if let Some(s) = &self.0 {
            let a = &s.activity;
            let counter = if self.1 { &a.helpers } else { &a.bfs };
            counter.fetch_sub(1, Relaxed);
        }
    }
}
fn active(helper: bool) -> Active {
    let mut guard = Active(None, helper);
    update(|c| {
        if c.sample.detailed {
            let a = &c.sample.activity;
            let (counter, peak) = if helper {
                a.starts.fetch_add(1, Relaxed);
                (&a.helpers, &a.peak_helpers)
            } else {
                (&a.bfs, &a.peak_bfs)
            };
            peak.fetch_max(counter.fetch_add(1, Relaxed) + 1, Relaxed);
            guard.0 = Some(c.sample.clone());
        }
    });
    guard
}
/// Start a fresh sensitivity sequence per final promoted name. A cold baseline
/// may already have advanced the request's counter before promotion.
pub fn promoted(name: &str) -> Guard {
    let mut ctx = capture();
    if let Some(c) = &mut ctx.0 {
        c.key = Key {
            role: "promoted",
            name: name.to_owned(),
            ..Key::default()
        };
    }
    replace(ctx.0)
}
/// Bind effective operations to the actual catalog, including digest-neutral edits.
pub fn scratch(
    name: &str,
    ops: &[&str],
    digest: &str,
    catalog: &Catalog,
    req: &WhatIfRequest,
    primary: bool,
) -> Guard {
    let mut ctx = capture();
    if let Some(c) = &mut ctx.0 {
        let k = &mut c.key;
        k.occurrence = 0;
        k.role = if primary { "primary" } else { "repair" };
        if primary {
            k.index = req
                .variants
                .keys()
                .position(|v| v == name)
                .unwrap_or_default();
        }
        k.name = name.to_owned();
        k.digest = digest.to_owned();
        k.ops = ops.iter().map(|s| (*s).to_owned()).collect();
        for line in ops {
            if let Some((lhs, rhs)) = line.split_once(".description = ")
                && rhs.starts_with("Parallel probe ")
            {
                let (ns, flow) = lhs.strip_prefix("set ").unwrap().rsplit_once("::").unwrap();
                assert!(catalog.files[ns].file.entries.iter().any(
                    |entry| matches!(&entry.kind,TopEntryKind::Flow(f) if f.name==flow)
                        && entry.description.as_deref() == Some(rhs)
                ));
            }
        }
    }
    replace(ctx.0)
}
/// Replay only the second scratch in a deliberately invalid detector sample.
pub fn verify(run: impl FnOnce() -> VerificationOutput) -> VerificationOutput {
    let mut sample = None;
    update(|c| {
        if c.key.name == "v2" {
            sample = Some(c.sample.clone());
        }
    });
    if let Some(previous) = sample.as_ref().and_then(|s| s.replay.get()) {
        return previous.clone();
    }
    let result = run();
    if let Some(s) = sample
        && s.save
    {
        assert!(s.replay.set(result.clone()).is_ok());
    }
    result
}
/// Observe real backend launch separately from query participation.
pub fn launch(ok: bool) -> bool {
    let mut substitute = false;
    update(|c| {
        assert!(c.launched.replace(ok).is_none());
        substitute = c.sample.substitute && c.key.name == "v2";
    });
    substitute
}
/// Create an independent record at the proof boundary.
pub fn proof(digest: &str, options: ProofOptions) -> Guard {
    let mut ctx = capture();
    if let Some(c) = &mut ctx.0 {
        update(|outer| {
            outer.launched = None;
            outer.key.occurrence += 1;
        });
        if c.key.occurrence > 0 && c.key.role != "promoted" {
            c.key.role = "sensitivity";
        }
        let record = Arc::new(Record {
            key: c.key.clone(),
            options,
            digest: digest.to_owned(),
            launched: c.launched,
            raw: Mutex::new(Vec::with_capacity(16)),
            finished: OnceLock::new(),
            flows: OnceLock::new(),
        });
        c.sample.records.lock().unwrap().push(record.clone());
        c.proof = Some(record);
    }
    replace(ctx.0)
}
/// Capture raw solver output before semantic remapping.
pub fn query(script: &str, result: &SmtResult) {
    update(|c| {
        c.proof
            .as_ref()
            .unwrap()
            .raw
            .lock()
            .unwrap()
            .push((script.to_owned(), result.clone()));
    });
}
/// Distinguish static rejection from a completed proof.
pub fn finish(report: Option<&SmtReport>) {
    update(|c| {
        c.proof
            .as_ref()
            .unwrap()
            .finished
            .set(report.cloned())
            .unwrap();
    });
}
/// Allocate a disjoint slot per model, including repeated FQNs.
pub fn inventory(models: &[FlowModel]) -> std::ops::Range<usize> {
    update(|c| {
        c.proof
            .as_ref()
            .unwrap()
            .flows
            .set(
                models
                    .iter()
                    .map(|m| Slot {
                        name: m.flow_fqn.clone(),
                        result: OnceLock::new(),
                    })
                    .collect(),
            )
            .unwrap();
    });
    0..models.len()
}
/// Scope the compile ordinal around the exact invocation.
pub fn ordinal(i: usize) -> Guard {
    let mut ctx = capture();
    if let Some(c) = &mut ctx.0 {
        c.ordinal = Some(i);
    }
    replace(ctx.0)
}
/// Check recursive depth on the actual compiled model, once per search.
pub fn start_bfs(model: &FlowModel) -> Active {
    update(|c| {
        assert_eq!(
            c.proof.as_ref().unwrap().flows()[c.ordinal.unwrap()].name,
            model.flow_fqn
        );
        if model.flow_fqn.starts_with("App::NegGuard::") {
            let mut pred = &model.invariants[0].pred;
            for _ in 0..24 {
                let SigmaPred::And(left, right) = pred else {
                    panic!("expected left-nested predicate")
                };
                assert!(matches!(**right, SigmaPred::MachineStateEq { .. }));
                pred = left;
            }
            assert!(matches!(pred, SigmaPred::MachineStateEq { .. }));
        }
    });
    active(false)
}
/// Commit a completion only after unfiltered exploration returns.
pub fn completed(v: &FlowVerdict) {
    update(|c| {
        let slot = &c.proof.as_ref().unwrap().flows()[c.ordinal.unwrap()];
        assert_eq!(slot.name, v.flow_fqn);
        slot.result
            .set((v.states_explored, v.status.clone()))
            .unwrap();
        if v.flow_fqn.starts_with("App::NegGuard::") {
            assert_eq!(v.status, VerdictStatus::Violated);
            assert!(
                v.counterexamples
                    .iter()
                    .flat_map(|x| &x.steps)
                    .filter_map(|s| s.snapshot.as_ref())
                    .flat_map(|s| &s.machines)
                    .any(|m| m.state == "'Bad'")
            );
        }
    });
}
/// Record a batch falling back on exhausted capacity or a failed spawn.
pub(super) fn fallback() {
    update(|c| {
        if c.sample.detailed {
            c.sample.activity.fallbacks.fetch_add(1, Relaxed);
        }
    });
}

/// Identify the active proof for targeted panic and scheduling controls.
pub(super) fn current_key() -> Key {
    LOCAL.with_borrow(|ctx| ctx.as_ref().unwrap().key.clone())
}

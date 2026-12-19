//! Closed staged obligations. Only generated integer terms enter this layer.
//! The caller independently evaluates returned tuples over the typed prefix.
use std::fmt::Write as _;

use super::assignment;
use super::encode::format_i128_smt;
use crate::check::smt_solver::staged::{
    Backend, CommittedBatch, ProtocolError, Session, TentativeStatus,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Missing,
    Budget,
}

impl From<ProtocolError> for Error {
    fn from(_: ProtocolError) -> Self {
        Self::Missing
    }
}

#[derive(Debug, Default)]
pub struct Solver {
    pub(crate) backend: Backend,
    attempts: Vec<Attempt>,
    pub(crate) interrupt: Option<usize>,
    pub(crate) guard_control: Option<GuardInjection>,
    pub(crate) guards: Vec<GuardBatch>,
}

#[derive(Debug)]
struct Attempt {
    header: String,
    base: String,
    values: Vec<i64>,
    offset: usize,
    probes: Vec<Probe>,
    committed: Option<CommittedBatch>,
    replies: Vec<&'static str>,
    interrupt: Option<usize>,
}

#[derive(Debug, Clone, Copy)]
enum Probe {
    Feasible,
    AtMost(usize, i64),
    Fixed,
}

/// Charge before encoding or submitting the next status query.
/// # Errors
/// Returns the query budget error on the first excess.
pub fn charge_query(budget: &mut usize) -> Result<(), Error> {
    *budget = budget.checked_sub(1).ok_or(Error::Budget)?;
    Ok(())
}
/// Format a signed checked integer with the shared SMT encoder.
pub fn numeral(n: i64) -> String {
    format_i128_smt(n.into())
}

impl Attempt {
    fn new(bounds: &[(i64, i64)], formula: &str) -> Self {
        let quantified = formula.contains("(exists") || formula.contains("(forall");
        let logic = if quantified { "LIA" } else { "QF_LIA" };
        let mut header = format!("(set-logic {logic})\n");
        let mut base = String::new();
        if bounds.is_empty() {
            base.push_str(formula);
        } else {
            base.push_str("(and");
            for (i, &(lo, hi)) in bounds.iter().enumerate() {
                let _ = writeln!(header, "(declare-const v{i} Int)");
                let _ = write!(
                    base,
                    " (<= {} v{i}) (<= v{i} {})",
                    format_i128_smt(lo.into()),
                    format_i128_smt(hi.into())
                );
            }
            let _ = write!(base, " {formula})");
        }
        Self {
            header,
            base,
            values: Vec::new(),
            offset: 0,
            probes: Vec::new(),
            committed: None,
            replies: Vec::new(),
            interrupt: None,
        }
    }

    // Store common clauses and fixed slots once per obligation. Recover the exact
    // request even for an attempt abandoned part way through a later slot.
    fn script(&self, probe: Probe) -> String {
        if matches!(probe, Probe::Feasible)
            || matches!(probe, Probe::Fixed) && self.values.is_empty()
        {
            return format!("{}(assert {})\n", self.header, self.base);
        }
        let count = if let Probe::AtMost(index, _) = probe {
            index
        } else {
            self.values.len()
        };
        let mut script = format!("{}(assert (and {}", self.header, self.base);
        for (i, &v) in self.values.iter().take(count).enumerate() {
            let i = i + self.offset;
            let _ = write!(script, " (= v{i} {})", format_i128_smt(v.into()));
        }
        if let Probe::AtMost(i, v) = probe {
            let i = i + self.offset;
            let _ = write!(script, " (<= v{i} {})", format_i128_smt(v.into()));
        }
        script.push_str("))\n");
        script
    }

    fn query(
        &mut self,
        session: &mut Session,
        probe: Probe,
        budget: &mut usize,
    ) -> Result<bool, Error> {
        if self.interrupt == Some(self.probes.len()) {
            return Err(Error::Missing);
        }
        charge_query(budget)?;
        self.probes.push(probe);
        let reply = session.check(&self.script(probe));
        self.replies.push(match reply {
            Ok(TentativeStatus::Sat) => "sat",
            Ok(TentativeStatus::Unsat) => "unsat",
            Err(ProtocolError::Unknown) => "unknown",
            Err(_) => "error",
        });
        Ok(reply? == TentativeStatus::Sat)
    }

    fn search(
        &mut self,
        session: &mut Session,
        bounds: &[(i64, i64)],
        budget: &mut usize,
    ) -> Result<bool, Error> {
        if !self.query(session, Probe::Feasible, budget)? {
            return Ok(false);
        }
        for (index, &interval) in bounds.iter().enumerate() {
            let value = assignment::least(interval, |mid| {
                self.query(session, Probe::AtMost(index, mid), budget)
            })?;
            self.values.push(value);
        }
        if !self.query(session, Probe::Fixed, budget)?
            || !super::evaluate::bounded(bounds, &self.values)
        {
            return Err(Error::Missing);
        }
        Ok(true)
    }
    fn execute(
        &mut self,
        mut session: Session,
        bounds: &[(i64, i64)],
        budget: &mut usize,
        validate: impl FnOnce(Option<&[i64]>) -> bool,
    ) -> Result<Option<Vec<i64>>, Error> {
        let sat = self.search(&mut session, bounds, budget)?;
        if !validate(sat.then_some(self.values.as_slice())) {
            return Err(Error::Missing);
        }
        let committed = session.finish()?;
        if committed.statuses.len() != self.probes.len() {
            return Err(Error::Missing);
        }
        self.committed = Some(committed);
        Ok(sat.then(|| self.values.clone()))
    }
}

impl Solver {
    /// Identity of the first framed backend in this assessment.
    pub(crate) fn backend(&self) -> (&'static str, Option<String>) {
        self.backend
            .versions()
            .first()
            .map_or(("none", None), |v| ("z3", Some(v.clone())))
    }

    /// Check a generated Boolean expression under v0, v1, ... bounds. SAT
    /// provides the lexicographically least tuple for independent validation.
    ///
    /// # Errors
    /// The remaining status budget was exhausted or the batch is inconclusive.
    pub(crate) fn solve(
        &mut self,
        bounds: &[(i64, i64)],
        formula: &str,
        budget: &mut usize,
    ) -> Result<Option<Vec<i64>>, Error> {
        self.solve_checked(bounds, formula, budget, |_| true)
    }

    /// Check an independent predicate before promoting any assignment.
    ///
    /// # Errors
    /// An invalid tuple or invalid absence discards all dependent probes.
    pub(crate) fn solve_checked(
        &mut self,
        bounds: &[(i64, i64)],
        formula: &str,
        budget: &mut usize,
        validate: impl FnOnce(Option<&[i64]>) -> bool,
    ) -> Result<Option<Vec<i64>>, Error> {
        if *budget == 0 || bounds.len() > 4096 {
            return Err(Error::Budget);
        }
        let session = self.backend.start()?;
        let mut attempt = Attempt::new(bounds, formula);
        {
            attempt.interrupt = self.interrupt;
        }
        let answer = attempt.execute(session, bounds, budget, validate);
        self.attempts.push(attempt);
        answer
    }

    /// One framed obligation covers the quantified challenge, fixed-input
    /// recheck and independent search for a concrete legal output. The two
    /// attempts share a session. Neither can publish a result before finish.
    ///
    /// # Errors
    /// Refuses uncommitted status, contradictory evidence and budget excess.
    pub(crate) fn contract(
        &mut self,
        inputs: &[(i64, i64)],
        outputs: &[(i64, i64)],
        clauses: &str,
        permitted: Option<&str>,
        budget: &mut usize,
    ) -> Result<Option<ContractAnswer>, Error> {
        if *budget == 0 || inputs.len() + outputs.len() > 4096 {
            return Err(Error::Budget);
        }
        if outputs.is_empty() || inputs.iter().chain(outputs).any(|(a, b)| a > b) {
            return Err(Error::Missing);
        }
        let mut binders = String::new();
        let mut terms = String::new();
        for (i, &(a, b)) in outputs.iter().enumerate() {
            if i > 0 {
                binders.push(' ');
            }
            let index = i + inputs.len();
            let _ = write!(binders, "(v{index} Int)");
            let _ = write!(
                terms,
                " (<= {} v{index}) (<= v{index} {})",
                format_i128_smt(a.into()),
                format_i128_smt(b.into())
            );
        }
        let legal = format!("(and{terms} {clauses})");
        let question = format!("(not (exists ({binders}) {legal}))");
        let question =
            permitted.map_or_else(|| question.clone(), |p| format!("(and {p} {question})"));
        let mut session = self.backend.start()?;
        let first = self.attempts.len();
        self.attempts.push(Attempt::new(inputs, &question));
        let challenge = &mut self.attempts[first];
        let bad = challenge.search(&mut session, inputs, budget)?;
        if !bad {
            if let Some(condition) = permitted {
                let mut probe = Attempt::new(inputs, condition);
                let found = probe.search(&mut session, inputs, budget);
                let row = probe.values.clone();
                self.attempts.push(probe);
                if !found? {
                    let committed = session.finish()?;
                    if committed.statuses.len()
                        != self.attempts[first..]
                            .iter()
                            .map(|a| a.probes.len())
                            .sum::<usize>()
                    {
                        return Err(Error::Missing);
                    }
                    self.attempts[first].committed = Some(committed);
                    return Ok(None);
                }
                // Keep the recheck after all adaptive allowed-input probes
                // in the exact order observed by the subprocess.
                let mut recheck = Attempt::new(inputs, &question);
                recheck.values = row;
                self.attempts.push(recheck);
            } else {
                challenge.values.extend(inputs.iter().map(|(a, _)| *a));
            }
            let challenge = self.attempts.last_mut().ok_or(Error::Missing)?;
            if challenge.query(&mut session, Probe::Fixed, budget)? {
                return Err(Error::Missing);
            }
        }
        let row = self.attempts.last().ok_or(Error::Missing)?.values.clone();
        let mut fixed = Attempt::new(outputs, "true");
        fixed.offset = inputs.len();
        fixed.header = "(set-logic QF_LIA)\n".into();
        for index in 0..inputs.len() + outputs.len() {
            let _ = writeln!(fixed.header, "(declare-const v{index} Int)");
        }
        fixed.base = "(and".into();
        for (i, &n) in row.iter().enumerate() {
            let _ = write!(fixed.base, " (= v{i} {})", format_i128_smt(n.into()));
        }
        let _ = write!(fixed.base, " {legal})");
        self.attempts.push(fixed);
        let output = self.attempts.last_mut().ok_or(Error::Missing)?;
        let ok = output.search(&mut session, outputs, budget)?;
        if ok == bad {
            return Err(Error::Missing);
        }
        let values = ok.then(|| output.values.clone());
        let committed = session.finish()?;
        if committed.statuses.len()
            != self.attempts[first..]
                .iter()
                .map(|a| a.probes.len())
                .sum::<usize>()
        {
            return Err(Error::Missing);
        }
        self.attempts[first].committed = Some(committed);
        Ok(Some(ContractAnswer {
            inputs: row,
            outputs: values,
        }))
    }

    /// A controlled inconclusive feasibility probe. Keep the responder's
    /// identity out of the selected backend, and never consume an answer
    /// from this session as proof.
    pub(crate) fn unanswered(
        &mut self,
        command: std::process::Command,
        bounds: &[(i64, i64)],
        formula: &str,
        budget: &mut usize,
    ) -> Result<(), Error> {
        if *budget == 0 || bounds.len() > 4096 {
            return Err(Error::Budget);
        }
        let mut responder = Backend::default();
        responder.command = Some(command);
        let mut session = responder.start()?;
        let mut attempt = Attempt::new(bounds, formula);
        let answer = attempt.query(&mut session, Probe::Feasible, budget);
        let unknown = attempt.replies.as_slice() == ["unknown"];
        self.attempts.push(attempt);
        if unknown && answer == Err(Error::Missing) {
            Ok(())
        } else {
            Err(Error::Missing)
        }
    }

    /// Only semantically accepted and cleanly terminated attempts commit.
    pub(crate) fn last_committed(&self) -> bool {
        self.attempts.last().is_some_and(|a| a.committed.is_some())
    }

    /// Sent scripts, including abandoned probes for local inspection.
    pub(crate) fn scripts(&self) -> impl Iterator<Item = String> {
        self.attempts
            .iter()
            .flat_map(|a| a.probes.iter().map(|&p| a.script(p)))
    }

    /// Tentative transcript, never used to make kernel decisions.
    pub(crate) fn statuses(&self) -> impl Iterator<Item = &'static str> {
        self.attempts.iter().flat_map(|a| a.replies.iter().copied())
    }

    /// Includes identity changes on rejected attempts.
    pub(crate) fn versions(&self) -> &[String] {
        self.backend.versions()
    }

    /// For local inspection only, including rejected assignments.
    pub(crate) fn last_values(&self) -> Option<&[i64]> {
        self.attempts.last().map(|a| a.values.as_slice())
    }
}

pub struct ContractAnswer {
    pub inputs: Vec<i64>,
    pub outputs: Option<Vec<i64>>,
}

/// Optional explicit transport for cross-checking concrete guard partitions.
pub struct GuardControl {
    pub baseline: std::process::Command,
    pub first: GuardInjection,
}

/// First exchange only. Subsequent independent guards use fresh processes.
#[derive(Debug)]
pub struct GuardInjection {
    pub command: std::process::Command,
    pub fault: Option<crate::check::smt_solver::staged::Direction>,
    pub abort_after: Option<usize>,
}

/// Local transcript for one guarded transfer, including discarded statuses.
#[derive(Debug)]
pub struct GuardBatch {
    pub scripts: [String; 2],
    pub tentative: Vec<bool>,
    pub queries: usize,
    pub committed: Option<CommittedBatch>,
    pub failure: Option<ProtocolError>,
    pub reaped: bool,
}

impl GuardBatch {
    fn check(
        &mut self,
        backend: &mut Backend,
        feasible: [bool; 2],
        abort_after: Option<usize>,
        budget: &mut usize,
    ) -> Result<Option<CommittedBatch>, ProtocolError> {
        if *budget == 0 {
            return Ok(None);
        }
        let mut session = backend.start()?;
        for (script, truth) in self.scripts.iter().zip(feasible) {
            if charge_query(budget).is_err() {
                return Ok(None);
            }
            self.queries += 1;
            let response = session.check(script)? == TentativeStatus::Sat;
            self.tentative.push(response);
            if response != truth || abort_after == Some(self.queries) {
                return Err(ProtocolError::Abort);
            }
        }
        session.finish().map(Some)
    }
}

impl Solver {
    pub(crate) const fn check_guards(&self) -> bool {
        self.guard_control.is_some() || !self.guards.is_empty()
    }

    /// Check both concrete sets before publishing a split in operational search.
    ///
    /// # Errors
    /// No arm can be pruned when either side is unresolved.
    pub(crate) fn guard(&mut self, feasible: [bool; 2], budget: &mut usize) -> Result<(), Error> {
        use std::sync::atomic::Ordering;
        let mut batch = GuardBatch {
            scripts: feasible
                .map(|truth| Attempt::new(&[], &truth.to_string()).script(Probe::Feasible)),
            tentative: Vec::new(),
            queries: 0,
            committed: None,
            failure: None,
            reaped: false,
        };
        let reaped = self.backend.reaped.load(Ordering::SeqCst);
        let mut abort_after = None;
        let restore = self.guard_control.take().map(|injection| {
            self.backend.fault = injection.fault;
            abort_after = injection.abort_after;
            self.backend.command.replace(injection.command)
        });
        let result = batch.check(&mut self.backend, feasible, abort_after, budget);
        if let Some(command) = restore {
            self.backend.command = command;
            self.backend.fault = None;
        }
        batch.reaped = self.backend.reaped.load(Ordering::SeqCst) == reaped + 1;
        let outcome = match result {
            Ok(None) => Err(Error::Budget),
            Ok(Some(values)) => {
                batch.committed = Some(values);
                Ok(())
            }
            Err(error) => {
                batch.failure = Some(error);
                Err(Error::Missing)
            }
        };
        self.guards.push(batch);
        outcome
    }
}

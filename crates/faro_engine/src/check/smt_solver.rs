//! AST-independent SMT-LIB2 solver trait, null solver, `z3 -in` subprocess adapter, and report types.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use crate::diag::Span;

#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod staged;

/// Result of a single SMT-LIB2 satisfiability query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SmtResult {
    Sat,
    Unsat { core: Vec<String> },
    Unknown(String),
}

/// Summary of `E2b` SMT realizability queries over a catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmtReport {
    pub solver: String,
    pub queries: Vec<SmtQueryOutcome>,
}

/// Outcome of a single port realizability SMT query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmtQueryOutcome {
    pub port_fqn: String,
    pub rel_path: String,
    pub span: Span,
    pub script: String,
    pub result: SmtResult,
}

/// Abstract SMT-LIB2 backend (`z3 -in`, null solver, or deterministic test mock).
pub trait SmtSolver {
    fn name(&self) -> &'static str;
    fn check_script(&mut self, script: &str) -> SmtResult;
}

/// Zero-dependency fallback solver used when `z3` is absent or disabled.
#[derive(Debug, Default)]
pub struct NullSolver;

impl SmtSolver for NullSolver {
    fn name(&self) -> &'static str {
        "none"
    }

    fn check_script(&mut self, _script: &str) -> SmtResult {
        SmtResult::Unknown("no_solver".to_owned())
    }
}

/// Persistent `z3 -in` subprocess speaking SMT-LIB2 (`reset`/`check-sat`).
pub struct Z3SubprocessSolver {
    process: Option<Z3Process>,
    was_available: bool,
}

struct Z3Process {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Default for Z3SubprocessSolver {
    fn default() -> Self {
        Self::try_spawn()
    }
}

impl Z3SubprocessSolver {
    fn spawn_process() -> Option<Z3Process> {
        Self::spawn_with(Command::new("z3").arg("-in"))
    }

    fn spawn_with(command: &mut Command) -> Option<Z3Process> {
        #[cfg(all(test, feature = "m9-stage"))]
        crate::candidate::inspection::SPAWN_ATTEMPTS.with(|n| n.set(n.get() + 1));
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()
            .and_then(|mut child| {
                #[cfg(all(test, feature = "m9-stage"))]
                crate::candidate::inspection::SPAWNS.with(|n| n.set(n.get() + 1));
                let stdin = child.stdin.take()?;
                let stdout = BufReader::new(child.stdout.take()?);
                Some(Z3Process {
                    child,
                    stdin,
                    stdout,
                })
            })
    }

    /// Attempts to spawn `z3 -in`; gracefully falls back to unavailable (`UNKNOWN(no_solver)`).
    #[must_use]
    pub fn try_spawn() -> Self {
        let process = Self::spawn_process();
        let was_available = process.is_some();
        Self {
            process,
            was_available,
        }
    }

    /// Returns `true` if a live `z3` subprocess is running.
    #[must_use]
    pub const fn is_available(&self) -> bool {
        self.process.is_some()
    }

    /// Read the version from the actual solver process used by a staged
    /// assessment. Unknown identity can never authorize evidence reuse.
    #[cfg(feature = "m9-stage")]
    pub(crate) fn staged_version(&mut self) -> Option<String> {
        let proc = self.process.as_mut()?;
        writeln!(proc.stdin, "(get-info :version)").ok()?;
        proc.stdin.flush().ok()?;
        let mut response = String::new();
        proc.stdout.read_line(&mut response).ok()?;
        let version = response
            .trim()
            .strip_prefix("(:version \"")?
            .strip_suffix("\")")?;
        (!version.is_empty() && version.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
            .then(|| version.to_owned())
    }
    fn recycle(&mut self) {
        if let Some(mut proc) = self.process.take() {
            let _ = proc.child.kill();
            let _ = proc.child.wait();
        }
        if self.was_available {
            self.process = Self::spawn_process();
        }
    }
}

impl Drop for Z3SubprocessSolver {
    fn drop(&mut self) {
        if let Some(mut proc) = self.process.take() {
            let _ = writeln!(proc.stdin, "(exit)");
            let _ = proc.stdin.flush();
            if !matches!(proc.child.try_wait(), Ok(Some(_))) {
                let _ = proc.child.kill();
                let _ = proc.child.wait();
            }
        }
    }
}

impl SmtSolver for Z3SubprocessSolver {
    fn name(&self) -> &'static str {
        if self.process.is_some() || self.was_available {
            "z3"
        } else {
            "none"
        }
    }

    fn check_script(&mut self, script: &str) -> SmtResult {
        if self.process.is_none() {
            if !self.was_available {
                return SmtResult::Unknown("no_solver".to_owned());
            }
            self.process = Self::spawn_process();
            if self.process.is_none() {
                return SmtResult::Unknown("solver_crashed".to_owned());
            }
        }
        let Some(proc) = &mut self.process else {
            return SmtResult::Unknown("solver_crashed".to_owned());
        };
        if writeln!(proc.stdin, "(reset)\n{script}\n(check-sat)").is_err()
            || proc.stdin.flush().is_err()
        {
            self.recycle();
            return SmtResult::Unknown("solver_io_error".to_owned());
        }
        let mut line = String::new();
        match proc.stdout.read_line(&mut line) {
            Ok(0) | Err(_) => {
                self.recycle();
                return SmtResult::Unknown("solver_read_error".to_owned());
            }
            Ok(_) => {}
        }
        let result = parse_smt_response(&line);
        if matches!(&result, SmtResult::Unknown(r) if r.starts_with("unexpected_solver_output:")) {
            self.recycle();
        }
        result
    }
}

/// Parses a single-line SMT-LIB2 `(check-sat)` response (`sat`, `unsat`, `unknown`).
#[must_use]
pub fn parse_smt_response(line: &str) -> SmtResult {
    match line.trim() {
        "sat" => SmtResult::Sat,
        "unsat" => SmtResult::Unsat { core: Vec::new() },
        "unknown" => SmtResult::Unknown("solver_unknown".to_owned()),
        other => SmtResult::Unknown(format!("unexpected_solver_output:{other}")),
    }
}

//! A fresh process per logical obligation. Tentative answers may guide subsequent
//! probes in this process only. An error poisons the entire session.
mod frame;

use std::io::{BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use super::{Z3Process, Z3SubprocessSolver};
use frame::{Frame, Response};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolError {
    Absent,
    Start,
    Status,
    End,
    Oversize,
    Eof,
    Io,
    Version,
    Identity,
    Unknown,
    Trailer,
    Exit,
    Abort,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TentativeStatus {
    Sat,
    Unsat,
}

/// Only produced after successful exit and clean EOF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommittedBatch {
    pub id: u64,
    pub version: String,
    pub statuses: Vec<bool>,
}

#[derive(Default, Debug)]
pub struct Backend {
    next: u64,
    versions: Vec<String>,
    pub(crate) command: Option<std::process::Command>,
    pub(crate) padding: usize,
    pub(crate) timeout: Option<Duration>,
    pub(crate) fault: Option<Direction>,
    pub(crate) reaped: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl Backend {
    /// Includes quarantined identities for local inspection.
    pub(crate) fn versions(&self) -> &[String] {
        &self.versions
    }

    /// Start a fresh process, checking its own version before any status query.
    ///
    /// # Errors
    /// Missing backend or invalid framed version response.
    pub(crate) fn start(&mut self) -> Result<Session, ProtocolError> {
        self.next = self.next.checked_add(1).ok_or(ProtocolError::Abort)?;
        let timeout = self.timeout.unwrap_or(Duration::from_mins(2));
        let process = {
            self.command.as_mut().map_or_else(
                Z3SubprocessSolver::spawn_process,
                Z3SubprocessSolver::spawn_with,
            )
        };
        let process = process.ok_or(ProtocolError::Absent)?;
        let mut session = Session::new(process, self.next, timeout);
        {
            session.reaped = self.reaped.clone();
        }
        let frame = Frame::new(self.next, 0);
        let request = frame.request("(get-info :version)\n");
        let Response::Version(version) = session.exchange(Some(&frame), request)? else {
            return Err(ProtocolError::Version);
        };
        self.versions.push(version.clone());
        // Preserve the local transcript, but never commit across identities.
        session.quarantined = self.versions.first() != Some(&version);
        session.batch.version = version;
        {
            session.padding = self.padding;
            session.fault = self.fault;
        }
        Ok(session)
    }
}

// One owner outside blocking I/O. It kills and reaps on cancellation or
// timeout. A watchdog failure aborts the *run*, never an UNKNOWN verdict.
enum Control {
    Arm,
    Cancel,
    Finish,
}

fn supervise(mut child: Child, rx: &Receiver<Control>, timeout: Duration) -> bool {
    loop {
        match rx.recv_timeout(timeout) {
            Ok(Control::Arm) => (),
            Ok(Control::Finish) => {
                let start = Instant::now();
                while start.elapsed() < timeout {
                    match child.try_wait() {
                        Ok(Some(status)) => return status.success(),
                        Ok(None) => thread::sleep(Duration::from_millis(1)),
                        Err(_) => break,
                    }
                }
                abort(child);
            }
            Ok(Control::Cancel) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = child.kill();
                if child.wait().is_err() {
                    std::process::exit(87);
                }
                return false;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => abort(child),
        }
    }
}

fn abort(mut child: Child) -> ! {
    let _ = child.kill();
    std::process::exit(if child.wait().is_ok() { 86 } else { 87 })
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Direction {
    Read,
    Write,
    Both,
}

pub struct Session {
    control: Sender<Control>,
    child: Option<thread::JoinHandle<bool>>,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    batch: CommittedBatch,
    quarantined: bool,
    timeout: Duration,
    padding: usize,
    fault: Option<Direction>,
    reaped: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl Session {
    fn new(process: Z3Process, id: u64, timeout: Duration) -> Self {
        let Z3Process {
            child,
            stdin,
            stdout,
        } = process;
        let (control, rx) = mpsc::channel();
        Self {
            control,
            child: Some(thread::spawn(move || supervise(child, &rx, timeout))),
            input: Some(stdin),
            output: stdout,
            quarantined: false,
            batch: CommittedBatch {
                id,
                version: String::new(),
                statuses: Vec::new(),
            },
            timeout,
            padding: 0,
            fault: None,
            reaped: std::sync::Arc::default(),
        }
    }

    /// # Errors
    /// An incomplete, inconclusive or malformed exchange aborts the batch.
    pub(crate) fn check(&mut self, script: &str) -> Result<TentativeStatus, ProtocolError> {
        let mut frame = Frame::new(self.batch.id, self.batch.statuses.len() + 1);
        if self.padding > 0 {
            // Boundary probes use an UNSAT response and two distinct echoes.
            let overhead = frame.start.len() + frame.end.len() + "unsat\n\n\n".len();
            frame.end.extend(std::iter::repeat_n(
                'x',
                self.padding.saturating_sub(overhead),
            ));
        }
        let Response::Status(sat) = self.exchange(Some(&frame), frame.request(script))? else {
            return Err(ProtocolError::Status);
        };
        self.batch.statuses.push(sat);
        Ok(if sat {
            TentativeStatus::Sat
        } else {
            TentativeStatus::Unsat
        })
    }

    fn exchange(
        &mut self,
        frame: Option<&Frame>,
        request: String,
    ) -> Result<Response, ProtocolError> {
        let Self {
            input,
            output,
            control,
            timeout,
            ..
        } = self;
        control
            .send(Control::Arm)
            .map_err(|_| ProtocolError::Abort)?;
        let fault = self.fault.take();
        let result = thread::scope(|scope| {
            let (tx, rx) = mpsc::channel();
            let reader = tx.clone();
            scope.spawn(move || {
                let answer = if matches!(fault, Some(Direction::Read | Direction::Both)) {
                    Err(ProtocolError::Io)
                } else {
                    match frame {
                        Some(fr) => fr.read(output),
                        None => frame::eof(output),
                    }
                };
                let _ = reader.send(answer.map(Some));
            });
            scope.spawn(move || {
                let sent = if matches!(fault, Some(Direction::Write | Direction::Both)) {
                    Err(ProtocolError::Io)
                } else {
                    input.as_mut().ok_or(ProtocolError::Abort).and_then(|pipe| {
                        pipe.write_all(request.as_bytes())
                            .and_then(|()| pipe.flush())
                            .map_err(|_| ProtocolError::Io)
                    })
                };
                if frame.is_none() {
                    input.take();
                }
                let _ = tx.send(sent.map(|()| None));
            });
            let mut answer = None;
            let mut failed = None;
            for _ in 0..2 {
                // Both workers must report completion even after cancellation.
                // Bound cleanup as well as a wedged exchange before scope joins.
                let wait = if failed.is_none() {
                    *timeout + Duration::from_secs(2)
                } else {
                    Duration::from_secs(2)
                };
                match rx.recv_timeout(wait) {
                    Ok(Ok(response)) => answer = response.or(answer),
                    Ok(Err(error)) => {
                        let _ = control.send(Control::Cancel);
                        failed.get_or_insert(error);
                    }
                    Err(_) => std::process::exit(87),
                }
            }
            if let Some(error) = failed {
                return Err(error);
            }
            answer.ok_or(ProtocolError::Abort)
        });
        if result.is_err() {
            self.close(Control::Cancel);
        }
        result
    }

    fn close(&mut self, action: Control) -> bool {
        let Some(child) = self.child.take() else {
            return false;
        };
        let _ = self.control.send(action);
        self.input.take();
        let success = child.join().unwrap_or_else(|_| std::process::exit(87));
        self.reaped
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        success
    }

    /// # Errors
    /// A trailer, failed exit or aborted session invalidates every answer.
    pub(crate) fn finish(mut self) -> Result<CommittedBatch, ProtocolError> {
        self.exchange(None, "(exit)\n".to_owned())?;
        if !self.close(Control::Finish) {
            return Err(ProtocolError::Exit);
        }
        if self.quarantined {
            return Err(ProtocolError::Identity);
        }
        Ok(self.batch.clone())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close(Control::Cancel);
    }
}

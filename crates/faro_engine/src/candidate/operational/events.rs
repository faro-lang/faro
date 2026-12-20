//! Typed observations for all incoming edges, including revisits and cutoffs.
use super::{BTreeMap, BTreeSet, report::Family};
use crate::check::e3::{
    explore::{BlockedBy, State, commit::Writer},
    model::operational::{Channel, Choice},
};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cause {
    Call(Channel),
    Conflict,
    Commit(Writer, bool),
    Fault,
    Acquire(Wait),
    Timer(usize, usize),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wait {
    pub actor: usize,
    pub owner: usize,
    pub pc: usize,
    pub ordinal: usize,
    pub resource: BlockedBy,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub normal: bool,
    pub source: usize,
    pub actuals: super::values::Tuple,
    pub result: super::values::Value,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operands {
    pub changes: Option<crate::check::e3::explore::effects::obligations::Changes>,
    pub disposition: Option<std::rc::Rc<crate::check::e3::explore::effects::Disposition>>,
    pub bindings: Vec<Binding>,
    pub choice: Choice,
    pub arm: usize,
    pub reads: BTreeSet<usize>,
    pub key: Option<Vec<super::values::Value>>,
    pub worlds: super::values::Space,
}
impl From<&super::paths::Alternative> for Operands {
    fn from(alt: &super::paths::Alternative) -> Self {
        Self {
            changes: None,
            disposition: None,
            bindings: alt.bindings.clone(),
            choice: alt.choice.clone(),
            arm: alt.arm,
            reads: alt.flow_reads.clone(),
            key: alt.key.clone(),
            worlds: alt.space.clone(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    pub trace: crate::check::e3::TraceStep,
    pub id: Option<super::effect_records::EventId>,
    pub timer_slots: Vec<u8>,
    pub operands: Option<std::rc::Rc<Operands>>,
    pub family: Family,
    pub parent: usize,
    pub actor: usize,
    pub cause: Cause,
    pub ready: Option<State>,
    pub staged: Option<crate::check::e3::explore::ActiveTx>,
    pub aborted: bool,
    pub effect: Option<Box<crate::check::e3::explore::attempts::Effect>>,
    pub applied: Option<bool>,
    pub after: State,
    pub destination: Option<usize>,
    pub merged: bool,
    pub charges: [usize; 5],
    pub progress: Progress,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overflow {
    pub transition: usize,
    pub instance: usize,
    pub attempted: i16,
}
/// One-shot, pre-publication corruptions for exercising the same admission
/// boundary as the unmodified run. Never part of the production capability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Probe {
    ReverseVectors,
    SwapJoins,
    ReplacePayload,
    WrongView,
    SwapSource,
    SwapSnapshot,
    ClampedCounter,
    MissingVector,
    WrongVector,
    LateModifier,
    SeedBool,
    SwappedPins,
    Argument,
    Precondition,
    Impossible,
    NonTotal,
    DropRepresentative,
    ChangeRepresentative,
    ChangeCompletion,
    Owner(usize, usize),
    Participant(usize, String, String),
    Writer(usize, String),
    Machine(usize),
    Obligation(usize),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Rejected {
    pub original: Edge,
    pub candidate: Edge,
    pub reason: &'static str,
    pub edges: usize,
    pub hits: usize,
    pub pending_hits: usize,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Events {
    pub deliveries: Vec<crate::check::e3::explore::operational::dispatch::Delivery>,
    pub deferred: BTreeSet<(Family, usize)>,
    pub inescapable: BTreeSet<(Family, usize)>,
    pub adversarial: BTreeSet<usize>,
    pub probe: Option<Probe>,
    pub rejected: Option<Box<Rejected>>,
    pub invalid: Option<&'static str>,
    pub typed_checks: BTreeMap<Family, usize>,
    pub validation: BTreeMap<Family, usize>,
    /// Exact pre-discovery edge for each exit hit, including a merged or capped successor.
    pub terminals: BTreeMap<(Family, usize), usize>,
    pub exits: BTreeMap<usize, crate::check::e3::model::checked::Occurrence>,
    pub overflows: BTreeMap<(Family, usize), Overflow>,
    /// Only nodes carrying a live external retry have retained evidence.
    pub histories:
        BTreeMap<(Family, usize), BTreeMap<usize, crate::check::e3::explore::attempts::History>>,
    pub states: BTreeMap<(Family, usize), State>,
    /// Acquisition, crash, structural channel, additional disposition and typed work.
    pub charges: BTreeMap<(Family, usize, usize), [usize; 5]>,
    /// First omitted timer ordinal and instance in the immutable policy table.
    pub timer_suffix: BTreeMap<(Family, usize), (usize, usize)>,
    /// Next writer, disposition and remaining fork count, including the denied fork.
    pub fork_suffix: BTreeMap<(Family, usize, usize), (Writer, bool, usize)>,
    pub edges: Vec<Edge>,
    pub waits: BTreeMap<(Family, usize), Vec<Wait>>,
    pub timers: Vec<(Family, usize, usize, usize, bool)>,
    pub executed: BTreeSet<Family>,
    pub roots: usize,
    pub checked: usize,
}

impl Events {
    pub(crate) fn rejection(&self) -> Option<&'static str> {
        self.invalid
            .or_else(|| self.rejected.as_ref().map(|failure| failure.reason))
    }
}

/// A path-local summary. Never union slot masks from distinct predecessors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Progress {
    pub mask: u8,
    pub last: Option<usize>,
    pub switches: u8,
}
impl Progress {
    pub(crate) fn call(&mut self, actor: usize) {
        self.mask |= 1_u8 << actor;
        if self.last.is_some_and(|prev| prev != actor) {
            self.switches = (self.switches + 1).min(2);
        }
        self.last = Some(actor);
    }
}

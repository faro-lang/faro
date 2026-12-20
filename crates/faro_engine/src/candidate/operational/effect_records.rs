//! Event and state observations retain different identities. An invocation's
//! vector, including a no-op, is part of the former only.
use super::{events::Cause, report::Family};
use crate::check::e3::explore::commit::Writer;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Participant {
    Actor(usize, usize),
    Source(usize),
    Timer(usize, usize),
    Crash(usize, usize),
    Acquire(usize, usize),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct EventId {
    pub family: Family,
    pub node: usize,
    pub participant: Participant,
    pub segment: usize,
    pub ordinal: usize,
    pub group: usize,
    pub vector: usize,
    pub writer: Option<(Writer, bool)>,
}
impl EventId {
    pub(crate) fn new(
        family: &Family,
        node: usize,
        participant: Participant,
        work: &super::EntryLedger,
    ) -> Self {
        Self {
            family: family.clone(),
            node,
            participant,
            segment: work.segments.len() - 1,
            ordinal: work.total(),
            group: 0,
            vector: 0,
            writer: None,
        }
    }
    pub(crate) fn branch(&self, cause: &Cause) -> Self {
        let mut id = self.clone();
        if let Cause::Commit(origin, applied) = cause {
            id.writer = Some((*origin, *applied));
        }
        id
    }
}

//! Executed transaction writers, independent of the last port in a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Writer {
    pub block: usize,
    pub attempt: u8,
    pub pc: usize,
    pub port: usize,
    pub schema: usize,
    pub channel: usize,
}
use super::{FlowModel, State, policies::Policies};
use crate::candidate::operational::{Reason, limits::EntryLedger};
use std::rc::Rc;

/// Reservation cursor copied into the two deterministic executions. The
/// charged prefix is transferred to the parent exactly once on agreement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Turn {
    pub table: Rc<Policies>,
    pub local: usize,
    pub total: usize,
    pub forks: usize,
    pub omitted: Vec<(Option<Writer>, Reason)>,
    pub aborted: bool,
    pub attempt: Option<super::attempts::Attempt>,
    pub disposition: Option<Rc<super::effects::Disposition>>,
    pub changes: Option<super::effects::obligations::Changes>,
    pub dispositions: Vec<bool>,
    pub flow_reads: std::collections::BTreeSet<usize>,
    pub staged: Option<super::ActiveTx>,
}
impl Turn {
    pub fn new(table: &Rc<Policies>, local: usize, work: &EntryLedger) -> Self {
        Self {
            table: table.clone(),
            local,
            total: work.total(),
            forks: 0,
            omitted: vec![],
            aborted: false,
            attempt: None,
            disposition: None,
            changes: None,
            dispositions: vec![],
            flow_reads: std::collections::BTreeSet::new(),
            staged: None,
        }
    }
    pub fn charge(&mut self, writer: Option<Writer>) -> bool {
        if let Err(r) = EntryLedger::reserve(self.local + self.forks, self.total + self.forks) {
            self.omitted.push((writer, r));
            return false;
        }
        self.forks += 1;
        true
    }
    pub fn record(
        &mut self,
        model: &FlowModel,
        before: &State,
        next: &mut State,
        actor: usize,
        pc: usize,
    ) {
        let Some(old) = before.actors[actor].active_tx.as_ref() else {
            return;
        };
        let Some(tx) = next.actors[actor].active_tx.as_mut() else {
            return;
        };
        let p = self.table.at(before, actor, pc).expect("bound call");
        let port = &model.ports[p.port];
        if (self.disposition.is_some() && port.is_external)
            || port.env_err.is_empty()
            || !port
                .writes_datastores
                .contains(&usize::from(tx.datastore_idx))
        {
            return;
        }
        let changed = old.staged_states != tx.staged_states
            || old.staged_counters != tx.staged_counters
            || old.staged_actor_obls_set != tx.staged_actor_obls_set
            || old.staged_actor_obls_clear != tx.staged_actor_obls_clear
            || old.staged_part_obls_set != tx.staged_part_obls_set
            || old.staged_part_obls_clear != tx.staged_part_obls_clear;
        if !changed {
            return;
        }
        let [schema] = port.writes_schemas.as_slice() else {
            self.omitted
                .push((None, Reason::Unsupported("ambiguous_commit_origin")));
            return;
        };
        let block = model.flows[p.flow].tx_blocks[usize::from(tx.tx_idx)].block_id;
        for channel in 0..port.env_err.len() {
            tx.origins.insert(Writer {
                block,
                attempt: before.actors[actor].tx_attempt,
                pc,
                port: p.port,
                schema: *schema,
                channel,
            });
        }
    }
}

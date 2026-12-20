//! Split by read set and retry tuple in one paid cursor. A denied group
//! leaves every already admitted alternative available to the traversal.
use super::super::events;
use super::{Alternative, Channel, EntryLedger, Result, limits};
impl Alternative {
    // Even when two worlds select the same branch, evaluating one can
    // observe a transactional machine skipped by the other. Partition
    // before applying effects so future commit checks remain path-local.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn publish(
        mut self,
        out: &mut Vec<Self>,
        reads: Vec<(std::collections::BTreeSet<usize>, events::Binding)>,
        work: &mut EntryLedger,
        local: &mut usize,
        bind: Option<&str>,
        retry: Option<&crate::check::e3::explore::attempts::Contract>,
        ordinal: usize,
    ) -> Result<()> {
        assert_eq!(self.space.len(), reads.len());
        let mut groups = std::collections::BTreeMap::<_, usize>::new();
        let rows = reads.len();
        for (i, (world, (read, binding))) in std::mem::take(&mut self.space)
            .into_iter()
            .zip(reads)
            .enumerate()
        {
            let key = retry.map(|contract| {
                contract
                    .names
                    .iter()
                    .map(|name| binding.actuals[name].clone())
                    .collect::<Vec<_>>()
            });
            let identity = (read, key);
            if let Some(&group) = groups.get(&identity) {
                out[group].bindings.push(binding);
                out[group].space.push(world);
                continue;
            }
            if !groups.is_empty() {
                work.debit(local, limits::Branch::Group)
                    .inspect_err(|reason| {
                        let kind = if retry.is_some() {
                            "retry_key"
                        } else {
                            "read_set"
                        };
                        work.deny(
                            kind,
                            &[ordinal, self.arm, groups.len(), binding.source, i],
                            rows,
                            reason,
                        );
                    })?;
            }
            groups.insert(identity.clone(), out.len());
            let mut selected = self.clone();
            if selected.choice.channel == Channel::Ok {
                selected.site.result = bind.and_then(|k| world.locals.get(k)).cloned();
            }
            selected.bindings.push(binding);
            selected.space.push(world);
            selected.flow_reads = identity.0;
            selected.key = identity.1;
            out.push(selected);
        }
        Ok(())
    }
}

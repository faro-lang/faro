//! Split by read set and retry tuple in one paid cursor. A denied group
//! leaves every already admitted alternative available to the traversal.
use super::super::events;
use super::{Channel, Choice, EntryLedger, Result, Site, Space, Value, limits};
#[derive(Clone)]
pub struct Alternative {
    pub bindings: Vec<events::Binding>,
    pub site: Site,
    pub choice: Choice,
    pub space: Space,
    pub arm: usize,
    pub key: Option<Vec<Value>>,
    pub boundary_error: bool,
    pub flow_reads: std::collections::BTreeSet<usize>,
}

impl Alternative {
    /// Preserve source ordinals even when different definitions later converge.
    pub(crate) fn grouped(&self, inputs: &Space) -> Vec<events::Grouped> {
        assert_eq!(self.bindings.len(), self.space.len());
        self.bindings
            .iter()
            .zip(&self.space)
            .enumerate()
            .map(|(ordinal, (binding, output))| events::Grouped {
                input: inputs
                    .get(binding.source)
                    .expect("verified input ordinal")
                    .clone(),
                binding: binding.clone(),
                ordinal,
                output: output.clone(),
            })
            .collect()
    }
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
        frame: &super::Frame<'_>,
        ordinal: usize,
    ) -> Result<()> {
        assert_eq!(self.space.len(), reads.len());
        let mut groups = std::collections::BTreeMap::<_, usize>::new();
        let rows = reads.len();
        let retry = frame.retry;
        let mut widths = std::collections::BTreeMap::new();
        for (i, (world, (read, binding))) in std::mem::take(&mut self.space)
            .into_iter()
            .zip(reads)
            .enumerate()
        {
            // Size typed key leaves before constructing an owned tuple.
            let mut width = 0;
            if let Some(disposition) = frame.disposition {
                width = frame.peer_width.saturating_add(disposition);
                for name in retry.into_iter().flatten() {
                    width = width.saturating_add(limits::width(
                        binding.actuals.get(name).ok_or(super::THEORY)?,
                    ));
                }
                width = width.saturating_add(limits::world_width(&world));
                limits::check("live_slots", width, limits::SLOTS)?;
            }
            let key = retry
                .map(|names| {
                    names
                        .iter()
                        .map(|name| binding.actuals.get(name).cloned().ok_or(super::THEORY))
                        .collect::<Result<Vec<_>>>()
                })
                .transpose()?;
            let identity = (read, key, binding.normal);
            if let Some(&group) = groups.get(&identity) {
                if frame.disposition.is_some() {
                    let total = widths.entry(group).or_insert(0_usize);
                    *total = total.saturating_add(limits::world_width(&world));
                    if let Err(reason) = limits::check("live_slots", *total, limits::SLOTS) {
                        out.remove(group);
                        return Err(reason);
                    }
                }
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
            widths.insert(out.len(), width);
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

pub(super) fn order(out: &mut [Alternative]) {
    out.sort_by_key(|a| (a.choice.channel != Channel::Ok, a.site.result.clone()));
}

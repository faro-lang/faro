//! Admission and slot allocation are scoped to this execution and its
//! requested observers. Check full-width settings before any narrowing.
use super::{
    BTreeMap, BTreeSet, Bindings, CheckedModel, Context, Data, DeclId, Gap, Kind, LINK, Result,
    Top, checked, count,
};
use crate::{
    candidate::{calls::bounds, properties::Test},
    check::e2_interval::checked::{Path, inhabited, seed},
};

/// Check a single actor before constructing its root or importing its effects.
pub(super) fn eligibility(input: &CheckedModel, ctx: &Context<'_>, flow: &DeclId) -> Result<Path> {
    let target = &input.facts.actors.get(flow).ok_or(LINK)?.target;
    if let Some(port) = ctx.declarations.ports.get(target) {
        return Ok(seed(port.body, &bounds::params(ctx, target)));
    }
    // Generated targets have checked signatures but no authored requires.
    let generated = input
        .lowered
        .products
        .get(&target.parent().ok_or(LINK)?)
        .and_then(|p| p.ports.get(target))
        .ok_or(LINK)?;
    Ok(seed(&generated.signature, &[]))
}

pub(super) struct Layout {
    pub crashes: bool,
    pub machines: BTreeMap<DeclId, Vec<String>>,
    pub dependencies: BTreeSet<DeclId>,
}

impl Bindings<'_> {
    pub(super) fn preflight(&self, entry: &DeclId, gaps: &mut BTreeSet<Gap>) -> Result<Layout> {
        let mut setting = |owner: &DeclId, k: &'static str, max| -> Result<()> {
            let n = self.fields(owner).number(k).ok_or(LINK)?;
            if let Err(gap) = checked::setting::<u8>(owner, k, n, max) {
                gaps.insert(gap);
            }
            Ok(())
        };
        setting(entry, "max_actors", 2)?;
        for source in &self.sources {
            setting(source, "max_events", 2)?;
            setting(source, "max_duplicates", 1)?;
        }
        match if self.effects() && !self.sources.is_empty() {
            Path::Admitted
        } else {
            eligibility(self.checked, self.ctx, entry)?
        } {
            Path::Unreachable => {
                gaps.insert(Gap::Unsupported("inadmissible_seed"));
            }
            Path::Unsettled if self.operational() => {} // checked on the actual root
            Path::Unsettled => {
                gaps.insert(Gap::Unsupported("unsettled_seed"));
            }
            Path::Admitted => {}
        }
        for &port in &self.used {
            if bounds::result(self.ctx, port).is_some_and(|t| !inhabited(&t)) {
                let d = self.ctx.declarations.ports.get(port).ok_or(LINK)?;
                let ok = crate::check::e0_resolve::collect::returns(d.body)
                    .and_then(|r| r.ok.as_ref())
                    .ok_or(LINK)?;
                gaps.insert(
                    Gap::Unsupported("unsettled_result").at(checked::Occurrence {
                        owner: port.clone(),
                        site: super::super::site(&d.file.mark(ok.span).location),
                    }),
                );
            }
        }
        // These choices are independent of all numeric conversion checks.
        // Collect each one before deciding whether a model can be built.
        let crashes = self.crashes(gaps)?;
        let machines = self.machine_layout(gaps)?;
        let dependencies = self.dependencies(&machines);
        for (kind, key, max) in [
            (Kind::Top(Top::Obligation), "obligations", 63),
            (Kind::Port, "ports", usize::from(u16::MAX)),
            (
                Kind::Top(Top::Datastore),
                "datastores",
                usize::from(u16::MAX),
            ),
        ] {
            let n = dependencies.iter().filter(|id| id.kind() == kind).count();
            if let Err(gap) = count(key, n, max) {
                gaps.insert(gap);
            }
        }
        for id in &dependencies {
            if id.kind() == Kind::Top(Top::Datastore) {
                for key in ["isolation", "commit_outcome"] {
                    match self.choice(id, key) {
                        Err(Gap::Unsupported(reason)) => {
                            gaps.insert(Gap::Policy(reason, key, Box::new(id.clone())));
                        }
                        Err(gap) => {
                            gaps.insert(gap);
                        }
                        Ok(_) => {}
                    }
                }
            }
        }
        Ok(Layout {
            crashes,
            machines,
            dependencies,
        })
    }

    fn dependencies(&self, machines: &BTreeMap<DeclId, Vec<String>>) -> BTreeSet<DeclId> {
        let mut out = BTreeSet::new();
        let lower = &self.checked.lowered;
        for flow in &self.flows {
            if let Some(blocks) = self.checked.facts.blocks.get(*flow) {
                out.extend(blocks.values().cloned());
            }
        }
        for id in self.enforced {
            if let Some(d) = self.ctx.declarations.entries.get(id) {
                out.extend(self.ctx.within(&d.file.node(d.node)).cloned());
            }
        }
        for p in lower.products.values() {
            if p.no_silent_drop
                .as_ref()
                .is_some_and(|id| self.enforced.contains(id))
            {
                out.extend(p.pending.iter().cloned());
            }
        }
        for pred in &lower.predicates {
            if self.operational()
                && (self.enforced.contains(&pred.owner) || self.used.contains(&pred.owner))
                && let Test::Table {
                    escalated: Some(id),
                    ..
                } = &pred.test
            {
                out.insert(id.clone());
            }
            if (self.enforced.contains(&pred.owner) || self.used.contains(&pred.owner))
                && let Test::Inactive(ids) = &pred.test
            {
                out.extend(ids.iter().cloned());
            }
        }
        for machine in machines.keys() {
            if let Some(d) = self.ctx.declarations.machines.get(machine) {
                out.extend(
                    self.ctx
                        .within(&d.file.mark(d.body.span))
                        .filter(|r| r.kind() == Kind::Port)
                        .cloned(),
                );
            }
            if let Some(lease) = lower.leases.get(machine) {
                out.extend(lease.operations.iter().map(|(id, _)| id.clone()));
            }
            if let Some(p) = machine
                .parent()
                .and_then(|owner| lower.products.get(&owner))
            {
                out.extend(p.triggers.iter().cloned());
            }
        }
        for id in self.used.iter().copied().chain(machines.keys()) {
            for value in self.fields(id).values.values() {
                match value {
                    Data::Resources(ids) => out.extend(ids.iter().cloned()),
                    Data::Atomic(_, Some(id)) => {
                        out.insert(id.clone());
                    }
                    _ => {}
                }
            }
        }
        for &id in &self.used {
            out.insert(id.clone());
            if let Some(d) = self.ctx.declarations.ports.get(id) {
                out.extend(
                    self.ctx
                        .within(&d.file.node(d.node))
                        .filter(|r| r.kind() == Kind::Top(Top::Obligation))
                        .cloned(),
                );
            }
            if let Some(port) = lower.ports.get(id) {
                for (from, to, _) in &port.transforms {
                    out.extend(from.iter().cloned());
                    out.insert(to.clone());
                }
            }
            if let Some(port) = id
                .parent()
                .and_then(|owner| lower.products.get(&owner))
                .and_then(|p| p.ports.get(id))
            {
                out.extend(port.pending.iter().cloned());
            }
        }
        let ancestors = out
            .iter()
            .filter(|id| matches!(id.kind(), Kind::Schema | Kind::Column))
            .filter_map(DeclId::parent)
            .collect::<Vec<_>>();
        out.extend(ancestors.iter().filter_map(DeclId::parent));
        out.extend(ancestors);
        out
    }
}

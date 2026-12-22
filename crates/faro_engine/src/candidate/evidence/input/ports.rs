//! Translate checked port effects, preserving channel, outcome and owner.
use super::{
    Bindings, CommitOutcome, Data, DeclId, FlowModel, Gap, Kind, LINK, Result, Top, checked, flag,
};
use crate::check::{e0_resolve::collect::returns, e3::model::PortDef};
use faro_syntax::diag::Span;
use faro_syntax::syntax::ast::OblMod;

#[derive(Default)]
struct Mods {
    creates: Vec<usize>,
    discharges: Vec<usize>,
    conditional: Vec<usize>,
    transforms: Vec<(Vec<usize>, usize)>,
}
impl Bindings<'_> {
    fn slots(&self, ids: &[DeclId]) -> Result<Vec<usize>> {
        ids.iter().map(|id| self.slots.get(id)).collect()
    }
    fn mods(&self, id: &DeclId, span: Span, mods: &[OblMod]) -> Result<Mods> {
        let mut out = Mods::default();
        if mods.is_empty() {
            return Ok(out);
        }
        let mut operands = Vec::new();
        if let Some(d) = self.ctx.declarations.ports.get(id) {
            operands.extend(
                self.ctx
                    .within(&d.file.mark(span))
                    .filter(|r| r.kind() == Kind::Top(Top::Obligation)),
            );
        } else {
            let owner = id.parent().ok_or(LINK)?;
            let product = self.checked.lowered.products.get(&owner).ok_or(LINK)?;
            operands.push(
                product
                    .ports
                    .get(id)
                    .and_then(|p| p.pending.as_ref())
                    .ok_or(LINK)?,
            );
        }
        let mut ids = operands.into_iter();
        let mut next = || self.slots.get(ids.next().ok_or(LINK)?);
        for m in mods {
            let (to, paths) = match m {
                OblMod::Creates(paths) => (&mut out.creates, paths),
                OblMod::Discharges(paths) => (&mut out.discharges, paths),
                OblMod::DischargesIfActive(paths) => (&mut out.conditional, paths),
                OblMod::Transforms { from, .. } => {
                    let inputs = from.iter().map(|_| next()).collect::<Result<_>>()?;
                    out.transforms.push((inputs, next()?));
                    continue;
                }
            };
            for _ in paths {
                to.push(next()?);
            }
        }
        if ids.next().is_some() {
            return Err(LINK);
        }
        Ok(out)
    }
    fn channels(
        &self,
        id: &DeclId,
        p: &mut PortDef,
        #[cfg(test)] build: Option<&mut super::Build>,
    ) -> Result<()> {
        if let Some(ret) = returns(self.port_decl(id)?) {
            if let Some(ok) = &ret.ok {
                if ok.guard.is_some() && !self.operational() {
                    return Err(Gap::Unsupported("outcome_guard"));
                }
                let mods = self.mods(id, ok.span, &ok.obl_mods)?;
                p.creates_on_ok = mods.creates;
                p.discharges_on_ok = mods.discharges;
                let conditional = mods.conditional;
                #[cfg(test)]
                let conditional = match build {
                    Some(record) => {
                        record.conditional(id, conditional, |pending| self.slots.get(pending))?
                    }
                    None => conditional,
                };
                p.discharges_if_active_on_ok = conditional;
                p.transforms_on_ok = mods.transforms;
            }
            for (env, channel) in [(true, &ret.env_err), (false, &ret.logic_err)] {
                for o in channel.iter().flatten() {
                    if o.guard.is_some() && !self.operational() {
                        return Err(Gap::Unsupported("outcome_guard"));
                    }
                    if o.obl_mods.is_empty() {
                        continue;
                    }
                    let m = self.mods(id, o.span, &o.obl_mods)?;
                    if !m.transforms.is_empty() && !self.operational() {
                        return Err(Gap::Unsupported("error_transform"));
                    }
                    if env {
                        p.creates_on_env_err.insert(o.tag.clone(), m.creates);
                        p.discharges_on_env_err.insert(o.tag.clone(), m.discharges);
                        p.discharges_if_active_on_env_err
                            .insert(o.tag.clone(), m.conditional);
                    } else {
                        p.creates_on_logic_err.insert(o.tag.clone(), m.creates);
                        p.discharges_on_logic_err
                            .insert(o.tag.clone(), m.discharges);
                        p.discharges_if_active_on_logic_err
                            .insert(o.tag.clone(), m.conditional);
                    }
                }
            }
        }
        if let Some(port) = self.checked.lowered.ports.get(id) {
            for (from, to, _) in &port.transforms {
                p.transforms_on_ok
                    .push((self.slots(from)?, self.slots.get(to)?));
            }
        }
        Ok(())
    }
    pub(super) fn port(
        &self,
        model: &FlowModel,
        id: &DeclId,
        #[cfg(test)] build: Option<&mut super::Build>,
    ) -> Result<PortDef> {
        let decl = self.port_decl(id)?;
        let mut p = checked::port(id, decl);
        if !self.used.contains(id) {
            return Ok(p);
        }
        let f = self.fields(id);
        let sig = self.checked.facts.signatures.get(id).ok_or(LINK)?;
        p.logic_err = sig.logic.keys().map(|tag| (tag.clone(), None)).collect();
        p.env_err = sig.env.keys().cloned().collect();
        p.is_external = sig.external;
        p.is_compensation = flag(f, "compensation");
        p.acquires_locks = self.slots(f.resources("acquires"))?;
        p.releases_locks = self.slots(f.resources("releases"))?;
        p.reads_schemas = self.slots(f.resources("reads"))?;
        p.writes_schemas = self.slots(f.resources("writes"))?;
        if let Some(Data::Atomic(mode, Some(resource))) = f.values.get("atomic") {
            match mode.as_str() {
                "lock" => {
                    let lock = self.slots.get(resource)?;
                    p.acquires_locks.push(lock);
                    p.releases_locks.push(lock);
                }
                "single_writer" => p.writes_schemas.push(self.slots.get(resource)?),
                "db_txn" => {
                    let store = self.slots.get(resource)?;
                    if !self.effects() {
                        p.writes_datastores.push(store);
                    }
                }
                _ => return Err(LINK),
            }
        }
        p.writes_schemas.sort_unstable();
        p.writes_schemas.dedup();
        for &schema in &p.writes_schemas {
            p.writes_datastores
                .push(model.schemas.get(schema).ok_or(LINK)?.datastore_idx);
        }
        p.writes_datastores.sort_unstable();
        p.writes_datastores.dedup();
        p.has_writes = !p.writes_datastores.is_empty();
        for &store in &p.writes_datastores {
            let d = model.datastores.get(store).ok_or(LINK)?;
            if d.commit_outcome == CommitOutcome::UnknownOnErr {
                p.commit_outcome = d.commit_outcome;
            } else {
                p.known_rollback_datastores.push(d.fqn.clone());
                p.rollback_relaxations
                    .extend(d.rollback_relaxations.clone());
            }
        }
        if p.has_writes && p.is_external && !self.operational() {
            return Err(Gap::Unsupported("mixed_effects"));
        }
        if let Some(req) = decl.body.as_ref().and_then(|b| b.requires.as_ref()) {
            use faro_syntax::syntax::authored::Role;
            let d = self.ctx.declarations.ports.get(id).ok_or(LINK)?;
            let body = d.file.child(d.node, Role::PortBody);
            let node = d.file.child(body, Role::Expression);
            if !self.operational()
                || self.effects()
                    && self
                        .sources
                        .iter()
                        .any(|source| self.fields(source).resources("dispatch").contains(id))
                || self
                    .checked
                    .lowered
                    .predicates
                    .iter()
                    .any(|p| p.owner == *id)
            {
                p.requires_preds
                    .push(self.predicate(model, id, req, d.file, node)?);
            }
        }
        self.channels(
            id,
            &mut p,
            #[cfg(test)]
            build,
        )?;
        Ok(p)
    }
}

//! Obligation lifeline strip extractor for `.faro` v0.2 `faro_render`.

use std::collections::BTreeMap;

use faro_syntax::syntax::ast::{CompMemberKind, OblMod, TopEntryKind};
use faro_syntax::syntax::ast_flow::{CompensateSection, FlowDecl, FlowStepItem, StepDecl};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e3::FlowVerdict;

use super::extract_scope::RenderScope;
use super::model::{LifelineOp, ObligationLifelineView};

#[allow(clippy::too_many_lines)]
pub(super) fn extract_flow_lifelines(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    scope: &RenderScope,
    ns: &str,
    flow_fqn: &str,
    flow: &FlowDecl,
    verdict: Option<&FlowVerdict>,
) -> Vec<ObligationLifelineView> {
    let eff_viewer = scope.effective_viewer_for(ns, Some(flow_fqn));
    let mut rows: BTreeMap<String, BTreeMap<String, Vec<LifelineOp>>> = BTreeMap::new();
    let mut steps = Vec::new();
    if let Some(sb) = &flow.steps {
        collect_steps(&sb.items, &mut steps);
    }
    if let Some(CompensateSection::Steps(cb)) = &flow.compensate {
        collect_steps(&cb.items, &mut steps);
    }

    for step in steps {
        let Some(ps) = resolved.resolve_port(ns, &step.callee) else {
            continue;
        };
        if !scope.is_port_visible_to(resolved, ps, eff_viewer) {
            continue;
        }
        let Some(pdecl) = find_port(expanded, &ps.ns, &ps.comp, &ps.name) else {
            continue;
        };
        let Some(ret) = pdecl.body.as_ref().and_then(|b| b.returns.as_ref()) else {
            continue;
        };
        let mut all_mods: Vec<&OblMod> = Vec::new();
        if let Some(ok) = &ret.ok {
            all_mods.extend(&ok.obl_mods);
        }
        if let Some(le) = &ret.logic_err {
            for o in le {
                all_mods.extend(&o.obl_mods);
            }
        }
        if let Some(ee) = &ret.env_err {
            for o in ee {
                all_mods.extend(&o.obl_mods);
            }
        }

        for om in all_mods {
            match om {
                OblMod::Creates(paths) => {
                    for p in paths {
                        if let Some(fqn) =
                            resolve_visible_obl_fqn(resolved, scope, &ps.ns, p, eff_viewer)
                        {
                            rows.entry(fqn)
                                .or_default()
                                .entry(step.name.clone())
                                .or_default()
                                .push(LifelineOp::Create);
                        }
                    }
                }
                OblMod::Discharges(paths) => {
                    for p in paths {
                        if let Some(fqn) =
                            resolve_visible_obl_fqn(resolved, scope, &ps.ns, p, eff_viewer)
                        {
                            rows.entry(fqn)
                                .or_default()
                                .entry(step.name.clone())
                                .or_default()
                                .push(LifelineOp::Discharge);
                        }
                    }
                }
                OblMod::DischargesIfActive(paths) => {
                    for p in paths {
                        if let Some(fqn) =
                            resolve_visible_obl_fqn(resolved, scope, &ps.ns, p, eff_viewer)
                        {
                            rows.entry(fqn)
                                .or_default()
                                .entry(step.name.clone())
                                .or_default()
                                .push(LifelineOp::DischargeIfActive);
                        }
                    }
                }
                OblMod::Transforms { from, to } => {
                    for p in from {
                        if let Some(fqn) =
                            resolve_visible_obl_fqn(resolved, scope, &ps.ns, p, eff_viewer)
                        {
                            rows.entry(fqn)
                                .or_default()
                                .entry(step.name.clone())
                                .or_default()
                                .push(LifelineOp::Transform);
                        }
                    }
                    if let Some(to_fqn) =
                        resolve_visible_obl_fqn(resolved, scope, &ps.ns, to, eff_viewer)
                    {
                        rows.entry(to_fqn)
                            .or_default()
                            .entry(step.name.clone())
                            .or_default()
                            .push(LifelineOp::Create);
                    }
                }
            }
        }
    }

    rows.into_iter()
        .map(|(obl_fqn, mut events)| {
            let short = obl_fqn.rsplit("::").next().unwrap_or(&obl_fqn).to_owned();
            let leaked = verdict.is_some_and(|v| {
                v.counterexamples
                    .iter()
                    .any(|c| c.code == "E_OBLIGATION_LEAK" && c.message.contains(&short))
            });
            if leaked {
                events
                    .entry("<exit>".to_owned())
                    .or_default()
                    .push(LifelineOp::Leak);
            }
            ObligationLifelineView {
                obligation_fqn: obl_fqn,
                label: short,
                events,
                leaked,
            }
        })
        .collect()
}

fn collect_steps<'a>(items: &'a [FlowStepItem], out: &mut Vec<&'a StepDecl>) {
    for it in items {
        match it {
            FlowStepItem::Step(s) => out.push(s),
            FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => collect_steps(&b.items, out),
        }
    }
}

fn find_port<'a>(
    catalog: &'a Catalog,
    ns: &str,
    comp: &str,
    port: &str,
) -> Option<&'a faro_syntax::syntax::ast::PortDecl> {
    let cf = catalog.files.get(ns)?;
    for e in &cf.file.entries {
        if let TopEntryKind::Component(c) = &e.kind
            && c.name == comp
        {
            for m in &c.members {
                if let CompMemberKind::Port(p) = &m.kind
                    && p.name == port
                {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn resolve_visible_obl_fqn(
    resolved: &ResolvedCatalog,
    scope: &RenderScope,
    ns: &str,
    p: &faro_syntax::syntax::ast::Path,
    viewer: Option<&str>,
) -> Option<String> {
    if let Some((ons, oname)) = resolved.resolve_item(ns, p) {
        scope
            .is_item_visible_to(resolved, &ons, &oname, viewer)
            .then(|| format!("{ons}::{oname}"))
    } else {
        viewer.is_none().then(|| p.segments.join("::"))
    }
}

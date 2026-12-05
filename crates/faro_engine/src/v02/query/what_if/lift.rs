//! Relaxation lifting (`assume.lift`) over `v0.2` AST nodes (restoring pessimistic defaults
//! for `commit_outcome`, `crash_model`, `timer` `unless_relaxed_by`, `relaxed_by`, and macros).

use std::collections::BTreeSet;

use faro_syntax::v02::ast::{
    AttrItem, AttrKey, AttrVal, CompMemberKind, Expr, FieldPath, MachineMember, MachineTail, Path,
    TopEntryKind,
};
use faro_syntax::v02::ast_flow::ConcurrencyBlock;

use crate::v02::catalog::Catalog;
use crate::v02::check::e0_resolve::{self, ResolvedCatalog};
use crate::v02::query::patch::PatchError;

use super::assumptions::{
    assumption_matches, call_uses_lifted_assumption, collect_local_assumptions,
    resolve_assumption_targets, simple_word_attr,
};

/// Resolves `raw_names` relaxations and lifts them from `catalog`, returning `(lifted, collateral)`.
///
/// # Errors
///
/// Returns [`PatchError`] if any name in `raw_names` is unknown or invisible from `default_ns`.
pub fn lift_assumptions(
    catalog: &mut Catalog,
    default_ns: Option<&str>,
    raw_names: &[String],
) -> Result<(BTreeSet<String>, BTreeSet<String>), Vec<PatchError>> {
    let resolved = e0_resolve::resolve_catalog(catalog);
    let resolved_fqns = resolve_assumption_targets(catalog, &resolved, default_ns, raw_names)?;
    let target_refs: BTreeSet<&str> = resolved_fqns.iter().map(String::as_str).collect();
    let collateral = lift_assumptions_resolved(catalog, &resolved, &target_refs);
    Ok((resolved_fqns, collateral))
}

/// Lifts all hooks referencing `targets` across `catalog` (full lift, including flow/macro hooks).
#[must_use]
pub fn lift_assumptions_resolved(
    catalog: &mut Catalog,
    resolved: &ResolvedCatalog,
    targets: &BTreeSet<&str>,
) -> BTreeSet<String> {
    lift_inner(catalog, resolved, targets, false)
}

/// Lifts only runtime `E3` opt-out hooks (`commit_outcome`, `crash_model`, `unless_relaxed_by`)
/// for the `defaults_bundle` stress check.
#[must_use]
pub fn lift_runtime_e3_opt_outs_resolved(
    catalog: &mut Catalog,
    resolved: &ResolvedCatalog,
    targets: &BTreeSet<&str>,
) -> BTreeSet<String> {
    lift_inner(catalog, resolved, targets, true)
}

#[allow(clippy::too_many_lines)]
fn lift_inner(
    catalog: &mut Catalog,
    resolved: &ResolvedCatalog,
    targets: &BTreeSet<&str>,
    runtime_only: bool,
) -> BTreeSet<String> {
    let mut collateral = BTreeSet::new();

    for (ns, cf) in &mut catalog.files {
        let local_asms = collect_local_assumptions(&cf.file);
        for entry in &mut cf.file.entries {
            match &mut entry.kind {
                TopEntryKind::Datastore(_) => {
                    for attr in &mut entry.bracket_attrs {
                        if let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = attr
                            && k == "commit_outcome"
                            && call_uses_lifted_assumption(resolved, ns, value, targets)
                        {
                            *value = simple_word_attr("unknown_on_err");
                        }
                    }
                }
                TopEntryKind::Machine(mc) => {
                    lift_machine_transitions(resolved, ns, mc, targets, &mut collateral);
                }
                TopEntryKind::Component(comp) => {
                    for member in &mut comp.members {
                        match &mut member.kind {
                            CompMemberKind::Machine(mc) => {
                                lift_machine_transitions(
                                    resolved,
                                    ns,
                                    mc,
                                    targets,
                                    &mut collateral,
                                );
                            }
                            CompMemberKind::Port(_) => {
                                if !runtime_only {
                                    strip_relaxed_by_attrs(
                                        resolved,
                                        ns,
                                        &local_asms,
                                        &mut member.bracket_attrs,
                                        targets,
                                    );
                                }
                            }
                            CompMemberKind::Macro(_) => {}
                        }
                    }
                }
                TopEntryKind::Flow(flow) => {
                    let mut lifted_local_names: Vec<String> = Vec::new();
                    for local_name in &local_asms {
                        let fqn = format!("{ns}::{local_name}");
                        if targets.contains(fqn.as_str()) || targets.contains(local_name.as_str()) {
                            lifted_local_names.push(local_name.clone());
                        }
                    }
                    let conc = flow.concurrency.get_or_insert_with(|| ConcurrencyBlock {
                        comments: Vec::new(),
                        inner_comments: Vec::new(),
                        attrs: Vec::new(),
                        trailing_comments: Vec::new(),
                        span: faro_syntax::diag::Span::default(),
                    });
                    for attr in &mut conc.attrs {
                        if let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = attr
                            && k == "crash_model"
                            && call_uses_lifted_assumption(resolved, ns, value, targets)
                        {
                            *value = simple_word_attr("crash_between_steps");
                        }
                    }
                    if !runtime_only {
                        strip_relaxed_by_attrs(resolved, ns, &local_asms, &mut conc.attrs, targets);
                        if !lifted_local_names.is_empty() {
                            add_to_without_relaxations(&mut conc.attrs, &lifted_local_names);
                        }
                    }
                }
                TopEntryKind::Macro(mac) if !runtime_only => {
                    strip_relaxed_by_attrs(resolved, ns, &local_asms, &mut mac.args, targets);
                }
                TopEntryKind::Source(_) if !runtime_only => {
                    strip_relaxed_by_attrs(
                        resolved,
                        ns,
                        &local_asms,
                        &mut entry.bracket_attrs,
                        targets,
                    );
                }
                _ => {}
            }
        }
    }

    collateral
}

fn lift_machine_transitions(
    resolved: &ResolvedCatalog,
    ns: &str,
    mc: &mut faro_syntax::v02::ast::MachineDecl,
    targets: &BTreeSet<&str>,
    collateral: &mut BTreeSet<String>,
) {
    let MachineTail::Inline { members, .. } = &mut mc.tail else {
        return;
    };
    for mm in members {
        let MachineMember::Transition(tr) = mm else {
            continue;
        };
        for attr in &mut tr.bracket_attrs {
            if let AttrItem::Named {
                key: AttrKey::Word(k),
                value,
            } = attr
                && k == "unless_relaxed_by"
            {
                let remaining = filter_attr_val_paths(resolved, ns, value, targets, collateral);
                *value = remaining;
            }
        }
        tr.bracket_attrs.retain(|a| {
            !matches!(
                a,
                AttrItem::Named {
                    key: AttrKey::Word(k),
                    value: AttrVal::List { items, .. }
                } if k == "unless_relaxed_by" && items.is_empty()
            )
        });
    }
}

fn filter_attr_val_paths(
    resolved: &ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
    targets: &BTreeSet<&str>,
    _collateral: &mut BTreeSet<String>,
) -> AttrVal {
    match val {
        AttrVal::List { items, fat_arrow } => {
            let kept: Vec<AttrVal> = items
                .iter()
                .filter(|it| match it {
                    AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => {
                        !assumption_matches(resolved, ns, &fp.path, targets)
                    }
                    _ => true,
                })
                .cloned()
                .collect();
            AttrVal::List {
                items: kept,
                fat_arrow: fat_arrow.clone(),
            }
        }
        AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => {
            if assumption_matches(resolved, ns, &fp.path, targets) {
                AttrVal::List {
                    items: Vec::new(),
                    fat_arrow: None,
                }
            } else {
                val.clone()
            }
        }
        other => other.clone(),
    }
}

fn strip_relaxed_by_attrs(
    resolved: &ResolvedCatalog,
    ns: &str,
    local_asms: &[String],
    attrs: &mut [AttrItem],
    targets: &BTreeSet<&str>,
) {
    for attr in attrs {
        let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
        else {
            continue;
        };
        if k != "relaxed_by" {
            continue;
        }
        match value {
            AttrVal::List { items, .. } => {
                let mut expanded = Vec::new();
                for it in items.iter() {
                    match it {
                        AttrVal::Spread(fp)
                            if fp.fields.is_empty() && fp.path.segments.as_slice() == ["local"] =>
                        {
                            for name in local_asms {
                                let p = Path {
                                    segments: vec![name.clone()],
                                };
                                if !assumption_matches(resolved, ns, &p, targets) {
                                    expanded.push(AttrVal::Expr(Expr::FieldPath(FieldPath {
                                        path: p,
                                        fields: Vec::new(),
                                    })));
                                }
                            }
                        }
                        AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => {
                            if !assumption_matches(resolved, ns, &fp.path, targets) {
                                expanded.push(it.clone());
                            }
                        }
                        other => expanded.push(other.clone()),
                    }
                }
                *items = expanded;
            }
            AttrVal::Expr(Expr::FieldPath(fp))
                if fp.fields.is_empty() && assumption_matches(resolved, ns, &fp.path, targets) =>
            {
                *value = AttrVal::List {
                    items: Vec::new(),
                    fat_arrow: None,
                };
            }
            _ => {}
        }
    }
}

fn add_to_without_relaxations(attrs: &mut Vec<AttrItem>, names: &[String]) {
    let as_vals: Vec<AttrVal> = names
        .iter()
        .map(|n| {
            AttrVal::Expr(Expr::FieldPath(FieldPath {
                path: Path {
                    segments: vec![n.clone()],
                },
                fields: Vec::new(),
            }))
        })
        .collect();
    if let Some(AttrItem::Named {
        value: AttrVal::List { items, .. },
        ..
    }) = attrs.iter_mut().find(|a| {
        matches!(
            a,
            AttrItem::Named {
                key: AttrKey::Word(k),
                ..
            } if k == "without_relaxations"
        )
    }) {
        items.extend(as_vals);
    } else {
        attrs.push(AttrItem::Named {
            key: AttrKey::Word("without_relaxations".to_owned()),
            value: AttrVal::List {
                items: as_vals,
                fat_arrow: None,
            },
        });
    }
}

//! Op-line `set` handlers for `v0.2` port attributes, `requires`, `returns` (`ok`/`logic_err`/`env_err`),
//! inline obligation modifiers, and `ensures`.

use std::collections::BTreeSet;

use faro_syntax::diag::Span;
use faro_syntax::syntax::ast::{
    BaseType, CompMember, OblMod, OkChannel, OutcomeSpec, Path, PortBody, PortDecl, ReturnsBlock,
    TypeExpr,
};
use faro_syntax::syntax::opline::{OpValue, SetOp};

use crate::check::e0_resolve::ResolvedCatalog;

use super::helpers::port_from_member_mut;
use super::set_step::canonical_path_key;
use super::set_top::{op_value_to_attr_val, set_named_attr, update_attr_list};
use super::{PatchError, op_apply_err};

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(super) fn apply_set_port(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    member: &mut CompMember,
    field: &str,
    op: SetOp,
    value: &OpValue,
    op_index: usize,
    raw_target: &str,
) -> Result<(), PatchError> {
    if field == "description"
        && op == SetOp::Assign
        && let OpValue::RawText(text) = value
    {
        member.description = Some(text.clone());
        return Ok(());
    }

    // Prefix bracket attributes on ports (`reads`, `writes`, `external`, `acquires`, `releases`,
    // `atomic`, `idempotent_by`, `relaxed_by`, `without_relaxations`, `enforces`).
    if matches!(
        field,
        "reads"
            | "writes"
            | "external"
            | "acquires"
            | "releases"
            | "idempotent_by"
            | "relaxed_by"
            | "without_relaxations"
            | "enforces"
    ) {
        let av = op_value_to_attr_val(value, op_index, raw_target)?;
        update_attr_list(
            resolved,
            ns,
            default_ns,
            &mut member.bracket_attrs,
            field,
            op,
            &av,
        );
        return Ok(());
    }
    if field == "atomic" && op == SetOp::Assign {
        let av = op_value_to_attr_val(value, op_index, raw_target)?;
        set_named_attr(&mut member.bracket_attrs, field, av);
        return Ok(());
    }

    let Some(port) = port_from_member_mut(member) else {
        return Err(op_apply_err(op_index, raw_target, "target is not a port"));
    };

    match (field, value) {
        ("params" | "in", OpValue::Param(param)) if op == SetOp::AddAssign => {
            if port.params.iter().any(|p| p.name == param.name) {
                return Err(PatchError {
                    code: "E_DUPLICATE_TARGET",
                    op_index,
                    target: format!("{raw_target}.{}", param.name),
                    message: format!(
                        "duplicate parameter `{}` on port `{}`",
                        param.name, port.name
                    ),
                    callsite: None,
                    nearest: Vec::new(),
                });
            }
            port.params.push(param.clone());
        }
        ("params" | "in", OpValue::Word(name)) if op == SetOp::SubAssign => {
            port.params.retain(|p| &p.name != name);
        }
        ("ok", OpValue::Type(ty)) if op == SetOp::Assign => {
            let ret = ensure_returns_mut(port);
            if let Some(ok) = &mut ret.ok {
                ok.ty = ty.clone();
            } else {
                ret.ok = Some(OkChannel {
                    ty: ty.clone(),
                    guard: None,
                    obl_mods: Vec::new(),
                    span: Span::default(),
                });
            }
        }
        ("ok.when", OpValue::Expr(expr)) if op == SetOp::Assign => {
            let ok = ensure_ok_mut(port);
            ok.guard = Some(expr.clone());
        }
        ("ok.creates" | "ok.discharges" | "ok.discharges_if_active", OpValue::Paths(ps)) => {
            let ok = ensure_ok_mut(port);
            update_obl_mods(resolved, ns, default_ns, &mut ok.obl_mods, field, op, ps);
        }
        ("ok.transforms", OpValue::Transforms { from, to }) if op == SetOp::Assign => {
            let ok = ensure_ok_mut(port);
            ok.obl_mods
                .retain(|m| !matches!(m, OblMod::Transforms { .. }));
            ok.obl_mods.push(OblMod::Transforms {
                from: from.clone(),
                to: to.clone(),
            });
        }
        ("logic_err", OpValue::OutcomeSpecs(specs)) if op == SetOp::Assign => {
            let ret = ensure_returns_mut(port);
            ret.logic_err = if specs.is_empty() {
                None
            } else {
                Some(specs.clone())
            };
        }
        ("logic_err", OpValue::OutcomeSpec(spec)) => {
            let ret = ensure_returns_mut(port);
            update_outcome_specs(&mut ret.logic_err, op, spec);
        }
        ("env_err", OpValue::OutcomeSpecs(specs)) if op == SetOp::Assign => {
            let ret = ensure_returns_mut(port);
            ret.env_err = Some(specs.clone());
        }
        ("env_err", OpValue::OutcomeSpec(spec)) => {
            let ret = ensure_returns_mut(port);
            update_outcome_specs(&mut ret.env_err, op, spec);
        }
        ("requires", OpValue::Expr(expr)) if op == SetOp::Assign => {
            ensure_body_mut(port).requires = Some(expr.clone());
        }
        ("ensures", OpValue::Expr(expr)) if op == SetOp::Assign => {
            ensure_body_mut(port).ensures = Some(expr.clone());
        }
        _ => {
            return Err(op_apply_err(
                op_index,
                raw_target,
                format!(
                    "unsupported `set` field `{field}` or operator on port `{}`",
                    port.name
                ),
            ));
        }
    }
    Ok(())
}

fn ensure_body_mut(port: &mut PortDecl) -> &mut PortBody {
    port.body.get_or_insert_with(|| PortBody {
        requires_comments: Vec::new(),
        requires: None,
        returns_comments: Vec::new(),
        returns: None,
        ensures_comments: Vec::new(),
        ensures: None,
        trailing_comments: Vec::new(),
        span: Span::default(),
    })
}

fn ensure_returns_mut(port: &mut PortDecl) -> &mut ReturnsBlock {
    ensure_body_mut(port)
        .returns
        .get_or_insert_with(|| ReturnsBlock {
            ok_comments: Vec::new(),
            ok: Some(OkChannel {
                ty: TypeExpr {
                    base: BaseType::Void,
                    optional: false,
                },
                guard: None,
                obl_mods: Vec::new(),
                span: Span::default(),
            }),
            logic_err_comments: Vec::new(),
            logic_err: None,
            env_err_comments: Vec::new(),
            env_err: None,
            trailing_comments: Vec::new(),
            span: Span::default(),
        })
}

fn ensure_ok_mut(port: &mut PortDecl) -> &mut OkChannel {
    ensure_returns_mut(port)
        .ok
        .get_or_insert_with(|| OkChannel {
            ty: TypeExpr {
                base: BaseType::Void,
                optional: false,
            },
            guard: None,
            obl_mods: Vec::new(),
            span: Span::default(),
        })
}

fn update_outcome_specs(slot: &mut Option<Vec<OutcomeSpec>>, op: SetOp, spec: &OutcomeSpec) {
    match op {
        SetOp::Assign => *slot = Some(vec![spec.clone()]),
        SetOp::AddAssign => {
            let list = slot.get_or_insert_with(Vec::new);
            if let Some(existing) = list.iter_mut().find(|s| s.tag == spec.tag) {
                existing.clone_from(spec);
            } else {
                list.push(spec.clone());
            }
        }
        SetOp::SubAssign => {
            if let Some(list) = slot {
                list.retain(|s| s.tag != spec.tag);
            }
        }
    }
}

fn update_obl_mods(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    mods: &mut Vec<OblMod>,
    field: &str,
    op: SetOp,
    ps: &[Path],
) {
    let existing = mods.iter_mut().find_map(|m| match (field, m) {
        ("ok.creates", OblMod::Creates(v))
        | ("ok.discharges", OblMod::Discharges(v))
        | ("ok.discharges_if_active", OblMod::DischargesIfActive(v)) => Some(v),
        _ => None,
    });
    if let Some(vec) = existing {
        match op {
            SetOp::Assign => *vec = ps.to_vec(),
            SetOp::AddAssign => {
                let mut existing_keys: BTreeSet<String> = vec
                    .iter()
                    .map(|p| canonical_path_key(resolved, ns, default_ns, p))
                    .collect();
                for p in ps {
                    if existing_keys.insert(canonical_path_key(resolved, ns, default_ns, p)) {
                        vec.push(p.clone());
                    }
                }
            }
            SetOp::SubAssign => {
                let drop_keys: BTreeSet<String> = ps
                    .iter()
                    .map(|p| canonical_path_key(resolved, ns, default_ns, p))
                    .collect();
                vec.retain(|p| {
                    !drop_keys.contains(&canonical_path_key(resolved, ns, default_ns, p))
                });
            }
        }
        mods.retain(|m| match (field, m) {
            ("ok.creates", OblMod::Creates(v))
            | ("ok.discharges", OblMod::Discharges(v))
            | ("ok.discharges_if_active", OblMod::DischargesIfActive(v)) => !v.is_empty(),
            _ => true,
        });
    } else if op != SetOp::SubAssign && !ps.is_empty() {
        let item = match field {
            "ok.creates" => OblMod::Creates(ps.to_vec()),
            "ok.discharges" => OblMod::Discharges(ps.to_vec()),
            _ => OblMod::DischargesIfActive(ps.to_vec()),
        };
        mods.push(item);
    }
}

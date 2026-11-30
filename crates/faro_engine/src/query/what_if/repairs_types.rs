//! Nominal/interval type-compatibility helpers and `TypeIndex`-driven repair synthesis for
//! `E_UNMAPPED_INPUT` and `E_NULLABILITY_LEAK`.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::{Catalog, CatalogFile};
use crate::check::e0_resolve::collect_flow_steps;
use crate::check::e2_interval::{
    Interval, TypeIndex, TypeInfo, expr_equiv_norm, extract_on_invoke_data_conjuncts,
    is_pure_in_or_builtin_expr, refine_in_params_all,
};
use crate::fmt::render_expr;
use crate::query::is_visible_to;
use crate::query::sensitivity::is_fqn_visible_to;
use crate::syntax::ast::{
    BaseType, BinaryOp, CompMemberKind, Expr, InstantUnit, InvariantBody, NamedTypeProj, Param,
    Path, PortBodyItem, PortDecl, SchemaMember, TopEntryKind, TypeExpr, TypeRhs,
};

use super::repairs::{backtick_tokens, compute_ok_dominating_steps, find_flow_in_cf};
use super::{MAX_REPAIRS_PER_FINDING, WhatIfFinding};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NominalTag {
    Unit,
    Bool,
    Int,
    Decimal,
    Text,
    Bytes,
    Instant(InstantUnit),
    Enum,
    Id(String),
    SchemaRecord(String),
    InlineRecord(BTreeMap<String, Self>),
    Distinct(String),
    Opaque(String),
    List(Box<Self>),
    Map(Box<Self>, Box<Self>),
    Unknown,
}

#[allow(clippy::too_many_lines)]
pub(super) fn synth_unmapped_input(
    f: &WhatIfFinding,
    exp_by_rel: &BTreeMap<&str, (&str, &CatalogFile)>,
    idx: &TypeIndex<'_>,
    default_ns: Option<&str>,
) -> Vec<Vec<String>> {
    // Match top-level step parameter shape only:
    // `flow \`<F>\` step \`<S>\` missing required parameter \`<P>\` for \`<C>.<op>\``
    if !f.message.contains("missing required parameter `") {
        return Vec::new();
    }
    let toks = backtick_tokens(&f.message);
    if toks.len() < 4 {
        return Vec::new();
    }
    let Some(&(ns, cf)) = exp_by_rel.get(f.location.as_str()) else {
        return Vec::new();
    };
    let (flow_name, step_name, param_name) = (toks[0], toks[1], toks[2]);
    let Some((flow, flow_vis)) = find_flow_in_cf(cf, flow_name) else {
        return Vec::new();
    };
    if default_ns.is_some_and(|v| !is_visible_to(&flow_vis, ns, v))
        || (default_ns.is_some_and(|v| v != ns) && super::is_compensate_step(flow, step_name))
    {
        return Vec::new();
    }
    let Some(step) = collect_flow_steps(flow)
        .into_iter()
        .find(|s| s.name == step_name)
    else {
        return Vec::new();
    };
    let Some(callee_sum) = idx.resolved.resolve_port(ns, &step.tail.callee) else {
        return Vec::new();
    };
    if default_ns.is_some_and(|v| !is_visible_to(&callee_sum.vis, &callee_sum.ns, v)) {
        return Vec::new();
    }
    let Some(&(callee_decl, _, _)) = idx.ports.get(&(
        callee_sum.ns.clone(),
        callee_sum.comp.clone(),
        callee_sum.name.clone(),
    )) else {
        return Vec::new();
    };

    let mut expected_map = idx.port_params(&callee_sum.ns, callee_decl);
    if let Some(body) = &callee_decl.tail.body {
        let reqs: Vec<_> = body
            .iter()
            .filter_map(|it| match it {
                PortBodyItem::Requires(e) => Some(e),
                _ => None,
            })
            .collect();
        refine_in_params_all(&reqs, &mut expected_map);
    }
    let Some(expected_info) = expected_map.get(param_name) else {
        return Vec::new();
    };
    let Some(expected_tag) =
        resolve_param_nominal_tag(idx, &callee_sum.ns, callee_decl, param_name)
    else {
        return Vec::new();
    };
    if expected_tag == NominalTag::Unknown {
        return Vec::new();
    }

    // Collect candidate expressions in scope at `step`: CFG `ok`-dominating bindings + `req.<f>`.
    let mut scored: Vec<(u8, usize, String)> = Vec::new();
    let mut order_seq = 0usize;

    if default_ns.is_none_or(|v| v == ns) {
        let dom_steps = compute_ok_dominating_steps(flow, step_name);
        let mut seen_binds: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
        for dom in dom_steps.into_iter().rev() {
            let Some(bind_name) = dom.tail.bind.as_deref() else {
                continue;
            };
            if bind_name == "_" || !seen_binds.insert(bind_name) {
                continue;
            }
            let Some(dom_callee) = idx.resolved.resolve_port(ns, &dom.tail.callee) else {
                continue;
            };
            let Some(&(dom_port, _, _)) = idx.ports.get(&(
                dom_callee.ns.clone(),
                dom_callee.comp.clone(),
                dom_callee.name.clone(),
            )) else {
                continue;
            };
            let ret_info = idx.port_return_info(&dom_callee.ns, dom_port);
            if let Some(ret_ty) = &dom_port.tail.ret {
                let ret_tag = resolve_type_nominal_tag(idx, &dom_callee.ns, ret_ty, 0);
                if is_candidate_compatible(&ret_tag, &ret_info, &expected_tag, expected_info) {
                    let score = name_match_score(bind_name, param_name);
                    scored.push((score, order_seq, bind_name.to_owned()));
                    order_seq += 1;
                }
                if !ret_info.optional || ret_info.known_some {
                    for (fname, finfo, ftag) in expand_record_fields_with_tags(
                        idx,
                        &dom_callee.ns,
                        ret_ty,
                        &ret_info,
                        default_ns,
                    ) {
                        if is_candidate_compatible(&ftag, &finfo, &expected_tag, expected_info) {
                            let score = name_match_score(&fname, param_name);
                            scored.push((score, order_seq, format!("{bind_name}.{fname}")));
                            order_seq += 1;
                        }
                    }
                }
            }
        }
    }

    if let Some(ep) = idx.resolved.resolve_port(ns, &flow.target)
        && default_ns.is_none_or(|v| is_visible_to(&ep.vis, &ep.ns, v))
        && let Some(&(ep_decl, _, _)) =
            idx.ports
                .get(&(ep.ns.clone(), ep.comp.clone(), ep.name.clone()))
    {
        let mut req_fields = idx.port_params(&ep.ns, ep_decl);
        if let Some(body) = &ep_decl.tail.body {
            let reqs: Vec<_> = body
                .iter()
                .filter_map(|it| match it {
                    PortBodyItem::Requires(e) => Some(e),
                    _ => None,
                })
                .collect();
            refine_in_params_all(&reqs, &mut req_fields);
        }
        for (rname, rinfo) in &req_fields {
            if let Some(rtag) = resolve_param_nominal_tag(idx, &ep.ns, ep_decl, rname)
                && is_candidate_compatible(&rtag, rinfo, &expected_tag, expected_info)
            {
                let score = name_match_score(rname, param_name);
                scored.push((score, order_seq, format!("req.{rname}")));
                order_seq += 1;
            }
        }
    }

    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(MAX_REPAIRS_PER_FINDING)
        .map(|(_, _, expr_s)| {
            vec![format!(
                "set {ns}::{flow_name}.{step_name}.in_map.{param_name} = {expr_s}"
            )]
        })
        .collect()
}

#[allow(clippy::too_many_lines)]
pub(super) fn synth_nullability_leak(
    f: &WhatIfFinding,
    scratch: &Catalog,
    expanded: &Catalog,
    exp_by_rel: &BTreeMap<&str, (&str, &CatalogFile)>,
    idx: &TypeIndex<'_>,
    default_ns: Option<&str>,
) -> Vec<Vec<String>> {
    if !f
        .message
        .contains("passes optional value to non-optional parameter `")
    {
        return Vec::new();
    }
    let toks = backtick_tokens(&f.message);
    if toks.len() < 3 {
        return Vec::new();
    }
    let (flow_name, step_name, param_name) = (toks[0], toks[1], toks[2]);
    if param_name.contains('.') {
        return Vec::new();
    }
    let Some(&(ns, exp_cf)) = exp_by_rel.get(f.location.as_str()) else {
        return Vec::new();
    };
    let Some(raw_cf) = scratch.files.get(ns) else {
        return Vec::new();
    };
    let Some((raw_flow, flow_vis)) = find_flow_in_cf(raw_cf, flow_name) else {
        return Vec::new();
    };
    if default_ns.is_some_and(|v| !is_visible_to(&flow_vis, ns, v))
        || (default_ns.is_some_and(|v| v != ns) && super::is_compensate_step(raw_flow, step_name))
    {
        return Vec::new();
    }
    let Some(raw_step) = collect_flow_steps(raw_flow)
        .into_iter()
        .find(|s| s.name == step_name)
    else {
        return Vec::new();
    };
    // Skip positional-argument steps so `set ...in_map.<P>` never duplicates a positional arg.
    let Some(arg) = raw_step
        .tail
        .args
        .iter()
        .find(|a| a.name.as_deref() == Some(param_name))
    else {
        return Vec::new();
    };
    let Some((exp_flow, _)) = find_flow_in_cf(exp_cf, flow_name) else {
        return Vec::new();
    };
    let Some(exp_step) = collect_flow_steps(exp_flow)
        .into_iter()
        .find(|s| s.name == step_name)
    else {
        return Vec::new();
    };
    let Some(callee_sum) = idx.resolved.resolve_port(ns, &exp_step.tail.callee) else {
        return Vec::new();
    };
    if default_ns.is_some_and(|v| !is_visible_to(&callee_sum.vis, &callee_sum.ns, v)) {
        return Vec::new();
    }
    let Some(&(callee_decl, _, _)) = idx.ports.get(&(
        callee_sum.ns.clone(),
        callee_sum.comp.clone(),
        callee_sum.name.clone(),
    )) else {
        return Vec::new();
    };
    let mut expected_map = idx.port_params(&callee_sum.ns, callee_decl);
    if let Some(body) = &callee_decl.tail.body {
        let reqs: Vec<_> = body
            .iter()
            .filter_map(|it| match it {
                PortBodyItem::Requires(e) => Some(e),
                _ => None,
            })
            .collect();
        refine_in_params_all(&reqs, &mut expected_map);
    }
    let Some(exp_info) = expected_map.get(param_name) else {
        return Vec::new();
    };
    let Some(exp_tag) = resolve_param_nominal_tag(idx, &callee_sum.ns, callee_decl, param_name)
    else {
        return Vec::new();
    };

    if !super::core_vis::flow_expr_refs_visible_to(
        &arg.value,
        ns,
        exp_flow,
        expanded,
        idx.resolved,
        default_ns,
    ) {
        return Vec::new();
    }
    let expr_text = render_expr(&arg.value);
    let mut out = Vec::new();
    match exp_tag {
        NominalTag::Int => {
            let iv = exp_info.int_range.unwrap_or(Interval::unbounded());
            let mut def = 0i128;
            if let Some(lo) = iv.lo
                && def < lo
            {
                def = lo;
            }
            if let Some(hi) = iv.hi
                && def > hi
            {
                def = hi;
            }
            let unwrapped = format!("unwrap_or({expr_text}, {def})");
            out.push(vec![format!(
                "set {ns}::{flow_name}.{step_name}.in_map.{param_name} = {unwrapped}"
            )]);
            match (iv.lo, iv.hi) {
                (Some(lo), Some(hi)) => {
                    out.push(vec![format!(
                        "set {ns}::{flow_name}.{step_name}.in_map.{param_name} = min(max({unwrapped}, {lo}), {hi})"
                    )]);
                }
                (None, Some(hi)) => {
                    out.push(vec![format!(
                        "set {ns}::{flow_name}.{step_name}.in_map.{param_name} = min({unwrapped}, {hi})"
                    )]);
                }
                (Some(lo), None) => {
                    out.push(vec![format!(
                        "set {ns}::{flow_name}.{step_name}.in_map.{param_name} = max({unwrapped}, {lo})"
                    )]);
                }
                (None, None) => {}
            }
        }
        NominalTag::Bool => {
            out.push(vec![format!(
                "set {ns}::{flow_name}.{step_name}.in_map.{param_name} = unwrap_or({expr_text}, false)"
            )]);
        }
        _ => {}
    }
    out
}

#[allow(clippy::too_many_lines)]
pub(super) fn synth_on_invoke_contract_mismatch(
    f: &WhatIfFinding,
    scratch: &Catalog,
    expanded: &Catalog,
    idx: &TypeIndex<'_>,
    default_ns: Option<&str>,
) -> Vec<Vec<String>> {
    if !f.message.starts_with("on invoke contract mismatch on `") {
        return Vec::new();
    }
    let toks = backtick_tokens(&f.message);
    if toks.len() < 2 {
        return Vec::new();
    }
    let port_fqn = toks[0];
    let inv_fqn = toks[1];
    if !is_fqn_visible_to(idx.resolved, port_fqn, default_ns)
        || !is_fqn_visible_to(idx.resolved, inv_fqn, default_ns)
    {
        return Vec::new();
    }
    let Some((port_ns, comp_port)) = port_fqn.rsplit_once("::") else {
        return Vec::new();
    };
    let Some((comp_name, port_name)) = comp_port.split_once('.') else {
        return Vec::new();
    };
    let Some((inv_ns, inv_name)) = inv_fqn.rsplit_once("::") else {
        return Vec::new();
    };

    let Some(inv_expr) = expanded.files.get(inv_ns).and_then(|cf| {
        cf.file.entries.iter().find_map(|e| match &e.kind {
            TopEntryKind::Invariant(inv) if inv.name == inv_name => match &inv.body {
                InvariantBody::Expr(ex) => Some(ex),
                InvariantBody::Pattern(_) => None,
            },
            _ => None,
        })
    }) else {
        return Vec::new();
    };

    // Locate the raw pre-expansion port (macro-synthesized ports will be absent or rejected by
    // `validate_repair_ops` via `OriginSpan` / `E_PATTERN_OWNED`).
    let Some(raw_port) = scratch.files.get(port_ns).and_then(|cf| {
        cf.file.entries.iter().find_map(|e| match &e.kind {
            TopEntryKind::Component(c) if c.name == comp_name => {
                c.members.iter().find_map(|m| match &m.kind {
                    CompMemberKind::Port(p) if p.name == port_name => Some(p),
                    _ => None,
                })
            }
            _ => None,
        })
    }) else {
        return Vec::new();
    };
    let Some(&(exp_port, _, _)) = idx.ports.get(&(
        port_ns.to_owned(),
        comp_name.to_owned(),
        port_name.to_owned(),
    )) else {
        return Vec::new();
    };

    let data_conjuncts = extract_on_invoke_data_conjuncts(inv_expr, inv_ns, idx.resolved);
    if data_conjuncts.is_empty() {
        return Vec::new();
    }

    // Collect ALL existing `PortBodyItem::Requires` clauses on the raw port so `set P.requires =`
    // never drops 2nd+ `requires:` clauses.
    let existing_reqs: Vec<&Expr> = raw_port
        .tail
        .body
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter_map(|it| match it {
            PortBodyItem::Requires(e) => Some(e),
            _ => None,
        })
        .collect();
    let mut existing_conjuncts = Vec::new();
    for r in &existing_reqs {
        split_and_conjuncts_local(r, &mut existing_conjuncts);
    }

    let mut refined_port_params = idx.port_params(port_ns, exp_port);
    refine_in_params_all(&existing_reqs, &mut refined_port_params);
    let param_names: BTreeSet<String> = refined_port_params.keys().cloned().collect();
    let missing_conjuncts: Vec<&Expr> = data_conjuncts
        .into_iter()
        .filter(|c| {
            !existing_conjuncts.iter().any(|er| {
                expr_equiv_norm(
                    c,
                    inv_ns,
                    false,
                    er,
                    port_ns,
                    true,
                    &refined_port_params,
                    &param_names,
                    idx.resolved,
                )
            })
        })
        .collect();
    if missing_conjuncts.is_empty() {
        return Vec::new();
    }

    for c in &missing_conjuncts {
        if !super::core_vis::port_expr_refs_visible_to(
            c,
            inv_ns,
            expanded,
            Some((port_ns, exp_port)),
            idx.resolved,
            default_ns,
        ) {
            return Vec::new();
        }
        if inv_ns != port_ns && !is_pure_in_or_builtin_expr(c) {
            return Vec::new();
        }
    }
    for er in &existing_reqs {
        if !super::core_vis::port_clause_expr_refs_visible_to(
            er,
            port_ns,
            expanded,
            Some((port_ns, exp_port)),
            idx.resolved,
            default_ns,
        ) {
            return Vec::new();
        }
    }

    let mut all_terms: Vec<&Expr> =
        Vec::with_capacity(existing_reqs.len() + missing_conjuncts.len());
    all_terms.extend(existing_reqs);
    all_terms.extend(missing_conjuncts);

    let combined_expr = if all_terms.len() == 1 {
        render_expr(all_terms[0])
    } else {
        all_terms
            .iter()
            .map(|e| render_conjunct_term(e))
            .collect::<Vec<_>>()
            .join(" && ")
    };

    vec![vec![format!("set {port_fqn}.requires = {combined_expr}")]]
}

fn split_and_conjuncts_local<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
    match expr {
        Expr::Paren(inner) => split_and_conjuncts_local(inner, out),
        Expr::Binary {
            op: BinaryOp::And,
            left,
            right,
        } => {
            split_and_conjuncts_local(left, out);
            split_and_conjuncts_local(right, out);
        }
        other => out.push(other),
    }
}

fn render_conjunct_term(expr: &Expr) -> String {
    let rendered = render_expr(expr);
    if needs_conjunct_parens(expr) {
        format!("({rendered})")
    } else {
        rendered
    }
}

const fn needs_conjunct_parens(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Binary {
            op: BinaryOp::Implies | BinaryOp::Or,
            ..
        }
    )
}

fn name_match_score(cand_leaf: &str, target_param: &str) -> u8 {
    if cand_leaf == target_param {
        return 0;
    }
    let cand_tail = cand_leaf.rsplit_once('_').map(|(_, t)| t);
    let targ_tail = target_param.rsplit_once('_').map(|(_, t)| t);
    if cand_tail.is_some() && cand_tail == targ_tail {
        return 1;
    }
    if cand_leaf.contains(target_param) || target_param.contains(cand_leaf) {
        return 1;
    }
    2
}

fn tag_has_unknown(tag: &NominalTag) -> bool {
    match tag {
        NominalTag::Unknown => true,
        NominalTag::List(elem) => tag_has_unknown(elem),
        NominalTag::Map(k, v) => tag_has_unknown(k) || tag_has_unknown(v),
        NominalTag::InlineRecord(fields) => fields.values().any(tag_has_unknown),
        _ => false,
    }
}

fn type_info_compatible(cand_info: &TypeInfo, exp_info: &TypeInfo) -> bool {
    if !exp_info.optional && cand_info.optional && !cand_info.known_some {
        return false;
    }
    if let Some(exp_iv) = exp_info.int_range {
        let Some(cand_iv) = cand_info.int_range else {
            return false;
        };
        if !cand_iv.is_subset_of(exp_iv) {
            return false;
        }
    }
    if let Some(exp_enums) = &exp_info.enum_tags {
        let Some(cand_enums) = &cand_info.enum_tags else {
            return false;
        };
        if !cand_enums.iter().all(|t| exp_enums.contains(t)) {
            return false;
        }
    }
    for (fname, expected_field) in &exp_info.fields {
        let Some(actual_field) = cand_info.fields.get(fname) else {
            return false;
        };
        if !type_info_compatible(actual_field, expected_field) {
            return false;
        }
    }
    true
}

fn is_candidate_compatible(
    cand_tag: &NominalTag,
    cand_info: &TypeInfo,
    exp_tag: &NominalTag,
    exp_info: &TypeInfo,
) -> bool {
    if tag_has_unknown(cand_tag) || tag_has_unknown(exp_tag) || cand_tag != exp_tag {
        return false;
    }
    type_info_compatible(cand_info, exp_info)
}

fn resolve_param_nominal_tag(
    idx: &TypeIndex<'_>,
    port_ns: &str,
    port: &PortDecl,
    param_name: &str,
) -> Option<NominalTag> {
    let mut found = None;
    for p in &port.tail.params {
        match p {
            Param::Named { name, ty: Some(t) } if name == param_name => {
                found = Some(resolve_type_nominal_tag(idx, port_ns, t, 0));
            }
            Param::Spread { schema, fields } if fields.iter().any(|f| f == param_name) => {
                found = resolve_schema_col_tag(idx, port_ns, schema, param_name, 0);
            }
            _ => {}
        }
    }
    found
}

fn resolve_schema_col_tag(
    idx: &TypeIndex<'_>,
    ns: &str,
    schema_path: &Path,
    col_name: &str,
    depth: u8,
) -> Option<NominalTag> {
    let (sns, sname) = idx.resolved.resolve_item(ns, schema_path)?;
    let schema = idx.schemas.get(&(sns.clone(), sname))?;
    for m in &schema.members {
        if let SchemaMember::Column(col) = m
            && col.name == col_name
        {
            return Some(resolve_type_nominal_tag(idx, &sns, &col.ty, depth + 1));
        }
    }
    None
}

fn resolve_type_nominal_tag(idx: &TypeIndex<'_>, ns: &str, ty: &TypeExpr, depth: u8) -> NominalTag {
    if depth > 8 {
        return NominalTag::Unknown;
    }
    match &ty.base {
        BaseType::Option(inner) => resolve_type_nominal_tag(idx, ns, inner, depth + 1),
        BaseType::Unit => NominalTag::Unit,
        BaseType::Bool => NominalTag::Bool,
        BaseType::Int(_) => NominalTag::Int,
        BaseType::Decimal { .. } => NominalTag::Decimal,
        BaseType::Text { .. } => NominalTag::Text,
        BaseType::Bytes(_) => NominalTag::Bytes,
        BaseType::Instant(u) => NominalTag::Instant(*u),
        BaseType::Enum(_) => NominalTag::Enum,
        BaseType::Id(p) => idx
            .resolved
            .resolve_item(ns, p)
            .map_or(NominalTag::Unknown, |(sns, sname)| {
                NominalTag::Id(format!("{sns}::{sname}"))
            }),
        BaseType::Row(p) => idx
            .resolved
            .resolve_item(ns, p)
            .map_or(NominalTag::Unknown, |(sns, sname)| {
                NominalTag::SchemaRecord(format!("{sns}::{sname}"))
            }),
        BaseType::Pick { schema, fields } => {
            idx.resolved
                .resolve_item(ns, schema)
                .map_or(NominalTag::Unknown, |(sns, sname)| {
                    NominalTag::SchemaRecord(format!("{sns}::{sname}[{}]", fields.join(",")))
                })
        }
        BaseType::Record(fields) => {
            let mut map = BTreeMap::new();
            for f in fields {
                map.insert(
                    f.name.clone(),
                    resolve_type_nominal_tag(idx, ns, &f.ty, depth + 1),
                );
            }
            NominalTag::InlineRecord(map)
        }
        BaseType::List { elem, .. } => {
            NominalTag::List(Box::new(resolve_type_nominal_tag(idx, ns, elem, depth + 1)))
        }
        BaseType::Map { key, value, .. } => NominalTag::Map(
            Box::new(resolve_type_nominal_tag(idx, ns, key, depth + 1)),
            Box::new(resolve_type_nominal_tag(idx, ns, value, depth + 1)),
        ),
        BaseType::Named { path, projection } => {
            let Some((tns, tname)) = idx.resolved.resolve_item(ns, path) else {
                return NominalTag::Unknown;
            };
            idx.types.get(&(tns.clone(), tname.clone())).map_or_else(
                || {
                    if idx.schemas.contains_key(&(tns.clone(), tname.clone())) {
                        match projection {
                            Some(NamedTypeProj::Member(col)) => {
                                resolve_schema_col_tag(idx, ns, path, col, depth + 1)
                                    .unwrap_or(NominalTag::Unknown)
                            }
                            Some(NamedTypeProj::Fields(cols)) => NominalTag::SchemaRecord(format!(
                                "{tns}::{tname}[{}]",
                                cols.join(",")
                            )),
                            None => NominalTag::SchemaRecord(format!("{tns}::{tname}")),
                        }
                    } else {
                        NominalTag::Unknown
                    }
                },
                |decl| match &decl.rhs {
                    TypeRhs::Opaque => NominalTag::Opaque(format!("{tns}::{tname}")),
                    TypeRhs::Distinct(_) => NominalTag::Distinct(format!("{tns}::{tname}")),
                    TypeRhs::Alias(inner) => resolve_type_nominal_tag(idx, &tns, inner, depth + 1),
                },
            )
        }
    }
}

fn expand_record_fields_with_tags(
    idx: &TypeIndex<'_>,
    ns: &str,
    ty: &TypeExpr,
    ret_info: &TypeInfo,
    default_ns: Option<&str>,
) -> Vec<(String, TypeInfo, NominalTag)> {
    let mut out = Vec::new();
    match &ty.base {
        BaseType::Record(fields) => {
            for f in fields {
                if let Some(finfo) = ret_info.fields.get(&f.name) {
                    let ftag = resolve_type_nominal_tag(idx, ns, &f.ty, 1);
                    out.push((f.name.clone(), finfo.clone(), ftag));
                }
            }
        }
        BaseType::Row(schema) => {
            push_schema_fields(idx, ns, schema, None, ret_info, default_ns, &mut out);
        }
        BaseType::Pick { schema, fields } => {
            push_schema_fields(
                idx,
                ns,
                schema,
                Some(fields.as_slice()),
                ret_info,
                default_ns,
                &mut out,
            );
        }
        BaseType::Named { path, projection } => {
            if default_ns
                .is_some_and(|v| !super::core_vis::path_alias_visible_to(path, ns, idx.resolved, v))
            {
                return out;
            }
            if let Some((tns, tname)) = idx.resolved.resolve_item(ns, path) {
                if !crate::query::sensitivity::is_fqn_visible_to(
                    idx.resolved,
                    &format!("{tns}::{tname}"),
                    default_ns,
                ) {
                    return out;
                }
                if let Some(decl) = idx.types.get(&(tns.clone(), tname.clone())) {
                    if let TypeRhs::Alias(inner) = &decl.rhs {
                        return expand_record_fields_with_tags(
                            idx, &tns, inner, ret_info, default_ns,
                        );
                    }
                } else if idx.schemas.contains_key(&(tns, tname)) {
                    match projection {
                        Some(NamedTypeProj::Fields(cols)) => {
                            push_schema_fields(
                                idx,
                                ns,
                                path,
                                Some(cols.as_slice()),
                                ret_info,
                                default_ns,
                                &mut out,
                            );
                        }
                        None => {
                            push_schema_fields(idx, ns, path, None, ret_info, default_ns, &mut out);
                        }
                        Some(NamedTypeProj::Member(_)) => {}
                    }
                }
            }
        }
        _ => {}
    }
    out
}

fn push_schema_fields(
    idx: &TypeIndex<'_>,
    ns: &str,
    schema_path: &Path,
    proj: Option<&[String]>,
    ret_info: &TypeInfo,
    default_ns: Option<&str>,
    out: &mut Vec<(String, TypeInfo, NominalTag)>,
) {
    if default_ns
        .is_some_and(|v| !super::core_vis::path_alias_visible_to(schema_path, ns, idx.resolved, v))
    {
        return;
    }
    let Some((sns, sname)) = idx.resolved.resolve_item(ns, schema_path) else {
        return;
    };
    if !crate::query::sensitivity::is_fqn_visible_to(
        idx.resolved,
        &format!("{sns}::{sname}"),
        default_ns,
    ) {
        return;
    }
    let Some(schema) = idx.schemas.get(&(sns.clone(), sname)) else {
        return;
    };
    for m in &schema.members {
        if let SchemaMember::Column(col) = m {
            if proj.is_some_and(|ps| !ps.iter().any(|p| p == &col.name)) {
                continue;
            }
            if let Some(finfo) = ret_info.fields.get(&col.name) {
                let ftag = resolve_type_nominal_tag(idx, &sns, &col.ty, 1);
                out.push((col.name.clone(), finfo.clone(), ftag));
            }
        }
    }
}

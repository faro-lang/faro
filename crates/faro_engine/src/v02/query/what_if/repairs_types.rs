//! Nominal/interval type-compatibility helpers and `TypeIndex`-driven repair synthesis for
//! `v0.2` `E_UNMAPPED_INPUT` and `E_NULLABILITY_LEAK`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::v02::ast::{
    BaseType, FieldPath, InstantUnit, PortDecl, SchemaMemberKind, TypeExpr, TypeRhs,
};
use faro_syntax::v02::fmt::render_expr;

use crate::v02::catalog::{Catalog, CatalogFile};
use crate::v02::check::e2_interval::{Interval, TypeIndex, TypeInfo};
use crate::v02::query::scoped::is_visible_to;
use crate::v02::query::sensitivity::is_fqn_visible_to;

use super::core_extract_checks::{backtick_tokens, collect_flow_steps_flat, find_flow};
use super::core_vis::is_compensate_step;
use super::repairs_cfg::compute_ok_dominating_steps;
use super::{MAX_REPAIRS_PER_FINDING, WhatIfFinding};

#[derive(Debug, Clone, PartialEq, Eq)]
enum NominalTag {
    Unit,
    Bool,
    Uuid,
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
    let Some((flow, flow_vis)) = find_flow(cf, flow_name) else {
        return Vec::new();
    };
    if default_ns.is_some_and(|v| !is_visible_to(&flow_vis, ns, v))
        || (default_ns.is_some_and(|v| v != ns) && is_compensate_step(flow, step_name))
    {
        return Vec::new();
    }
    let Some(step) = collect_flow_steps_flat(flow)
        .into_iter()
        .find(|s| s.name == step_name)
    else {
        return Vec::new();
    };
    let Some(callee_sum) = idx.resolved.resolve_port(ns, &step.callee) else {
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

    let expected_map = idx.port_params(&callee_sum.ns, callee_decl);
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

    let mut scored: Vec<(u8, usize, String)> = Vec::new();
    let mut order_seq = 0usize;

    if default_ns.is_none_or(|v| v == ns) {
        let dom_steps = compute_ok_dominating_steps(flow, step_name);
        let mut seen_binds: BTreeSet<&str> = BTreeSet::new();
        for dom in dom_steps.into_iter().rev() {
            let Some(bind_name) = dom.bind.as_deref() else {
                continue;
            };
            if bind_name == "_" || !seen_binds.insert(bind_name) {
                continue;
            }
            let Some(dom_callee) = idx.resolved.resolve_port(ns, &dom.callee) else {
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
            if let Some(ok) = dom_port
                .body
                .as_ref()
                .and_then(|b| b.returns.as_ref())
                .and_then(|r| r.ok.as_ref())
            {
                let ret_tag = resolve_type_nominal_tag(idx, &dom_callee.ns, &ok.ty, 0);
                if is_candidate_compatible(&ret_tag, &ret_info, &expected_tag, expected_info) {
                    let score = name_match_score(bind_name, param_name);
                    scored.push((score, order_seq, bind_name.to_owned()));
                    order_seq += 1;
                }
                if !ret_info.optional || ret_info.known_some {
                    for (fname, finfo, ftag) in expand_record_fields_with_tags(
                        idx,
                        &dom_callee.ns,
                        &ok.ty,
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
        let req_fields = idx.port_params(&ep.ns, ep_decl);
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
                "set {ns}::{flow_name}.{step_name}.args.{param_name} = {expr_s}"
            )]
        })
        .collect()
}

#[allow(clippy::too_many_lines)]
pub(super) fn synth_nullability_leak(
    f: &WhatIfFinding,
    scratch: &Catalog,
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
    let Some((raw_flow, flow_vis)) = find_flow(raw_cf, flow_name) else {
        return Vec::new();
    };
    if default_ns.is_some_and(|v| !is_visible_to(&flow_vis, ns, v))
        || (default_ns.is_some_and(|v| v != ns) && is_compensate_step(raw_flow, step_name))
    {
        return Vec::new();
    }
    if default_ns.is_some_and(|v| v != ns) {
        return Vec::new();
    }
    let Some(raw_step) = collect_flow_steps_flat(raw_flow)
        .into_iter()
        .find(|s| s.name == step_name)
    else {
        return Vec::new();
    };
    let Some(arg) = raw_step
        .args
        .iter()
        .find(|a| a.name.as_deref() == Some(param_name))
    else {
        return Vec::new();
    };
    let Some((exp_flow, _)) = find_flow(exp_cf, flow_name) else {
        return Vec::new();
    };
    let Some(exp_step) = collect_flow_steps_flat(exp_flow)
        .into_iter()
        .find(|s| s.name == step_name)
    else {
        return Vec::new();
    };
    let Some(callee_sum) = idx.resolved.resolve_port(ns, &exp_step.callee) else {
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
    let expected_map = idx.port_params(&callee_sum.ns, callee_decl);
    let Some(exp_info) = expected_map.get(param_name) else {
        return Vec::new();
    };
    let Some(exp_tag) = resolve_param_nominal_tag(idx, &callee_sum.ns, callee_decl, param_name)
    else {
        return Vec::new();
    };

    let expr_text = render_expr(&arg.value);
    let mut out = Vec::new();
    match exp_tag {
        NominalTag::Int => {
            let iv = exp_info.int_range.unwrap_or_else(Interval::unbounded);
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
                "set {ns}::{flow_name}.{step_name}.args.{param_name} = {unwrapped}"
            )]);
            match (iv.lo, iv.hi) {
                (Some(lo), Some(hi)) => {
                    out.push(vec![format!(
                        "set {ns}::{flow_name}.{step_name}.args.{param_name} = min(max({unwrapped}, {lo}), {hi})"
                    )]);
                }
                (None, Some(hi)) => {
                    out.push(vec![format!(
                        "set {ns}::{flow_name}.{step_name}.args.{param_name} = min({unwrapped}, {hi})"
                    )]);
                }
                (Some(lo), None) => {
                    out.push(vec![format!(
                        "set {ns}::{flow_name}.{step_name}.args.{param_name} = max({unwrapped}, {lo})"
                    )]);
                }
                (None, None) => {}
            }
        }
        NominalTag::Bool => {
            out.push(vec![format!(
                "set {ns}::{flow_name}.{step_name}.args.{param_name} = unwrap_or({expr_text}, false)"
            )]);
        }
        _ => {}
    }
    out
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
    for p in &port.params {
        if p.name == param_name
            && let Some(t) = &p.ty
        {
            return Some(resolve_type_nominal_tag(idx, port_ns, t, 0));
        }
    }
    None
}

fn resolve_schema_col_tag(
    idx: &TypeIndex<'_>,
    ns: &str,
    schema_fp: &FieldPath,
    col_name: &str,
    depth: u8,
) -> Option<NominalTag> {
    let ss = idx.resolved.resolve_schema(ns, schema_fp)?;
    let skey = format!("{}.{}", ss.datastore, ss.name);
    let (schema, _) = idx.schemas.get(&(ss.ns.clone(), skey))?;
    for m in &schema.members {
        if let SchemaMemberKind::Column(col) = &m.kind
            && col.name == col_name
        {
            return Some(resolve_type_nominal_tag(idx, &ss.ns, &col.ty, depth + 1));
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
        BaseType::Void => NominalTag::Unit,
        BaseType::Bool => NominalTag::Bool,
        BaseType::Uuid => NominalTag::Uuid,
        BaseType::Int(_) => NominalTag::Int,
        BaseType::Decimal { .. } => NominalTag::Decimal,
        BaseType::Text { .. } => NominalTag::Text,
        BaseType::Bytes(_) => NominalTag::Bytes,
        BaseType::Instant(u) => NominalTag::Instant(*u),
        BaseType::Enum(_) => NominalTag::Enum,
        BaseType::Id(fp) => idx
            .resolved
            .resolve_schema(ns, fp)
            .map_or(NominalTag::Unknown, |ss| {
                NominalTag::Id(format!("{}::{}.{}", ss.ns, ss.datastore, ss.name))
            }),
        BaseType::Fk { schema, column } => {
            resolve_schema_col_tag(idx, ns, schema, column, depth + 1)
                .unwrap_or(NominalTag::Unknown)
        }
        BaseType::Row(fp) => idx
            .resolved
            .resolve_schema(ns, fp)
            .map_or(NominalTag::Unknown, |ss| {
                NominalTag::SchemaRecord(format!("{}::{}.{}", ss.ns, ss.datastore, ss.name))
            }),
        BaseType::Pick { schema, fields } => {
            idx.resolved
                .resolve_schema(ns, schema)
                .map_or(NominalTag::Unknown, |ss| {
                    NominalTag::SchemaRecord(format!(
                        "{}::{}.{}[{}]",
                        ss.ns,
                        ss.datastore,
                        ss.name,
                        fields.join(",")
                    ))
                })
        }
        BaseType::Record { fields, .. } => {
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
        BaseType::Named(fp) => {
            if let Some(ss) = idx.resolved.resolve_schema(ns, fp) {
                return NominalTag::SchemaRecord(format!(
                    "{}::{}.{}",
                    ss.ns, ss.datastore, ss.name
                ));
            }
            if fp.fields.is_empty()
                && let Some((tns, tname)) = idx.resolved.resolve_item(ns, &fp.path)
            {
                if let Some(decl) = idx.types.get(&(tns.clone(), tname.clone())) {
                    return match &decl.rhs {
                        TypeRhs::Opaque => NominalTag::Opaque(format!("{tns}::{tname}")),
                        TypeRhs::Distinct(_) => NominalTag::Distinct(format!("{tns}::{tname}")),
                        TypeRhs::Alias(inner) => {
                            resolve_type_nominal_tag(idx, &tns, inner, depth + 1)
                        }
                    };
                }
                if idx.structs.contains_key(&(tns.clone(), tname.clone())) {
                    return NominalTag::SchemaRecord(format!("{tns}::{tname}"));
                }
            }
            NominalTag::Unknown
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
        BaseType::Record { fields, .. } => {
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
        BaseType::Named(fp) => {
            if let Some(ss) = idx.resolved.resolve_schema(ns, fp) {
                if is_fqn_visible_to(
                    idx.resolved,
                    &format!("{}::{}.{}", ss.ns, ss.datastore, ss.name),
                    default_ns,
                ) {
                    push_schema_fields(idx, ns, fp, None, ret_info, default_ns, &mut out);
                }
                return out;
            }
            if fp.fields.is_empty()
                && let Some((tns, tname)) = idx.resolved.resolve_item(ns, &fp.path)
            {
                if !is_fqn_visible_to(idx.resolved, &format!("{tns}::{tname}"), default_ns) {
                    return out;
                }
                if let Some(decl) = idx.types.get(&(tns.clone(), tname.clone())) {
                    if let TypeRhs::Alias(inner) = &decl.rhs {
                        return expand_record_fields_with_tags(
                            idx, &tns, inner, ret_info, default_ns,
                        );
                    }
                } else if let Some(st) = idx.structs.get(&(tns.clone(), tname)) {
                    for f in &st.fields {
                        if let Some(finfo) = ret_info.fields.get(&f.name) {
                            let ftag = resolve_type_nominal_tag(idx, &tns, &f.ty, 1);
                            out.push((f.name.clone(), finfo.clone(), ftag));
                        }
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
    schema_fp: &FieldPath,
    proj: Option<&[String]>,
    ret_info: &TypeInfo,
    default_ns: Option<&str>,
    out: &mut Vec<(String, TypeInfo, NominalTag)>,
) {
    let Some(ss) = idx.resolved.resolve_schema(ns, schema_fp) else {
        return;
    };
    let skey = format!("{}.{}", ss.datastore, ss.name);
    if !is_fqn_visible_to(idx.resolved, &format!("{}::{skey}", ss.ns), default_ns) {
        return;
    }
    let Some((schema, _)) = idx.schemas.get(&(ss.ns.clone(), skey)) else {
        return;
    };
    for m in &schema.members {
        if let SchemaMemberKind::Column(col) = &m.kind {
            if proj.is_some_and(|ps| !ps.iter().any(|p| p == &col.name)) {
                continue;
            }
            if let Some(finfo) = ret_info.fields.get(&col.name) {
                let ftag = resolve_type_nominal_tag(idx, &ss.ns, &col.ty, 1);
                out.push((col.name.clone(), finfo.clone(), ftag));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v02::check::e0_resolve::resolve_catalog;
    use crate::v02::check::e2_interval::build_type_index;
    use crate::v02::expand_catalog;
    use faro_syntax::v02::ast::{Path, RangeSpec, TextUnit};

    const RT_SRC: &str = "\
faro 0.2
namespace App::Rt
pub type AliasT = Text(1..16, bytes)
pub type DistinctT = distinct Text(1..16, bytes)
pub type OpaqueT = opaque
pub struct RecS { a: Int(1..10), b: Bool }
pub datastore db: relational {
  pub schema items {
    [pk] id: Uuid
    qty: Int(1..10)
    kind: Enum['A', 'B']
  }
}
pub component c { pub port p() }
";

    fn fp(segs: &[&str], fields: &[&str]) -> FieldPath {
        FieldPath {
            path: Path {
                segments: segs.iter().map(|s| (*s).to_owned()).collect(),
            },
            fields: fields.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn nominal_tags_type_compat_and_record_expansion_cover_all_types() {
        let cat = Catalog::from_sources("rt_t", &[("app/rt.faro", RT_SRC)]);
        let exp = expand_catalog(&cat);
        let res = resolve_catalog(&exp.catalog);
        let idx = build_type_index(&exp.catalog, &res);

        // `name_match_score` + `tag_has_unknown`.
        assert_eq!(name_match_score("foo", "foo"), 0);
        assert_eq!(name_match_score("order_id", "item_id"), 1);
        assert_eq!(name_match_score("my_qty", "qty"), 1);
        assert_eq!(name_match_score("alpha", "beta"), 2);
        assert!(tag_has_unknown(&NominalTag::List(Box::new(
            NominalTag::Unknown
        ))));
        assert!(tag_has_unknown(&NominalTag::Map(
            Box::new(NominalTag::Int),
            Box::new(NominalTag::Unknown)
        )));
        assert!(tag_has_unknown(&NominalTag::InlineRecord(BTreeMap::from(
            [("k".to_owned(), NominalTag::Unknown)]
        ))));
        assert!(!tag_has_unknown(&NominalTag::Bool));

        // `type_info_compatible`: optional leak, interval bounds, enum subset/mismatch.
        let req_non_opt = TypeInfo {
            optional: false,
            int_range: Some(Interval {
                lo: Some(1),
                hi: Some(10),
            }),
            enum_tags: Some(vec!["'A'".to_owned()]),
            ..TypeInfo::default()
        };
        let opt_cand = TypeInfo {
            optional: true,
            ..TypeInfo::default()
        };
        assert!(!type_info_compatible(&opt_cand, &req_non_opt));
        let no_iv_cand = TypeInfo::default();
        assert!(!type_info_compatible(&no_iv_cand, &req_non_opt));
        let wide_iv = TypeInfo {
            int_range: Some(Interval {
                lo: Some(0),
                hi: Some(20),
            }),
            ..TypeInfo::default()
        };
        assert!(!type_info_compatible(&wide_iv, &req_non_opt));
        let bad_enum = TypeInfo {
            int_range: Some(Interval {
                lo: Some(2),
                hi: Some(5),
            }),
            enum_tags: Some(vec!["'B'".to_owned()]),
            ..TypeInfo::default()
        };
        assert!(!type_info_compatible(&bad_enum, &req_non_opt));
        let good_cand = TypeInfo {
            int_range: Some(Interval {
                lo: Some(2),
                hi: Some(5),
            }),
            enum_tags: Some(vec!["'A'".to_owned()]),
            ..TypeInfo::default()
        };
        assert!(type_info_compatible(&good_cand, &req_non_opt));

        let rng = RangeSpec {
            lo: Some("1".to_owned()),
            hi: Some("16".to_owned()),
        };
        // `resolve_type_nominal_tag` across all BaseTypes & depth cap.
        let bases = [
            BaseType::Void,
            BaseType::Bool,
            BaseType::Uuid,
            BaseType::Int(None),
            BaseType::Decimal {
                precision: "10".to_owned(),
                scale: "2".to_owned(),
                rounding: "half_even".to_owned(),
            },
            BaseType::Text {
                range: rng.clone(),
                unit: TextUnit::Bytes,
            },
            BaseType::Bytes(rng.clone()),
            BaseType::Instant(InstantUnit::Ms),
            BaseType::Enum(vec!["'A'".to_owned()]),
            BaseType::Id(fp(&["db"], &["items"])),
            BaseType::Row(fp(&["db"], &["items"])),
            BaseType::Pick {
                schema: fp(&["db"], &["items"]),
                fields: vec!["qty".to_owned()],
            },
            BaseType::Fk {
                schema: fp(&["db"], &["items"]),
                column: "id".to_owned(),
            },
            BaseType::Option(Box::new(TypeExpr {
                base: BaseType::Bool,
                optional: false,
            })),
            BaseType::List {
                elem: Box::new(TypeExpr {
                    base: BaseType::Int(Some(RangeSpec { lo: None, hi: None })),
                    optional: false,
                }),
                range: None,
            },
            BaseType::Map {
                key: Box::new(TypeExpr {
                    base: BaseType::Text {
                        range: rng,
                        unit: TextUnit::Bytes,
                    },
                    optional: false,
                }),
                value: Box::new(TypeExpr {
                    base: BaseType::Bool,
                    optional: false,
                }),
                range: None,
            },
            BaseType::Named(fp(&["AliasT"], &[])),
            BaseType::Named(fp(&["DistinctT"], &[])),
            BaseType::Named(fp(&["OpaqueT"], &[])),
            BaseType::Named(fp(&["RecS"], &[])),
            BaseType::Named(fp(&["db"], &["items"])),
            BaseType::Named(fp(&["UnknownSym"], &[])),
        ];
        for b in bases {
            let _ = resolve_type_nominal_tag(
                &idx,
                "App::Rt",
                &TypeExpr {
                    base: b,
                    optional: false,
                },
                0,
            );
        }
        assert_eq!(
            resolve_type_nominal_tag(
                &idx,
                "App::Rt",
                &TypeExpr {
                    base: BaseType::Bool,
                    optional: false
                },
                9
            ),
            NominalTag::Unknown
        );

        // `expand_record_fields_with_tags` on Row, Pick, Named(struct), Named(schema).
        let ti = TypeInfo {
            fields: BTreeMap::from([
                ("id".to_owned(), TypeInfo::default()),
                ("qty".to_owned(), TypeInfo::default()),
                ("kind".to_owned(), TypeInfo::default()),
                ("a".to_owned(), TypeInfo::default()),
                ("b".to_owned(), TypeInfo::default()),
            ]),
            ..TypeInfo::default()
        };
        assert!(
            !expand_record_fields_with_tags(
                &idx,
                "App::Rt",
                &TypeExpr {
                    base: BaseType::Row(fp(&["db"], &["items"])),
                    optional: false
                },
                &ti,
                None
            )
            .is_empty()
        );
        assert!(
            !expand_record_fields_with_tags(
                &idx,
                "App::Rt",
                &TypeExpr {
                    base: BaseType::Pick {
                        schema: fp(&["db"], &["items"]),
                        fields: vec!["qty".to_owned()]
                    },
                    optional: false
                },
                &ti,
                None
            )
            .is_empty()
        );
        assert!(
            !expand_record_fields_with_tags(
                &idx,
                "App::Rt",
                &TypeExpr {
                    base: BaseType::Named(fp(&["RecS"], &[])),
                    optional: false
                },
                &ti,
                None
            )
            .is_empty()
        );
        assert!(
            !expand_record_fields_with_tags(
                &idx,
                "App::Rt",
                &TypeExpr {
                    base: BaseType::Named(fp(&["db"], &["items"])),
                    optional: false
                },
                &ti,
                None
            )
            .is_empty()
        );
    }
}

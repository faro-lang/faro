//! Node summarizers, token-budget fitting, and line/JSON slice payload rendering for `v0.2`.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use faro_syntax::v02::ast::{
    AttrItem, AttrKey, AttrVal, CompMemberKind, Expr, InvariantDecl, MachineDecl, MachineMember,
    MachineTail, PortDecl, SchemaDecl, SchemaMemberKind, TopEntryKind,
};
use faro_syntax::v02::ast_flow::{CompensateSection, FlowDecl, FlowStepItem, StepDecl};

use crate::v02::catalog::Catalog;
use crate::v02::query::{OutputFormat, estimate_tokens, json_str};

use super::{MIN_SLICE_TOKENS, SliceError, SliceNode};

pub(super) fn collect_unknowns(catalog: &Catalog, selected: &[SliceNode]) -> Vec<String> {
    let mut unknowns = Vec::new();
    let selected_ids: BTreeSet<&str> = selected.iter().map(|n| n.id.as_str()).collect();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Component(comp) = &entry.kind {
                for m in &comp.members {
                    if let CompMemberKind::Port(port) = &m.kind {
                        let fqn = format!("{ns}::{}.{}", comp.name, port.name);
                        if !selected_ids.contains(fqn.as_str()) {
                            continue;
                        }
                        let has_env = port
                            .body
                            .as_ref()
                            .and_then(|b| b.returns.as_ref())
                            .and_then(|r| r.env_err.as_ref())
                            .is_some_and(|es| !es.is_empty());
                        let has_pure = m.bracket_attrs.iter().any(|a| {
                            matches!(
                                a,
                                AttrItem::Positional(AttrVal::Expr(Expr::FieldPath(fp)))
                                if fp.fields.is_empty()
                                    && fp.path.segments.len() == 1
                                    && fp.path.segments[0] == "pure"
                            )
                        });
                        if !has_env && !has_pure {
                            unknowns.push(format!(
                                "{fqn}: no env_err outcomes declared (ambient failures unmodeled)"
                            ));
                        }
                    }
                }
            }
        }
    }
    unknowns.sort();
    unknowns.truncate(5);
    unknowns
}

pub(super) fn summarize_port(comp: &str, attrs: &[AttrItem], port: &PortDecl) -> String {
    let mut out = format!("{comp}.{}({})", port.name, port.params.len());
    if let Some(ret) = port.body.as_ref().and_then(|b| b.returns.as_ref()) {
        if let Some(ls) = &ret.logic_err
            && !ls.is_empty()
        {
            let tags: Vec<&str> = ls.iter().map(|s| s.tag.as_str()).collect();
            let _ = write!(out, " logic_err[{}]", tags.join(","));
        }
        if let Some(es) = &ret.env_err
            && !es.is_empty()
        {
            let tags: Vec<&str> = es.iter().map(|s| s.tag.as_str()).collect();
            let _ = write!(out, " env_err[{}]", tags.join(","));
        }
    }
    let has_idem = attrs.iter().any(|a| {
        matches!(
            a,
            AttrItem::Named {
                key: AttrKey::Word(k),
                ..
            } if k == "idempotent_by"
        )
    });
    if has_idem {
        out.push_str(" idem");
    }
    out
}

pub(super) fn summarize_machine(mc: &MachineDecl) -> String {
    match &mc.tail {
        MachineTail::Inline { members, .. } => {
            let tr_count = members
                .iter()
                .filter(|m| matches!(m, MachineMember::Transition(_)))
                .count();
            let ctr_count = members
                .iter()
                .filter(|m| matches!(m, MachineMember::Counter(_)))
                .count();
            format!(
                "machine {} ({tr_count} transitions, {ctr_count} counters)",
                mc.name
            )
        }
        MachineTail::Pattern(pat) => {
            format!("machine {} = {}", mc.name, pat.path.segments.join("::"))
        }
    }
}

pub(super) fn summarize_schema(ds_name: &str, s: &SchemaDecl) -> String {
    let cols: Vec<&str> = s
        .members
        .iter()
        .filter_map(|m| match &m.kind {
            SchemaMemberKind::Column(c) => Some(c.name.as_str()),
            SchemaMemberKind::Pk(_) | SchemaMemberKind::Unique(_) | SchemaMemberKind::Fk(_) => None,
        })
        .collect();
    format!("schema {ds_name}.{} [{}]", s.name, cols.join(", "))
}

pub(super) fn summarize_flow(f: &FlowDecl) -> String {
    let steps = flow_steps(f);
    let names: Vec<&str> = steps.iter().map(|s| s.name.as_str()).collect();
    format!(
        "flow {} ({} steps: {})",
        f.name,
        names.len(),
        names.join(" > ")
    )
}

pub(super) fn summarize_invariant(attrs: &[AttrItem], inv: &InvariantDecl) -> String {
    let check_mode = attrs
        .iter()
        .find_map(|a| {
            if let AttrItem::Named {
                key: AttrKey::Word(k),
                value: AttrVal::Expr(Expr::FieldPath(fp)),
            } = a
                && k == "check"
                && fp.fields.is_empty()
                && fp.path.segments.len() == 1
            {
                Some(fp.path.segments[0].as_str())
            } else {
                None
            }
        })
        .unwrap_or("always");
    format!("inv {} ({check_mode})", inv.name)
}

pub(super) fn summarize_attrs(attrs: &[AttrItem]) -> String {
    attrs
        .iter()
        .filter_map(|a| match a {
            AttrItem::Named {
                key: AttrKey::Word(k),
                ..
            } => Some(k.as_str()),
            AttrItem::Positional(AttrVal::Expr(Expr::FieldPath(fp)))
                if fp.fields.is_empty() && fp.path.segments.len() == 1 =>
            {
                Some(fp.path.segments[0].as_str())
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Flattens all executable [`StepDecl`]s in a `v0.2` [`FlowDecl`] (including steps nested inside
/// `transaction` / `lock` blocks across `steps` and `compensate`).
#[must_use]
pub fn flow_steps(flow: &FlowDecl) -> Vec<&StepDecl> {
    fn collect<'a>(items: &'a [FlowStepItem], out: &mut Vec<&'a StepDecl>) {
        for item in items {
            match item {
                FlowStepItem::Step(s) => out.push(s),
                FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                    collect(&b.items, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    if let Some(steps) = &flow.steps {
        collect(&steps.items, &mut out);
    }
    if let Some(CompensateSection::Steps(block)) = &flow.compensate {
        collect(&block.items, &mut out);
    }
    out
}

pub(super) struct FittedSlice {
    pub(super) nodes: Vec<SliceNode>,
    pub(super) cycles: Vec<String>,
    pub(super) unknowns: Vec<String>,
    pub(super) truncated_count: usize,
    pub(super) more_cursor: Option<String>,
    pub(super) rendered: String,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn fit_to_budget(
    catalog_name: &str,
    short_base: &str,
    max_tokens: usize,
    format: OutputFormat,
    all_nodes: &[SliceNode],
    cycles: &[String],
    unknowns: &[String],
    include_cycles: bool,
) -> Option<FittedSlice> {
    let mut kept_unknowns: Vec<String> = unknowns.to_vec();
    let mut kept_cycles: Vec<String> = cycles.to_vec();

    loop {
        let base_cursor = (!all_nodes.is_empty()).then(|| "offset:0".to_owned());
        let dropped_meta =
            (cycles.len() - kept_cycles.len()) + (unknowns.len() - kept_unknowns.len());
        let cycles_truncated = kept_cycles.len() < cycles.len();
        let base_rendered = render_slice_payload(
            catalog_name,
            short_base,
            max_tokens,
            format,
            &[],
            &kept_cycles,
            &kept_unknowns,
            all_nodes.len() + dropped_meta,
            base_cursor.as_deref(),
            include_cycles,
            cycles_truncated,
        );
        if estimate_tokens(&base_rendered) <= max_tokens {
            break;
        }
        if !kept_unknowns.is_empty() {
            kept_unknowns.pop();
        } else if !kept_cycles.is_empty() {
            kept_cycles.pop();
        } else {
            return None;
        }
    }

    let mut kept = Vec::new();
    'nodes: for node in all_nodes {
        let mut candidate = kept.clone();
        candidate.push(node.clone());
        let omitted_nodes = all_nodes.len() - candidate.len();
        let cursor = (omitted_nodes > 0).then(|| format!("offset:{}", candidate.len()));
        let saved_unknowns = kept_unknowns.clone();
        let cycles_truncated = kept_cycles.len() < cycles.len();
        loop {
            let dropped_meta =
                (cycles.len() - kept_cycles.len()) + (unknowns.len() - kept_unknowns.len());
            let rendered = render_slice_payload(
                catalog_name,
                short_base,
                max_tokens,
                format,
                &candidate,
                &kept_cycles,
                &kept_unknowns,
                omitted_nodes + dropped_meta,
                cursor.as_deref(),
                include_cycles,
                cycles_truncated,
            );
            if estimate_tokens(&rendered) <= max_tokens {
                kept = candidate;
                break;
            }
            if kept_unknowns.is_empty() {
                kept_unknowns = saved_unknowns;
                break 'nodes;
            }
            kept_unknowns.pop();
        }
    }
    let omitted_nodes = all_nodes.len() - kept.len();
    let dropped_meta = (cycles.len() - kept_cycles.len()) + (unknowns.len() - kept_unknowns.len());
    let truncated_count = omitted_nodes + dropped_meta;
    let more_cursor = (omitted_nodes > 0).then(|| format!("offset:{}", kept.len()));
    let cycles_truncated = kept_cycles.len() < cycles.len();
    let rendered = render_slice_payload(
        catalog_name,
        short_base,
        max_tokens,
        format,
        &kept,
        &kept_cycles,
        &kept_unknowns,
        truncated_count,
        more_cursor.as_deref(),
        include_cycles,
        cycles_truncated,
    );
    Some(FittedSlice {
        nodes: kept,
        cycles: kept_cycles,
        unknowns: kept_unknowns,
        truncated_count,
        more_cursor,
        rendered,
    })
}

#[allow(clippy::too_many_arguments)]
fn render_slice_payload(
    catalog_name: &str,
    short_base: &str,
    max_tokens: usize,
    format: OutputFormat,
    nodes: &[SliceNode],
    cycles: &[String],
    unknowns: &[String],
    truncated: usize,
    more: Option<&str>,
    include_cycles: bool,
    cycles_truncated: bool,
) -> String {
    match format {
        OutputFormat::Line => render_slice_line(
            catalog_name,
            short_base,
            max_tokens,
            nodes,
            cycles,
            unknowns,
            truncated,
            more,
            include_cycles,
            cycles_truncated,
        ),
        OutputFormat::Json => render_slice_json(
            catalog_name,
            short_base,
            max_tokens,
            nodes,
            cycles,
            unknowns,
            truncated,
            more,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_slice_line(
    catalog_name: &str,
    short_base: &str,
    max_tokens: usize,
    nodes: &[SliceNode],
    cycles: &[String],
    unknowns: &[String],
    truncated: usize,
    more: Option<&str>,
    include_cycles: bool,
    cycles_truncated: bool,
) -> String {
    let mut body = String::new();
    for node in nodes {
        let _ = writeln!(body, "[{}] {} :: {}", node.kind, node.id, node.summary);
    }
    if include_cycles {
        if !cycles.is_empty() {
            body.push_str("# cycles\n");
            for c in cycles {
                let _ = writeln!(body, "  {c}");
            }
        } else if !cycles_truncated {
            body.push_str("# cycles none\n");
        }
    }
    if !unknowns.is_empty() {
        body.push_str("# unknowns\n");
        for (i, u) in unknowns.iter().enumerate() {
            let _ = writeln!(body, "  U{} {u}", i + 1);
        }
    }
    let more_part = more.map_or_else(String::new, |m| format!(" more={m}"));
    let mut est = 0usize;
    let mut out = String::new();
    for _ in 0..3 {
        out = format!(
            "FARO slice dom={catalog_name} base={short_base} tok={est}/{max_tokens} code_sync=unverified truncated={truncated}{more_part}\n{body}"
        );
        let next = estimate_tokens(&out);
        if next == est {
            break;
        }
        est = next;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn render_slice_json(
    catalog_name: &str,
    short_base: &str,
    max_tokens: usize,
    nodes: &[SliceNode],
    cycles: &[String],
    unknowns: &[String],
    truncated: usize,
    more: Option<&str>,
) -> String {
    let mut body = String::from(",\"nodes\":[");
    for (i, n) in nodes.iter().enumerate() {
        if i > 0 {
            body.push(',');
        }
        let _ = write!(
            body,
            "{{\"id\":{},\"kind\":{},\"public\":{},\"summary\":{}}}",
            json_str(&n.id),
            json_str(n.kind),
            n.public,
            json_str(&n.summary)
        );
    }
    body.push_str("],\"cycles\":[");
    for (i, c) in cycles.iter().enumerate() {
        if i > 0 {
            body.push(',');
        }
        body.push_str(&json_str(c));
    }
    body.push_str("],\"unknowns\":[");
    for (i, u) in unknowns.iter().enumerate() {
        if i > 0 {
            body.push(',');
        }
        body.push_str(&json_str(u));
    }
    body.push_str("]}");

    let more_json = more.map_or_else(|| "null".to_owned(), json_str);
    let mut est = 0usize;
    let mut out = String::new();
    for _ in 0..3 {
        out = format!(
            "{{\"hdr\":{{\"dom\":{},\"base\":{},\"tok_used\":{est},\"tok_cap\":{max_tokens},\"code_sync\":\"unverified\",\"truncated\":{truncated},\"more\":{more_json}}}{body}",
            json_str(catalog_name),
            json_str(short_base),
        );
        let next = estimate_tokens(&out);
        if next == est {
            break;
        }
        est = next;
    }
    out
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}...")
    } else {
        head
    }
}

pub(super) fn render_slice_error(
    catalog_name: &str,
    short_base: &str,
    max_tokens: usize,
    errors: &[SliceError],
    format: OutputFormat,
) -> (String, usize) {
    let mut working = errors.to_vec();
    let mut truncated = 0usize;
    loop {
        let rendered = render_slice_error_once(
            catalog_name,
            short_base,
            max_tokens,
            &working,
            truncated,
            format,
        );
        if max_tokens < MIN_SLICE_TOKENS || estimate_tokens(&rendered) <= max_tokens {
            return (rendered, truncated);
        }
        let mut shrank = false;
        for err in working.iter_mut().rev() {
            if err.nearest.pop().is_some() {
                truncated += 1;
                shrank = true;
                break;
            }
        }
        if shrank {
            continue;
        }
        if working.len() > 1 {
            working.pop();
            truncated += 1;
            continue;
        }
        if let Some(err) = working.first_mut() {
            let msg_chars = err.message.chars().count();
            if msg_chars > 12 {
                err.message = truncate_chars(&err.message, msg_chars / 2);
                truncated += 1;
                continue;
            }
            let tgt_chars = err.target.chars().count();
            if tgt_chars > 8 {
                err.target = truncate_chars(&err.target, tgt_chars / 2);
                truncated += 1;
                continue;
            }
            if !err.message.is_empty() || !err.target.is_empty() {
                err.message.clear();
                err.target.clear();
                truncated += 1;
                continue;
            }
        }
        let compact = match format {
            OutputFormat::Line => format!("error E_BUDGET max_tokens={max_tokens}\n"),
            OutputFormat::Json => format!("{{\"error\":\"E_BUDGET\",\"tok_cap\":{max_tokens}}}"),
        };
        return (compact, truncated + 1);
    }
}

fn render_slice_error_once(
    catalog_name: &str,
    short_base: &str,
    max_tokens: usize,
    errors: &[SliceError],
    truncated: usize,
    format: OutputFormat,
) -> String {
    match format {
        OutputFormat::Line => {
            let mut body = String::new();
            for err in errors {
                let _ = write!(body, "error {} {}", err.code, err.message);
                if !err.nearest.is_empty() {
                    let _ = write!(body, " nearest=[{}]", err.nearest.join(", "));
                }
                body.push('\n');
            }
            let mut est = 0usize;
            let mut out = String::new();
            for _ in 0..3 {
                out = format!(
                    "FARO slice dom={catalog_name} base={short_base} tok={est}/{max_tokens} code_sync=unverified truncated={truncated}\n{body}"
                );
                let next = estimate_tokens(&out);
                if next == est {
                    break;
                }
                est = next;
            }
            out
        }
        OutputFormat::Json => {
            let mut body = String::from(",\"errors\":[");
            for (i, err) in errors.iter().enumerate() {
                if i > 0 {
                    body.push(',');
                }
                let nearest: Vec<String> = err.nearest.iter().map(|s| json_str(s)).collect();
                let _ = write!(
                    body,
                    "{{\"code\":{},\"target\":{},\"message\":{},\"nearest\":[{}]}}",
                    json_str(err.code),
                    json_str(&err.target),
                    json_str(&err.message),
                    nearest.join(",")
                );
            }
            body.push_str("]}");
            let mut est = 0usize;
            let mut out = String::new();
            for _ in 0..3 {
                out = format!(
                    "{{\"hdr\":{{\"dom\":{},\"base\":{},\"tok_used\":{est},\"tok_cap\":{max_tokens},\"code_sync\":\"unverified\",\"truncated\":{truncated}}}{body}",
                    json_str(catalog_name),
                    json_str(short_base)
                );
                let next = estimate_tokens(&out);
                if next == est {
                    break;
                }
                est = next;
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v02::query::slice::SliceError;

    #[test]
    fn render_slice_error_and_truncation_cover_line_and_json_shrinking() {
        let errs = vec![
            SliceError {
                code: "E_UNKNOWN_ID",
                target: "very_long_target_name_for_slice_error_shrinking_0123456789".to_owned(),
                message: "m".repeat(300),
                nearest: vec!["App::A::c.p".to_owned(), "App::A::c.q".to_owned()],
            },
            SliceError {
                code: "E_UNKNOWN_ID",
                target: "second_target".to_owned(),
                message: "n".repeat(200),
                nearest: vec!["App::B::x".to_owned()],
            },
        ];
        for fmt in [OutputFormat::Line, OutputFormat::Json] {
            let (normal, _) = render_slice_error(
                "very_long_slice_domain_name_0123456789",
                "abcdef0123456789",
                500,
                &errs,
                fmt,
            );
            assert!(!normal.is_empty());
            let (tight, _) = render_slice_error(
                "very_long_slice_domain_name_0123456789",
                "abcdef0123456789",
                MIN_SLICE_TOKENS,
                &errs,
                fmt,
            );
            assert!(!tight.is_empty());
        }
        assert_eq!(truncate_chars("abcdef", 10), "abcdef");
        assert_eq!(truncate_chars("abcdefghij", 5), "abcde...");
    }
}

//! Node summarizers, token-budget fitting, and line/JSON slice payload rendering.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::catalog::Catalog;
use crate::query::{OutputFormat, estimate_tokens, json_str};
use crate::syntax::ast::{
    CompMemberKind, Effect, FlowBody, InvScope, MachineKind, MachineMember, PortClause,
    SchemaMember, StepDecl, TopEntryKind,
};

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
                            .tail
                            .clauses
                            .iter()
                            .any(|c| matches!(c, PortClause::Env(tags) if !tags.is_empty()));
                        let has_pure = port.tail.clauses.iter().any(|c| {
                            matches!(c, PortClause::Effects(es) if es.iter().any(|e| matches!(e, Effect::Pure)))
                        });
                        if !has_env && !has_pure {
                            unknowns.push(format!(
                                "{fqn}: no env outcomes declared (ambient failures unmodeled)"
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

pub(super) fn summarize_port(comp: &str, port: &crate::syntax::ast::PortDecl) -> String {
    let mut out = format!("{comp}.{}({})", port.name, port.tail.params.len());
    for clause in &port.tail.clauses {
        match clause {
            PortClause::Fails(fs) if !fs.is_empty() => {
                let tags: Vec<&str> = fs.iter().map(|f| f.tag.as_str()).collect();
                let _ = write!(out, " fails[{}]", tags.join(","));
            }
            PortClause::Env(es) if !es.is_empty() => {
                let _ = write!(out, " env[{}]", es.join(","));
            }
            PortClause::Idempotent(_) => out.push_str(" idem"),
            _ => {}
        }
    }
    out
}

pub(super) fn summarize_machine(mc: &crate::syntax::ast::MachineDecl) -> String {
    match &mc.kind {
        MachineKind::Inline { members, .. } => {
            let tr_count = members
                .iter()
                .filter(|m| matches!(m, MachineMember::Transition(_)))
                .count();
            let ctr_count = members
                .iter()
                .filter(|m| matches!(m, MachineMember::GhostCounter { .. }))
                .count();
            format!(
                "machine {} ({tr_count} transitions, {ctr_count} counters)",
                mc.name
            )
        }
        MachineKind::Pattern(pat) => {
            format!("machine {} = {}", mc.name, pat.path.segments.join("::"))
        }
    }
}

pub(super) fn summarize_schema(s: &crate::syntax::ast::SchemaDecl) -> String {
    let cols: Vec<&str> = s
        .members
        .iter()
        .filter_map(|m| match m {
            SchemaMember::Column(c) => Some(c.name.as_str()),
            SchemaMember::TableKey { .. } => None,
        })
        .collect();
    format!("schema {} [{}]", s.name, cols.join(", "))
}

pub(super) fn summarize_flow(f: &crate::syntax::ast::FlowDecl) -> String {
    let steps = flow_steps(f);
    let names: Vec<&str> = steps.iter().map(|s| s.name.as_str()).collect();
    format!(
        "flow {} ({} steps: {})",
        f.name,
        names.len(),
        names.join(" > ")
    )
}

pub(super) fn summarize_invariant(inv: &crate::syntax::ast::InvariantDecl) -> String {
    let scope = match &inv.scope {
        InvScope::Always => "always".to_owned(),
        InvScope::OnTerminalExit => "on_terminal_exit".to_owned(),
        InvScope::OnQuiescence => "on_quiescence".to_owned(),
        InvScope::OnInvoke(r) => format!("on_invoke {}", format_ref(r)),
    };
    format!("inv {} ({scope})", inv.name)
}

pub(super) fn summarize_attrs(attrs: &[crate::syntax::ast::AttrItem]) -> String {
    attrs
        .iter()
        .filter_map(|a| match a {
            crate::syntax::ast::AttrItem::Named {
                key: crate::syntax::ast::AttrKey::Word(k),
                ..
            } => Some(k.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn flow_steps(flow: &crate::syntax::ast::FlowDecl) -> Vec<&StepDecl> {
    let mut out = Vec::new();
    match &flow.body {
        FlowBody::Explicit(items) => {
            for it in items {
                out.push(&it.step);
            }
        }
        FlowBody::Sectioned { steps, compensate } => {
            for s in steps {
                out.push(s);
            }
            if let Some(crate::syntax::ast::CompensateSection::Steps(cs)) = compensate {
                for s in cs {
                    out.push(s);
                }
            }
        }
    }
    out
}

pub(super) fn format_ref(r: &crate::syntax::ast::Ref) -> String {
    let mut out = r.field_path.path.segments.join("::");
    for f in &r.field_path.fields {
        out.push('.');
        out.push_str(f);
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

    // First trim lower-priority metadata (`unknowns`, then `cycles`) until the empty-node envelope fits.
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

    // Incrementally add nodes in deterministic priority order while staying strictly within `max_tokens`.
    // Trim lower-priority `unknowns` before dropping higher-priority nodes under tight budgets;
    // if a node still cannot fit even with all `unknowns` trimmed, restore `unknowns` and stop.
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
pub(super) fn render_slice_payload(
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
pub(super) fn render_slice_line(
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
    // Converge `tok=<n>` on the actual formatted string so header `tok` == `estimate_tokens(out)`.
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
pub(super) fn render_slice_json(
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

pub(super) fn truncate_chars(s: &str, max_chars: usize) -> String {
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
        // Budget-cap multi-target error lists: trim trailing `nearest` hints first, then trailing errors,
        // then shorten the remaining error's message/target so `tok_used <= max_tokens` holds unconditionally.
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
        // Last resort when even the error envelope exceeds `max_tokens`: emit a compact E_BUDGET envelope.
        let compact = match format {
            OutputFormat::Line => format!("error E_BUDGET max_tokens={max_tokens}\n"),
            OutputFormat::Json => format!("{{\"error\":\"E_BUDGET\",\"tok_cap\":{max_tokens}}}"),
        };
        return (compact, truncated + 1);
    }
}

pub(super) fn render_slice_error_once(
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

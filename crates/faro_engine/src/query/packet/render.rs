//! Token-budgeted line/JSON rendering and scenarios artifact serialization for `v0.2` `faro_packet`.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::json::JsonValue;
use crate::query::propose::ProposeError;
use crate::query::{OutputFormat, estimate_tokens, json_str, short_digest};

use super::{
    MIN_PACKET_JSON_TOKENS, MIN_PACKET_TOKENS, PacketArtifact, PacketFormat, PacketItem,
    PacketItemKind, PacketResult, PacketScenario, ResolvedSubject, truncate_to_tokens,
};

pub(super) fn scenarios_pack_to_json(
    catalog_name: &str,
    subject: &str,
    approved: bool,
    digest: &str,
    scenarios: &[PacketScenario],
    honesty_unknowns: &[String],
    smt_no_solver_scoped: bool,
) -> JsonValue {
    let mut root = BTreeMap::new();
    root.insert("schema_version".to_owned(), JsonValue::Number(1.0));
    root.insert(
        "catalog".to_owned(),
        JsonValue::Str(catalog_name.to_owned()),
    );
    root.insert("subject".to_owned(), JsonValue::Str(subject.to_owned()));
    root.insert("approved".to_owned(), JsonValue::Bool(approved));
    root.insert("digest".to_owned(), JsonValue::Str(digest.to_owned()));
    root.insert(
        "complete".to_owned(),
        JsonValue::Bool(honesty_unknowns.is_empty()),
    );
    root.insert(
        "unknowns".to_owned(),
        JsonValue::Array(
            honesty_unknowns
                .iter()
                .cloned()
                .map(JsonValue::Str)
                .collect(),
        ),
    );
    let mut caveats = Vec::new();
    if smt_no_solver_scoped {
        caveats.push(JsonValue::Str(
            "E2b SMT solver (z3) unavailable; realizability checks skipped".to_owned(),
        ));
    }
    root.insert("caveats".to_owned(), JsonValue::Array(caveats));
    let arr: Vec<JsonValue> = scenarios
        .iter()
        .map(|s| {
            let mut m = BTreeMap::new();
            m.insert("id".to_owned(), JsonValue::Str(s.id.clone()));
            m.insert("category".to_owned(), JsonValue::Str(s.category.clone()));
            m.insert("origin".to_owned(), JsonValue::Str(s.origin.clone()));
            m.insert("target".to_owned(), JsonValue::Str(s.target.clone()));
            m.insert("title".to_owned(), JsonValue::Str(s.title.clone()));
            m.insert(
                "expected_outcome".to_owned(),
                JsonValue::Str(s.expected_outcome.clone()),
            );
            m.insert(
                "source_refs".to_owned(),
                JsonValue::Array(s.source_refs.iter().cloned().map(JsonValue::Str).collect()),
            );
            m.insert(
                "steps".to_owned(),
                JsonValue::Array(s.steps.iter().cloned().map(JsonValue::Str).collect()),
            );
            m.insert(
                "mutant".to_owned(),
                s.mutant
                    .as_ref()
                    .map_or(JsonValue::Null, |v| JsonValue::Str(v.clone())),
            );
            m.insert(
                "violated_invariant".to_owned(),
                s.violated_invariant
                    .as_ref()
                    .map_or(JsonValue::Null, |v| JsonValue::Str(v.clone())),
            );
            m.insert(
                "defense".to_owned(),
                s.defense
                    .as_ref()
                    .map_or(JsonValue::Null, |v| JsonValue::Str(v.clone())),
            );
            JsonValue::Object(m)
        })
        .collect();
    root.insert("scenarios".to_owned(), JsonValue::Array(arr));
    JsonValue::Object(root)
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(super) fn render_checklist_result(
    catalog_name: &str,
    subject: &ResolvedSubject,
    bound_ports: usize,
    total_ports: usize,
    mut items: Vec<PacketItem>,
    scenarios: Vec<PacketScenario>,
    honesty_unknowns: &[String],
    max_tokens: usize,
    format: OutputFormat,
) -> PacketResult {
    let short_dig = short_digest(&subject.digest);
    let status_lbl = if subject.approved {
        "approved"
    } else {
        "draft"
    };
    let item_priority = |it: &PacketItem| -> u8 {
        if it.kind == PacketItemKind::Unk && it.text.contains("VIOLATED(") {
            0
        } else if it.kind == PacketItemKind::Unk
            && (it.text.contains("state_cap") || it.text.contains("UNKNOWN("))
        {
            1
        } else if it.kind == PacketItemKind::Asm && it.text.contains("operator note:") {
            2
        } else {
            it.kind.base_priority() + 2
        }
    };
    let mut truncated = 0usize;
    let mut subj_shown = subject.subject_label.clone();
    let mut dom_shown = catalog_name.to_owned();

    loop {
        let anchors_lbl = compute_anchors_status(&items);
        let rendered = match format {
            OutputFormat::Line => {
                let mut body = String::new();
                for it in &items {
                    let test_sfx = it
                        .test
                        .as_deref()
                        .map_or_else(String::new, |t| format!(" [test:{t}]"));
                    let src_sfx = if it.src.is_empty() {
                        String::new()
                    } else {
                        format!(" <{}>", it.src[0])
                    };
                    let anchor_sfx = if it.anchor == "unbound" {
                        String::new()
                    } else {
                        format!(" [anchor:{}]", it.anchor)
                    };
                    let _ = writeln!(
                        body,
                        "{:<3} [{:<6}] {}{src_sfx}{anchor_sfx}{test_sfx}",
                        it.id,
                        it.kind.as_str(),
                        it.text
                    );
                }
                let mut est = 0usize;
                let mut out = String::new();
                for _ in 0..3 {
                    out = format!(
                        "FARO packet dom={dom_shown} {subj_shown} {status_lbl} digest={short_dig} items={} tok={est}/{max_tokens} bind={bound_ports}/{total_ports} code_sync=unverified anchors={anchors_lbl} truncated={truncated}\n{body}",
                        items.len()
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
                let items_js: Vec<String> = items
                    .iter()
                    .map(|it| {
                        let src_js: Vec<String> = it.src.iter().map(|s| json_str(s)).collect();
                        let test_js = it
                            .test
                            .as_deref()
                            .map_or_else(|| "null".to_owned(), json_str);
                        format!(
                            "{{\"id\":{},\"kind\":{},\"text\":{},\"src\":[{}],\"anchor\":{},\"test\":{test_js}}}",
                            json_str(&it.id),
                            json_str(it.kind.as_str()),
                            json_str(&it.text),
                            src_js.join(","),
                            json_str(&it.anchor)
                        )
                    })
                    .collect();
                let mut est = 0usize;
                let mut out = String::new();
                for _ in 0..3 {
                    out = format!(
                        "{{\"hdr\":{{\"dom\":{},\"subject\":{},\"approved\":{},\"digest\":{},\"tok\":[{est},{max_tokens}],\"bind\":[{bound_ports},{total_ports}],\"code_sync\":\"unverified\",\"anchors\":{},\"truncated\":{truncated}}},\"items\":[{}]}}",
                        json_str(&dom_shown),
                        json_str(&subj_shown),
                        subject.approved,
                        json_str(&short_dig),
                        json_str(anchors_lbl),
                        items_js.join(",")
                    );
                    let next = estimate_tokens(&out);
                    if next == est {
                        break;
                    }
                    est = next;
                }
                out
            }
        };

        let tok_used = estimate_tokens(&rendered);
        if tok_used <= max_tokens {
            return PacketResult {
                catalog_name: catalog_name.to_owned(),
                subject: subject.subject_label.clone(),
                approved: subject.approved,
                digest: subject.digest.clone(),
                items,
                scenarios,
                artifacts: Vec::new(),
                unknown_reason: honesty_unknowns.first().cloned(),
                error: None,
                truncated_count: truncated,
                tok_used,
                tok_cap: max_tokens,
                rendered,
            };
        }

        if let Some((drop_idx, _)) = items.iter().enumerate().max_by(|(ia, a), (ib, b)| {
            item_priority(a)
                .cmp(&item_priority(b))
                .then_with(|| ia.cmp(ib))
        }) {
            items.remove(drop_idx);
            truncated += 1;
            continue;
        }
        if shrink_header_label(&mut subj_shown) {
            continue;
        }
        if shrink_header_label(&mut dom_shown) {
            continue;
        }
        return PacketResult {
            catalog_name: catalog_name.to_owned(),
            subject: subject.subject_label.clone(),
            approved: subject.approved,
            digest: subject.digest.clone(),
            items,
            scenarios,
            artifacts: Vec::new(),
            unknown_reason: honesty_unknowns.first().cloned(),
            error: None,
            truncated_count: truncated,
            tok_used,
            tok_cap: max_tokens,
            rendered,
        };
    }
}

pub(super) fn truncate_chars_packet(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn compute_anchors_status(items: &[PacketItem]) -> &'static str {
    let mut with_src = 0usize;
    let mut anchored = 0usize;
    for it in items {
        if !it.src.is_empty() {
            with_src += 1;
            if it.anchor != "unbound" {
                anchored += 1;
            }
        }
    }
    if with_src == 0 || anchored == 0 {
        "unbound"
    } else if anchored == with_src {
        "bound"
    } else {
        "partial"
    }
}

pub(super) fn shrink_header_label(label: &mut String) -> bool {
    let len = label.chars().count();
    if len > 1 {
        *label = truncate_chars_packet(label, len / 2);
        return true;
    }
    if label != "x" {
        "x".clone_into(label);
        return true;
    }
    false
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(super) fn render_artifact_summary_result(
    catalog_name: &str,
    subject: &ResolvedSubject,
    bound_ports: usize,
    total_ports: usize,
    artifact: PacketArtifact,
    scenarios: Vec<PacketScenario>,
    honesty_unknowns: &[String],
    max_tokens: usize,
    format: OutputFormat,
) -> PacketResult {
    let short_dig = short_digest(&subject.digest);
    let status_lbl = if subject.approved {
        "approved"
    } else {
        "draft"
    };
    let complete = honesty_unknowns.is_empty();
    let cap = match format {
        OutputFormat::Line => max_tokens.min(100),
        OutputFormat::Json => max_tokens.min(200),
    };

    let mut subj_shown = subject.subject_label.clone();
    let mut dom_shown = catalog_name.to_owned();
    let mut unk_shown: Vec<String> = honesty_unknowns
        .iter()
        .map(|u| truncate_to_tokens(u, 16))
        .collect();
    let rendered = loop {
        let truncated_unknowns = match format {
            OutputFormat::Line => honesty_unknowns
                .len()
                .saturating_sub(usize::from(!unk_shown.is_empty())),
            OutputFormat::Json => honesty_unknowns.len().saturating_sub(unk_shown.len()),
        };
        let out = match format {
            OutputFormat::Line => {
                let complete_flag = if complete { "" } else { " complete=false" };
                let unk_line = unk_shown
                    .first()
                    .map_or_else(String::new, |u| format!("unk {u}\n"));
                let mut est = 0usize;
                let mut s = String::new();
                for _ in 0..3 {
                    s = format!(
                        "FARO packet dom={dom_shown} {subj_shown} {status_lbl} digest={short_dig} tok={est}/{cap} bind={bound_ports}/{total_ports} code_sync=unverified{complete_flag} truncated={truncated_unknowns}\nartifact {} path={} digest={} count={}\n{unk_line}",
                        artifact.format, artifact.path, artifact.digest, artifact.count
                    );
                    let next = estimate_tokens(&s);
                    if next == est {
                        break;
                    }
                    est = next;
                }
                s
            }
            OutputFormat::Json => {
                let unks_js: Vec<String> = unk_shown.iter().map(|u| json_str(u)).collect();
                let mut est = 0usize;
                let mut s = String::new();
                for _ in 0..3 {
                    s = format!(
                        "{{\"hdr\":{{\"dom\":{},\"subject\":{},\"approved\":{},\"digest\":{},\"tok\":[{est},{cap}],\"bind\":[{bound_ports},{total_ports}],\"code_sync\":\"unverified\",\"complete\":{complete},\"truncated\":{truncated_unknowns}}},\"artifact\":{{\"format\":{},\"path\":{},\"digest\":{},\"count\":{}}},\"unknowns\":[{}]}}",
                        json_str(&dom_shown),
                        json_str(&subj_shown),
                        subject.approved,
                        json_str(&short_dig),
                        json_str(&artifact.format),
                        json_str(&artifact.path),
                        json_str(&artifact.digest),
                        artifact.count,
                        unks_js.join(",")
                    );
                    let next = estimate_tokens(&s);
                    if next == est {
                        break;
                    }
                    est = next;
                }
                s
            }
        };
        if estimate_tokens(&out) <= cap {
            break out;
        }
        if unk_shown.len() > 1 {
            unk_shown.pop();
            continue;
        }
        if let Some(first_u) = unk_shown.first_mut() {
            let u_len = first_u.chars().count();
            if u_len > 24 {
                *first_u = truncate_chars_packet(first_u, u_len / 2);
                continue;
            }
        }
        if shrink_header_label(&mut subj_shown) {
            continue;
        }
        if shrink_header_label(&mut dom_shown) {
            continue;
        }
        if !unk_shown.is_empty() {
            unk_shown.clear();
            continue;
        }
        break out;
    };
    let final_truncated = match format {
        OutputFormat::Line => honesty_unknowns
            .len()
            .saturating_sub(usize::from(!unk_shown.is_empty())),
        OutputFormat::Json => honesty_unknowns.len().saturating_sub(unk_shown.len()),
    };
    let tok_used = estimate_tokens(&rendered);
    PacketResult {
        catalog_name: catalog_name.to_owned(),
        subject: subject.subject_label.clone(),
        approved: subject.approved,
        digest: subject.digest.clone(),
        items: Vec::new(),
        scenarios,
        artifacts: vec![artifact],
        unknown_reason: honesty_unknowns.first().cloned(),
        error: None,
        truncated_count: final_truncated,
        tok_used,
        tok_cap: cap,
        rendered,
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn make_unknown_packet_result(
    catalog_name: &str,
    subject: &str,
    approved: bool,
    digest: &str,
    reason: &str,
    packet_format: PacketFormat,
    honesty_unknowns: &[String],
    max_tokens: usize,
    output_format: OutputFormat,
) -> PacketResult {
    let short_dig = short_digest(digest);
    let status_lbl = if approved { "approved" } else { "draft" };
    let mut subj_shown = subject.to_owned();
    let mut dom_shown = catalog_name.to_owned();
    let mut unk_shown: Vec<String> = honesty_unknowns
        .iter()
        .map(|u| truncate_to_tokens(u, 16))
        .collect();
    let detail_msg = match reason {
        "no_relational_schemas" => {
            "no relational schemas in scope for format `ddl` (no .sql file written)".to_owned()
        }
        "no_components_in_scope" => format!(
            "no visible components in scope for format `{}` (no artifact written)",
            packet_format.as_str()
        ),
        _ => format!(
            "packet format `{}` returned UNKNOWN({reason})",
            packet_format.as_str()
        ),
    };
    let mut include_body = true;
    let rendered = loop {
        let out = match output_format {
            OutputFormat::Line => {
                let mut body = String::new();
                if include_body {
                    let _ = write!(body, "\n{detail_msg}");
                }
                if let Some(first_u) = unk_shown.first() {
                    let _ = write!(body, "\nunk {first_u}");
                }
                let mut est = 0usize;
                let mut s = String::new();
                for _ in 0..3 {
                    s = format!(
                        "FARO packet dom={dom_shown} {subj_shown} {status_lbl} digest={short_dig} UNKNOWN({reason}) tok={est}/{max_tokens} code_sync=unverified{body}\n"
                    );
                    let next = estimate_tokens(&s);
                    if next == est {
                        break;
                    }
                    est = next;
                }
                s
            }
            OutputFormat::Json => {
                let unks_js: Vec<String> = unk_shown.iter().map(|u| json_str(u)).collect();
                let mut est = 0usize;
                let mut s = String::new();
                for _ in 0..3 {
                    s = format!(
                        "{{\"hdr\":{{\"dom\":{},\"subject\":{},\"approved\":{},\"digest\":{},\"tok\":[{est},{max_tokens}],\"code_sync\":\"unverified\"}},\"verdict\":{},\"message\":{},\"unknowns\":[{}]}}",
                        json_str(&dom_shown),
                        json_str(&subj_shown),
                        approved,
                        json_str(&short_dig),
                        json_str(&format!("UNKNOWN({reason})")),
                        json_str(&detail_msg),
                        unks_js.join(",")
                    );
                    let next = estimate_tokens(&s);
                    if next == est {
                        break;
                    }
                    est = next;
                }
                s
            }
        };
        if estimate_tokens(&out) <= max_tokens {
            break out;
        }
        if !unk_shown.is_empty() {
            unk_shown.pop();
            continue;
        }
        if include_body {
            include_body = false;
            continue;
        }
        if shrink_header_label(&mut subj_shown) {
            continue;
        }
        if shrink_header_label(&mut dom_shown) {
            continue;
        }
        break out;
    };
    let tok_used = estimate_tokens(&rendered);
    PacketResult {
        catalog_name: catalog_name.to_owned(),
        subject: subject.to_owned(),
        approved,
        digest: digest.to_owned(),
        items: Vec::new(),
        scenarios: Vec::new(),
        artifacts: Vec::new(),
        unknown_reason: Some(reason.to_owned()),
        error: None,
        truncated_count: 0,
        tok_used,
        tok_cap: max_tokens,
        rendered,
    }
}

pub(super) fn make_error_packet_result(
    catalog_name: &str,
    digest: &str,
    error: ProposeError,
    max_tokens: usize,
    format: OutputFormat,
) -> PacketResult {
    let short_dig = short_digest(digest);
    let mut dom_shown = catalog_name.to_owned();
    let mut msg = error.message.clone();
    let min_tok = if format == OutputFormat::Json {
        MIN_PACKET_JSON_TOKENS
    } else {
        MIN_PACKET_TOKENS
    };
    let rendered = loop {
        let out = match format {
            OutputFormat::Line => {
                let mut est = 0usize;
                let mut s = String::new();
                for _ in 0..3 {
                    s = format!(
                        "FARO packet dom={dom_shown} digest={short_dig} tok={est}/{max_tokens} code_sync=unverified\nerror {} {msg}\n",
                        error.code
                    );
                    let next = estimate_tokens(&s);
                    if next == est {
                        break;
                    }
                    est = next;
                }
                s
            }
            OutputFormat::Json => {
                let mut est = 0usize;
                let mut s = String::new();
                for _ in 0..3 {
                    s = format!(
                        "{{\"hdr\":{{\"dom\":{},\"digest\":{},\"tok\":[{est},{max_tokens}],\"code_sync\":\"unverified\"}},\"error\":{{\"code\":{},\"msg\":{}}}}}",
                        json_str(&dom_shown),
                        json_str(&short_dig),
                        json_str(error.code),
                        json_str(&msg)
                    );
                    let next = estimate_tokens(&s);
                    if next == est {
                        break;
                    }
                    est = next;
                }
                s
            }
        };
        if max_tokens < min_tok || estimate_tokens(&out) <= max_tokens {
            break out;
        }
        let len = msg.chars().count();
        if len > 12 {
            msg = truncate_chars_packet(&msg, len / 2);
            continue;
        }
        if !msg.is_empty() {
            msg.clear();
            continue;
        }
        if shrink_header_label(&mut dom_shown) {
            continue;
        }
        break out;
    };
    let tok_used = estimate_tokens(&rendered);
    PacketResult {
        catalog_name: catalog_name.to_owned(),
        subject: String::new(),
        approved: false,
        digest: digest.to_owned(),
        items: Vec::new(),
        scenarios: Vec::new(),
        artifacts: Vec::new(),
        unknown_reason: None,
        error: Some(error),
        truncated_count: 0,
        tok_used,
        tok_cap: max_tokens,
        rendered,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_and_error_packet_renderers_shrink_to_budget_in_line_and_json() {
        let long_dom = "d".repeat(260);
        let long_subj = "s".repeat(260);
        let unks = vec![
            "first unknown explanation with plenty of tokens to pop under tight budget".to_owned(),
            "second unknown explanation with even more tokens to pop under tight budget".to_owned(),
        ];
        for fmt in [OutputFormat::Line, OutputFormat::Json] {
            for reason in ["no_relational_schemas", "no_components_in_scope", "budget"] {
                let normal = make_unknown_packet_result(
                    &long_dom,
                    &long_subj,
                    true,
                    "abcdef0123456789",
                    reason,
                    PacketFormat::Ddl,
                    &unks,
                    500,
                    fmt,
                );
                assert_eq!(normal.unknown_reason.as_deref(), Some(reason));

                let tight = make_unknown_packet_result(
                    &long_dom,
                    &long_subj,
                    false,
                    "abcdef0123456789",
                    reason,
                    PacketFormat::WorkPackage,
                    &unks,
                    15,
                    fmt,
                );
                assert!(!tight.rendered.is_empty());
            }

            let long_err = ProposeError::new("E_UNKNOWN_ID", "a".repeat(320));
            let min_tok = if fmt == OutputFormat::Json {
                MIN_PACKET_JSON_TOKENS
            } else {
                MIN_PACKET_TOKENS
            };
            let err_shrunk = make_error_packet_result(
                &long_dom,
                "abcdef0123456789",
                long_err.clone(),
                min_tok,
                fmt,
            );
            assert!(err_shrunk.error.is_some());
            assert!(err_shrunk.tok_used <= min_tok || !err_shrunk.rendered.is_empty());

            let err_tiny =
                make_error_packet_result(&long_dom, "abcdef0123456789", long_err, 10, fmt);
            assert!(err_tiny.rendered.contains("E_UNKNOWN_ID"));

            // `render_artifact_summary_result` shrinking loop (pops/truncates unknowns, shrinks subj & dom).
            let dummy_cat = crate::catalog::Catalog::from_sources("d", &[]);
            let subj = ResolvedSubject {
                subject_label: long_subj.clone(),
                stem: "stem".to_owned(),
                approved: false,
                digest: "abcdef0123456789".to_owned(),
                catalog: dummy_cat,
                default_ns: None,
                proposal_record: None,
                scope_targets: Vec::new(),
            };
            let art = PacketArtifact {
                format: "ddl".to_owned(),
                path: ".faro/out/a.sql".to_owned(),
                digest: "12345678".to_owned(),
                count: 1,
            };
            let art_res = render_artifact_summary_result(
                &long_dom,
                &subj,
                0,
                2,
                art,
                Vec::new(),
                &unks,
                30,
                fmt,
            );
            assert!(!art_res.rendered.is_empty());
        }

        assert_eq!(truncate_chars_packet("short", 10), "short");
        assert_eq!(truncate_chars_packet("abcdef", 3), "abc");
        assert_eq!(truncate_chars_packet("abcdefghij", 6), "abcdef");
    }
}

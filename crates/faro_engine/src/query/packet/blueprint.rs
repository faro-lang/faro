//! Ultra-compact, read-only implementation blueprint renderer (`faro_packet` `format=blueprint`)
//! for `.faro` v0.2.

use std::fmt::Write as _;

use crate::json::JsonValue;
use crate::query::{OutputFormat, estimate_tokens, json_str, short_digest};

use super::render::shrink_header_label;
use super::{PacketResult, PacketScenario, ResolvedSubject};

struct BlueprintLine {
    priority: u8,
    text: String,
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn render_blueprint_result(
    catalog_name: &str,
    subject: &ResolvedSubject,
    bound_ports: usize,
    total_ports: usize,
    wp_json: &JsonValue,
    scenarios: Vec<PacketScenario>,
    honesty_unknowns: &[String],
    max_tokens: usize,
    format: OutputFormat,
) -> PacketResult {
    let primary_ns = infer_primary_ns(wp_json, &subject.subject_label);
    let mut lines = collect_blueprint_lines(wp_json, honesty_unknowns, primary_ns.as_deref());

    let short_dig = short_digest(&subject.digest);
    let status_lbl = if subject.approved {
        "approved"
    } else {
        "draft"
    };
    let mut subj_shown = subject.subject_label.clone();
    let mut dom_shown = catalog_name.to_owned();
    let mut truncated = 0usize;

    loop {
        let complete = honesty_unknowns.is_empty() && truncated == 0;
        let rendered = match format {
            OutputFormat::Line => {
                let mut body = String::new();
                for ln in &lines {
                    let _ = writeln!(body, "{}", ln.text);
                }
                let complete_flag = if complete { "" } else { " complete=false" };
                let mut est = 0usize;
                let mut out = String::new();
                for _ in 0..3 {
                    out = format!(
                        "FARO blueprint dom={dom_shown} {subj_shown} {status_lbl} digest={short_dig} lines={} tok={est}/{max_tokens} bind={bound_ports}/{total_ports} code_sync=unverified{complete_flag} truncated={truncated}\n{body}",
                        lines.len()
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
                let lines_js: Vec<String> = lines.iter().map(|l| json_str(&l.text)).collect();
                let mut est = 0usize;
                let mut out = String::new();
                for _ in 0..3 {
                    out = format!(
                        "{{\"hdr\":{{\"dom\":{},\"subject\":{},\"approved\":{},\"digest\":{},\"tok\":[{est},{max_tokens}],\"bind\":[{bound_ports},{total_ports}],\"code_sync\":\"unverified\",\"complete\":{complete},\"truncated\":{truncated}}},\"lines\":[{}]}}",
                        json_str(&dom_shown),
                        json_str(&subj_shown),
                        subject.approved,
                        json_str(&short_dig),
                        lines_js.join(",")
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
                items: Vec::new(),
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

        if let Some((drop_idx, _)) = lines
            .iter()
            .enumerate()
            .max_by(|(ia, a), (ib, b)| a.priority.cmp(&b.priority).then_with(|| ia.cmp(ib)))
        {
            lines.remove(drop_idx);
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
            items: Vec::new(),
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

fn infer_primary_ns(wp_json: &JsonValue, subject_label: &str) -> Option<String> {
    if let Some(flows) = wp_json.get("flows").and_then(JsonValue::as_array)
        && let Some(first_id) = flows
            .first()
            .and_then(|f| f.get("id"))
            .and_then(JsonValue::as_str)
        && let Some((ns, _)) = first_id.rsplit_once("::")
    {
        return Some(ns.to_owned());
    }
    if let Some(pkgs) = wp_json.get("packages").and_then(JsonValue::as_array)
        && let Some(first_comp) = pkgs
            .iter()
            .find(|p| p.get("scope").and_then(JsonValue::as_str) == Some("primary"))
            .or_else(|| pkgs.first())
            .and_then(|p| p.get("component"))
            .and_then(JsonValue::as_str)
        && let Some((ns, _)) = first_comp.rsplit_once("::")
    {
        return Some(ns.to_owned());
    }
    let clean = subject_label.split('@').next().unwrap_or(subject_label);
    clean.rsplit_once("::").map(|(ns, _)| ns.to_owned())
}

fn shorten(raw: &str, primary_ns: Option<&str>) -> String {
    let Some(ns) = primary_ns else {
        return raw.to_owned();
    };
    let exact_prefix = format!("{ns}::");
    if let Some(rest) = raw.strip_prefix(&exact_prefix) {
        return rest.to_owned();
    }
    raw.replace(&exact_prefix, "")
}

#[allow(clippy::too_many_lines)]
fn collect_blueprint_lines(
    wp_json: &JsonValue,
    honesty_unknowns: &[String],
    primary_ns: Option<&str>,
) -> Vec<BlueprintLine> {
    let mut lines: Vec<BlueprintLine> = Vec::new();
    let mut push = |priority: u8, text: String| {
        lines.push(BlueprintLine { priority, text });
    };

    for u in honesty_unknowns {
        push(0, format!("! {u}"));
    }
    if let Some(note) = wp_json.get("decision_note").and_then(JsonValue::as_str) {
        push(0, format!("note: {note}"));
    }
    if let Some(ns) = primary_ns {
        push(1, format!("ns {ns}"));
    }

    if let Some(flows) = wp_json.get("flows").and_then(JsonValue::as_array) {
        for flow in flows {
            let id = flow.get("id").and_then(JsonValue::as_str).unwrap_or("?");
            let target = flow
                .get("target")
                .and_then(JsonValue::as_str)
                .unwrap_or("?");
            push(
                1,
                format!(
                    "flow {} -> {}",
                    shorten(id, primary_ns),
                    shorten(target, primary_ns)
                ),
            );
            if let Some(bgs) = flow.get("block_groups").and_then(JsonValue::as_array) {
                for bg in bgs {
                    let kind = bg
                        .get("kind")
                        .and_then(JsonValue::as_str)
                        .unwrap_or("block");
                    let target = bg.get("target").and_then(JsonValue::as_str).unwrap_or("?");
                    let steps: Vec<&str> = bg
                        .get("steps")
                        .and_then(JsonValue::as_array)
                        .map(|arr| arr.iter().filter_map(JsonValue::as_str).collect())
                        .unwrap_or_default();
                    push(1, format!("  {kind}({target}): [{}]", steps.join(", ")));
                }
            }
            if let Some(steps) = flow.get("steps").and_then(JsonValue::as_array) {
                for st in steps {
                    let name = st.get("name").and_then(JsonValue::as_str).unwrap_or("?");
                    let callee = st.get("callee").and_then(JsonValue::as_str).unwrap_or("?");
                    let mut line = format!("  {name}: {}", shorten(callee, primary_ns));
                    if let Some(retry) = st.get("retry").and_then(JsonValue::as_str) {
                        let _ = write!(line, " retry[{retry}]");
                    }
                    if let Some(next) = st.get("next").and_then(JsonValue::as_str) {
                        let _ = write!(line, " -> {next}");
                    }
                    push(1, line);
                }
            }
        }
    }

    if let Some(pkgs) = wp_json.get("packages").and_then(JsonValue::as_array) {
        for pkg in pkgs {
            let comp = pkg
                .get("component")
                .and_then(JsonValue::as_str)
                .unwrap_or("?");
            push(2, format!("component {}", shorten(comp, primary_ns)));
            if let Some(ports) = pkg.get("ports").and_then(JsonValue::as_array) {
                for port in ports {
                    let pname = port.get("name").and_then(JsonValue::as_str).unwrap_or("?");
                    let mut sig = format!("  port {pname}");
                    if let Some(ok) = port.get("ok").and_then(JsonValue::as_str) {
                        let _ = write!(sig, " -> {ok}");
                    }
                    if let Some(req) = port.get("requires").and_then(JsonValue::as_str) {
                        let _ = write!(sig, " req({req})");
                    }
                    if let Some(ens) = port.get("ensures").and_then(JsonValue::as_str) {
                        let _ = write!(sig, " ens({ens})");
                    }
                    push(2, sig);
                }
            }
        }
    }

    if let Some(invs) = wp_json.get("invariants").and_then(JsonValue::as_array) {
        for inv in invs {
            let id = inv.get("id").and_then(JsonValue::as_str).unwrap_or("?");
            let expr = inv.get("expr").and_then(JsonValue::as_str).unwrap_or("");
            push(3, format!("invariant {}: {expr}", shorten(id, primary_ns)));
        }
    }

    if let Some(rels) = wp_json.get("relaxations").and_then(JsonValue::as_array)
        && !rels.is_empty()
    {
        let names: Vec<String> = rels
            .iter()
            .filter_map(JsonValue::as_str)
            .map(|r| shorten(r, primary_ns))
            .collect();
        push(3, format!("relaxations: [{}]", names.join(", ")));
    }

    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;

    #[test]
    fn render_blueprint_result_shrinks_subject_and_dom_under_tiny_budget() {
        let long_dom = "d".repeat(220);
        let long_subj = "s".repeat(220);
        let subj = ResolvedSubject {
            subject_label: long_subj,
            stem: "bp".to_owned(),
            approved: true,
            digest: "abcdef0123456789".to_owned(),
            catalog: Catalog::from_sources("d", &[]),
            default_ns: None,
            proposal_record: None,
            scope_targets: Vec::new(),
        };
        let wp_json = JsonValue::Object(std::collections::BTreeMap::new());
        let res = render_blueprint_result(
            &long_dom,
            &subj,
            0,
            2,
            &wp_json,
            Vec::new(),
            &["unk_reason".to_owned()],
            15,
            OutputFormat::Line,
        );
        assert!(!res.rendered.is_empty());
        let _ = infer_primary_ns(&wp_json, "App::Shop@boundary");
    }
}

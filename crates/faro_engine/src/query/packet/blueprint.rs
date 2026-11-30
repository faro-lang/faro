//! Ultra-compact, read-only implementation blueprint renderer (`faro_packet` `format=blueprint`).
//!
//! Projects the already visibility-checked and `@boundary`-redacted `work_package` JSON into a
//! token-dense, prefix-stripped DSL/line format containing every flow step, `retry(max_attempts)`,
//! `on_fail`/`on_env` compensation route, `hold_locks` span, lock/obligation/invariant spec, and
//! non-trivial port contract — without duplicating verbose JSON or full scenario traces.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::json::JsonValue;
use crate::query::{OutputFormat, estimate_tokens, json_str, short_digest};

use super::render::shrink_header_label;
use super::{PacketResult, PacketScenario, ResolvedSubject};

/// A single prioritized blueprint line (smaller priority number = kept longer under tight budgets).
struct BlueprintLine {
    priority: u8,
    text: String,
}

/// Builds and token-budgets a read-only `PacketFormat::Blueprint` result from a `BuiltWorkPackages` JSON.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn render_blueprint_result(
    catalog_name: &str,
    subject: &ResolvedSubject,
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
                        "FARO blueprint dom={dom_shown} {subj_shown} {status_lbl} digest={short_dig} lines={} tok={est}/{max_tokens} bind=0/{total_ports} code_sync=unverified{complete_flag} truncated={truncated}\n{body}",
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
                        "{{\"hdr\":{{\"dom\":{},\"subject\":{},\"approved\":{},\"digest\":{},\"tok\":[{est},{max_tokens}],\"bind\":[0,{total_ports}],\"code_sync\":\"unverified\",\"complete\":{complete},\"truncated\":{truncated}}},\"lines\":[{}]}}",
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

        // Drop lowest-priority (largest priority number, then latest) line first.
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
    // Also strip leading `App::` parent prefix inside embedded call strings where primary_ns starts with `App::`.
    let replaced = raw.replace(&exact_prefix, "");
    if let Some((parent, _)) = ns.rsplit_once("::") {
        let parent_prefix = format!("{parent}::");
        if replaced.starts_with(&parent_prefix) {
            return replaced[parent_prefix.len()..].to_owned();
        }
    }
    replaced
}

#[allow(clippy::too_many_lines)]
fn collect_blueprint_lines(
    wp_json: &JsonValue,
    honesty_unknowns: &[String],
    primary_ns: Option<&str>,
) -> Vec<BlueprintLine> {
    let mut lines: Vec<BlueprintLine> = Vec::new();
    let push = |lines: &mut Vec<BlueprintLine>, priority: u8, text: String| {
        lines.push(BlueprintLine { priority, text });
    };

    // Priority 0: Honesty unknowns / violations / draft warnings
    for u in honesty_unknowns {
        push(&mut lines, 0, format!("! {u}"));
    }
    if let Some(note) = wp_json.get("decision_note").and_then(JsonValue::as_str) {
        push(&mut lines, 0, format!("note: {note}"));
    }
    if let Some(ns) = primary_ns {
        push(&mut lines, 1, format!("ns {ns}"));
    }

    // Priority 1: Complete flow blueprints (steps, retry, on_fail/on_env, hold_locks, compensate)
    if let Some(flows) = wp_json.get("flows").and_then(JsonValue::as_array) {
        for flow in flows {
            let id = flow.get("id").and_then(JsonValue::as_str).unwrap_or("?");
            let target = flow
                .get("target")
                .and_then(JsonValue::as_str)
                .unwrap_or("?");
            let mut conc_parts = Vec::new();
            if let Some(c) = flow.get("concurrency") {
                if let Some(m) = c.get("max_actors").and_then(JsonValue::as_usize) {
                    conc_parts.push(format!("k={m}"));
                }
                if let Some(pk) = c.get("partition_key").and_then(JsonValue::as_str) {
                    conc_parts.push(format!("part={pk}"));
                }
                if let Some(cm) = c.get("crash_model").and_then(JsonValue::as_str) {
                    conc_parts.push(format!("crash={cm}"));
                }
                if let Some(lv) = c.get("liveness").and_then(JsonValue::as_str) {
                    conc_parts.push(format!("live={lv}"));
                }
            }
            let conc_sfx = if conc_parts.is_empty() {
                String::new()
            } else {
                format!(" ({})", conc_parts.join(","))
            };
            push(
                &mut lines,
                1,
                format!(
                    "flow {} -> {}{conc_sfx}",
                    shorten(id, primary_ns),
                    shorten(target, primary_ns)
                ),
            );

            if let Some(hlocks) = flow.get("hold_locks").and_then(JsonValue::as_array)
                && !hlocks.is_empty()
            {
                let spans: Vec<String> = hlocks
                    .iter()
                    .map(|hl| {
                        let lk = hl.get("lock").and_then(JsonValue::as_str).unwrap_or("?");
                        let fr = hl.get("from").and_then(JsonValue::as_str).unwrap_or("?");
                        let to = hl.get("to").and_then(JsonValue::as_str).unwrap_or("?");
                        format!("{}[{fr}..{to}]", shorten(lk, primary_ns))
                    })
                    .collect();
                push(&mut lines, 1, format!("  hold_locks: {}", spans.join(", ")));
            }

            if let Some(steps) = flow.get("steps").and_then(JsonValue::as_array) {
                for st in steps {
                    push(
                        &mut lines,
                        1,
                        format!("  {}", format_step_line(st, primary_ns)),
                    );
                }
            }
            if let Some(comp) = flow.get("compensate").and_then(JsonValue::as_array)
                && !comp.is_empty()
            {
                push(&mut lines, 1, "  compensate:".to_owned());
                for st in comp {
                    push(
                        &mut lines,
                        1,
                        format!("    {}", format_step_line(st, primary_ns)),
                    );
                }
            }
        }
    }

    // Priority 2: Locks & Obligations
    if let Some(locks) = wp_json.get("locks").and_then(JsonValue::as_array)
        && !locks.is_empty()
    {
        let parts: Vec<String> = locks
            .iter()
            .map(|l| {
                let id = shorten(
                    l.get("id").and_then(JsonValue::as_str).unwrap_or("?"),
                    primary_ns,
                );
                let part = l
                    .get("partition")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("?");
                let rank = l.get("rank").map_or_else(|| "?".to_owned(), json_scalar);
                let reen = l
                    .get("reentrant")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(false);
                format!("{id}(part={part},rank={rank},reentrant={reen})")
            })
            .collect();
        push(&mut lines, 2, format!("locks: {}", parts.join("; ")));
    }

    if let Some(obls) = wp_json.get("obligations").and_then(JsonValue::as_array)
        && !obls.is_empty()
    {
        let parts: Vec<String> = obls
            .iter()
            .map(|o| {
                let id = shorten(
                    o.get("id").and_then(JsonValue::as_str).unwrap_or("?"),
                    primary_ns,
                );
                let scope = o.get("scope").and_then(JsonValue::as_str).unwrap_or("?");
                let mut attrs = vec![scope.to_owned()];
                if let Some(cv) = o.get("cleanup_via").and_then(JsonValue::as_str) {
                    attrs.push(format!("cleanup={}", shorten(cv, primary_ns)));
                }
                if o.get("terminal_allowed_on_err")
                    .and_then(JsonValue::as_bool)
                    == Some(true)
                {
                    attrs.push("term_err=true".to_owned());
                }
                format!("{id}({})", attrs.join(","))
            })
            .collect();
        push(&mut lines, 2, format!("obligations: {}", parts.join("; ")));
    }

    // Priority 3: Invariants
    if let Some(invs) = wp_json.get("invariants").and_then(JsonValue::as_array) {
        for inv in invs {
            let id = shorten(
                inv.get("id").and_then(JsonValue::as_str).unwrap_or("?"),
                primary_ns,
            );
            let scope = inv.get("scope").and_then(JsonValue::as_str).unwrap_or("?");
            let expr = shorten(
                inv.get("expr").and_then(JsonValue::as_str).unwrap_or("?"),
                primary_ns,
            );
            push(&mut lines, 3, format!("inv {id} [{scope}]: {expr}"));
        }
    }

    // Priority 4: Non-trivial port contracts (atomic, external, locks, idem, guards, requires, obligations)
    if let Some(pkgs) = wp_json.get("packages").and_then(JsonValue::as_array) {
        for pkg in pkgs {
            if let Some(ports) = pkg.get("ports").and_then(JsonValue::as_array) {
                for port in ports {
                    if let Some(line) = format_port_line(port, primary_ns) {
                        push(&mut lines, 4, line);
                    }
                }
            }
        }
    }

    // Priority 5: Wired assumptions & removed constructs
    if let Some(asms) = wp_json.get("assumptions").and_then(JsonValue::as_array)
        && !asms.is_empty()
    {
        let names: Vec<String> = asms
            .iter()
            .filter_map(JsonValue::as_str)
            .map(|a| shorten(a, primary_ns))
            .collect();
        push(&mut lines, 5, format!("assumes: {}", names.join(", ")));
    }
    if let Some(removed) = wp_json
        .get("removed_constructs")
        .and_then(JsonValue::as_array)
        && !removed.is_empty()
    {
        let names: Vec<&str> = removed.iter().filter_map(JsonValue::as_str).collect();
        push(&mut lines, 5, format!("removed: {}", names.join(", ")));
    }

    lines
}

#[allow(clippy::too_many_lines)]
fn format_step_line(st: &JsonValue, primary_ns: Option<&str>) -> String {
    let name = st.get("name").and_then(JsonValue::as_str).unwrap_or("?");
    let call = shorten(
        st.get("call").and_then(JsonValue::as_str).unwrap_or("?"),
        primary_ns,
    );
    let mut s = String::new();
    if let Some(bind) = st.get("bind").and_then(JsonValue::as_str) {
        let _ = write!(s, "{name}: {bind}={call}");
    } else {
        let _ = write!(s, "{name}: {call}");
    }
    if let Some(retry) = st.get("retry") {
        let envs: Vec<&str> = retry
            .get("env")
            .and_then(JsonValue::as_array)
            .map(|a| a.iter().filter_map(JsonValue::as_str).collect())
            .unwrap_or_default();
        let max_a = retry
            .get("max_attempts")
            .map_or_else(|| "?".to_owned(), json_scalar);
        let _ = write!(s, " retry([{}],max_attempts={max_a})", envs.join(","));
    }
    if let Some(next) = st.get("next").and_then(JsonValue::as_str) {
        let _ = write!(s, " -> {}", shorten(next, primary_ns));
    }
    if let Some(pf) = st.get("propagate_fail").and_then(JsonValue::as_array)
        && !pf.is_empty()
    {
        let tags: Vec<&str> = pf.iter().filter_map(JsonValue::as_str).collect();
        let _ = write!(s, " ?fail[{}]", tags.join(","));
    }
    if let Some(pe) = st.get("propagate_env").and_then(JsonValue::as_array)
        && !pe.is_empty()
    {
        let tags: Vec<&str> = pe.iter().filter_map(JsonValue::as_str).collect();
        let _ = write!(s, " ?env[{}]", tags.join(","));
    }
    if let Some(of) = st.get("on_fail").and_then(JsonValue::as_object)
        && !of.is_empty()
    {
        let arms: Vec<String> = of
            .iter()
            .map(|(k, v)| format!("{k}=>{}", shorten(v.as_str().unwrap_or("?"), primary_ns)))
            .collect();
        let _ = write!(s, " on_fail{{{}}}", arms.join(","));
    }
    if let Some(oe) = st.get("on_env").and_then(JsonValue::as_object)
        && !oe.is_empty()
    {
        let arms: Vec<String> = oe
            .iter()
            .map(|(k, v)| format!("{k}=>{}", shorten(v.as_str().unwrap_or("?"), primary_ns)))
            .collect();
        let _ = write!(s, " on_env{{{}}}", arms.join(","));
    }
    s
}

#[allow(clippy::too_many_lines)]
fn format_port_line(port: &JsonValue, primary_ns: Option<&str>) -> Option<String> {
    let id = shorten(
        port.get("id").and_then(JsonValue::as_str).unwrap_or("?"),
        primary_ns,
    );
    let mut tags: Vec<String> = Vec::new();

    if let Some(at) = port.get("atomic").and_then(JsonValue::as_str) {
        tags.push(shorten(at, primary_ns));
    }
    if let Some(effs) = port.get("effects").and_then(JsonValue::as_array) {
        let mut seen = BTreeSet::new();
        for e in effs.iter().filter_map(JsonValue::as_str) {
            if (e.starts_with("external") || e.starts_with("acquires") || e.starts_with("releases"))
                && seen.insert(e)
            {
                tags.push(shorten(e, primary_ns));
            }
        }
    }
    if let Some(ik) = port.get("idempotent_keys").and_then(JsonValue::as_array)
        && !ik.is_empty()
    {
        let ks: Vec<&str> = ik.iter().filter_map(JsonValue::as_str).collect();
        tags.push(format!("idem({})", ks.join(",")));
    }

    let mut clauses: Vec<String> = Vec::new();
    if let Some(gs) = port.get("int_guards").and_then(JsonValue::as_array)
        && !gs.is_empty()
    {
        let parts: Vec<String> = gs
            .iter()
            .map(|g| {
                let p = g.get("param").and_then(JsonValue::as_str).unwrap_or("?");
                let lo = g.get("lo").map_or_else(String::new, json_scalar);
                let hi = g.get("hi").map_or_else(String::new, json_scalar);
                let opt = if g.get("optional").and_then(JsonValue::as_bool) == Some(true) {
                    "?"
                } else {
                    ""
                };
                format!("{p}{opt}:{lo}..{hi}")
            })
            .collect();
        clauses.push(format!("guards({})", parts.join(",")));
    }
    if let Some(reqs) = port.get("requires").and_then(JsonValue::as_array)
        && !reqs.is_empty()
    {
        let rs: Vec<String> = reqs
            .iter()
            .filter_map(JsonValue::as_str)
            .map(|r| shorten(r, primary_ns))
            .collect();
        clauses.push(format!("req({})", rs.join("; ")));
    }
    if let Some(okw) = port.get("ok_when").and_then(JsonValue::as_array)
        && !okw.is_empty()
    {
        let rs: Vec<String> = okw
            .iter()
            .filter_map(JsonValue::as_str)
            .map(|r| shorten(r, primary_ns))
            .collect();
        clauses.push(format!("ok_when({})", rs.join("; ")));
    }
    if let Some(ens) = port.get("ensures_ok").and_then(JsonValue::as_array)
        && !ens.is_empty()
    {
        let rs: Vec<String> = ens
            .iter()
            .filter_map(JsonValue::as_str)
            .map(|r| shorten(r, primary_ns))
            .collect();
        clauses.push(format!("ens({})", rs.join("; ")));
    }
    if let Some(obls) = port.get("obligations").and_then(JsonValue::as_object) {
        append_obl_list(&mut clauses, "+ok", obls.get("creates_on_ok"), primary_ns);
        append_obl_arms(
            &mut clauses,
            "+fail",
            obls.get("creates_on_fail"),
            primary_ns,
        );
        append_obl_arms(&mut clauses, "+env", obls.get("creates_on_env"), primary_ns);
        append_obl_list(
            &mut clauses,
            "-ok",
            obls.get("discharges_on_ok"),
            primary_ns,
        );
        append_obl_arms(
            &mut clauses,
            "-fail",
            obls.get("discharges_on_fail"),
            primary_ns,
        );
        append_obl_list(
            &mut clauses,
            "-?ok",
            obls.get("discharges_if_active_on_ok"),
            primary_ns,
        );
        if let Some(xforms) = obls.get("transforms_on_ok").and_then(JsonValue::as_array) {
            for xf in xforms {
                let froms: Vec<String> = xf
                    .get("from")
                    .and_then(JsonValue::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(JsonValue::as_str)
                            .map(|s| shorten(s, primary_ns))
                            .collect()
                    })
                    .unwrap_or_default();
                let to = shorten(
                    xf.get("to").and_then(JsonValue::as_str).unwrap_or("?"),
                    primary_ns,
                );
                clauses.push(format!("xform([{}]->{to})", froms.join(",")));
            }
        }
    }

    if tags.is_empty() && clauses.is_empty() {
        return None;
    }
    let mut out = format!("port {id}");
    if !tags.is_empty() {
        let _ = write!(out, " [{}]", tags.join(","));
    }
    if !clauses.is_empty() {
        let _ = write!(out, " {}", clauses.join(" "));
    }
    Some(out)
}

fn append_obl_list(
    clauses: &mut Vec<String>,
    prefix: &str,
    val: Option<&JsonValue>,
    primary_ns: Option<&str>,
) {
    if let Some(arr) = val.and_then(JsonValue::as_array)
        && !arr.is_empty()
    {
        let names: Vec<String> = arr
            .iter()
            .filter_map(JsonValue::as_str)
            .map(|s| shorten(s, primary_ns))
            .collect();
        clauses.push(format!("{prefix}[{}]", names.join(",")));
    }
}

fn append_obl_arms(
    clauses: &mut Vec<String>,
    prefix: &str,
    val: Option<&JsonValue>,
    primary_ns: Option<&str>,
) {
    if let Some(arr) = val.and_then(JsonValue::as_array)
        && !arr.is_empty()
    {
        let arms: Vec<String> = arr
            .iter()
            .map(|arm| {
                let tag = arm.get("tag").and_then(JsonValue::as_str).unwrap_or("?");
                let names: Vec<String> = arm
                    .get("obligations")
                    .and_then(JsonValue::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(JsonValue::as_str)
                            .map(|s| shorten(s, primary_ns))
                            .collect()
                    })
                    .unwrap_or_default();
                format!("{tag}=>[{}]", names.join(","))
            })
            .collect();
        clauses.push(format!("{prefix}{{{}}}", arms.join(",")));
    }
}

fn json_scalar(v: &JsonValue) -> String {
    match v {
        JsonValue::Null => String::new(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => {
            #[allow(clippy::cast_possible_truncation)]
            if n.fract() == 0.0 && (-9_007_199_254_740_992.0..=9_007_199_254_740_992.0).contains(n)
            {
                (*n as i64).to_string()
            } else {
                n.to_string()
            }
        }
        JsonValue::Str(s) => s.clone(),
        JsonValue::Array(_) | JsonValue::Object(_) => v.to_json_string(),
    }
}

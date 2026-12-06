//! Viewer-visibility CEX sanitization and relaxation-delta computation for `v0.2` `faro_what_if`
//! (pre-split from `eval.rs` to stay `<= 800` LOC).

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::syntax::ast::{TopEntryKind, Visibility};
use faro_syntax::syntax::ast_flow::{CompensateSection, FlowStepItem};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::query::scoped::is_visible_to;
use crate::query::sensitivity::{WiredAssumptionSite, sanitize_message_for_viewer};

pub(super) struct ViewerCexFilter {
    visible_foreign_steps: BTreeSet<(String, String)>,
    hidden_foreign_steps: BTreeSet<(String, String)>,
    visible_source_ns: BTreeSet<String>,
    hidden_source_ns: BTreeSet<String>,
}

fn collect_step_names(items: &[FlowStepItem], ns: &str, out: &mut BTreeSet<(String, String)>) {
    for it in items {
        match it {
            FlowStepItem::Step(s) => {
                out.insert((ns.to_owned(), s.name.clone()));
            }
            FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                if let Some(lbl) = &b.label {
                    out.insert((ns.to_owned(), lbl.clone()));
                }
                collect_step_names(&b.items, ns, out);
            }
        }
    }
}

pub(super) fn collect_viewer_visible_cex_steps(expanded: &Catalog, v_ns: &str) -> ViewerCexFilter {
    let mut visible_foreign_steps = BTreeSet::new();
    let mut hidden_foreign_steps = BTreeSet::new();
    let mut visible_source_ns = BTreeSet::new();
    let mut hidden_source_ns = BTreeSet::new();

    for (ns, cf) in &expanded.files {
        if ns == v_ns {
            continue;
        }
        for entry in &cf.file.entries {
            let entry_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            match &entry.kind {
                TopEntryKind::Flow(fl) if is_visible_to(&entry_vis, ns, v_ns) => {
                    if let Some(steps) = &fl.steps {
                        collect_step_names(&steps.items, ns, &mut visible_foreign_steps);
                    }
                    if let Some(CompensateSection::Steps(b)) = &fl.compensate {
                        collect_step_names(&b.items, ns, &mut hidden_foreign_steps);
                    }
                }
                TopEntryKind::Flow(fl) => {
                    if let Some(steps) = &fl.steps {
                        collect_step_names(&steps.items, ns, &mut hidden_foreign_steps);
                    }
                    if let Some(CompensateSection::Steps(b)) = &fl.compensate {
                        collect_step_names(&b.items, ns, &mut hidden_foreign_steps);
                    }
                }
                TopEntryKind::Source(_) => {
                    if is_visible_to(&entry_vis, ns, v_ns) {
                        visible_source_ns.insert(ns.clone());
                    } else {
                        hidden_source_ns.insert(ns.clone());
                    }
                }
                _ => {}
            }
        }
    }

    ViewerCexFilter {
        visible_foreign_steps,
        hidden_foreign_steps,
        visible_source_ns,
        hidden_source_ns,
    }
}

pub(super) fn sanitize_cex_line_for_viewer(
    line: &str,
    step_ns: Option<&str>,
    exp_resolved: &ResolvedCatalog,
    filter: &ViewerCexFilter,
    v_ns: &str,
) -> String {
    let mut parts = line.splitn(3, ' ');
    let Some(actor_tok) = parts.next() else {
        return sanitize_message_for_viewer(line, exp_resolved, step_ns, Some(v_ns));
    };
    let Some(step_tok) = parts.next() else {
        return sanitize_message_for_viewer(line, exp_resolved, step_ns, Some(v_ns));
    };
    let Some(action_rest) = parts.next() else {
        return sanitize_message_for_viewer(line, exp_resolved, step_ns, Some(v_ns));
    };
    let safe_step = match step_ns {
        Some(sns) if sns == v_ns => step_tok,
        Some(sns) => {
            let key = (sns.to_owned(), step_tok.to_owned());
            let is_visible_step = matches!(step_tok, "crash" | "deadlock" | "timer")
                || (matches!(
                    step_tok,
                    "dispatch" | "redeliver_timeout" | "duplicate_deliver"
                ) && filter.visible_source_ns.contains(sns)
                    && !filter.hidden_source_ns.contains(sns))
                || (filter.visible_foreign_steps.contains(&key)
                    && !filter.hidden_foreign_steps.contains(&key));
            if is_visible_step {
                step_tok
            } else {
                "<inaccessible>"
            }
        }
        None => "<inaccessible>",
    };
    let mut safe_action =
        sanitize_message_for_viewer(action_rest, exp_resolved, step_ns, Some(v_ns));
    if safe_step == "<inaccessible>" {
        safe_action = redact_backtick_after(safe_action, "commit `");
        safe_action = redact_backtick_after(safe_action, "retry tx `");
    }
    for arrow in [
        "<inaccessible> -> logic_err ",
        "<inaccessible> -> env_err ",
        "commit `<inaccessible>` -> env_err ",
        "commit `transaction(<inaccessible>)` -> env_err ",
    ] {
        if let Some(tail) = safe_action.strip_prefix(arrow) {
            let suffix = tail.find(['[', ' ']).map_or("", |pos| &tail[pos..]);
            safe_action = format!("{arrow}<inaccessible>{suffix}");
            break;
        }
    }
    format!("{actor_tok} {safe_step} {safe_action}")
}

fn redact_backtick_after(input: String, marker: &str) -> String {
    let Some(pos) = input.find(marker) else {
        return input;
    };
    let after = pos + marker.len();
    let Some(end_rel) = input[after..].find('`') else {
        return input;
    };
    format!(
        "{}<inaccessible>{}",
        &input[..after],
        &input[after + end_rel..]
    )
}

pub(super) fn compute_variant_asm_delta(
    var_sites: &BTreeMap<String, Vec<WiredAssumptionSite>>,
    base_sites: &BTreeMap<String, Vec<WiredAssumptionSite>>,
    default_ns: Option<&str>,
) -> (usize, Vec<String>) {
    let asm_count = var_sites.values().filter(|s| !s.is_empty()).count();
    let base_pairs: BTreeSet<(&str, &str)> = base_sites
        .iter()
        .flat_map(|(asm, sites)| {
            sites
                .iter()
                .map(move |s| (asm.as_str(), s.site_id.as_str()))
        })
        .collect();
    let ns_prefix = default_ns.map(|ns| format!("{ns}::"));

    let mut new_bindings = BTreeSet::new();
    for (asm_fqn, sites) in var_sites {
        for site in sites {
            if !base_pairs.contains(&(asm_fqn.as_str(), site.site_id.as_str())) {
                let short_asm = ns_prefix
                    .as_deref()
                    .and_then(|p| asm_fqn.strip_prefix(p))
                    .unwrap_or(asm_fqn.as_str());
                let raw_target = site
                    .site_id
                    .split_once(':')
                    .map_or(site.site_id.as_str(), |(_, r)| r);
                let short_site = ns_prefix
                    .as_deref()
                    .and_then(|p| raw_target.strip_prefix(p))
                    .unwrap_or(raw_target);
                new_bindings.insert(format!("{short_asm}@{short_site}"));
            }
        }
    }
    (asm_count, new_bindings.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::e0_resolve::resolve_catalog;
    use crate::expand_catalog;

    const SAN_A: &str = "\
faro 0.2
namespace App::A
pub source pub_src
source priv_src
pub component a {
  pub port p()
  port secret_p()
}
pub flow pub_flow for a.p {
  steps {
    tx_b: lock(lk) {
      s_vis: a.p() return ok()
    } goto s_vis
  }
  compensate {
    c_hid: a.p() return ok()
  }
}
flow priv_flow for a.secret_p {
  steps {
    s_hid: a.secret_p() return ok()
  }
  compensate {
    c_priv: a.secret_p() return ok()
  }
}
lock lk
";
    const SAN_B: &str = "faro 0.2\nnamespace App::B\npub component b { pub port q() }\n";

    #[test]
    fn viewer_cex_filter_and_sanitize_cover_all_step_and_source_branches() {
        let cat = Catalog::from_sources("san_t", &[("app/a.faro", SAN_A), ("app/b.faro", SAN_B)]);
        let exp = expand_catalog(&cat);
        let res = resolve_catalog(&exp.catalog);
        let filter = collect_viewer_visible_cex_steps(&exp.catalog, "App::B");

        // Same-ns step, visible foreign step, hidden foreign step, synthetic events, None ns, short lines,
        // and `<inaccessible> -> logic_err/env_err` tag redaction!
        assert_eq!(
            sanitize_cex_line_for_viewer("a1 s_local ok", Some("App::B"), &res, &filter, "App::B"),
            "a1 s_local ok"
        );
        assert!(
            sanitize_cex_line_for_viewer("a1 s_vis ok", Some("App::A"), &res, &filter, "App::B")
                .contains("s_vis")
        );
        assert!(
            sanitize_cex_line_for_viewer("a1 s_hid ok", Some("App::A"), &res, &filter, "App::B")
                .contains("<inaccessible>")
        );
        assert!(
            sanitize_cex_line_for_viewer("a1 crash boom", Some("App::A"), &res, &filter, "App::B")
                .contains("crash")
        );
        assert!(
            sanitize_cex_line_for_viewer(
                "a1 dispatch evt",
                Some("App::A"),
                &res,
                &filter,
                "App::B"
            )
            .contains("<inaccessible>")
        );
        assert!(
            sanitize_cex_line_for_viewer("a1 s_vis ok", None, &res, &filter, "App::B")
                .contains("<inaccessible>")
        );
        assert!(
            sanitize_cex_line_for_viewer(
                "a1 s_hid App::A::a.secret_p -> logic_err 'SecretTag' [x]",
                Some("App::A"),
                &res,
                &filter,
                "App::B"
            )
            .contains("<inaccessible>")
        );
        assert!(
            !sanitize_cex_line_for_viewer("single", Some("App::A"), &res, &filter, "App::B")
                .is_empty()
        );
        assert!(
            !sanitize_cex_line_for_viewer("two words", Some("App::A"), &res, &filter, "App::B")
                .is_empty()
        );

        // `compute_variant_asm_delta` with new binding stripping default_ns prefix.
        let base_sites = BTreeMap::new();
        let var_sites = BTreeMap::from([(
            "App::B::r1".to_owned(),
            vec![WiredAssumptionSite {
                site_id: "flow:App::B::f".to_owned(),
                hook_kind: "flow",
                lift_checkable: true,
                runtime_e3_opt_out: false,
                single_lift_effective: true,
            }],
        )]);
        let (cnt, new_b) = compute_variant_asm_delta(&var_sites, &base_sites, Some("App::B"));
        assert_eq!(cnt, 1);
        assert_eq!(new_b, vec!["r1@f"]);
    }
}

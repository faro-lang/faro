//! Stateless raw-AST op-line patcher for `faro_what_if`.
//!
//! Operates on a cloned pre-expansion [`Catalog`] so workspace files and the resident base catalog
//! are never mutated, and rejects edits targeting pattern-synthesized nodes via `OriginSpan`
//! (`E_PATTERN_OWNED`).

mod add;
mod del;
mod helpers;
mod resolve;
mod set_port;
mod set_step;
mod set_top;

use std::collections::BTreeMap;

use crate::catalog::Catalog;
use crate::expand::OriginSpan;
use crate::syntax::ast::{CompMemberKind, ComponentDecl, MachineKind, OpLine, TopEntryKind};

use add::{apply_add, apply_add_macro};
use del::apply_del;
use helpers::find_comp;
use set_step::apply_set;

/// Structured error produced while applying an op-line to a scratch catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchError {
    pub code: &'static str,
    pub op_index: usize,
    pub target: String,
    pub message: String,
    pub callsite: Option<String>,
    pub nearest: Vec<String>,
}

/// Summary of nodes touched by a sequence of op-lines (for `what_if` impact reporting).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatchSummary {
    pub touched_namespaces: Vec<String>,
    pub touched_targets: Vec<String>,
}

/// Clones `raw_catalog` and applies `ops` in order, checking `origins` for `E_PATTERN_OWNED`.
///
/// # Errors
///
/// Returns one or more [`PatchError`] values (`E_PATTERN_OWNED`, `E_UNKNOWN_ID`, `E_DANGLING`,
/// `E_DUPLICATE_TARGET`, `E_OP_APPLY`) if any op cannot be cleanly applied.
pub fn apply_ops(
    raw_catalog: &Catalog,
    origins: &BTreeMap<String, OriginSpan>,
    default_ns: Option<&str>,
    ops: &[OpLine],
) -> Result<(Catalog, PatchSummary), Vec<PatchError>> {
    let mut patched = raw_catalog.clone();
    let mut errors = Vec::new();
    let mut summary = PatchSummary::default();

    for (idx, op) in ops.iter().enumerate() {
        match apply_single_op(&mut patched, origins, default_ns, idx, op) {
            Ok((ns, target)) => {
                if !summary.touched_namespaces.contains(&ns) {
                    summary.touched_namespaces.push(ns);
                }
                if !summary.touched_targets.contains(&target) {
                    summary.touched_targets.push(target);
                }
            }
            Err(mut err) => {
                if let Some(v_ns) = default_ns
                    && err.code == "E_DANGLING"
                {
                    sanitize_dangling_err(&mut err, &patched, v_ns);
                }
                errors.push(err);
            }
        }
    }

    if errors.is_empty() {
        summary.touched_namespaces.sort();
        summary.touched_targets.sort();
        Ok((patched, summary))
    } else {
        Err(errors)
    }
}

fn apply_single_op(
    catalog: &mut Catalog,
    origins: &BTreeMap<String, OriginSpan>,
    default_ns: Option<&str>,
    op_index: usize,
    op: &OpLine,
) -> Result<(String, String), PatchError> {
    match op {
        OpLine::Add {
            kind,
            target,
            like,
            body,
        } => apply_add(
            catalog,
            origins,
            default_ns,
            op_index,
            *kind,
            target,
            like.as_ref(),
            body.as_deref(),
        ),
        OpLine::AddMacro {
            path,
            target,
            attrs,
            body,
        } => apply_add_macro(
            catalog,
            origins,
            default_ns,
            op_index,
            path,
            target,
            attrs,
            body.as_deref(),
        ),
        OpLine::Set {
            target,
            field,
            op,
            value,
        } => apply_set(
            catalog, origins, default_ns, op_index, target, field, *op, value,
        ),
        OpLine::Del { target } => apply_del(catalog, origins, default_ns, op_index, target),
    }
}

fn canonical_target(ns: &str, item: &str, fields: &[String]) -> String {
    if fields.is_empty() {
        format!("{ns}::{item}")
    } else {
        format!("{ns}::{item}.{}", fields.join("."))
    }
}

fn op_apply_err(op_index: usize, target: &str, message: impl Into<String>) -> PatchError {
    PatchError {
        code: "E_OP_APPLY",
        op_index,
        target: target.to_owned(),
        message: message.into(),
        callsite: None,
        nearest: Vec::new(),
    }
}

fn dup_err(op_index: usize, target: String, message: impl Into<String>) -> PatchError {
    PatchError {
        code: "E_DUPLICATE_TARGET",
        op_index,
        target,
        message: message.into(),
        callsite: None,
        nearest: Vec::new(),
    }
}

fn is_dangling_ref_visible(
    r: &str,
    patched: &Catalog,
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    target_ns: Option<&str>,
    v_ns: &str,
) -> bool {
    let Some((def_ns, rest)) = r.rsplit_once("::") else {
        return target_ns == Some(v_ns);
    };
    if !crate::query::sensitivity::is_fqn_visible_to(resolved, r, Some(v_ns)) {
        return false;
    }
    if def_ns != v_ns
        && let Some((base_item, member_chain)) = rest.split_once('.')
        && let Some(cf) = patched.files.get(def_ns)
    {
        let first_member = member_chain.split('.').next().unwrap_or(member_chain);
        for entry in &cf.file.entries {
            if let TopEntryKind::Flow(fl) = &entry.kind
                && fl.name == base_item
                && (first_member == "compensate"
                    || crate::query::what_if::is_compensate_step(fl, first_member))
            {
                return false;
            }
        }
    }
    true
}

fn sanitize_dangling_err(err: &mut PatchError, patched: &Catalog, v_ns: &str) {
    let target_ns = patched
        .files
        .keys()
        .filter(|ns| err.target == ns.as_str() || err.target.starts_with(&format!("{ns}::")))
        .max_by_key(|ns| ns.len())
        .map(String::as_str);
    let resolved = crate::check::e0_resolve::resolve_catalog(patched);
    let mut visible_nearest = Vec::new();
    let mut shown_refs = Vec::new();
    let mut added_inaccessible = false;
    for r in &err.nearest {
        let is_vis = is_dangling_ref_visible(r, patched, &resolved, target_ns, v_ns);
        if is_vis {
            visible_nearest.push(r.clone());
            shown_refs.push(r.clone());
        } else if !added_inaccessible {
            shown_refs.push("<inaccessible>".to_owned());
            added_inaccessible = true;
        }
    }
    err.nearest = visible_nearest;
    if let Some((head, _)) = err.message.split_once(" while referenced by [") {
        let safe_head = crate::query::sensitivity::sanitize_message_for_viewer(
            head,
            &resolved,
            target_ns,
            Some(v_ns),
        );
        err.message = format!(
            "{safe_head} while referenced by [{}]",
            shown_refs.join(", ")
        );
    }
}

fn dangling_err(
    op_index: usize,
    target: String,
    kind: &str,
    name: &str,
    refs: Vec<String>,
) -> PatchError {
    PatchError {
        code: "E_DANGLING",
        op_index,
        target,
        message: format!(
            "cannot delete {kind} `{name}` while referenced by [{}]",
            refs.join(", ")
        ),
        callsite: None,
        nearest: refs,
    }
}

fn pattern_owned_err(
    op_index: usize,
    target: String,
    orig: &OriginSpan,
    child: bool,
) -> PatchError {
    let allowed_suffix = crate::expand::known_macro_attrs(orig.library_rule)
        .map_or_else(String::new, |args| {
            format!(" (allowed args: {})", args.join(", "))
        });
    let message = if child {
        format!(
            "member belongs to pattern-owned `{}::{}` (`{}`); edit the pattern callsite instead{allowed_suffix}",
            orig.namespace, orig.callsite_name, orig.library_rule
        )
    } else {
        format!(
            "target is synthesized by `{}` at `{}::{}` ({}); edit the pattern callsite instead{allowed_suffix}",
            orig.library_rule, orig.namespace, orig.callsite_name, orig.rel_path
        )
    };
    PatchError {
        code: "E_PATTERN_OWNED",
        op_index,
        target,
        message,
        callsite: Some(format!("{}::{}", orig.namespace, orig.callsite_name)),
        nearest: Vec::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpAction {
    Add,
    Set,
    Del,
}

fn find_raw_top_macro<'a>(
    catalog: &'a Catalog,
    ns: &str,
    item: &str,
) -> Option<&'a crate::syntax::ast::MacroCall> {
    catalog.files.get(ns).and_then(|cf| {
        cf.file.entries.iter().find_map(|e| match &e.kind {
            TopEntryKind::Macro(m) if m.name == item => Some(m),
            _ => None,
        })
    })
}

fn is_raw_top_macro(catalog: &Catalog, ns: &str, item: &str) -> bool {
    find_raw_top_macro(catalog, ns, item).is_some()
}

fn is_provenance_only_origin(orig: &OriginSpan) -> bool {
    orig.library_rule.starts_with("std::props::")
        || matches!(
            orig.library_rule,
            "std::patterns::tx_ro"
                | "std::patterns::tx_rw"
                | "std::patterns::idempotent_external"
                | "std::patterns::reconcile_outbox"
                | "std::patterns::stutter_on_err"
        )
}

fn is_raw_pattern_machine(catalog: &Catalog, ns: &str, item: &str) -> bool {
    catalog.files.get(ns).is_some_and(|cf| {
        cf.file.entries.iter().any(|e| {
            matches!(&e.kind, TopEntryKind::Component(c) if c.members.iter().any(|m| {
                matches!(&m.kind, CompMemberKind::Machine(mc) if mc.name == item && matches!(mc.kind, MachineKind::Pattern(_)))
            }))
        })
    })
}

fn is_origin_live(catalog: &Catalog, orig: &OriginSpan) -> bool {
    match orig.library_rule {
        "std::bus::message" | "std::http::webhook" => {
            find_raw_top_macro(catalog, &orig.namespace, &orig.callsite_name).is_some_and(|m| {
                crate::expand::macro_library_rule(&m.path) == Some(orig.library_rule)
            })
        }
        "std::patterns::two_phase_lease" => {
            is_raw_pattern_machine(catalog, &orig.namespace, &orig.callsite_name)
        }
        _ => true,
    }
}

fn check_pattern_owned(
    catalog: &Catalog,
    origins: &BTreeMap<String, OriginSpan>,
    ns: &str,
    item: &str,
    fields: &[String],
    action: OpAction,
    op_index: usize,
) -> Result<(), PatchError> {
    let fqn = canonical_target(ns, item, fields);

    // Spec §2.4: editing or deleting a user-authored `Macro` callsite itself (e.g.
    // `set App::Pipeline::Events::RawTelemetry.max_attempts = 5`, `del RawTelemetry`, or
    // `del RawTelemetry.description`) is allowed (with `E_DANGLING` checks on `del`);
    // synthesized children (`RawTelemetry.publish`, `RawTelemetry::Lifecycle`) remain protected.
    if (fields.is_empty()
        || (action == OpAction::Del && fields.len() == 1 && fields[0] == "description"))
        && matches!(action, OpAction::Set | OpAction::Del)
        && is_raw_top_macro(catalog, ns, item)
    {
        return Ok(());
    }

    // Updating arguments on a user-authored `MachineKind::Pattern` callsite (e.g.
    // `set HoldLifecycle.absent = 'Empty'`) edits the callsite itself; adding counters/transitions
    // or deleting synthesized internals remains `E_PATTERN_OWNED`.
    if fields.is_empty() && action == OpAction::Set && is_raw_pattern_machine(catalog, ns, item) {
        return Ok(());
    }

    // Provenance-only rules (`std::props::*`, `@tx_*`, `@idempotent_external`, `@reconcile_outbox`,
    // `@stutter_on_err`) annotate user-authored items and never own them; also verify the origin
    // callsite is still live in `catalog` so `del <Macro>` followed by re-`add` in the same op
    // list does not hit a stale pre-patch origin.
    if let Some(orig) = origins.get(&fqn)
        && !is_provenance_only_origin(orig)
        && is_origin_live(catalog, orig)
    {
        return Err(pattern_owned_err(op_index, fqn, orig, false));
    }

    // Sub-member of a pattern-owned top-level item (e.g., `HoldLifecycle.t_reserve` or `RawTelemetry.publish`).
    let item_fqn = format!("{ns}::{item}");
    if let Some(orig) = origins.get(&item_fqn)
        && !is_provenance_only_origin(orig)
        && is_origin_live(catalog, orig)
    {
        return Err(pattern_owned_err(op_index, fqn, orig, !fields.is_empty()));
    }

    // Component-qualified pattern-owned member (e.g., `inventory.HoldLifecycle` or `inventory.HoldLifecycle.x`).
    if let Some(first_field) = fields.first()
        && catalog
            .files
            .get(ns)
            .is_some_and(|cf| find_comp(&cf.file, item).is_some())
    {
        let member_fqn = format!("{ns}::{first_field}");
        if let Some(orig) = origins.get(&member_fqn)
            && !is_provenance_only_origin(orig)
            && is_origin_live(catalog, orig)
        {
            return Err(pattern_owned_err(op_index, fqn, orig, fields.len() > 1));
        }
    }

    // Synthesized children of a top-level macro added earlier in the same op list (before
    // re-expansion populates `origins`), e.g. `NewBus.publish`, `NewBus::Lifecycle`, or
    // `NewBus::Lifecycle.t_publish`.
    let dynamic_macro_parent = if let Some((prefix, _)) = item.split_once("::") {
        find_raw_top_macro(catalog, ns, prefix)
    } else if !fields.is_empty() {
        find_raw_top_macro(catalog, ns, item)
    } else {
        None
    };
    if let Some(mac) = dynamic_macro_parent {
        let rel_path = catalog
            .files
            .get(ns)
            .map_or_else(String::new, |cf| cf.rel_path.clone());
        let library_rule = crate::expand::macro_library_rule(&mac.path).unwrap_or("macro");
        let orig = OriginSpan {
            namespace: ns.to_owned(),
            rel_path,
            callsite_name: mac.name.clone(),
            callsite_span: crate::diag::Span::new(0, 0),
            library_rule,
        };
        return Err(pattern_owned_err(op_index, fqn, &orig, true));
    }

    Ok(())
}

fn check_component_children_pattern_owned(
    comp: &ComponentDecl,
    origins: &BTreeMap<String, OriginSpan>,
    ns: &str,
    op_index: usize,
) -> Result<(), PatchError> {
    for member in &comp.members {
        let (candidate, label) = match &member.kind {
            CompMemberKind::Machine(mc) => (
                format!("{ns}::{}", mc.name),
                format!("{ns}::{}.{}", comp.name, mc.name),
            ),
            CompMemberKind::Macro(mac) => (
                format!("{ns}::{}", mac.name),
                format!("{ns}::{}.{}", comp.name, mac.name),
            ),
            // User-authored ports (including `@tx_*` / `@idempotent_external` sugar) are not
            // macro-synthesized children; deleting the component still checks `E_DANGLING`.
            CompMemberKind::Port(_) => continue,
        };
        if let Some(orig) = origins.get(&candidate)
            && !is_provenance_only_origin(orig)
        {
            return Err(pattern_owned_err(op_index, label, orig, true));
        }
    }
    Ok(())
}

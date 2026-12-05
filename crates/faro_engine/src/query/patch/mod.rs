//! Stateless raw-AST `v0.2` op-line patcher for `faro_what_if`.
//!
//! Operates on a cloned pre-expansion [`Catalog`] so workspace files and the resident base catalog
//! are never mutated, and rejects edits targeting pattern-synthesized nodes via [`OriginSpan`]
//! (`E_PATTERN_OWNED`).

pub mod add;
pub mod add_like;
pub mod del;
pub mod helpers;
pub mod resolve;
pub mod set_port;
pub mod set_step;
pub mod set_top;

use std::collections::BTreeMap;

use faro_syntax::diag::Span;
use faro_syntax::syntax::ast::{
    CompMemberKind, ComponentDecl, MachineTail, MacroDecl, TopEntryKind,
};
use faro_syntax::syntax::opline::OpLine;

use crate::catalog::Catalog;
use crate::expand::{OriginSpan, known_macro_attrs, macro_library_rule};

use add::{apply_add, apply_add_macro};
use del::apply_del;
use helpers::find_comp;
use set_step::apply_set;

/// Structured error produced while applying a `v0.2` op-line to a scratch catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchError {
    /// Machine-readable diagnostic code (`E_PATTERN_OWNED`, `E_UNKNOWN_ID`, `E_DANGLING`,
    /// `E_DUPLICATE_TARGET`, `E_OP_APPLY`).
    pub code: &'static str,
    /// Zero-based index of the failing op-line.
    pub op_index: usize,
    /// Canonical or raw target string.
    pub target: String,
    /// Human-readable error message.
    pub message: String,
    /// Originating macro/pattern callsite for `E_PATTERN_OWNED`.
    pub callsite: Option<String>,
    /// Nearest candidate IDs (for `E_UNKNOWN_ID`) or referencing sites (for `E_DANGLING`).
    pub nearest: Vec<String>,
}

/// Summary of nodes touched by a sequence of op-lines (for `what_if` impact reporting).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatchSummary {
    /// Sorted list of namespaces mutated by the ops.
    pub touched_namespaces: Vec<String>,
    /// Sorted list of canonical targets mutated by the ops.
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
            Err(err) => {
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
            macro_attrs,
            bracket_attrs,
            vis,
            kind,
            target,
            like,
            body,
        } => apply_add(
            catalog,
            origins,
            default_ns,
            op_index,
            macro_attrs,
            bracket_attrs,
            vis.as_ref(),
            *kind,
            target,
            like.as_ref(),
            body.as_deref(),
        ),
        OpLine::AddMacro {
            macro_attrs,
            bracket_attrs,
            vis,
            path,
            target,
            args,
            body,
        } => apply_add_macro(
            catalog,
            origins,
            default_ns,
            op_index,
            macro_attrs,
            bracket_attrs,
            vis.as_ref(),
            path,
            target,
            args,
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

pub(super) fn canonical_target(ns: &str, item: &str, fields: &[String]) -> String {
    if fields.is_empty() {
        format!("{ns}::{item}")
    } else {
        format!("{ns}::{item}.{}", fields.join("."))
    }
}

pub(super) fn op_apply_err(
    op_index: usize,
    target: &str,
    message: impl Into<String>,
) -> PatchError {
    PatchError {
        code: "E_OP_APPLY",
        op_index,
        target: target.to_owned(),
        message: message.into(),
        callsite: None,
        nearest: Vec::new(),
    }
}

pub(super) fn dup_err(op_index: usize, target: String, message: impl Into<String>) -> PatchError {
    PatchError {
        code: "E_DUPLICATE_TARGET",
        op_index,
        target,
        message: message.into(),
        callsite: None,
        nearest: Vec::new(),
    }
}

pub(super) fn dangling_err(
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

pub(super) fn pattern_owned_err(
    op_index: usize,
    target: String,
    orig: &OriginSpan,
    child: bool,
) -> PatchError {
    let allowed_suffix = known_macro_attrs(&orig.library_rule).map_or_else(String::new, |args| {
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
pub(super) enum OpAction {
    Add,
    Set,
    Del,
}

pub(super) fn find_raw_top_macro<'a>(
    catalog: &'a Catalog,
    ns: &str,
    item: &str,
) -> Option<&'a MacroDecl> {
    catalog.files.get(ns).and_then(|cf| {
        cf.file.entries.iter().find_map(|e| match &e.kind {
            TopEntryKind::Macro(m) if m.name == item => Some(m),
            _ => None,
        })
    })
}

pub(super) fn is_raw_top_macro(catalog: &Catalog, ns: &str, item: &str) -> bool {
    find_raw_top_macro(catalog, ns, item).is_some()
}

fn is_provenance_only_origin(orig: &OriginSpan) -> bool {
    orig.library_rule.starts_with("std::props::")
        || matches!(
            orig.library_rule.as_str(),
            "std::patterns::tx_ro"
                | "std::patterns::tx_rw"
                | "std::patterns::idempotent_external"
                | "std::patterns::reconcile_outbox"
        )
}

fn is_raw_pattern_machine(catalog: &Catalog, ns: &str, item: &str, fields: &[String]) -> bool {
    catalog.files.get(ns).is_some_and(|cf| {
        cf.file.entries.iter().any(|e| match &e.kind {
            TopEntryKind::Machine(mc) if fields.is_empty() && mc.name == item => {
                matches!(mc.tail, MachineTail::Pattern(_))
            }
            TopEntryKind::Component(c) if fields.len() == 1 && c.name == item => {
                c.members.iter().any(|m| {
                    matches!(
                        &m.kind,
                        CompMemberKind::Machine(mc)
                            if mc.name == fields[0] && matches!(mc.tail, MachineTail::Pattern(_))
                    )
                })
            }
            _ => false,
        })
    })
}

fn is_origin_live(catalog: &Catalog, orig: &OriginSpan) -> bool {
    match orig.library_rule.as_str() {
        "std::bus::message" | "std::http::webhook" => {
            find_raw_top_macro(catalog, &orig.namespace, &orig.callsite_name)
                .is_some_and(|m| macro_library_rule(&m.path) == Some(orig.library_rule.as_str()))
        }
        "std::patterns::two_phase_lease" => {
            if let Some((comp, mc)) = orig.callsite_name.split_once('.') {
                is_raw_pattern_machine(catalog, &orig.namespace, comp, &[mc.to_owned()])
            } else {
                is_raw_pattern_machine(catalog, &orig.namespace, &orig.callsite_name, &[])
            }
        }
        _ => true,
    }
}

pub(super) fn check_pattern_owned(
    catalog: &Catalog,
    origins: &BTreeMap<String, OriginSpan>,
    ns: &str,
    item: &str,
    fields: &[String],
    action: OpAction,
    op_index: usize,
) -> Result<(), PatchError> {
    let fqn = canonical_target(ns, item, fields);

    // Editing or deleting a user-authored `@webhook` / `@message` callsite itself is permitted;
    // editing synthesized children (`Name.receive`, `Name::Payload`, `Name.Lifecycle`) is `E_PATTERN_OWNED`.
    if (fields.is_empty()
        || (action == OpAction::Del && fields.len() == 1 && fields[0] == "description"))
        && matches!(action, OpAction::Set | OpAction::Del)
        && is_raw_top_macro(catalog, ns, item)
    {
        return Ok(());
    }

    // Updating arguments on a user-authored `machine M = two_phase_lease(...)` callsite is permitted.
    if action == OpAction::Set && is_raw_pattern_machine(catalog, ns, item, fields) {
        return Ok(());
    }

    if let Some(orig) = origins.get(&fqn)
        && !is_provenance_only_origin(orig)
        && is_origin_live(catalog, orig)
    {
        return Err(pattern_owned_err(op_index, fqn, orig, false));
    }

    let item_fqn = format!("{ns}::{item}");
    if let Some(orig) = origins.get(&item_fqn)
        && !is_provenance_only_origin(orig)
        && is_origin_live(catalog, orig)
    {
        return Err(pattern_owned_err(op_index, fqn, orig, !fields.is_empty()));
    }

    if let Some(first_field) = fields.first()
        && catalog
            .files
            .get(ns)
            .is_some_and(|cf| find_comp(&cf.file, item).is_some())
    {
        let member_fqn = format!("{ns}::{item}.{first_field}");
        if let Some(orig) = origins.get(&member_fqn)
            && !is_provenance_only_origin(orig)
            && is_origin_live(catalog, orig)
        {
            return Err(pattern_owned_err(op_index, fqn, orig, fields.len() > 1));
        }
    }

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
        let library_rule = macro_library_rule(&mac.path).unwrap_or("macro").to_owned();
        let orig = OriginSpan {
            namespace: ns.to_owned(),
            rel_path,
            callsite_name: mac.name.clone(),
            callsite_span: Span::new(0, 0),
            library_rule,
        };
        return Err(pattern_owned_err(op_index, fqn, &orig, true));
    }

    Ok(())
}

pub(super) fn check_component_children_pattern_owned(
    comp: &ComponentDecl,
    origins: &BTreeMap<String, OriginSpan>,
    ns: &str,
    op_index: usize,
) -> Result<(), PatchError> {
    for member in &comp.members {
        let candidate = match &member.kind {
            CompMemberKind::Machine(mc) => format!("{ns}::{}.{}", comp.name, mc.name),
            CompMemberKind::Macro(mac) => format!("{ns}::{}.{}", comp.name, mac.name),
            CompMemberKind::Port(_) => continue,
        };
        if let Some(orig) = origins.get(&candidate)
            && !is_provenance_only_origin(orig)
        {
            return Err(pattern_owned_err(op_index, candidate, orig, true));
        }
    }
    Ok(())
}

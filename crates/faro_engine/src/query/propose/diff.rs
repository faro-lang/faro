//! Proposal ID validation, structural AST diffing, and source-digest calculation for `.faro` v0.2.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::fmt::format_file;
use faro_syntax::syntax::ast::{CompMemberKind, SchemaMemberKind, TopEntryKind};
use faro_syntax::syntax::ast_flow::{CompensateSection, FlowStepItem};

use crate::catalog::manifest::sha256_hex;
use crate::catalog::{Catalog, strip_ast_metadata};
use crate::query::format_import_key_base;
use crate::query::patch::PatchSummary;

use super::ProposalDiff;

/// Validates that `id` strictly matches `P-dddd` (`^P-[0-9]{4}$`), rejecting any path traversal.
///
/// # Errors
///
/// Returns a descriptive error string when `id` does not match `P-dddd`.
pub fn validate_proposal_id(id: &str) -> Result<(), String> {
    let valid = id.len() == 6
        && id.starts_with("P-")
        && id.as_bytes()[2..].iter().all(u8::is_ascii_digit)
        && &id[2..] != "0000";
    if valid {
        Ok(())
    } else {
        Err(format!(
            "invalid proposal id `{id}` (expected `P-0001`..`P-9999`)"
        ))
    }
}

/// Computes the deterministic structural diff and normative change count between `before` and `after`.
#[must_use]
pub fn compute_structural_diff(
    before: &Catalog,
    after: &Catalog,
    summary: &PatchSummary,
) -> (ProposalDiff, usize) {
    let before_items = collect_structural_items(before, false);
    let after_items = collect_structural_items(after, false);

    let mut add: BTreeMap<String, usize> = BTreeMap::new();
    let mut del: BTreeMap<String, usize> = BTreeMap::new();
    let mut modified: BTreeMap<String, usize> = BTreeMap::new();

    let all_keys: BTreeSet<&(String, String)> =
        before_items.keys().chain(after_items.keys()).collect();
    for key in all_keys {
        match (before_items.get(key), after_items.get(key)) {
            (None, Some(_)) => {
                *add.entry(key.0.clone()).or_insert(0) += 1;
            }
            (Some(_), None) => {
                *del.entry(key.0.clone()).or_insert(0) += 1;
            }
            (Some(b_val), Some(a_val)) if b_val != a_val => {
                *modified.entry(key.0.clone()).or_insert(0) += 1;
            }
            _ => {}
        }
    }

    let mut touched_files = Vec::new();
    for (ns, after_cf) in &after.files {
        let formatted_after = format_file(&after_cf.file);
        let changed = before.files.get(ns).is_none_or(|before_cf| {
            let formatted_before = format_file(&before_cf.file);
            formatted_before != formatted_after
        });
        if changed {
            touched_files.push(after_cf.rel_path.clone());
        }
    }
    touched_files.sort();

    let normative_changes = if before.semantic_digest() == after.semantic_digest() {
        0
    } else {
        let before_sem = collect_structural_items(before, true);
        let after_sem = collect_structural_items(after, true);
        let sem_keys: BTreeSet<&(String, String)> =
            before_sem.keys().chain(after_sem.keys()).collect();
        let mut count = 0usize;
        for key in sem_keys {
            if before_sem.get(key) != after_sem.get(key) {
                count += 1;
            }
        }
        count.max(1)
    };

    (
        ProposalDiff {
            add,
            del,
            modified,
            touched_files,
            touched_targets: summary.touched_targets.clone(),
        },
        normative_changes,
    )
}

/// Computes the exact `source_digest()` produced once `touched_files` are formatted canonically.
#[must_use]
pub fn compute_reapplied_after_source_digest(before: &Catalog, after: &Catalog) -> String {
    let mut touched_files = Vec::new();
    for (ns, after_cf) in &after.files {
        let formatted_after = format_file(&after_cf.file);
        let changed = before.files.get(ns).is_none_or(|before_cf| {
            let formatted_before = format_file(&before_cf.file);
            formatted_before != formatted_after
        });
        if changed {
            touched_files.push(after_cf.rel_path.clone());
        }
    }
    compute_after_source_digest(before, after, &touched_files)
}

pub(super) fn compute_after_source_digest(
    before: &Catalog,
    after: &Catalog,
    touched_files: &[String],
) -> String {
    let touched_set: BTreeSet<&str> = touched_files.iter().map(String::as_str).collect();
    let mut canonical = String::new();
    for (ns, after_cf) in &after.files {
        canonical.push_str("=== ");
        canonical.push_str(ns);
        canonical.push('\n');
        let text = if touched_set.contains(after_cf.rel_path.as_str()) {
            format_file(&after_cf.file)
        } else {
            before
                .files
                .get(ns)
                .map_or_else(|| format_file(&after_cf.file), |b| b.source.clone())
        };
        canonical.push_str(&text);
        if !text.ends_with('\n') {
            canonical.push('\n');
        }
    }
    sha256_hex(canonical.as_bytes())
}

fn collect_flow_items_structural(
    ns: &str,
    flow_name: &str,
    section: &str,
    items: &[FlowStepItem],
    seq: &mut usize,
    out: &mut BTreeMap<(String, String), String>,
) {
    for it in items {
        match it {
            FlowStepItem::Step(s) => {
                out.insert(
                    ("step".to_owned(), format!("{ns}::{flow_name}.{}", s.name)),
                    format!("{s:?}"),
                );
            }
            FlowStepItem::Transaction(b) => {
                *seq += 1;
                let key = b.label.as_ref().map_or_else(
                    || format!("{ns}::{flow_name}.{section}#{seq}@tx"),
                    |lbl| format!("{ns}::{flow_name}.{lbl}@tx"),
                );
                out.insert(
                    ("block".to_owned(), key),
                    format!(
                        "{:?}:{:?}:{:?}:{:?}:{:?}",
                        b.description, b.target, b.retry, b.catch, b.transfer
                    ),
                );
                collect_flow_items_structural(ns, flow_name, section, &b.items, seq, out);
            }
            FlowStepItem::Lock(b) => {
                *seq += 1;
                let key = b.label.as_ref().map_or_else(
                    || format!("{ns}::{flow_name}.{section}#{seq}@lock"),
                    |lbl| format!("{ns}::{flow_name}.{lbl}@lock"),
                );
                out.insert(
                    ("block".to_owned(), key),
                    format!(
                        "{:?}:{:?}:{:?}:{:?}:{:?}",
                        b.description, b.target, b.retry, b.catch, b.transfer
                    ),
                );
                collect_flow_items_structural(ns, flow_name, section, &b.items, seq, out);
            }
        }
    }
}

/// Collects deterministic `(kind, fqn) -> canonical_repr` structural signatures for `catalog`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn collect_structural_items(
    catalog: &Catalog,
    semantic_only: bool,
) -> BTreeMap<(String, String), String> {
    let mut out = BTreeMap::new();
    for (ns, cf) in &catalog.files {
        let file = strip_ast_metadata(&cf.file, semantic_only);
        if !semantic_only {
            out.insert(
                ("namespace".to_owned(), ns.clone()),
                format!("{:?}", file.description),
            );
        }
        for entry in &file.entries {
            let meta = (
                &entry.vis,
                &entry.bracket_attrs,
                &entry.macro_attrs,
                &entry.description,
            );
            match &entry.kind {
                TopEntryKind::Datastore(d) => {
                    out.insert(
                        ("datastore".to_owned(), format!("{ns}::{}", d.name)),
                        format!("{meta:?}:{:?}", d.kind),
                    );
                    for s in &d.schemas {
                        let s_fqn = format!("{ns}::{}.{}", d.name, s.name);
                        out.insert(
                            ("schema".to_owned(), s_fqn.clone()),
                            format!("{:?}:{:?}:{:?}", s.vis, s.bracket_attrs, s.description),
                        );
                        for m in &s.members {
                            match &m.kind {
                                SchemaMemberKind::Column(col) => {
                                    out.insert(
                                        ("column".to_owned(), format!("{s_fqn}.{}", col.name)),
                                        format!(
                                            "{:?}:{:?}:{:?}:{:?}",
                                            m.bracket_attrs, col.ty, col.default, m.description
                                        ),
                                    );
                                }
                                SchemaMemberKind::Pk(cols) => {
                                    out.insert(
                                        ("schema".to_owned(), format!("{s_fqn}@pk:{cols:?}")),
                                        format!("{cols:?}"),
                                    );
                                }
                                SchemaMemberKind::Unique(cols) => {
                                    out.insert(
                                        ("schema".to_owned(), format!("{s_fqn}@unique:{cols:?}")),
                                        format!("{cols:?}"),
                                    );
                                }
                                SchemaMemberKind::Fk(fk) => {
                                    out.insert(
                                        (
                                            "schema".to_owned(),
                                            format!("{s_fqn}@fk:{:?}", fk.columns),
                                        ),
                                        format!(
                                            "{:?}:{:?}->{:?}({:?})",
                                            m.bracket_attrs,
                                            fk.columns,
                                            fk.target_schema,
                                            fk.target_columns
                                        ),
                                    );
                                }
                            }
                        }
                    }
                }
                TopEntryKind::Struct(st) => {
                    out.insert(
                        ("struct".to_owned(), format!("{ns}::{}", st.name)),
                        format!("{meta:?}:{st:?}"),
                    );
                }
                TopEntryKind::Type(t) => {
                    out.insert(
                        ("type".to_owned(), format!("{ns}::{}", t.name)),
                        format!("{meta:?}:{t:?}"),
                    );
                }
                TopEntryKind::ExternFn(f) => {
                    out.insert(
                        ("extern_fn".to_owned(), format!("{ns}::{}", f.name)),
                        format!("{meta:?}:{f:?}"),
                    );
                }
                TopEntryKind::Lock(d) => {
                    out.insert(
                        ("lock".to_owned(), format!("{ns}::{}", d.name)),
                        format!("{meta:?}:{d:?}"),
                    );
                }
                TopEntryKind::Obligation(d) => {
                    out.insert(
                        ("obligation".to_owned(), format!("{ns}::{}", d.name)),
                        format!("{meta:?}:{d:?}"),
                    );
                }
                TopEntryKind::Source(d) => {
                    out.insert(
                        ("source".to_owned(), format!("{ns}::{}", d.name)),
                        format!("{meta:?}:{d:?}"),
                    );
                }
                TopEntryKind::Machine(m) => {
                    out.insert(
                        ("machine".to_owned(), format!("{ns}::{}", m.name)),
                        format!("{meta:?}:{m:?}"),
                    );
                }
                TopEntryKind::Invariant(i) => {
                    out.insert(
                        ("invariant".to_owned(), format!("{ns}::{}", i.name)),
                        format!("{meta:?}:{i:?}"),
                    );
                }
                TopEntryKind::Component(c) => {
                    out.insert(
                        ("component".to_owned(), format!("{ns}::{}", c.name)),
                        format!("{meta:?}"),
                    );
                    for member in &c.members {
                        let mem_sig = format!(
                            "{:?}:{:?}:{:?}:{:?}:{:?}",
                            member.description,
                            member.macro_attrs,
                            member.bracket_attrs,
                            member.vis,
                            member.kind
                        );
                        match &member.kind {
                            CompMemberKind::Port(p) => {
                                out.insert(
                                    ("port".to_owned(), format!("{ns}::{}.{}", c.name, p.name)),
                                    mem_sig,
                                );
                            }
                            CompMemberKind::Machine(m) => {
                                out.insert(
                                    ("machine".to_owned(), format!("{ns}::{}.{}", c.name, m.name)),
                                    mem_sig,
                                );
                            }
                            CompMemberKind::Macro(mac) => {
                                out.insert(
                                    ("macro".to_owned(), format!("{ns}::{}.{}", c.name, mac.name)),
                                    mem_sig,
                                );
                            }
                        }
                    }
                }
                TopEntryKind::Flow(f) => {
                    out.insert(
                        ("flow".to_owned(), format!("{ns}::{}", f.name)),
                        format!("{meta:?}:{:?}:{:?}", f.target, f.concurrency),
                    );
                    let mut steps_seq = 0usize;
                    if let Some(steps) = &f.steps {
                        collect_flow_items_structural(
                            ns,
                            &f.name,
                            "steps",
                            &steps.items,
                            &mut steps_seq,
                            &mut out,
                        );
                    }
                    let mut comp_seq = 0usize;
                    match &f.compensate {
                        Some(CompensateSection::Steps(b)) => {
                            collect_flow_items_structural(
                                ns,
                                &f.name,
                                "comp",
                                &b.items,
                                &mut comp_seq,
                                &mut out,
                            );
                        }
                        Some(CompensateSection::Pattern { call, .. }) => {
                            out.insert(
                                ("flow".to_owned(), format!("{ns}::{}@compensate", f.name)),
                                format!("{call:?}"),
                            );
                        }
                        None => {}
                    }
                }
                TopEntryKind::Macro(m) => {
                    out.insert(
                        ("macro".to_owned(), format!("{ns}::{}", m.name)),
                        format!("{meta:?}:{m:?}"),
                    );
                }
                TopEntryKind::Relaxations(rel) => {
                    for r in &rel.entries {
                        out.insert(
                            ("relaxation".to_owned(), format!("{ns}::{}", r.name)),
                            format!("{meta:?}:{:?}:{}:{}", r.vis, r.name, r.text),
                        );
                    }
                }
                TopEntryKind::Import(imp) => {
                    let base = format_import_key_base(ns, "import", imp);
                    let mut key = ("import".to_owned(), base.clone());
                    let mut n = 2usize;
                    while out.contains_key(&key) {
                        key.1 = format!("{base}#{n}");
                        n += 1;
                    }
                    out.insert(key, format!("{meta:?}:{imp:?}"));
                }
                TopEntryKind::Use(u) => {
                    let base = format_import_key_base(ns, "use", u);
                    let mut key = ("use".to_owned(), base.clone());
                    let mut n = 2usize;
                    while out.contains_key(&key) {
                        key.1 = format!("{base}#{n}");
                        n += 1;
                    }
                    out.insert(key, format!("{meta:?}:{u:?}"));
                }
            }
        }
    }
    out
}

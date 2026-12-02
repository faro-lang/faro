//! Proposal ID validation, structural AST diffing, and source-digest calculation.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::{Catalog, sha256_hex, strip_non_semantic};
use crate::fmt;
use crate::query::patch::PatchSummary;
use crate::syntax::ast::{CompMemberKind, FlowBody, SchemaMember, TopEntryKind};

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
        let formatted_after = fmt::format_file(&after_cf.file);
        let changed = before.files.get(ns).is_none_or(|before_cf| {
            let formatted_before = fmt::format_file(&before_cf.file);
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

/// Computes the exact `source_digest()` that `Catalog::load` will produce once `touched_files`
/// are written with canonical `fmt::format_file` output and untouched files keep their original text.
#[must_use]
pub fn compute_reapplied_after_source_digest(before: &Catalog, after: &Catalog) -> String {
    let mut touched_files = Vec::new();
    for (ns, after_cf) in &after.files {
        let formatted_after = fmt::format_file(&after_cf.file);
        let changed = before.files.get(ns).is_none_or(|before_cf| {
            let formatted_before = fmt::format_file(&before_cf.file);
            formatted_before != formatted_after
        });
        if changed {
            touched_files.push(after_cf.rel_path.clone());
        }
    }
    compute_after_source_digest(before, after, &touched_files)
}

pub fn compute_after_source_digest(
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
            fmt::format_file(&after_cf.file)
        } else {
            before
                .files
                .get(ns)
                .map_or_else(|| fmt::format_file(&after_cf.file), |b| b.source.clone())
        };
        canonical.push_str(&text);
        if !text.ends_with('\n') {
            canonical.push('\n');
        }
    }
    sha256_hex(canonical.as_bytes())
}

#[allow(clippy::too_many_lines)]
pub fn collect_structural_items(
    catalog: &Catalog,
    semantic_only: bool,
) -> BTreeMap<(String, String), String> {
    let mut out = BTreeMap::new();
    for (ns, cf) in &catalog.files {
        let file = if semantic_only {
            strip_non_semantic(&cf.file)
        } else {
            cf.file.clone()
        };
        if !semantic_only {
            out.insert(
                ("namespace".to_owned(), ns.clone()),
                format!("{:?}", file.description),
            );
        }
        for entry in &file.entries {
            let meta = (&entry.vis, &entry.attrs);
            match &entry.kind {
                TopEntryKind::Datastore(d) => {
                    out.insert(
                        ("datastore".to_owned(), format!("{ns}::{}", d.name)),
                        format!("{meta:?}:{d:?}"),
                    );
                }
                TopEntryKind::Schema(s) => {
                    out.insert(
                        ("schema".to_owned(), format!("{ns}::{}", s.name)),
                        format!(
                            "{meta:?}:{:?}:{:?}:{:?}",
                            s.datastore, s.attrs, s.description
                        ),
                    );
                    for m in &s.members {
                        match m {
                            SchemaMember::Column(col) => {
                                out.insert(
                                    (
                                        "column".to_owned(),
                                        format!("{ns}::{}.{}", s.name, col.name),
                                    ),
                                    format!(
                                        "{}:{:?}:{:?}:{:?}",
                                        col.name, col.ty, col.default, col.attrs
                                    ),
                                );
                            }
                            SchemaMember::TableKey { kind, columns } => {
                                out.insert(
                                    (
                                        "schema".to_owned(),
                                        format!("{ns}::{}@key:{kind:?}:{columns:?}", s.name),
                                    ),
                                    format!("{kind:?}:{columns:?}"),
                                );
                            }
                        }
                    }
                }
                TopEntryKind::Type(t) => {
                    out.insert(
                        ("type".to_owned(), format!("{ns}::{}", t.name)),
                        format!("{meta:?}:{t:?}"),
                    );
                }
                TopEntryKind::SpecFn(f) => {
                    out.insert(
                        ("spec_fn".to_owned(), format!("{ns}::{}", f.name)),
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
                TopEntryKind::Invariant(i) => {
                    out.insert(
                        ("invariant".to_owned(), format!("{ns}::{}", i.name)),
                        format!("{meta:?}:{i:?}"),
                    );
                }
                TopEntryKind::Component(c) => {
                    out.insert(
                        ("component".to_owned(), format!("{ns}::{}", c.name)),
                        format!(
                            "{meta:?}:{:?}:{:?}:{:?}:{:?}",
                            c.deps, c.async_deps, c.modifies, c.description
                        ),
                    );
                    for member in &c.members {
                        let mem_comments: Vec<(&str, bool)> = member
                            .comments
                            .iter()
                            .map(|cm| (cm.text.as_str(), cm.is_block))
                            .collect();
                        let mem_sig = format!(
                            "{mem_comments:?}:{:?}:{:?}:{:?}",
                            member.attrs, member.vis, member.kind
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
                        format!(
                            "{meta:?}:{:?}:{:?}:{:?}:{:?}:{:?}:{:?}:{:?}",
                            f.mode,
                            f.target,
                            f.attrs,
                            f.concurrency,
                            f.hold_locks,
                            f.enforces,
                            f.description
                        ),
                    );
                    let fmt_step = |s: &crate::syntax::ast::StepDecl| {
                        let sc: Vec<(&str, bool)> = s
                            .comments
                            .iter()
                            .map(|cm| (cm.text.as_str(), cm.is_block))
                            .collect();
                        format!("{sc:?}:{:?}:{:?}", s.name, s.tail)
                    };
                    match &f.body {
                        FlowBody::Explicit(items) => {
                            for it in items {
                                out.insert(
                                    (
                                        "step".to_owned(),
                                        format!("{ns}::{}.{}", f.name, it.step.name),
                                    ),
                                    format!("{}:{}", it.is_compensate, fmt_step(&it.step)),
                                );
                            }
                        }
                        FlowBody::Sectioned { steps, compensate } => {
                            for s in steps {
                                out.insert(
                                    ("step".to_owned(), format!("{ns}::{}.{}", f.name, s.name)),
                                    fmt_step(s),
                                );
                            }
                            match compensate {
                                Some(crate::syntax::ast::CompensateSection::Steps(cs)) => {
                                    for s in cs {
                                        out.insert(
                                            (
                                                "step".to_owned(),
                                                format!("{ns}::{}.{}", f.name, s.name),
                                            ),
                                            fmt_step(s),
                                        );
                                    }
                                }
                                Some(crate::syntax::ast::CompensateSection::Pattern(pat)) => {
                                    out.insert(
                                        ("flow".to_owned(), format!("{ns}::{}@compensate", f.name)),
                                        format!("{pat:?}"),
                                    );
                                }
                                None => {}
                            }
                        }
                    }
                }
                TopEntryKind::Macro(m) => {
                    out.insert(
                        ("macro".to_owned(), format!("{ns}::{}", m.name)),
                        format!("{meta:?}:{m:?}"),
                    );
                }
                TopEntryKind::Assumption(a) => {
                    out.insert(
                        ("assumption".to_owned(), format!("{ns}::{}", a.name)),
                        format!("{meta:?}:{:?}:{}:{}", a.vis, a.name, a.text),
                    );
                }
                TopEntryKind::Assumptions(list) => {
                    for a in list {
                        out.insert(
                            ("assumption".to_owned(), format!("{ns}::{}", a.name)),
                            format!("{meta:?}:{:?}:{}:{}", a.vis, a.name, a.text),
                        );
                    }
                }
                TopEntryKind::Import(imp) => {
                    let base = crate::query::format_import_key_base(ns, "import", imp);
                    let mut key = ("import".to_owned(), base.clone());
                    let mut n = 2usize;
                    while out.contains_key(&key) {
                        key.1 = format!("{base}#{n}");
                        n += 1;
                    }
                    out.insert(key, format!("{meta:?}:{imp:?}"));
                }
                TopEntryKind::Use(u) => {
                    let base = crate::query::format_import_key_base(ns, "use", u);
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

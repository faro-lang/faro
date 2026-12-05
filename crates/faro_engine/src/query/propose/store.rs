//! Atomic proposal persistence, lock-guarded allocation, rollback, and JSON codec for `.faro` v0.2.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use crate::json::{JsonValue, parse_json};

use super::diff::validate_proposal_id;
use super::{
    MAX_PROPOSAL_NUMBER, PROPOSAL_SCHEMA_VERSION, ProposalDiff, ProposalEvidence, ProposalFinding,
    ProposalRecord, ProposalStatus, ProposeError, TEMP_SEQ,
};

fn resolve_contained_artifact_dir(
    catalog_dir: &Path,
    subdirs: &[&str],
    create: bool,
) -> Result<Option<PathBuf>, ProposeError> {
    let canon_root = fs::canonicalize(catalog_dir).map_err(|e| {
        ProposeError::new(
            "E_IO",
            format!(
                "failed to canonicalize catalog directory `{}`: {e}",
                catalog_dir.display()
            ),
        )
    })?;
    let mut cur = canon_root.clone();
    for seg in subdirs {
        cur = cur.join(seg);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(ProposeError::new(
                        "E_SYMLINK_ESCAPE",
                        format!(
                            "refusing to traverse symlink `{}` inside catalog artifacts",
                            cur.display()
                        ),
                    ));
                }
                if !meta.is_dir() {
                    return Err(ProposeError::new(
                        "E_IO",
                        format!("expected directory at `{}`", cur.display()),
                    ));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if !create {
                    return Ok(None);
                }
                if let Err(create_err) = fs::create_dir(&cur)
                    && create_err.kind() != std::io::ErrorKind::AlreadyExists
                {
                    return Err(ProposeError::new(
                        "E_IO",
                        format!(
                            "failed to create directory `{}`: {create_err}",
                            cur.display()
                        ),
                    ));
                }
                let meta = fs::symlink_metadata(&cur).map_err(|err| {
                    ProposeError::new(
                        "E_IO",
                        format!("failed to inspect `{}`: {err}", cur.display()),
                    )
                })?;
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(ProposeError::new(
                        "E_SYMLINK_ESCAPE",
                        format!(
                            "refusing to traverse non-directory/symlink `{}`",
                            cur.display()
                        ),
                    ));
                }
            }
            Err(e) => {
                return Err(ProposeError::new(
                    "E_IO",
                    format!("failed to inspect `{}`: {e}", cur.display()),
                ));
            }
        }
    }
    let canon_dir = fs::canonicalize(&cur).map_err(|e| {
        ProposeError::new(
            "E_IO",
            format!("failed to canonicalize `{}`: {e}", cur.display()),
        )
    })?;
    if !canon_dir.starts_with(&canon_root) {
        return Err(ProposeError::new(
            "E_SYMLINK_ESCAPE",
            format!(
                "artifact directory `{}` escapes catalog root `{}`",
                canon_dir.display(),
                canon_root.display()
            ),
        ));
    }
    Ok(Some(canon_dir))
}

/// Verifies that every existing path segment in `subdirs` beneath `catalog_dir` is a real
/// directory (not a symlink) whose canonical path remains contained inside `catalog_dir`.
pub(super) fn check_contained_artifact_dir(
    catalog_dir: &Path,
    subdirs: &[&str],
) -> Result<Option<PathBuf>, ProposeError> {
    resolve_contained_artifact_dir(catalog_dir, subdirs, false)
}

/// Ensures `catalog_dir/<subdirs...>` exists with no symlink segments and remains strictly
/// contained inside `catalog_dir`.
///
/// # Errors
///
/// Returns [`ProposeError`] if any segment is a symlink, escapes `catalog_dir`, or fails I/O.
pub fn ensure_contained_artifact_dir(
    catalog_dir: &Path,
    subdirs: &[&str],
) -> Result<PathBuf, ProposeError> {
    resolve_contained_artifact_dir(catalog_dir, subdirs, true)?
        .ok_or_else(|| ProposeError::new("E_IO", "failed to resolve created artifact directory"))
}

/// Rejects `path` if it already exists as a symbolic link.
///
/// # Errors
///
/// Returns [`ProposeError`] with `E_SYMLINK_ESCAPE` if `path` is a symlink, or `E_IO` on
/// unexpected metadata errors.
pub fn ensure_non_symlink_file(path: &Path) -> Result<(), ProposeError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(ProposeError::new(
            "E_SYMLINK_ESCAPE",
            format!("refusing to read or modify symlink `{}`", path.display()),
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(ProposeError::new(
            "E_IO",
            format!("failed to inspect `{}`: {e}", path.display()),
        )),
    }
}

/// Loads a [`ProposalRecord`] from `<catalog_dir>/.faro/proposals/<id>.json`.
///
/// # Errors
///
/// Returns a [`ProposeError`] if `id` is invalid, missing, symlinked, or malformed.
pub fn load_proposal_by_id(catalog_dir: &Path, id: &str) -> Result<ProposalRecord, ProposeError> {
    if let Err(msg) = validate_proposal_id(id) {
        return Err(ProposeError::new("E_INVALID_REQUEST", msg));
    }
    let Some(proposals_dir) = check_contained_artifact_dir(catalog_dir, &[".faro", "proposals"])?
    else {
        return Err(ProposeError::new(
            "E_UNKNOWN_PROPOSAL",
            format!("proposal `{id}` does not exist"),
        ));
    };
    let path = proposals_dir.join(format!("{id}.json"));
    ensure_non_symlink_file(&path)?;
    if !path.is_file() {
        return Err(ProposeError::new(
            "E_UNKNOWN_PROPOSAL",
            format!("proposal `{id}` does not exist"),
        ));
    }
    load_proposal_file(&path)
        .map_err(|msg| ProposeError::new("E_IO", format!("corrupt proposal `{id}`: {msg}")))
}

/// Returns the absolute disk path for proposal `id`'s static HTML review artifact.
#[must_use]
pub fn proposal_html_path(catalog_dir: &Path, id: &str) -> PathBuf {
    catalog_dir
        .join(".faro")
        .join("proposals")
        .join(format!("{id}.html"))
}

pub(super) fn allocate_and_persist_proposal<F>(
    proposals_dir: &Path,
    record: &mut ProposalRecord,
    mut render_html: F,
) -> Result<(), ProposeError>
where
    F: FnMut(&ProposalRecord) -> Result<Vec<u8>, ProposeError>,
{
    fs::create_dir_all(proposals_dir).map_err(|e| {
        ProposeError::new(
            "E_IO",
            format!(
                "failed to create proposals directory `{}`: {e}",
                proposals_dir.display()
            ),
        )
    })?;

    let mut next_num = scan_max_proposal_number(proposals_dir)?.saturating_add(1);
    while next_num <= MAX_PROPOSAL_NUMBER {
        let id = format!("P-{next_num:04}");
        let path = proposals_dir.join(format!("{id}.json"));
        ensure_non_symlink_file(&path)?;
        if path.exists() {
            next_num = next_num.saturating_add(1);
            continue;
        }
        let html_path = proposals_dir.join(format!("{id}.html"));
        ensure_non_symlink_file(&html_path)?;
        record.id.clone_from(&id);
        let html_bytes = render_html(record)?;

        let pid = std::process::id();
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = proposals_dir.join(format!(".{id}.json.tmp.{pid}.{seq}"));

        let payload = record.to_json().to_json_pretty();
        let mut tmp_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|e| {
                ProposeError::new(
                    "E_IO",
                    format!(
                        "failed to create temp proposal `{}`: {e}",
                        tmp_path.display()
                    ),
                )
            })?;
        if let Err(e) = tmp_file
            .write_all(payload.as_bytes())
            .and_then(|()| tmp_file.flush())
        {
            drop(tmp_file);
            let _ = fs::remove_file(&tmp_path);
            return Err(ProposeError::new(
                "E_IO",
                format!(
                    "failed to write temp proposal `{}`: {e}",
                    tmp_path.display()
                ),
            ));
        }
        drop(tmp_file);

        let link_res = fs::hard_link(&tmp_path, &path);
        let _ = fs::remove_file(&tmp_path);
        match link_res {
            Ok(()) => {
                if let Err(err) = atomic_write_non_faro_tmp(&html_path, &html_bytes) {
                    let _ = fs::remove_file(&path);
                    return Err(err);
                }
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                next_num = next_num.saturating_add(1);
            }
            Err(e) => {
                return Err(ProposeError::new(
                    "E_IO",
                    format!("failed to publish proposal `{}`: {e}", path.display()),
                ));
            }
        }
    }
    Err(ProposeError::new(
        "E_PROPOSAL_CAPACITY",
        "proposal store reached maximum sequential ID `P-9999`",
    ))
}

pub(super) fn scan_max_proposal_number(proposals_dir: &Path) -> Result<u32, ProposeError> {
    let entries = fs::read_dir(proposals_dir).map_err(|e| {
        ProposeError::new(
            "E_IO",
            format!("failed to read `{}`: {e}", proposals_dir.display()),
        )
    })?;
    let mut max_num = 0u32;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(stem) = name.strip_suffix(".json")
            && validate_proposal_id(stem).is_ok()
            && let Ok(num) = stem[2..].parse::<u32>()
        {
            max_num = max_num.max(num);
        }
    }
    Ok(max_num)
}

/// Writes `bytes` atomically using a sibling temp file whose name never ends in `.faro`.
///
/// # Errors
///
/// Returns [`ProposeError`] on directory creation, write, or atomic rename failure.
pub fn atomic_write_non_faro_tmp(target: &Path, bytes: &[u8]) -> Result<(), ProposeError> {
    ensure_non_symlink_file(target)?;
    let raw_parent = target.parent().ok_or_else(|| {
        ProposeError::new(
            "E_IO",
            format!("target path `{}` has no parent directory", target.display()),
        )
    })?;
    let parent = if raw_parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        raw_parent
    };
    fs::create_dir_all(parent).map_err(|e| {
        ProposeError::new(
            "E_IO",
            format!("failed to create directory `{}`: {e}", parent.display()),
        )
    })?;
    let fname = target
        .file_name()
        .map_or_else(|| "file".to_owned(), |s| s.to_string_lossy().into_owned());
    let pid = std::process::id();
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(".{fname}.tmp.{pid}.{seq}"));

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)
        .map_err(|e| {
            ProposeError::new(
                "E_IO",
                format!("failed to create temp file `{}`: {e}", tmp_path.display()),
            )
        })?;
    let write_res = file.write_all(bytes).and_then(|()| file.flush());
    drop(file);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(ProposeError::new(
            "E_IO",
            format!("failed to write temp file `{}`: {e}", tmp_path.display()),
        ));
    }
    if let Err(e) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(ProposeError::new(
            "E_IO",
            format!("failed to atomically replace `{}`: {e}", target.display()),
        ));
    }
    Ok(())
}

pub(super) fn rollback_backups(backups: &[(PathBuf, Option<Vec<u8>>)]) -> Vec<String> {
    let mut errors = Vec::new();
    for (path, orig) in backups.iter().rev() {
        match orig {
            Some(bytes) => {
                if let Err(err) = atomic_write_non_faro_tmp(path, bytes) {
                    errors.push(format!("{}: {}", path.display(), err.message));
                }
            }
            None => {
                if let Err(e) = fs::remove_file(path)
                    && e.kind() != std::io::ErrorKind::NotFound
                {
                    errors.push(format!("{}: {e}", path.display()));
                }
            }
        }
    }
    errors
}

pub(super) fn load_proposal_file(path: &Path) -> Result<ProposalRecord, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed to read `{}`: {e}", path.display()))?;
    let val = parse_json(&raw)?;
    let record = ProposalRecord::from_json(&val)?;
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        && stem != record.id
    {
        return Err(format!(
            "proposal filename `{stem}.json` does not match inner id `{}`",
            record.id
        ));
    }
    Ok(record)
}

fn req_sha256_hex(obj: &BTreeMap<String, JsonValue>, key: &str) -> Result<String, String> {
    let s = req_str(obj, key)?;
    if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(s.to_owned())
    } else {
        Err(format!(
            "field `{key}` must be a 64-character ASCII hex SHA-256 digest"
        ))
    }
}

impl ProposalRecord {
    /// Serializes this proposal record into a deterministic [`JsonValue`] object.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn to_json(&self) -> JsonValue {
        let mut obj = BTreeMap::new();
        obj.insert(
            "schema_version".to_owned(),
            JsonValue::Number(f64::from(self.schema_version)),
        );
        obj.insert("id".to_owned(), JsonValue::Str(self.id.clone()));
        obj.insert(
            "status".to_owned(),
            JsonValue::Str(self.status.as_str().to_owned()),
        );
        obj.insert(
            "catalog_name".to_owned(),
            JsonValue::Str(self.catalog_name.clone()),
        );
        obj.insert(
            "base_digest".to_owned(),
            JsonValue::Str(self.base_digest.clone()),
        );
        obj.insert(
            "base_source_digest".to_owned(),
            JsonValue::Str(self.base_source_digest.clone()),
        );
        obj.insert(
            "digest_after".to_owned(),
            JsonValue::Str(self.digest_after.clone()),
        );
        obj.insert(
            "after_source_digest".to_owned(),
            JsonValue::Str(self.after_source_digest.clone()),
        );
        obj.insert(
            "default_ns".to_owned(),
            self.default_ns
                .as_ref()
                .map_or(JsonValue::Null, |s| JsonValue::Str(s.clone())),
        );
        obj.insert("title".to_owned(), JsonValue::Str(self.title.clone()));
        obj.insert(
            "rationale".to_owned(),
            JsonValue::Str(self.rationale.clone()),
        );
        obj.insert(
            "open_questions".to_owned(),
            JsonValue::Array(
                self.open_questions
                    .iter()
                    .cloned()
                    .map(JsonValue::Str)
                    .collect(),
            ),
        );
        obj.insert(
            "ops".to_owned(),
            JsonValue::Array(self.ops.iter().cloned().map(JsonValue::Str).collect()),
        );
        obj.insert(
            "evidence".to_owned(),
            self.evidence.as_ref().map_or(JsonValue::Null, |ev| {
                let mut m = BTreeMap::new();
                m.insert("what_if".to_owned(), JsonValue::Str(ev.what_if.clone()));
                if let Some(v) = &ev.variant {
                    m.insert("variant".to_owned(), JsonValue::Str(v.clone()));
                }
                JsonValue::Object(m)
            }),
        );
        obj.insert(
            "evidence_id".to_owned(),
            JsonValue::Str(self.evidence_id.clone()),
        );
        obj.insert("diff".to_owned(), diff_to_json(&self.diff));
        #[allow(clippy::cast_precision_loss)]
        {
            obj.insert(
                "normative_changes".to_owned(),
                JsonValue::Number(self.normative_changes as f64),
            );
            obj.insert(
                "block_count".to_owned(),
                JsonValue::Number(self.block_count as f64),
            );
            obj.insert(
                "total_errors".to_owned(),
                JsonValue::Number(self.total_errors as f64),
            );
            obj.insert(
                "warn_count".to_owned(),
                JsonValue::Number(self.warn_count as f64),
            );
            obj.insert(
                "escalated_exits".to_owned(),
                JsonValue::Number(self.escalated_exits as f64),
            );
            obj.insert(
                "terminal_exits".to_owned(),
                JsonValue::Number(self.terminal_exits as f64),
            );
        }
        obj.insert(
            "verdict_after".to_owned(),
            JsonValue::Str(self.verdict_after.clone()),
        );
        obj.insert(
            "findings".to_owned(),
            JsonValue::Array(self.findings.iter().map(finding_to_json).collect()),
        );
        obj.insert(
            "decision_note".to_owned(),
            self.decision_note
                .as_ref()
                .map_or(JsonValue::Null, |s| JsonValue::Str(s.clone())),
        );
        obj.insert(
            "applied_files".to_owned(),
            JsonValue::Array(
                self.applied_files
                    .iter()
                    .cloned()
                    .map(JsonValue::Str)
                    .collect(),
            ),
        );
        JsonValue::Object(obj)
    }

    /// Deserializes a [`ProposalRecord`] from a parsed [`JsonValue`].
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string if any required field is missing or has the wrong type.
    pub fn from_json(val: &JsonValue) -> Result<Self, String> {
        let Some(obj) = val.as_object() else {
            return Err("proposal JSON root must be an object".to_owned());
        };
        let schema_version_usize = req_usize(obj, "schema_version")?;
        let schema_version = u32::try_from(schema_version_usize)
            .map_err(|_| "invalid `schema_version`".to_owned())?;
        if schema_version != PROPOSAL_SCHEMA_VERSION {
            return Err(format!(
                "unsupported proposal schema_version {schema_version}"
            ));
        }
        let id = req_str(obj, "id")?.to_owned();
        validate_proposal_id(&id)?;
        let status_str = req_str(obj, "status")?;
        let status = ProposalStatus::parse(status_str)
            .ok_or_else(|| format!("invalid proposal status `{status_str}`"))?;
        let evidence = match obj.get("evidence") {
            None | Some(JsonValue::Null) => None,
            Some(ev_val) => {
                let ev_obj = ev_val
                    .as_object()
                    .ok_or_else(|| "`evidence` must be an object or null".to_owned())?;
                let what_if = req_str(ev_obj, "what_if")?.to_owned();
                let variant = opt_str(ev_obj, "variant")?;
                Some(ProposalEvidence { what_if, variant })
            }
        };
        let diff_val = obj
            .get("diff")
            .ok_or_else(|| "missing required field `diff`".to_owned())?;
        let diff = diff_from_json(diff_val)?;
        let findings_val = obj
            .get("findings")
            .and_then(JsonValue::as_array)
            .ok_or_else(|| "missing or non-array `findings`".to_owned())?;
        let mut findings = Vec::with_capacity(findings_val.len());
        for f in findings_val {
            findings.push(finding_from_json(f)?);
        }

        let base_digest = req_sha256_hex(obj, "base_digest")?;
        let digest_after = req_sha256_hex(obj, "digest_after")?;
        let normative_changes = req_usize(obj, "normative_changes")?;
        if (base_digest == digest_after) != (normative_changes == 0) {
            return Err(
                "inconsistent `normative_changes` with `base_digest` / `digest_after`".to_owned(),
            );
        }

        Ok(Self {
            schema_version,
            id,
            status,
            catalog_name: req_str(obj, "catalog_name")?.to_owned(),
            base_digest,
            base_source_digest: req_sha256_hex(obj, "base_source_digest")?,
            digest_after,
            after_source_digest: req_sha256_hex(obj, "after_source_digest")?,
            default_ns: opt_str(obj, "default_ns")?,
            title: req_str(obj, "title")?.to_owned(),
            rationale: req_str(obj, "rationale")?.to_owned(),
            open_questions: req_str_vec(obj, "open_questions")?,
            ops: req_str_vec(obj, "ops")?,
            evidence,
            evidence_id: req_str(obj, "evidence_id")?.to_owned(),
            diff,
            normative_changes,
            verdict_after: req_str(obj, "verdict_after")?.to_owned(),
            block_count: req_usize(obj, "block_count")?,
            total_errors: req_usize(obj, "total_errors")?,
            warn_count: req_usize(obj, "warn_count")?,
            escalated_exits: req_usize(obj, "escalated_exits")?,
            terminal_exits: req_usize(obj, "terminal_exits")?,
            findings,
            decision_note: opt_str(obj, "decision_note")?,
            applied_files: req_str_vec(obj, "applied_files")?,
        })
    }

    /// Returns `true` when this proposal makes no semantic (normative) changes.
    #[must_use]
    pub(crate) fn is_non_normative(&self) -> bool {
        self.normative_changes == 0 || self.base_digest == self.digest_after
    }
}

fn diff_to_json(diff: &ProposalDiff) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("add".to_owned(), counts_to_json(&diff.add));
    obj.insert("del".to_owned(), counts_to_json(&diff.del));
    obj.insert("mod".to_owned(), counts_to_json(&diff.modified));
    obj.insert(
        "touched_files".to_owned(),
        JsonValue::Array(
            diff.touched_files
                .iter()
                .cloned()
                .map(JsonValue::Str)
                .collect(),
        ),
    );
    obj.insert(
        "touched_targets".to_owned(),
        JsonValue::Array(
            diff.touched_targets
                .iter()
                .cloned()
                .map(JsonValue::Str)
                .collect(),
        ),
    );
    JsonValue::Object(obj)
}

pub(super) fn counts_to_json(map: &BTreeMap<String, usize>) -> JsonValue {
    let mut obj = BTreeMap::new();
    for (k, &v) in map {
        #[allow(clippy::cast_precision_loss)]
        obj.insert(k.clone(), JsonValue::Number(v as f64));
    }
    JsonValue::Object(obj)
}

fn diff_from_json(val: &JsonValue) -> Result<ProposalDiff, String> {
    let obj = val
        .as_object()
        .ok_or_else(|| "`diff` must be a JSON object".to_owned())?;
    Ok(ProposalDiff {
        add: counts_from_json(obj, "add")?,
        del: counts_from_json(obj, "del")?,
        modified: counts_from_json(obj, "mod")?,
        touched_files: req_str_vec(obj, "touched_files")?,
        touched_targets: req_str_vec(obj, "touched_targets")?,
    })
}

fn counts_from_json(
    parent: &BTreeMap<String, JsonValue>,
    field: &str,
) -> Result<BTreeMap<String, usize>, String> {
    let obj = parent
        .get(field)
        .and_then(JsonValue::as_object)
        .ok_or_else(|| format!("missing or non-object `diff.{field}`"))?;
    let mut out = BTreeMap::new();
    for (k, v) in obj {
        let n = v
            .as_usize()
            .ok_or_else(|| format!("`diff.{field}.{k}` must be a non-negative integer"))?;
        out.insert(k.clone(), n);
    }
    Ok(out)
}

fn finding_to_json(f: &ProposalFinding) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("id".to_owned(), JsonValue::Str(f.id.clone()));
    obj.insert("sev".to_owned(), JsonValue::Str(f.severity.clone()));
    obj.insert("code".to_owned(), JsonValue::Str(f.code.clone()));
    obj.insert("at".to_owned(), JsonValue::Str(f.location.clone()));
    obj.insert("msg".to_owned(), JsonValue::Str(f.message.clone()));
    obj.insert(
        "cex".to_owned(),
        JsonValue::Array(f.cex.iter().cloned().map(JsonValue::Str).collect()),
    );
    obj.insert(
        "core".to_owned(),
        JsonValue::Array(f.core.iter().cloned().map(JsonValue::Str).collect()),
    );
    JsonValue::Object(obj)
}

fn finding_from_json(val: &JsonValue) -> Result<ProposalFinding, String> {
    let obj = val
        .as_object()
        .ok_or_else(|| "finding entry must be a JSON object".to_owned())?;
    let core = match obj.get("core") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(_) => req_str_vec(obj, "core")?,
    };
    Ok(ProposalFinding {
        id: req_str(obj, "id")?.to_owned(),
        severity: req_str(obj, "sev")?.to_owned(),
        code: req_str(obj, "code")?.to_owned(),
        location: req_str(obj, "at")?.to_owned(),
        message: req_str(obj, "msg")?.to_owned(),
        cex: req_str_vec(obj, "cex")?,
        core,
    })
}

fn req_str<'a>(obj: &'a BTreeMap<String, JsonValue>, key: &str) -> Result<&'a str, String> {
    obj.get(key)
        .and_then(JsonValue::as_str)
        .ok_or_else(|| format!("missing or non-string field `{key}`"))
}

fn opt_str(obj: &BTreeMap<String, JsonValue>, key: &str) -> Result<Option<String>, String> {
    match obj.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .map(|s| Some(s.to_owned()))
            .ok_or_else(|| format!("field `{key}` must be a string or null")),
    }
}

fn req_usize(obj: &BTreeMap<String, JsonValue>, key: &str) -> Result<usize, String> {
    obj.get(key)
        .and_then(JsonValue::as_usize)
        .ok_or_else(|| format!("missing or non-integer field `{key}`"))
}

fn req_str_vec(obj: &BTreeMap<String, JsonValue>, key: &str) -> Result<Vec<String>, String> {
    let arr = obj
        .get(key)
        .and_then(JsonValue::as_array)
        .ok_or_else(|| format!("missing or non-array field `{key}`"))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| format!("all entries in `{key}` must be strings"))?;
        out.push(s.to_owned());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::too_many_lines)]
    fn proposal_record_json_roundtrip_and_malformed_validation_branches() {
        let sha_a = "a".repeat(64);
        let sha_b = "b".repeat(64);
        let rec = ProposalRecord {
            schema_version: PROPOSAL_SCHEMA_VERSION,
            id: "P-0042".to_owned(),
            status: ProposalStatus::Approved,
            catalog_name: "demo".to_owned(),
            base_digest: sha_a.clone(),
            base_source_digest: sha_a,
            digest_after: sha_b.clone(),
            after_source_digest: sha_b,
            default_ns: Some("App::Demo".to_owned()),
            title: "Demo".to_owned(),
            rationale: "Why".to_owned(),
            open_questions: vec!["Q1?".to_owned()],
            ops: vec!["set App::Demo::c.p.description = X".to_owned()],
            evidence: Some(ProposalEvidence {
                what_if: "wi-1234567-abcdef01".to_owned(),
                variant: Some("v1".to_owned()),
            }),
            evidence_id: "wi-1234567-abcdef01".to_owned(),
            diff: ProposalDiff {
                add: BTreeMap::from([("port".to_owned(), 1)]),
                del: BTreeMap::from([("lock".to_owned(), 1)]),
                modified: BTreeMap::from([("flow".to_owned(), 1)]),
                touched_files: vec!["app/demo.faro".to_owned()],
                touched_targets: vec!["App::Demo::c.p".to_owned()],
            },
            normative_changes: 1,
            verdict_after: "BOUNDED_OK(k=2,p=1)".to_owned(),
            block_count: 0,
            total_errors: 0,
            warn_count: 1,
            escalated_exits: 0,
            terminal_exits: 2,
            findings: vec![ProposalFinding {
                id: "F1".to_owned(),
                severity: "warn".to_owned(),
                code: "W_TEST".to_owned(),
                location: "app/demo.faro".to_owned(),
                message: "warn msg".to_owned(),
                core: vec!["clause1".to_owned()],
                cex: vec!["step1".to_owned()],
            }],
            decision_note: Some("approved by test".to_owned()),
            applied_files: vec!["app/demo.faro".to_owned()],
        };
        let js = rec.to_json();
        let parsed = ProposalRecord::from_json(&js).expect("roundtrip");
        assert_eq!(parsed.id, "P-0042");
        assert_eq!(parsed.status, ProposalStatus::Approved);
        assert_eq!(parsed.findings.len(), 1);

        // Mutate parsed JSON to hit every malformed-field error branch.
        let mut bad_ver = js.clone();
        if let JsonValue::Object(ref mut m) = bad_ver {
            m.insert("schema_version".to_owned(), JsonValue::Number(99.0));
        }
        assert!(ProposalRecord::from_json(&bad_ver).is_err());

        let mut bad_status = js.clone();
        if let JsonValue::Object(ref mut m) = bad_status {
            m.insert("status".to_owned(), JsonValue::Str("bogus".to_owned()));
        }
        assert!(ProposalRecord::from_json(&bad_status).is_err());

        let mut bad_ev = js.clone();
        if let JsonValue::Object(ref mut m) = bad_ev {
            m.insert("evidence".to_owned(), JsonValue::Bool(true));
        }
        assert!(ProposalRecord::from_json(&bad_ev).is_err());

        let mut bad_norm = js.clone();
        if let JsonValue::Object(ref mut m) = bad_norm {
            m.insert("normative_changes".to_owned(), JsonValue::Number(0.0));
        }
        assert!(ProposalRecord::from_json(&bad_norm).is_err());

        let mut bad_sha = js.clone();
        if let JsonValue::Object(ref mut m) = bad_sha {
            m.insert(
                "base_digest".to_owned(),
                JsonValue::Str("not-a-sha".to_owned()),
            );
        }
        assert!(ProposalRecord::from_json(&bad_sha).is_err());

        let mut bad_diff = js.clone();
        if let JsonValue::Object(ref mut m) = bad_diff {
            m.insert("diff".to_owned(), JsonValue::Null);
        }
        assert!(ProposalRecord::from_json(&bad_diff).is_err());

        let mut bad_find = js.clone();
        if let JsonValue::Object(ref mut m) = bad_find {
            m.insert(
                "findings".to_owned(),
                JsonValue::Array(vec![JsonValue::Null]),
            );
        }
        assert!(ProposalRecord::from_json(&bad_find).is_err());

        let mut bad_num = js;
        if let JsonValue::Object(ref mut m) = bad_num {
            m.insert("block_count".to_owned(), JsonValue::Number(-1.0));
        }
        assert!(ProposalRecord::from_json(&bad_num).is_err());

        // `validate_proposal_id` edges.
        assert!(validate_proposal_id("P-0001").is_ok());
        assert!(validate_proposal_id("P-12").is_err());
        assert!(validate_proposal_id("X-0001").is_err());
        assert!(validate_proposal_id("P-00a1").is_err());

        // `rollback_backups` restoring existing file & deleting newly-created file.
        let tmp = std::env::temp_dir().join(format!("faro_v02_rb_{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        let f_exist = tmp.join("exist.faro");
        let f_new = tmp.join("new.faro");
        fs::write(&f_exist, b"modified").unwrap();
        fs::write(&f_new, b"created").unwrap();
        let errs = rollback_backups(&[
            (f_exist.clone(), Some(b"original".to_vec())),
            (f_new.clone(), None),
        ]);
        assert!(errs.is_empty());
        assert_eq!(fs::read(&f_exist).unwrap(), b"original");
        assert!(!f_new.exists());
        let _ = fs::remove_dir_all(&tmp);
    }
}

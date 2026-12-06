//! Sidecar `.faro/bindings/*.yaml` loader, strict YAML 1.2 subset parser, and catalog FQN validator.
//!
//! Honors Phase-2 guardrail `G7`: bindings live strictly outside `.faro` source files so
//! `Catalog::semantic_digest()` and `Catalog::source_digest()` stay invariant under code renames
//! and binding edits, and every catalog verifies cleanly with zero bindings present.

pub mod schema;
pub mod validate;
pub mod yaml;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use faro_syntax::diag::{Diagnostic, Severity, Span};

use crate::catalog::Catalog;

pub use schema::{is_clean_relative_path, is_valid_lang_id};
pub use validate::validate_bindings;
pub use yaml::{YamlError, parse_yaml_subset};

/// Kind of `.faro` catalog declaration targeted by a sidecar binding entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BindingTargetKind {
    /// Top-level `component`.
    Component,
    /// Component-owned `port` (`Ns::comp.port`).
    Port,
    /// Nested datastore `schema` (`Ns::db.schema`).
    Schema,
    /// Top-level `flow` (`Ns::flow`).
    Flow,
    /// Top-level `invariant` (`Ns::inv`).
    Invariant,
}

impl BindingTargetKind {
    /// Parses a canonical lowercase target kind string.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "component" => Some(Self::Component),
            "port" => Some(Self::Port),
            "schema" => Some(Self::Schema),
            "flow" => Some(Self::Flow),
            "invariant" => Some(Self::Invariant),
            _ => None,
        }
    }

    /// Returns the canonical lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Component => "component",
            Self::Port => "port",
            Self::Schema => "schema",
            Self::Flow => "flow",
            Self::Invariant => "invariant",
        }
    }
}

/// Host-language error reporting convention declared on a [`BindingImpl`] (`G4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ErrorStyle {
    /// Explicit tagged `Result<T, E>` return type.
    Result,
    /// Thrown typed exceptions.
    Exception,
    /// `(value, err)` tuple return.
    Tuple,
    /// Diagnostic/report struct return (cannot statically exhaust `logic_err` variants).
    Report,
}

impl ErrorStyle {
    /// Parses a canonical lowercase error-style string.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "result" => Some(Self::Result),
            "exception" => Some(Self::Exception),
            "tuple" => Some(Self::Tuple),
            "report" => Some(Self::Report),
            _ => None,
        }
    }

    /// Returns the canonical lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Result => "result",
            Self::Exception => "exception",
            Self::Tuple => "tuple",
            Self::Report => "report",
        }
    }
}

/// Step-to-code realization granularity (`G6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BindingGranularity {
    /// One IR element realized by one host symbol.
    OneToOne,
    /// Multiple IR elements realized by one host symbol.
    ManyToOne,
    /// One IR element realized across multiple host symbols.
    OneToMany,
}

impl BindingGranularity {
    /// Parses a canonical lowercase granularity string.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "one_to_one" => Some(Self::OneToOne),
            "many_to_one" => Some(Self::ManyToOne),
            "one_to_many" => Some(Self::OneToMany),
            _ => None,
        }
    }

    /// Returns the canonical lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OneToOne => "one_to_one",
            Self::ManyToOne => "many_to_one",
            Self::OneToMany => "one_to_many",
        }
    }
}

/// Single host-language implementation binding for a `.faro` catalog element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingImpl {
    /// Target language identifier (`[a-z0-9_]+`, e.g. `"rust"`, `"csharp"`).
    pub lang: String,
    /// Repo-root-relative forward-slash source file path.
    pub file: String,
    /// Opaque host symbol name (e.g. `"faro_engine::check::check_catalog"` or `"IamShowcase.IamService.RotatePasswordAsync"`).
    pub symbol: String,
    /// Optional host error reporting style.
    pub error_style: Option<ErrorStyle>,
    /// Optional `G6` mapping granularity.
    pub granularity: Option<BindingGranularity>,
    /// Optional explicit SQL/entity guard columns overriding automatic non-PK column matching.
    pub guard_columns: Vec<String>,
    /// Optional mapping from `.faro` `logic_err` tag name to host error variant/exception name.
    pub error_map: BTreeMap<String, String>,
    /// Optional `G2` host representation annotations (preserved for forward compatibility).
    pub repr: BTreeMap<String, String>,
}

/// Single host-language test binding linking an invariant, port, or flow to an automated test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestBinding {
    /// Target language identifier (`[a-z0-9_]+`).
    pub lang: String,
    /// Repo-root-relative forward-slash test file path.
    pub file: String,
    /// Host test function/method symbol name.
    pub symbol: String,
    /// Optional linked `faro_packet` scenario ID (`"S1"`, ...).
    pub scenario: Option<String>,
}

/// Parsed sidecar binding entry keyed by canonical `.faro` FQN (`ir`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingEntry {
    /// Canonical `.faro` element FQN (e.g. `"App::Security::Iam::iam_service.rotate_password"`).
    pub ir: String,
    /// Declared or catalog-inferred target kind.
    pub kind: Option<BindingTargetKind>,
    /// Bound host implementations (`G6` many-to-many).
    pub impls: Vec<BindingImpl>,
    /// Bound host automated tests (`bind > 0`).
    pub tests: Vec<TestBinding>,
    /// Relative filename under `.faro/bindings/` where this entry was declared.
    pub source_file: String,
}

/// Deterministic binding coverage counts for a catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BindingCoverage {
    /// Distinct catalog ports with at least one bound implementation.
    pub bound_ports: usize,
    /// Total ports declared in the expanded catalog.
    pub total_ports: usize,
    /// Distinct flow-enforced invariants with at least one bound test.
    pub bound_invariants: usize,
    /// Total flow-enforced invariants (matching `E3` vacuity scope).
    pub total_invariants: usize,
    /// Declared catalog invariants not enforced by any flow.
    pub design_only_invariants: usize,
    /// Total `tests:` entries across all valid bindings.
    pub bound_tests: usize,
}

/// Compact structural binding summary attached to [`crate::check::FullProofReport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingReport {
    /// Sorted list of loaded `.faro/bindings/*.yaml` relative paths.
    pub files: Vec<String>,
    /// Deterministic binding coverage counts.
    pub coverage: BindingCoverage,
}

/// Collection of all parsed sidecar bindings and validation diagnostics for a catalog.
#[derive(Debug, Clone, Default)]
pub struct BindingSet {
    /// Sorted list of loaded binding filenames (relative to `.faro/bindings/`).
    pub files: Vec<String>,
    /// Entries keyed deterministically by canonical `.faro` `ir` FQN.
    pub entries: BTreeMap<String, BindingEntry>,
    /// All YAML syntax, schema, path, duplicate, and catalog-resolution diagnostics.
    pub diagnostics: Vec<(String, Diagnostic)>,
}

impl BindingSet {
    /// Returns `true` when zero `Severity::Error` diagnostics were recorded.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        !self
            .diagnostics
            .iter()
            .any(|(_, d)| d.severity == Severity::Error)
    }

    /// Returns `true` when no binding files were discovered and no diagnostics were emitted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.entries.is_empty() && self.diagnostics.is_empty()
    }
}

/// Loads all `.yaml` / `.yml` files from `<catalog_dir>/.faro/bindings/` deterministically.
///
/// Returns an empty [`BindingSet`] when `catalog` has no `catalog_dir` or `.faro/bindings/` does
/// not exist. Symlinks escaping canonical `catalog_dir` fail closed with `E_BINDING_INVALID_PATH`.
#[must_use]
pub fn load_catalog_bindings(catalog: &Catalog) -> BindingSet {
    let Some(cat_dir) = catalog.catalog_dir.as_deref() else {
        return BindingSet::default();
    };
    load_bindings_from_dir(cat_dir)
}

/// Loads all `.yaml` / `.yml` files under `<catalog_dir>/.faro/bindings/` deterministically.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn load_bindings_from_dir(catalog_dir: &Path) -> BindingSet {
    let bindings_dir = catalog_dir.join(".faro").join("bindings");
    if !bindings_dir.exists() {
        return BindingSet::default();
    }

    let mut set = BindingSet::default();
    let Ok(canon_cat) = fs::canonicalize(catalog_dir) else {
        set.diagnostics.push((
            ".faro/bindings".to_owned(),
            Diagnostic::error(
                "E_BINDING_INVALID_PATH",
                Span::new(0, 0),
                format!(
                    "failed to canonicalize catalog dir `{}`",
                    catalog_dir.display()
                ),
            ),
        ));
        return set;
    };
    let Ok(canon_bindings) = fs::canonicalize(&bindings_dir) else {
        set.diagnostics.push((
            ".faro/bindings".to_owned(),
            Diagnostic::error(
                "E_BINDING_INVALID_PATH",
                Span::new(0, 0),
                "failed to canonicalize `.faro/bindings`",
            ),
        ));
        return set;
    };
    if !canon_bindings.starts_with(&canon_cat) {
        set.diagnostics.push((
            ".faro/bindings".to_owned(),
            Diagnostic::error(
                "E_BINDING_INVALID_PATH",
                Span::new(0, 0),
                "`.faro/bindings` symlink escapes catalog directory",
            ),
        ));
        return set;
    }

    let mut yaml_paths: Vec<PathBuf> = Vec::new();
    let mut visited_dirs: BTreeSet<PathBuf> = BTreeSet::new();
    visited_dirs.insert(canon_bindings.clone());
    collect_yaml_files(
        &bindings_dir,
        &canon_bindings,
        &mut visited_dirs,
        &mut yaml_paths,
        &mut set.diagnostics,
    );
    yaml_paths.sort();

    for abs_path in yaml_paths {
        let rel = abs_path.strip_prefix(&bindings_dir).ok().map_or_else(
            || abs_path.display().to_string(),
            |p| {
                p.components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/")
            },
        );
        let display_file = format!(".faro/bindings/{rel}");
        set.files.push(rel);

        let src = match fs::read_to_string(&abs_path) {
            Ok(s) => s,
            Err(e) => {
                set.diagnostics.push((
                    display_file,
                    Diagnostic::error(
                        "E_BINDING_YAML_SYNTAX",
                        Span::new(0, 0),
                        format!("failed to read binding file: {e}"),
                    ),
                ));
                continue;
            }
        };

        let parsed = match parse_yaml_subset(&src) {
            Ok(v) => v,
            Err(err) => {
                set.diagnostics.push((
                    display_file,
                    Diagnostic::error("E_BINDING_YAML_SYNTAX", Span::new(0, 0), err.to_string()),
                ));
                continue;
            }
        };

        let mut file_entries = Vec::new();
        schema::decode_binding_document(
            &display_file,
            &parsed,
            &mut file_entries,
            &mut set.diagnostics,
        );
        for entry in file_entries {
            if let Some(prev) = set.entries.get(&entry.ir) {
                set.diagnostics.push((
                    entry.source_file.clone(),
                    Diagnostic::error(
                        "E_BINDING_DUPLICATE_ENTRY",
                        Span::new(0, 0),
                        format!(
                            "duplicate binding entry for `{}` (already declared in `{}`)",
                            entry.ir, prev.source_file
                        ),
                    ),
                ));
            } else {
                set.entries.insert(entry.ir.clone(), entry);
            }
        }
    }

    set
}

fn collect_yaml_files(
    dir: &Path,
    canon_bindings: &Path,
    visited_dirs: &mut BTreeSet<PathBuf>,
    out: &mut Vec<PathBuf>,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) {
    let entries = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => {
            diagnostics.push((
                ".faro/bindings".to_owned(),
                Diagnostic::error(
                    "E_BINDING_INVALID_PATH",
                    Span::new(0, 0),
                    format!("failed to read bindings directory: {e}"),
                ),
            ));
            return;
        }
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    children.sort();
    for path in children {
        let Ok(canon) = fs::canonicalize(&path) else {
            diagnostics.push((
                ".faro/bindings".to_owned(),
                Diagnostic::error(
                    "E_BINDING_INVALID_PATH",
                    Span::new(0, 0),
                    format!("broken symlink or unreadable entry `{}`", path.display()),
                ),
            ));
            continue;
        };
        if !canon.starts_with(canon_bindings) {
            diagnostics.push((
                ".faro/bindings".to_owned(),
                Diagnostic::error(
                    "E_BINDING_INVALID_PATH",
                    Span::new(0, 0),
                    format!(
                        "binding path `{}` escapes `.faro/bindings` directory",
                        path.file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("<entry>")
                    ),
                ),
            ));
            continue;
        }
        if canon.is_dir() {
            if !visited_dirs.insert(canon) {
                diagnostics.push((
                    ".faro/bindings".to_owned(),
                    Diagnostic::error(
                        "E_BINDING_INVALID_PATH",
                        Span::new(0, 0),
                        format!(
                            "cyclic symlink detected under `.faro/bindings`: `{}`",
                            path.file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("<entry>")
                        ),
                    ),
                ));
                continue;
            }
            collect_yaml_files(&path, canon_bindings, visited_dirs, out, diagnostics);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("yaml" | "yml")
        ) {
            out.push(path);
        }
    }
}

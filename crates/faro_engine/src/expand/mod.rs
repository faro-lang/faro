//! Built-in deterministic library expanders (`std::props`, `std::patterns`, `std::bus::message!`,
//! `std::http::webhook!`) with `OriginSpan` provenance and `M1`–`M6` post-expansion validation.

mod file;
mod macro_validate;
mod macros;
mod patterns;

use std::collections::BTreeMap;

use crate::catalog::{Catalog, CatalogFile};
use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{Path, TopEntryKind};

use file::FileExpander;
pub use macro_validate::validate_m1_assumptions;

/// Allowed attribute keys for `std::bus::message!` (`01` §6.2 `LibrarySignature`).
pub const BUS_MESSAGE_ATTRS: &[&str] = &[
    "delivery",
    "ordering",
    "max_attempts",
    "dlq",
    "partition",
    "terminal",
    "assumes",
];

/// Allowed attribute keys for `std::http::webhook!` (`01` §6.2, `02` §4.3 `LibrarySignature`).
pub const HTTP_WEBHOOK_ATTRS: &[&str] = &[
    "signature",
    "replay_window_ms",
    "dedup_key",
    "partition",
    "assumes",
];

/// Expected value shape for a macro header attribute in a [`LibrarySignature`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryAttrKind {
    /// One of a fixed set of bare keyword identifiers (e.g. `at_least_once`, `hmac_sha256`).
    Keyword(&'static [&'static str]),
    /// Bounded non-negative integer literal in the inclusive range `[min, max]`.
    IntRange {
        /// Inclusive lower bound.
        min: u64,
        /// Inclusive upper bound.
        max: u64,
    },
    /// Boolean literal (`true` | `false`).
    Bool,
    /// Single-segment untagged field/word reference (e.g. `payload.id`, `order_id`).
    FieldRef,
    /// Single catalog symbol path reference (e.g. `dlq: TelemetryDlq`).
    SymbolRef,
    /// Path or list of catalog symbol path references (e.g. `assumes: [A_1, A_2]`).
    SymbolRefList,
}

/// Expected kind for a macro `{ ... }` body item in a [`LibrarySignature`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryBodyKind {
    /// `description "..."` (`MacroBodyItem::Description`).
    Description,
    /// `name: TypeExpr` (`MacroBodyItem::Field`).
    TypeField,
}

/// Static descriptor for one macro header attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibraryParamSpec {
    /// Attribute key name in macro header position (e.g. `"signature"`, `"assumes"`).
    pub name: &'static str,
    /// Expected AST value shape for this attribute.
    pub kind: LibraryAttrKind,
    /// Whether omitting this attribute emits a diagnostic (`missing_code`).
    pub required: bool,
    /// Diagnostic code emitted when a required attribute is omitted (or when a
    /// `SymbolRefList` carrying `"E_LIB_HIDDEN_ASSUMPTION"` is empty).
    pub missing_code: &'static str,
}

/// Static descriptor for one macro `{ ... }` body field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibraryBodyFieldSpec {
    /// Body item name (e.g. `"description"`, `"payload"`).
    pub name: &'static str,
    /// Expected body item kind.
    pub kind: LibraryBodyKind,
    /// Whether omitting this body item emits `E_ATTR_TYPE`.
    pub required: bool,
}

/// Static, pure descriptor for a built-in library macro (`01` §6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibrarySignature {
    /// Canonical library rule path (e.g. `"std::bus::message"`, `"std::http::webhook"`).
    pub path: &'static str,
    /// Ordered slice of allowed header attribute names for diagnostics and slice hints.
    pub attr_names: &'static [&'static str],
    /// Header attribute specifications in declaration order.
    pub params: &'static [LibraryParamSpec],
    /// `{ ... }` body field specifications in declaration order.
    pub body_fields: &'static [LibraryBodyFieldSpec],
}

const BUS_MESSAGE_SIG: LibrarySignature = LibrarySignature {
    path: "std::bus::message",
    attr_names: BUS_MESSAGE_ATTRS,
    params: &[
        LibraryParamSpec {
            name: "delivery",
            kind: LibraryAttrKind::Keyword(&["at_least_once", "at_most_once"]),
            required: false,
            missing_code: "E_ATTR_TYPE",
        },
        LibraryParamSpec {
            name: "ordering",
            kind: LibraryAttrKind::Keyword(&["unordered", "partition_fifo"]),
            required: false,
            missing_code: "E_ATTR_TYPE",
        },
        LibraryParamSpec {
            name: "max_attempts",
            kind: LibraryAttrKind::IntRange { min: 1, max: 16 },
            required: false,
            missing_code: "E_ATTR_TYPE",
        },
        LibraryParamSpec {
            name: "dlq",
            kind: LibraryAttrKind::SymbolRef,
            required: false,
            missing_code: "E_ATTR_TYPE",
        },
        LibraryParamSpec {
            name: "partition",
            kind: LibraryAttrKind::FieldRef,
            required: false,
            missing_code: "E_ATTR_TYPE",
        },
        LibraryParamSpec {
            name: "terminal",
            kind: LibraryAttrKind::Bool,
            required: false,
            missing_code: "E_ATTR_TYPE",
        },
        LibraryParamSpec {
            name: "assumes",
            kind: LibraryAttrKind::SymbolRefList,
            required: true,
            missing_code: "E_LIB_HIDDEN_ASSUMPTION",
        },
    ],
    body_fields: &[
        LibraryBodyFieldSpec {
            name: "description",
            kind: LibraryBodyKind::Description,
            required: false,
        },
        LibraryBodyFieldSpec {
            name: "payload",
            kind: LibraryBodyKind::TypeField,
            required: false,
        },
    ],
};

const HTTP_WEBHOOK_SIG: LibrarySignature = LibrarySignature {
    path: "std::http::webhook",
    attr_names: HTTP_WEBHOOK_ATTRS,
    params: &[
        LibraryParamSpec {
            name: "signature",
            kind: LibraryAttrKind::Keyword(&["hmac_sha256", "ed25519", "none"]),
            required: true,
            missing_code: "E_ATTR_TYPE",
        },
        LibraryParamSpec {
            name: "replay_window_ms",
            kind: LibraryAttrKind::IntRange {
                min: 1,
                max: 86_400_000,
            },
            required: false,
            missing_code: "E_ATTR_TYPE",
        },
        LibraryParamSpec {
            name: "dedup_key",
            kind: LibraryAttrKind::FieldRef,
            required: false,
            missing_code: "E_ATTR_TYPE",
        },
        LibraryParamSpec {
            name: "partition",
            kind: LibraryAttrKind::FieldRef,
            required: false,
            missing_code: "E_ATTR_TYPE",
        },
        LibraryParamSpec {
            name: "assumes",
            kind: LibraryAttrKind::SymbolRefList,
            required: true,
            missing_code: "E_LIB_HIDDEN_ASSUMPTION",
        },
    ],
    body_fields: &[
        LibraryBodyFieldSpec {
            name: "description",
            kind: LibraryBodyKind::Description,
            required: false,
        },
        LibraryBodyFieldSpec {
            name: "payload",
            kind: LibraryBodyKind::TypeField,
            required: true,
        },
    ],
};

/// Returns the static [`LibrarySignature`] for a canonical built-in macro rule, if known.
#[must_use]
pub fn library_signature(library_rule: &str) -> Option<&'static LibrarySignature> {
    match library_rule {
        "std::bus::message" => Some(&BUS_MESSAGE_SIG),
        "std::http::webhook" => Some(&HTTP_WEBHOOK_SIG),
        _ => None,
    }
}

/// Maps a top-level macro call path to its canonical built-in library rule, if known.
#[must_use]
pub fn macro_library_rule(path: &Path) -> Option<&'static str> {
    let segs: Vec<&str> = path.segments.iter().map(String::as_str).collect();
    match segs.as_slice() {
        ["message"] | ["std", "bus", "message"] => Some("std::bus::message"),
        ["webhook"] | ["std", "http", "webhook"] => Some("std::http::webhook"),
        _ => None,
    }
}

/// Returns the declared attribute keys for a built-in library macro rule, if known.
#[must_use]
pub fn known_macro_attrs(library_rule: &str) -> Option<&'static [&'static str]> {
    library_signature(library_rule).map(|s| s.attr_names)
}

/// Provenance tracking which library callsite synthesized a Core Kernel node (`E_PATTERN_OWNED`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginSpan {
    pub namespace: String,
    pub rel_path: String,
    pub callsite_name: String,
    pub callsite_span: Span,
    pub library_rule: &'static str,
}

/// Output of expanding all built-in library constructs across a [`Catalog`].
#[derive(Debug, Clone)]
pub struct ExpandedCatalog {
    pub catalog: Catalog,
    /// Maps `"Namespace::SynthesizedName"` → originating macro callsite.
    pub origins: BTreeMap<String, OriginSpan>,
    pub diagnostics: Vec<(String, Diagnostic)>,
}

/// Expands all `std::props`, `std::patterns`, `std::bus::message!`, and `std::http::webhook!` constructs across `catalog`.
#[must_use]
pub fn expand_catalog(catalog: &Catalog) -> ExpandedCatalog {
    let mut expanded_files = BTreeMap::new();
    let mut origins = BTreeMap::new();
    let mut diagnostics = catalog.diagnostics.clone();

    let mut all_schema_datastores: BTreeMap<(String, String), Path> = BTreeMap::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Schema(schema) = &entry.kind
                && let Some(ds) = &schema.datastore
            {
                all_schema_datastores.insert((ns.clone(), schema.name.clone()), ds.clone());
            }
        }
    }

    for (ns, cf) in &catalog.files {
        let mut ctx = FileExpander::new(ns, &cf.rel_path, &cf.file, &all_schema_datastores);
        let new_file = ctx.expand_file(&cf.file);
        origins.extend(ctx.origins);
        for d in ctx.diagnostics {
            diagnostics.push((cf.rel_path.clone(), d));
        }
        expanded_files.insert(
            ns.clone(),
            CatalogFile {
                rel_path: cf.rel_path.clone(),
                abs_path: cf.abs_path.clone(),
                namespace: cf.namespace.clone(),
                source: cf.source.clone(),
                source_map: cf.source_map.clone(),
                file: new_file,
            },
        );
    }

    ExpandedCatalog {
        catalog: Catalog {
            manifest: catalog.manifest.clone(),
            catalog_dir: catalog.catalog_dir.clone(),
            root_dir: catalog.root_dir.clone(),
            files: expanded_files,
            diagnostics: diagnostics.clone(),
            diagnostic_source_maps: catalog.diagnostic_source_maps.clone(),
            diagnostic_sources: catalog.diagnostic_sources.clone(),
            diagnostic_abs_paths: catalog.diagnostic_abs_paths.clone(),
        },
        origins,
        diagnostics,
    }
}

//! Built-in deterministic `.faro` v0.2 library expanders (`std::*`).
//!
//! Lowers `std::props`, `std::patterns`, `std::bus::message`, and `std::http::webhook` with
//! generic `@Path` / `OriginSpan` provenance and forward-compatible user-namespace `use` hooks.

pub mod file;
pub mod macro_validate;
pub mod macros;
pub mod macros_bus;
pub mod patterns;
pub mod port_attrs;

use std::collections::BTreeMap;

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{Path, TopEntryKind};

use crate::catalog::{Catalog, CatalogFile};
use file::FileExpander;

/// Allowed attribute keys for `std::bus::message` (`03` §7.1).
pub const BUS_MESSAGE_ATTRS: &[&str] = &[
    "delivery",
    "ordering",
    "max_attempts",
    "dlq",
    "per",
    "terminal",
    "relaxed_by",
];

/// Allowed attribute keys for `std::http::webhook` (`03` §7.1).
pub const HTTP_WEBHOOK_ATTRS: &[&str] = &[
    "signature",
    "replay_window_ms",
    "dedup_key",
    "per",
    "relaxed_by",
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
    /// Field path reference (e.g. `payload.order_id`, `global`, `db.s.col`).
    FieldRef,
    /// Single catalog symbol path reference (e.g. `dlq: TelemetryDlq`).
    SymbolRef,
    /// Path or list of catalog symbol path references (e.g. `relaxed_by: [a, b]`).
    SymbolRefList,
}

/// Expected kind for a macro `{ ... }` body item in a [`LibrarySignature`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryBodyKind {
    /// `name: TypeExpr` (`MacroBodyKind::Field`).
    TypeField,
}

/// Static descriptor for one macro header attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibraryParamSpec {
    /// Attribute key name in macro header position.
    pub name: &'static str,
    /// Expected AST value shape for this attribute.
    pub kind: LibraryAttrKind,
    /// Whether omitting this attribute emits a diagnostic (`missing_code`).
    pub required: bool,
    /// Diagnostic code emitted when a required attribute is omitted or empty.
    pub missing_code: &'static str,
}

/// Static descriptor for one macro `{ ... }` body field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibraryBodyFieldSpec {
    /// Body field name (e.g. `"payload"`).
    pub name: &'static str,
    /// Expected body item kind.
    pub kind: LibraryBodyKind,
    /// Whether omitting this body field emits `E_ATTR_TYPE`.
    pub required: bool,
}

/// Static, pure descriptor for a built-in `v0.2` generator macro (`03` §7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibrarySignature {
    /// Canonical library rule path (e.g. `"std::bus::message"`, `"std::http::webhook"`).
    pub path: &'static str,
    /// Ordered slice of allowed header attribute names.
    pub attr_names: &'static [&'static str],
    /// Header attribute specifications in declaration order.
    pub params: &'static [LibraryParamSpec],
    /// `{ ... }` body field specifications in declaration order.
    pub body_fields: &'static [LibraryBodyFieldSpec],
}

/// Built-in signature for `@message` (`std::bus::message`).
pub const BUS_MESSAGE_SIG: LibrarySignature = LibrarySignature {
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
            name: "per",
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
            name: "relaxed_by",
            kind: LibraryAttrKind::SymbolRefList,
            required: true,
            missing_code: "E_LIB_HIDDEN_ASSUMPTION",
        },
    ],
    body_fields: &[LibraryBodyFieldSpec {
        name: "payload",
        kind: LibraryBodyKind::TypeField,
        required: false,
    }],
};

/// Built-in signature for `@webhook` (`std::http::webhook`).
pub const HTTP_WEBHOOK_SIG: LibrarySignature = LibrarySignature {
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
            name: "per",
            kind: LibraryAttrKind::FieldRef,
            required: false,
            missing_code: "E_ATTR_TYPE",
        },
        LibraryParamSpec {
            name: "relaxed_by",
            kind: LibraryAttrKind::SymbolRefList,
            required: true,
            missing_code: "E_LIB_HIDDEN_ASSUMPTION",
        },
    ],
    body_fields: &[LibraryBodyFieldSpec {
        name: "payload",
        kind: LibraryBodyKind::TypeField,
        required: true,
    }],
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

/// Maps a resolved generator macro path to its canonical built-in library rule, if known.
#[must_use]
pub fn macro_library_rule(segments: &[String]) -> Option<&'static str> {
    let segs: Vec<&str> = segments.iter().map(String::as_str).collect();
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
    /// Namespace containing the macro/pattern callsite.
    pub namespace: String,
    /// Relative file path containing the callsite.
    pub rel_path: String,
    /// Human-readable callsite identifier (e.g. `PspSettlementWebhook`, `dedup_ledger.claim_delivery`).
    pub callsite_name: String,
    /// Exact byte span of the callsite.
    pub callsite_span: Span,
    /// Canonical library rule path (generic `String` for future user-defined macros, `03` §7.2).
    pub library_rule: String,
}

/// Output of expanding all built-in library constructs across a `v0.2` [`Catalog`].
#[derive(Debug, Clone)]
pub struct ExpandedCatalog {
    /// Catalog with all built-in macros and patterns lowered onto Core Kernel `v0.2` AST.
    pub catalog: Catalog,
    /// Maps `"Namespace::SynthesizedName"` → originating callsite provenance.
    pub origins: BTreeMap<String, OriginSpan>,
    /// Combined parse, catalog-load, and expansion diagnostics.
    pub diagnostics: Vec<(String, Diagnostic)>,
}

/// Expands all `std::props`, `std::patterns`, `std::bus::message`, and `std::http::webhook`
/// constructs across `catalog`.
#[must_use]
pub fn expand_catalog(catalog: &Catalog) -> ExpandedCatalog {
    let mut expanded_files = BTreeMap::new();
    let mut origins = BTreeMap::new();
    let mut diagnostics = catalog.diagnostics.clone();

    // Index all nested schemas `(ns, "db.schema") -> Path(db)` across the catalog.
    let mut all_schema_datastores: BTreeMap<(String, String), Path> = BTreeMap::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Datastore(ds) = &entry.kind {
                for schema in &ds.schemas {
                    all_schema_datastores.insert(
                        (ns.clone(), format!("{}.{}", ds.name, schema.name)),
                        Path {
                            segments: vec![ds.name.clone()],
                        },
                    );
                }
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

/// Exact invocation families. The candidate never selects a standard rule
/// from a suffix or a user namespace.
#[cfg(feature = "m9-stage")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Hook {
    /// Built-in generators.
    Generator(&'static str),
    /// Port decorator.
    Decorator(&'static str),
    /// Machine pattern.
    Machine(&'static str),
    /// Invariant or precondition pattern.
    Property(&'static str),
}

/// Resolve only full paths. Explicit short names are checked in the source graph.
#[cfg(feature = "m9-stage")]
pub(crate) fn registered_hook(path: &[String]) -> Option<Hook> {
    let [std, family, name] = path else {
        return None;
    };
    if std != "std" {
        return None;
    }
    Some(match (family.as_str(), name.as_str()) {
        ("patterns", "tx_rw") => Hook::Decorator("tx_rw"),
        ("patterns", "tx_ro") => Hook::Decorator("tx_ro"),
        ("patterns", "idempotent_external") => Hook::Decorator("idempotent_external"),
        ("patterns", "reconcile_outbox") => Hook::Decorator("reconcile_outbox"),
        ("patterns", "two_phase_lease") => Hook::Machine("two_phase_lease"),
        ("props", "no_active_obligations") => Hook::Property("no_active_obligations"),
        ("props", "bounded_counter") => Hook::Property("bounded_counter"),
        ("props", "require_states") => Hook::Property("require_states"),
        ("props", "conservation_table") => Hook::Property("conservation_table"),
        _ => Hook::Generator(macro_library_rule(path)?),
    })
}

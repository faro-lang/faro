//! Lexical trigger scanners, block-context detection, and static keyword/type/attribute tables
//! for `.faro` v0.2 completion.

use std::collections::BTreeMap;

use faro_syntax::syntax::lexer::lex;
use faro_syntax::syntax::token::{Token, TokenKind};

use crate::check::e0_resolve::SymbolKind;

use super::super::workspace::OpenDocument;
use super::super::{CompletionItem, CompletionKind, MAX_COMPLETIONS};

pub(super) const MACRO_DECORATORS: &[(&str, &str)] = &[
    (
        "@idempotent_external",
        "Idempotent external side-effect port macro",
    ),
    ("@message", "Async message bus topic & consumer macro"),
    ("@reconcile_outbox", "Outbox reconciliation port macro"),
    ("@tx_ro", "Read-only database transaction port macro"),
    ("@tx_rw", "Read-write database transaction port macro"),
    ("@webhook", "Verified HTTP webhook ingress macro"),
];

pub(super) const BRACKET_ATTRS: &[(&str, &str)] = &[
    ("pk", "Primary key column"),
    ("unique", "Unique key column"),
    ("auto_increment", "Identity / auto-increment column"),
    ("deferrable", "Deferrable foreign key constraint"),
    ("writable_by_components", "Schema write allowlist"),
    ("commit_outcome", "Datastore commit uncertainty model"),
    ("reads", "Schemas read by this port"),
    ("writes", "Schemas written by this port"),
    ("external", "External side-effect targets"),
    ("effects", "Port side-effect declarations"),
    ("acquires", "Locks acquired by this port"),
    ("releases", "Locks released by this port"),
    ("atomic", "Atomicity mode (db_txn, lock, single_writer)"),
    ("idempotent", "Idempotency guarantee"),
    ("idempotent_by", "Idempotency key parameters"),
    ("relaxed_by", "Named relaxation opt-outs"),
    (
        "without_relaxations",
        "Exclude inherited namespace relaxations",
    ),
    ("pure", "Side-effect-free pure port"),
    ("nondet", "Nondeterministic port"),
    ("compensation", "Compensating action port"),
    ("deps", "Synchronous component dependencies"),
    ("async_deps", "Asynchronous component dependencies"),
    ("initial", "Initial state of a state machine"),
    ("stored_in", "Backing datastore schema column"),
    ("enforces", "Invariants enforced by this flow"),
    ("invokes", "Flow invoked by this event source"),
    ("on_error", "Source error handling policy"),
    ("rank", "Lock acquisition rank"),
    ("scope", "Obligation scope (flow | partition)"),
    ("allow_open_on_err", "Allow escalation obligation on error"),
    ("unless_relaxed_by", "Inhibit transition under relaxation"),
    ("per", "Flow concurrency partition key"),
    ("conflicts", "Flow concurrency conflict groups"),
    ("max_actors", "Bounded concurrency actor count"),
    ("crash_model", "Actor crash model"),
    ("liveness", "Flow liveness requirement"),
];

pub(super) const STD_LIBRARIES: &[(&str, &str)] = &[
    ("std::props", "Standard safety & liveness invariant helpers"),
    (
        "std::patterns",
        "Standard state machine & port pattern expanders",
    ),
    ("std::bus", "Standard async message bus macros"),
    ("std::http", "Standard HTTP webhook ingress macros"),
];

pub(super) const STD_LIB_ITEMS: &[(&str, &[(&str, &str)])] = &[
    (
        "std::props",
        &[
            ("bounded_counter", "Counter stays within inclusive range"),
            ("conservation_table", "Maps machine state to counter value"),
            (
                "no_active_obligations",
                "Requires all listed obligations discharged",
            ),
            ("require_states", "Requires machine state membership"),
        ],
    ),
    (
        "std::patterns",
        &[
            ("two_phase_lease", "Two-phase lease state machine pattern"),
            ("tx_ro", "Read-only database transaction port pattern"),
            ("tx_rw", "Read-write database transaction port pattern"),
            (
                "idempotent_external",
                "Idempotent external side-effect port pattern",
            ),
            ("reconcile_outbox", "Outbox reconciliation port pattern"),
        ],
    ),
    (
        "std::bus",
        &[("message", "Async message bus topic & consumer macro")],
    ),
    (
        "std::http",
        &[("webhook", "Verified HTTP webhook ingress macro")],
    ),
];

pub(super) const BUILTIN_TYPE_LIST: &[(&str, &str)] = &[
    ("Uuid", "Native UUID primary key / identifier type"),
    ("Int", "Bounded integer type, e.g. Int(1..)"),
    ("Text", "Bounded string type, e.g. Text(1..128, bytes)"),
    ("Bool", "Boolean literal type"),
    ("void", "Empty void return type"),
    ("Decimal", "Fixed-precision decimal with rounding mode"),
    ("Bytes", "Bounded binary payload, e.g. Bytes(1..65536)"),
    ("Instant", "Timestamp in ms or us, e.g. Instant(ms)"),
    (
        "Enum",
        "Closed tag enumeration, e.g. Enum['Open', 'Closed']",
    ),
    ("Id", "Opaque primary-key identifier, e.g. Id<db.orders>"),
    (
        "Row",
        "Full row projection of a schema, e.g. Row<db.orders>",
    ),
    ("Pick", "Subset projection of schema columns"),
    ("Fk", "Typed foreign-key column, e.g. Fk<db.orders(id)>"),
    ("Option", "Optional wrapper type (canonical form T?)"),
    ("List", "Bounded homogeneous list, e.g. List<T>(0..64)"),
    ("Map", "Bounded key-value map, e.g. Map<K, V>(0..64)"),
];

pub(super) const TOP_KEYWORDS: &[&str] = &[
    "namespace",
    "import",
    "use",
    "pub",
    "internal",
    "relaxations",
    "datastore",
    "struct",
    "type",
    "extern",
    "lock",
    "obligation",
    "source",
    "invariant",
    "machine",
    "component",
    "flow",
];

pub(super) const DATASTORE_KEYWORDS: &[&str] = &["pub", "internal", "schema"];

pub(super) const SCHEMA_KEYWORDS: &[&str] = &["pk", "unique", "fk"];

pub(super) const COMP_KEYWORDS: &[&str] = &["pub", "internal", "port", "machine"];

pub(super) const PORT_KEYWORDS: &[&str] = &["requires", "returns", "ensures"];

pub(super) const RETURNS_KEYWORDS: &[&str] = &[
    "ok",
    "logic_err",
    "env_err",
    "when",
    "creates",
    "discharges",
    "discharges_if_active",
    "transforms",
];

pub(super) const FLOW_KEYWORDS: &[&str] = &[
    "concurrency",
    "steps",
    "compensate",
    "transaction",
    "lock",
    "let",
    "retry",
    "catch",
    "rethrow",
    "goto",
    "return",
    "if",
    "else",
];

pub(super) const MACHINE_KEYWORDS: &[&str] =
    &["counter", "on", "when", "uncertain", "timer", "self"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BlockContext {
    TopLevel,
    Datastore,
    Schema,
    Component,
    Port,
    Returns,
    Flow,
    Machine,
    MacroHeader(&'static str),
    Other,
}

pub(super) fn detect_current_namespace(doc: &OpenDocument, prefix_src: &str) -> Option<String> {
    if let Some((_, _, file)) = &doc.last_good {
        return Some(file.namespace.segments.join("::"));
    }
    for line in prefix_src.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("namespace ") {
            let ns = rest.split_whitespace().next()?;
            if !ns.is_empty() {
                return Some(ns.to_owned());
            }
        }
    }
    None
}

pub(super) fn scan_at_prefix(prefix_src: &str) -> Option<(usize, &str)> {
    let bytes = prefix_src.as_bytes();
    let mut i = bytes.len();
    while i > 0 && is_ident_byte(bytes[i - 1]) {
        i -= 1;
    }
    if i > 0 && bytes[i - 1] == b'@' {
        return Some((i - 1, &prefix_src[i - 1..]));
    }
    None
}

/// Detects completion inside a `[...]` prefix bracket attribute key slot.
pub(super) fn scan_bracket_attr_key(prefix_src: &str) -> Option<(usize, &str)> {
    let bytes = prefix_src.as_bytes();
    let mut i = bytes.len();
    while i > 0 && is_ident_byte(bytes[i - 1]) {
        i -= 1;
    }
    let word_start = i;
    while i > 0 && bytes[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    if i == 0 || !matches!(bytes[i - 1], b'[' | b',') {
        return None;
    }
    // Verify an unclosed `[` exists on the current bracket group.
    let mut depth = 0i32;
    let mut open_pos = None;
    for (idx, &b) in bytes[..i].iter().enumerate().rev() {
        match b {
            b']' => depth += 1,
            b'[' => {
                if depth == 0 {
                    open_pos = Some(idx);
                    break;
                }
                depth -= 1;
            }
            b'{' | b'}' => break,
            _ => {}
        }
    }
    open_pos?;
    // Ensure we are not inside a value list like `[reads: [db.s, ` by rejecting if a `:` precedes
    // between `open_pos` and the current slot without an intervening `,` at top level.
    let inside = &prefix_src[open_pos? + 1..i];
    let mut paren = 0i32;
    let mut inner_brack = 0i32;
    let mut saw_colon = false;
    for &b in inside.as_bytes() {
        match b {
            b'(' => paren += 1,
            b')' => paren -= 1,
            b'[' => inner_brack += 1,
            b']' => inner_brack -= 1,
            b':' if paren == 0 && inner_brack == 0 => saw_colon = true,
            b',' if paren == 0 && inner_brack == 0 => saw_colon = false,
            _ => {}
        }
    }
    if saw_colon || inner_brack > 0 || paren > 0 {
        return None;
    }
    Some((word_start, &prefix_src[word_start..]))
}

pub(super) fn scan_tag_trigger(prefix_src: &str) -> Option<(usize, &str)> {
    let bytes = prefix_src.as_bytes();
    let mut i = bytes.len();
    while i > 0 && (is_ident_byte(bytes[i - 1]) || bytes[i - 1] == b'-' || bytes[i - 1] == b'.') {
        i -= 1;
    }
    if i > 0 && bytes[i - 1] == b'\'' {
        let quote_pos = i - 1;
        return Some((quote_pos, &prefix_src[quote_pos..]));
    }
    None
}

pub(super) fn scan_import_line(prefix_src: &str) -> Option<(&'static str, String, String)> {
    let raw_line = prefix_src
        .rsplit('\n')
        .next()
        .unwrap_or(prefix_src)
        .trim_start();
    let line = strip_optional_vis_prefix(raw_line);
    let (mode, rest) = if let Some(r) = line.strip_prefix("import ") {
        ("import", r.trim_start())
    } else if let Some(r) = line.strip_prefix("use ") {
        ("use", r.trim_start())
    } else if let Some(r) = line.strip_prefix("namespace ") {
        ("namespace", r.trim_start())
    } else {
        return None;
    };
    if rest.contains(" as ") {
        return None;
    }
    if let Some((before_brace, inside)) = rest.split_once("::{") {
        let partial = inside.rsplit(',').next().unwrap_or("").trim().to_owned();
        return Some((mode, before_brace.trim().to_owned(), partial));
    }
    if let Some((head, tail)) = rest.rsplit_once("::") {
        return Some((mode, head.trim().to_owned(), tail.trim().to_owned()));
    }
    Some((mode, String::new(), rest.to_owned()))
}

fn strip_optional_vis_prefix(line: &str) -> &str {
    if let Some(rest) = line.strip_prefix("pub(") {
        if let Some((_, after)) = rest.split_once(')') {
            return after.trim_start();
        }
    } else if let Some(rest) = line.strip_prefix("pub ") {
        return rest.trim_start();
    }
    line
}

/// Scans dot-chains including `db.partial`, `db.schema.partial`, `comp.partial`, and
/// `Ns::comp.partial`, returning `(lhs_before_last_dot, partial)`.
pub(super) fn scan_dot_chain(prefix_src: &str) -> Option<(String, String)> {
    let bytes = prefix_src.as_bytes();
    let mut i = bytes.len();
    while i > 0 && is_ident_byte(bytes[i - 1]) {
        i -= 1;
    }
    if i == 0 || bytes[i - 1] != b'.' || (i >= 2 && bytes[i - 2] == b'.') {
        return None;
    }
    let partial = prefix_src[i..].to_owned();
    let dot_pos = i - 1;
    let mut j = dot_pos;
    while j > 0 && (is_ident_byte(bytes[j - 1]) || bytes[j - 1] == b':' || bytes[j - 1] == b'.') {
        if bytes[j - 1] == b'.' && j >= 2 && bytes[j - 2] == b'.' {
            break;
        }
        j -= 1;
    }
    let lhs = prefix_src[j..dot_pos].trim_matches([':', '.']);
    if lhs.is_empty() {
        None
    } else {
        Some((lhs.to_owned(), partial))
    }
}

pub(super) fn scan_colon_chain(prefix_src: &str) -> Option<(String, String)> {
    let bytes = prefix_src.as_bytes();
    let mut i = bytes.len();
    while i > 0 && is_ident_byte(bytes[i - 1]) {
        i -= 1;
    }
    if i < 2 || bytes[i - 1] != b':' || bytes[i - 2] != b':' {
        return None;
    }
    let partial = prefix_src[i..].to_owned();
    let mut j = i - 2;
    while j > 0 && (is_ident_byte(bytes[j - 1]) || bytes[j - 1] == b':') {
        j -= 1;
    }
    let qual = prefix_src[j..i - 2].trim_matches(':');
    if qual.is_empty() {
        None
    } else {
        Some((qual.to_owned(), partial))
    }
}

pub(super) fn scan_ident_prefix(prefix_src: &str) -> &str {
    let bytes = prefix_src.as_bytes();
    let mut i = bytes.len();
    while i > 0 && is_ident_byte(bytes[i - 1]) {
        i -= 1;
    }
    &prefix_src[i..]
}

pub(super) fn scan_macro_attr_value_key(prefix_src: &str) -> Option<&str> {
    let before_partial = &prefix_src[..prefix_src.len() - scan_ident_prefix(prefix_src).len()];
    let trimmed = before_partial.trim_end();
    let before_colon = trimmed.strip_suffix(':')?;
    let key = scan_ident_prefix(before_colon.trim_end());
    (!key.is_empty()).then_some(key)
}

pub(super) fn is_type_position(prefix_src: &str) -> bool {
    let before = prefix_src[..prefix_src.len() - scan_ident_prefix(prefix_src).len()].trim_end();
    before.ends_with(':')
        || before.ends_with("->")
        || before.ends_with('<')
        || before.ends_with("distinct")
        || before.ends_with('=')
}

pub(super) fn detect_block_context(prefix_src: &str) -> BlockContext {
    let lexed = lex(prefix_src);
    let toks: Vec<&Token> = lexed
        .tokens
        .iter()
        .filter(|t| t.kind != TokenKind::Eof)
        .collect();
    let mut stack: Vec<BlockContext> = Vec::new();
    let mut pending = BlockContext::Other;
    let mut paren_depth = 0usize;
    let mut active_macro: Option<&'static str> = None;

    for tok in &toks {
        match tok.kind {
            TokenKind::KwDatastore => pending = BlockContext::Datastore,
            TokenKind::KwSchema => pending = BlockContext::Schema,
            TokenKind::KwComponent => pending = BlockContext::Component,
            TokenKind::KwPort => pending = BlockContext::Port,
            TokenKind::KwReturns => pending = BlockContext::Returns,
            TokenKind::KwFlow | TokenKind::KwSteps | TokenKind::KwCompensate => {
                pending = BlockContext::Flow;
            }
            TokenKind::KwMachine => pending = BlockContext::Machine,
            TokenKind::AtIdent => {
                active_macro = match tok.text.as_str() {
                    "@message" => Some("std::bus::message"),
                    "@webhook" => Some("std::http::webhook"),
                    _ => None,
                };
            }
            TokenKind::LParen => paren_depth += 1,
            TokenKind::RParen => {
                paren_depth = paren_depth.saturating_sub(1);
                if paren_depth == 0 {
                    active_macro = None;
                }
            }
            TokenKind::LBrace => {
                stack.push(pending);
                pending = BlockContext::Other;
            }
            TokenKind::RBrace => {
                stack.pop();
            }
            _ => {}
        }
    }

    if paren_depth > 0
        && let Some(rule) = active_macro
    {
        return BlockContext::MacroHeader(rule);
    }
    stack.last().copied().unwrap_or(BlockContext::TopLevel)
}

const fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub(super) const fn symbol_to_completion_kind(kind: SymbolKind) -> CompletionKind {
    match kind {
        SymbolKind::NamespaceAlias => CompletionKind::Module,
        SymbolKind::Datastore | SymbolKind::Struct => CompletionKind::Struct,
        SymbolKind::Type => CompletionKind::TypeParameter,
        SymbolKind::Component => CompletionKind::Interface,
        SymbolKind::Machine => CompletionKind::Enum,
        SymbolKind::Flow | SymbolKind::ExternFn => CompletionKind::Method,
        SymbolKind::Relaxation
        | SymbolKind::Lock
        | SymbolKind::Obligation
        | SymbolKind::Source
        | SymbolKind::Invariant => CompletionKind::Variable,
    }
}

pub(super) fn simple_item(
    label: &str,
    kind: CompletionKind,
    detail: Option<String>,
    sort_priority: u8,
) -> CompletionItem {
    CompletionItem {
        label: label.to_owned(),
        kind,
        detail,
        documentation: None,
        insert_text: None,
        text_edit: None,
        sort_priority,
    }
}

pub(super) fn insert_item(items: &mut BTreeMap<String, CompletionItem>, item: CompletionItem) {
    items
        .entry(item.label.clone())
        .and_modify(|existing| {
            if item.sort_priority < existing.sort_priority {
                *existing = item.clone();
            }
        })
        .or_insert(item);
}

pub(super) fn finalize_items(items: BTreeMap<String, CompletionItem>) -> Vec<CompletionItem> {
    let mut out: Vec<CompletionItem> = items.into_values().collect();
    out.sort_by(|a, b| {
        a.sort_priority
            .cmp(&b.sort_priority)
            .then_with(|| a.label.cmp(&b.label))
    });
    out.truncate(MAX_COMPLETIONS);
    out
}

//! Lexical trigger scanners, block-context detection, and static keyword/type tables for
//! `.faro` completion.

use std::collections::BTreeMap;

use crate::check::e0_resolve::SymbolKind;
use crate::syntax::lexer::lex;
use crate::syntax::token::{Token, TokenKind};

use super::super::workspace::OpenDocument;
use super::super::{CompletionItem, CompletionKind, MAX_COMPLETIONS};

pub(super) const BUILTIN_ATTRS: &[(&str, &str)] = &[
    ("@boundary", "Marks a namespace or component boundary"),
    ("@pk", "Primary key column or table constraint"),
    ("@uk", "Unique key column or table constraint"),
    ("@fk", "Foreign key reference to another schema column"),
    (
        "@stutter_on_err",
        "Expands self-loop error transitions on a state machine",
    ),
    ("@no_reentry", "Disallows reentrant entry into a transition"),
    ("@retry_loop", "Models bounded retry transitions"),
    ("@single_writer", "Single-writer serialization attribute"),
    ("@idempotent", "Idempotent port execution metadata"),
];

pub(super) const STD_LIBRARIES: &[(&str, &str)] = &[
    ("std::props", "Standard safety & liveness invariant helpers"),
    ("std::patterns", "Standard state machine pattern expanders"),
    ("std::bus", "Standard async message bus macros"),
    ("std::http", "Standard HTTP webhook ingress macros"),
];

pub(super) const STD_LIB_ITEMS: &[(&str, &[(&str, &str)])] = &[
    (
        "std::props",
        &[
            ("bounded_counter", "Counter stays within inclusive range"),
            (
                "conservation_table",
                "Maps machine state to ghost counter value",
            ),
            (
                "no_active_obligations",
                "Requires all listed obligations discharged",
            ),
        ],
    ),
    (
        "std::patterns",
        &[("stutter_on_err", "Self-loop on port failure outcome")],
    ),
    (
        "std::bus",
        &[("message!", "Async message bus topic & consumer macro")],
    ),
    (
        "std::http",
        &[("webhook!", "Verified HTTP webhook ingress macro")],
    ),
];

pub(super) const BUILTIN_TYPE_LIST: &[(&str, &str)] = &[
    ("Int", "Bounded integer type, e.g. Int(0..100)"),
    ("Text", "Bounded string type, e.g. Text(1..128, bytes)"),
    ("Bool", "Boolean literal type"),
    ("Unit", "Empty unit return type"),
    ("Decimal", "Fixed-precision decimal with rounding mode"),
    ("Bytes", "Bounded binary payload, e.g. Bytes(1..65536)"),
    ("Instant", "Timestamp in ms or us, e.g. Instant(ms)"),
    (
        "Enum",
        "Closed tag enumeration, e.g. Enum['Open', 'Closed']",
    ),
    ("Id", "Opaque primary-key identifier, e.g. Id<orders>"),
    ("Row", "Full row projection of a schema, e.g. Row<orders>"),
    ("Pick", "Subset projection of schema columns"),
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
    "datastore",
    "assumptions",
    "assumption",
    "schema",
    "type",
    "spec",
    "lock",
    "obligation",
    "source",
    "invariant",
    "component",
    "flow",
    "description",
];

pub(super) const COMP_KEYWORDS: &[&str] = &[
    "pub",
    "internal",
    "port",
    "compensation",
    "machine",
    "description",
    "deps",
    "async_deps",
    "modifies",
];

pub(super) const PORT_KEYWORDS: &[&str] = &[
    "fails",
    "env",
    "effects",
    "atomic",
    "idempotent",
    "description",
    "requires",
    "ok_when",
    "ensures_ok",
    "assumes",
    "creates_on_ok",
    "creates_on_fail",
    "creates_on_env",
    "discharges_on_ok",
    "discharges_on_fail",
    "discharges_if_active_on_ok",
    "transforms_on_ok",
];

pub(super) const FLOW_KEYWORDS: &[&str] = &[
    "description",
    "assumes",
    "steps",
    "compensate",
    "concurrency",
    "enforces",
    "hold_locks",
    "when",
    "else",
    "on_fail",
    "on_env",
    "retry",
];

pub(super) const MACHINE_KEYWORDS: &[&str] = &[
    "description",
    "ghost",
    "counter",
    "from",
    "to",
    "via",
    "delta",
    "inhibited_under",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BlockContext {
    TopLevel,
    Component,
    Port,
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

pub(super) fn scan_tag_trigger(prefix_src: &str) -> Option<(usize, &str, Option<String>)> {
    let bytes = prefix_src.as_bytes();
    let mut i = bytes.len();
    while i > 0 && (is_ident_byte(bytes[i - 1]) || bytes[i - 1] == b'-' || bytes[i - 1] == b'.') {
        i -= 1;
    }
    if i > 0 && bytes[i - 1] == b'\'' {
        let quote_pos = i - 1;
        if quote_pos > 0 && bytes[quote_pos - 1] == b'#' {
            let hash_pos = quote_pos - 1;
            let callee = scan_preceding_ref(&prefix_src[..hash_pos]);
            return Some((hash_pos, &prefix_src[hash_pos..], callee));
        }
        return Some((quote_pos, &prefix_src[quote_pos..], None));
    }
    if i == bytes.len() && i > 0 && bytes[i - 1] == b'#' {
        let hash_pos = i - 1;
        let callee = scan_preceding_ref(&prefix_src[..hash_pos]);
        return Some((hash_pos, "#", callee));
    }
    None
}

fn scan_preceding_ref(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut i = bytes.len();
    while i > 0 && (is_ident_byte(bytes[i - 1]) || bytes[i - 1] == b':' || bytes[i - 1] == b'.') {
        i -= 1;
    }
    let slice = &s[i..];
    (!slice.is_empty()).then(|| slice.to_owned())
}

pub(super) fn scan_import_line(prefix_src: &str) -> Option<(&'static str, String, String)> {
    let line = prefix_src
        .rsplit('\n')
        .next()
        .unwrap_or(prefix_src)
        .trim_start();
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
    while j > 0 && (is_ident_byte(bytes[j - 1]) || bytes[j - 1] == b':') {
        j -= 1;
    }
    let lhs = &prefix_src[j..dot_pos];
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

    for (i, tok) in toks.iter().enumerate() {
        match tok.kind {
            TokenKind::KwComponent => pending = BlockContext::Component,
            TokenKind::KwPort => pending = BlockContext::Port,
            TokenKind::KwFlow => pending = BlockContext::Flow,
            TokenKind::KwMachine => pending = BlockContext::Machine,
            TokenKind::Bang => {
                if let Some(prev) = i.checked_sub(1).and_then(|k| toks.get(k)) {
                    active_macro = match prev.text.as_str() {
                        "message" => Some("std::bus::message"),
                        "webhook" => Some("std::http::webhook"),
                        _ => None,
                    };
                }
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
        SymbolKind::Datastore | SymbolKind::Schema => CompletionKind::Struct,
        SymbolKind::Type => CompletionKind::TypeParameter,
        SymbolKind::Component => CompletionKind::Interface,
        SymbolKind::Machine => CompletionKind::Enum,
        SymbolKind::Flow | SymbolKind::SpecFn => CompletionKind::Method,
        SymbolKind::Assumption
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

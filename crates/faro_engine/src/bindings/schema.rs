//! Strict schema decoding from parsed [`crate::json::JsonValue`] into typed [`BindingEntry`] records.

use std::collections::BTreeMap;

use faro_syntax::diag::{Diagnostic, Span};

use crate::json::JsonValue;

use super::{
    BindingEntry, BindingGranularity, BindingImpl, BindingTargetKind, ErrorStyle, TestBinding,
};

/// Returns `true` when `lang` is a valid lowercase identifier (`[a-z0-9_]+`).
#[must_use]
pub fn is_valid_lang_id(lang: &str) -> bool {
    !lang.is_empty()
        && lang
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Returns `true` when `path` is a clean relative forward-slash path with no leading `/`,
/// no `..` traversal components, no backslashes, and no NUL bytes.
#[must_use]
pub fn is_clean_relative_path(path: &str) -> bool {
    if path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path.contains('\0')
        || path.ends_with('/')
        || path.as_bytes().get(1) == Some(&b':')
    {
        return false;
    }
    for seg in path.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return false;
        }
    }
    true
}

/// Decodes a single parsed `.faro/bindings/*.yaml` document into [`BindingEntry`] items,
/// appending fail-closed `E_BINDING_*` diagnostics on any schema, path, or language violation.
pub(super) fn decode_binding_document(
    rel_file: &str,
    root: &JsonValue,
    out_entries: &mut Vec<BindingEntry>,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) {
    let Some(obj) = root.as_object() else {
        push_err(
            diagnostics,
            rel_file,
            "E_BINDING_SCHEMA_INVALID",
            "binding document root must be a YAML mapping",
        );
        return;
    };

    for key in obj.keys() {
        if key != "schema_version" && key != "bindings" {
            push_err(
                diagnostics,
                rel_file,
                "E_BINDING_SCHEMA_INVALID",
                format!("unknown top-level key `{key}` in binding file `{rel_file}`"),
            );
        }
    }

    match obj.get("schema_version").and_then(JsonValue::as_usize) {
        Some(1) => {}
        Some(other) => {
            push_err(
                diagnostics,
                rel_file,
                "E_BINDING_SCHEMA_INVALID",
                format!("unsupported binding `schema_version: {other}` (expected `1`)"),
            );
        }
        None => {
            push_err(
                diagnostics,
                rel_file,
                "E_BINDING_SCHEMA_INVALID",
                "binding file missing required integer `schema_version: 1`",
            );
        }
    }

    let Some(list_val) = obj.get("bindings") else {
        push_err(
            diagnostics,
            rel_file,
            "E_BINDING_SCHEMA_INVALID",
            "binding file missing required `bindings` sequence",
        );
        return;
    };
    let Some(items) = list_val.as_array() else {
        push_err(
            diagnostics,
            rel_file,
            "E_BINDING_SCHEMA_INVALID",
            "`bindings` must be a YAML sequence",
        );
        return;
    };

    for (idx, item) in items.iter().enumerate() {
        if let Some(entry) = decode_entry(rel_file, idx, item, diagnostics) {
            out_entries.push(entry);
        }
    }
}

#[allow(clippy::too_many_lines)]
fn decode_entry(
    rel_file: &str,
    idx: usize,
    val: &JsonValue,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) -> Option<BindingEntry> {
    let Some(obj) = val.as_object() else {
        push_err(
            diagnostics,
            rel_file,
            "E_BINDING_SCHEMA_INVALID",
            format!("`bindings[{idx}]` must be a YAML mapping"),
        );
        return None;
    };
    for key in obj.keys() {
        if !matches!(key.as_str(), "ir" | "kind" | "impls" | "tests") {
            push_err(
                diagnostics,
                rel_file,
                "E_BINDING_SCHEMA_INVALID",
                format!("unknown key `{key}` in `bindings[{idx}]`"),
            );
        }
    }
    let ir = match obj.get("ir").and_then(JsonValue::as_str).map(str::trim) {
        Some(s) if !s.is_empty() => s.to_owned(),
        _ => {
            push_err(
                diagnostics,
                rel_file,
                "E_BINDING_SCHEMA_INVALID",
                format!("`bindings[{idx}]` missing required non-empty string `ir`"),
            );
            return None;
        }
    };
    let kind = match obj.get("kind") {
        None | Some(JsonValue::Null) => None,
        Some(v) => v.as_str().and_then(BindingTargetKind::parse).map_or_else(
            || {
                push_err(
                    diagnostics,
                    rel_file,
                    "E_BINDING_SCHEMA_INVALID",
                    format!(
                        "`bindings[{idx}]` (`{ir}`) has invalid `kind` (expected component|port|schema|flow|invariant)"
                    ),
                );
                None
            },
            Some,
        ),
    };

    let mut impls = Vec::new();
    if let Some(iv) = obj.get("impls")
        && !matches!(iv, JsonValue::Null)
    {
        if let Some(arr) = iv.as_array() {
            for (j, raw_impl) in arr.iter().enumerate() {
                if let Some(imp) = decode_impl(rel_file, &ir, j, raw_impl, diagnostics) {
                    impls.push(imp);
                }
            }
        } else {
            push_err(
                diagnostics,
                rel_file,
                "E_BINDING_SCHEMA_INVALID",
                format!("`bindings[{idx}]` (`{ir}`) field `impls` must be a sequence"),
            );
        }
    }

    let mut tests = Vec::new();
    if let Some(tv) = obj.get("tests")
        && !matches!(tv, JsonValue::Null)
    {
        if let Some(arr) = tv.as_array() {
            for (j, raw_test) in arr.iter().enumerate() {
                if let Some(t) = decode_test(rel_file, &ir, j, raw_test, diagnostics) {
                    tests.push(t);
                }
            }
        } else {
            push_err(
                diagnostics,
                rel_file,
                "E_BINDING_SCHEMA_INVALID",
                format!("`bindings[{idx}]` (`{ir}`) field `tests` must be a sequence"),
            );
        }
    }

    if impls.is_empty() && tests.is_empty() {
        push_err(
            diagnostics,
            rel_file,
            "E_BINDING_SCHEMA_INVALID",
            format!(
                "`bindings[{idx}]` (`{ir}`) must declare at least one entry in `impls` or `tests`"
            ),
        );
        return None;
    }

    Some(BindingEntry {
        ir,
        kind,
        impls,
        tests,
        source_file: rel_file.to_owned(),
    })
}

#[allow(clippy::too_many_lines)]
fn decode_impl(
    rel_file: &str,
    ir: &str,
    idx: usize,
    val: &JsonValue,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) -> Option<BindingImpl> {
    let Some(obj) = val.as_object() else {
        push_err(
            diagnostics,
            rel_file,
            "E_BINDING_SCHEMA_INVALID",
            format!("`{ir}` `impls[{idx}]` must be a mapping"),
        );
        return None;
    };
    for key in obj.keys() {
        if !matches!(
            key.as_str(),
            "lang"
                | "file"
                | "symbol"
                | "error_style"
                | "granularity"
                | "guard_columns"
                | "error_map"
                | "repr"
        ) {
            push_err(
                diagnostics,
                rel_file,
                "E_BINDING_SCHEMA_INVALID",
                format!("unknown key `{key}` in `{ir}` `impls[{idx}]`"),
            );
        }
    }
    let ctx = format!("impls[{idx}]");
    let lang = decode_lang(rel_file, ir, &ctx, obj.get("lang"), diagnostics);
    let file = decode_rel_file(rel_file, ir, &ctx, obj.get("file"), diagnostics);
    let symbol = decode_symbol(rel_file, ir, &ctx, obj.get("symbol"), diagnostics);
    let (Some(lang), Some(file), Some(symbol)) = (lang, file, symbol) else {
        return None;
    };

    let error_style = match obj.get("error_style") {
        None | Some(JsonValue::Null) => None,
        Some(v) => v.as_str().and_then(ErrorStyle::parse).map_or_else(
            || {
                push_err(
                    diagnostics,
                    rel_file,
                    "E_BINDING_SCHEMA_INVALID",
                    format!(
                        "`{ir}` `impls[{idx}]` invalid `error_style` (expected result|exception|tuple|report)"
                    ),
                );
                None
            },
            Some,
        ),
    };
    let granularity = match obj.get("granularity") {
        None | Some(JsonValue::Null) => None,
        Some(v) => v.as_str().and_then(BindingGranularity::parse).map_or_else(
            || {
                push_err(
                    diagnostics,
                    rel_file,
                    "E_BINDING_SCHEMA_INVALID",
                    format!(
                        "`{ir}` `impls[{idx}]` invalid `granularity` (expected one_to_one|many_to_one|one_to_many)"
                    ),
                );
                None
            },
            Some,
        ),
    };
    let guard_columns = decode_string_list(
        rel_file,
        ir,
        &format!("impls[{idx}].guard_columns"),
        obj.get("guard_columns"),
        diagnostics,
    );
    let error_map = decode_string_map(
        rel_file,
        ir,
        &format!("impls[{idx}].error_map"),
        obj.get("error_map"),
        diagnostics,
    );
    let repr = decode_string_map(
        rel_file,
        ir,
        &format!("impls[{idx}].repr"),
        obj.get("repr"),
        diagnostics,
    );

    Some(BindingImpl {
        lang,
        file,
        symbol,
        error_style,
        granularity,
        guard_columns,
        error_map,
        repr,
    })
}

fn decode_test(
    rel_file: &str,
    ir: &str,
    idx: usize,
    val: &JsonValue,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) -> Option<TestBinding> {
    let Some(obj) = val.as_object() else {
        push_err(
            diagnostics,
            rel_file,
            "E_BINDING_SCHEMA_INVALID",
            format!("`{ir}` `tests[{idx}]` must be a mapping"),
        );
        return None;
    };
    for key in obj.keys() {
        if !matches!(key.as_str(), "lang" | "file" | "symbol" | "scenario") {
            push_err(
                diagnostics,
                rel_file,
                "E_BINDING_SCHEMA_INVALID",
                format!("unknown key `{key}` in `{ir}` `tests[{idx}]`"),
            );
        }
    }
    let ctx = format!("tests[{idx}]");
    let lang = decode_lang(rel_file, ir, &ctx, obj.get("lang"), diagnostics);
    let file = decode_rel_file(rel_file, ir, &ctx, obj.get("file"), diagnostics);
    let symbol = decode_symbol(rel_file, ir, &ctx, obj.get("symbol"), diagnostics);
    let (Some(lang), Some(file), Some(symbol)) = (lang, file, symbol) else {
        return None;
    };
    let scenario = match obj.get("scenario") {
        None | Some(JsonValue::Null) => None,
        Some(v) => match v.as_str().map(str::trim) {
            Some(s) if !s.is_empty() => Some(s.to_owned()),
            _ => {
                push_err(
                    diagnostics,
                    rel_file,
                    "E_BINDING_SCHEMA_INVALID",
                    format!("`{ir}` `tests[{idx}].scenario` must be a non-empty string"),
                );
                None
            }
        },
    };
    Some(TestBinding {
        lang,
        file,
        symbol,
        scenario,
    })
}

fn decode_lang(
    rel_file: &str,
    ir: &str,
    ctx: &str,
    val: Option<&JsonValue>,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) -> Option<String> {
    let Some(s) = val.and_then(JsonValue::as_str).map(str::trim) else {
        push_err(
            diagnostics,
            rel_file,
            "E_BINDING_SCHEMA_INVALID",
            format!("`{ir}` `{ctx}` missing required string `lang`"),
        );
        return None;
    };
    if !is_valid_lang_id(s) {
        push_err(
            diagnostics,
            rel_file,
            "E_BINDING_INVALID_LANG",
            format!("`{ir}` `{ctx}` has invalid `lang` `{s}` (must match `[a-z0-9_]+`)"),
        );
        return None;
    }
    Some(s.to_owned())
}

fn decode_rel_file(
    rel_file: &str,
    ir: &str,
    ctx: &str,
    val: Option<&JsonValue>,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) -> Option<String> {
    let Some(s) = val.and_then(JsonValue::as_str).map(str::trim) else {
        push_err(
            diagnostics,
            rel_file,
            "E_BINDING_SCHEMA_INVALID",
            format!("`{ir}` `{ctx}` missing required string `file`"),
        );
        return None;
    };
    if !is_clean_relative_path(s) {
        push_err(
            diagnostics,
            rel_file,
            "E_BINDING_INVALID_PATH",
            format!(
                "`{ir}` `{ctx}` has invalid `file` path `{s}` (must be a clean relative forward-slash path without `..`)"
            ),
        );
        return None;
    }
    Some(s.to_owned())
}

fn decode_symbol(
    rel_file: &str,
    ir: &str,
    ctx: &str,
    val: Option<&JsonValue>,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) -> Option<String> {
    match val.and_then(JsonValue::as_str).map(str::trim) {
        Some(s) if !s.is_empty() => Some(s.to_owned()),
        _ => {
            push_err(
                diagnostics,
                rel_file,
                "E_BINDING_SCHEMA_INVALID",
                format!("`{ir}` `{ctx}` missing required non-empty string `symbol`"),
            );
            None
        }
    }
}

fn decode_string_list(
    rel_file: &str,
    ir: &str,
    ctx: &str,
    val: Option<&JsonValue>,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) -> Vec<String> {
    let Some(v) = val else {
        return Vec::new();
    };
    if matches!(v, JsonValue::Null) {
        return Vec::new();
    }
    let Some(arr) = v.as_array() else {
        push_err(
            diagnostics,
            rel_file,
            "E_BINDING_SCHEMA_INVALID",
            format!("`{ir}` `{ctx}` must be a sequence of strings"),
        );
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        match item.as_str().map(str::trim) {
            Some(s) if !s.is_empty() => out.push(s.to_owned()),
            _ => push_err(
                diagnostics,
                rel_file,
                "E_BINDING_SCHEMA_INVALID",
                format!("`{ir}` `{ctx}` entries must be non-empty strings"),
            ),
        }
    }
    out
}

fn decode_string_map(
    rel_file: &str,
    ir: &str,
    ctx: &str,
    val: Option<&JsonValue>,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) -> BTreeMap<String, String> {
    let Some(v) = val else {
        return BTreeMap::new();
    };
    if matches!(v, JsonValue::Null) {
        return BTreeMap::new();
    }
    let Some(map) = v.as_object() else {
        push_err(
            diagnostics,
            rel_file,
            "E_BINDING_SCHEMA_INVALID",
            format!("`{ir}` `{ctx}` must be a string-to-string mapping"),
        );
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (k, mv) in map {
        match mv.as_str().map(str::trim) {
            Some(s) if !s.is_empty() => {
                out.insert(k.clone(), s.to_owned());
            }
            _ => push_err(
                diagnostics,
                rel_file,
                "E_BINDING_SCHEMA_INVALID",
                format!("`{ir}` `{ctx}.{k}` value must be a non-empty string"),
            ),
        }
    }
    out
}

fn push_err(
    diagnostics: &mut Vec<(String, Diagnostic)>,
    rel_file: &str,
    code: &'static str,
    message: impl Into<String>,
) {
    diagnostics.push((
        rel_file.to_owned(),
        Diagnostic::error(code, Span::new(0, 0), message),
    ));
}

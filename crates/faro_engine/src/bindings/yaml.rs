//! Zero-dependency strict YAML 1.2 subset parser targeting [`crate::json::JsonValue`].
//!
//! Supported constructs:
//! - UTF-8 text, `#` comments outside quotes, blank lines
//! - Space-indented block mappings (`key: value`, `key:\n  ...`) and block sequences
//!   (`- item`, `- key: value` compact mapping items)
//! - Inline flow sequences (`[...]`) and flow mappings (`{...}`)
//! - Single-quoted (`'...'`), double-quoted (`"..."`), and plain scalars (`null`, `true`, `false`,
//!   integers, strings)
//!
//! Fail-closed rejections (`YamlError` with 1-based `line:col`):
//! - Anchors (`&`), aliases (`*`), merge keys (`<<`), explicit tags (`!`)
//! - Multi-document stream markers (`---`, `...`)
//! - Tab indentation, duplicate mapping keys, or nesting depth > 64

use std::collections::BTreeMap;
use std::fmt;

use crate::json::JsonValue;

/// Maximum nesting depth allowed in a `.faro/bindings/*.yaml` document.
const MAX_YAML_DEPTH: usize = 64;

/// Syntax error returned by [`parse_yaml_subset`] with 1-based line and column coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YamlError {
    /// 1-based line number.
    pub line: usize,
    /// 1-based column number.
    pub col: usize,
    /// Human-readable error message.
    pub message: String,
}

impl fmt::Display for YamlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}:{}: {}", self.line, self.col, self.message)
    }
}

impl YamlError {
    fn new(line: usize, col: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            col,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone)]
struct LogicalLine {
    line_no: usize,
    indent: usize,
    text: String,
}

/// Parses a strict YAML 1.2 subset document into a deterministic [`JsonValue`].
///
/// # Errors
///
/// Returns [`YamlError`] on unsupported YAML features (`&`, `*`, `<<`, `!`, `---`, `...`, tabs),
/// duplicate mapping keys, invalid syntax, or nesting depth > 64.
pub fn parse_yaml_subset(input: &str) -> Result<JsonValue, YamlError> {
    let lines = preprocess_lines(input)?;
    if lines.is_empty() {
        return Ok(JsonValue::Object(BTreeMap::new()));
    }
    let mut idx = 0usize;
    let base_indent = lines[0].indent;
    let val = parse_block(&lines, &mut idx, base_indent, 0)?;
    if idx < lines.len() {
        let extra = &lines[idx];
        return Err(YamlError::new(
            extra.line_no,
            extra.indent + 1,
            format!("unexpected trailing YAML content `{}`", extra.text),
        ));
    }
    Ok(val)
}

fn preprocess_lines(input: &str) -> Result<Vec<LogicalLine>, YamlError> {
    let mut out = Vec::new();
    for (i, raw) in input.lines().enumerate() {
        let line_no = i + 1;
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let mut indent = 0usize;
        for (byte_idx, ch) in raw.char_indices() {
            match ch {
                ' ' => indent += 1,
                '\t' => {
                    return Err(YamlError::new(
                        line_no,
                        byte_idx + 1,
                        "tab indentation is forbidden in strict YAML bindings",
                    ));
                }
                _ => break,
            }
        }
        let body = strip_comment_outside_quotes(&raw[indent..], line_no, indent + 1)?;
        let trimmed = body.trim_end();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "---"
            || trimmed.starts_with("--- ")
            || trimmed == "..."
            || trimmed.starts_with("... ")
        {
            return Err(YamlError::new(
                line_no,
                indent + 1,
                "multi-document YAML markers (`---`/`...`) are not supported",
            ));
        }
        out.push(LogicalLine {
            line_no,
            indent,
            text: trimmed.to_owned(),
        });
    }
    Ok(out)
}

fn strip_comment_outside_quotes(
    s: &str,
    line_no: usize,
    col_start: usize,
) -> Result<&str, YamlError> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if bytes.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' => in_single = true,
            b'"' => in_double = true,
            b'#' if i == 0 || bytes[i - 1].is_ascii_whitespace() => return Ok(&s[..i]),
            _ => {}
        }
        i += 1;
    }
    if in_single || in_double {
        return Err(YamlError::new(
            line_no,
            col_start,
            "unterminated quoted string in YAML",
        ));
    }
    Ok(s)
}

fn parse_block(
    lines: &[LogicalLine],
    idx: &mut usize,
    expected_indent: usize,
    depth: usize,
) -> Result<JsonValue, YamlError> {
    if depth >= MAX_YAML_DEPTH {
        let ln = lines.get(*idx).map_or(1, |l| l.line_no);
        return Err(YamlError::new(
            ln,
            expected_indent + 1,
            "YAML nesting depth exceeds maximum (64)",
        ));
    }
    let cur = &lines[*idx];
    if is_seq_item(&cur.text) {
        parse_sequence(lines, idx, expected_indent, depth)
    } else if split_mapping_kv(&cur.text).is_some() {
        parse_mapping(lines, idx, expected_indent, depth)
    } else {
        let val = parse_inline_value(&cur.text, cur.line_no, cur.indent + 1, depth)?;
        *idx += 1;
        Ok(val)
    }
}

fn is_seq_item(text: &str) -> bool {
    text == "-" || text.starts_with("- ")
}

#[allow(clippy::too_many_lines)]
fn parse_sequence(
    lines: &[LogicalLine],
    idx: &mut usize,
    seq_indent: usize,
    depth: usize,
) -> Result<JsonValue, YamlError> {
    if depth >= MAX_YAML_DEPTH {
        let ln = lines.get(*idx).map_or(1, |l| l.line_no);
        return Err(YamlError::new(
            ln,
            seq_indent + 1,
            "YAML nesting depth exceeds maximum (64)",
        ));
    }
    let mut items = Vec::new();
    while *idx < lines.len() {
        let cur = &lines[*idx];
        if cur.indent < seq_indent {
            break;
        }
        if cur.indent > seq_indent {
            return Err(YamlError::new(
                cur.line_no,
                cur.indent + 1,
                format!("unexpected indentation inside YAML sequence `{}`", cur.text),
            ));
        }
        if !is_seq_item(&cur.text) {
            break;
        }
        let line_no = cur.line_no;
        let rest_raw = cur.text.strip_prefix('-').unwrap_or("");
        let lead_spaces = rest_raw.bytes().take_while(|b| *b == b' ').count();
        let rest = rest_raw[lead_spaces..].trim();
        let item_col = seq_indent + 1 + lead_spaces;
        *idx += 1;

        if rest.is_empty() {
            if let Some(next) = lines.get(*idx)
                && next.indent > seq_indent
            {
                let child_indent = next.indent;
                items.push(parse_block(lines, idx, child_indent, depth + 1)?);
            } else {
                items.push(JsonValue::Null);
            }
            continue;
        }

        if let Some((raw_k, raw_v)) = split_mapping_kv(rest) {
            let mut map = BTreeMap::new();
            insert_mapping_entry(
                &mut map,
                raw_k,
                raw_v,
                line_no,
                item_col + 1,
                item_col,
                lines,
                idx,
                depth + 1,
            )?;
            while let Some(next) = lines.get(*idx) {
                if next.indent < item_col {
                    break;
                }
                if next.indent > item_col {
                    return Err(YamlError::new(
                        next.line_no,
                        next.indent + 1,
                        format!(
                            "unexpected indentation inside YAML sequence mapping `{}`",
                            next.text
                        ),
                    ));
                }
                if is_seq_item(&next.text) {
                    break;
                }
                let nline = next.line_no;
                let nindent = next.indent;
                let ntext = next.text.clone();
                let Some((nk, nv)) = split_mapping_kv(&ntext) else {
                    return Err(YamlError::new(
                        nline,
                        nindent + 1,
                        format!("expected `key: value` in YAML mapping, found `{ntext}`"),
                    ));
                };
                *idx += 1;
                insert_mapping_entry(
                    &mut map,
                    nk,
                    nv,
                    nline,
                    nindent + 1,
                    item_col,
                    lines,
                    idx,
                    depth + 1,
                )?;
            }
            items.push(JsonValue::Object(map));
        } else {
            let val = parse_inline_value(rest, line_no, item_col + 1, depth + 1)?;
            items.push(val);
        }
    }
    Ok(JsonValue::Array(items))
}

fn parse_mapping(
    lines: &[LogicalLine],
    idx: &mut usize,
    map_indent: usize,
    depth: usize,
) -> Result<JsonValue, YamlError> {
    let mut map = BTreeMap::new();
    while *idx < lines.len() {
        let cur = &lines[*idx];
        if cur.indent < map_indent {
            break;
        }
        if cur.indent > map_indent {
            return Err(YamlError::new(
                cur.line_no,
                cur.indent + 1,
                format!("unexpected indentation inside YAML mapping `{}`", cur.text),
            ));
        }
        if is_seq_item(&cur.text) {
            break;
        }
        let line_no = cur.line_no;
        let text = cur.text.clone();
        let Some((raw_k, raw_v)) = split_mapping_kv(&text) else {
            return Err(YamlError::new(
                line_no,
                map_indent + 1,
                format!("expected `key: value` in YAML mapping, found `{text}`"),
            ));
        };
        *idx += 1;
        insert_mapping_entry(
            &mut map,
            raw_k,
            raw_v,
            line_no,
            map_indent + 1,
            map_indent,
            lines,
            idx,
            depth,
        )?;
    }
    Ok(JsonValue::Object(map))
}

#[allow(clippy::too_many_arguments)]
fn insert_mapping_entry(
    map: &mut BTreeMap<String, JsonValue>,
    raw_key: &str,
    raw_val: &str,
    line_no: usize,
    col: usize,
    owner_indent: usize,
    lines: &[LogicalLine],
    idx: &mut usize,
    depth: usize,
) -> Result<(), YamlError> {
    if depth >= MAX_YAML_DEPTH {
        return Err(YamlError::new(
            line_no,
            col,
            "YAML nesting depth exceeds maximum (64)",
        ));
    }
    let key = parse_key(raw_key, line_no, col)?;
    if key == "<<" {
        return Err(YamlError::new(
            line_no,
            col,
            "YAML merge keys (`<<`) are not supported",
        ));
    }
    if map.contains_key(&key) {
        return Err(YamlError::new(
            line_no,
            col,
            format!("duplicate YAML mapping key `{key}`"),
        ));
    }
    let val_trimmed = raw_val.trim();
    let value = if val_trimmed.is_empty() {
        if let Some(next) = lines.get(*idx) {
            if next.indent > owner_indent {
                let child_indent = next.indent;
                parse_block(lines, idx, child_indent, depth + 1)?
            } else if next.indent == owner_indent && is_seq_item(&next.text) {
                parse_sequence(lines, idx, owner_indent, depth + 1)?
            } else {
                JsonValue::Null
            }
        } else {
            JsonValue::Null
        }
    } else {
        parse_inline_value(val_trimmed, line_no, col + raw_key.len() + 2, depth + 1)?
    };
    map.insert(key, value);
    Ok(())
}

fn split_mapping_kv(text: &str) -> Option<(&str, &str)> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut bracket_depth = 0usize;
    let mut brace_depth = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if bytes.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' => in_single = true,
            b'"' => in_double = true,
            b'[' => bracket_depth += 1,
            b']' => bracket_depth = bracket_depth.saturating_sub(1),
            b'{' => brace_depth += 1,
            b'}' => brace_depth = brace_depth.saturating_sub(1),
            b':' if bracket_depth == 0 && brace_depth == 0 => {
                let next = bytes.get(i + 1).copied();
                if next.is_none() || next == Some(b' ') {
                    let key = text[..i].trim();
                    if key.is_empty() {
                        return None;
                    }
                    let val = &text[i + 1..];
                    return Some((key, val));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn reject_unsupported_prefix(s: &str, line_no: usize, col: usize) -> Result<(), YamlError> {
    if let Some(first) = s.chars().next() {
        match first {
            '&' => {
                return Err(YamlError::new(
                    line_no,
                    col,
                    "YAML anchors (`&`) are not supported",
                ));
            }
            '*' => {
                return Err(YamlError::new(
                    line_no,
                    col,
                    "YAML aliases (`*`) are not supported",
                ));
            }
            '!' => {
                return Err(YamlError::new(
                    line_no,
                    col,
                    "YAML explicit tags (`!`) are not supported",
                ));
            }
            '|' | '>' if s.len() == 1 || s[1..].starts_with(['-', '+', ' ']) => {
                return Err(YamlError::new(
                    line_no,
                    col,
                    "YAML block scalars (`|`/`>`) are not supported",
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

fn parse_key(raw: &str, line_no: usize, col: usize) -> Result<String, YamlError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(YamlError::new(line_no, col, "empty YAML mapping key"));
    }
    reject_unsupported_prefix(trimmed, line_no, col)?;
    if trimmed.starts_with('"') {
        parse_double_quoted(trimmed, line_no, col)
    } else if trimmed.starts_with('\'') {
        parse_single_quoted(trimmed, line_no, col)
    } else {
        Ok(trimmed.to_owned())
    }
}

fn parse_inline_value(
    raw: &str,
    line_no: usize,
    col: usize,
    depth: usize,
) -> Result<JsonValue, YamlError> {
    if depth >= MAX_YAML_DEPTH {
        return Err(YamlError::new(
            line_no,
            col,
            "YAML nesting depth exceeds maximum (64)",
        ));
    }
    let s = raw.trim();
    if s.is_empty() {
        return Ok(JsonValue::Null);
    }
    reject_unsupported_prefix(s, line_no, col)?;
    if s.starts_with('[') {
        return parse_flow_seq(s, line_no, col, depth);
    }
    if s.starts_with('{') {
        return parse_flow_map(s, line_no, col, depth);
    }
    if s.starts_with('"') {
        return parse_double_quoted(s, line_no, col).map(JsonValue::Str);
    }
    if s.starts_with('\'') {
        return parse_single_quoted(s, line_no, col).map(JsonValue::Str);
    }
    match s {
        "null" | "~" => Ok(JsonValue::Null),
        "true" => Ok(JsonValue::Bool(true)),
        "false" => Ok(JsonValue::Bool(false)),
        _ => {
            if is_plain_int(s)
                && let Ok(n) = s.parse::<i64>()
                && n.unsigned_abs() <= 9_007_199_254_740_991
            {
                #[allow(clippy::cast_precision_loss)]
                return Ok(JsonValue::Number(n as f64));
            }
            Ok(JsonValue::Str(s.to_owned()))
        }
    }
}

fn is_plain_int(s: &str) -> bool {
    let digits = s.strip_prefix('-').unwrap_or(s);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn parse_flow_seq(
    s: &str,
    line_no: usize,
    col: usize,
    depth: usize,
) -> Result<JsonValue, YamlError> {
    let Some(inner) = s.strip_prefix('[').and_then(|r| r.strip_suffix(']')) else {
        return Err(YamlError::new(
            line_no,
            col,
            "unterminated YAML flow sequence `[`",
        ));
    };
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return Ok(JsonValue::Array(Vec::new()));
    }
    let parts = split_flow_items(trimmed, line_no, col + 1)?;
    let mut out = Vec::with_capacity(parts.len());
    for part in parts {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        out.push(parse_inline_value(p, line_no, col + 1, depth + 1)?);
    }
    Ok(JsonValue::Array(out))
}

fn parse_flow_map(
    s: &str,
    line_no: usize,
    col: usize,
    depth: usize,
) -> Result<JsonValue, YamlError> {
    let Some(inner) = s.strip_prefix('{').and_then(|r| r.strip_suffix('}')) else {
        return Err(YamlError::new(
            line_no,
            col,
            "unterminated YAML flow mapping `{`",
        ));
    };
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return Ok(JsonValue::Object(BTreeMap::new()));
    }
    let parts = split_flow_items(trimmed, line_no, col + 1)?;
    let mut map = BTreeMap::new();
    for part in parts {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let Some((rk, rv)) = split_mapping_kv(p) else {
            return Err(YamlError::new(
                line_no,
                col + 1,
                format!("expected `key: value` inside flow mapping, found `{p}`"),
            ));
        };
        let key = parse_key(rk, line_no, col + 1)?;
        if key == "<<" {
            return Err(YamlError::new(
                line_no,
                col + 1,
                "YAML merge keys (`<<`) are not supported",
            ));
        }
        if map.contains_key(&key) {
            return Err(YamlError::new(
                line_no,
                col + 1,
                format!("duplicate YAML mapping key `{key}`"),
            ));
        }
        let val = parse_inline_value(rv, line_no, col + 1, depth + 1)?;
        map.insert(key, val);
    }
    Ok(JsonValue::Object(map))
}

fn split_flow_items(s: &str, line_no: usize, col: usize) -> Result<Vec<&str>, YamlError> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut bracket_depth = 0usize;
    let mut brace_depth = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if bytes.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' => in_single = true,
            b'"' => in_double = true,
            b'[' => bracket_depth += 1,
            b']' => {
                if bracket_depth == 0 {
                    return Err(YamlError::new(line_no, col + i, "unexpected `]` in flow"));
                }
                bracket_depth -= 1;
            }
            b'{' => brace_depth += 1,
            b'}' => {
                if brace_depth == 0 {
                    return Err(YamlError::new(line_no, col + i, "unexpected `}` in flow"));
                }
                brace_depth -= 1;
            }
            b',' if bracket_depth == 0 && brace_depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if in_single || in_double || bracket_depth != 0 || brace_depth != 0 {
        return Err(YamlError::new(
            line_no,
            col,
            "unbalanced delimiters in YAML flow collection",
        ));
    }
    out.push(&s[start..]);
    Ok(out)
}

fn parse_single_quoted(s: &str, line_no: usize, col: usize) -> Result<String, YamlError> {
    let Some(inner) = s.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) else {
        return Err(YamlError::new(
            line_no,
            col,
            "unterminated single-quoted YAML string",
        ));
    };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\'' {
            if chars.peek() == Some(&'\'') {
                chars.next();
                out.push('\'');
            } else {
                return Err(YamlError::new(
                    line_no,
                    col,
                    "unexpected trailing text after single-quoted YAML string",
                ));
            }
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

fn parse_double_quoted(s: &str, line_no: usize, col: usize) -> Result<String, YamlError> {
    match crate::json::parse_json(s) {
        Ok(JsonValue::Str(text)) => Ok(text),
        Ok(_) => Err(YamlError::new(
            line_no,
            col,
            "invalid double-quoted YAML string",
        )),
        Err(msg) => Err(YamlError::new(
            line_no,
            col,
            format!("invalid double-quoted YAML string: {msg}"),
        )),
    }
}

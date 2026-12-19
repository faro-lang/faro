//! Storage spelling, literal escaping and column limitations.
use super::quote_ident;
use crate::ddl_facts::{BaseShape, DefaultValue, Shape};

/// Storage spelling and the declaring column’s own SQL and reporting details.
#[derive(Default)]
pub(super) struct Physical {
    pub(super) sql_type: String,
    pub(super) checks: Vec<String>,
    pub(super) comments: Vec<String>,
    pub(super) caveats: Vec<String>,
    pub(super) unknowns: Vec<String>,
}

/// Preserve the original precision and scale admission rule for both kinds of column.
const fn decimal_dimensions(base: &BaseShape) -> Option<(u32, u32)> {
    match *base {
        BaseShape::Decimal(Some((p, s))) if p >= 1 && s <= p => Some((p, s)),
        _ => None,
    }
}

/// Select storage once for direct types and inherited bases.
fn storage(base: &BaseShape, identity: bool) -> String {
    match *base {
        BaseShape::Bool => "BOOLEAN",
        BaseShape::Uuid => "UUID",
        BaseShape::Integer { lo, hi, overflow } => {
            let exceeds_i64 = lo.is_some_and(|v| v < i128::from(i64::MIN))
                || hi.is_some_and(|v| v > i128::from(i64::MAX));
            if overflow || exceeds_i64 {
                "NUMERIC"
            } else if identity {
                "BIGINT GENERATED ALWAYS AS IDENTITY"
            } else {
                "BIGINT"
            }
        }
        BaseShape::Decimal(_) => {
            if let Some((p, s)) = decimal_dimensions(base) {
                return format!("NUMERIC({p}, {s})");
            }
            "NUMERIC"
        }
        BaseShape::Bytes => "BYTEA",
        BaseShape::Instant => "TIMESTAMPTZ",
        BaseShape::Aggregate | BaseShape::Composite => "JSONB",
        BaseShape::Text
        | BaseShape::Enum
        | BaseShape::Opaque
        | BaseShape::Missing
        | BaseShape::Recursive
        | BaseShape::CompositeKey
        | BaseShape::Unsupported
        | BaseShape::Depth
        | BaseShape::Void => "TEXT",
    }
    .to_owned()
}

/// Render only the annotations owned by this column.
pub(super) fn physical(
    shape: &Shape,
    schema_fqn: &str,
    col_name: &str,
    column: &str,
    auto_increment: bool,
) -> Physical {
    let base = shape.base();
    let identity = auto_increment && matches!(shape, Shape::Integer { .. });
    let mut result = Physical {
        sql_type: storage(&base, identity),
        ..Physical::default()
    };
    match shape {
        Shape::BaseOnly(_) | Shape::Missing | Shape::Recursive | Shape::Bool | Shape::Uuid => {}
        Shape::Opaque(label) => {
            result.comments.extend(label.iter().map(|name| format!("opaque: {name}")));
        }
        Shape::Depth => result.unknowns.push(format!(
            "UNKNOWN(unsupported_ddl_type): {schema_fqn}.{col_name} type alias depth exceeded"
        )),
        Shape::Integer { overflow: true, .. } => result.unknowns.push(format!(
            "UNKNOWN(int_bound_overflow): {schema_fqn}.{col_name} integer range exceeds i128"
        )),
        Shape::Integer { lo, hi, .. } => {
            let qcol = quote_ident(column);
            if let Some(lo) = lo
                && !(auto_increment && *lo == 1)
            {
                result.checks.push(format!("{qcol} >= {lo}"));
            }
            if let Some(hi) = hi {
                result.checks.push(format!("{qcol} <= {hi}"));
            }
        }
        Shape::Decimal { precision, scale, rounding } => {
            if decimal_dimensions(&base).is_some() {
                result.comments.push(format!("rounding: {rounding}"));
            } else {
                result.unknowns.push(format!(
                    "UNKNOWN(unsupported_ddl_type): {schema_fqn}.{col_name} invalid Decimal({precision}, {scale})"
                ));
            }
        }
        Shape::Text { lo, hi, bytes } => {
            let len_fn = if *bytes { "octet_length" } else { "char_length" };
            result.checks = length_range_checks(column, len_fn, lo.as_deref(), hi.as_deref());
        }
        Shape::Bytes { lo, hi } => {
            result.checks = length_range_checks(column, "octet_length", lo.as_deref(), hi.as_deref());
        }
        Shape::Instant { millis } => {
            let u = if *millis { "ms" } else { "us" };
            result.comments.push(format!("Instant({u})"));
        }
        Shape::Enum(tags) => {
            if tags.is_empty() {
                result.checks.push("FALSE".to_owned());
                result.unknowns.push(format!(
                    "UNKNOWN(uninhabited_ddl_type): {schema_fqn}.{col_name} has empty Enum[]"
                ));
            } else {
                let qcol = quote_ident(column);
                let lits: Vec<String> = tags
                    .iter()
                    .map(|t| format!("'{}'", escape_sql_string(t)))
                    .collect();
                result.checks.push(format!("{qcol} IN ({})", lits.join(", ")));
            }
        }
        Shape::Aggregate => result.caveats.push(format!(
            "{schema_fqn}.{col_name}: JSONB column does not enforce nested/length constraints in SQL"
        )),
        Shape::Void => result.unknowns.push(format!(
            "UNKNOWN(unsupported_ddl_type): {schema_fqn}.{col_name} uses Void type"
        )),
        Shape::Composite => result.caveats.push(format!(
            "{schema_fqn}.{col_name}: JSONB column does not enforce nested constraints in SQL"
        )),
        Shape::CompositeKey => result.caveats.push(format!(
            "{schema_fqn}.{col_name}: Id target lacks single-column PK; defaulted to TEXT"
        )),
        Shape::Unsupported => result.unknowns.push(format!(
            "UNKNOWN(unsupported_ddl_type): {schema_fqn}.{col_name} references unsupported type"
        )),
    }
    result
}

/// Preserve both endpoints of a direct length constraint.
fn length_range_checks(
    col_name: &str,
    len_fn: &str,
    lo: Option<&str>,
    hi: Option<&str>,
) -> Vec<String> {
    let qcol = quote_ident(col_name);
    let mut checks = Vec::new();
    if let Some(lo_raw) = lo {
        let lo = strip_num_underscores(lo_raw);
        if !lo.is_empty() {
            checks.push(format!("{len_fn}({qcol}) >= {lo}"));
        }
    }
    if let Some(hi_raw) = hi {
        let hi = strip_num_underscores(hi_raw);
        if !hi.is_empty() {
            checks.push(format!("{len_fn}({qcol}) <= {hi}"));
        }
    }
    checks
}

/// Failure to represent a decoded default.
pub(super) enum DefaultError {
    /// `PostgreSQL` string literals cannot contain code zero.
    Nul,
}

/// Quote decoded text once, independent of the session's string setting.
///
/// # Errors
/// Returns an error for embedded zero bytes.
fn string_literal(value: &str) -> Result<String, DefaultError> {
    use std::fmt::Write as _;
    if !value.bytes().any(|b| b == b'\\' || b.is_ascii_control()) {
        return Ok(format!("'{}'", escape_sql_string(value)));
    }
    let mut sql = String::from("E'");
    for ch in value.chars() {
        match ch {
            '\0' => return Err(DefaultError::Nul),
            '\'' => sql.push_str("''"),
            '\\' => sql.push_str("\\\\"),
            '\n' => sql.push_str("\\n"),
            '\r' => sql.push_str("\\r"),
            '\t' => sql.push_str("\\t"),
            c if c.is_ascii_control() => {
                let _ = write!(sql, "\\{:03o}", u32::from(c));
            }
            c => sql.push(c),
        }
    }
    sql.push('\'');
    Ok(sql)
}

/// Format a declared default, omitting explicit null on required columns.
///
/// # Errors
/// Rejects string defaults containing NUL.
pub(super) fn format_sql_default(
    lit: &DefaultValue,
    nullable: bool,
) -> Result<Option<String>, DefaultError> {
    Ok(match lit {
        DefaultValue::Number(s) => Some(strip_num_underscores(s)),
        DefaultValue::Bool(true) => Some("TRUE".to_owned()),
        DefaultValue::Bool(false) => Some("FALSE".to_owned()),
        DefaultValue::Tag(t) => Some(format!("'{}'", escape_sql_string(t))),
        DefaultValue::String(s) => Some(string_literal(s)?),
        DefaultValue::Null => nullable.then(|| "NULL".to_owned()),
    })
}

/// Remove numeric separators before rendering.
fn strip_num_underscores(raw: &str) -> String {
    raw.replace('_', "")
}

/// Double apostrophes in a quoted literal.
fn escape_sql_string(s: &str) -> String {
    s.replace('\'', "''")
}

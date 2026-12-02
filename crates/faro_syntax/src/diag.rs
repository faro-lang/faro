//! Source spans, line/column mapping, and structured diagnostics.

use std::fmt;

/// Half-open byte range `[start, end)` within a source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    /// Creates a new byte span.
    #[must_use]
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// Merges two spans into the smallest enclosing span.
    #[must_use]
    pub const fn merge(self, other: Self) -> Self {
        let start = if self.start < other.start {
            self.start
        } else {
            other.start
        };
        let end = if self.end > other.end {
            self.end
        } else {
            other.end
        };
        Self { start, end }
    }
}

/// 1-based line and column coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineCol {
    pub line: usize,
    pub col: usize,
}

/// 0-based UTF-16 line and character coordinates (LSP 3.17 position encoding).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Utf16Position {
    /// 0-based line index.
    pub line: u32,
    /// 0-based UTF-16 code-unit offset within the line.
    pub character: u32,
}

impl Utf16Position {
    /// Creates a new 0-based UTF-16 position.
    #[must_use]
    pub const fn new(line: u32, character: u32) -> Self {
        Self { line, character }
    }
}

/// Half-open 0-based UTF-16 range `[start, end)` (LSP 3.17 range encoding).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Utf16Range {
    /// Inclusive start position.
    pub start: Utf16Position,
    /// Exclusive end position.
    pub end: Utf16Position,
}

impl Utf16Range {
    /// Creates a new UTF-16 range.
    #[must_use]
    pub const fn new(start: Utf16Position, end: Utf16Position) -> Self {
        Self { start, end }
    }
}

/// Maps byte offsets in a single source string to 1-based [`LineCol`] and 0-based UTF-16 positions.
#[derive(Debug, Clone)]
pub struct SourceMap {
    line_starts: Vec<usize>,
}

impl SourceMap {
    /// Builds a line index for `source`.
    #[must_use]
    pub fn new(source: &str) -> Self {
        let mut line_starts = vec![0];
        for (idx, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(idx + 1);
            }
        }
        Self { line_starts }
    }

    /// Converts a byte offset into a 1-based `(line, col)` pair.
    #[must_use]
    pub fn line_col(&self, offset: usize) -> LineCol {
        let idx = self
            .line_starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1);
        let line_start = self.line_starts[idx];
        LineCol {
            line: idx + 1,
            col: offset.saturating_sub(line_start) + 1,
        }
    }

    /// Converts a UTF-8 byte offset in `source` into a 0-based LSP [`Utf16Position`].
    ///
    /// Out-of-bounds offsets are clamped to `source.len()`, and mid-codepoint byte offsets are
    /// backed up to the nearest valid UTF-8 character boundary so this never panics.
    #[must_use]
    pub fn byte_to_utf16(&self, source: &str, offset: usize) -> Utf16Position {
        let mut clamped = offset.min(source.len());
        while clamped > 0 && !source.is_char_boundary(clamped) {
            clamped -= 1;
        }
        let idx = self
            .line_starts
            .partition_point(|&start| start <= clamped)
            .saturating_sub(1);
        let line_start = self.line_starts[idx].min(clamped);
        let slice = &source[line_start..clamped];
        let mut utf16_units = 0usize;
        for ch in slice.chars() {
            utf16_units += ch.len_utf16();
        }
        Utf16Position {
            line: u32::try_from(idx).unwrap_or(u32::MAX),
            character: u32::try_from(utf16_units).unwrap_or(u32::MAX),
        }
    }

    /// Converts a half-open UTF-8 byte [`Span`] in `source` into a 0-based [`Utf16Range`].
    #[must_use]
    pub fn span_to_utf16(&self, source: &str, span: Span) -> Utf16Range {
        let start_byte = span.start.min(source.len());
        let end_byte = span.end.max(start_byte).min(source.len());
        Utf16Range {
            start: self.byte_to_utf16(source, start_byte),
            end: self.byte_to_utf16(source, end_byte),
        }
    }

    /// Converts a 0-based LSP [`Utf16Position`] into a valid UTF-8 byte offset in `source`.
    ///
    /// Out-of-bounds lines clamp to the final line, and out-of-bounds characters clamp to the
    /// end of the line (excluding trailing `\r` / `\n`). Never splits a multi-byte UTF-8 char.
    #[must_use]
    pub fn utf16_to_byte(&self, source: &str, pos: Utf16Position) -> usize {
        if self.line_starts.is_empty() {
            return 0;
        }
        let line_idx = (pos.line as usize).min(self.line_starts.len().saturating_sub(1));
        let line_start = self.line_starts[line_idx].min(source.len());
        let raw_line_end = self
            .line_starts
            .get(line_idx + 1)
            .copied()
            .unwrap_or(source.len())
            .min(source.len());
        let mut line_end = raw_line_end;
        if line_end > line_start && source.as_bytes()[line_end - 1] == b'\n' {
            line_end -= 1;
        }
        if line_end > line_start && source.as_bytes()[line_end - 1] == b'\r' {
            line_end -= 1;
        }

        let target = pos.character as usize;
        let mut consumed = 0usize;
        for (rel_byte, ch) in source[line_start..line_end].char_indices() {
            if consumed >= target {
                return line_start + rel_byte;
            }
            let w = ch.len_utf16();
            if consumed + w > target {
                // Target points inside a UTF-16 surrogate pair; clamp to start of the char.
                return line_start + rel_byte;
            }
            consumed += w;
        }
        line_end
    }
}

/// Diagnostic severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Error => f.write_str("error"),
            Self::Warning => f.write_str("warning"),
        }
    }
}

/// A deterministic compiler or verifier diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: Severity,
    pub span: Span,
    pub message: String,
}

impl Diagnostic {
    /// Creates an error diagnostic.
    #[must_use]
    pub fn error(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Error,
            span,
            message: message.into(),
        }
    }

    /// Creates a warning diagnostic.
    #[must_use]
    pub fn warning(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Warning,
            span,
            message: message.into(),
        }
    }

    /// Formats this diagnostic with 1-based `line:col` coordinates using `source_map`.
    #[must_use]
    pub fn render(&self, path: &str, source_map: &SourceMap) -> String {
        let lc = source_map.line_col(self.span.start);
        format!(
            "{path}:{}:{}: {}[{}]: {}",
            lc.line, lc.col, self.severity, self.code, self.message
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_surrogate_and_clamping() {
        let src = "description \"🚀 ok\"\r\nnamespace App::Demo\n";
        let sm = SourceMap::new(src);

        let rocket_byte = src.find('🚀').unwrap();
        let after_rocket = rocket_byte + '🚀'.len_utf8();
        let p_before = sm.byte_to_utf16(src, rocket_byte);
        let p_after = sm.byte_to_utf16(src, after_rocket);
        assert_eq!(p_before, Utf16Position::new(0, 13));
        assert_eq!(p_after, Utf16Position::new(0, 15));

        // Round-trip UTF-16 -> byte -> UTF-16 around non-BMP surrogate pair.
        assert_eq!(sm.utf16_to_byte(src, p_before), rocket_byte);
        assert_eq!(sm.utf16_to_byte(src, p_after), after_rocket);
        // Mid-surrogate-pair UTF-16 column clamps back to start of emoji.
        assert_eq!(
            sm.utf16_to_byte(src, Utf16Position::new(0, 14)),
            rocket_byte
        );
        // Mid-UTF-8-byte offset backs up cleanly without panicking.
        assert_eq!(sm.byte_to_utf16(src, rocket_byte + 2), p_before);

        // CRLF handling on line 0 and line 1.
        let ns_byte = src.find("namespace").unwrap();
        let ns_pos = sm.byte_to_utf16(src, ns_byte);
        assert_eq!(ns_pos, Utf16Position::new(1, 0));
        assert_eq!(sm.utf16_to_byte(src, ns_pos), ns_byte);
        let line0_end = src.find('\r').unwrap();
        assert_eq!(sm.utf16_to_byte(src, Utf16Position::new(0, 999)), line0_end);

        // Span conversion and out-of-bounds clamping never panic.
        let r = sm.span_to_utf16(src, Span::new(ns_byte, ns_byte + 9));
        assert_eq!(
            r,
            Utf16Range::new(Utf16Position::new(1, 0), Utf16Position::new(1, 9))
        );
        let clamped_end = sm.byte_to_utf16(src, usize::MAX);
        assert_eq!(clamped_end, Utf16Position::new(2, 0));
        assert_eq!(
            sm.utf16_to_byte(src, Utf16Position::new(999, 999)),
            src.len()
        );
    }
}

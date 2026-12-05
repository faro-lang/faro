//! Version-locked, token-budgeted `.faro` v0.2 language & workflow guide (`faro_guide`).

mod content;

use std::fmt::Write as _;

use crate::v02::LANGUAGE_VERSION;
use crate::v02::query::{OutputFormat, estimate_tokens, json_str};

pub use content::{EXAMPLE_FARO_SOURCE, EXAMPLE_MANIFEST, EXAMPLE_OPLINES};

/// Minimum token budget required for `faro_guide` in line mode (`E_BUDGET`).
pub const MIN_GUIDE_LINE_TOKENS: usize = 80;

/// Minimum token budget required for `faro_guide` in JSON mode (`E_BUDGET`).
pub const MIN_GUIDE_JSON_TOKENS: usize = 160;

/// Default token budget for [`GuideRequest`].
pub const DEFAULT_GUIDE_TOKENS: usize = 2000;

/// Supported topics for `faro_guide` and `faro guide`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum GuideTopic {
    /// High-level workflow and core v0.2 mental model.
    #[default]
    Overview,
    /// `.faro` v0.2 grammar, types, nested schemas, ports, machines, and scoped flow blocks.
    Syntax,
    /// `E0`–`E3` + `z3` verification semantics and pessimistic defaults.
    Semantics,
    /// Built-in `std::*` macros and patterns.
    Std,
    /// §6 op-lines for `faro_what_if` and `faro_propose`.
    Ops,
    /// Reverse-engineering an existing codebase into `.faro` v0.2.
    ReverseEngineer,
    /// Verified, canonically formatted `.faro` v0.2 example catalog and op-lines.
    Examples,
    /// Agent MCP tool workflow (`slice` → `what_if` → `propose` → `packet`).
    Mcp,
}

impl GuideTopic {
    /// Parses a topic string (case-insensitive, accepts `-` or `_` for `reverse_engineer`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "overview" => Some(Self::Overview),
            "syntax" => Some(Self::Syntax),
            "semantics" => Some(Self::Semantics),
            "std" => Some(Self::Std),
            "ops" => Some(Self::Ops),
            "reverse_engineer" | "reverse-engineer" => Some(Self::ReverseEngineer),
            "examples" => Some(Self::Examples),
            "mcp" => Some(Self::Mcp),
            _ => None,
        }
    }

    /// Returns the canonical lowercase topic name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Syntax => "syntax",
            Self::Semantics => "semantics",
            Self::Std => "std",
            Self::Ops => "ops",
            Self::ReverseEngineer => "reverse_engineer",
            Self::Examples => "examples",
            Self::Mcp => "mcp",
        }
    }

    /// Returns all supported guide topics in deterministic display order.
    #[must_use]
    pub const fn all() -> &'static [Self] {
        &[
            Self::Overview,
            Self::Syntax,
            Self::Semantics,
            Self::Std,
            Self::Ops,
            Self::ReverseEngineer,
            Self::Examples,
            Self::Mcp,
        ]
    }
}

/// Structured input to [`run_guide`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideRequest {
    /// Requested documentation topic.
    pub topic: GuideTopic,
    /// Token budget cap.
    pub max_tokens: usize,
    /// Output format (`Line` or `Json`).
    pub format: OutputFormat,
}

impl Default for GuideRequest {
    fn default() -> Self {
        Self {
            topic: GuideTopic::Overview,
            max_tokens: DEFAULT_GUIDE_TOKENS,
            format: OutputFormat::Line,
        }
    }
}

/// Deterministic, token-budgeted output of [`run_guide`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideResult {
    /// Rendered topic.
    pub topic: GuideTopic,
    /// Locked `.faro` language version (`"0.2"`).
    pub version: &'static str,
    /// Estimated tokens used.
    pub tokens_used: usize,
    /// Caller token cap.
    pub max_tokens: usize,
    /// `true` when lines were dropped to respect `max_tokens`.
    pub truncated: bool,
    /// `true` when `max_tokens` was below the format minimum.
    pub budget_error: bool,
    /// Complete list of supported topic names.
    pub available_topics: Vec<&'static str>,
    /// Final rendered document.
    pub rendered: String,
}

/// Renders the requested `.faro` v0.2 guide topic within `req.max_tokens` deterministically.
#[must_use]
pub fn run_guide(req: &GuideRequest) -> GuideResult {
    let available_topics: Vec<&'static str> =
        GuideTopic::all().iter().map(|t| t.as_str()).collect();
    let min_budget = match req.format {
        OutputFormat::Line => MIN_GUIDE_LINE_TOKENS,
        OutputFormat::Json => MIN_GUIDE_JSON_TOKENS,
    };
    if req.max_tokens < min_budget {
        let rendered = match req.format {
            OutputFormat::Line => format!(
                "ERROR E_BUDGET max_tokens={} below minimum {min_budget}",
                req.max_tokens
            ),
            OutputFormat::Json => format!(
                "{{\"error\":\"E_BUDGET\",\"message\":{},\"min_tokens\":{min_budget},\"max_tokens\":{}}}",
                json_str(&format!(
                    "max_tokens {} below minimum {min_budget}",
                    req.max_tokens
                )),
                req.max_tokens
            ),
        };
        let tokens_used = estimate_tokens(&rendered);
        return GuideResult {
            topic: req.topic,
            version: LANGUAGE_VERSION,
            tokens_used,
            max_tokens: req.max_tokens,
            truncated: false,
            budget_error: true,
            available_topics,
            rendered,
        };
    }

    let full_body = content::topic_body(req.topic);
    let lines: Vec<&str> = full_body.lines().collect();
    let (rendered, truncated, tokens_used) = match req.format {
        OutputFormat::Line => {
            render_guide_line(req.topic, &available_topics, &lines, req.max_tokens)
        }
        OutputFormat::Json => {
            render_guide_json(req.topic, &available_topics, &lines, req.max_tokens)
        }
    };

    GuideResult {
        topic: req.topic,
        version: LANGUAGE_VERSION,
        tokens_used,
        max_tokens: req.max_tokens,
        truncated,
        budget_error: false,
        available_topics,
        rendered,
    }
}

fn format_guide_line_doc(
    topic: GuideTopic,
    topics_line: &str,
    body: &str,
    tok_used: usize,
    max_tokens: usize,
    truncated: bool,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "GUIDE topic={} faro={LANGUAGE_VERSION} tok={tok_used}/{max_tokens} truncated={truncated}",
        topic.as_str()
    );
    let _ = writeln!(out, "TOPICS {topics_line}");
    if !body.is_empty() {
        out.push_str(body);
        if !body.ends_with('\n') {
            out.push('\n');
        }
    }
    if truncated {
        let _ = writeln!(
            out,
            "MORE call faro_guide(topic:\"{}\") with higher max_tokens",
            topic.as_str()
        );
    }
    out
}

fn render_guide_line(
    topic: GuideTopic,
    available_topics: &[&str],
    lines: &[&str],
    max_tokens: usize,
) -> (String, bool, usize) {
    let topics_line = available_topics.join(" ");
    let full_body = lines.join("\n");
    let full_candidate = stabilize_line_header(topic, &topics_line, &full_body, max_tokens, false);
    let full_tok = estimate_tokens(&full_candidate);
    if full_tok <= max_tokens {
        return (full_candidate, false, full_tok);
    }

    let mut lo = 0usize;
    let mut hi = lines.len();
    let mut best: Option<(String, usize)> = None;
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let partial = lines[..mid].join("\n");
        let candidate = stabilize_line_header(topic, &topics_line, &partial, max_tokens, true);
        let tok = estimate_tokens(&candidate);
        if tok <= max_tokens {
            best = Some((candidate, tok));
            if mid == lines.len() {
                break;
            }
            lo = mid + 1;
        } else {
            if mid == 0 {
                break;
            }
            hi = mid - 1;
        }
    }

    if let Some((doc, tok)) = best {
        (doc, true, tok)
    } else {
        let fallback = stabilize_line_header(topic, &topics_line, "", max_tokens, true);
        let tok = estimate_tokens(&fallback);
        (fallback, true, tok)
    }
}

fn stabilize_line_header(
    topic: GuideTopic,
    topics_line: &str,
    body: &str,
    max_tokens: usize,
    truncated: bool,
) -> String {
    let mut guess = 0usize;
    for _ in 0..3 {
        let s = format_guide_line_doc(topic, topics_line, body, guess, max_tokens, truncated);
        let actual = estimate_tokens(&s);
        if actual == guess {
            return s;
        }
        guess = actual;
    }
    format_guide_line_doc(topic, topics_line, body, guess, max_tokens, truncated)
}

fn format_guide_json_doc(
    topic: GuideTopic,
    available_topics: &[&str],
    body: &str,
    tok_used: usize,
    max_tokens: usize,
    truncated: bool,
) -> String {
    let topics_json: Vec<String> = available_topics.iter().map(|t| json_str(t)).collect();
    let more_field = if truncated {
        format!(
            ",\"more\":{}",
            json_str(&format!(
                "call faro_guide(topic:\"{}\") with higher max_tokens",
                topic.as_str()
            ))
        )
    } else {
        String::new()
    };
    format!(
        "{{\"topic\":{},\"faro\":{},\"tok_used\":{tok_used},\"tok_cap\":{max_tokens},\"truncated\":{truncated},\"topics\":[{}],\"body\":{}{more_field}}}",
        json_str(topic.as_str()),
        json_str(LANGUAGE_VERSION),
        topics_json.join(","),
        json_str(body),
    )
}

fn stabilize_json_doc(
    topic: GuideTopic,
    available_topics: &[&str],
    body: &str,
    max_tokens: usize,
    truncated: bool,
) -> String {
    let mut guess = 0usize;
    for _ in 0..3 {
        let s = format_guide_json_doc(topic, available_topics, body, guess, max_tokens, truncated);
        let actual = estimate_tokens(&s);
        if actual == guess {
            return s;
        }
        guess = actual;
    }
    format_guide_json_doc(topic, available_topics, body, guess, max_tokens, truncated)
}

fn render_guide_json(
    topic: GuideTopic,
    available_topics: &[&str],
    lines: &[&str],
    max_tokens: usize,
) -> (String, bool, usize) {
    let full_body = lines.join("\n");
    let full_candidate = stabilize_json_doc(topic, available_topics, &full_body, max_tokens, false);
    let full_tok = estimate_tokens(&full_candidate);
    if full_tok <= max_tokens {
        return (full_candidate, false, full_tok);
    }

    let mut lo = 0usize;
    let mut hi = lines.len();
    let mut best: Option<(String, usize)> = None;
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let partial = lines[..mid].join("\n");
        let candidate = stabilize_json_doc(topic, available_topics, &partial, max_tokens, true);
        let tok = estimate_tokens(&candidate);
        if tok <= max_tokens {
            best = Some((candidate, tok));
            if mid == lines.len() {
                break;
            }
            lo = mid + 1;
        } else {
            if mid == 0 {
                break;
            }
            hi = mid - 1;
        }
    }

    if let Some((doc, tok)) = best {
        (doc, true, tok)
    } else {
        let fallback = stabilize_json_doc(topic, available_topics, "", max_tokens, true);
        let tok = estimate_tokens(&fallback);
        (fallback, true, tok)
    }
}

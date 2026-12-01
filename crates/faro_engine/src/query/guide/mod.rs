//! Version-locked, token-budgeted `.faro` language & workflow guide (`faro_guide` / `faro guide`).

mod content;

use std::fmt::Write as _;

use crate::LANGUAGE_VERSION;
use crate::query::{OutputFormat, estimate_tokens, json_str};

/// Minimum token budget required for `faro_guide` in line mode (`E_BUDGET`).
pub const MIN_GUIDE_LINE_TOKENS: usize = 80;

/// Minimum token budget required for `faro_guide` in JSON mode (`E_BUDGET`).
pub const MIN_GUIDE_JSON_TOKENS: usize = 160;

/// Default token budget for [`GuideRequest`].
pub const DEFAULT_GUIDE_TOKENS: usize = 2000;

/// Supported topics for `faro_guide` and `faro guide`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum GuideTopic {
    #[default]
    Overview,
    Syntax,
    Semantics,
    Std,
    Ops,
    ReverseEngineer,
    Examples,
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
    pub topic: GuideTopic,
    pub max_tokens: usize,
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
    pub topic: GuideTopic,
    pub version: &'static str,
    pub tokens_used: usize,
    pub max_tokens: usize,
    pub truncated: bool,
    pub budget_error: bool,
    pub available_topics: Vec<&'static str>,
    pub rendered: String,
}

/// Renders the requested `.faro` guide topic within `req.max_tokens` deterministically.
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

    // Binary search largest prefix of whole lines that fits within `max_tokens`.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::check::e3::ProofOptions;
    use crate::diag::Severity;
    use crate::json::parse_json;
    use crate::{format_source, parse_file, parse_opline, prove_catalog};

    /// Must-Fail #1: Every embedded `.faro` snippet, `faro.toml`, and op-line parses, formats
    /// idempotently, and proves cleanly with `--vacuity` (0 errors, 0 warnings, 0 vacuous invariants).
    #[test]
    fn guide_snippets_parse_format_manifest_and_prove_vacuity_clean() {
        let manifest = Catalog::parse_manifest_str(content::EXAMPLE_MANIFEST)
            .expect("embedded faro.toml must parse");
        assert_eq!(manifest.name, "billing_example");
        assert_eq!(manifest.faro_version, "0.1");
        assert_eq!(manifest.root, ".faro");
        assert_eq!(manifest.libs.get("std").map(String::as_str), Some("0.1"));

        let parsed = parse_file(content::EXAMPLE_FARO_SOURCE);
        assert!(
            parsed.diagnostics.is_empty(),
            "embedded .faro parse diagnostics: {:?}",
            parsed.diagnostics
        );
        assert!(parsed.value.is_some(), "embedded .faro must yield AST");

        let formatted = format_source(content::EXAMPLE_FARO_SOURCE)
            .expect("embedded .faro must format cleanly");
        assert_eq!(
            formatted,
            content::EXAMPLE_FARO_SOURCE,
            "embedded .faro example must already be in canonical `faro fmt` form"
        );

        for op in content::EXAMPLE_OPLINES {
            let op_res = parse_opline(op);
            assert!(
                op_res.diagnostics.is_empty() && op_res.value.is_some(),
                "embedded op-line `{op}` failed to parse: {:?}",
                op_res.diagnostics
            );
        }

        let catalog = Catalog::from_sources(
            &manifest.name,
            &[(content::EXAMPLE_FARO_PATH, content::EXAMPLE_FARO_SOURCE)],
        );
        assert!(
            catalog.diagnostics.is_empty(),
            "catalog load diagnostics: {:?}",
            catalog.diagnostics
        );
        let report = prove_catalog(
            &catalog,
            ProofOptions {
                check_vacuity: true,
                ..ProofOptions::default()
            },
        );
        assert_eq!(
            report.count(Severity::Error),
            0,
            "example catalog errors: {:?}",
            report.diagnostics
        );
        assert_eq!(
            report.count(Severity::Warning),
            0,
            "example catalog warnings: {:?}",
            report.diagnostics
        );
        assert!(
            !report.e3.vacuity.is_empty(),
            "example catalog must check vacuity on invariants"
        );
        assert!(
            report.e3.vacuity.iter().all(|v| v.killed_by.is_some()),
            "example catalog has vacuous invariant(s): {:?}",
            report.e3.vacuity
        );
    }

    /// Must-Fail #2 (guide half): All 8 topics are byte-deterministic and strictly honor
    /// `max_tokens` in both `line` and `json` modes.
    #[test]
    fn guide_topics_deterministic_and_budget_enforced() {
        for &topic in GuideTopic::all() {
            assert_eq!(GuideTopic::parse(topic.as_str()), Some(topic));
            for format in [OutputFormat::Line, OutputFormat::Json] {
                let req = GuideRequest {
                    topic,
                    max_tokens: DEFAULT_GUIDE_TOKENS,
                    format,
                };
                let r1 = run_guide(&req);
                let r2 = run_guide(&req);
                assert_eq!(
                    r1, r2,
                    "non-deterministic guide output for {topic:?} {format:?}"
                );
                assert!(!r1.budget_error);
                assert!(r1.tokens_used <= req.max_tokens);
                if format == OutputFormat::Json {
                    let v = parse_json(&r1.rendered).expect("valid JSON");
                    assert_eq!(
                        v.get("topic").and_then(|x| x.as_str()),
                        Some(topic.as_str())
                    );
                    assert_eq!(v.get("faro").and_then(|x| x.as_str()), Some("0.1"));
                }
            }
        }
        assert_eq!(
            GuideTopic::parse("reverse-engineer"),
            Some(GuideTopic::ReverseEngineer)
        );
        assert_eq!(GuideTopic::parse("nonexistent"), None);

        // Below minimum budget -> budget_error
        let bad_line = run_guide(&GuideRequest {
            topic: GuideTopic::Overview,
            max_tokens: 79,
            format: OutputFormat::Line,
        });
        assert!(bad_line.budget_error);
        assert!(bad_line.rendered.contains("E_BUDGET"));

        let bad_json = run_guide(&GuideRequest {
            topic: GuideTopic::Overview,
            max_tokens: 159,
            format: OutputFormat::Json,
        });
        assert!(bad_json.budget_error);
        let bj = parse_json(&bad_json.rendered).expect("valid E_BUDGET JSON");
        assert_eq!(bj.get("error").and_then(|x| x.as_str()), Some("E_BUDGET"));

        // Tight budget 180 -> truncates cleanly in both Line and JSON with tokens_used <= 180
        for format in [OutputFormat::Line, OutputFormat::Json] {
            let tight = run_guide(&GuideRequest {
                topic: GuideTopic::Examples,
                max_tokens: 180,
                format,
            });
            assert!(!tight.budget_error);
            assert!(tight.truncated, "expected truncation at 180 for {format:?}");
            assert!(
                tight.tokens_used <= 180,
                "tokens_used={} exceeded 180 for {format:?}",
                tight.tokens_used
            );
            assert_eq!(estimate_tokens(&tight.rendered), tight.tokens_used);
            if format == OutputFormat::Json {
                let v = parse_json(&tight.rendered).expect("valid tight JSON");
                assert_eq!(
                    v.get("truncated").and_then(crate::json::JsonValue::as_bool),
                    Some(true)
                );
                assert!(
                    v.get("more")
                        .and_then(crate::json::JsonValue::as_str)
                        .is_some()
                );
            }
        }
    }
}

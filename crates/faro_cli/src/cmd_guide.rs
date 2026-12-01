//! CLI subcommand `faro guide [topic] [--max-tokens N] [--format line|json]`.

use std::io::Write;
use std::process::ExitCode;

use faro_engine::query::guide::{GuideRequest, GuideTopic, run_guide};

use crate::{parse_output_format, take_flag_value};

/// Runs `faro guide`, printing the version-locked `.faro` language, semantics, op-line, MCP, or
/// reverse-engineering guide within `max_tokens`.
pub fn run_guide_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let mut req = GuideRequest::default();
    let mut topic_set = false;
    let mut i = 0;
    while i < args.len() {
        let parsed: Result<usize, String> = match args[i].as_str() {
            "--max-tokens" => take_flag_value(args, i, "--max-tokens").and_then(|v| {
                let mt: usize = v
                    .parse()
                    .map_err(|_| format!("invalid `--max-tokens` value `{v}`"))?;
                req.max_tokens = mt;
                Ok(2)
            }),
            "--format" => take_flag_value(args, i, "--format").and_then(|v| {
                req.format = parse_output_format(v)?;
                Ok(2)
            }),
            other if !other.starts_with('-') => {
                if topic_set {
                    Err(format!("unexpected positional argument `{other}`"))
                } else {
                    GuideTopic::parse(other).map_or_else(
                        || {
                            let valid = GuideTopic::all()
                                .iter()
                                .map(|t| t.as_str())
                                .collect::<Vec<_>>()
                                .join(", ");
                            Err(format!(
                                "unknown guide topic `{other}` (expected one of: {valid})"
                            ))
                        },
                        |t| {
                            req.topic = t;
                            topic_set = true;
                            Ok(1)
                        },
                    )
                }
            }
            unknown => Err(format!("unknown flag `{unknown}` for `faro guide`")),
        };
        match parsed {
            Ok(step) => i += step,
            Err(msg) => {
                let _ = writeln!(stderr, "error: {msg}");
                return ExitCode::FAILURE;
            }
        }
    }

    let res = run_guide(&req);
    let _ = write!(stdout, "{}", res.rendered);
    if !res.rendered.ends_with('\n') {
        let _ = writeln!(stdout);
    }
    if res.budget_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

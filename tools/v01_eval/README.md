# Faro Studio v0.1 Exit-Gate Evaluation Harness (`tools/v01_eval/`)

Zero-dependency (Python 3 stdlib + pure-`std` Rust + zero-NuGet `.NET 8.0`) local deterministic evaluation and offline replay suite for Faro Studio's Weeks 5–6 v0.1 Exit Gate (`docs/phase1/04-v0.1-evaluation.md`).

Never makes network or LLM calls during scoring or replay.

## Components

1. **Trial 1 — Authoring Cost & Blind Bug-Replay (`authoring/`, `score_authoring.py`):**
   - Hybrid 3-flow corpus (`corpus_manifest.json` + SHA-256 verified snapshots):
     - `flow1_v1_session_reaper` (Rust, `faro-studio` `v1-archive@1f6916f`, labeled *internal unfixed snapshot*)
     - `flow2_oss_csharp_wolverine_outbox` (C#, `JasperFx/wolverine#5439`, MIT, pre-fix `084c9eb...` → fix `4697d0c...`)
     - `flow3_oss_rust_hyperswitch_payouts` (Rust, `juspay/hyperswitch#14931`, Apache-2.0, pre-fix `37dc60a...` → fix `a9b1d71...`)
   - Enforces strict blindness (`tool_calls == 0`, zero forbidden `ground_truth.json` tokens in `prompt_bundle/`).
   - Verifies strict EBNF parse (`tools/faro_ref/faro_strict_parse.py`), `faro fmt --check`, and live `z3` `faro prove --vacuity --assumption-sensitivity --format json` (parsing both stdout JSON and stderr `cex [...]` traces).
   - Reports all 4 non-gameable size ratios (`spec_tokens_all`, `spec_tokens_normative`, UTF-8 bytes, non-blank LOC).
   - Human review worksheet & HTML/Mermaid renders: `authoring/human_review_worksheet.md`, `authoring/human_review.json`, `authoring/review/*.html`.

2. **Trial 2 — Controlled Rust + C# A/B Bug-Prevention (`ab/`, `build_ab_prompts.py`, `ab_runners.py`, `score_ab.py`):**
   - 6 symmetric tasks (3 Rust + 3 C# `.NET 8.0` LTS, pinned via `csharp_common/global.json` + empty `NuGet.config`), grounded 1:1 in verified `.faro` contracts across `examples/acme-platform` and `examples/webhook-showcase`:
     - `AB-01_rust_checkout` (`App::Commerce::Checkout::checkout_flow`)
     - `AB-02_rust_oauth_refresh` (`App::Security::Authentication::OAuth::refresh_session_flow`)
     - `AB-03_rust_telemetry_worker` (`App::Pipeline::Workers::process_telemetry_flow`)
     - `AB-04_csharp_refund` (`App::Commerce::Checkout::refund_flow`)
     - `AB-05_csharp_webhook_settle` (`App::Payments::Settlement::handle_settlement_flow`)
     - `AB-06_csharp_checkout` (`App::Commerce::Checkout::checkout_flow`)
   - Each task includes `oracle/` (100% visible + 100% held-out PASS) and `buggy/` (100% visible smoke PASS, fails 6–8/10 held-out fault probes).
   - Four recorded experiments preserved side-by-side (96 total trajectories):
     - **Experiment 2A (`ab/prompts/`, `ab/runs/`):** Detailed-Spec Control (`prd.md`) vs. v0.1 Faro Treatment (24 trajectories).
     - **Addendum Experiment 2B (`ab/prompts_2b/`, `ab/runs_2b/`):** Realistic Product-Ticket Control (`prd_ticket.md`) vs. v0.1 Faro Treatment (24 trajectories; pre-`work_package` fix).
     - **Addendum Experiment 2C (`ab/prompts_2c/`, `ab/runs_2c/`):** Shared-Bounds Product-Ticket Control (`prd_ticket_2c.md`, 100% shared public schema bounds) vs. v0.1.1 Self-Contained `work_package` Treatment with explicit `flows[]` retry/compensation/lock blueprints and deduplicated scenarios (24 trajectories).
     - **Addendum Experiment 2D (`ab/prompts_2d/`, `ab/runs_2d/`):** Shared-Bounds Product-Ticket Control (`prd_ticket_2c.md`) vs. v0.1.1 Compact Blueprint Packet (`faro packet --kind blueprint --max-tokens 2500 --format line` + 1-line `load_bearing_assumptions`, `1.40×` Control total tokens, `24/120 → 0/120` escaped bugs; 24 trajectories).

## Running Offline Replay

```bash
# Build release faro binary once
cargo build --release -p faro_cli

# Full offline evaluation gate (Trial 1 + Trial 2 oracles + Experiments 2A, 2B, 2C, 2D)
make verify-eval

# Individual commands
python3 -B tools/v01_eval/score_authoring.py --faro-bin target/release/faro --require-z3 --format line
python3 -B tools/v01_eval/score_ab.py --check-oracle
python3 -B tools/v01_eval/score_ab.py --runs-dir tools/v01_eval/ab/runs --format line
python3 -B tools/v01_eval/score_ab.py --runs-dir tools/v01_eval/ab/runs_2b --prompts-dir tools/v01_eval/ab/prompts_2b --format line
python3 -B tools/v01_eval/score_ab.py --runs-dir tools/v01_eval/ab/runs_2c --prompts-dir tools/v01_eval/ab/prompts_2c --format line
python3 -B tools/v01_eval/score_ab.py --runs-dir tools/v01_eval/ab/runs_2d --prompts-dir tools/v01_eval/ab/prompts_2d --format line

# Single-turn visible-smoke evaluator (used during live runs; never runs held-out tests)
python3 tools/v01_eval/score_ab.py --eval-turn AB-01_rust_checkout /path/to/solution.rs
```

## JSON Schemas & Adding External Models

- `authoring/ground_truth.json`: `{ "schema_version": "1.0", "flows": { "<flow_id>": { "provenance", "pre_fix_sha", "fix_sha", "forbidden_leak_tokens": [], "bugs": [{ "id", "bug_class", "match_codes", "match_cex_regex", "match_sensitivity_assumptions" }] } } }`
- `authoring/runs/authoring_transcripts.json`: `{ "schema_version": "1.0", "model", "flows": [{ "flow_id", "turns": [{ "turn", "tool_calls": 0, "prompt_sha256", "prompt_text", "raw_output", "files" }] }] }`
- `authoring/human_review.json`: `{ "schema_version": "1.0", "reviewer", "status": "COMPLETED"|"PENDING_HUMAN_TIMING", "flows": { "<flow_id>": { "review_minutes", "edited_clauses", "false_positives", "notes" } } }`
- `ab/runs*/<model>_<arm>_seed<N>.json`: `{ "schema_version": "1.0", "model", "arm": "control"|"treatment", "seed": 1, "tasks": [{ "task_id", "turns": [{ "turn", "tool_calls": 0, "prompt_sha256", "prompt_text", "raw_output", "solution_code", "visible_smoke_passed" }] }] }`

To benchmark additional cross-vendor models (e.g., Claude, GPT, Codex) or additional seeds, save matching run JSON files under `ab/runs_2b/` and re-run `score_ab.py --runs-dir tools/v01_eval/ab/runs_2b --prompts-dir tools/v01_eval/ab/prompts_2b`.

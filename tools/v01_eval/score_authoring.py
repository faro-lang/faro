#!/usr/bin/env python3
"""Offline deterministic scorer for Trial 1 (Authoring Cost + Blind Bug-Replay).

Zero third-party dependencies (Python 3 stdlib only). Never makes network or LLM calls.
Verifies:
  1. Snapshot SHA-256 integrity against `corpus_manifest.json`.
  2. Strict blindness audit: zero forbidden `ground_truth.json` tokens in `prompt_bundle/`,
     and `tool_calls == 0` across all turns in `runs/authoring_transcripts.json`.
  3. Strict EBNF parse (`tools/faro_ref/faro_strict_parse.py --files`), canonical formatting
     (`faro fmt --check`), and live `faro prove --vacuity --assumption-sensitivity --format json`
     (accepting exit 1 when a pre-fix blind spec is `VIOLATED`, parsing stdout JSON and stderr `cex`).
  4. Non-gameable size ratios (all tokens, normative-only tokens, UTF-8 bytes, non-blank LOC).
  5. Blind historical-bug recall, `design_only_invariants`, `trusted_contracts`, and human review.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

from common import (
    count_non_blank_lines,
    estimate_tokens,
    load_json,
    repo_root,
    run_faro,
    sha256_file,
    sha256_json,
    sha256_text,
    strip_faro_descriptions,
)


def parse_stderr_cex_blocks(stderr: str) -> list[str]:
    """Extract `cex [...]` / counterexample blocks printed to stderr by `faro prove`."""
    blocks: list[str] = []
    cur: list[str] = []
    in_cex = False
    for line in stderr.splitlines():
        if "cex" in line.lower() or "counterexample" in line.lower() or "VIOLATED" in line:
            if cur:
                blocks.append("\n".join(cur))
                cur = []
            in_cex = True
            cur.append(line)
        elif in_cex:
            if line.strip() == "":
                blocks.append("\n".join(cur))
                cur = []
                in_cex = False
            else:
                cur.append(line)
    if cur:
        blocks.append("\n".join(cur))
    return blocks


def verify_manifest_and_blindness(
    corpus_dir: Path,
    manifest: dict[str, Any],
    ground_truth: dict[str, Any],
    transcripts: dict[str, Any] | None,
) -> list[str]:
    errors: list[str] = []
    gt_flows = ground_truth.get("flows", {})
    for flow in manifest.get("flows", []):
        fid = flow["flow_id"]
        for entry in flow.get("impl_files", []) + flow.get("prompt_bundle_files", []):
            p = corpus_dir / entry["rel_path"]
            if not p.exists():
                errors.append(f"{fid}: missing snapshot file {entry['rel_path']}")
                continue
            actual = sha256_file(p)
            if actual != entry["sha256"]:
                errors.append(
                    f"{fid}: SHA-256 mismatch for {entry['rel_path']} "
                    f"(expected {entry['sha256'][:12]}, got {actual[:12]})"
                )
        if flow.get("license_file"):
            lp = corpus_dir / flow["license_file"]
            if not lp.exists():
                errors.append(f"{fid}: missing license file {flow['license_file']}")
            elif sha256_file(lp) != flow.get("license_sha256"):
                errors.append(f"{fid}: SHA-256 mismatch for {flow['license_file']}")

        # Blindness check on prompt_bundle/
        forbidden = gt_flows.get(fid, {}).get("forbidden_leak_tokens", [])
        for pb in flow.get("prompt_bundle_files", []):
            p = corpus_dir / pb["rel_path"]
            if not p.exists():
                continue
            txt = p.read_text(encoding="utf-8")
            for tok in forbidden:
                if tok in txt:
                    errors.append(
                        f"{fid}: blindness violation — forbidden token {tok!r} found in {pb['rel_path']}"
                    )

    if transcripts is not None:
        for fentry in transcripts.get("flows", []):
            fid = fentry.get("flow_id", "<unknown>")
            turns = fentry.get("turns", [])
            if not turns:
                errors.append(f"{fid}: authoring transcript has zero turns")
            for idx, turn in enumerate(turns, start=1):
                if turn.get("tool_calls") != 0:
                    errors.append(
                        f"{fid} turn {idx}: expected tool_calls == 0, got {turn.get('tool_calls')!r}"
                    )
                prompt_text = turn.get("prompt_text", "")
                prompt_sha = turn.get("prompt_sha256", "")
                if prompt_sha and sha256_text(prompt_text) != prompt_sha:
                    errors.append(
                        f"{fid} turn {idx}: prompt_sha256 mismatch against prompt_text"
                    )
                for tok in gt_flows.get(fid, {}).get("forbidden_leak_tokens", []):
                    if tok in prompt_text:
                        errors.append(
                            f"{fid} turn {idx}: blindness violation — forbidden token {tok!r} in prompt_text"
                        )
    return errors


def check_bug_reproduced(
    gt_flow: dict[str, Any],
    prove_payload: dict[str, Any],
    stderr_text: str,
) -> tuple[bool, list[str]]:
    """Determine strictly whether the blind pre-fix spec reproduced >= 1 ground-truth target bug.

    Requires BOTH a matching diagnostic code (`match_codes`) AND specific target-bug
    invariant/state evidence (`match_cex_regex`), or a matching load-bearing assumption.
    Unrelated `E_OBLIGATION_LEAK` errors on other steps must never be credited as matching
    a target concurrency/atomicity bug.
    """
    diags = prove_payload.get("diagnostics") or []
    diag_codes = {d.get("code", "") for d in diags}
    flows_out = prove_payload.get("flows") or []
    violated_flows = [
        f for f in flows_out if (f.get("status") or f.get("verdict")) == "VIOLATED"
    ]

    combined_text = "\n".join(
        [
            stderr_text,
            json.dumps(diags, sort_keys=True),
            json.dumps(violated_flows, sort_keys=True),
        ]
    )
    sens = prove_payload.get("assumption_sensitivity") or {}
    sens_entries = sens.get("entries") or sens.get("assumptions") or []
    load_bearing = [
        a.get("assumption", "")
        for a in sens_entries
        if str(a.get("status", "")).lower() == "load_bearing" or a.get("load_bearing")
    ]

    matched_ids: list[str] = []
    for bug in gt_flow.get("bugs", []):
        codes_req = set(bug.get("match_codes") or [])
        code_hit = bool(diag_codes & codes_req)
        regex_list = bug.get("match_cex_regex") or []
        cex_hit = any(re.search(rx, combined_text) for rx in regex_list) if regex_list else True
        sens_rxs = bug.get("match_sensitivity_assumptions") or []
        sens_hit = any(
            re.search(rx, a) for rx in sens_rxs for a in load_bearing
        ) if sens_rxs else False
        if (code_hit and cex_hit) or sens_hit:
            matched_ids.append(bug["id"])

    return bool(matched_ids), matched_ids


def evaluate_catalog(
    faro_bin: Path,
    strict_parser: Path,
    spec_dir: Path,
    require_z3: bool,
) -> dict[str, Any]:
    faro_files = sorted((spec_dir / ".faro").rglob("*.faro"))
    if not faro_files:
        return {"present": False, "error": f"No .faro files under {spec_dir / '.faro'}"}

    # 1. Strict Python EBNF oracle
    sp = subprocess.run(
        [sys.executable, str(strict_parser), "--files", *[str(p) for p in faro_files]],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        check=False,
    )
    strict_parse_ok = sp.returncode == 0

    # 2. `faro fmt --check`
    fmt_rc, fmt_out, fmt_err = run_faro(faro_bin, ["fmt", "--check", str(spec_dir / ".faro")])
    fmt_ok = fmt_rc == 0

    # 3. `faro prove --vacuity --assumption-sensitivity --format json`
    # Note: exit code 1 is expected when a pre-fix blind spec is VIOLATED!
    prove_rc, prove_out, prove_err = run_faro(
        faro_bin,
        ["prove", "--vacuity", "--assumption-sensitivity", "--format", "json", str(spec_dir)],
    )
    try:
        prove_payload = json.loads(prove_out)
    except json.JSONDecodeError as exc:
        return {
            "present": True,
            "strict_parse_ok": strict_parse_ok,
            "fmt_ok": fmt_ok,
            "error": f"prove JSON parse failed (rc={prove_rc}): {exc}; stderr={prove_err[:300]}",
        }

    smt_solver = prove_payload.get("smt_solver")
    if require_z3 and smt_solver != "z3":
        return {
            "present": True,
            "strict_parse_ok": strict_parse_ok,
            "fmt_ok": fmt_ok,
            "error": f"Expected smt_solver=='z3', got {smt_solver!r}",
        }

    diags = prove_payload.get("diagnostics") or []
    parse_or_e0_errors = [
        d for d in diags
        if d.get("severity") == "error"
        and d.get("code", "") not in {
            "E_INVARIANT_VIOLATED",
            "E_OBLIGATION_LEAK",
            "E_LOCK_HELD_ACROSS_EXTERNAL_IO",
            "E_LOCK_ORDER_CYCLE",
            "E_SELF_DEADLOCK",
            "E_UNATTEMPTED_CLEANUP",
            "E_NO_QUIESCENCE",
            "E_COUNTER_OVERFLOW",
            "E_CONTRACT_MISMATCH",
            "E_NULLABILITY_LEAK",
        }
    ]
    flows_out = prove_payload.get("flows") or []
    any_violated = any((f.get("status") or f.get("verdict")) == "VIOLATED" for f in flows_out)
    any_unknown = any(str(f.get("status") or f.get("verdict") or "").startswith("UNKNOWN") for f in flows_out)
    overall_verdict = (
        "COMPILE_ERROR" if parse_or_e0_errors
        else "VIOLATED" if any_violated
        else "UNKNOWN" if any_unknown
        else "PROVED" if prove_payload.get("ok")
        else "ERROR"
    )
    vac = prove_payload.get("vacuity") or {}
    sens = prove_payload.get("assumption_sensitivity") or {}
    sens_assumptions = sens.get("entries") or sens.get("assumptions") or []
    load_bearing = [
        a.get("assumption", "")
        for a in sens_assumptions
        if str(a.get("status", "")).lower() == "load_bearing" or a.get("load_bearing")
    ]
    design_only_invs = sorted({
        inv for f in flows_out for inv in (f.get("design_only_invariants") or [])
    })
    trusted_contracts = sorted({
        tc for f in flows_out for tc in (f.get("trusted_contracts") or [])
    })

    all_spec_text = "\n".join(p.read_text(encoding="utf-8") for p in faro_files)
    norm_spec_text = strip_faro_descriptions(all_spec_text)

    return {
        "present": True,
        "faro_files": [str(p.relative_to(spec_dir)) for p in faro_files],
        "strict_parse_ok": strict_parse_ok,
        "strict_parse_err": sp.stderr.strip() if not strict_parse_ok else "",
        "fmt_ok": fmt_ok,
        "fmt_err": (fmt_err or fmt_out).strip() if not fmt_ok else "",
        "prove_rc": prove_rc,
        "smt_solver": smt_solver,
        "verdict": overall_verdict,
        "errors": prove_payload.get("errors", 0),
        "warnings": prove_payload.get("warnings", 0),
        "parse_or_e0_errors": [d.get("code") for d in parse_or_e0_errors],
        "flows": [
            {
                "flow": f.get("flow") or f.get("name"),
                "verdict": f.get("status") or f.get("verdict"),
                "states": f.get("states_explored") or f.get("states"),
            }
            for f in flows_out
        ],
        "vacuity_total": int(vac.get("total", 0)),
        "vacuity_killed": int(vac.get("killed", 0)),
        "design_only_invariants": design_only_invs,
        "trusted_contracts": trusted_contracts,
        "sensitivity_total": len(sens_assumptions),
        "sensitivity_load_bearing": load_bearing,
        "cex_blocks": parse_stderr_cex_blocks(prove_err),
        "spec_tokens_all": estimate_tokens(all_spec_text),
        "spec_tokens_normative": estimate_tokens(norm_spec_text),
        "spec_bytes": len(all_spec_text.encode("utf-8")),
        "spec_non_blank_loc": count_non_blank_lines(all_spec_text),
        "_raw_payload": prove_payload,
        "_raw_stderr": prove_err,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Deterministic Trial 1 Authoring Cost & Bug-Replay Scorer")
    parser.add_argument("--faro-bin", type=Path, default=repo_root() / "target/release/faro")
    parser.add_argument("--corpus", type=Path, default=repo_root() / "tools/v01_eval/authoring")
    parser.add_argument("--require-z3", action="store_true")
    parser.add_argument("--verify-manifest-only", action="store_true")
    parser.add_argument("--format", choices=("line", "json"), default="line")
    args = parser.parse_args()

    manifest = load_json(args.corpus / "corpus_manifest.json")
    ground_truth = load_json(args.corpus / "ground_truth.json")
    transcripts_path = args.corpus / "runs" / "authoring_transcripts.json"
    transcripts = load_json(transcripts_path) if transcripts_path.exists() else None
    human_path = args.corpus / "human_review.json"
    human_review = load_json(human_path) if human_path.exists() else None

    audit_errors = verify_manifest_and_blindness(args.corpus, manifest, ground_truth, transcripts)
    if audit_errors:
        for e in audit_errors:
            sys.stderr.write(f"AUDIT FAIL: {e}\n")
        return 1

    if args.verify_manifest_only:
        summary = {
            "manifest_ok": True,
            "blind_audit_ok": True,
            "flows": [],
        }
        for flow in manifest["flows"]:
            impl_text = "\n".join(
                (args.corpus / f["rel_path"]).read_text(encoding="utf-8")
                for f in flow["impl_files"]
            )
            summary["flows"].append(
                {
                    "flow_id": flow["flow_id"],
                    "language": flow["language"],
                    "provenance": flow["provenance"],
                    "impl_tokens": estimate_tokens(impl_text),
                    "impl_bytes": len(impl_text.encode("utf-8")),
                    "impl_non_blank_loc": count_non_blank_lines(impl_text),
                }
            )
        summary["summary_sha256"] = sha256_json(summary)
        if args.format == "json":
            print(json.dumps(summary, indent=2, sort_keys=True))
        else:
            print(f"manifest_ok=True blind_audit_ok=True sha256={summary['summary_sha256'][:12]}")
            for f in summary["flows"]:
                print(
                    f"  {f['flow_id']} ({f['language']}, {f['provenance']}): "
                    f"impl_tok={f['impl_tokens']} bytes={f['impl_bytes']} loc={f['impl_non_blank_loc']}"
                )
        return 0

    strict_parser = repo_root() / "tools/faro_ref/faro_strict_parse.py"
    flow_results: list[dict[str, Any]] = []
    gt_flows = ground_truth.get("flows", {})
    hr_flows = (human_review or {}).get("flows", {})
    hr_status = (human_review or {}).get("status", "PENDING_HUMAN_TIMING")

    for flow in manifest["flows"]:
        fid = flow["flow_id"]
        impl_text = "\n".join(
            (args.corpus / f["rel_path"]).read_text(encoding="utf-8")
            for f in flow["impl_files"]
        )
        impl_tok = estimate_tokens(impl_text)
        impl_bytes = len(impl_text.encode("utf-8"))
        impl_loc = count_non_blank_lines(impl_text)

        spec_dir = args.corpus / flow["spec_dir"]
        ev = evaluate_catalog(args.faro_bin, strict_parser, spec_dir, args.require_z3)
        if not ev.get("present") or ev.get("error"):
            sys.stderr.write(f"FAIL {fid}: {ev.get('error')}\n")
            return 1

        reproduced, matched_bugs = check_bug_reproduced(
            gt_flows[fid], ev.pop("_raw_payload"), ev.pop("_raw_stderr")
        )

        # Optional repaired variant (evaluated strictly separately from blind recall!)
        repaired_dir = spec_dir / "repaired"
        repaired_eval = None
        if repaired_dir.exists() and (repaired_dir / "faro.toml").exists():
            repaired_eval = evaluate_catalog(args.faro_bin, strict_parser, repaired_dir, args.require_z3)
            repaired_eval.pop("_raw_payload", None)
            repaired_eval.pop("_raw_stderr", None)

        hr = hr_flows.get(fid, {})
        row = {
            "flow_id": fid,
            "language": flow["language"],
            "provenance": flow["provenance"],
            "repo": flow["repo"],
            "pre_fix_sha": flow["pre_fix_sha"],
            "fix_sha": flow.get("fix_sha"),
            "impl_tokens": impl_tok,
            "impl_bytes": impl_bytes,
            "impl_non_blank_loc": impl_loc,
            "spec_tokens_all": ev["spec_tokens_all"],
            "spec_tokens_normative": ev["spec_tokens_normative"],
            "spec_bytes": ev["spec_bytes"],
            "spec_non_blank_loc": ev["spec_non_blank_loc"],
            "ratio_tokens_all": round(ev["spec_tokens_all"] / impl_tok, 4),
            "ratio_tokens_normative": round(ev["spec_tokens_normative"] / impl_tok, 4),
            "ratio_bytes": round(ev["spec_bytes"] / impl_bytes, 4),
            "ratio_loc": round(ev["spec_non_blank_loc"] / impl_loc, 4),
            "strict_parse_ok": ev["strict_parse_ok"],
            "fmt_ok": ev["fmt_ok"],
            "smt_solver": ev["smt_solver"],
            "blind_verdict": ev["verdict"],
            "bug_reproduced": reproduced,
            "matched_bugs": matched_bugs,
            "vacuity_total": ev["vacuity_total"],
            "vacuity_killed": ev["vacuity_killed"],
            "design_only_invariants": ev["design_only_invariants"],
            "trusted_contracts_count": len(ev["trusted_contracts"]),
            "sensitivity_total": ev["sensitivity_total"],
            "sensitivity_load_bearing": ev["sensitivity_load_bearing"],
            "repaired": repaired_eval,
            "human_review_minutes": hr.get("review_minutes"),
            "human_edited_clauses": hr.get("edited_clauses"),
            "human_false_positives": hr.get("false_positives"),
        }
        flow_results.append(row)

    n_flows = len(flow_results)
    cost_target_pass = sum(1 for r in flow_results if r["ratio_tokens_all"] <= 0.50)
    cost_pivot_pass = sum(1 for r in flow_results if r["ratio_tokens_all"] <= 0.70)
    recall_count = sum(1 for r in flow_results if r["bug_reproduced"])
    all_strict_fmt = all(r["strict_parse_ok"] and r["fmt_ok"] for r in flow_results)

    if hr_status == "COMPLETED":
        hr_time_pass = sum(
            1 for r in flow_results
            if r["human_review_minutes"] is not None and r["human_review_minutes"] <= 25.0
        )
        fp_total = sum(int(r["human_false_positives"] or 0) for r in flow_results)
        human_gate_pass = hr_time_pass >= 2 and fp_total == 0
    else:
        hr_time_pass = None
        fp_total = None
        human_gate_pass = None

    gates = {
        "strict_parse_and_fmt_all": all_strict_fmt,
        "cost_target_0_5x_pass_count": cost_target_pass,
        "cost_target_0_5x_pass": cost_target_pass >= 2,
        "cost_pivot_0_7x_pass_count": cost_pivot_pass,
        "cost_pivot_0_7x_pass": cost_pivot_pass >= 2,
        "blind_recall_count": recall_count,
        "blind_recall_pass": recall_count >= 2,
        "human_review_status": hr_status,
        "human_review_25m_pass_count": hr_time_pass,
        "human_false_positives_total": fp_total,
        "human_review_pass": human_gate_pass,
    }

    report: dict[str, Any] = {
        "trial": "v0.1_authoring_eval",
        "flows_count": n_flows,
        "blind_audit_ok": True,
        "tool_calls_verified": 0 if transcripts is not None else None,
        "flows": flow_results,
        "gates": gates,
    }
    report["summary_sha256"] = sha256_json(report)

    if args.format == "json":
        print(json.dumps(report, indent=2, sort_keys=True))
    else:
        print(
            f"v0.1 authoring_eval (flows={n_flows}, blind_audit=OK, "
            f"tool_calls_verified={report['tool_calls_verified']}, "
            f"sha256={report['summary_sha256'][:12]}):"
        )
        for r in flow_results:
            vac_str = (
                f"{r['repaired']['vacuity_killed']}/{r['repaired']['vacuity_total']}(repaired)"
                if r["repaired"]
                else f"{r['vacuity_killed']}/{r['vacuity_total']}(blind)"
            )
            print(
                f"  {r['flow_id']} ({r['language']}, {r['provenance']})\n"
                f"    impl_tok={r['impl_tokens']}  spec_tok_all={r['spec_tokens_all']} ({r['ratio_tokens_all']:.2f}x)  "
                f"spec_tok_norm={r['spec_tokens_normative']} ({r['ratio_tokens_normative']:.2f}x)  "
                f"bytes={r['ratio_bytes']:.2f}x  loc={r['ratio_loc']:.2f}x\n"
                f"    blind_verdict={r['blind_verdict']}  bug_reproduced={'YES' if r['bug_reproduced'] else 'NO'} "
                f"({','.join(r['matched_bugs']) or 'none'})  design_only_inv={len(r['design_only_invariants'])}  "
                f"trusted_contracts={r['trusted_contracts_count']}\n"
                f"    vacuity={vac_str}  sensitivity_load_bearing={len(r['sensitivity_load_bearing'])}  "
                f"human_review_min={r['human_review_minutes']}  false_positives={r['human_false_positives']}"
            )
        print(
            f"gates: cost<=0.5x={cost_target_pass}/{n_flows} "
            f"({'PASS' if gates['cost_target_0_5x_pass'] else 'FAIL'}) | "
            f"cost<=0.7x={cost_pivot_pass}/{n_flows} "
            f"({'PASS' if gates['cost_pivot_0_7x_pass'] else 'FAIL'}) | "
            f"blind_recall={recall_count}/{n_flows} "
            f"({'PASS' if gates['blind_recall_pass'] else 'FAIL'}) | "
            f"human_review={hr_status}"
        )

    return 0 if all_strict_fmt else 1


if __name__ == "__main__":
    raise SystemExit(main())

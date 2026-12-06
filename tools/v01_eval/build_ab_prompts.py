#!/usr/bin/env python3
"""Deterministic Control & Treatment prompt generator for Trial 2 (Rust + C#).

Copies each canonical `.faro` catalog into a `TemporaryDirectory` (keeping `examples/`
strictly read-only), invokes the real `faro` binary to extract the deduplicated core
blueprint (`work_package.json` + `scenarios.json` read from `.faro/out/` + flow-scoped
`faro prove --assumption-sensitivity --format json`), logs exact per-artifact token
counts, and writes auditable Control and Treatment prompt JSONs.
"""

from __future__ import annotations

import argparse
import json
import sys
import tempfile
from pathlib import Path
from typing import Any

from common import (
    copy_catalog_to_temp,
    estimate_tokens,
    load_json,
    repo_root,
    run_faro,
    sha256_json,
    sha256_text,
    write_json,
)


def extract_faro_blueprint(
    faro_bin: Path,
    catalog_dir: Path,
    target_flow: str,
) -> dict[str, Any]:
    """Run real `faro packet` and `faro prove --assumption-sensitivity` inside a temp copy."""
    with tempfile.TemporaryDirectory(prefix="faro_ab_pkt_") as td:
        tmp_cat = copy_catalog_to_temp(catalog_dir, Path(td))

        # 1. work_package artifact on disk
        rc_wp, out_wp, err_wp = run_faro(
            faro_bin,
            ["packet", str(tmp_cat), "--target", target_flow, "--kind", "work_package", "--format", "json"],
        )
        if rc_wp != 0:
            raise RuntimeError(f"faro packet work_package failed for {target_flow}: {err_wp or out_wp}")
        wp_meta = json.loads(out_wp)
        wp_rel = wp_meta.get("artifact_path") or wp_meta.get("path")
        if not wp_rel:
            wp_files = sorted((tmp_cat / ".faro/out").glob("*.work_package.json"))
            if not wp_files:
                raise RuntimeError(f"No .work_package.json produced for {target_flow}")
            wp_path = wp_files[0]
        else:
            wp_path = tmp_cat / wp_rel
        wp_text = json.dumps(json.loads(wp_path.read_text(encoding="utf-8")), separators=(",", ":"), sort_keys=True)

        # 2. scenarios artifact on disk
        rc_sc, out_sc, err_sc = run_faro(
            faro_bin,
            ["packet", str(tmp_cat), "--target", target_flow, "--kind", "scenarios", "--format", "json"],
        )
        if rc_sc != 0:
            raise RuntimeError(f"faro packet scenarios failed for {target_flow}: {err_sc or out_sc}")
        sc_meta = json.loads(out_sc)
        sc_rel = sc_meta.get("artifact_path") or sc_meta.get("path")
        if not sc_rel:
            sc_files = sorted((tmp_cat / ".faro/out").glob("*.scenarios.json"))
            if not sc_files:
                raise RuntimeError(f"No .scenarios.json produced for {target_flow}")
            sc_path = sc_files[0]
        else:
            sc_path = tmp_cat / sc_rel
        sc_text = json.dumps(json.loads(sc_path.read_text(encoding="utf-8")), separators=(",", ":"), sort_keys=True)

        # 3. assumption sensitivity + trusted contracts scoped to target flow/namespace
        rc_pr, out_pr, err_pr = run_faro(
            faro_bin,
            ["prove", "--assumption-sensitivity", "--format", "json", str(tmp_cat)],
        )
        if rc_pr != 0:
            raise RuntimeError(f"faro prove --assumption-sensitivity failed on {catalog_dir}: {err_pr or out_pr}")
        prove_json = json.loads(out_pr)
        ns_prefix = "::".join(target_flow.split("::")[:-1])
        flow_entry = next(
            (f for f in (prove_json.get("flows") or []) if f.get("flow") == target_flow),
            {},
        )
        sens_raw = prove_json.get("assumption_sensitivity") or {}
        sens_entries = sens_raw.get("entries") or []
        sens_scoped = {
            "target_flow": target_flow,
            "smt_solver": prove_json.get("smt_solver"),
            "trusted_contracts": flow_entry.get("trusted_contracts") or [],
            "design_only_invariants": flow_entry.get("design_only_invariants") or [],
            "entries": [
                {
                    "assumption": e.get("assumption"),
                    "status": e.get("status"),
                    "verdict_after": e.get("verdict_after"),
                    "breaks": e.get("breaks") or [],
                    "wired_sites": e.get("wired_sites") or [],
                }
                for e in sens_entries
                if any(target_flow in s or ns_prefix in s for s in (e.get("wired_sites") or []))
                or any(target_flow in b or ns_prefix in b for b in (e.get("broken_ids") or []))
            ],
        }
        sens_text = json.dumps(sens_scoped, separators=(",", ":"), sort_keys=True)

        return {
            "work_package_json": wp_text,
            "scenarios_json": sc_text,
            "assumption_sensitivity_json": sens_text,
            "artifact_tokens": {
                "work_package": estimate_tokens(wp_text),
                "scenarios": estimate_tokens(sc_text),
                "assumption_sensitivity": estimate_tokens(sens_text),
            },
        }


def extract_faro_compact_blueprint(
    faro_bin: Path,
    catalog_dir: Path,
    target_flow: str,
    max_tokens: int = 2500,
) -> dict[str, Any]:
    """Run real `faro packet --kind blueprint` and extract compact load-bearing assumption names."""
    with tempfile.TemporaryDirectory(prefix="faro_ab_bp_") as td:
        tmp_cat = copy_catalog_to_temp(catalog_dir, Path(td))

        rc_bp, out_bp, err_bp = run_faro(
            faro_bin,
            [
                "packet",
                str(tmp_cat),
                "--target",
                target_flow,
                "--kind",
                "blueprint",
                "--max-tokens",
                str(max_tokens),
                "--format",
                "line",
            ],
        )
        if rc_bp != 0:
            raise RuntimeError(f"faro packet blueprint failed for {target_flow}: {err_bp or out_bp}")
        bp_text = out_bp.strip()

        rc_pr, out_pr, err_pr = run_faro(
            faro_bin,
            ["prove", "--assumption-sensitivity", "--format", "json", str(tmp_cat)],
        )
        if rc_pr != 0:
            raise RuntimeError(f"faro prove --assumption-sensitivity failed on {catalog_dir}: {err_pr or out_pr}")
        prove_json = json.loads(out_pr)
        ns_prefix = "::".join(target_flow.split("::")[:-1])
        sens_entries = (prove_json.get("assumption_sensitivity") or {}).get("entries") or []
        lb_names = sorted(
            {
                str(e.get("assumption"))
                for e in sens_entries
                if e.get("status") == "load_bearing"
                and (
                    any(target_flow in s or ns_prefix in s for s in (e.get("wired_sites") or []))
                    or any(target_flow in b or ns_prefix in b for b in (e.get("broken_ids") or []))
                )
            }
        )
        lb_line = f"load_bearing_assumptions: {', '.join(lb_names) if lb_names else 'none'}"

        return {
            "blueprint_line": bp_text,
            "load_bearing_line": lb_line,
            "artifact_tokens": {
                "blueprint": estimate_tokens(bp_text),
                "load_bearing_assumptions": estimate_tokens(lb_line),
            },
        }


def build_control_prompt(task: dict[str, Any], task_dir: Path, prd_file: str = "prd.md") -> str:
    lang = task["language"]
    submit_file = task["submission_file"]
    prd = (task_dir / prd_file).read_text(encoding="utf-8")
    ports = (task_dir / task["ports_file"]).read_text(encoding="utf-8")
    stub = (task_dir / submit_file).read_text(encoding="utf-8")
    smoke = (task_dir / task["smoke_file"]).read_text(encoding="utf-8")

    return (
        f"You are an expert {lang} backend engineer implementing `{task['task_id']}`.\n"
        f"You have NO tools (`tool_calls == 0`). Output ONLY a valid JSON object with a single key:\n"
        f'`{{"solution_code": "<complete contents of {submit_file}>"}}`\n'
        f"Do NOT modify any other file (ports, types, and tests are fixed by the harness).\n"
        f"Your code must compile cleanly with zero warnings under the provided starter project and pass "
        f"both the visible smoke tests and all production edge cases, concurrency races, lock rules, "
        f"idempotency retries, and resource cleanup invariants implied by the specification.\n\n"
        f"## Engineering Specification (`{prd_file}`)\n\n{prd}\n\n"
        f"## Fixed Port Interfaces & Domain Types (`{task['ports_file']}`)\n\n"
        f"```{lang.lower()}\n{ports}\n```\n\n"
        f"## Starter Submission File (`{submit_file}`)\n\n"
        f"```{lang.lower()}\n{stub}\n```\n\n"
        f"## Visible Smoke Tests (`{task['smoke_file']}`)\n\n"
        f"```{lang.lower()}\n{smoke}\n```\n"
    )


def build_treatment_prompt(
    control_prompt: str,
    blueprint: dict[str, Any],
    include_separate_scenarios: bool = True,
    blueprint_mode: bool = False,
) -> str:
    if blueprint_mode:
        return (
            control_prompt
            + "\n## Verified Faro Blueprint (Auto-Generated from Formal Specification)\n\n"
            + "Use the formally verified compact blueprint below (flow steps, `retry[on: [...], max_attempts: N]` "
            + "where `max_attempts` is total attempts including initial call, scoped `transaction(...)` / `lock(...)` "
            + "blocks, `catch` compensation routes, lock ranks, linear obligations, invariants, port contracts, and "
            + "load-bearing relaxations) as your implementation checklist.\n\n"
            + "```faro-blueprint\n"
            + f"{blueprint['blueprint_line']}\n"
            + f"{blueprint['load_bearing_line']}\n"
            + "```\n"
        )
    if include_separate_scenarios:
        return (
            control_prompt
            + "\n## Verified Faro Blueprint (Auto-Generated from Formal Specification)\n\n"
            + "Use the formally verified work package, fault-injection scenarios, and load-bearing "
            + "assumption sensitivity ledger below as your implementation checklist.\n\n"
            + "### 1. `faro_packet` Work Package (`work_package.json`)\n"
            + f"```json\n{blueprint['work_package_json']}\n```\n\n"
            + "### 2. `faro_packet` Fault Scenarios (`scenarios.json`)\n"
            + f"```json\n{blueprint['scenarios_json']}\n```\n\n"
            + "### 3. `faro prove --assumption-sensitivity` Ledger\n"
            + f"```json\n{blueprint['assumption_sensitivity_json']}\n```\n"
        )
    return (
        control_prompt
        + "\n## Verified Faro Blueprint (Auto-Generated from Formal Specification)\n\n"
        + "Use the formally verified self-contained work package (including exact flow steps, "
        + "retry limits, lock spans, compensation routing, invariants, and scenarios) and the "
        + "load-bearing assumption sensitivity ledger below as your implementation checklist.\n\n"
        + "### 1. `faro_packet` Work Package (`work_package.json`)\n"
        + f"```json\n{blueprint['work_package_json']}\n```\n\n"
        + "### 2. `faro prove --assumption-sensitivity` Ledger\n"
        + f"```json\n{blueprint['assumption_sensitivity_json']}\n```\n"
    )


def main() -> int:
    parser = argparse.ArgumentParser(description="Build deterministic Control & Treatment prompts for Trial 2")
    parser.add_argument("--faro-bin", type=Path, default=repo_root() / "target/release/faro")
    parser.add_argument("--tasks-dir", type=Path, default=repo_root() / "tools/v01_eval/ab/tasks")
    parser.add_argument("--manifest", type=Path, default=repo_root() / "tools/v01_eval/ab/tasks_manifest.json")
    parser.add_argument("--prd-file", default="prd.md")
    parser.add_argument("--out-dir", type=Path, default=repo_root() / "tools/v01_eval/ab/prompts")
    parser.add_argument(
        "--no-duplicate-scenarios",
        action="store_true",
        help="Omit separate scenarios.json block when work_package.json already includes top-level scenarios",
    )
    parser.add_argument(
        "--blueprint-mode",
        action="store_true",
        help="Emit compact `faro packet --kind blueprint` line DSL + 1-line load-bearing assumptions instead of verbose JSON",
    )
    args = parser.parse_args()

    manifest = load_json(args.manifest)
    args.out_dir.mkdir(parents=True, exist_ok=True)
    audit_rows: list[dict[str, Any]] = []

    for task in manifest["tasks"]:
        tid = task["task_id"]
        task_dir = args.tasks_dir / tid
        cat_dir = repo_root() / task["catalog"]
        control_text = build_control_prompt(task, task_dir, args.prd_file)
        if args.blueprint_mode:
            blueprint = extract_faro_compact_blueprint(args.faro_bin, cat_dir, task["target_flow"])
        else:
            blueprint = extract_faro_blueprint(args.faro_bin, cat_dir, task["target_flow"])
        treatment_text = build_treatment_prompt(
            control_text,
            blueprint,
            include_separate_scenarios=not args.no_duplicate_scenarios,
            blueprint_mode=args.blueprint_mode,
        )

        # Leakage guards
        for forbidden in ("held_out", "FaultTests", "faults.rs", "FARO_PROBE_JSON"):
            if forbidden in control_text or forbidden in treatment_text:
                sys.stderr.write(f"FAIL {tid}: forbidden held-out string {forbidden!r} leaked into prompt\n")
                return 1
        for faro_marker in ("work_package.json", "scenarios.json", "assumption_sensitivity", "FARO blueprint"):
            if faro_marker in control_text:
                sys.stderr.write(f"FAIL {tid}: Faro artifact marker {faro_marker!r} leaked into Control prompt\n")
                return 1

        ctrl_obj = {
            "task_id": tid,
            "arm": "control",
            "language": task["language"],
            "submission_file": task["submission_file"],
            "prompt_tokens": estimate_tokens(control_text),
            "prompt_sha256": sha256_text(control_text),
            "prompt_text": control_text,
        }
        trt_obj = {
            "task_id": tid,
            "arm": "treatment",
            "language": task["language"],
            "submission_file": task["submission_file"],
            "target_flow": task["target_flow"],
            "prompt_tokens": estimate_tokens(treatment_text),
            "faro_overhead_tokens": estimate_tokens(treatment_text) - estimate_tokens(control_text),
            "artifact_tokens": blueprint["artifact_tokens"],
            "prompt_sha256": sha256_text(treatment_text),
            "prompt_text": treatment_text,
        }
        write_json(args.out_dir / f"{tid}_control.json", ctrl_obj)
        write_json(args.out_dir / f"{tid}_treatment.json", trt_obj)

        audit_rows.append(
            {
                "task_id": tid,
                "language": task["language"],
                "control_tokens": ctrl_obj["prompt_tokens"],
                "treatment_tokens": trt_obj["prompt_tokens"],
                "faro_overhead_tokens": trt_obj["faro_overhead_tokens"],
                "artifact_tokens": blueprint["artifact_tokens"],
                "control_sha256": ctrl_obj["prompt_sha256"],
                "treatment_sha256": trt_obj["prompt_sha256"],
            }
        )

    audit = {"tasks": audit_rows}
    audit["summary_sha256"] = sha256_json(audit)
    write_json(args.out_dir / "prompt_token_audit.json", audit)

    print(f"Built {len(audit_rows)} Control + Treatment prompt pairs (sha256={audit['summary_sha256'][:12]}):")
    for r in audit_rows:
        at = r["artifact_tokens"]
        if args.blueprint_mode:
            detail = f"bp:{at['blueprint']} + lb:{at['load_bearing_assumptions']}"
        else:
            detail = f"wp:{at['work_package']} + sc:{at['scenarios']} + sens:{at['assumption_sensitivity']}"
        print(
            f"  {r['task_id']} ({r['language']}): ctrl={r['control_tokens']} tok | "
            f"trt={r['treatment_tokens']} tok (+{r['faro_overhead_tokens']} = {detail})"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

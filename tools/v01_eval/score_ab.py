#!/usr/bin/env python3
"""Deterministic offline Trial 2 A/B Bug-Prevention Scorer & Exit-Gate Evaluator.

Zero third-party dependencies (Python 3 stdlib only). Never makes network or LLM calls.
Supports:
  --check-oracle              Self-verify all 6 tasks (Rust + C#): 6/6 oracles pass 100%
                              visible + held-out; 6/6 buggy baselines pass 100% visible smoke
                              and fail >= 3 held-out fault probes.
  --eval-turn TASK_ID FILE    Evaluate a single live turn (visible smoke tests ONLY; never
                              runs or leaks held-out fault probes).
  --runs-dir DIR              Deterministically replay all recorded A/B runs, enforce
                              `tool_calls == 0`, compute dual escaped-bug metrics, per-language
                              and per-bug-class breakdowns, paired task deltas, and summary_sha256.
  --authoring-report JSON     Optional Trial 1 JSON report to compute automated 3-way verdict
                              (`GO` | `PIVOT_CODE_TO_FARO` | `STOP_RETHINK_L3`).
"""

from __future__ import annotations

import argparse
import json
import sys
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

from ab_runners import TaskRunnerPool
from common import estimate_tokens, load_json, repo_root, sha256_json, sha256_text


def compute_exit_gate_verdict(
    authoring_report: dict[str, Any],
    ab_report: dict[str, Any],
) -> dict[str, Any]:
    """Mechanical 3-way exit-gate predicate (zero manual override; per 03 §5 & phase1/03 §6)."""
    ag = authoring_report["gates"]
    abg = ab_report["gates"]

    recall_pass = bool(ag["blind_recall_pass"])
    ab_pass = bool(abg["reduction_50pct_pass"])
    cost_pivot_pass = bool(ag["cost_pivot_0_7x_pass"])
    hr_status = ag["human_review_status"]
    hr_pass = ag["human_review_pass"]

    if not recall_pass or not ab_pass:
        verdict = "STOP_RETHINK_L3"
        reason = (
            "Blind historical-bug recall (<2/3) or A/B bug-reduction (<50%) failed; "
            "stop and re-examine L3 bug-class semantics / packet design before any UI."
        )
    elif not cost_pivot_pass or (hr_status == "COMPLETED" and not hr_pass):
        verdict = "PIVOT_CODE_TO_FARO"
        reason = (
            "Recall and A/B prevention passed, but authoring cost (>0.7x on >=2/3 flows) "
            "or human review gate failed; invest in code->.faro extraction before web canvas."
        )
    elif hr_status != "COMPLETED":
        verdict = "PROVISIONAL_GO_PENDING_HUMAN_REVIEW"
        reason = (
            "All automated gates (recall, authoring token cost, A/B bug prevention, live Z3 vacuity, "
            "determinism) passed; awaiting human review minutes & FP triage in human_review.json."
        )
    else:
        verdict = "GO"
        reason = (
            "All v0.1 exit-gate criteria passed (golden/vacuity/determinism, blind recall >=2/3, "
            "authoring cost <=0.7x, human review <=25m/flow with 0 FP, A/B bug reduction >=50%)."
        )

    return {
        "verdict": verdict,
        "reason": reason,
        "inputs": {
            "recall_pass": recall_pass,
            "ab_pass": ab_pass,
            "cost_target_0_5x_pass": bool(ag["cost_target_0_5x_pass"]),
            "cost_pivot_0_7x_pass": cost_pivot_pass,
            "human_review_status": hr_status,
            "human_review_pass": hr_pass,
        },
    }


def run_check_oracle(manifest: dict[str, Any], ab_root: Path, tasks_dir: Path) -> int:
    tasks = manifest["tasks"]
    failures: list[str] = []

    with TaskRunnerPool(ab_root) as pool:
        def _check_one(task: dict[str, Any]) -> tuple[str, dict[str, Any], dict[str, Any]]:
            tid = task["task_id"]
            tdir = tasks_dir / tid
            oracle_code = (tdir / task["oracle_file"]).read_text(encoding="utf-8")
            buggy_code = (tdir / task["buggy_file"]).read_text(encoding="utf-8")
            or_res = pool.evaluate_candidate(task, tdir, oracle_code, True, "oracle")
            bg_res = pool.evaluate_candidate(task, tdir, buggy_code, True, "buggy")
            return tid, or_res, bg_res

        with ThreadPoolExecutor(max_workers=3) as ex:
            results = list(ex.map(_check_one, tasks))

    for task, (tid, or_res, bg_res) in zip(tasks, results):
        expected_probes = int(task["held_out_probe_count"])
        or_cases = or_res["held_out_cases"]
        or_passed = sum(1 for c in or_cases if c["passed"])
        bg_cases = bg_res["held_out_cases"]
        bg_failed = [c for c in bg_cases if not c["passed"]]
        bg_failed_classes = sorted({c["bug_class"] for c in bg_failed})

        if not or_res["compiled"] or not or_res["smoke_passed"] or or_res["held_out_timeout"]:
            failures.append(
                f"{tid} oracle failed compile/smoke/timeout: compiled={or_res['compiled']} "
                f"smoke={or_res['smoke_passed']} timeout={or_res['held_out_timeout']} "
                f"fb={or_res['smoke_feedback'][:300]}"
            )
        elif len(or_cases) != expected_probes or or_passed != expected_probes:
            failed_ids = [f"{c['id']}({c.get('error')})" for c in or_cases if not c["passed"]]
            failures.append(
                f"{tid} oracle held-out {or_passed}/{len(or_cases)} (expected {expected_probes}): {failed_ids}"
            )

        if not bg_res["compiled"] or not bg_res["smoke_passed"]:
            failures.append(
                f"{tid} buggy baseline must pass 100% visible smoke tests: "
                f"compiled={bg_res['compiled']} smoke={bg_res['smoke_passed']} fb={bg_res['smoke_feedback'][:300]}"
            )
        elif len(bg_failed) < 3:
            failures.append(
                f"{tid} buggy baseline failed only {len(bg_failed)} held-out probes (expected >= 3)"
            )

        print(
            f"  {tid} ({task['language']}): "
            f"oracle={or_passed}/{len(or_cases)} PASS | "
            f"buggy_smoke={'PASS' if bg_res['smoke_passed'] else 'FAIL'} "
            f"buggy_caught={len(bg_failed)}/{len(bg_cases)} classes={bg_failed_classes}"
        )

    if failures:
        for f in failures:
            sys.stderr.write(f"ORACLE CHECK FAIL: {f}\n")
        return 1
    print(f"OK check-oracle: {len(tasks)}/{len(tasks)} Rust+C# oracles and buggy baselines verified.")
    return 0


def run_eval_turn(
    manifest: dict[str, Any],
    ab_root: Path,
    tasks_dir: Path,
    task_id: str,
    candidate_file: Path,
) -> int:
    matches = [t for t in manifest["tasks"] if t["task_id"] == task_id]
    if not matches:
        sys.stderr.write(f"Unknown task_id {task_id!r}\n")
        return 1
    task = matches[0]
    code = candidate_file.read_text(encoding="utf-8")
    with TaskRunnerPool(ab_root) as pool:
        res = pool.evaluate_candidate(task, tasks_dir / task_id, code, False, "turn")
    print(
        json.dumps(
            {
                "task_id": task_id,
                "compiled": res["compiled"],
                "smoke_passed": res["smoke_passed"],
                "smoke_feedback": res["smoke_feedback"],
            },
            indent=2,
            sort_keys=True,
        )
    )
    return 0 if res["smoke_passed"] else 1


def run_replay(
    manifest: dict[str, Any],
    ab_root: Path,
    tasks_dir: Path,
    runs_dir: Path,
    fmt: str,
    authoring_report_path: Path | None,
    prompts_dir: Path | None = None,
) -> int:
    task_by_id = {t["task_id"]: t for t in manifest["tasks"]}
    prompts_dir = prompts_dir or (ab_root / "prompts")
    run_files = sorted(runs_dir.glob("*.json"))
    if not run_files:
        sys.stderr.write(f"No run JSON files found in {runs_dir}\n")
        return 1

    # Load and audit every run file before executing
    jobs: list[tuple[str, str, int, dict[str, Any], dict[str, Any]]] = []
    models_seen: set[str] = set()
    seeds_seen: set[int] = set()
    for rf in run_files:
        data = load_json(rf)
        model = data["model"]
        arm = data["arm"]
        seed = int(data["seed"])
        if arm not in ("control", "treatment"):
            sys.stderr.write(f"AUDIT FAIL {rf.name}: invalid arm {arm!r}\n")
            return 1
        models_seen.add(model)
        seeds_seen.add(seed)
        seen_tids: set[str] = set()
        for t_entry in data.get("tasks", []):
            tid = t_entry["task_id"]
            if tid not in task_by_id:
                sys.stderr.write(f"AUDIT FAIL {rf.name}: unknown task_id {tid!r}\n")
                return 1
            seen_tids.add(tid)
            turns = t_entry.get("turns", [])
            if not turns or len(turns) > 3:
                sys.stderr.write(f"AUDIT FAIL {rf.name} {tid}: expected 1..3 turns, got {len(turns)}\n")
                return 1
            for ti, turn in enumerate(turns, start=1):
                if turn.get("tool_calls") != 0:
                    sys.stderr.write(
                        f"AUDIT FAIL {rf.name} {tid} turn {ti}: tool_calls={turn.get('tool_calls')!r} != 0\n"
                    )
                    return 1
                if "solution_code" not in turn or not isinstance(turn["solution_code"], str):
                    sys.stderr.write(f"AUDIT FAIL {rf.name} {tid} turn {ti}: missing solution_code\n")
                    return 1
                pt = turn.get("prompt_text", "")
                if arm == "control":
                    for marker in ("work_package.json", "scenarios.json", "assumption_sensitivity", "FARO blueprint"):
                        if marker in pt:
                            sys.stderr.write(
                                f"AUDIT FAIL {rf.name} {tid}: Faro marker {marker!r} leaked into Control turn {ti}\n"
                            )
                            return 1
                for leaked in ("held_out", "FaultTests", "faults.rs", "FARO_PROBE_JSON"):
                    if leaked in pt:
                        sys.stderr.write(
                            f"AUDIT FAIL {rf.name} {tid}: held-out marker {leaked!r} leaked into prompt\n"
                        )
                        return 1
            # Verify initial prompt hash matches BOTH prompt_text and generated prompts/
            prompt_ref = prompts_dir / f"{tid}_{arm}.json"
            t0_sha = turns[0].get("prompt_sha256", "")
            t0_txt = turns[0].get("prompt_text", "")
            if prompt_ref.exists():
                expected_sha = load_json(prompt_ref)["prompt_sha256"]
                if not t0_sha or t0_sha != expected_sha:
                    sys.stderr.write(
                        f"AUDIT FAIL {rf.name} {tid}: turn 1 prompt_sha256 mismatch vs {prompt_ref.name}\n"
                    )
                    return 1
            if t0_sha and sha256_text(t0_txt) != t0_sha:
                sys.stderr.write(
                    f"AUDIT FAIL {rf.name} {tid}: turn 1 prompt_sha256 != sha256(prompt_text)\n"
                )
                return 1
            jobs.append((model, arm, seed, task_by_id[tid], t_entry))
        if seen_tids != set(task_by_id.keys()):
            missing = sorted(set(task_by_id.keys()) - seen_tids)
            sys.stderr.write(f"AUDIT FAIL {rf.name}: missing tasks {missing}\n")
            return 1

    # Replay every final-turn submission in parallel (deterministic sorted aggregation)
    with TaskRunnerPool(ab_root) as pool:
        def _exec(idx_job: tuple[int, tuple[str, str, int, dict[str, Any], dict[str, Any]]]) -> dict[str, Any]:
            idx, (model, arm, seed, task, t_entry) = idx_job
            tid = task["task_id"]
            turns = t_entry["turns"]
            final_code = turns[-1]["solution_code"]
            res = pool.evaluate_candidate(
                task, tasks_dir / tid, final_code, True, f"rep_{idx}_{arm}"
            )
            expected_probes = int(task["held_out_probe_count"])
            held_cases = res["held_out_cases"]
            if not res["compiled"] or res["held_out_timeout"] or len(held_cases) != expected_probes:
                # Non-compiling / timeout counts as failing ALL held-out probes (zero compile masking!)
                failed_probes = expected_probes
                failed_by_class: dict[str, int] = dict(task["bug_class_counts"])
            else:
                failed_probes = sum(1 for c in held_cases if not c["passed"])
                failed_by_class = defaultdict(int)
                for c in held_cases:
                    if not c["passed"]:
                        failed_by_class[c["bug_class"]] += 1
                failed_by_class = dict(failed_by_class)

            out_tokens = sum(estimate_tokens(t.get("raw_output") or t["solution_code"]) for t in turns)
            tot_tokens = sum(
                estimate_tokens(t.get("prompt_text", "")) + estimate_tokens(t.get("raw_output") or t["solution_code"])
                for t in turns
            )
            return {
                "model": model,
                "arm": arm,
                "seed": seed,
                "task_id": tid,
                "language": task["language"],
                "turns_used": len(turns),
                "compiled": res["compiled"],
                "smoke_passed": res["smoke_passed"],
                "held_out_timeout": res["held_out_timeout"],
                "total_probes": expected_probes,
                "failed_probes": failed_probes,
                "escaped_on_smoke": failed_probes if res["smoke_passed"] else None,
                "failed_by_class": failed_by_class,
                "failed_case_ids": [c["id"] for c in held_cases if not c["passed"]],
                "output_tokens": out_tokens,
                "total_tokens": tot_tokens,
            }

        with ThreadPoolExecutor(max_workers=4) as ex:
            trajectories = list(ex.map(_exec, enumerate(jobs)))

    trajectories.sort(key=lambda r: (r["arm"], r["model"], r["seed"], r["task_id"]))

    def _agg(rows: list[dict[str, Any]]) -> dict[str, Any]:
        n = len(rows)
        tot_probes = sum(r["total_probes"] for r in rows)
        tot_failed = sum(r["failed_probes"] for r in rows)
        smoke_rows = [r for r in rows if r["smoke_passed"]]
        smoke_probes = sum(r["total_probes"] for r in smoke_rows)
        smoke_escaped = sum(r["failed_probes"] for r in smoke_rows)
        return {
            "runs": n,
            "compiled": sum(1 for r in rows if r["compiled"]),
            "smoke_passed": len(smoke_rows),
            "escaped_bugs_on_smoke": smoke_escaped,
            "smoke_subset_probes": smoke_probes,
            "total_failed_probes": tot_failed,
            "total_probes": tot_probes,
            "avg_turns": round(sum(r["turns_used"] for r in rows) / n, 2) if n else 0.0,
            "avg_output_tokens": round(sum(r["output_tokens"] for r in rows) / n, 1) if n else 0.0,
            "avg_total_tokens": round(sum(r["total_tokens"] for r in rows) / n, 1) if n else 0.0,
        }

    ctrl_rows = [r for r in trajectories if r["arm"] == "control"]
    trt_rows = [r for r in trajectories if r["arm"] == "treatment"]
    ctrl_agg = _agg(ctrl_rows)
    trt_agg = _agg(trt_rows)

    def _rel_red(c_val: int, t_val: int) -> float | None:
        if c_val == 0:
            return None
        return round((c_val - t_val) / c_val * 100.0, 1)

    by_lang: dict[str, Any] = {}
    for lang in ("Rust", "C#"):
        c_l = sum(r["failed_probes"] for r in ctrl_rows if r["language"] == lang)
        t_l = sum(r["failed_probes"] for r in trt_rows if r["language"] == lang)
        by_lang[lang] = {
            "control_failed": c_l,
            "treatment_failed": t_l,
            "reduction_pct": _rel_red(c_l, t_l),
        }

    all_classes = sorted(
        {bc for t in manifest["tasks"] for bc in t["bug_class_counts"].keys()}
    )
    by_class: dict[str, Any] = {}
    for bc in all_classes:
        c_b = sum(r["failed_by_class"].get(bc, 0) for r in ctrl_rows)
        t_b = sum(r["failed_by_class"].get(bc, 0) for r in trt_rows)
        by_class[bc] = {
            "control_failed": c_b,
            "treatment_failed": t_b,
            "reduction_pct": _rel_red(c_b, t_b),
        }

    by_model: dict[str, Any] = {}
    for m in sorted(models_seen):
        c_m = _agg([r for r in ctrl_rows if r["model"] == m])
        t_m = _agg([r for r in trt_rows if r["model"] == m])
        by_model[m] = {
            "control": c_m,
            "treatment": t_m,
            "reduction_pct": _rel_red(c_m["total_failed_probes"], t_m["total_failed_probes"]),
        }

    paired_deltas: dict[str, dict[str, int]] = {}
    for tid in sorted(task_by_id.keys()):
        c_t = sum(r["failed_probes"] for r in ctrl_rows if r["task_id"] == tid)
        t_t = sum(r["failed_probes"] for r in trt_rows if r["task_id"] == tid)
        paired_deltas[tid] = {"control": c_t, "treatment": t_t, "delta": t_t - c_t}

    red_total = _rel_red(ctrl_agg["total_failed_probes"], trt_agg["total_failed_probes"])
    red_smoke = _rel_red(ctrl_agg["escaped_bugs_on_smoke"], trt_agg["escaped_bugs_on_smoke"])
    gate_pass = red_total is not None and red_total >= 50.0

    report: dict[str, Any] = {
        "trial": "v0.1_ab_eval",
        "tasks_count": len(task_by_id),
        "languages": ["Rust", "C#"],
        "models": sorted(models_seen),
        "seeds": sorted(seeds_seen),
        "tool_calls_verified": 0,
        "arms": {"control": ctrl_agg, "treatment": trt_agg},
        "by_language": by_lang,
        "by_bug_class": by_class,
        "by_model": by_model,
        "paired_task_deltas": paired_deltas,
        "gates": {
            "reduction_total_failed_pct": red_total,
            "reduction_escaped_on_smoke_pct": red_smoke,
            "reduction_50pct_pass": gate_pass,
        },
        "trajectories": trajectories,
    }
    if authoring_report_path is not None:
        auth_json = load_json(authoring_report_path)
        report["exit_gate_verdict"] = compute_exit_gate_verdict(auth_json, report)

    report["summary_sha256"] = sha256_json(report)

    if fmt == "json":
        print(json.dumps(report, indent=2, sort_keys=True))
    else:
        print(
            f"v0.1 ab_eval replay (tasks={len(task_by_id)} [3 Rust, 3 C#], "
            f"models={len(models_seen)}, arms=2, seeds={len(seeds_seen)}, tool_calls_verified=0):"
        )
        for arm_name, agg in (("control", ctrl_agg), ("treatment", trt_agg)):
            print(
                f"  arm={arm_name:<9} compile={agg['compiled']}/{agg['runs']} "
                f"smoke={agg['smoke_passed']}/{agg['runs']} "
                f"escaped_on_smoke={agg['escaped_bugs_on_smoke']}/{agg['smoke_subset_probes']} "
                f"total_failed={agg['total_failed_probes']}/{agg['total_probes']} "
                f"avg_turns={agg['avg_turns']} avg_out_tok={agg['avg_output_tokens']} "
                f"avg_tot_tok={agg['avg_total_tokens']}"
            )
        def _fmt_red(val: float | None) -> str:
            return "N/A" if val is None else f"-{val}%"

        lang_parts = [
            f"{k} ctrl={v['control_failed']} trt={v['treatment_failed']} ({_fmt_red(v['reduction_pct'])})"
            for k, v in by_lang.items()
        ]
        print("  by_lang:      " + " | ".join(lang_parts))
        bc_parts = [
            f"{k}:{v['control_failed']}->{v['treatment_failed']}"
            for k, v in by_class.items()
        ]
        print("  by_bug_class: " + " | ".join(bc_parts))
        pd_parts = [f"{tid[:5]}={v['delta']:+d}" for tid, v in paired_deltas.items()]
        print("  paired_delta: " + " ".join(pd_parts))
        print(
            f"  reduction:    total_failed={_fmt_red(red_total)} (smoke_escaped={_fmt_red(red_smoke)}) "
            f"[gate >=50%: {'PASS' if gate_pass else 'FAIL'}]  summary_sha256={report['summary_sha256'][:12]}"
        )
        if "exit_gate_verdict" in report:
            ev = report["exit_gate_verdict"]
            print(f"  EXIT_GATE:    {ev['verdict']} — {ev['reason']}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="Trial 2 A/B Bug-Prevention Evaluator")
    parser.add_argument("--ab-root", type=Path, default=repo_root() / "tools/v01_eval/ab")
    parser.add_argument("--tasks-dir", type=Path, default=repo_root() / "tools/v01_eval/ab/tasks")
    parser.add_argument("--manifest", type=Path, default=repo_root() / "tools/v01_eval/ab/tasks_manifest.json")
    parser.add_argument("--check-oracle", action="store_true")
    parser.add_argument("--eval-turn", nargs=2, metavar=("TASK_ID", "CANDIDATE_FILE"))
    parser.add_argument("--runs-dir", type=Path)
    parser.add_argument("--prompts-dir", type=Path)
    parser.add_argument("--authoring-report", type=Path)
    parser.add_argument("--format", choices=("line", "json"), default="line")
    args = parser.parse_args()

    manifest = load_json(args.manifest)

    if args.check_oracle:
        rc = run_check_oracle(manifest, args.ab_root, args.tasks_dir)
        if rc != 0 or not args.runs_dir:
            return rc

    if args.eval_turn:
        return run_eval_turn(
            manifest, args.ab_root, args.tasks_dir, args.eval_turn[0], Path(args.eval_turn[1])
        )

    if args.runs_dir:
        return run_replay(
            manifest,
            args.ab_root,
            args.tasks_dir,
            args.runs_dir,
            args.format,
            args.authoring_report,
            args.prompts_dir,
        )

    parser.print_help()
    return 2


if __name__ == "__main__":
    raise SystemExit(main())

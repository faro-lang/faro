"""Reproduce the six-task, four-cohort 0.2 evaluation without shared reports."""
import argparse
import itertools
import json
import os
from pathlib import Path
import shutil
import secrets
import sys
import tempfile

from materialize import git, ROOT, digest, read, require

EVAL = ROOT / "tools/v01_eval"
AB = EVAL / "ab"
sys.path.insert(0, str(EVAL))
from ab_runners import TaskRunnerPool
from common import sha256_json

PINS = {
    "": "307b3babf21193a8011b9870fbcc1863d1a0f110a9fd49acb86814af88dc4d14",
    "_2b": "cd5751c6b81a474564b0c022a65c29a7cecebc35566ff7de279e4bb73e2c77f3",
    "_2c": "9fc88992c4ef8e7ae346cf0ad7ec774df15ff75b1307af77ccae10b0ddc03af3",
    "_2d": "cf3c4e3ce981ed98c33b9f92bc43011418fe2813d99c6e4b8f492f0150d73ef0",
}
TASKS = read(AB / "tasks_manifest.json")["tasks"]


def trajectories(suffix):
    prompts = AB / f"prompts{suffix}"
    runs = AB / f"runs{suffix}"
    paths = sorted([*prompts.iterdir(), *runs.iterdir()], key=lambda p: bytes(p))
    require(len(paths) == 17 and all(p.suffix == ".json" and p.is_file()
            and not p.is_symlink() for p in paths), "cohort inventory")
    records = [f"{digest(p.read_bytes())}  {p.relative_to(ROOT)}\n".encode() for p in paths]
    require(digest(b"".join(records)) == PINS[suffix], "path pin")
    require(digest(b"".join(sorted(records))) != PINS[suffix], "hash order")
    expected = set(itertools.product([t["task_id"] for t in TASKS], ("control", "treatment"),
                                     ("gemini-flash", "gemini-neon"), [1]))
    rows = []
    for path in sorted(runs.iterdir()):
        run = read(path)
        arm, model = run["arm"], run["model"]
        for task in run["tasks"]:
            tid = task["task_id"]
            key = tid, arm, model, run["seed"]
            require(key in expected, ("duplicate/unowned", key))
            expected.remove(key)
            ref = read(prompts / f"{tid}_{arm}.json")
            require((ref["task_id"], ref["arm"]) == key[:2], "prompt owner")
            turns = task["turns"]
            retry = (suffix == "_2d" and key[:3] ==
                     ("AB-05_csharp_webhook_settle", "control", "gemini-flash"))
            require(len(turns) == 1 + retry, "turn count")
            for n, turn in enumerate(turns, 1):
                prompt, solution = turn["prompt_text"], turn["solution_code"]
                require(prompt and solution and turn["tool_calls"] == 0, "missing turn")
                sha = digest(prompt.encode())
                require(sha == turn["prompt_sha256"], (key, n, "prompt hash"))
                if n == 1:
                    require(ref["prompt_text"] == prompt and ref["prompt_sha256"] == sha,
                            "first turn mismatch")
                banned = ["held_out", "FaultTests", "faults.rs", "FARO_PROBE_JSON"]
                if arm == "control":
                    banned += ["work_package.json", "scenarios.json", "assumption_sensitivity",
                               "FARO blueprint"]
                require(not any(marker in prompt for marker in banned), "leak")
                rows.append([*key, n, sha, digest(solution.encode())])
    require(not expected, "missing trajectory")
    return rows


def inventory():
    files = git(ROOT, "ls-files", "tools/v01_eval").decode().splitlines()
    return dict(tasks=[t["task_id"] for t in TASKS],
                inputs={p: digest((ROOT / p).read_bytes()) for p in files
                        if not p.endswith("m10_authoring.py")},
                turns={suffix: trajectories(suffix) for suffix in PINS})


def check_oracles():
    results = {}
    with TaskRunnerPool(AB) as pool:
        for task in TASKS:
            tid = task["task_id"]
            folder = AB / "tasks" / tid
            results[tid] = {}
            for variant in ("oracle", "buggy"):
                code = (folder / task[variant + "_file"]).read_text()
                results[tid][variant] = pool.evaluate_candidate(task, folder, code, True, variant)
    return results


def verify(out):
    from portable import environment, sources
    with environment(history=True):
        sources()
        evaluate(out.resolve())
        sources()


def evaluate(out):
    from compare import check_gate, command, save_rows
    from cases import trajectory_id
    require(shutil.which("z3"), "z3 unavailable")
    expected = ROOT / "tools/m10/expected/evaluation"
    require(inventory() == read(ROOT / "tools/m10/history.json"), "history drift")
    out.mkdir(mode=0o700)

    commands = []

    def invoke(name, script, *args):
        path = out / name
        with path.open("xb") as stream:
            command([sys.executable, "-B", "tools/v01_eval/" + script, *args],
                    commands, cwd=ROOT, stdout=stream)
        return path

    with tempfile.TemporaryDirectory(prefix="m10-authoring-") as target:
        command(["cargo", "build", "--locked", "--offline", "--release", "--bin", "faro",
                 "--target-dir", target], commands, cwd=ROOT)
        binary = Path(target).resolve() / "release/faro"
        identity = digest(binary.read_bytes())
        authoring = invoke("authoring.json", "score_authoring.py", "--faro-bin", str(binary),
                           "--require-z3", "--format", "json")
        require(identity == digest(binary.read_bytes()), "changed authoring binary")
    require(read(authoring) == read(expected / authoring.name), "Trial 1")
    invoke("oracles.log", "score_ab.py", "--check-oracle")
    actual = check_oracles()
    (out / "oracles.json").write_text(json.dumps(actual, indent=2))
    require(actual == read(expected / "oracles.json"), "oracle probe mismatch")
    checked = {"evaluation.authoring": (commands[:2], {"binary": identity, "report": read(authoring)})}
    for task, outcomes in actual.items():
        checked["evaluation.oracle." + task] = commands[2:3], outcomes
    for suffix in PINS:
        path = invoke(f"replay{suffix}.json", "score_ab.py", "--runs-dir",
                      f"tools/v01_eval/ab/runs{suffix}", "--prompts-dir",
                      f"tools/v01_eval/ab/prompts{suffix}", "--authoring-report", str(authoring),
                      "--format", "json")
        report = read(path)
        require(report == read(expected / path.name), ("replay", suffix))
        sha = report.pop("summary_sha256")
        require(sha256_json(report) == sha and len(report["trajectories"]) == 24, suffix)
        for t in report["trajectories"]:
            case = trajectory_id(suffix, [t[k] for k in ("task_id", "arm", "model", "seed")])
            require(case not in checked, "duplicate trajectory")
            checked[case] = commands[-1:], t
        print(path.name, sha)
    check_gate("historical", checked)
    save_rows(out, secrets.token_hex(16), "live", checked)
    print("verified 6 oracle pairs, 96 trajectories and 97 turns", out)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--verify", action="store_true", required=True)
    parser.add_argument("--require-z3", action="store_true", required=True)
    parser.parse_args()
    verify(Path(os.environ["OUT"]).resolve() if "OUT" in os.environ else
           Path(tempfile.mkdtemp(prefix="m10-evaluation-")).resolve() / "reports")

"""Independent native work gate. Never take proof identity from timing text."""
import argparse
import copy
import json
import os
from pathlib import Path
import re
import subprocess
import secrets
import tempfile

from materialize import ROOT, digest, read, require, unique

WORK = {
    "acme-platform": ("acme", 7, 9, 11795),
    "faro-self": ("self", 10, 14, 1598),
    "iam-showcase": ("iam", 2, 0, 340),
    "webhook-showcase": ("webhook", 1, 1, 634),
}
LABELS = ["prime", "first", "warmup0", "warmup1", *map(str, range(30))]


def sample_log(path):
    samples = {}
    for line in path.read_bytes().splitlines():
        if line.startswith(b"M9P\tsample\t"):
            _, _, label, ns, public = line.split(b"\t", 4)
            require(label.decode() not in samples and int(ns) > 0, label)
            # Opaque historical bytes, never used to decode solver/flow records.
            # Only the prime catalog contains absolute filesystem slots.
            if label == b"prime":
                public = public.replace(bytes(ROOT / "examples") + b"/", b"examples/")
            samples[label.decode()] = (int(ns), digest(public))
    require(list(samples) == ["cold", *LABELS], "sample order")
    return samples


def decode(path):
    result = []
    with path.open("rb") as stream:
        while header := stream.read(8):
            require(len(header) == 8, "truncated frame")
            size = int.from_bytes(header, "little")
            data = stream.read(size)
            require(len(data) == size, "truncated body")
            result.append(json.loads(data, object_pairs_hook=unique))
    return result


def validate(catalog, frames, samples):
    _, entries, queries, states = WORK[catalog]
    require([row[0] for row in frames] == LABELS, "middle sample")
    for label, ns, rows in frames:
        require(int(ns) == samples[label][0], "clock")
        roles = {"prime": ["prime"], "first": ["baseline"] + ["primary"] * 3}
        require([r["role"] for r in rows] == roles.get(label, ["primary"] * 3), "roles")
        if label != "prime":
            require(len({tuple(r["ops"]) for r in rows[-3:]}) == 3, "repeated primary")
        if label not in ("prime", "first"):
            require(rows == frames[1][2][-3:], "warm work")
        for r in rows:
            require(r["occurrence"] == "0" and r["launched"] and r["solver"] == "z3", "backend")
            if r["role"] == "primary":
                require(r["ops"] and r["scratch"] == r["digest"], "scratch")
            require(len(r["flows"]) == entries and
                    sum(int(s) for _, s, _ in r["flows"]) == states, "states")
            require(all(status == "PROVED" for _, _, status in r["flows"]), "verdict")
            require(len(r["raw"]) == len(r["queries"]) == queries, "query count")
            for (script, answer), q in zip(r["raw"], r["queries"]):
                require(script and [script, answer] == q[-2:] and answer[0] == "unsat", "raw")


def faults(catalog, frames, samples):
    for reason in ("middle sample", "repeated primary", "backend", "roles"):
        changed = copy.deepcopy(frames)
        primaries = changed[2][2]
        if reason == "middle sample":
            changed.pop(12)
        elif reason == "repeated primary":
            primaries[1] = primaries[0]
        elif reason == "backend":
            changed[0][2][0]["solver"] = "none"
        else:
            primaries.append(frames[1][2][0])
        try:
            validate(catalog, changed, samples)
        except ValueError as exc:
            require(str(exc) == reason, exc)
        else:
            raise ValueError(f"undetected {reason}")


def run(out):
    from portable import environment, sources
    with environment():
        sources()
        measured(out.resolve())
        sources()


def measured(out):
    from compare import check_gate, command, save_rows
    checked = {}
    out.mkdir(mode=0o700)
    for catalog, (case, *_) in WORK.items():
        path = out / (case + ".work")
        log = out / (case + ".log")
        env = dict(os.environ, M10_WORK_OUT=str(path), M9P_RUN="m10-" + case, M9P_COHORT="primary",
                   M9P_BLOCK="1", M9P_BUILD="B", M9P_POLICY="native", M9P_CATALOG=catalog,
                   M9P_CASE="three", M9P_OBSERVER="enabled")
        commands = []
        with log.open("xb") as stream:
            command(["cargo", "test", "--offline", "--locked", "--release", "-p", "faro_engine", "--lib",
                     "parallel::probe::measure", "--", "--exact", "--test-threads=1",
                     "--nocapture"], commands, cwd=ROOT, env=env, stdout=stream,
                    stderr=subprocess.STDOUT)
        text = log.read_text()
        header = f"M9P\theader\tm10-{case}\tprimary\t1\tB\tnative\t{catalog}\tthree\tenabled\t"
        require(text.count(header) == text.count("running 1 test") == 1 and
                "test result: ok. 1 passed; 0 failed; 0 ignored;" in text, "probe execution")
        samples = sample_log(log)
        frames = decode(path)
        validate(catalog, frames, samples)
        faults(catalog, frames, samples)
        times = sorted(samples[str(i)][0] for i in range(30))
        require(re.findall(r"^M9P\tsummary\t(\d+)\t(\d+)$", text, re.M) ==
                [(str(times[14]), str(times[28]))], "summary")
        expected = read(ROOT / f"tools/m10/expected/performance/{case}.json")
        require({k: sha for k, (_, sha) in samples.items()} == expected["public"], "public result")
        require([rows for _, _, rows in frames[:3]] == expected["work"], "exact work")
        checked["work." + case] = commands, dict(
            samples={k: list(v) for k, v in samples.items()},
            work=digest(path.read_bytes()), log=digest(log.read_bytes()))
        print(catalog, "p50/p95 ms", times[14] / 1e6, times[28] / 1e6, path)
    check_gate("performance", checked)
    save_rows(out, secrets.token_hex(16), "live", checked)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--native-work", action="store_true", required=True)
    parser.add_argument("--require-z3", action="store_true", required=True)
    parser.parse_args()
    run(Path(os.environ["OUT"]) if "OUT" in os.environ else
        Path(tempfile.mkdtemp(prefix="m10-work-")) / "reports")

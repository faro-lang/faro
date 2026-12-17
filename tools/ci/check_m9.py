"""Verify the reviewed M9 schedule, then collect fresh evidence from both parsers.

To print proposed pins for independent review, run
python3 -B tools/ci/check_m9.py --print-pins
This read-only command never updates or verifies the approved schedule.
"""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
REF = ROOT / "tools/faro_ref"
sys.path.insert(0, str(REF))
import faro_strict_parse as strict

CURRENT = "a"
# Append new pins only after review. Keep earlier IDs and deadlines immutable.
INVENTORY = "6733c2fb145b96d351a530e8b5330dc2e11edb79e589d60738c0b69ff0ab1669"
DEADLINES = "0c79685d7a1d8d75f1f10dd65cdab6fb99413aa2af1918eb1e9f3d23145defe7"
OWNERS = {
    "m9_oracle": "faro_syntax",
    "m9_shipping": "faro_cli",
    "m9_isolation": "faro_engine",
}


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate {key}")
        result[key] = value
    return result


def deadline_pin(rows):
    return sha(json.dumps(sorted((row[0], row[1]) for row in rows)))


def schedule(rows):
    deadlines = {}
    due = {}
    for key, deadline, owner, fixture, outcome in rows:
        require(key not in deadlines, f"duplicate assertion {key}")
        require(re.fullmatch(r"T(?:[1-9]|1[0-6])\.[\w.-]+", key), key)
        require(deadline in tuple("abcdefghi") and fixture and outcome, key)
        require(re.fullmatch(r"m9_\w+::[\w:]+|driver::faults", owner), f"unowned {key}")
        deadlines[key] = deadline
        if deadline <= CURRENT:
            due[key] = (owner, outcome)
    require(deadline_pin(rows) == DEADLINES, "removed or rescheduled assertion")
    require(due and (CURRENT != "i" or len(due) == len(rows)), "empty or pending schedule")
    return due


def check_fixtures(data):
    ids = unique((row[0], kind) for kind in ("03", "04", "inline", "fields") for row in data[kind])
    require(all(re.fullmatch(r"[a-z0-9-]+", label) for label in ids), "invalid fixture ID")
    scheduled = {}
    fields = set()
    for key, due, owner, fixture, outcome in data["assertions"]:
        t, category, label = key.split(".", 2)
        require(fixture == category, f"misassigned fixture {key}")
        if fixture.startswith("field-"):
            require(t == "T9" and ids.get(fixture) == "fields", key)
            fields.add(fixture)
        if owner.startswith("m9_oracle::"):
            require(label not in scheduled, f"duplicate oracle fixture {label}")
            require((due, owner) in {("a","m9_oracle::shared"), ("b","m9_oracle::authored")}, key)
            scheduled[label] = (t, category, outcome)
    require(fields == {row[0] for row in data["fields"]}, "missing field assertion")
    for key, _, _, _, kind, _, _ in data["03"]:
        t = "T2" if kind == "op" else "T1"
        require(scheduled.pop(key) == (t, "inherited", "accept"), key)
    for key, kind, _, _, _, syntax, _ in data["04"]:
        if kind == "faro":
            require(scheduled.pop(key) == ("T1", "fence", "accept"), key)
        else:
            require(kind in {"toml", "ebnf"} and syntax == "not Faro", key)
    for key, kind, source, disposition in data["inline"]:
        require(kind in {"op", "file"} and source.strip() and disposition, key)
        t, category, outcome = scheduled.pop(key)
        require(category == "inline" and t in {"T1", "T2"}, key)
        valid = {"accept", "E_PARSE"}
        if kind == "op":
            require("\n" not in source, key)
            valid.add("E_OP_PARSE")
        else:
            valid.update({"E_EMPTY_FLOW", "E_DUPLICATE_SECTION", "E_LEX_INVALID_TAG",
                          "E_UNATTACHED_DOC_COMMENT"})
        require(outcome in valid, f"unclassified syntax outcome {outcome}")
    require(not scheduled, f"orphaned assertions: {scheduled}")


def inventory():
    raw = (REF / "m9_cases.json").read_bytes().decode()
    data = json.loads(raw, object_pairs_hook=unique)
    require(data["slice"] == CURRENT, "slice mismatch")
    due = schedule(data["assertions"])
    require(sha(raw) == INVENTORY, "inventory changed without review")
    check_fixtures(data)
    command = ("cargo test --manifest-path ../faro-studio/Cargo.toml "
               "-p faro_studio_core --features faro_engine/m9-stage")
    require(data["external"] == [
        [f"T1.studio.unified.{letter}", letter, "coordinator", command, "pass"]
        for letter in ("a", "i")
    ], "missing or altered external Studio gate")
    require(set(data["spec_sha256"]) == {"03", "04"}, "missing spec")
    for version, digest in data["spec_sha256"].items():
        doc = ROOT / f"docs/lang/{version}-faro-v0.{int(version)-1}-syntax-spec.md"
        text = doc.read_bytes().decode()
        require(sha(text) == digest, f"spec drift: {doc}")
        if version == "04":
            blocks = re.findall(r"^```(\w+)\n(.*?)^```$", text, re.S | re.M)
            require(len(blocks) == 24 and sum(k == "faro" for k, _ in blocks) == 21, "04 count")
            lines = text.splitlines()
            for field, number, name, domain in data["fields"]:
                require([name, domain] == [x.strip() for x in lines[number-1].split("|")[1:3]], field)
            for row, (kind, src) in zip(data["04"], blocks, strict=True):
                key, tag, digest, site, context, syntax, semantics = row
                require(tag == kind and digest == sha(src) and all(row), key)
                require((syntax == "accept") == (kind == "faro"), key)
        else:
            inherited = strict.faro_blocks(str(doc))
            grouped = {}
            for key, block, first, last, kind, disposition, expected in data["03"]:
                body = inherited[block-1][2].splitlines()
                require(1 <= first <= last <= len(body), f"bad 03 range {key}")
                source = "\n".join(body[first-1:last]) + "\n"
                require(disposition and sha(source) == expected, key)
                grouped.setdefault(block, []).append((first, last, kind))
            require(set(grouped) == set(range(1, len(inherited)+1)), "03 coverage")
            for block, ranges in grouped.items():
                lines = inherited[block-1][2].splitlines()
                if block == 3:
                    ops = [(n,n,"op") for n,s in enumerate(lines,1) if s and not s.startswith("//")]
                    require(ranges == ops and len(ops) == 18, "03 operations")
                else:
                    first_item = {1:1, 2:1, 4:6, 5:6, 6:6, 7:1, 8:7}[block]
                    require(ranges[0][0] == first_item, "03 first item")
                    require(all(k == "file" for _,_,k in ranges), "03 item kind")
                    require([n for a,b,_ in ranges for n in range(a,b+1)] ==
                            list(range(ranges[0][0],len(lines)+1)), "03 gaps")
            require(len(data["03"]) == 46+18, "03 count")
    return data, due


def compare(actual, expected):
    if not expected or actual != expected:
        delta = sorted(actual.items() ^ expected.items())
        raise ValueError(f"missing or incorrect observations: {delta}")


def check_run(output, tests):
    results = unique(re.findall(r"^test (\S+) \.\.\. (\w+)", output, re.M))
    compare(results, dict.fromkeys(tests, "ok"))
    require(f"test result: ok. {len(tests)} passed; 0 failed; 0 ignored;" in output, "empty or ignored run")


def check_records(rows, expected):
    compare(unique(rows), dict.fromkeys(expected, "ok"))


def check_oracles(rust, python, expected):
    compare(rust, expected)
    compare(python, {key: "accept" if v == "accept" else "reject" for key,v in expected.items()})


def strict_file_ok(key, good, total, lex, parse):
    if lex or parse:
        return False
    # A missing observation must never stand in for a syntax rejection.
    require(good == total and total > 0, f"{key}: incomplete strict parse {good}/{total}")
    return True


def faults(rows, due):
    # Exercise the actual comparators without changing checked-in inputs.
    first, *rest = rows
    def changed(index, value):
        copy = first.copy()
        copy[index] = value
        return [copy, *rest]

    tests = {
        "zero-items": lambda: strict_file_ok("zero", 0, 0, [], []),
        "partial-items": lambda: strict_file_ok("partial", 1, 2, [], []),
        "missing-case": lambda: check_oracles({}, {"a":"accept"}, {"a":"accept"}),
        "empty-suite": lambda: check_run("", {"a"}),
        "overdue": lambda: check_records([(k,"ok") for k in due if k != first[0]], due),
        "disagreement": lambda: check_oracles({"a":"accept"}, {"a":"reject"}, {"a":"accept"}),
        "duplicate": lambda: check_records([("a","ok")]*2, {"a"}),
        "ignored": lambda: check_run("test a ... ignored", {"a"}),
        "missing-record": lambda: check_records([("a","ok")], {"a","b"}),
        "unowned": lambda: schedule(changed(2, "")),
        "extra-case": lambda: check_records([("a","ok"), ("b","ok")], {"a"}),
        "deferred": lambda: schedule(changed(1, "i")),
        "removed": lambda: schedule(rest),
    }
    observed = {}
    for name, inject in tests.items():
        try:
            inject()
        except ValueError:
            observed[f"T1.harness.{name}"] = "rejected"
        else:
            raise ValueError(f"undetected fault: {name}")
    return observed


def cargo(args, env):
    proc = subprocess.run(["cargo","test",*args], cwd=ROOT, env=env, text=True,
                          stdout=subprocess.PIPE)
    if proc.returncode:
        print(proc.stdout, file=sys.stderr)
        proc.check_returncode()
    return proc.stdout


def read_report(path):
    return [line.split("\t") for line in path.read_text().splitlines()]


def corpus(root, data, expected):
    inputs = root / "inputs"
    inputs.mkdir()
    with (inputs/"index").open("x") as index, (root/"python").open("x") as report:
        for label, kind, source, _ in data["inline"]:
            key = "T1.inline." + label
            if key not in expected:
                continue
            (inputs/key).write_text(source)
            print(key,kind,expected[key],sep="\t",file=index)
            if kind == "op":
                ok = not strict.parse_opline(source)
            else:
                require(kind == "file", key)
                good, total, lex, parse = strict.parse_file_src(source, require_namespace=True)
                ok = strict_file_ok(key, good, total, lex, parse)
            print(key,"accept" if ok else "reject",sep="\t",file=report)


def run_suite(root, suite, tests):
    package = OWNERS[suite]
    feature = "m9-stage" if package == "faro_syntax" else "faro_engine/m9-stage"
    args = ["-p",package,"--features",feature,"--test",suite,"--"]
    # CLI is also exercised by the default workspace gate.
    env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT/".m9/target"))
    listed = cargo([*args,"--list"],env)
    names = re.findall(r"^(\S+): test$", listed, re.M)
    require(names and sorted(names) == sorted(tests), f"{suite}: {names} != {sorted(tests)}")
    records = root / suite
    records.mkdir()
    for test in tests:
        (records/test).mkdir()
    env.update(M9_RECORDS=str(records), M9_INPUTS=str(root/"inputs"), M9_ORACLE=str(root/"rust"))
    check_run(cargo([*args,"--nocapture"],env), tests)
    rows = []
    require(set(p.name for p in records.iterdir()) == set(tests), "unexpected test records")
    for test, keys in tests.items():
        results = []
        for path in sorted((records/test).iterdir()):
            for key, status in read_report(path):
                if suite != "m9_oracle":
                    require(key == path.name, f"wrong record {key}")
                    key = f"T1.{suite}.{key}"
                results.append((key,status))
        check_records(results, keys)
        rows.extend(results)
    return unique(rows)


def main():
    data,due = inventory()
    observed = faults(data["assertions"], due)
    suites = {}
    oracle = {}
    for key,(owner,expected) in due.items():
        if owner == "driver::faults":
            continue
        suite,test = owner.split("::",1)
        suites.setdefault(suite,{}).setdefault(test,[]).append(key)
        if suite == "m9_oracle":
            oracle[key] = expected
    with tempfile.TemporaryDirectory(prefix="faro-m9-") as directory:
        root = Path(directory)
        corpus(root, data, oracle)
        for suite,tests in suites.items():
            observed.update(run_suite(root,suite,tests))
        check_oracles(unique(read_report(root/"rust")), unique(read_report(root/"python")), oracle)
    compare(observed, {key:"ok" if key in oracle else value for key,(_,value) in due.items()})
    print(f"M9{CURRENT} shipping 0.2/0.2, staged 0.3/0.3 inventory {INVENTORY}")
    print(f"{len(oracle)} shared Rust/Python cases, {len(observed)} due assertions verified")
    print("External Studio gates registered for M9a and M9i. Driver does not execute them.")
    for letter in "abcdefghi":
        if letter <= CURRENT:
            continue
        pending = [row for row in data["assertions"] if row[1] == letter]
        print(f"M9{letter} pending: {len(pending)} (see tools/faro_ref/m9_cases.json)")


if __name__ == "__main__":
    if sys.argv[1:] == ["--print-pins"]:
        raw = (REF / "m9_cases.json").read_bytes().decode()
        print("INVENTORY", sha(raw))
        print("DEADLINES", deadline_pin(json.loads(raw)["assertions"]))
    else:
        require(len(sys.argv) == 1, "unexpected arguments")
        main()

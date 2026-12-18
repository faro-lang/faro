"""Verify the reviewed M9 schedule, then collect fresh evidence from the parsers and engine.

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
import m9_cases

CURRENT = "i"
PAIRED = ("m9_snapshot", "m9_binding", "m9_preflight", "m9_expansion",
          "m9_destinations", "m9_hooks", "m9_contexts", "m9_proof",
          "m9_identity", "m9_scope")
FIELD_PIN = "44dc1c648c331381a26281343dad699af27e412ecc5f190aaf71e4479b7052ce"
# Append new pins only after review. Keep earlier IDs and deadlines immutable.
INVENTORY = "3db3f0ff45977af4726655bc86eb3323f467b82cc26991fdac28503b5a8cab84"
DEADLINES = "0c79685d7a1d8d75f1f10dd65cdab6fb99413aa2af1918eb1e9f3d23145defe7"
OWNERS = {
    "m9_syntax": "faro_syntax",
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


def check_fields(data, lines):
    raw = (REF / "m9_fields.json").read_bytes().decode()
    matrix = json.loads(raw, object_pairs_hook=unique)
    require(sha(raw) == FIELD_PIN, "unreviewed receiver fixture or outcome")
    require(len(matrix) == 123 and list(matrix) == [r[0] for r in data["fields"]],
            "incomplete or stale receiver matrix")
    scheduled = {key: (owner, outcome) for key, due, owner, fixture, outcome in data["assertions"]
                 if due == "g" and fixture.startswith("field-")}
    identities = set()
    for field, number, name, domain in data["fields"]:
        row = matrix[field]
        heading = next(s[4:] for s in reversed(lines[:number]) if s.startswith("### "))
        identity = (heading, name)
        require(identity not in identities and (row["heading"], row["target_field"]) == identity,
                f"duplicate or stale heading and target {field}")
        identities.add(identity)
        require(row["domain"] == domain and row["template"].count("$") == 1, field)
        if number < 958:
            require(row["item"] == domain.split("`")[1], f"wrong inline field {field}")
        shared = row["placement"] == "shareable"
        require(shared or row["placement"] == "direct", field)
        if shared:
            require(row["spread"] == row["inline"] == "accept"
                    and row["invalid_spread_stage"] in ("Binding", "Destination")
                    and row["invalid_spread"].startswith("E_"), field)
        outcome = "04 receiver domain and companions" if shared else "04 signature and placement"
        for variant in ["inline", "invalid", "omitted"] + (["spread"] if shared else []):
            key = f"T9.{field}.{variant}"
            require(scheduled.pop(key) == (f"m9_destinations::field_{number}", outcome), key)
            require(row[variant] == "accept" or row[variant].startswith("E_"), key)
        require(row["invalid"].startswith("E_") and row["item"] != row["invalid_item"], field)
    require(not scheduled, "unmatched field observations")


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
            check_fields(data, lines)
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
    # Exercise invalid per-test evidence in addition to the registered controls.
    for bad in ([("a","ignored")], [("a","failed")], [("previous-run","ok")]):
        try:
            check_records(bad, {"a"})
        except ValueError:
            continue
        raise ValueError(f"accepted invalid evidence {bad}")
    # Same error code and token, but the first section is legal.
    try:
        check_location("T1.inline.duplicate-0", "steps {} steps {}", "0:5")
    except ValueError:
        pass
    else:
        raise ValueError("accepted wrong failure location")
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


# Original source anchors for the first diagnostic. Empty tokens mean EOF.
# Use the last occurrence for repeated sections and the first for other tokens.
FAILURE_TOKEN = {
    "missing-lock": "", "missing-name": "{", "bad-alias": "", "bad-path": "::",
    "bad-payload": "}", "misplaced": "[", "repeated": "[", "nested-doc": "/// dangling",
    "profile-tag": "'", "bad-op": "", "no-type": "=", "braces": "{", "equals": "[",
    "dot": ".", "value": "...", "call-flag": "(", "double": "[", "empty": "]",
    "empty-set": "]", "empty-formal": ")", "decorated": "attrs", "prefixed": "attrs",
    "nested-attrs": "attrs", "empty-use": "}", "empty-import": "}", "group-alias": "as",
    "decorator-position": "(", "visibility": "[", "generator-position": "OrderCreated",
    "lock-empty": ")", "lock-extra": "b", "flow-call": "(", "scope-lock": "lock",
    "list-call": "events", "value-call": "...", "list-local": "(", "list-spread": "events",
    "argument": "...", "decorator-splice": "...", "property": "...", "row": "p",
    "body": "...", "step": "...", "retry-empty": ")", "bad-concurrency": "(",
    "retired": "message", "projected": ".", "positional": "1", "expression": "+",
    "formal-call": "f", "orphan-inner": "/// owner", "literal-profile": "'",
    "duplicate-0": "steps", "duplicate-1": "concurrency", "duplicate-2": "compensate",
    "duplicate-3": "compensate", "duplicate-4": "compensate", "no-normal": "f",
    "op-05": "", "op-06": "", "op-23": "on", "bad-op-literal": "x",
    "bad-op-selector": "]", "bad-op-dot": ".", "bad-op-empty": "]", "bad-op-retry": ")",
    "bad-op-ordinal": "1", "bad-op-delete": "::", "idempotent-by-bare-on": "on",
    "retry-effect-keys-bare-on": "on",
}


def byte_span(source, start, end):
    return f"{len(source[:start].encode())}:{len(source[:end].encode())}"


def check_location(key, source, actual, *, python=False):
    label = key.split(".")[-1]
    token = FAILURE_TOKEN[label]
    if python and label in {"nested-doc", "no-normal"}:
        # The reference grammar detects these at EOF / the flow's closing brace.
        token = "" if label == "nested-doc" else "}"
    if label.endswith("-bare-on"):
        start = source.index("[on]") + 1
    elif label == "no-normal" and not python:
        start = source.index("flow f") + len("flow ")
    elif not token or label.startswith("duplicate-") or label in {
            "double", "repeated", "retry-empty", "dot", "projected", "row", "no-normal"}:
        start = source.rindex(token)
    else:
        start = source.index(token)
    expected = byte_span(source, start, start + len(token))
    require(actual == expected, f"{key}: wrong rejection span {actual}, expected {expected}")


def python_status(key, kind, source, authored):
    if kind == "op":
        require(source.strip() and "\n" not in source, key)
        failures = []
        errors = strict.parse_opline(source, authored=authored, failures=failures)
        require(isinstance(errors, list), f"{key}: missing operation result")
        ok = not errors
    else:
        require(kind == "file", key)
        result = strict.parse_file_src(source, require_namespace=True, authored=authored)
        ok = strict_file_ok(key, *result)
        if ok and ".inherited." in key:
            require(result[0] == 1, f"{key}: expected one inherited item")
        if result[2]:
            require(FAILURE_TOKEN[key.split(".")[-1]] == "'" and
                    result[2][0][1].startswith("bad TAG_LIT"), f"{key}: unexpected lex error")
            return False
        failures = [error.tok for error in result[3]]
    if not ok:
        require(failures, f"{key}: missing failure token")
        token = failures[0]
        check_location(key, source, byte_span(source, token.start, token.end), python=True)
    return ok


# Review controls run outside the pinned schedule and its observation counts.
OP_CONTROLS = {
    "set c.p.atomic = lock(gate)": "accept",
    "set O.scope = flow": "accept",
    "set A::c.p.atomic = lock(A::gate,)": "accept",
    "set A::f.s.retry = (on: ['Busy'])": "accept",
    "set A::retry = (on: ['Busy'])": "E_OP_PARSE",
    "set A::atomic = lock(gate)": "E_OP_PARSE",
    "set c.p.atomic = lock()": "E_OP_PARSE",
    "set c.p.atomic = lock(a,b)": "E_OP_PARSE",
    "set c.p.scope = lock(gate)": "E_OP_PARSE",
    "set c.p.atomic = flow": "E_OP_PARSE",
    "set c.p.other = flow": "E_OP_PARSE",
    "set O.scope = flow()": "E_OP_PARSE",
}


def rust_status(path, inputs):
    for key, status, span in read_report(path):
        if status == "accept":
            require(not span, f"{key}: unexpected failure location")
        else:
            check_location(key, (inputs/key).read_text(), span)
        yield key, status


def corpus(root, data, expected, suites):
    inputs = root / "inputs"
    inputs.mkdir()
    with (inputs/"op-controls").open("x") as controls:
        for source, status in OP_CONTROLS.items():
            errors = strict.parse_opline(source, authored=True)
            require(isinstance(errors, list) and bool(errors) == (status != "accept"), source)
            print(status, source, sep="\t", file=controls)
    by_label = unique((key.split(".")[-1], key) for key in expected)
    with (inputs/"index").open("x") as index, (root/"python").open("x") as report:
        for label, kind, source in m9_cases.cases(data, ROOT / "docs/lang"):
            key = by_label.pop(label)
            test = "shared" if key in suites["shared"] else "authored"
            (inputs/key).write_text(source)
            print(test,key,kind,expected[key],sep="\t",file=index)
            ok = python_status(key, kind, source, True)
            if test == "shared":
                require(ok == python_status(key, kind, source, False), f"{key}: shipping drift")
            print(key,"accept" if ok else "reject",sep="\t",file=report)
    require(not by_label, f"missing fixtures: {by_label}")


def check_listing(args, env, tests):
    listed = cargo([*args,"--list"],env)
    names = re.findall(r"^(\S+): test$", listed, re.M)
    require(names and sorted(names) == sorted(tests), f"{args}: {names} != {sorted(tests)}")


def paired_records(records, tests, expected):
    require({p.name for p in records.iterdir()} == set(tests), "wrong paired owners")
    results = []
    for owner, keys in tests.items():
        directory = records / owner
        require(not directory.is_symlink() and {p.name for p in directory.iterdir()} == set(keys),
                f"{directory}: wrong paired inventory")
        for key in keys:
            path = directory / key
            require(not path.is_symlink() and path.is_file() and
                    path.read_bytes() == f"{key}\t{expected[key]}\n".encode(),
                    f"{path}: missing or incorrect paired observation")
            results.append((key, "ok"))
    check_records(results, expected)
    return unique(results)


# Independent negative and policy controls have no assertion IDs. Include them
# explicitly in both the listing and the checked libtest result.
SUPPLEMENTAL = {
    "m9_scope": ("inspection", (
        "ambiguity_stays_invalid_when_a_route_is_withheld",
        "authorize_all_namespaces_before_any_lookup_or_work",
        "ceiling_survives_wider_view_and_budget_does_not_run_proofs",
        "duplicate_keeps_visible_application_context_without_private_sites",
        "explicit_interface_ceiling_narrows_even_a_fully_authorized_viewer",
        "inherited_contribution_is_not_a_lookup_grant",
        "public_invariant_cannot_probe_the_inventory_of_private_entries",
        "public_wrapper_withholds_private_origins_and_orders_cost_after_projection",
        "wide_summary_includes_decimal_cost_growth",
        "proof_view_preserves_aggregate_without_private_counts",
        "private_dependency_witnesses_are_not_endpoint_grants",
        "hidden_prefix_macro_and_pattern_match_absence",
        "boundary_filters_the_diagnosed_receiver_before_producers",
        "generated_collision_and_product_fields_keep_the_invocation",
        "effective_concurrency_is_projected_once",
    )),
    "m9_identity": ("refresh", (
        "callers_cannot_bind_to_removed_products",
        "both_consumers_and_original_example",
        "forwarding_bypasses_the_inner_default_for_both_receivers",
        "compared_owners_are_visible_in_both_revisions_or_neither",
        "refresh_consumes_success_and_reparses_only_changed_sources",
        "comparisons",
        "separate_catalogs_cannot_reauthorize_the_previous_source",
        "premise_text_requires_review_across_inherited_and_explicit_references",
        "optional_generator_parentheses_have_no_execution_cost",
        "joining_routes_and_unselected_peers_remain_impacts",
        "scoped_impacts_ignore_unselected_peer_and_global_claim_changes",
        "scoped_parent_does_not_inherit_private_children",
        "scoped_consumer_paths_require_both_container_chains",
        "solver_identity_is_independent_of_fresh_missing_evidence",
        "synthetic_and_manifest_versions_disclose_only_authorized_selectors",
    )),
}


def run_paired(root, suite, tests, due):
    # Check each public inspection and the matching private facts in separate runs.
    # A passing parent or either report alone cannot discharge an assertion.
    expected = unique((key, due[key][1]) for keys in tests.values() for key in keys)
    base = ["-p", "faro_engine", "--features", "m9-stage"]
    module = suite.removeprefix("m9_") + "_evidence"
    runs = [
        ("M9_RECORDS", ["--test", suite, "--"], "", expected),
        ("M9_PRIVATE_RECORDS", ["--lib", "--", module],
         f"candidate::{module}::", dict.fromkeys(expected, "ok") if suite == "m9_snapshot" else expected),
    ]
    reports = []
    for variable, target, prefix, outcomes in runs:
        env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT/".m9/target"))
        env.pop("M9_VIEWS", None)
        env.pop("M9_INTEGRATION", None)
        env.pop("M9_RECORDS", None)
        env.pop("M9_PRIVATE_RECORDS", None)
        names = {prefix + owner for owner in tests}
        if prefix and suite in PAIRED[1:]:
            names.add(prefix + "comparator_faults")
        if prefix and suite == "m9_preflight":
            names.update(prefix + test for test in ("priority_controls", "concrete_roots", "catalog_parameters"))
        if prefix and suite == "m9_expansion":
            names.add(prefix + "stage_and_site_controls")
        if prefix and suite == "m9_destinations":
            names.add(prefix + "gate_and_type_controls")
        if prefix and suite == "m9_proof":
            names.update(prefix + test for test in ("focused_scope", "solver_evidence"))
        if suite == "m9_contexts":
            # libtest prints the raw identifier. Registry and record names stay literal.
            names.remove(prefix + "static")
            names.add(prefix + "r#static")
        args = base + target
        if prefix and suite in SUPPLEMENTAL:
            section, extra = SUPPLEMENTAL[suite]
            selector = f"candidate::{section}::tests::"
            args.append(selector)
            names.update(selector + test for test in extra)
        check_listing(args, env, names)
        records = root / suite / variable
        records.mkdir(parents=True)
        for owner in tests:
            (records/owner).mkdir()
        if suite == "m9_scope":
            env["M9_INTEGRATION"] = str(root)
        else:
            views = root / suite / (variable + "_views")
            views.mkdir()
            env["M9_VIEWS"] = str(views)
        env[variable] = str(records)
        check_run(cargo([*args, "--nocapture"], env), names)
        reports.append(paired_records(records, tests, outcomes))
        if "M9_VIEWS" in env:
            require({p.name for p in views.iterdir()} ==
                    {f"{key}.{scope}" for key in expected if not key.startswith("T16.")
                     for scope in ("Full", "Public")},
                    f"{suite}: missing or extra scoped observations")
            for path in views.iterdir():
                require(not path.is_symlink() and path.is_file() and path.stat().st_size,
                        f"{path}: invalid observation")
    compare(*reports)
    print(f"{len(expected)} {suite} cases verified publicly and privately across {len(tests)} owners")
    return reports[0]


def run_suite(root, suite, tests):
    package = OWNERS[suite]
    feature = "m9-stage" if package == "faro_syntax" else "faro_engine/m9-stage"
    args = ["-p",package,"--features",feature,"--test",suite,"--"]
    # CLI is also exercised by the default workspace gate.
    env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT/".m9/target"))
    check_listing(args, env, tests)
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
                    if suite != "m9_syntax":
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
        (root/"rust").mkdir()
        corpus(root, data, oracle, suites["m9_oracle"])
        scope = suites.pop("m9_scope")
        for suite in PAIRED[:-1]:
            observed.update(run_paired(root, suite, suites.pop(suite), due))
        for suite,tests in suites.items():
            observed.update(run_suite(root,suite,tests))
        reports = list((root/"rust").iterdir())
        require({p.name for p in reports} == set(suites["m9_oracle"]), "wrong oracle reports")
        rust = {}
        for path in reports:
            actual = unique(rust_status(path, root/"inputs"))
            compare(actual, {key: oracle[key] for key in suites["m9_oracle"][path.name]})
            rust.update(actual)
        check_oracles(rust, unique(read_report(root/"python")), oracle)
        compare(unique(read_report(root/"inputs"/"op-results")), OP_CONTROLS)
        # Integration consumes only this run's completed prior comparisons. Syntax,
        # isolation and harness controls keep their own owners and authority.
        with (root/"completed").open("x") as index:
            for key, deadline, owner, _, outcome in data["assertions"]:
                if deadline != "i" or key.startswith("T3.resident."):
                    status = "ok" if owner.startswith(("m9_oracle::", "m9_syntax::",
                                                       *(f"{s}::" for s in PAIRED))) else outcome
                    require(observed.get(key) == status, f"missing or incorrect predecessor: {key}")
                    print(key, owner, outcome, sep="\t", file=index)
        observed.update(run_paired(root, "m9_scope", scope, due))
    normalized = tuple(f"{suite}::" for suite in ("m9_oracle", "m9_syntax", *PAIRED))
    compare(observed, {key: "ok" if owner.startswith(normalized) else value
                       for key, (owner, value) in due.items()})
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

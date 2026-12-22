"""Verify the frozen M10a suite without writing or regenerating expectations."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).parent / "m10"))
from baseline import BASE
from cases import resolved, SCHEDULE_PIN, DEADLINE_PIN, deadlines, portable_cases
from compare import STUDIO_BASE, compare, due, check_gate, save_rows
from execute import execute, executed_cases
from historical import inventory as history
from inventory import DATA, fields, items, schedule, verify_register
from materialize import (STAGED_DELTAS, ROOT, STUDIO, git, PROBE_PIN, STUDIO_PIN, digest, materialize, read,
                         require, authenticated, regular_bytes)
from mutations import faults, reject
from portable import checked_inventory, environment, sources
from technology import self_test

REGISTRY_PIN = "4d9cf2590dc224ae1c16727cad7156d2e125263990c2478ec4fbd3edfb870a7c"


F_ADDITIONS = {
    "crates/faro_engine/src/candidate/inspection/operations.rs",
    "crates/faro_engine/src/candidate/inspection/operations/changes.rs",
    "crates/faro_engine/src/candidate/inspection/operations/claims.rs",
    "crates/faro_engine/src/candidate/inspection/operations/paths.rs",
    "crates/faro_engine/src/candidate/m10_tests/constructors.rs",
    "crates/faro_engine/src/candidate/m10_tests/driver/cases.rs",
    "crates/faro_engine/src/candidate/m10_tests/driver/claims.rs",
    "crates/faro_engine/src/candidate/m10_tests/driver/lifts.rs",
    "crates/faro_engine/src/candidate/m10_tests/driver/mutants.rs",
    "crates/faro_engine/src/candidate/m10_tests/driver/paths.rs",
    "crates/faro_engine/src/candidate/m10_tests/driver/records.rs",
    "crates/faro_engine/src/candidate/m10_tests/driver/refresh.rs",
    "crates/faro_engine/src/candidate/m10_tests/driver/views.rs",
    "crates/faro_engine/src/candidate/operational/mutation.rs",
    "crates/faro_engine/src/candidate/operational/mutation/delta.rs",
    "crates/faro_engine/src/candidate/operational/overrides.rs",
    "crates/faro_engine/src/candidate/operational/replay.rs",
    "crates/faro_engine/src/check/e3/explore/operational/replay.rs",
    "crates/faro_engine/src/check/e3/explore/operational/replay/hits.rs",
    "tools/ci/m10/disclosure.py",
    "tools/ci/m10/disclosure_contract.py",
    "tools/ci/m10/replay_contract.py",
    "tools/m10/expected/operations/f.json",
}

F_MODIFICATIONS = {
    "crates/faro_engine/src/candidate/destinations_evidence.rs",
    "crates/faro_engine/src/candidate/evidence.rs",
    "crates/faro_engine/src/candidate/evidence/input.rs",
    "crates/faro_engine/src/candidate/evidence/input/ports.rs",
    "crates/faro_engine/src/candidate/hooks_evidence.rs",
    "crates/faro_engine/src/candidate/inspection.rs",
    "crates/faro_engine/src/candidate/inspection/access.rs",
    "crates/faro_engine/src/candidate/inspection/api.rs",
    "crates/faro_engine/src/candidate/inspection/proof.rs",
    "crates/faro_engine/src/candidate/inspection/settings.rs",
    "crates/faro_engine/src/candidate/m10_tests.rs",
    "crates/faro_engine/src/candidate/m10_tests/driver.rs",
    "crates/faro_engine/src/candidate/operational.rs",
    "crates/faro_engine/src/candidate/operational/admission.rs",
    "crates/faro_engine/src/candidate/operational/events.rs",
    "crates/faro_engine/src/candidate/operational/paths/groups.rs",
    "crates/faro_engine/src/candidate/operational/report.rs",
    "crates/faro_engine/src/candidate/refresh/verification.rs",
    "crates/faro_engine/src/candidate/routes.rs",
    "crates/faro_engine/src/check/e3/explore/feasibility.rs",
    "crates/faro_engine/src/check/e3/explore/invariants.rs",
    "crates/faro_engine/src/check/e3/explore/mod.rs",
    "crates/faro_engine/src/check/e3/explore/operational.rs",
    "crates/faro_engine/src/check/e3/explore/operational/deferred.rs",
    "crates/faro_engine/src/check/e3/explore/operational/dispatch.rs",
    "crates/faro_engine/src/check/e3/explore/operational/edges.rs",
    "crates/faro_engine/src/check/e3/explore/operational/roots.rs",
}

E_ADDITIONS = {
    "crates/faro_engine/src/candidate/m10e_tests.rs",
    "crates/faro_engine/src/candidate/m10e_tests/accounting.rs",
    "crates/faro_engine/src/candidate/m10e_tests/bounds.rs",
    "crates/faro_engine/src/candidate/m10e_tests/consent.rs",
    "crates/faro_engine/src/candidate/m10e_tests/corruptions.rs",
    "crates/faro_engine/src/candidate/m10e_tests/effects.rs",
    "crates/faro_engine/src/candidate/m10e_tests/effects/terminals.rs",
    "crates/faro_engine/src/candidate/m10e_tests/fields.rs",
    "crates/faro_engine/src/candidate/m10e_tests/fixtures.rs",
    "crates/faro_engine/src/candidate/m10e_tests/legacy.rs",
    "crates/faro_engine/src/candidate/m10e_tests/obligations.rs",
    "crates/faro_engine/src/candidate/m10e_tests/records.rs",
    "crates/faro_engine/src/candidate/m10e_tests/retries.rs",
    "crates/faro_engine/src/candidate/m10e_tests/retries/handlers.rs",
    "crates/faro_engine/src/candidate/m10e_tests/sources.rs",
    "crates/faro_engine/src/candidate/m10e_tests/sources/failures.rs",
    "crates/faro_engine/src/candidate/m10e_tests/sources/inputs.rs",
    "crates/faro_engine/src/candidate/m10e_tests/sources/waves.rs",
    "crates/faro_engine/src/candidate/m10e_tests/transport.rs",
    "crates/faro_engine/src/candidate/operational/broker.rs",
    "crates/faro_engine/src/candidate/operational/dispatch_inputs.rs",
    "crates/faro_engine/src/candidate/operational/drivers.rs",
    "crates/faro_engine/src/candidate/operational/effect_records.rs",
    "crates/faro_engine/src/candidate/operational/effects.rs",
    "crates/faro_engine/src/check/e3/explore/effects.rs",
    "crates/faro_engine/src/check/e3/explore/effects/obligations.rs",
    "crates/faro_engine/src/check/e3/explore/effects/products.rs",
    "crates/faro_engine/src/check/e3/explore/effects/routing.rs",
    "crates/faro_engine/src/check/e3/explore/event_checks/dispatch.rs",
    "crates/faro_engine/src/check/e3/explore/event_checks/effects.rs",
    "crates/faro_engine/src/check/e3/explore/event_checks/joins.rs",
    "crates/faro_engine/src/check/e3/explore/operational/deferred.rs",
    "crates/faro_engine/src/check/e3/explore/operational/dispatch.rs",
    "crates/faro_engine/src/check/e3/explore/operational/joins.rs",
    "tools/ci/m10/effects.py",
    "tools/ci/m10/effects_contract.py",
    "tools/m10/expected/operations/e.json",
}

BINDING_ADDITIONS = {
    "crates/faro_engine/src/candidate/operational/binding.rs",
    "crates/faro_engine/src/candidate/operational/binding/tests.rs",
}

BINDING_MODIFICATIONS = {
    "crates/faro_engine/src/candidate/m10c_tests.rs",
    "crates/faro_engine/src/candidate/operational.rs",
    "crates/faro_engine/src/candidate/operational/exits.rs",
    "crates/faro_engine/src/candidate/operational/invocation.rs",
    "crates/faro_engine/src/candidate/operational/paths.rs",
    "crates/faro_engine/src/candidate/operational/paths/rejected.rs",
    "crates/faro_engine/src/candidate/operational/regions.rs",
    "crates/faro_engine/src/candidate/operational/relational.rs",
    "crates/faro_engine/src/candidate/operational/values.rs",
    "crates/faro_engine/src/check/e3/explore/operational.rs",
}


REFERENCE_ADDITIONS = {
    "crates/faro_engine/src/candidate/evidence/input/history.rs",
    "crates/faro_engine/src/candidate/evidence/input/history/tests.rs",
}

REFERENCE_MODIFICATIONS = {
    "crates/faro_engine/src/check/e3/explore/search.rs",
}

VALIDATOR_ADDITIONS = {
    "crates/faro_engine/src/candidate/evidence/input/history/outcome_tests.rs",
}


def registry():
    sources = [*DATA.glob("*.json"), *(DATA / "expected").rglob("*.json")]
    return {str(p.relative_to(DATA)): digest(regular_bytes(p)) for p in sorted(sources)}


def validate_schedule(rows, mirror=None):
    registered = due(resolved(rows))
    require(deadlines(rows) == DEADLINE_PIN, "changed deadline")
    require(rows == schedule(mirror), "changed case or outcome")
    return registered


def baseline(repo, revision, studio):
    require(revision == (STUDIO_BASE if studio else BASE), "stale baseline")
    git(repo, "merge-base", "--is-ancestor", revision, "HEAD")
    require(repo == (STUDIO if studio else ROOT), "wrong baseline owner")
    for owner, expected in (
        (ROOT, "7eb21fceeafee2d970c4691e68f28a58d34501c3a2f300e75b71261b58a8427a"),
        (STUDIO, "244f65666accd8dd3b6d2e0df9437abbeb61b377b91484a167b74fbd52d768ab"),
    ):
        entry = git(owner, "ls-files", "--stage", "-z", "--", "AGENTS.md")
        require(re.fullmatch(rb"100(?:644|755) [0-9a-f]{40} 0\tAGENTS\.md\0", entry),
                f"{owner.name}: expected one tracked regular AGENTS.md")
        require(digest(regular_bytes(owner / "AGENTS.md")) == expected,
                f"{owner.name}: unreviewed AGENTS.md")
    changed = git(repo, "diff", "--no-ext-diff", "--name-only", "-z", revision, "--").decode().split("\0")
    tracked = git(repo, "ls-files", "-co", "--exclude-standard", "-z").decode().split("\0")
    original = set(git(repo, "ls-tree", "-r", "--name-only", "-z", revision).decode().split("\0"))
    for path in (set(changed) | (set(tracked) - original)) - {""}:
        if studio:
            # Git housekeeping and local agent instructions are not fixture inputs.
            permitted = path in {".gitignore", "AGENTS.md"} or path.startswith((".agents/", "tools/m10/inputs/"))
        else:
            permitted = path in STAGED_DELTAS or path.startswith((
                                         "crates/faro_engine/src/candidate/m10_tests/",
                                         "tools/m10/", "tools/ci/m10/",
                                         "crates/faro_engine/tests/support/m10/")) or path in {
                "AGENTS.md",
                "docs/roadmap/progress.md", "docs/roadmap/roadmap.md",
                "docs/roadmap/milestones/m10.md", "docs/plans/m10a-implementation.review.md",
                "docs/plans/m10-standard-library-migration.plan.md",
                "docs/plans/m10-standard-library-migration.review.md",
                "tools/ci/check_m10.py", "tools/ci/m10_determinism.sh", "Makefile",
                "crates/faro_engine/src/parallel/probe.rs",
                "crates/faro_engine/src/parallel/probe/work.rs",
                "crates/faro_engine/tests/m10_catalogs.rs",
                "crates/faro_engine/tests/m10_audit.rs",
                "crates/faro_engine/tests/m10_operations.rs",
                "crates/faro_engine/src/candidate/m10_tests.rs",
                "crates/faro_engine/src/candidate/operational.rs",
                "crates/faro_engine/src/candidate/operational/projections.rs",
                "docs/plans/m10b-implementation.review.md",
                "docs/plans/m10b.1-implementation.review.md",
                "docs/plans/m10b.2-implementation.review.md",
                "docs/plans/m10c-implementation.review.md",
                "docs/plans/m10d-implementation.review.md",
                "docs/plans/m10e-implementation.review.md",
                "docs/plans/m10f-prior-outcome-validator.plan.md",
                "docs/plans/m10f-prior-outcome-validator.review.md",
                "docs/plans/m10f-prior-outcome-validator-implementation.review.md",
                "docs/plans/m10f-reference-history-correction.plan.md",
                "docs/plans/m10f-reference-history-correction.review.md",
                "docs/plans/m10f-reference-history-correction-implementation.review.md",
                "docs/plans/m10f-operational-binding-correction.plan.md",
                "docs/plans/m10f-operational-binding-correction.review.md",
                "docs/plans/m10f-operational-binding-correction-implementation.review.md",
                "docs/plans/m10f-implementation.review.md",
                *F_ADDITIONS,
                *F_MODIFICATIONS,
                *E_ADDITIONS,
                *BINDING_ADDITIONS,
                *REFERENCE_ADDITIONS,
                *VALIDATOR_ADDITIONS,
                "crates/faro_engine/src/candidate/m10d_tests.rs",
                "crates/faro_engine/src/candidate/m10d_tests/accounting.rs",
                "crates/faro_engine/src/candidate/m10d_tests/actors.rs",
                "crates/faro_engine/src/candidate/m10d_tests/bounds.rs",
                "crates/faro_engine/src/candidate/m10d_tests/bounds/probes.rs",
                "crates/faro_engine/src/candidate/m10d_tests/controls.rs",
                "crates/faro_engine/src/candidate/m10d_tests/controls/dispatch.rs",
                "crates/faro_engine/src/candidate/m10d_tests/controls/generated.rs",
                "crates/faro_engine/src/candidate/m10d_tests/events.rs",
                "crates/faro_engine/src/candidate/m10d_tests/fixtures.rs",
                "crates/faro_engine/src/candidate/m10d_tests/locks.rs",
                "crates/faro_engine/src/candidate/m10d_tests/records.rs",
                "crates/faro_engine/src/candidate/m10d_tests/records/identity.rs",
                "crates/faro_engine/src/candidate/m10d_tests/reentrancy.rs",
                "crates/faro_engine/src/candidate/m10d_tests/replay.rs",
                "crates/faro_engine/src/candidate/m10d_tests/transactions.rs",
                "crates/faro_engine/src/candidate/m10d_tests/transactions/commit.rs",
                "crates/faro_engine/src/candidate/operational/actors.rs",
                "crates/faro_engine/src/candidate/operational/events.rs",
                "crates/faro_engine/src/candidate/operational/interfaces.rs",
                "crates/faro_engine/src/candidate/operational/invocation.rs",
                "crates/faro_engine/src/candidate/operational/paths/groups.rs",
                "crates/faro_engine/src/candidate/operational/paths/rejected.rs",
                "crates/faro_engine/src/candidate/operational/seed_checks.rs",
                "crates/faro_engine/src/check/e3/explore/attempts.rs",
                "crates/faro_engine/src/check/e3/explore/commit.rs",
                "crates/faro_engine/src/check/e3/explore/event_checks.rs",
                "crates/faro_engine/src/check/e3/explore/event_checks/admission.rs",
                "crates/faro_engine/src/check/e3/explore/event_checks/call.rs",
                "crates/faro_engine/src/check/e3/explore/event_checks/triggers.rs",
                "crates/faro_engine/src/check/e3/explore/joint.rs",
                "crates/faro_engine/src/check/e3/explore/operational/edges.rs",
                "crates/faro_engine/src/check/e3/explore/operational/reads.rs",
                "crates/faro_engine/src/check/e3/explore/operational/roots.rs",
                "crates/faro_engine/src/check/e3/explore/policies.rs",
                "crates/faro_engine/src/check/e3/explore/waits.rs",
                "crates/faro_engine/src/candidate/calls/domains.rs",
                "crates/faro_engine/src/candidate/m10c_tests.rs",
                "crates/faro_engine/src/candidate/m10c_tests/checkout.rs",
                "crates/faro_engine/src/candidate/m10c_tests/fixtures.rs",
                "crates/faro_engine/src/candidate/m10c_tests/limits.rs",
                "crates/faro_engine/src/candidate/m10c_tests/protocol.rs",
                "crates/faro_engine/src/candidate/m10c_tests/records.rs",
                "crates/faro_engine/src/candidate/operational/admission.rs",
                "crates/faro_engine/src/candidate/operational/dependencies.rs",
                "crates/faro_engine/src/candidate/operational/exits.rs",
                "crates/faro_engine/src/candidate/operational/limits.rs",
                "crates/faro_engine/src/candidate/operational/ownership.rs",
                "crates/faro_engine/src/candidate/operational/partition.rs",
                "crates/faro_engine/src/candidate/operational/paths.rs",
                "crates/faro_engine/src/candidate/operational/properties.rs",
                "crates/faro_engine/src/candidate/operational/regions.rs",
                "crates/faro_engine/src/candidate/operational/relational.rs",
                "crates/faro_engine/src/candidate/operational/report.rs",
                "crates/faro_engine/src/candidate/operational/terms.rs",
                "crates/faro_engine/src/candidate/operational/values.rs",
                "crates/faro_engine/src/check/e2_smt/assignment.rs",
                "crates/faro_engine/src/check/e2_smt/evaluate.rs",
                "crates/faro_engine/src/check/e2_smt/paths.rs",
                "crates/faro_engine/src/check/e3/explore/feasibility.rs",
                "crates/faro_engine/src/check/e3/explore/operational.rs",
                "crates/faro_engine/src/check/e3/explore/search.rs",
                "crates/faro_engine/src/check/e3/explore/seeds.rs",
                "crates/faro_engine/src/check/e3/model/operational.rs",
                "crates/faro_engine/src/check/smt_solver/staged.rs",
                "crates/faro_engine/src/check/smt_solver/staged/frame.rs",
                "crates/faro_engine/tests/m10_ddl_parity.rs",
                "crates/faro_engine/src/ddl_facts.rs",
                "crates/faro_engine/src/profiles/mod.rs",
                "crates/faro_engine/src/profiles/postgres/mod.rs",
                "crates/faro_engine/src/profiles/postgres/ddl/mod.rs",
                "crates/faro_engine/src/profiles/postgres/ddl/names.rs",
                "crates/faro_engine/src/profiles/postgres/ddl/types.rs",
            }
        require(permitted, "unreviewed delta in sibling" if studio else f"unreviewed delta: {path}")
    if not studio:
        for path, sha in {
            "Makefile": "bc1198083daa73d52bbe67110695bed97ea926e441b94dbf39511c6d75a6d0fe",
            "crates/faro_engine/src/parallel/probe.rs": PROBE_PIN,
        }.items():
            require(digest((repo / path).read_bytes()) == sha, "unreviewed baseline edit")
    return tracked


def pair(out):
    trusted = authenticated()
    faro = trusted.cases
    studio = authenticated(STUDIO, STUDIO_PIN).cases
    for name, repo, revision in (("faro", ROOT, BASE), ("studio", STUDIO, STUDIO_BASE)):
        paths = baseline(repo, revision, name == "studio")
        hashes = {}
        for path in sorted(filter(None, paths)):
            p = repo / path
            hashes[path] = digest(p.read_bytes()) if p.is_file() and not p.is_symlink() else None
        (out / f"{name}.json").write_text(json.dumps(hashes))
    require(len(studio) == 6 and len(faro) == 15, "missing mirror")
    for case, files in studio.items():
        if case.startswith("conformance-iam-"):
            key = ".faro/app/security/iam.faro"
            require(files[key] == faro["iam-showcase"][key], case)
        else:
            require(files == faro[case], case)
    for cases in (faro, studio):
        for files in cases.values():
            root = materialize(files)
            shutil.rmtree(root)
    return trusted


def inventory_faults():
    from materialize import checked_delta
    hashes = sources()
    require(len(E_ADDITIONS) == 37 and E_ADDITIONS <= hashes.keys(), "M10e additions")
    require(len(BINDING_ADDITIONS) == 2 and len(BINDING_MODIFICATIONS) == 10,
            "operational binding paths")
    require(len(REFERENCE_ADDITIONS) == 2 and len(REFERENCE_MODIFICATIONS) == 1,
            "Reference history paths")
    require(len(VALIDATOR_ADDITIONS) == 1, "validator paths")
    reviewed = (E_ADDITIONS | BINDING_ADDITIONS | BINDING_MODIFICATIONS
                | REFERENCE_ADDITIONS | REFERENCE_MODIFICATIONS | VALIDATOR_ADDITIONS)
    require(len(reviewed) == 53 and reviewed <= hashes.keys()
            and reviewed.isdisjoint(STAGED_DELTAS), "distinct reviewed paths")
    require(len(F_ADDITIONS) == 23 and len(F_MODIFICATIONS) == 27 and
            F_MODIFICATIONS <= hashes.keys() and len(STAGED_DELTAS) == 54, "M10f tree")
    reviewed |= F_ADDITIONS
    require(len(reviewed) == 76 and reviewed <= hashes.keys() and
            reviewed.isdisjoint(STAGED_DELTAS), "M10f path controls")
    failures = []
    for path in sorted(reviewed):
        changed = hashes.copy()
        del changed[path]
        failures.append(reject("missing " + path, checked_inventory, changed))
        changed[path] = digest(regular_bytes(ROOT / path) + b"!")
        failures.append(reject("substitution " + path, checked_inventory, changed))
    for path, (old, new) in sorted(STAGED_DELTAS.items()):
        checked_delta(path, old, hashes[path])
        failures.append(reject("historical " + path, checked_delta, path, "0"*64, new))
        failures.append(reject("current " + path, checked_delta, path, old, "0"*64))
    require(len(failures) == len(set(failures)) == 260, "inventory controls")
    return failures


def controls(out):
    mirror = pair(out)
    require(digest(regular_bytes(DATA / "schedule.json")) == SCHEDULE_PIN, "schedule pin")
    require(digest(json.dumps(registry(), sort_keys=True).encode()) == REGISTRY_PIN, "registry pin")
    rows = read(DATA / "schedule.json")
    owned = validate_schedule(rows, mirror)
    require(fields() == read(DATA / "fields.json"), "04 field drift")
    require(items(mirror) == read(DATA / "items.json"), "historical item drift")
    require(history() == read(DATA / "history.json"), "trajectory drift")
    manifest = read(DATA / "fixtures.json")
    verify_register(manifest, mirror, rows)
    commands = []
    failures = faults(rows, lambda candidate: validate_schedule(candidate, mirror), manifest, commands)
    failures.extend(inventory_faults())
    failures.append(reject("stale base", baseline, ROOT, STUDIO_BASE, False))
    require(set(read(DATA / "decisions.json")["fault.1"]) <= set(failures), "fault.1")
    require(len(failures) == len(set(failures)) and len(failures) >= 30, "fault suite")
    (out / "faults.json").write_text(json.dumps(failures))
    (out / "negative-child.json").write_text(json.dumps(commands))
    print(len(failures), "negative controls rejected", flush=True)
    # R gates run separately. Their own drivers check their scheduled IDs.
    return {key: owned[key] for key in portable_cases()}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--due", action="store_true", required=True)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--require-z3", action="store_true")
    mode.add_argument("--without-solver", action="store_true")
    args = parser.parse_args()
    out = Path(tempfile.mkdtemp(prefix="m10-evidence-")).resolve()
    print("M10 evidence", out, flush=True)
    mode = "absent" if args.without_solver else "live"
    with environment(absent=args.without_solver):
        technology = self_test(sources())
        (out / "technology.json").write_text(json.dumps(technology, sort_keys=True, indent=2) + "\n")
        owned = controls(out)
        if args.without_solver:
            os.environ["CARGO_TARGET_DIR"] = str(ROOT / ".m9/m10/without-solver/target")
        else:
            os.environ.setdefault("CARGO_TARGET_DIR", str(ROOT / ".m9/m10/target"))
        actual = execute(out / "due", mode, local=True)
        require(set(owned) == executed_cases(actual, mode), "unexecuted case")
        audit = read(out / "due/run.json")
        rejected = read(out / "faults.json") + read(out / "due/rejected.json")
        from static_audit import challenges
        fault = challenges(out / "due/static", audit["run"])
        rows = {"fault.1": (read(out / "negative-child.json"), {"rejected": rejected}),
                "fault.2": (read(out / "due/static-commands.json"), {"rejected": fault})}
        from operations import challenges as operation_challenges
        rows["fault.3"] = (read(out / "due/operations-commands.json"),
                           operation_challenges(actual["operations"], mode))
        from actors import challenges as actor_challenges
        rows["fault.4"] = (read(out / "due/actors-commands.json"),
                           actor_challenges(actual["actors"], mode))
        from effects import challenges as effect_challenges
        rows["fault.5"] = (read(out / "due/effects-commands.json"),
                           effect_challenges(actual["effects"], mode))
        from disclosure import fault_record
        rows["fault.6"] = (read(out / "due/disclosure-commands.json"),
                           fault_record(out / "due", audit["run"], mode, actual["disclosure"]))
        require(len(rows) == 6, "local fault groups")
        check_gate("mutations", rows)
        save_rows(out, audit["run"], mode, rows)
        sources()
    oracle = read(DATA / "expected/audit/oracles.json")
    compare(oracle, {key: status for rows in actual["oracles"]["rust"].values()
                     for key, status, _ in rows})
    compare(read(DATA / "expected/audit/isolation.json"),
            {"default": actual["default"], "unified": actual["unified"],
             "tests": sorted(owned["isolation"]["assertions"])})
    print("M10f", len(owned), "executed cases plus fault.1, fault.2, fault.3, fault.4, fault.5 and fault.6, 150 snapshot and 240 paired syntax observations, no early credits", out)


if __name__ == "__main__":
    main()

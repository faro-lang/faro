"""Verify the frozen M10a suite without writing or regenerating expectations."""
import argparse
from contextlib import redirect_stdout
from io import BytesIO, StringIO
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import platform
import sys
import tempfile
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent / "m10"))
from baseline import BASE
from cases import resolved, SCHEDULE_PIN, DEADLINE_PIN, deadlines, portable_cases
from compare import STUDIO_BASE, compare, due, check_gate, save_rows
from execute import execute, executed_cases
from historical import inventory as history
from inventory import DATA, fields, items, schedule, verify_register
import k2
import studio_guard
from materialize import (ROLE_PAIRS, STAGED_DELTAS, ROOT, STUDIO, git, PROBE_PIN, STUDIO_PIN, digest, materialize, read,
                         require, authenticated, regular_bytes, unique)
from mutations import faults, reject
from portable import (check_assignment, checked_inventory, environment, guard_inputs, issue_ticket, parity, seal,
                      sources)
from technology import self_test

REGISTRY_PIN = "6545b3278c90aa65e3577510cd674d1733d0dda4ccd95235c4e10493c72c0c26"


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

K2_ADDITIONS = {
    "crates/faro_engine/src/candidate/binding/k2.rs",
    "crates/faro_engine/src/candidate/binding/k2/confirm.rs",
    "crates/faro_engine/src/candidate/binding/k2/flags.rs",
    "crates/faro_engine/src/candidate/binding/k2/tests.rs",
    "crates/faro_engine/src/candidate/binding/k2/tests/cases.rs",
    "crates/faro_engine/src/candidate/binding/k2/written.rs",
    "crates/faro_engine/src/candidate/inspection/column_values.rs",
    "crates/faro_engine/tests/k2_eligibility.rs",
    "tools/ci/m10/k2.py",
    "tools/ci/m10/k2_cases.py",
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
    agents = studio_guard.inspect()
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
            permitted = (path in agents or path in {".gitignore", "AGENTS.md"}
                         or path.startswith((".agents/", "tools/m10/inputs/")))
        else:
            permitted = path in ROLE_PAIRS or path in STAGED_DELTAS or path.startswith((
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
                *K2_ADDITIONS,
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
            **{name: pair[1] for name, pair in ROLE_PAIRS.items()},
            "Makefile": "bc1198083daa73d52bbe67110695bed97ea926e441b94dbf39511c6d75a6d0fe",
            "crates/faro_engine/src/parallel/probe.rs": PROBE_PIN,
        }.items():
            require(digest(regular_bytes(repo / path)) == sha, "unreviewed baseline edit")
    return tracked


def pair(out):
    studio_guard.candidate()
    trusted = authenticated()
    faro = trusted.cases
    studio = authenticated(STUDIO, STUDIO_PIN).cases
    baseline(ROOT, BASE, False)
    baseline(STUDIO, STUDIO_BASE, True)
    for name, hashes in studio_guard.maps().items():
        with (out / name).open("xb") as stream:
            stream.write(studio_guard.encoded(hashes))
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
            F_MODIFICATIONS <= hashes.keys(), "M10f tree")
    reviewed |= F_ADDITIONS
    require(len(reviewed) == 76 and reviewed <= hashes.keys() and
            reviewed.isdisjoint(STAGED_DELTAS), "M10f path controls")
    reviewed |= K2_ADDITIONS
    require(len(K2_ADDITIONS) == 10 and len(reviewed) == 86 and reviewed <= hashes.keys() and
            len(STAGED_DELTAS) == 77 and reviewed.isdisjoint(STAGED_DELTAS), "K2 path controls")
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
    require(len(failures) == len(set(failures)) == 326, "inventory controls")
    from materialize import checked_pair
    for path, (old, new) in sorted(ROLE_PAIRS.items()):
        checked_pair(path, old, hashes[path])
        failures.append(reject("historical " + path, checked_pair, path, new, new))
        failures.append(reject("current " + path, checked_pair, path, old, old))
    require(len(failures) == len(set(failures)) == 332, "revision pair controls")
    return failures


def revision_faults(mirror, manifest):
    import copy
    from inventory import project_spec
    from materialize import M9_CASES, SPEC04, check_triplet, reversed_m9
    from portable import receipt_faults
    active = {path: regular_bytes(ROOT / path) for path in ROLE_PAIRS}
    old = mirror.sources()[SPEC04]
    history = {SPEC04: old, **reversed_m9(active)}
    roles = check_triplet(history, active)
    failures = [
        reject("K2 mixed triplet", check_triplet, history, {**active, M9_CASES: history[M9_CASES]}),
        reject("K2 missing role", check_triplet, {}, active),
        reject("K2 stale role", check_triplet, history, history),
        reject("K2 swapped roles", check_triplet, active, history),
        reject("K2 stale worker reversal", reversed_m9, history),
    ]
    for n, field in ((7, 1), (8, 2), (96, 0)):
        changed = copy.deepcopy(manifest["static"][SPEC04])
        changed["occurrences"][n][field] += 1
        failures.append(reject(f"K2 ordinal {n}", project_spec, changed, old, active[SPEC04]))
    failures.extend(receipt_faults(roles))
    require(len(failures) == len(set(failures)) == 46, "revision transition controls")
    return failures


def controls(out, ticket):
    mirror = pair(out)
    studio_guard.controls(out, ticket)
    require(digest(regular_bytes(DATA / "schedule.json")) == SCHEDULE_PIN, "schedule pin")
    require(digest(json.dumps(registry(), sort_keys=True).encode()) == REGISTRY_PIN, "registry pin")
    rows = read(DATA / "schedule.json")
    owned = validate_schedule(rows, mirror)
    require(fields() == read(DATA / "fields.json"), "04 field drift")
    require(items(mirror) == read(DATA / "items.json"), "historical item drift")
    require(history() == read(DATA / "history.json"), "trajectory drift")
    manifest = read(DATA / "fixtures.json")
    projection = verify_register(manifest, mirror, rows)
    (out / "active-s0405.json").write_text(json.dumps(projection, sort_keys=True))
    commands = []
    failures = faults(rows, lambda candidate: validate_schedule(candidate, mirror), manifest, commands)
    failures.extend(inventory_faults())
    failures.extend(revision_faults(mirror, manifest))
    failures.append(reject("stale base", baseline, ROOT, STUDIO_BASE, False))
    require(set(read(DATA / "decisions.json")["fault.1"]) <= set(failures), "fault.1")
    require(len(failures) == len(set(failures)) and len(failures) >= 30, "fault suite")
    (out / "faults.json").write_text(json.dumps(failures))
    (out / "negative-child.json").write_text(json.dumps(commands))
    print(len(failures), "negative controls rejected", flush=True)
    # R gates run separately. Their own drivers check their scheduled IDs.
    return {key: owned[key] for key in portable_cases()}


def k2_input_faults(mode, refuse):
    """The sealed inputs must not depend on any expected value."""
    cases, name = k2.oracle(), next(n for n, owner in k2.owners(mode).items() if owner == 0)
    row, wanted = k2.sealed_rows()[name], [k2.assigned_inputs(owner, mode) for owner in range(8)]
    rows = [json.loads(line) for line in cases.metadata("rows.jsonl").splitlines()]
    changed = b"\n".join(k2.canonical({**r, "prediction": "0" * 64, "measurements": []}) for r in rows)
    read_metadata = cases.metadata
    k2.sealed_rows.cache_clear()
    with patch.multiple(cases, field=None, fields=None, iter_field=None, segment=None,
                        metadata=lambda key: changed if key == "rows.jsonl" else read_metadata(key)):
        require([k2.assigned_inputs(owner, mode) for owner in range(8)] == wanted,
                "K2 input depends on an expected value")
    k2.sealed_rows.cache_clear()
    asked = k2.metadata("requests.json")
    with patch.dict(asked, {row["request"]: {**asked[row["request"]], "budget": "1"}}):
        refuse("changed request text", "K2 sealed request", k2.assigned_input, name, row)
    with patch.object(cases, "asset", lambda sha: b"changed"):
        refuse("changed source", "K2 sealed source", k2.assigned_input, name, row)
    # The names which the Rust tables send, made from the archive. Then with one row changed.
    known, owners = k2.sealed_rows(), k2.owners(mode)
    tables = [f"{owner} {n}" for n, owner in owners.items() if k2.asked_kind(known[n])[1] == "table"]
    fed = next(n for n, owner in owners.items() if owner == 5 and k2.asked_kind(known[n])[1] != "table")
    moved, first = next(row for row in tables if row[0] == "5"), tables[0]

    def tables_checked(rows):
        k2.check_tables(mode, BytesIO("".join(row + "\n" for row in rows).encode()))

    paired = [f"paired {fed}", *("paired" + row[1:] if row == moved else row for row in tables)]
    tables_checked(tables)
    tables_checked(paired)
    for label, reason, rows in (
            ("missing", "table", tables[1:]), ("missing paired", "table", [r for r in paired if moved[1:] not in r]),
            ("extra", "table", [*tables, "5 " + fed]), ("repeated", "table", [*tables, first]),
            ("both ways", "table", [*tables, "paired" + moved[1:]]),
            ("of another test", "table", ["0" + first[1:], *tables[1:]]),
            ("paired outside", "paired", [*tables, "paired " + name])):
        refuse("table case " + label, f"K2 {reason} cases", tables_checked, rows)


def edited(fields, name, path, value):
    """Copy the fields of a frame with one inner value replaced."""
    data = json.loads(fields[name])
    at = data
    for step in path[:-1]:
        at = at[step]
    at[path[-1]] = value
    return {**fields, name: k2.canonical(data)}


def k2_comparison_faults(refuse):
    """Change one value of a recorded case which names its solver, then compare."""
    cases = k2.oracle()
    name = next(n for n in sorted(k2.metadata("diffs.json")) if n in k2.owners("live")
                and k2.sealed_rows()[n]["key"][4] == "effects" and len(k2.version_places(n)) > 6)
    linux, darwin = cases.fields(name, "Linux"), cases.fields(name, "Darwin")
    old, view = k2.VERSIONS["Linux"], (0, 2, 1)
    k2.matched(name, k2.comparable(name, linux, "Linux"), darwin)
    require(k2.comparable(name, darwin, "Darwin") == darwin, "K2 changed macOS frame")

    # The ordinary probes agree on both platforms, so only such a case shows a wrong choice of values.
    here = k2.candidates()[name]
    require(here == platform.system(), "K2 native values")
    foreign = k2.encoded(name, "0" * 32, darwin if here == "Linux" else linux)
    refuse("values of the other platform", f"K2 {name} field status differs ", k2.checked_frame, foreign,
           name, "0" * 32, cases.fields(name, here))

    def compared(fields):
        k2.matched(name, k2.comparable(name, fields, "Linux"), darwin)

    identity = json.loads(linux["status"])[7][0]
    status, shown, work = (f"K2 {name} field {field} differs " for field in ("status", "view", "work"))
    for label, reason, field, path, value in (
            ("native value of the other platform", f"K2 {name} version place", "status", (7, 0, 4, 2), "5.4.1"),
            ("version elsewhere", f"K2 {name} unlisted version", "status", (7, 0, 3), old),
            ("missing version place", f"K2 {name} version places", "status", (7, 0, 4), ["z3", True]),
            ("extra version place", f"K2 {name} unlisted version", "status", (2,), [old]),
            ("lookalike version", status, "status", (7, 0, 3), old + "-1"),
            ("identity order", status, "status", (7, 0), [*identity[1::-1], *identity[2:]]),
            ("forged identity", f"K2 {name} unlisted version", "status", (7,),
             [*json.loads(linux["status"])[7], identity]),
            ("changed null", status, "status", (6, 0, 3), None),
            ("stale guard", status, "status", (7, 0, 6, 2), [{"committed": {"id": 1}}]),
            ("changed verdict", shown, "view", (*view, "details", "claims", 0, "verdict"), ["Proved"]),
            ("changed cost", shown, "view", (*view, "cost"), 1),
            ("changed cut", shown, "view", (*view, "truncated"), True),
            ("event count", work, "work", ("windows", 0, 10, 0, 4, 0, 3), 99)):
        refuse(label, reason, compared, edited(linux, field, path, value))
    k2.section.cache_clear()
    with patch.object(cases, "segment", lambda trace: [b"changed"]):
        refuse("changed event text", "K2 section text", compared, linux)
    data = json.loads(linux["work"])
    last = data["windows"][0][10][-1]
    rows = k2.events(last[-1])
    last[-1] = k2.chain([*rows[:-1], rows[0]])
    refuse("recalculated section", "K2 unknown section", compared, {**linux, "work": k2.canonical(data)})
    k2_proof_faults(refuse)
    # A shorter event moves every later block border. A hash over the old borders must not match.
    long = k2.pack(*map(json.dumps, [["a", "x", [], "", [10]]] * 4000))
    short, stale = long.replace(b"[10]", b"[9]", 1), bytes(32)
    for block in (short[:65535], *(short[n:n + 65536] for n in range(65535, len(short), 65536))):
        stale = hashlib.sha256(stale + len(block).to_bytes(8, "little") + block).digest()
    require(len(short) > 65536 and len({k2.chain(long), k2.chain(short), stale.hex()}) == 3, "K2 block border")
    listed = [[at, window, op, field, [size + 1 for size in new], old] for at, window, op, field, new, old in
              k2.metadata("diffs.json")[name]]
    with patch.dict(k2.metadata("diffs.json"), {name: listed}):
        refuse("wrong listed length", f"K2 {name} event length", compared, linux)
    # Compare the case with its partner without a solver, then one that never names a solver.
    absent = cases.fields(k2.partners()[name], "absent")
    k2.compare_modes(name, darwin, absent)
    attempt = len(json.loads(absent["status"])[0]) - 1
    for label, position in (("validation", 6), ("exit", 7), ("reason", 8)):
        refuse("other " + label + " without a solver", f"K2 {name} outcome", k2.compare_modes, name, darwin,
               edited(absent, "status", (0, attempt, position), ["Changed"]))
    refuse("solver name elsewhere", f"K2 {name} solver place", k2.compare_modes, name, darwin,
           edited(absent, "status", (7, 0, 3), "z3"))
    solved = {part[-1] for window in json.loads(darwin["work"])["windows"] for part in window[10]}
    parts = [part[-1] for window in json.loads(absent["work"])["windows"] for part in window[10]]
    trace = next(part for part in parts if part not in solved)
    read_events = k2.events
    with patch.object(k2, "events", lambda at: read_events(at) + read_events(at)[-1:] * (at == trace)):
        refuse("extra event without a solver", f"K2 {name} mode events", k2.compare_modes, name, darwin, absent)
    for label, reason, path, value in (
            ("window exit", "window", ("windows", 0, 7), "x"),
            ("section phase", "phases", ("windows", 0, 10, 0, 2), "x"),
            ("section pass", "phases", ("windows", 0, 10, 0, 3), "x"),
            ("section storage", "phases", ("windows", 0, 10, 0, 5), "x"), ("work version", "windows", ("v",), 0),
            ("hits", "mode hits", ("hits",), [["x"]])):
        refuse("changed " + label + " without a solver", f"K2 {name} {reason}", k2.compare_modes, name, darwin,
               edited(absent, "work", path, value))
    plain = next(n for n in sorted(k2.owners("live")) if n not in k2.metadata("diffs.json"))
    live, absent = cases.fields(plain, "Darwin"), cases.fields(k2.partners()[plain], "absent")
    k2.compare_modes(plain, live, absent)
    refuse("changed count without a solver", f"K2 {k2.partners()[plain]} field work differs ", k2.compare_modes,
           plain, live, edited(absent, "work", ("bytes",), 1))
    refuse("crossed partner", f"K2 {plain} partner", k2.compare_modes, plain, live, cases.fields(
        k2.partners()[name], "absent"))
    without, owned = k2.owners("absent"), k2.owners
    first, second = sorted(without)[:2]
    try:
        for label, chosen in (("missing", {n: owner for n, owner in without.items() if n != first}),
                              ("doubled", without)):
            k2.partners.cache_clear()
            known = k2.sealed_rows()
            twice = {**known, first: known[second]} if label == "doubled" else known
            with (patch.object(k2, "owners", lambda mode, rows=chosen: rows if mode == "absent" else owned(mode)),
                  patch.object(k2, "sealed_rows", lambda rows=twice: rows)):
                refuse(label + " partner without a solver", "K2 mode partners", k2.partners)
    finally:
        k2.partners.cache_clear()


def k2_proof_faults(refuse):
    """Exchange the stored and the donor proof of a view, or name another donor. Then hash its section again."""
    cases, run = k2.oracle(), "0" * 32
    for name in sorted(n for n in k2.metadata("diffs.json") if n in k2.owners("live")):
        linux, darwin = cases.fields(name, "Linux"), cases.fields(name, "Darwin")
        work = json.loads(linux["work"])
        found = next(((part, n) for window in work["windows"] for part in window[10]
                      for n, row in enumerate(k2.events(part[-1]))
                      if row[1] == "sample.phase-link" and row[2][2] != row[2][6]), None)
        if found:
            break
    part, at = found
    rows = k2.events(part[-1])
    stored, donor = rows[at][2][2], rows[at][2][6]
    for label, change in (("exchanged proofs", {2: donor, 6: stored}), ("another donor", {6: stored})):
        keys = [change.get(n, key) for n, key in enumerate(rows[at][2])]
        part[-1] = k2.chain([*rows[:at], [*rows[at][:2], keys, *rows[at][3:]], *rows[at + 1:]])
        forged = {**linux, "work": k2.canonical(work)}
        reason = f"K2 {name} field work differs "
        refuse(label, reason, k2.checked_frame, k2.encoded(name, run, forged), name, run, linux)
        refuse(label + " between platforms", reason, lambda fields=forged: k2.matched(
            name, k2.comparable(name, fields, "Linux"), darwin))


def k2_run_faults(parent, refuse):
    """Change the files, the index, the hits and the logs of small runs made from recorded values."""
    cases, faults = k2.oracle(), k2.metadata("faults.json")
    fault = next(n for n in sorted(faults) if n in k2.owners("live"))
    sample = {n: k2.owners("live")[n] for n in (fault, faults[fault]["clean"], next(iter(k2.owners("live"))))}
    other = {k2.partners()[n]: owner for n, owner in sample.items()}

    def make(label, ticket):
        folder = parent / label / "audit" / ("m10-k2-" + ticket["audit"])
        native = ticket["worker"].split("-")[0]
        for n, owner in (sample if ticket["mode"] == "live" else other).items():
            (folder / str(owner)).mkdir(parents=True, exist_ok=True)
            values = cases.fields(n, native if ticket["mode"] == "live" else "absent")
            (folder / str(owner) / n).write_bytes(k2.encoded(n, ticket["audit"], values))
        for older in ("manifest", "audit/portable.json"):
            (parent / label / older).write_text("equal older results")
        return ticket, folder.parent

    tickets = [dict(worker=w, slot=slot, mode=m, audit=f"{n:032x}") for n, (w, slot, m) in enumerate(k2.JOIN)]
    runs = [make(str(n), ticket) for n, ticket in enumerate(tickets)]
    k2.join(runs, sample)
    # Take the run pair out of the raw frames of a macOS run. This is the comparison text of parity01.
    ticket, audit = runs[2]
    listed = []
    for n, owner in sorted(sample.items()):
        frame = (audit / ("m10-k2-" + ticket["audit"]) / str(owner) / n).read_bytes()
        work, pair = cases.fields(n, "Darwin")["work"], k2.pack("run", ticket["audit"])
        text = frame.replace(pair, b"")
        require(len(text) == len(frame) - len(pair) == json.loads(work)["bytes"] + 84 + 20 + len(work),
                "K2 comparison length")
        listed.append([n, k2.sealed_rows()[n]["key"], f"{owner}/{n}", "live", digest(text)])
    require(all(k2.comparison_rows(*runs[n], sample) == listed for n in (0, 2, 3, 4, 5)), "K2 comparison form")
    for label, changed in (("five runs", runs[:-1]), ("seven runs", [*runs, runs[-1]]),
                           ("crossed runs", [*runs[:4], runs[0], runs[5]])):
        refuse(label, "K2 join order", k2.join, changed, sample)
    ticket, audit = runs[5]
    path = audit / ("m10-k2-" + ticket["audit"]) / str(sample[fault]) / fault
    kept = path.read_bytes()
    path.write_bytes(kept.replace(b'"analyze"', b'"analyse"', 1))
    refuse("changed joined value", f"K2 {fault} field status differs ", k2.join, runs, sample)
    # The older comparison of two runs does not see this change.
    with redirect_stdout(StringIO()):
        parity(runs[3][1].parent, audit.parent)
    path.write_bytes(kept)

    def indexed():
        return k2.assigned_index(path.parents[1], ticket["audit"], "live", "Linux", sample)[0]

    rows = indexed()
    values = cases.fields(fault, "Linux")
    for label, reason, changed in (
            ("frame without its hit", f"K2 {fault} hit count", edited(values, "work", ("hits",), [])),
            ("malformed hits", f"K2 {fault} field work differs ", edited(values, "work", ("hits",), [[]])),
            ("hit as an object", f"K2 {fault} field work differs ", edited(values, "work", ("hits",), [{"a": 1}])),
            ("other value beside a hit", f"K2 {fault} field work differs ", edited(values, "work", ("bytes",), 1))):
        path.write_bytes(k2.encoded(fault, ticket["audit"], changed))
        refuse(label, reason, indexed)
    path.write_bytes(kept)
    spare, away = path.with_name("0" * 64), parent / "kept"
    elsewhere = str(next(owner for owner in sample.values() if owner != sample[fault]))
    for label, reason, change, undo in (
            ("missing frame", "K2 frame files", lambda: path.rename(away), lambda: away.rename(path)),
            ("extra frame", "K2 frame files", lambda: spare.write_bytes(kept), spare.unlink),
            ("extra folder", "K2 test folders", (path.parents[1] / "9").mkdir, (path.parents[1] / "9").rmdir),
            ("frame of another test", "K2 frame files", lambda: path.rename(path.parents[1] / elsewhere / fault),
             lambda: (path.parents[1] / elsewhere / fault).rename(path)),
            ("linked frame", "K2 frame file type", lambda: (path.rename(away), path.symlink_to(away)),
             lambda: (path.unlink(), away.rename(path))),
            ("second link", "K2 frame file type", lambda: os.link(path, away), away.unlink)):
        change()
        refuse(label, reason, indexed)
        undo()
    # Complete the run with logs, then change its records.
    listing = "".join(test + ": test\n" for test in k2.TESTS).encode()
    passed = ("".join(f"test {test} ... ok\n" for test in k2.TESTS) +
              "test result: ok. 8 passed; 0 failed; 0 ignored;").encode()
    runner = b"Running unittests src/lib.rs (target/debug/deps/faro_engine-0a)\n"
    chosen = k2.selectors(ticket["audit"], "live", "/out/run/1/audit/" + path.parents[1].name)
    commands = []
    for (phase, argv, given), text in zip(k2.invocations("live", chosen), (listing, passed), strict=True):
        (audit / ("k2." + phase)).write_bytes(text)
        (audit / ("k2." + phase + ".stderr")).write_bytes(runner)
        commands.append(dict(argv=argv, selectors=given, exit=0, sha256="c" * 64, executable="e" * 64,
                             stdout=digest(text), stderr=digest(runner)))

    def verified(cargo="c" * 64, executable="e" * 64, folder=chosen["M10_OUTPUT"]):
        return k2.verify_assigned(audit, ticket["audit"], "live", "Linux", cargo, executable, folder, sample)

    def record(name, value):
        (audit / name).write_bytes(k2.canonical(value))

    record("k2-commands.json", commands)
    record("k2-index.json", rows)
    require(verified()["hits"] == 1 and verified()["cases"] == 3, "K2 verified sample")
    refuse("other tool", "K2 commands", verified, "d" * 64)
    refuse("other program", "K2 commands", verified, "c" * 64, "d" * 64)
    refuse("container path", "K2 commands", verified, "c" * 64, "e" * 64, str(path.parents[1]))
    for label, value in (("missing command", commands[:1]), ("listing with selectors", [commands[1]] * 2)):
        record("k2-commands.json", value)
        refuse(label, "K2 commands", verified)
    record("k2-commands.json", commands)
    (audit / "k2.execute.stderr").write_bytes(b"\n" + runner)
    refuse("changed log", "K2 commands", verified)
    (audit / "k2.execute.stderr").write_bytes(runner)
    first = rows[0]
    changes = [("order", rows[::-1]), ("missing row", rows[1:])]
    changes += [(key, [{**first, key: value}, *rows[1:]]) for key, value in (
        ("key", rows[1]["key"]), ("sha256", rows[1]["sha256"]), ("run", "f" * 32), ("mode", "absent"))]
    for label, value in changes:
        record("k2-index.json", value)
        refuse("index " + label, "K2 index", verified)
    record("k2-index.json", rows)
    k2_receipt_faults(audit, ticket, chosen["M10_OUTPUT"], sample, commands, refuse)
    k2_hit_faults(fault, {name: json.loads(cases.fields(name, "Linux")["work"])["hits"] for name in sample}, refuse)


def k2_receipt_faults(audit, ticket, folder, sample, commands, refuse):
    """Give the receipt the wrong scope, path or files of a complete small run."""
    (audit / "disclosure-commands.json").write_bytes(k2.canonical([{"executable": "e" * 64}] * 2))

    def receipt(scope, change=None, seen=folder):
        outputs = {str(path.relative_to(audit.parent)): digest(path.read_bytes())
                   for path in audit.rglob("*") if path.is_file()}
        return k2.verify_receipt(audit, ticket, "c" * 64, {**outputs, **(change or {})}, scope, seen, sample)

    def output(name):
        return {f"{audit.name}/{name}": "0" * 64}

    frames = f"m10-k2-{ticket['audit']}"
    require(receipt("assigned")["scope"] == "assigned", "K2 assigned receipt")
    for label, reason, args in (
            ("assigned run as ordinary", "K2 assigned evidence in assertion run", ("ordinary",)),
            ("receipt scope", "K2 scope", ("assertions-only",)),
            ("receipt path of another worker", "K2 commands", ("assigned", None, str(audit / frames))),
            ("receipt frame", "K2 receipt frames", ("assigned", output(frames + "/0/" + "0" * 64))),
            ("receipt log", "K2 receipt output k2.execute", ("assigned", output("k2.execute")))):
        refuse(label, reason, receipt, *args)
    # Turn the same run into an ordinary one: no selectors, no index and no frames.
    shutil.rmtree(audit / frames)
    (audit / "k2-index.json").unlink()
    plain = [{**row, "argv": argv, "selectors": {}}
             for row, (_, argv, _) in zip(commands, k2.invocations("live", {}), strict=True)]
    (audit / "k2-commands.json").write_bytes(k2.canonical(plain))
    require(receipt("ordinary")["scope"] == "assertions-only", "K2 ordinary receipt")
    refuse("ordinary run as assigned", "K2 assigned folder", receipt, "assigned")


def k2_hit_faults(fault, found, refuse):
    """Change what one planned fault or its clean partner reports."""
    clean = k2.metadata("faults.json")[fault]["clean"]
    k2.check_hits(found)
    armed, partner = found[fault][0], found[clean][0]
    other = next(name for name in found if name not in (fault, clean))

    def put(row, position, value):
        return [*row[:position], value, *row[position + 1:]]

    place, result = f"K2 {fault} hit place", f"K2 {fault} hit result"
    for label, reason, change in (
            ("missing", f"K2 {fault} hit count", {fault: []}),
            ("doubled", f"K2 {fault} hit count", {fault: [armed] * 2}),
            ("missing partner", f"K2 {fault} hit count", {clean: []}),
            ("other partner", f"K2 {fault} hit partner", {fault: [put(armed, 1, fault)]}),
            ("phase", place, {fault: [put(armed, 4, "refresh")]}), ("checkpoint", place, {fault: [put(armed, 5, "x")]}),
            ("operand", place, {fault: [put(armed, 7, partner[7][:3])]}),
            ("not armed", result, {fault: [put(armed, 11, False)]}), ("reason", result, {fault: [put(armed, 14, "x")]}),
            ("armed partner", f"K2 {fault} clean result", {clean: [put(partner, 11, True)]}),
            ("original", f"K2 {fault} hit original", {fault: [put(armed, 15, "x")]}),
            ("unplanned", "K2 unplanned hit", {other: [put(armed, 0, other)]})):
        refuse("hit " + label, reason, k2.check_hits, {**found, **change})


def k2_faults(mode):
    """Every K2 control on recorded values. None of them is a product observation."""
    failures = k2.self_test(mode)

    def refuse(label, reason, function, *args):
        failures.append(k2.rejected(label, reason, function, *args))

    k2_input_faults(mode, refuse)
    k2_comparison_faults(refuse)
    with tempfile.TemporaryDirectory(prefix="k2-controls-") as folder:
        k2_run_faults(Path(folder).resolve(), refuse)
    require(len(set(failures)) == len(failures), "K2 control labels")
    return failures


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--due", action="store_true", required=True)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--require-z3", action="store_true")
    mode.add_argument("--without-solver", action="store_true")
    parser.add_argument("--assignment")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    studio_guard.candidate()
    k2.check_environment(os.environ)
    require((args.assignment is None) == (args.output is None), "an assigned run needs its folder")
    if args.output:
        out = args.output
        require(out.is_absolute() and out.parent.resolve(strict=True) / out.name == out, "assigned folder")
        out.mkdir(mode=0o700)
    else:
        out = Path(tempfile.mkdtemp(prefix="m10-evidence-")).resolve()
    print("M10 evidence", out, flush=True)
    mode = "absent" if args.without_solver else "live"
    with environment(absent=args.without_solver) as config:
        trusted = guard_inputs()
        identity, scope = platform.system() + "-" + platform.machine(), "ordinary"
        if args.assignment:
            assignment = json.loads(args.assignment, object_pairs_hook=unique)
            (ticket,), scope = check_assignment(assignment, trusted[2], identity, (("local", mode),))
        else:
            ticket = issue_ticket(identity, "local", mode)
        (out / "k2-faults.json").write_text(json.dumps(k2_faults(mode)))
        technology = self_test(trusted[0])
        (out / "technology.json").write_text(json.dumps(technology, sort_keys=True, indent=2) + "\n")
        owned = controls(out, ticket)
        if args.without_solver:
            os.environ["CARGO_TARGET_DIR"] = str(ROOT / ".m9/m10/without-solver/target")
        else:
            os.environ.setdefault("CARGO_TARGET_DIR", str(ROOT / ".m9/m10/target"))
        actual = execute(out / "due", mode, audit_id=ticket["audit"], local=True, scope=scope)
        require(set(owned) == executed_cases(actual, mode), "unexecuted case")
        audit = read(out / "due/run.json")
        require(audit["run"] == ticket["audit"], "wrong local audit")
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
        oracle = read(DATA / "expected/audit/oracles.json")
        compare(oracle, {key: status for rows in actual["oracles"]["rust"].values()
                         for key, status, _ in rows})
        compare(read(DATA / "expected/audit/isolation.json"),
                {"default": actual["default"], "unified": actual["unified"],
                 "tests": sorted(owned["isolation"]["assertions"])})
        require(guard_inputs() == trusted, "local postflight")
    seal(out, ticket, trusted[2], config, scope)
    print("M10f", len(owned), "executed cases plus fault.1, fault.2, fault.3, fault.4, fault.5 and fault.6, 150 snapshot and 240 paired syntax observations, no early credits", out)


if __name__ == "__main__":
    main()

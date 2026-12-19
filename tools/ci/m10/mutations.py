"""One-fault negative controls for the harness itself."""
import copy
import json
import os
from pathlib import Path
import tempfile
from compare import check_gate, compare, frame, listing
from materialize import digest, require


def reject(label, function, *args):
    try:
        function(*args)
    except (ValueError, FileNotFoundError):
        return label
    raise AssertionError(f"undetected fault: {label}")


def mirrors(temp):
    """Keep the original fault IDs at the index, object and worker boundaries."""
    from materialize import (BASE, FARO_PIN, ROOT, STUDIO_BASE, WORKER_EXPORT, authenticated,
                             batch, check_rows, checked, current_sources, exported, git_inputs,
                             index_rows, tree_ids, worker_folder)
    from unittest.mock import patch
    controls = []
    rows = [dict(case="control", path=name, id=name, group="fixtures", length=6,
                 sha256=digest(b"source"), source=name) for name in ("a", "b")]
    groups = {"fixtures"}
    check_rows(rows, groups)
    mirror = checked(rows, [b"source"] * 2)
    for fault, field, value in [
        ("absolute", "path", "/outside"), ("parent", "path", "../a"),
        ("case", "path", "B"), ("duplicate", "id", "b"), ("prefix", "path", "b/c"),
        ("pair", "path", "b"), ("source", "source", "b"), ("source-parent", "source", "../a"),
        ("source-case", "source", "B"), ("source-prefix", "source", "b/a"),
        ("group", "group", "unowned"), ("digest", "sha256", "z" * 64),
        ("negative", "length", -1), ("bool", "length", True)
    ]:
        controls.append(reject("mirror." + fault, check_rows,
                               [dict(rows[0], **{field: value}), rows[1]], groups))
    for field in ("path", "source"):
        changed = [dict(r, **{field: v}) for r, v in zip(rows, ["e\u0301", "é"])]
        controls.append(reject("mirror.unicode" + ("" if field == "path" else "-source"),
                               check_rows, changed, groups))
    controls.append(reject("mirror.unsorted", check_rows, rows[::-1], groups))
    controls.append(reject("mirror.length", checked, [dict(rows[0], length=7)], [b"source"]))
    for fault in ("linked-index", "fifo-index", "linked-parent", "linked-ancestor",
                  "fifo-origin", "linked-origin", "mirror.extra", "mirror.stale", "source drift"):
        root = temp / fault / "repo"
        base = root / "tools/m10/inputs"
        base.mkdir(parents=True)
        index = base / "index.json"
        index.write_text(json.dumps(rows))
        pin = digest(index.read_bytes())
        for row in rows:
            (root / row["source"]).write_bytes(b"source")
        require(index_rows(root, pin) == rows, "index control")
        current_sources(root, mirror)
        if fault == "mirror.extra":
            (base / "extra").touch()
        elif fault == "mirror.stale":
            index.write_bytes(index.read_bytes() + b" ")
        elif fault == "source drift":
            (root / "a").write_bytes(b"xxxxxx")
        else:
            path = {"index": index, "origin": root / "a", "parent": base.parent,
                    "ancestor": root.parent}[fault.split("-")[1]]
            if fault.startswith("linked"):
                target = path.rename(temp / (fault + "-original"))
                path.symlink_to(target)
            else:
                path.unlink()
                os.mkfifo(path)
        if fault.endswith("origin") or fault == "source drift":
            controls.append(reject(fault, current_sources, root, mirror))
        else:
            controls.append(reject(fault, index_rows, root, pin))

    pinned = index_rows(ROOT, FARO_PIN)[:1]
    git_inputs(ROOT, BASE, pinned)
    controls.append(reject("missing revision", git_inputs, ROOT, "0" * 40, pinned))
    # A returned commit object must match the requested ID, even with a valid header.
    from materialize import git
    actual = git(ROOT, "cat-file", "--batch", data=BASE.encode() + b"\n")

    def commit(revision):
        raw = actual.replace(BASE.encode(), revision.encode(), 1)
        return list(batch([(revision.encode(), b"commit", None)], raw))

    require(commit(BASE), "commit control")
    controls.append(reject("wrong revision", commit, STUDIO_BASE))
    entry = b"100644 blob " + b"1" * 40 + b"\ta\0"
    tree_ids(rows[:1], entry)
    for name, raw in [("link", entry.replace(b"100644", b"120000")),
                      ("executable", entry.replace(b"100644", b"100755")),
                      ("extra", entry * 2), ("short", entry[:-1]), ("missing", b"")]:
        controls.append(reject("tree " + name, tree_ids, rows[:1], raw))
    oid = b"e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"
    frame = oid + b" blob 0\n\n"

    def decode(raw):
        return list(batch([(oid, b"blob", None)], raw))

    require(decode(frame) == [b""], "batch control")
    for name, raw in [("missing", oid + b" missing\n"), ("wrong", frame.replace(b"blob", b"tree")),
                      ("extra", frame * 2), ("short", frame[:-1]), ("identity", oid + b" blob 1\nx\n")]:
        controls.append(reject("blob " + name, decode, raw))

    for fault in ("mirror.missing", "mirror.symlink", "mirror.corrupt", "fifo-mirror",
                  "export identity", "export extra", "export mutable"):
        folder = temp / fault
        folder.mkdir()
        identity = folder / "identity"
        identity.write_bytes(f"{BASE} {FARO_PIN}\n".encode())
        for p in (folder / "a", folder / "b"):
            p.write_bytes(b"source")
            p.chmod(0o444)
        identity.chmod(0o444)
        folder.chmod(0o555)
        require(exported(folder, rows) == mirror, "export control")
        folder.chmod(0o755)
        path = folder / "a"
        if fault == "export extra":
            (folder / "extra").touch()
        elif fault == "export identity":
            identity.chmod(0o644)
            identity.write_bytes(b"wrong")
            identity.chmod(0o444)
        elif fault == "export mutable":
            path.chmod(0o644)
        else:
            path.unlink()
            if fault == "mirror.symlink":
                path.symlink_to("b")
            elif fault == "fifo-mirror":
                os.mkfifo(path)
            elif fault == "mirror.corrupt":
                path.write_bytes(b"xxxxxx")
                path.chmod(0o444)
        folder.chmod(0o555)
        controls.append(reject(fault, exported, folder, rows))
        folder.chmod(0o755)
    with patch.dict(os.environ, {WORKER_EXPORT: str(temp)}):
        controls.append(reject("export in checkout", authenticated))
    worker = temp / "src"
    worker.mkdir()
    (worker / "inventory.json").write_text("{}")
    controls.append(reject("missing export mode", worker_folder, worker, None))
    return controls


def census_inputs(root):
    from baseline import BASE, census_entries, launch, verify_tree
    from materialize import ROOT, git
    from portable import check_cargo_config
    from unittest.mock import patch
    raw = git(ROOT, "ls-tree", "-rz", BASE)
    entries = census_entries(raw)
    require(len(entries) == 736 and sum(mode == 0o755 for mode, _ in entries.values()) == 2,
            "census tree control")
    tests = []
    for fault, changed in (("omission", raw.split(b"\0", 1)[1]),
                           ("mode", raw.replace(b"100755", b"100644", 1)),
                           ("blob", raw.replace(entries["Cargo.toml"][1], b"0" * 40, 1))):
        tests.append(reject("census listing " + fault, census_entries, changed))
    parent = root / "temp-parent"
    child = parent / "source"
    child.mkdir(parents=True)
    file = child / "input"
    file.write_bytes(b"raw")
    file.chmod(0o644)
    files = {"input": (0o644, b"raw")}
    verify_tree(child, files)
    file.chmod(0o755)
    tests.append(reject("census output mode", verify_tree, child, files))
    file.chmod(0o644)
    file.write_bytes(b"sub")
    tests.append(reject("census output bytes", verify_tree, child, files))
    file.write_bytes(b"raw")
    (child / "extra").touch()
    tests.append(reject("census output extra", verify_tree, child, files))
    # Simulate the Cargo search path beneath an overridden temp parent. Fail
    # the test if even the first tool identity probe runs with the override.
    check_cargo_config(child)
    for location in (parent, child):
        config = location / ".cargo"
        config.mkdir()
        for name in ("config", "config.toml"):
            path = config / name
            path.write_text('[build]\nrustc-wrapper = "override"\n')
            with patch("baseline.census_identity", side_effect=AssertionError("unsafe launch")):
                tests.append(reject(f"census {location.name} {name}", launch, ["cargo", "--version"],
                                    child, os.environ.copy(), None, {}, "test"))
            path.unlink()
    check_cargo_config(child)
    return tests


def schedule_faults(rows, validate):
    tests = []
    for fault in ("missing", "extra", "duplicate", "deadline", "unowned", "skipped", "empty",
                  "arbitrary failure", "early credit"):
        candidate = copy.deepcopy(rows)
        if fault == "missing":
            candidate.pop(0)
        elif fault == "extra":
            candidate.append(dict(candidate[0], case="extra"))
        elif fault == "duplicate":
            candidate.append(candidate[0])
        elif fault == "deadline":
            candidate[0]["due"] = "i"
        elif fault == "unowned":
            candidate[0]["owner"] = ""
        elif fault == "skipped":
            candidate[0]["runner"] = "skip"
        elif fault == "empty":
            candidate.clear()
        elif fault == "arbitrary failure":
            candidate[0]["assertions"] = ["nonzero"]
        elif fault == "early credit":
            next(r for r in candidate if r["due"] == "h")["due"] = "a"
        tests.append(reject(fault, validate, candidate))
    for case in ("matrix.1036", "matrix.1395", "contract.351", "fault.1"):
        tests.append(reject("drop " + case, validate, [r for r in rows if r["case"] != case]))
    tests.append(reject("wrong exit", validate, [dict(r, due="e") if r["case"] == "contract.258"
                                                else r for r in rows]))
    return tests


def census_faults(rows, manifest):
    from inventory import check_observations, validate_targets, unclassified
    from paths import projected
    tests = []
    actual = manifest["runs"]["live"]["default"]
    tests.append(reject("lost observation", check_observations, "live", "default", actual[:-1]))
    changed = [r.copy() for r in actual]
    first = {}
    for row in changed:
        site, scenario, caller, length, sha, count = row
        other = first.setdefault((site, caller), row)
        if other[1] != scenario and other[4] != sha:
            row[1], other[1] = other[1], scenario
            break
    tests.append(reject("swapped scenarios", check_observations, "live", "default", sorted(changed)))
    sources = copy.deepcopy(manifest["static"])
    case = sources["crates/faro_cli/tests/m9_shipping.rs"]
    case["targets"].append("h.s0042")
    tests.append(reject("orphan target", validate_targets, sources, rows))
    info = case["occurrences"][0][-1]
    info.update(links=[], exclusion=None)
    require(unclassified(sources) == 1, "classification drift")
    tests.append("classification drift")
    root = Path("/private/tmp/m10-negative")
    for site, body in (
        ("lib.rs", '["what-if","catalog","--op","{}"]'),
        ("cli/src/mcp/mod.rs:handle_line", '{{"params":{{"arguments":{{"ops":["{}"]}}}}}}'),
        ("lsp/mod.rs", '{{"params":{{"textDocument":{{"text":"{}"}}}}}}'),
        ("syntax/src/syntax/mod.rs:parse_file", "namespace App // {}"),
    ):
        for suffix in ("123", "456"):
            raw = body.format(str(root) + "/temp/faro_model_" + suffix).encode()
            require(projected(raw, site, root) == raw, "model path was erased")
        tests.append("model path " + site)
    for gate in ("historical", "performance", "portable", "portable.audit", "baseline.benchmark"):
        tests.append(reject("empty " + gate, check_gate, gate, []))
    return tests


def faults(rows, validate, manifest, commands=None):
    tests = schedule_faults(rows, validate) + census_faults(rows, manifest)
    with tempfile.TemporaryDirectory(prefix="faro-controls-") as directory:
        root = Path(directory).resolve()
        tests += mirrors(root)
        tests += census_inputs(root)
        tests += child_faults(root, commands if commands is not None else [])
        file = root / "record"
        encoded = b"".join(len(x).to_bytes(8, "little") + x
                           for x in (b"run", b"one", b"case", b"record", b"reason", b"missing_evidence"))
        file.write_bytes(encoded)
        require(frame(file, "one") == {"reason": "missing_evidence"}, "positive")
        tests.append(reject("stale run", frame, file, "two"))
        file.write_bytes(encoded[:-1])
        tests.append(reject("partial", frame, file, "one"))
        file.write_bytes(encoded + encoded)
        tests.append(reject("duplicate record", frame, file, "one"))
    import check_m9 as legacy
    from inventory import DATA
    from materialize import read

    tests.append(reject("failed listing", listing, "1 failed", ["test"]))
    tests.append(reject("zero listing", listing, "", []))
    tests.append(reject("ignored run", legacy.check_run,
                        "test acme ... ignored\ntest result: ok. 0 passed; 0 failed; 1 ignored;",
                        ["acme"]))
    isolation = read(DATA / "expected/audit/isolation.json")
    for key in ("default", "unified"):
        candidate = dict(isolation)
        candidate[key] = candidate[key].replace("language 0.2", "language 0.3")
        tests.append(reject(key, compare, isolation, candidate))
    catalogs = DATA / "expected/catalogs/acme-platform.json"
    absent = read(catalogs)["absent"]
    for fault in ("witness", "reason", "classification"):
        actual = dict(absent)
        if fault == "witness":
            actual.pop(next(k for k in actual if k.startswith("kill/")))
        elif fault == "reason":
            actual["answer/0"] = 'Unknown("solver_crashed")'
        else:
            actual["answer/0"] = "Unsat { core: [] }"
        tests.append(reject(fault, compare, absent, actual))
    return tests


def execution_faults(out, result, mode, tests):
    """Use complete successful run objects, with exactly one changed fact."""
    from compare import oracle_pairs, validate_oracle_pairs
    from execute import executed_cases, paired_view, validate_views, view_frame
    require(set(tests) == {"default dispatch", "unified dispatch", "default feature",
                           "unified feature", "staged manifest", "visited count"}, "negative controls")
    name = "T3.version-disk.0.2.Full"
    public, private = [(out / "versions" / group / "views" / name).read_bytes()
                       for group in ("public", "private")]
    paired_view(public, private)
    changed = private.replace(b"character: 7", b"character: 8", 1)
    require(changed != private and len(changed) == len(private), "missing UTF-16 control")
    tests.append(reject("snapshot view drift", paired_view, public, changed))
    views = result["views"]
    key = "T3.version-disk.0.2"
    for label, frame in (("symmetric UTF-16 drift", view_frame(paired_view(changed, changed))),
                         ("merged snapshot cases", views["T3.version-disk.0.1"]["Full"])):
        require(frame != views[key]["Full"], "unchanged snapshot control")
        candidate = {**views, key: dict(views[key], Full=frame)}
        tests.append(reject(label, validate_views, candidate, mode))
    rust = result["oracles"]["rust"]
    labels = oracle_pairs(rust)
    validate_oracle_pairs(labels)
    shared, authored = (rust[test][0][0] for test in ("shared", "authored"))
    for label, key, change in (("shared language", shared, dict(languages=["0.2"])),
                               ("authored language", authored, dict(languages=["0.2"])),
                               ("syntax std", shared, dict(std="0.2")),
                               ("syntax runner", authored, dict(runner="shared"))):
        candidate = {**labels, key: {**labels[key], **change}}
        tests.append(reject(label, validate_oracle_pairs, candidate))
    for field in ("sql", "query/0", "bindings"):
        changed = copy.deepcopy(result)
        rows = changed["records"]["faro-self"]
        if field == "bindings":
            del rows[field]
        elif field == "query/0":
            rows[field] = "changed_owner\t" + rows[field].split("\t", 1)[1]
        else:
            rows[field] += " changed"
        tests.append(reject(field, executed_cases, changed, mode))
    for field in ("warnings", "bindings"):
        changed = copy.deepcopy(result)
        data = changed["cli"]["faro-self"]
        if field == "warnings":
            data[field] += 1
        else:
            del data[field]
        tests.append(reject("CLI " + field, executed_cases, changed, mode))
    for group in result:
        changed = result.copy()
        changed.pop(group)
        tests.append(reject("group " + group, executed_cases, changed, mode))
    (out / "rejected.json").write_text(json.dumps(tests))


def child_faults(root, commands):
    import shutil
    import subprocess
    import sys
    from baseline import run as census_run
    from compare import command
    from portable import check_tools
    from m9_without_solver import without_z3
    plausible = "example: test\n"
    listing(plausible, ["example"])
    proc = [sys.executable, "-c", f"print({plausible!r}, end=''); raise SystemExit(4)"]
    with (root / "failed-list").open("xb") as stream:
        tests = [reject("failed child", lambda: command(proc, commands, stdout=stream))]
    require([c["exit"] for c in commands] == [4], "wrong negative exit")
    listing((root / "failed-list").read_text(), ["example"])
    path = os.environ["PATH"]
    # A live benchmark cannot fall back to absent. The existing output
    # directory also prevents an undetected fault from starting a real build.
    hidden = root / "hidden"
    hidden.mkdir()
    try:
        os.environ["PATH"] = without_z3(hidden)
        require(not shutil.which("z3"), "negative solver visibility")
        tests.append(reject("census missing z3", census_run, root, "benchmark"))
    finally:
        os.environ["PATH"] = path
    for key in ("RUSTC", "RUSTC_WRAPPER"):
        try:
            os.environ[key] = str(root / "override")
            tests.append(reject("census " + key, census_run, root, "benchmark"))
        finally:
            del os.environ[key]
    # A wrapper forwarding *all* arguments reports identical version and solver
    # responses, yet it must fail the executable identity check before launch.
    for name in ("z3", "python3", "cargo"):
        real = shutil.which(name)
        if not real:
            require(name == "z3", "missing tool")
            continue
        fake = root / name
        fake.write_text(f'#!/bin/sh\nexec "{real}" "$@"\n')
        fake.chmod(0o700)
        require(subprocess.check_output([fake, "--version"]) ==
                subprocess.check_output([real, "--version"]), "negative wrapper")
        try:
            os.environ["PATH"] = str(root) + os.pathsep + path
            tests.append(reject("substitute " + name, check_tools, shutil.which("z3") is None))
            if name == "z3":
                require(subprocess.check_output([fake, "-in"], input=b"(check-sat)\n") == b"sat\n",
                        "negative backend")
                tests.append(reject("census substitute z3", census_run, root, "benchmark"))
        finally:
            os.environ["PATH"] = path
            fake.unlink()
    return tests

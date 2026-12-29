"""Offline byte comparison across isolated Linux and macOS workers."""
import argparse
import hashlib
from contextlib import contextmanager
import json
import os
from pathlib import Path
import platform
import re
import shutil
import secrets
import stat
import subprocess
import sys
import tempfile
from materialize import ROOT, digest, read, require, regular_bytes
from inventory import DATA, active_projection
from materialize import (BASE, FARO_PIN, WORKER_EXPORT, authenticated, exported, git,
                         ACTIVE_BASE, revision_map, unique, worker_folder)

TOOL_PIN = "a6c353420248238f80db23abcdce4a9a27e61b73ec6d74a342d9bb250a53106f"


SOURCE_PIN = "d501905138009adbc27d903fcb7f2130460b5c2745d4975052579328b9580a39"
LINUX_OUT = Path("/out/run")
SHIMS = {
    "Darwin-arm64": "ec1b9233e7f72990ecd8e62063fa7f6c3dfc2bec8e97f88bff165f9100ac696a",
    "Linux-x86_64": "4acc9acc76d5079515b46346a485974457b5a79893cfb01112423c89aeb5aa10",
}
DOTNET = "747662f4b2421b718c8da43775e2ba6e9716f4c3939d201421fe6af591e832ed"
DOCKER = "11e2a0b80dbfe736f2203397712361efba03be355fe95c8e82b8afc47ff53c8d"


def checked_executable(name, sha):
    path = shutil.which(name)
    require(path and digest(regular_bytes(Path(path).resolve())) == sha, "untrusted " + name)
    return Path(path).resolve()


def tool_paths(absent=False):
    path = DATA / "toolchains.json"
    require(digest(regular_bytes(path)) == TOOL_PIN, "unreviewed environment")
    config = read(path)
    require(digest(regular_bytes(DATA / "linux/Dockerfile")) == config["dockerfile"], "image spec")
    identity = platform.system() + "-" + platform.machine()
    rustup = checked_executable("rustup", SHIMS[identity])
    paths = {"rustup": rustup}
    for name, tool in config[identity].items():
        if name == "z3" and absent:
            require(shutil.which(name) is None, "solver on PATH")
            continue
        if name in ("cargo", "rustc"):
            command = [rustup, "which", "--toolchain", "1.95.0", name]
            executable = Path(subprocess.check_output(command, text=True).strip()).resolve()
            require(digest(regular_bytes(executable)) == tool["sha256"], name)
            selected = shutil.which(name)
            require(selected and (Path(selected).samefile(rustup) or Path(selected).samefile(executable)),
                    "untrusted shim")
        else:
            executable = checked_executable(name, tool["sha256"])
        if name == "python3":
            require(executable.samefile(sys.executable), "untrusted interpreter")
        paths[name] = executable
    return config, paths


def check_overrides():
    for key in os.environ:
        require(not key.startswith(("RUSTC", "RUSTFLAGS", "RUSTDOC", "CARGO_BUILD_",
                                    "CARGO_ENCODED_RUSTFLAGS", "CARGO_PROFILE_", "CARGO_ALIAS_",
                                    "DYLD_", "LD_PRELOAD", "LD_LIBRARY_PATH")) and
                (not key.startswith("CARGO_TARGET_") or key == "CARGO_TARGET_DIR"),
                "unreviewed tool override: " + key)


def check_cargo_config(cwd):
    directory = cwd.resolve(strict=True)
    for root in (directory, *directory.parents):
        for name in ("config", "config.toml"):
            path = root / ".cargo" / name
            try:
                path.lstat()
            except FileNotFoundError:
                continue
            raise ValueError(f"unexpected Cargo config: {path}")


def check_tools(absent=False):
    check_overrides()
    config, paths = tool_paths(absent)
    identity = platform.system() + "-" + platform.machine()
    for name in paths.keys() - {"rustup"}:
        version = subprocess.check_output([name, "--version"], text=True).strip()
        require(config[identity][name]["version"] == version, name)
    if not absent:
        require(subprocess.check_output(["z3", "-in"], input=b"(check-sat)\n") == b"sat\n", "z3")
    return config


@contextmanager
def environment(*, history=False, absent=False, census=False, worker_export=None):
    """Select the actual pinned binaries, independent of shell and Cargo overrides."""
    previous = os.environ.copy()
    with tempfile.TemporaryDirectory(prefix="m10-tools-") as directory:
        folder = Path(directory).resolve()
        try:
            os.environ.clear()
            for key in ("HOME", "PATH", "TMPDIR", "RUSTUP_HOME", "CARGO_TARGET_DIR", "LANG"):
                if key in previous:
                    os.environ[key] = previous[key]
            if worker_export is not None:
                os.environ[WORKER_EXPORT] = str(worker_export)
            os.environ.update(CARGO_HOME=str(folder / "cargo-home"), CARGO_NET_OFFLINE="true",
                              RUSTUP_TOOLCHAIN="1.95.0", PYTHONDONTWRITEBYTECODE="1")
            check_cargo_config(ROOT)
            config, paths = tool_paths()
            if census:
                # The native workspace census includes compile-fail doctests.
                paths["rustdoc"] = paths["rustc"].with_name("rustdoc")
            if history:
                paths["dotnet"] = checked_executable("dotnet", DOTNET)
            for name, path in paths.items():
                (folder / name).symlink_to(path)
            os.environ["PATH"] = f"{folder}:/usr/bin:/bin:/usr/sbin:/sbin"
            if absent:
                sys.path.insert(0, str(ROOT / "tools/ci"))
                from m9_without_solver import without_z3
                os.environ["PATH"] = without_z3(folder)
                require(shutil.which("z3") is None, "solver on PATH")
            require(check_tools(absent) == config, "execution environment")
            yield config
            require(check_tools(absent) == config, "tool drift")
            if history:
                checked_executable("dotnet", DOTNET)
        finally:
            os.environ.clear()
            os.environ.update(previous)


def source_list():
    files = git(
        ROOT, "ls-files", "-co", "--exclude-standard", "-z", "--",
        "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo", "crates", "examples",
        "docs/lang", "tools/ci", "tools/faro_ref", "tools/m10", "tools/v01_eval",
        "learn/snippets").decode().split("\0")
    return sorted(filter(None, files))


def source_pin(hashes):
    # The sole self-reference is the fixed-width pin literal in this module.
    name = "tools/ci/m10/portable.py"
    raw = regular_bytes(ROOT / name)
    marker = f'SOURCE_PIN = "{SOURCE_PIN}"'.encode()
    require(raw.count(marker) == 1 and hashes.get(name) == digest(raw), "pin owner")
    normalized = {**hashes, name: digest(raw.replace(marker, b'SOURCE_PIN = "' + b'0' * 64 + b'"'))}
    return digest(json.dumps(normalized, sort_keys=True).encode())


def checked_inventory(hashes):
    require(len(hashes) == 840 and source_pin(hashes) == SOURCE_PIN, "source pin")


def worker_files(tree):
    files = {}
    for folder, dirs, names in os.walk(tree, onerror=walk_error):
        for name in dirs:
            require(stat.S_ISDIR((Path(folder) / name).lstat().st_mode), "linked worker path")
        for name in names:
            path = Path(folder) / name
            info = path.lstat()
            require(stat.S_ISREG(info.st_mode) and not info.st_mode & 0o222 and info.st_nlink == 1,
                    "mutable or linked worker file")
            if path != tree / "inventory.json":
                files[str(path.relative_to(tree))] = digest(regular_bytes(path))
    require(read(tree / "inventory.json") == files, "worker source inventory")
    return files


def walk_error(error):
    raise error


def sources(worker=False):
    if worker:
        hashes = worker_files(ROOT)
        checked_inventory(hashes)
        return hashes
    paths = source_list()
    parents = {parent for p in paths for parent in (ROOT / p).parents}
    require(all(stat.S_ISDIR(p.lstat().st_mode) for p in parents), "source parent")
    hashes = {}
    for rel in paths:
        path = ROOT / rel
        require(stat.S_ISREG(path.lstat().st_mode), "source type")
        hashes[rel] = digest(path.read_bytes())
    require(len(paths) == len(hashes), "duplicate source")
    checked_inventory(hashes)
    return hashes


def create_export(folder):
    mirror = authenticated()
    folder.mkdir(mode=0o700)
    for row in mirror.rows:
        path = folder / row["id"]
        with path.open("xb") as stream:
            stream.write(mirror.cases[row["case"]][row["path"]])
        path.chmod(0o444)
    identity = folder / "identity"
    identity.write_bytes(f"{BASE} {FARO_PIN}\n".encode())
    identity.chmod(0o444)
    folder.chmod(0o555)
    require(exported(folder, mirror.rows) == mirror, "export drift")
    return mirror


def canonical(value):
    return json.dumps(value, sort_keys=True, allow_nan=False).encode()


def guard_inputs(worker=False):
    hashes = sources(worker)
    mirror = authenticated()
    roles = revision_map(ROOT, mirror, worker)
    projection = active_projection(read(DATA / "fixtures.json"), mirror)
    return hashes, mirror, dict(history=BASE, active_base=ACTIVE_BASE, source=SOURCE_PIN,
                                roles=roles, projection=digest(canonical(projection)))


def coordinator_check(tree, export, trusted):
    manifest, mirror, _ = trusted
    require(worker_files(tree) == manifest, "worker copy drift")
    require(exported(export, mirror.rows) == mirror, "worker export drift")
    require(guard_inputs() == trusted, "coordinator drift")


def output_hashes(folder, audit, run, local):
    """Include every output except this receipt. Never follow the deliberate denial link."""
    outputs = {}
    denial = audit / "disclosure-negatives/linked" / ("m10-f-" + run)
    for root, dirs, files in os.walk(folder, onerror=walk_error):
        for name in dirs + files:
            path = Path(root) / name
            rel = str(path.relative_to(folder))
            info = path.lstat()
            if stat.S_ISDIR(info.st_mode):
                continue
            if local and path == denial:
                require(stat.S_ISLNK(info.st_mode) and os.readlink(path) == str(path.parent / "real"),
                        "unexpected denial link")
                outputs[rel] = digest(os.fsencode(os.readlink(path)))
                continue
            require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "invalid receipt output")
            if path != folder / "receipt.json":
                with path.open("rb") as stream:
                    outputs[rel] = hashlib.file_digest(stream, "sha256").hexdigest()
    return outputs


def listing_suites():
    import actors
    import effects
    import k2
    import operations
    from cases import version_rows
    from disclosure import TEST
    from execute import CATALOG_TESTS, CLI_TESTS
    from static_audit import AUDIENCE, TESTS
    owners = sorted({owner for _, owner, _ in version_rows()})
    suites = {
        "default/m9_shipping.list": CLI_TESTS,
        "unified/m9_shipping.list": CLI_TESTS,
        "m9_oracle.list": ["shared", "authored"],
        "versions/private/list": ["candidate::snapshot_evidence::" + name for name in owners],
        "versions/public/m9_snapshot.list": owners,
        "m10_catalogs.list": CATALOG_TESTS,
        "m10_audit.list": ["audience::" + name for name in AUDIENCE],
        "m10_operations.list": ["static_operations"],
        "static.list": TESTS,
        "disclosure.list": [TEST],
        "k2.list": k2.TESTS,
    }
    for name, module in (("operations", operations), ("actors", actors), ("effects", effects)):
        suites[name + ".list"] = [module.PREFIX + group for group in sorted(module.GROUPS)]
    require(len(suites) == 14, "paired listing inventory")
    return suites


def checked_listings(logs):
    from compare import listing
    from execute import legacy
    result = {}
    for name, tests in listing_suites().items():
        execution = name.removesuffix("list") + "execute"
        require(name in logs and execution in logs, "missing paired log " + name)
        listing(logs[name].decode(), tests)
        legacy.check_run(logs[execution].decode(), tests)
        result[name] = dict(tests=sorted(tests), listing_sha256=digest(logs[name]),
                            execution=execution, execution_sha256=digest(logs[execution]))
    require(len(logs) == 2 * len(result), "unexpected paired logs")
    return result


def check_log_paths(prefix, outputs, logs):
    # The operations index validates this binary frame separately.
    paired = {path.removeprefix(prefix) for path in outputs
              if path.startswith(prefix) and path != prefix + "operations/properties.list"
              and path.endswith((".list", ".execute", "/list", "/execute"))}
    require(paired == logs.keys(), "unexpected paired log paths")


def audit_listings(audit, outputs):
    from mutations import reject
    logs = {}
    prefix = audit.name + "/"
    for name in listing_suites():
        for path in (name, name.removesuffix("list") + "execute"):
            raw = regular_bytes(audit / path)
            require(outputs.get(prefix + path) == digest(raw), "changed log " + path)
            logs[path] = raw
    check_log_paths(prefix, outputs, logs)
    reject("K2 extra suite log", check_log_paths, prefix,
           {**outputs, prefix + "default/unregistered.list": digest(b"")}, logs)
    for suffix in ("/list", "/execute", ".list", ".execute"):
        extra = "versions/extra" + suffix
        reject("K2 extra nested suite log " + extra, check_log_paths, prefix,
               {**outputs, prefix + extra: digest(b"")}, logs)
    result = checked_listings(logs)
    missing = logs.copy()
    del missing["m10_audit.list"]
    reject("K2 missing static listing", checked_listings, missing)
    for phase in ("list", "execute"):
        left, right = "m10_audit." + phase, "m10_operations." + phase
        swapped = {**logs, left: logs[right], right: logs[left]}
        reject("K2 crossed static " + phase, checked_listings, swapped)
    return result


def checked_run(path, mode, tools, gate):
    from compare import check_gate
    row = read(path)
    require(row["tools"] == tools and row["mode"] == mode and row["source"] == SOURCE_PIN,
            "crossed run provenance")
    check_gate(gate, row["rows"])
    for key, record in row["rows"].items():
        require(record["run"] == row["run"] and record["actual"]["case"] == key and
                record["actual"]["implementation"]["source"] == SOURCE_PIN, "crossed run row")
    return row["run"]


def checked_indexes(audit, run, mode):
    import actors
    import effects
    import operations
    from compare import frame
    from inventory import CATALOGS
    from static_audit import integrations, registry
    for name, cases in (("records", [*CATALOGS, "discovery"]), ("static", registry()),
                        ("public", integrations())):
        require({p.name for p in (audit / name).iterdir()} == set(cases), "crossed " + name)
        for key in cases:
            frame(audit / name / key, run)
    for name, module in (("operations", operations), ("actors", actors), ("effects", effects)):
        primary, _, _ = module.registry(mode)
        joins = read(audit / (name + "-index.json"))
        require(joins.keys() == primary.keys() == {p.name for p in (audit / name).iterdir()},
                "crossed index " + name)
        for key, spec in primary.items():
            path = name + "/" + key
            row = frame(audit / path, run)
            if module is operations:
                module.checked(row, run, key)
            else:
                module.checked(row, run, spec, mode)
            require(joins[key] == dict(test=row["test"], join=row["join"], file=path),
                    "crossed frame " + key)
    # The physical worker also checks native selectors and native Z3 version in verify_index.
    # Do not reinterpret a Linux worker's absolute output paths in the coordinator.
    from disclosure import TEST, checked
    index = read(audit / "disclosure-index.json")
    require(index["run"] == run and index["mode"] == mode and index["test"] == TEST and
            len(index["frames"]) == 35, "crossed disclosure index")
    for key, entry in index["frames"].items():
        path = "m10-f-" + run + "/" + key
        require(entry["file"] == path and "/" not in key, "disclosure path")
        raw = regular_bytes(audit / path)
        row = checked(raw, key, run, mode)
        require(entry["frame_sha256"] == digest(raw) and row["join"] == entry["join"],
                "crossed disclosure frame")


def worker_view(folder, ticket):
    """The audit folder as its own run saw it. A container has a fixed root."""
    if ticket["slot"] == "local":
        return folder / "due"
    root = LINUX_OUT / ticket["slot"] if ticket["worker"].startswith("Linux") else folder
    return root / "audit"


def run_receipt(folder, ticket, inputs, config, scope="ordinary"):
    import k2
    from cases import disclosure_oracle
    local = ticket["slot"] == "local"
    if local:
        import studio_guard
        studio_guard.candidate()
    mode = ticket["mode"]
    tools = config[ticket["worker"]].copy()
    if mode == "absent":
        tools.pop("z3")
    audit = folder / ("due" if local else "audit")
    run = ticket["audit"]
    distinct_runs([run, ticket["nonce"]])
    require(checked_run(audit / "run.json", mode, tools, "portable.audit") == run,
            "wrong coordinator audit")
    outer = checked_run(folder / "run.json", mode, tools, "mutations" if local else "portable")
    require(outer == (run if local else ticket["nonce"]), "wrong coordinator run")
    checked_indexes(audit, run, mode)
    seen = worker_view(folder, ticket) / f"m10-k2-{run}"
    grants = {k: v["grant"] for k, v in disclosure_oracle()["requests"].items()}
    require(len(grants) == 544 and mode in ("live", "absent"), "grant inventory")
    outputs = output_hashes(folder, audit, run, local)
    if local:
        studio_guard.validate(folder, ticket, inputs, outputs)
    # This registered binary frame must coexist with all 14 paired listings.
    require(audit.name + "/operations/properties.list" in outputs, "missing properties frame")
    listings = audit_listings(audit, outputs)
    require(outputs.get(str((audit / "portable.json").relative_to(folder)))
            and (local or "manifest" in outputs), "missing portable output")
    return dict(ticket=ticket, inputs=inputs, tools=tools, solver=tools.get("z3", "absent"),
                run=run, grants=digest(canonical(grants)), listings=listings, outputs=outputs,
                k2=k2.verify_receipt(audit, ticket, tools["cargo"]["sha256"], outputs, scope, str(seen)))


def admit(receipts, expected):
    require(len(receipts) == len(expected) > 0 and canonical(receipts) == canonical(expected),
            "missing or crossed receipt")
    require(all(r["run"] == r["ticket"]["audit"] for r in receipts), "unassigned audit")
    distinct_runs([r["run"] for r in receipts] + [r["ticket"]["nonce"] for r in receipts])


def seal(folder, ticket, inputs, config, scope="ordinary"):
    receipt = run_receipt(folder, ticket, inputs, config, scope)
    # Keep every real output and the valid outer nonce. Change only the assigned audit.
    crossed = dict(ticket, audit=secrets.token_hex(16))
    distinct_runs([ticket["audit"], ticket["nonce"], crossed["audit"]])
    try:
        run_receipt(folder, crossed, inputs, config, scope)
    except ValueError as error:
        require(str(error) == "wrong coordinator audit", "wrong stale audit rejection")
    else:
        raise ValueError("accepted stale audit")
    path = folder / "receipt.json"
    with path.open("xb") as stream:
        stream.write(canonical(receipt))
    admit([read(path)], [receipt])
    return receipt


def issue_ticket(worker, slot, mode):
    ticket = dict(worker=worker, slot=slot, mode=mode, nonce=secrets.token_hex(16),
                  audit=secrets.token_hex(16))
    distinct_runs([ticket["nonce"], ticket["audit"]])
    return ticket


def check_assignment(assignment, inputs, identity, slots=(("0", "live"), ("1", "live"))):
    """Check the tickets of one worker or of one local run. Return them with their K2 scope."""
    require(assignment.keys() == {"inputs", "tickets", "k2"}, "assignment fields")
    require(assignment["k2"] in ("ordinary", "assigned"), "assignment scope")
    require(assignment["inputs"] == inputs, "wrong coordinator revision map")
    tickets = assignment["tickets"]
    require(len(tickets) == len(slots) and all(t == dict(worker=identity, slot=slot, mode=mode,
            nonce=t.get("nonce"), audit=t.get("audit")) for (slot, mode), t in zip(slots, tickets)),
            "worker assignment")
    distinct_runs([t[key] for t in tickets for key in ("nonce", "audit")])
    return tickets, assignment["k2"]


def receipt_faults(roles):
    import k2
    from mutations import reject
    ticket = dict(slot="0", worker="Darwin-arm64", mode="live", nonce="1"*32, audit="2"*32)
    first = dict(ticket=ticket, run="2"*32, inputs=roles, grants="a", listings=["test"],
                 outputs={"manifest": "b"}, solver="z3", tools={"cargo": "c"}, k2={"scope": "assigned"})
    other = dict(first, ticket=dict(ticket, slot="1", nonce="3"*32, audit="4"*32), run="4"*32)
    expected = [first, other]
    admit(expected, expected)
    faults = [reject("K2 missing receipt", admit, [first], expected),
              reject("K2 crossed receipt", admit, expected[::-1], expected)]
    repeated = [first, dict(other, ticket=dict(other["ticket"], audit=first["run"]), run=first["run"])]
    faults.append(reject("K2 repeated receipt", admit, repeated, repeated))
    stale = [dict(first, ticket=dict(ticket, audit="5"*32)), other]
    faults.append(reject("K2 unassigned audit", admit, stale, stale))
    for key in ("worker", "mode", "nonce", "slot", "audit"):
        changed = dict(first, ticket={**ticket, key: "stale"})
        faults.append(reject("K2 receipt " + key, admit, [changed, other], expected))
    for key in ("inputs", "grants", "listings", "outputs", "tools", "solver", "run", "k2"):
        faults.append(reject("K2 receipt " + key, admit, [{**first, key: None}, other], expected))
    ordinary = [dict(first, k2={"scope": "assertions-only"}), other]
    crossed = "missing or crossed receipt"
    faults.append(k2.rejected("ordinary receipt as assigned", crossed, admit, ordinary, expected))
    faults.append(k2.rejected("assigned receipt as ordinary", crossed, admit, expected, ordinary))
    local = dict(first, ticket=dict(ticket, slot="local", nonce="6"*32))
    faults.append(k2.rejected("local ID used by a worker", "reused worker audit run", admit,
                              [local, first], [local, first]))
    work = dict(inputs=roles, tickets=[r["ticket"] for r in expected], k2="assigned")
    check_assignment(work, roles, ticket["worker"])
    faults.append(reject("K2 worker map", check_assignment, work, {}, ticket["worker"]))
    faults.append(reject("K2 worker identity", check_assignment, work, roles, "Linux-x86_64"))
    slots = "worker assignment"
    for label, reason, changed in (
            ("missing scope", "assignment fields", {k: v for k, v in work.items() if k != "k2"}),
            ("unknown scope", "assignment scope", {**work, "k2": "assertions-only"}),
            ("crossed tickets", slots, {**work, "tickets": work["tickets"][::-1]}),
            ("local ticket", slots, {**work, "tickets": [dict(ticket, slot="local"), other["ticket"]]}),
            ("used ID", "reused worker audit run", {**work, "tickets": [ticket, dict(ticket, slot="1")]})):
        faults.append(k2.rejected("assignment " + label, reason, check_assignment, changed, roles,
                                  ticket["worker"]))
    with tempfile.TemporaryDirectory(prefix="k2-binding-") as name:
        folder = Path(name).resolve()
        reviews = []

        def review(role, name, text):
            (folder / name).write_text(text)
            return dict(role=role, path=str(folder / name), sha256=digest(text.encode()))

        passed = f"Verdict: GO\n{SOURCE_PIN}\n{k2.PIN}\n"
        for label in ("engineering", "plan"):
            reviews.append(review(label, label, passed + label))
        good = dict(source=SOURCE_PIN, archive=k2.PIN, reviews=reviews)

        def bound(record):
            (folder / "record").write_bytes(canonical(record))
            return binding_record(folder / "record")

        require(bound(good) == digest(canonical(good)), "K2 binding record")
        inside = ROOT / "Makefile"
        inside = dict(role="plan", path=str(inside), sha256=digest(regular_bytes(inside)))
        for label, reason, change in (
                ("source", "record", {"source": "0" * 64}), ("archive", "record", {"archive": "0" * 64}),
                ("one review", "reviews", {"reviews": reviews[:1]}),
                ("same review", "reviews", {"reviews": reviews[:1] * 2}),
                ("changed review", "reviews", {"reviews": [reviews[0], dict(reviews[1], sha256="0" * 64)]}),
                ("review inside the repository", "location", {"reviews": [reviews[0], inside]})):
            faults.append(k2.rejected("binding " + label, "K2 binding " + reason, bound, {**good, **change}))
        for label, old, new in (("refused review", "GO", "NO-GO"), ("review of another version", SOURCE_PIN, "0" * 64),
                                ("review of another archive", k2.PIN, "0" * 64)):
            wrong = review("plan", "wrong", passed.replace(old, new))
            faults.append(k2.rejected("binding " + label, "K2 binding verdicts", bound,
                                      {**good, "reviews": [reviews[0], wrong]}))
        faults.append(k2.rejected("binding inside the repository", "K2 binding location", binding_record,
                                  ROOT / "Makefile"))
        faults.append(reject("K2 binding missing", binding_record, folder / "absent"))
    return faults


def binding_record(path):
    """The P3135 record outside the repository: this version, its archive and both of its reviews."""
    import k2

    def outside(place):
        require(not Path(place).resolve(strict=True).is_relative_to(ROOT.parent), "K2 binding location")

    outside(path)
    record = read(path)
    reviews = record.get("reviews", [])
    require(record.keys() == {"source", "archive", "reviews"} and record["source"] == SOURCE_PIN
            and record["archive"] == k2.PIN, "K2 binding record")
    require([row["role"] for row in reviews] == ["engineering", "plan"]
            and len({row["sha256"] for row in reviews}) == 2, "K2 binding reviews")
    for row in reviews:
        outside(row["path"])
    texts = [regular_bytes(Path(row["path"])) for row in reviews]
    require([digest(text) for text in texts] == [row["sha256"] for row in reviews], "K2 binding reviews")
    require(all(text.startswith(b"Verdict: GO\n") and SOURCE_PIN.encode() in text and k2.PIN.encode() in text
                for text in texts), "K2 binding verdicts")
    return digest(canonical(record))


def worker(out, export, assignment):
    from execute import execute, executed_cases
    from compare import check_gate, command, save_rows
    trusted = guard_inputs(worker=True)
    actual, original, inputs = trusted
    require(worker_folder(ROOT, os.environ.get(WORKER_EXPORT)) == export, "worker selection")
    out.mkdir(mode=0o700)
    config = check_tools()
    identity = platform.system() + "-" + platform.machine()
    tickets, scope = check_assignment(assignment, inputs, identity)
    (out / "identity.json").write_text(json.dumps({identity: config[identity]}))
    (out / "inventory.json").write_text(json.dumps(actual, sort_keys=True))
    receipts = []
    for n, ticket in enumerate(tickets):
        require(guard_inputs(worker=True) == trusted and check_tools() == config, "worker preflight")
        folder = out / str(n)
        folder.mkdir()
        with tempfile.TemporaryDirectory(prefix="faro-build-") as temp:
            os.environ["CARGO_TARGET_DIR"] = temp + "/target"
            commands = []
            command(["cargo", "build", "--locked", "--offline", "--bin", "faro"], commands)
            manifest = folder / "manifest"
            command([sys.executable, "-B", "tools/ci/verify_gates.py", "--faro-bin",
                            temp + "/target/debug/faro", "--emit-determinism-manifest", manifest], commands)
            expected = read(DATA / "expected/audit/determinism.json")
            require(manifest.read_text().splitlines() == expected and len(expected) == 17,
                    "legacy manifest")
            result = execute(folder / "audit", "live", audit_id=ticket["audit"], worker_export=export,
                             scope=scope)
            executed_cases(result)
            checked = {f"portable.{i}": (commands, {"digest": line})
                       for i, line in enumerate(manifest.read_text().splitlines())}
            check_gate("portable", checked)
            save_rows(folder, ticket["nonce"], "live", checked)
            data = (folder / "audit/portable.json").read_bytes()
            require(all(os.fsencode(p) not in data for p in (ROOT, temp, export)), "path leak")
            require(check_tools() == config, "tool drift")
        require(guard_inputs(worker=True) == trusted, "worker postflight")
        receipts.append(seal(folder, ticket, inputs, config, scope))
    admit([read(out / str(n) / "receipt.json") for n in range(2)], receipts)
    require(authenticated() == original, "worker export drift")
    require(sources(worker=True) == actual, "worker drift")
    from disclosure import verify_index
    observations = []
    runs = []
    for n in range(2):
        audit = out / str(n) / "audit"
        run = read(audit / "run.json")["run"]
        runs.append(run)
        observations.append(verify_index(audit, run, "live", read(audit / "portable.json")["disclosure"]))
    distinct_runs(runs)
    require(observations[0] == observations[1], "repeated physical disclosure drift")
    parity(out / "0", out / "1")


def distinct_runs(runs):
    require(all(isinstance(run, str) and re.fullmatch("[0-9a-f]{32}", run) for run in runs),
            "invalid worker audit run")
    require(len(set(runs)) == len(runs), "reused worker audit run")


def parity(left, right):
    for name in ("manifest", "audit/portable.json"):
        a, b = (left / name).read_bytes(), (right / name).read_bytes()
        require(a and a == b and digest(a) == digest(b), f"{name}: {left} vs {right}")
        print(name, digest(a))


def worker_tickets():
    return {arch: [issue_ticket(arch, str(n), "live") for n in range(2)]
            for arch in ("Darwin-arm64", "Linux-x86_64")}


def compare_workers(out, tickets=None, scope="ordinary"):
    config = check_tools()
    docker = checked_executable("docker", DOCKER)
    require(config["linux"].startswith("sha256:") and len(config["linux"]) == 71, "runner")
    out.mkdir(mode=0o700)
    linux = out / "linux"
    linux.mkdir()
    with tempfile.TemporaryDirectory(prefix="m10-workers-") as private:
        parent = Path(private).resolve()
        require(not parent.is_relative_to(ROOT.parent) and ".m9" not in parent.parts, "worker location")
        tree, export = parent / "src", parent / "inputs"
        trusted = guard_inputs()
        manifest, original, inputs = trusted
        require(create_export(export) == original, "historical export")
        arches = ["Darwin-arm64", "Linux-x86_64"]
        tickets = tickets or worker_tickets()
        distinct_runs([t[key] for group in tickets.values() for t in group for key in ("nonce", "audit")])

        def assignment(arch):
            return ["--assignment", canonical(
                dict(inputs=inputs, tickets=tickets[arch], k2=scope)).decode()]

        for rel in manifest:
            source = ROOT / rel
            dest = tree / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, dest)
            dest.chmod(0o444)
            require(digest(dest.read_bytes()) == manifest[rel], "copy drift")
        (tree / "inventory.json").write_text(json.dumps(manifest, sort_keys=True))
        (tree / "inventory.json").chmod(0o444)
        command = [sys.executable, "-B", "tools/ci/m10/portable.py", "--due", "--repeat", "2"]
        env = dict(os.environ, M10_WORKER_EXPORT=str(export), M10_OUT=str(out / "native"), CARGO_NET_OFFLINE="true")
        coordinator_check(tree, export, trusted)
        subprocess.run(command + assignment(arches[0]), cwd=tree, env=env, check=True)
        coordinator_check(tree, export, trusted)
        subprocess.run([docker, "run", "--rm", "--pull", "never", "--network", "none",
                        "--platform", "linux/amd64", "-v", f"{tree}:/work/src:ro", "-v", f"{linux}:/out",
                        "-v", f"{export}:/work/inputs:ro", "-e", "M10_WORKER_EXPORT=/work/inputs",
                        "-w", "/work/src", "-e", f"M10_OUT={LINUX_OUT}", "-e", "CARGO_NET_OFFLINE=true",
                        "-e", "RUSTUP_TOOLCHAIN=1.95.0", config["linux"], "python3", *command[1:],
                        *assignment(arches[1])], check=True)
        coordinator_check(tree, export, trusted)
    require(sources() == manifest, "source drift")
    left, right = out / "native", linux / "run"
    require(read(left / "inventory.json") == read(right / "inventory.json") == manifest,
            "different workers")
    for folder, arch in [(left, "Darwin-arm64"), (right, "Linux-x86_64")]:
        require(read(folder / "identity.json") == {arch: config[arch]}, "worker identity")
    receipts, expected = [], []
    for directory, arch in zip((left, right), arches, strict=True):
        require({p.name for p in directory.iterdir()} == {"identity.json", "inventory.json", "0", "1"},
                "unexpected worker outputs")
        for ticket in tickets[arch]:
            folder = directory / ticket["slot"]
            receipts.append(read(folder / "receipt.json"))
            expected.append(run_receipt(folder, ticket, inputs, config, scope))
    admit(receipts, expected)
    runs = [read(folder / repeat / "audit/run.json")["run"]
            for folder in (left, right) for repeat in ("0", "1")]
    distinct_runs(runs)
    # Keep the four independent audit locations and change only the last ID.
    try:
        distinct_runs([*runs[:-1], runs[0]])
    except ValueError as error:
        require(str(error) == "reused worker audit run", "wrong duplicate rejection")
    else:
        raise ValueError("accepted reused worker audit run")
    parity(left / "0", right / "0")
    print("M10 native and Linux manifests match", out)


def run_six(binding, out):
    """Run and join the six assigned runs of P2889. If anything stops, start again with new tickets."""
    import k2
    record = binding_record(binding)
    config = check_tools()
    trusted = guard_inputs()
    here = platform.system() + "-" + platform.machine()
    require(here == k2.JOIN[0][0], "K2 coordinator")
    local = [issue_ticket(here, "local", mode) for mode in ("live", "absent")]
    tickets = worker_tickets()
    ordered = [*local, *(t for group in tickets.values() for t in group)]
    distinct_runs([t[key] for t in ordered for key in ("nonce", "audit")])
    out.mkdir(mode=0o700)
    folders = [out / ticket["mode"] for ticket in local]
    for ticket, folder in zip(local, folders):
        choice = "--require-z3" if ticket["mode"] == "live" else "--without-solver"
        assigned = canonical(dict(inputs=trusted[2], tickets=[ticket], k2="assigned")).decode()
        subprocess.run([sys.executable, "-B", "tools/ci/check_m10.py", "--due", choice, "--assignment",
                        assigned, "--output", str(folder)], cwd=ROOT, check=True)
        require(guard_inputs() == trusted, "coordinator drift")
    compare_workers(out / "workers", tickets, "assigned")
    folders += [out / "workers" / root / slot for root in ("native", "linux/run") for slot in ("0", "1")]
    receipts = [read(folder / "receipt.json") for folder in folders]
    admit(receipts, [run_receipt(folder, ticket, trusted[2], config, "assigned")
                     for folder, ticket in zip(folders, ordered)])
    joined = k2.join([(ticket, folder / ("due" if ticket["slot"] == "local" else "audit"))
                      for ticket, folder in zip(ordered, folders)])
    require(guard_inputs() == trusted and binding_record(binding) == record, "coordinator drift")
    joined.update(binding=record, source=SOURCE_PIN, indexes=[r["k2"]["index"] for r in receipts],
                  receipts=[digest(canonical(r)) for r in receipts])
    with (out / "k2-join.json").open("xb") as stream:
        stream.write(canonical(joined))
    print("K2 six assigned runs match", out)


def main_six():
    import k2
    parser = argparse.ArgumentParser()
    parser.add_argument("--six", action="store_true", required=True)
    parser.add_argument("--binding", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    k2.check_environment(os.environ)
    require(args.output.is_absolute() and args.output.parent.resolve(strict=True) == args.output.parent,
            "K2 output folder")
    run_six(args.binding, args.output)


if __name__ == "__main__":
    import k2
    if "--six" in sys.argv:
        main_six()
        sys.exit()
    parser = argparse.ArgumentParser()
    parser.add_argument("--due", action="store_true", required=True)
    parser.add_argument("--repeat", type=int, choices=[2], required=True)
    parser.add_argument("--compare", action="store_true")
    parser.add_argument("--assignment")
    args = parser.parse_args()
    require(args.compare == (args.assignment is None), "worker assignment required only on worker")
    if args.compare:
        k2.check_environment(os.environ)
        compare_workers(Path(os.environ["OUT"]).resolve() if "OUT" in os.environ else
                        Path(tempfile.mkdtemp(prefix="m10-portable-")).resolve() / "reports")
    else:
        destination = Path(os.environ.pop("M10_OUT")).resolve()
        export = worker_folder(ROOT, os.environ.get(WORKER_EXPORT))
        k2.check_environment(os.environ, export)
        with environment(worker_export=export):
            worker(destination, export, json.loads(args.assignment, object_pairs_hook=unique))

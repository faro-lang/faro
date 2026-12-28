"""Fresh Rust listings, exact oracle outputs and independent shipping checks."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from materialize import ROOT, require, unique, read, digest, regular_bytes
from cases import version_groups, version_rows
from disclosure import execute_disclosure, validate_disclosure
from effects import execute_effects, validate_effects
from actors import execute_actors, validate_actors
from operations import execute_operations, validate_operations
from static_audit import execute_static, rows_for
from compare import (check_gate, compare, evidence, listing, command, projection, reference,
                     prepare_discovery, check_discovery, save_rows, oracle_pairs, validate_oracle_pairs)
from inventory import DATA, CATALOGS
import k2
sys.path.insert(0, str(ROOT / "tools/ci"))
import check_m9 as legacy

CATALOG_TESTS = ["acme", "self_model", "iam", "webhook", "discovery"]
CLI_TESTS = ["banner", "shipping_syntax", "shipping_format", "mcp_schema"]


def cargo(out, env, package, suite, feature, tests, commands):
    args = ["cargo", "test", "--locked", "--offline", "-p", package]
    if feature:
        args += ["--features", feature]
    args.extend(["--test", suite, "--"])
    for phase in ["list", "execute"]:
        file = out / (suite + "." + phase)
        with file.open("xb") as log:
            command([*args, "--list"] if phase == "list" else args, commands, env=env,
                    stdout=log, cwd=ROOT)
        if phase == "list":
            listing(file.read_text(), tests)
        else:
            legacy.check_run(file.read_text(), tests)


def syntax(out, env, commands):
    data, due = legacy.inventory()
    oracle = {k: v for k, (owner, v) in due.items() if owner.startswith("m9_oracle::")}
    tests = {name: [k for k in oracle if due[k][0] == "m9_oracle::" + name]
             for name in ("shared", "authored")}
    require(len(oracle) == 240, "oracle count")
    legacy.corpus(out, data, oracle, tests)
    rust = out / "rust"
    rust.mkdir()
    for test in tests:
        (out / "audit" / test).mkdir(parents=True)
    cargo(out, dict(env, M9_RECORDS=str(out / "audit"), M9_INPUTS=str(out / "inputs"), M9_ORACLE=str(rust)),
          "faro_syntax", "m9_oracle", "m9-stage", tests, commands)
    require({p.name for p in rust.iterdir()} == set(tests), "oracle files")
    observed = {}
    for test, keys in tests.items():
        legacy.check_records(legacy.read_report(out / "audit" / test / "comparisons"), keys)
        statuses = unique(legacy.rust_status(rust / test, out / "inputs"))
        legacy.compare(statuses, {k: oracle[k] for k in keys})
        observed[test] = legacy.read_report(rust / test)
    python = unique(legacy.read_report(out / "python"))
    legacy.check_oracles(unique((k, v) for rows in observed.values() for k, v, _ in rows),
                         python, oracle)
    legacy.compare(unique(legacy.read_report(out / "inputs/op-results")), legacy.OP_CONTROLS)
    return dict(python=python, rust=observed)


def cli(binary, out, case, rows, commands):
    path = out / (case + ".json")
    with path.open("xb") as log:
        command([binary, "prove", "--vacuity", "--format", "json", "examples/" + case],
                commands, cwd=ROOT, stdout=log)
    data = read(path)
    require(path.read_bytes() == encoded(data), "CLI framing")
    validate_cli(case, rows, data)
    return data


def encoded(data):
    return json.dumps(data, sort_keys=True, ensure_ascii=False, separators=(",", ":")).encode() + b"\n"


def validate_cli(case, rows, data):
    # The unmodified determinism gate pins every CLI byte. Absent runs have
    # precisely one changed field, also checked against the engine below.
    manifest = read(DATA / "expected/audit/determinism.json")
    expected = f"{digest(encoded(dict(data, smt_solver='z3')))}  stdout:prove:{case}"
    require(manifest.count(expected) == 1, "CLI bytes")
    require(data["ok"] and not data["diagnostics"] and data["smt_solver"] == rows["solver"]
            and data["semantic_digest"] == rows["digest"] and data["catalog"] == case, case)
    require(all(v["status"] == "PROVED" and not v["counterexamples"] for v in data["flows"]),
            "shipping verdict")
    for group, records in [
        ("states/", (("states/" + v["flow"], str(v["states_explored"])) for v in data["flows"])),
        ("kill/", (("kill/" + v["invariant"], v["killed_by"]) for v in data["vacuity"]["entries"])),
    ]:
        legacy.compare(unique(records), {k: v for k, v in rows.items() if k.startswith(group)})


def paired_view(public, private):
    require(public and public == private, "private/public snapshot bytes")
    size, payload = public.split(b"\t", 1)
    require(payload.endswith(b"\n") and size == str(len(payload) - 1).encode(), "view frame")
    return payload[:-1].decode()


def view_frame(text):
    return f"{len(text.encode())}\t{text}\n"


def portable_view(text, version):
    # The entire Rust frame travels intact except the one measured machine
    # value in Full's Configuration. Reframe after moving it to run.json.
    if "solver_version:" not in text:
        return view_frame(text)
    slot = 'kernel: "faro_engine/0.2.0/checked-m9i-1", solver_version: '
    if version is None:
        expected = slot + 'None, inputs_complete: true, solver: "none"'
        replacement = expected
    else:
        suffix = ', inputs_complete: true, solver: "z3"'
        expected = slot + f'Some("{version}")' + suffix
        replacement = slot + 'Some("<run.z3>")' + suffix
    require(text.count("solver_version:") == text.count(expected) == 1, "snapshot solver")
    return view_frame(text.replace(expected, replacement))


def view_context(key, view):
    """Report the inspected target separately from the pinned M9 builder inputs."""
    family, name = key.split(".", 2)[1:]
    pair = ["0.3", "0.3"]
    if view.startswith("E_"):
        require(family == "load", "unexpected load error")
        attempted = {"missing-manifest": "missing", "managed-scratch-removed": "removed",
                     "unreadable-manifest": "unreadable"}.get(name, pair)
        return dict(inspected=None, attempted=attempted, load_error=view)
    require('versions: ("0.3", "0.3"), scope: Full' in view, "snapshot target")
    synthetic = view.startswith("Inspection { synthetic_versions: true,")
    context = dict(inspected=pair, synthetic=synthetic, attempted=None if synthetic else pair.copy())
    if family.startswith("pair-"):
        value = {"both02": "0.2", "both-patch": "0.3.01", "reverse-order": "0.4"}[name]
        context.update(attempted=[value, value], headers=["???"])
    if family.startswith("version-"):
        # tests/support/m9_snapshot.rs: versions, missing, wrong, header_cases,
        # malformed_assignments. Preserve invalid lexemes and duplicate values.
        language = {"0.1": "0.1", "0.2": "0.2", "0.4": "0.4", "patch0": "0.3.0",
                    "patch1": "0.3.1", "patch01": "0.3.01", "0.30": "0.30", "prefix": "v0.3",
                    "range": ">=0.3", "no-language": None, "absent-catalog": None,
                    "duplicate-language": ["0.3", "0.4"], "duplicate-equal": ["0.3", "0.3"],
                    "malformed-language": {'raw': '"0.3'}, "dotted-key": {"catalog.faro": "0.3"}}
        std = {"std02": "0.2", "std04": "0.4", "std-patch0": "0.3.0", "std-patch1": "0.3.1",
               "std-patch01": "0.3.01", "std-trailing-zero": "0.30", "std-prefix": "v0.3",
               "std-range": "~0.3", "no-std": None, "absent-libs": None,
               "duplicate-std": ["0.3", "0.4"], "malformed-std": {"raw": "'0.3'"}}
        for target, suffix in [(language, "language"), (std, "std")]:
            target["unquoted-" + suffix] = {"raw": "0.3"}
            target["escaped-" + suffix] = {"raw": r'"0.\u0033"'}
            target.update({"missing-both": None, "explicit-headers": None})
        context["attempted"] = [language.get(name, "0.3"), std.get(name, "0.3")]
        headers = {"header02": ["0.2"], "header04": ["0.4"], "header-patch": ["0.3.0"],
                   "broken-body": ["0.2"], "unused": ["0.2"], "repeated-header": ["0.3", "0.3"],
                   "malformed-header": ["v0.3"], "quoted-header": ['"0.3"'],
                   "missing-header-number": [None], "explicit-headers": ["0.3"],
                   "all-headers": ["0.3", "0.3"], "mixed-headers": ["0.3"]}
        context["headers"] = headers.get(name, [])
        if name == "extra-key":
            context["another"] = "0.3"
    if family == "revision" and name in ("cold", "warm", "broken-header-and-body", "overlay-put",
                                         "overlay-add", "bad-header-after-close", "same-metadata",
                                         "reverse-paths"):
        context["headers"] = ["0.2", "0.4"] if name == "reverse-paths" else ["0.2"]
    return context


def snapshot_views(out, mode):
    from portable import check_tools
    import platform
    tools = check_tools(mode == "absent")[platform.system() + "-" + platform.machine()]
    version = tools["z3"]["version"].split()[2] if mode == "live" else None
    views = {}
    for key, _, _ in version_rows():
        entry = {}
        for scope in ("Full", "Public"):
            name = f"{key}.{scope}"
            text = paired_view(*(regular_bytes(out / group / "views" / name)
                                 for group in ("public", "private")))
            entry[scope] = portable_view(text, version)
            if scope == "Full":
                entry["selectors"] = view_context(key, text)
        views[key] = entry
    validate_views(views, mode)
    return views


def validate_views(views, mode):
    require(set(views) == {key for key, _, _ in version_rows()}, "snapshot view owners")
    pins = read(DATA / "expected/audit/snapshots.json")
    require(set(pins) == {"live", "absent"} and pins[mode].keys() == views.keys(),
            "snapshot pin inventory")
    configured = 0
    for key, entry in views.items():
        require(set(entry) == {"Full", "Public", "selectors"}, "snapshot view scopes")
        for scope in ("Full", "Public"):
            raw = entry[scope].encode()
            text = paired_view(raw, raw)
            require(text.startswith("E_") or f"scope: {scope}," in text, "snapshot scope")
            require(portable_view(text, "<run.z3>" if mode == "live" else None) == entry[scope],
                    "snapshot projection")
            configured += int("solver_version:" in text)
            if scope == "Full":
                require(view_context(key, text) == entry["selectors"], "snapshot selectors")
        # Compare both normalized frames and the selector context with the
        # preserved pre-revision run, even when both Rust sides drift together.
        hashes = {scope: digest(entry[scope].encode()) for scope in ("Full", "Public")}
        hashes["selectors"] = digest(encoded(entry["selectors"]))
        require(hashes == pins[mode][key], ("historical snapshot drift", mode, key))
    require(configured == 25, "configuration count")


def snapshots(out, env, commands=None, views_out=None, mode="live"):
    """Run both sides of the frozen M9 selector comparisons in this driver's target."""
    commands = [] if commands is None else commands
    rows = version_rows()
    expected = unique((key, status) for key, _, status in rows)
    tests = {}
    for key, owner, _ in rows:
        tests.setdefault(owner, []).append(key)
    for private in (False, True):
        group = out / ("private" if private else "public")
        records = group / "records"
        views = group / "views"
        views.mkdir(parents=True)
        for owner in tests:
            (records / owner).mkdir(parents=True)
        variable = "M9_PRIVATE_RECORDS" if private else "M9_RECORDS"
        run_env = {**env, variable: str(records), "M9_VIEWS": str(views)}
        if private:
            names = ["candidate::snapshot_evidence::" + name for name in tests]
            args = ["cargo", "test", "--offline", "--locked", "-p", "faro_engine",
                       "--features", "m9-stage", "--lib", "--", "snapshot_evidence"]
            for phase in ("list", "execute"):
                log = group / phase
                with log.open("xb") as stream:
                    command(args + (["--list"] if phase == "list" else []), commands,
                            env=run_env, stdout=stream, cwd=ROOT)
                (listing if phase == "list" else legacy.check_run)(log.read_text(), names)
        else:
            cargo(group, run_env, "faro_engine", "m9_snapshot", "m9-stage", tests, commands)
        legacy.paired_records(records, tests, dict.fromkeys(expected, "ok") if private else expected)
        require({p.name for p in views.iterdir()} ==
                {f"{key}.{scope}" for key in expected for scope in ("Full", "Public")},
                "snapshot views")
        require(all(p.is_file() and not p.is_symlink() and p.stat().st_size
                    for p in views.iterdir()), "empty snapshot view")
    views = snapshot_views(out, mode)
    if views_out is not None:
        views_out.update(views)
    # Read the observations back, preserving the original subcase IDs and owners.
    observed = {}
    for case, values in version_groups().items():
        observed[case] = [[owner, *(out / "public/records" / owner / key).read_text().rstrip("\n").split("\t")]
                          for owner, key, _ in values]
    compare(version_groups(), observed)
    return observed


def executed_cases(result, mode="live"):
    require(set(result) == {"default", "unified", "oracles", "cli", "records", "versions", "views", "static",
                            "operations", "actors", "effects", "disclosure"},
            "unexpected execution groups")
    compare(version_groups(), result["versions"])
    validate_views(result["views"], mode)
    ids = [*result["records"], *result["versions"], "oracles", "isolation"]
    ids.extend(rows_for(result))
    prior = {k: v for k, v in result.items() if k not in ("actors", "operations", "effects", "disclosure")}
    pins = {"live": "d5fff7b7af7837b63a6bcef6a516b9e23dd7ee874db3a8315eff60b3f5aa1fed",
            "absent": "67b6e9715326df59410fe4b70d49763105cf78e93fcbfb41abf88820fb2d24d8"}
    require(len(ids) == 293 and digest(json.dumps(prior, sort_keys=True).encode()) == pins[mode],
            "M10b.2 portable projection")
    ids.extend(validate_operations(result["operations"], mode))
    require(len(ids) == 321, "portable count")
    prior = {k: v for k, v in result.items() if k not in ("actors", "effects", "disclosure")}
    pins = {"live": "c298e2099c65a9a706da38a099a3daf5594445c472e798659fb74d217d0c451b",
            "absent": "90ba6676d1c76e3c8844d9722f7bd2e3a9be94eb2fc1274a7566fe9ae2a71477"}
    require(digest(json.dumps(prior, sort_keys=True).encode()) == pins[mode],
            "M10c portable projection")
    ids.extend(validate_actors(result["actors"], mode))
    require(len(ids) == 364, "actor portable count")
    prior = {k: v for k, v in result.items() if k not in ("effects", "disclosure")}
    pins = {"live": "2e887e816562f5628f10266780c5ce12d5cc490ddd7bc2e9bdb5cf78d80101f5",
            "absent": "4501759abcd00a379dd3e1271c1b678656f3c70231baa13870874fe695b71c29"}
    require(digest(json.dumps(prior, sort_keys=True).encode()) == pins[mode],
            "M10d portable projection")
    ids.extend(validate_effects(result["effects"], mode))
    require(len(ids) == 462, "effects portable count")
    prior = {k: v for k, v in result.items() if k != "disclosure"}
    pins = {"live": "696fffcbdf0518e7cb54d0007eea61a1ae5309b80935cd1bf320680a44917edc",
            "absent": "d632607e3f0eb4e3b4402c4208b250afd0eda27caba3675a16a6720fb22572ed"}
    require(digest(json.dumps(prior, sort_keys=True).encode()) == pins[mode],
            "M10e portable projection")
    ids.extend(validate_disclosure(result["disclosure"], mode))
    require(len(ids) == 497, "disclosure portable count")
    check_gate("portable.audit", ids)
    require(set(result["cli"]) == set(CATALOGS), "CLI inventory")
    for case, rows in result["records"].items():
        compare(reference(case, mode), projection(rows))
        if case in CATALOGS:
            validate_cli(case, rows, result["cli"][case])
    isolation = read(DATA / "expected/audit/isolation.json")
    compare(isolation, {k: result[k] for k in ("default", "unified")} | {"tests": sorted(CLI_TESTS)})
    oracle = result["oracles"]
    require(set(oracle) == {"rust", "python"}, "oracle evidence")
    expected = read(DATA / "expected/audit/oracles.json")
    validate_oracle_pairs(oracle_pairs(oracle["rust"]))
    legacy.check_oracles(unique((k, v) for rows in oracle["rust"].values() for k, v, _ in rows),
                         oracle["python"], expected)
    return set(ids)


def dispatch(kind, argv, env, commands):
    feature = [] if kind == "default" else ["--features", "faro_engine/m9-stage"]
    require(argv[:-1] == ["cargo", "run", "--offline", "--locked", "--bin", "faro", *feature, "--"],
            "wrong shipping configuration")
    banner = command(argv, commands, env=env, cwd=ROOT, stdout=subprocess.PIPE)
    require(banner.decode() == read(DATA / "expected/audit/isolation.json")[kind], "wrong dispatch")
    return banner


def execute(out, mode, *, audit_id, local=False, worker_export=None, scope="ordinary"):
    from materialize import WORKER_EXPORT
    from portable import check_tools, distinct_runs
    from mutations import execution_faults, reject
    distinct_runs([audit_id])
    k2.check_environment(os.environ, worker_export)
    check_tools(mode == "absent")
    out.mkdir(mode=0o700)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("M9_", "M10_"))}
    if worker_export is not None:
        require(not local and os.environ.get(WORKER_EXPORT) == str(worker_export), "worker mode")
        env[WORKER_EXPORT] = str(worker_export)
    run = audit_id
    records = out / "records"
    records.mkdir()
    result, observations, rejected = {}, {}, []
    shipping, oracle, snapshot, engine = [], [], [], []
    for kind, feature in [("default", ""), ("unified", "faro_engine/m9-stage")]:
        directory = out / kind
        directory.mkdir()
        cargo(directory, env, "faro_cli", "m9_shipping", feature, CLI_TESTS, shipping)
        args = ["cargo", "run", "--offline", "--locked", "--bin", "faro"]
        if feature:
            args += ["--features", feature]
        banner = dispatch(kind, [*args, "--", "--version"], env, shipping)
        (directory / "banner").write_bytes(banner)
        result[kind] = banner.decode()
        if local:
            rejected.append(reject(kind + " dispatch", dispatch, kind,
                                   [*args, "--", "--help"], env, []))
            other = "unified" if kind == "default" else "default"
            rejected.append(reject(kind + " feature", dispatch, other,
                                   [*args, "--", "--version"], env, []))
    observations["isolation"] = shipping, result.copy()
    result["oracles"] = syntax(out, env, oracle)
    observations["oracles"] = oracle, result["oracles"]
    result["views"] = {}
    result["versions"] = snapshots(out / "versions", env, snapshot, result["views"], mode)
    for case, rows in result["versions"].items():
        observations[case] = snapshot, {"snapshots": rows,
                                        "views": {k: result["views"][k] for _, k, _ in rows}}
    catalog_env = dict(env, M10_REPORT=str(records), M10_RUN=run)
    if local:
        directory = out / "discovery"
        directory.mkdir()
        catalog_env["M10_DISCOVERY"] = str(directory)
        expected = prepare_discovery(directory, run)
    cargo(out, catalog_env, "faro_engine", "m10_catalogs", "m9-stage", CATALOG_TESTS, engine)
    if local:
        rejected.extend(check_discovery(directory, expected))
        for name in ("before", "after", "rogue"):
            shutil.rmtree(directory / name)
    reports = evidence(records, run, mode, [*CATALOGS, "discovery"])
    observations["discovery"] = engine.copy(), reports["discovery"]
    command(["cargo", "build", "--locked", "--offline", "--bin", "faro"], engine, env=env, cwd=ROOT)
    binary = Path(env["CARGO_TARGET_DIR"]) / "debug/faro"
    result["cli"] = {}
    for case in CATALOGS:
        commands = engine.copy()
        data = cli(binary, out, case, reports[case], commands)
        result["cli"][case] = data
        observations[case] = commands, {"records": reports[case], "cli": data}
    result["records"] = reports
    commands = []
    result["static"] = execute_static(out, env, run, commands)
    for case, evidence_row in rows_for(result).items():
        sources = commands.copy()
        if case.startswith("matrix.139") or case == "contract.165":
            sources.extend(snapshot)
        if case == "contract.165":
            sources.extend(oracle)
        observations[case] = sources, evidence_row
    commands = []
    operations = execute_operations(out, env, run, mode, commands)
    result["operations"] = operations
    for case, ids in validate_operations(operations, mode).items():
        observations[case] = commands, {"variants": [operations[key] for key in ids]}
    commands = []
    actors = execute_actors(out, env, run, mode, commands)
    result["actors"] = actors
    for case, ids in validate_actors(actors, mode).items():
        observations[case] = commands, {"variants": [actors[key] for key in ids]}
    commands = []
    effects = execute_effects(out, env, run, mode, commands)
    result["effects"] = effects
    for case, ids in validate_effects(effects, mode).items():
        observations[case] = commands, {"variants": [effects[key] for key in ids]}
    commands = []
    result["disclosure"] = execute_disclosure(out, env, run, mode, commands, local=local)
    for case, record in result["disclosure"].items():
        observations[case] = commands, record
    # Keep K2 observations out of the frozen schedule and legacy portable comparison.
    k2.run_tests(out, env, mode, worker_export, run, scope=scope, local=local)
    path = out / "portable.json"
    path.write_text(json.dumps(result, sort_keys=True))
    require(read(path) == result and executed_cases(result, mode) == observations.keys(), "run rows")
    if local:
        execution_faults(out, result, mode, rejected)
    save_rows(out, run, mode, observations)
    return result

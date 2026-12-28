"""Finite pre-migration census. Instrument disposable sources only."""
import argparse
from collections import Counter
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import secrets
import stat
import subprocess
import sys
import tempfile

from paths import PATH_SITES, projected
from materialize import (BASE, ROOT, ROLE_PAIRS, check_triplet, check_names, digest, git, git_blobs, inventory, read,
                         regular_bytes, require)

SITES = {
    "syntax/src/lib.rs": [
        ("parse_file", "source.as_bytes()"),
        ("parse_opline", "line.as_bytes()"),
        ("format_source", "source.as_bytes()"),
    ],
    "syntax/src/syntax/policy_op.rs": [
        ("parse_operation", "line.as_bytes()"),
        ("parse_operation_at", '[&index.to_le_bytes()[..], line.as_bytes()].concat().as_slice()'),
    ],
    "engine/src/catalog/manifest.rs": [
        ("parse_manifest", "src.as_bytes()"),
        ("candidate_root", "src.as_bytes()"),
    ],
    "syntax/src/syntax/mod.rs": [
        ("parse_file", "source.as_bytes()"),
        ("parse_opline", "line.as_bytes()"),
    ],
    "syntax/src/syntax/authored.rs": [("parse_document", "text.as_bytes()")],
    "syntax/src/syntax/lexer.rs": [("lex", "source.as_bytes()")],
    "syntax/src/syntax/opline.rs": [("parse_line", "line.as_bytes()")],
    "syntax/src/fmt/mod.rs": [("format_file", 'format!("{file:?}").as_bytes()')],
    "engine/src/catalog/mod.rs": [
        ("parse_manifest_str", "src.as_bytes()"),
        ("from_sources", 'format!("{name:?} {sources:?}").as_bytes()'),
        ("load", "start_dir.as_os_str().as_encoded_bytes()"),
    ],
    "engine/src/catalog/snapshot.rs": [
        ("load", "start.as_os_str().as_encoded_bytes()"),
        ("standalone", "path.as_os_str().as_encoded_bytes()"),
        ("synthetic", 'format!("{sources:?}").as_bytes()'),
        ("with_changes", 'format!("{changes:?}").as_bytes()'),
    ],
    "engine/src/query/what_if/mod.rs": [
        ("run_what_if_session", 'format!("{req:?}").as_bytes()'),
    ],
    "cli/src/lsp/mod.rs": [("handle_message", "payload.as_bytes()")],
    "cli/src/mcp/mod.rs": [("handle_line", "line.as_bytes()")],
}


# Native-only tools used by the frozen workspace and Git controls.
CENSUS_TOOLS = {
    "rustdoc": "59bc6a1caf617032284a2edc2aa03916396e70589c435a8b51e3957887f90ce5",
    "git": "ed6f5284033aa2aae6a58427c25ba3ab119947b40365627b24e5d51a4b70a1cd",
}


def census_identity(absent):
    from portable import check_tools, checked_executable
    config = check_tools(absent)
    tools = config["Darwin-arm64"].copy()
    if absent:
        tools.pop("z3")
    for name, sha in CENSUS_TOOLS.items():
        path = checked_executable(name, sha)
        version = subprocess.check_output([path, "--version"], text=True).strip()
        tools[name] = dict(sha256=sha, version=version)
    return dict(mode="absent" if absent else "live", tools=tools)


def launch(args, tree, env, log, evidence, label, absent=False, **kwargs):
    """Check the child's actual search path, including the hidden-solver supplement."""
    from compare import command
    from portable import check_cargo_config
    check_cargo_config(tree)
    path = os.environ["PATH"]
    try:
        os.environ["PATH"] = env["PATH"]
        identity = census_identity(absent)
        row = evidence[label]
        require(row.setdefault("identity", identity) == identity, "census tool drift")
        command(args, row["commands"], cwd=tree, env=env, stdout=log, **kwargs)
        log.flush()
        folder = Path(env["M10_CAPTURE"])
        require(folder.name == label, "census capture owner")
        row["commands"][-1].update(run=row["run"], log=str(Path(log.name).relative_to(folder.parent)),
                                   log_sha256=digest(regular_bytes(Path(log.name))))
        row["captures"] = capture_files(folder)
        if "--faro-bin" in args:
            binary = Path(args[args.index("--faro-bin") + 1])
            row["commands"][-1]["faro_sha256"] = digest(binary.read_bytes())
        require(census_identity(absent) == identity, "census tool drift")
    finally:
        os.environ["PATH"] = path


def clean_env():
    return {k: v for k, v in os.environ.items() if not k.startswith(("M9_", "M9P_", "M10_"))}


def capture_files(folder):
    """Only producer files belong here. The absent supplement also contains PATH shims."""
    require(stat.S_ISDIR(folder.lstat().st_mode), "linked capture directory")
    files = {}
    for path in folder.iterdir():
        if path.suffix == ".frames" or path.name == "argv.jsonl":
            require(stat.S_ISREG(path.lstat().st_mode) and path.stat().st_nlink == 1, "capture file")
            with path.open("rb") as stream:
                files[path.name] = hashlib.file_digest(stream, "sha256").hexdigest()
    return files


# SHA-256 of the entire NUL-framed ls-tree -rz listing at BASE, including modes and IDs.
CENSUS_TREE_PIN = "17055ec169a4d32e81479adbf8ac9427856a0e76dc73359b953b9466b9af257b"


def census_entries(raw):
    require(digest(raw) == CENSUS_TREE_PIN and raw.endswith(b"\0"), "unreviewed census tree")
    entries = {}
    for record in raw[:-1].split(b"\0"):
        match = re.fullmatch(rb"100(644|755) blob ([0-9a-f]{40})\t(.+)", record)
        require(match, "nonregular census entry")
        name = match[3].decode()
        require(name not in entries, "duplicate census entry")
        entries[name] = (int(match[1], 8), match[2])
    check_names(entries)
    return entries


def verify_tree(tree, files):
    expected = set()
    for name, (mode, content) in files.items():
        path = tree / name
        expected.add(path)
        expected.update(tree / p for p in Path(name).parents if p != Path("."))
        require(regular_bytes(path) == content and stat.S_IMODE(path.lstat().st_mode) == mode,
                f"changed census file: {name}")
    require(inventory(tree) == expected, "census tree inventory")


@contextmanager
def census_tree():
    """Restore raw Git objects without export-ignore, substitutions or checkout filters."""
    try:
        entries = census_entries(git(ROOT, "ls-tree", "-rz", BASE))
        contents = git_blobs(ROOT, BASE, [(oid, None) for _, oid in entries.values()])
    except (ValueError, OSError) as exc:
        raise ValueError(f"{ROOT.name}: local census unavailable at {BASE}: {exc}") from exc
    files = {name: (entries[name][0], data) for name, data in zip(entries, contents, strict=True)}
    with tempfile.TemporaryDirectory(prefix="faro-census-") as work:
        tree = Path(work).resolve()
        require(not tree.is_relative_to(ROOT.parent) and ".m9" not in tree.parts, "census location")
        for name, (mode, content) in files.items():
            path = tree / name
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("xb") as stream:
                stream.write(content)
            path.chmod(mode)
        verify_tree(tree, files)
        check_triplet({path: files[path][1] for path in ROLE_PAIRS},
                      {path: regular_bytes(ROOT / path) for path in ROLE_PAIRS})
        yield tree


def instrument(tree):
    require(tree.resolve() != ROOT and not tree.resolve().is_relative_to(ROOT.parent), "live edits")
    dst = tree / "tools/m10/rust"
    dst.mkdir(parents=True)
    for name in ("capture.rs", "read_input.rs"):
        shutil.copyfile(ROOT / "tools/m10/rust" / name, dst / name)
    for crate in ("syntax", "engine", "cli"):
        lib = tree / f"crates/faro_{crate}/src/lib.rs"
        with lib.open("a") as stream:
            stream.write('\n#[path = "../../../tools/m10/rust/capture.rs"] mod census;\n')
    for file, sites in SITES.items():
        path = tree / ("crates/faro_" + file)
        src = path.read_text()
        for func, arg in sites:
            pattern = rf"(?m)^( +)?pub(?:\(super\))? fn {func}\(.*?\{{"
            replacement = (r'\1#[track_caller] \g<0>' +
                           f' crate::census::observe("{file}:{func}", {arg});')
            src, count = re.subn(pattern, replacement, src)
            require(count == 1, (file, func, count))
        path.write_text(src)
    for file, marker, value in [
        ("lib.rs", "match collected.first()", 'format!("{collected:?}").as_bytes()'),
        ("lsp/mod.rs", "Ok(String::from_utf8(buf)", "&buf"),
    ]:
        path = tree / "crates/faro_cli/src" / file
        src = path.read_text()
        require(src.count(marker) == 1, file)
        path.write_text(src.replace(marker, f'crate::census::observe("{file}", {value}); {marker}'))


    engine = tree / "crates/faro_engine/src"
    with (engine / "lib.rs").open("a") as stream:
        stream.write('include!("../../../tools/m10/rust/read_input.rs");\n')
    for name in ("mod", "snapshot", "overlay", "discover_core"):
        path = engine / "catalog" / (name + ".rs")
        src = path.read_text().replace("fs::read_to_string(", "crate::read_input(")
        if name == "mod":
            src = src.replace("use std::fs;", "")
        path.write_text(src)
    # A worker may take different ordinals on each run. Carry the submitting
    # test name through every scoped spawn, including overlapping requests.
    for name in ("parallel.rs", "parallel/tests.rs", "parallel/subprocess.rs"):
        path = engine / name
        builder = 'thread::Builder::new().name(std::thread::current().name().unwrap_or("worker").to_owned())'
        src = path.read_text().replace("thread::Builder::new()", builder)
        src = re.sub(r"s.spawn\(\|\| (run\(.*?\))\);", builder + r".spawn_scoped(s, || \1).unwrap();", src)
        path.write_text(src)
    for file in ("lsp_stdio", "m9_shipping"):
        path = tree / f"crates/faro_cli/tests/{file}.rs"
        src = path.read_text()
        src += '\n#[path = "../../../tools/m10/rust/capture.rs"] mod census;\n'
        src = src.replace('.spawn()', '.env("M10_SCENARIO", std::thread::current().name().unwrap()).spawn()')
        src = src.replace('.output()', '.env("M10_SCENARIO", std::thread::current().name().unwrap()).output()')
        if file == "lsp_stdio":
            marker = '.args(["lsp", "--stdio"])'
            require(src.count(marker) == 1, file)
            src = src.replace(marker, '.args({let args = ["lsp", "--stdio"]; '
                              'census::observe("lsp.argv", args.join("\\0").as_bytes()); args})')
            src = src.replace("stdin.write_all(reqs.as_bytes())",
                              'census::observe("lsp.stdin", reqs.as_bytes()); stdin.write_all(reqs.as_bytes())')
        else:
            for name, value in (("banner", "--version"), ("mcp", "mcp")):
                marker = f'.arg("{value}")'
                require(src.count(marker) == 1, name)
                src = src.replace(marker, f'.arg({{let arg = "{value}"; '
                                  f'census::observe("{name}.argv", arg.as_bytes()); arg}})')
            src = re.sub(r'(\.write_all\()(b".*")(\))',
                         r'\1{let input=\2; census::observe("mcp.stdin",input);input}\3', src)
        path.write_text(src)


def frames(path):
    with path.open('rb') as stream:
        while header := stream.read(8):
            row = []
            for n in range(4):
                if n:
                    header = stream.read(8)
                require(len(header) == 8, "capture header")
                size = int.from_bytes(header, "little")
                data = stream.read(size)
                require(len(data) == size, "capture body")
                row.append(data)
            yield row


def census(out, evidence, absent):
    require(not out.resolve().is_relative_to(ROOT.parent), "private output required")
    out.mkdir(mode=0o700)
    env = dict(clean_env(), CARGO_NET_OFFLINE="true", CARGO_TARGET_DIR=str(out / "target"),
               RUST_TEST_THREADS="4", TMPDIR=str(out / "temp"))
    Path(env["TMPDIR"]).mkdir()
    require(bool(shutil.which("z3", path=env["PATH"])) != absent, "solver mode")
    with census_tree() as tree:
        instrument(tree)
        for label, flags in [("default", []), ("staged", ["--features", "faro_engine/m9-stage"])]:
            directory = out / label
            directory.mkdir()
            env["M10_CAPTURE"] = str(directory)
            cmd = ["cargo", "test", "--workspace", "--locked", *flags]
            for action, args in [("list", ["--", "--list"]), ("test", [])]:
                with (out / f"{label}.{action}").open("xb") as log:
                    launch(cmd + args, tree, env, log, evidence, label, absent,
                           stderr=subprocess.STDOUT)
            verify_listing(out, label)


def verify_listing(out, label):
    data = (out / f"{label}.test").read_text()
    listing = re.findall(r"^(.+): test$", (out / f"{label}.list").read_text(), re.M)
    doctest = "crates/faro_engine/src/candidate/inspection.rs - candidate::inspection::Assessment (line 97)"
    expected = [name + " - compile fail" if name == doctest else name for name in listing]
    require(len(listing) == {"default": 269, "staged": 1486}[label], "listing count")
    require(Counter(expected) == Counter(re.findall(
        r"^test (.+) \.\.\. ok$", data, re.M)), "incomplete census")
    return listing


def benchmark(out, evidence):
    require(not out.resolve().is_relative_to(ROOT.parent), "private output required")
    out.mkdir(mode=0o700)
    env = dict(clean_env(), CARGO_NET_OFFLINE="true", CARGO_TARGET_DIR=str(out / "target"),
               M10_CAPTURE=str(out / "bench"), TMPDIR=str(out / "temp"))
    (out / "temp").mkdir()
    (out / "bench").mkdir()
    with census_tree() as tree:
        instrument(tree)
        with (out / "bench.log").open("xb") as log:
            launch(["cargo", "bench", "--locked", "-p", "faro_engine", "--bench", "latency"],
                   tree, env, log, evidence, "bench", stderr=subprocess.STDOUT)
        text = (out / "bench.log").read_text()
        for states in (11795, 1598, 340, 634):
            require(text.count(f"states=[{states}, {states}, {states}]") == 1, "bench parity")


def corpus_bytes(folder):
    files = inventory(folder / "inputs") | {folder / "python"}
    return {str(path.relative_to(folder)): regular_bytes(path) for path in sorted(files)}


def corpus_hashes(files):
    require(len(files) == 243, "M9 corpus size")
    return {key: digest(raw) for key, raw in files.items()}


def oracle_outputs(folder):
    files = {folder / "inputs/op-results", folder / "argv.jsonl"}
    for test in ("shared", "authored"):
        files.update((folder / "rust" / test, folder / "records" / test / "comparisons"))
    if folder.name == "live":
        files.add(folder / "manifest")
    return {str(path.relative_to(folder)): digest(regular_bytes(path)) for path in sorted(files)}


def historical_corpus(tree, folder):
    """Run only the authenticated, still uninstrumented BASE adapter in a fresh interpreter."""
    code = """
import json, sys
from pathlib import Path
sys.path.insert(0, str(Path.cwd() / 'tools/ci'))
import check_m9 as legacy
legacy.require(legacy.ROOT == Path.cwd() and legacy.CURRENT == 'i', 'historical M9 root')
data, due = legacy.inventory()
oracle = {k: v for k, (owner, v) in due.items() if owner.startswith('m9_oracle::')}
tests = {name: [k for k in oracle if due[k][0] == 'm9_oracle::' + name]
         for name in ('shared', 'authored')}
legacy.corpus(Path(sys.argv[1]), data, oracle, tests)
print(json.dumps([data['assertions'], due]))
"""
    folder.mkdir()
    raw = subprocess.check_output([sys.executable, "-I", "-B", "-S", "-c", code, str(folder)],
                                  cwd=tree, env=clean_env())
    return raw, corpus_bytes(folder)


def active_corpus(legacy, folder, historical):
    require(legacy.ROOT == ROOT and legacy.CURRENT == "i", "active M9 root")
    data, due = legacy.inventory()
    require(len(due) == 2251 and (json.dumps([data["assertions"], due]) + "\n").encode() ==
            historical[0], "M9 schedule parity")
    oracle = {k: v for k, (owner, v) in due.items() if owner.startswith("m9_oracle::")}
    tests = {name: [k for k in oracle if due[k][0] == "m9_oracle::" + name]
             for name in ("shared", "authored")}
    legacy.corpus(folder, data, oracle, tests)
    require(len(oracle) == 240 and corpus_bytes(folder) == historical[1], "M9 corpus parity")
    return oracle, tests


def supplement(out, evidence):
    """Cover command builders and authored operation wrappers omitted by library calls."""
    require(not out.resolve().is_relative_to(ROOT.parent), "private output required")
    out.mkdir(mode=0o700)
    env = dict(clean_env(), CARGO_NET_OFFLINE="true", CARGO_TARGET_DIR=str(out / "target"),
               RUST_TEST_THREADS="2", TMPDIR=str(out / "temp"), CARGO_PROFILE_DEV_DEBUG="0")
    Path(env["TMPDIR"]).mkdir()
    with census_tree() as tree:
        historical = historical_corpus(tree, out / "historical-m9")
        instrument(tree)
        path = tree / "tools/ci/verify_gates.py"
        src = path.read_text().replace("    return subprocess.run(", """
    import os, sys
    os.environ["M10_SCENARIO"] = "tools/ci/verify_gates.py:" + str(sys._getframe(1).f_lineno)
    with (Path(os.environ["M10_CAPTURE"]) / "argv.jsonl").open("a") as stream:
        print(json.dumps([os.environ["M10_SCENARIO"], args]), file=stream)
    return subprocess.run(""")
        path.write_text(src)
        sys.path.insert(0, str(ROOT / "tools/ci"))
        import m9_without_solver
        import check_m9 as legacy
        for mode in ("live", "absent"):
            folder = out / mode
            folder.mkdir()
            env["M10_CAPTURE"] = str(folder)
            if mode == "absent":
                env["PATH"] = m9_without_solver.without_z3(folder)
                require(not shutil.which("z3", path=env["PATH"]), "solver")
            oracle, tests = active_corpus(legacy, folder, historical)
            # Seal the compared inputs before Rust adds inputs/op-results.
            evidence[mode]["m9"] = dict(schedule=digest(historical[0]),
                                         historical=corpus_hashes(historical[1]),
                                         active=corpus_hashes(corpus_bytes(folder)))
            (folder / "rust").mkdir()
            for test in tests:
                (folder / "records" / test).mkdir(parents=True)
            oracle_env = dict(env, M9_INPUTS=str(folder / "inputs"), M9_ORACLE=str(folder / "rust"),
                              M9_RECORDS=str(folder / "records"))
            commands = [
                (["cargo", "test", "--locked", "-p", "faro_cli", "--test", "m9_shipping",
                  "--test", "lsp_stdio"], env),
                (["cargo", "test", "--locked", "-p", "faro_syntax", "--features", "m9-stage",
                  "--test", "m9_oracle"], oracle_env),
                (["cargo", "build", "--locked", "--bin", "faro"], env),
                (["python3", "-B", "tools/ci/verify_gates.py", "--faro-bin",
                  str(out / "target/debug/faro"), "--check-examples",
                  *(["--require-z3"] if mode == "live" else [])], env),
            ]
            if mode == "live":
                commands.append((["python3", "-B", "tools/ci/verify_gates.py", "--faro-bin",
                                  str(out / "target/debug/faro"), "--emit-determinism-manifest",
                                  str(folder / "manifest")], env))
            for n, (command, environment) in enumerate(commands):
                with (folder / f"{n}.log").open("xb") as stream:
                    launch(command, tree, environment, stream, evidence, mode, mode == "absent",
                           stderr=subprocess.STDOUT)
            for test, keys in tests.items():
                statuses = dict(legacy.rust_status(folder / "rust" / test, folder / "inputs"))
                legacy.compare(statuses, {k: oracle[k] for k in keys})
            if mode == "live":
                require((folder / "manifest").read_text().splitlines() ==
                        read(ROOT / "tools/m10/expected/audit/determinism.json"), "capture parity")
            evidence[mode]["oracle_outputs"] = oracle_outputs(folder)


def observations(out, label):
    counts = Counter()
    folder = out / label

    def add(site, scenario, caller, body):
        # Undo only the line offsets of the two injected Python probes.
        for file, offset in (("tools/ci/verify_gates.py", 5), ("learn/scripts/verify_snippets.py", 6)):
            if scenario.startswith(file + ":"):
                scenario = file + ":" + str(int(scenario.split(":")[1]) - offset)
                if site == "script:argv":
                    caller = scenario
        canonical = projected(body, site, out)
        counts[site, scenario, caller, len(canonical), digest(canonical)] += 1

    for path in folder.glob("*.frames"):
        for site, scenario, caller, body in frames(path):
            add(site.decode(), scenario.decode(), caller.decode(), body)
    if (folder / "argv.jsonl").exists():
        for line in (folder / "argv.jsonl").read_bytes().splitlines():
            scenario, args = json.loads(line)
            add("script:argv", scenario, scenario, json.dumps(args).encode())
    require(counts, ("unobserved scenario", label))
    return [[*key, count] for key, count in sorted(counts.items())]


def scripts(out, evidence):
    """Use the supplement binary with the original Learn and authoring scripts."""
    binary = out / "target/debug/faro"
    require(binary.is_file() and not out.resolve().is_relative_to(ROOT.parent), "script tree")
    folder = out / "scripts"
    folder.mkdir()
    with census_tree() as tree:
        for file, value in [("tools/v01_eval/common.py", "[str(faro_bin), *args]"),
                            ("learn/scripts/verify_snippets.py", "cmd")]:
            path = tree / file
            src = path.read_text()
            marker = "    proc = subprocess.run("
            require(src.count(marker) == 1, file)
            path.write_text(src.replace(marker, f"""
    import json, os, sys
    frame = sys._getframe(1)
    os.environ["M10_SCENARIO"] = str(Path(frame.f_code.co_filename).relative_to(Path.cwd())) + ":" + str(frame.f_lineno)
    with (Path(os.environ["M10_CAPTURE"]) / "argv.jsonl").open("a") as stream:
        print(json.dumps([os.environ["M10_SCENARIO"], {value}]), file=stream)
{marker}"""))
        for script, args in [("learn/scripts/verify_snippets.py", []),
                             ("tools/v01_eval/score_authoring.py", ["--format", "json", "--require-z3"])]:
            env = dict(clean_env(), M10_CAPTURE=str(folder), TMPDIR=str(out / "temp"))
            with (folder / (Path(script).stem + ".log")).open("xb") as log:
                launch(["python3", "-B", script, "--faro-bin", str(binary), *args],
                       tree, env, log, evidence, "scripts")
        require(read(folder / "score_authoring.log") ==
                read(ROOT / "tools/m10/expected/evaluation/authoring.json"), "authoring capture")


def command_logs(label):
    if label in ("default", "staged"):
        return [label + ".list", label + ".test"]
    if label == "bench":
        return ["bench.log"]
    if label == "scripts":
        return ["scripts/verify_snippets.log", "scripts/score_authoring.log"]
    return [f"{label}/{n}.log" for n in range({"live": 5, "absent": 4}[label])]


def validate_capture(out, mode, run, evidence):
    from cases import RUNS
    from inventory import capture_digest, check_observations
    from portable import canonical
    data = read(ROOT / "tools/m10/fixtures.json")
    require(tuple(evidence) == RUNS[mode] and evidence.keys() == data["runs"][mode].keys(),
            "missing census identity")
    labels = {}
    for label, required in data["runs"][mode].items():
        row = evidence[label]
        identity = row["identity"]
        expected = "absent" if "absent" in (mode, label) else "live"
        require(row["run"] == run and identity["mode"] == expected, "crossed census label")
        require([cmd["log"] for cmd in row["commands"]] == command_logs(label), "census logs")
        for cmd in row["commands"]:
            tool = identity["tools"][cmd["argv"][0]]
            require(cmd["run"] == run and cmd["exit"] == 0 and cmd["sha256"] == tool["sha256"]
                    and digest(regular_bytes(out / cmd["log"])) == cmd["log_sha256"],
                    "crossed census command")
        require(row["captures"] and row["captures"] == capture_files(out / label),
                "changed census outputs")
        labels[label] = dict(row, commands_sha256=digest(canonical(row["commands"])))
        if mode in ("live", "absent"):
            listing = verify_listing(out, label)
            require(listing == data["listings"][label], "listing drift")
            labels[label]["listing"] = digest(canonical(listing))
        if mode == "supplement" and label in ("live", "absent"):
            import check_m9 as legacy
            inventory_data, due = legacy.inventory()
            schedule = (json.dumps([inventory_data["assertions"], due]) + "\n").encode()
            historical = corpus_hashes(corpus_bytes(out / "historical-m9"))
            active = corpus_bytes(out / label)
            require("inputs/op-results" in active, "missing M9 Rust controls")
            del active["inputs/op-results"]
            require(row["m9"] == dict(schedule=digest(schedule), historical=historical,
                                       active=corpus_hashes(active))
                    and historical == row["m9"]["active"]
                    and row["oracle_outputs"] == oracle_outputs(out / label), "changed M9 corpus")
        rows = observations(out, label)
        check_observations(mode, label, rows)
        require(rows == required, ("changed capture", mode, label))
        labels[label]["observations"] = capture_digest(rows)
    return labels


def admit_census(record, expected):
    from portable import canonical
    require(canonical(record) == canonical(expected) and
            all(row["run"] == record["run"] for row in record["labels"].values()),
            "crossed census receipt")


def run(out, mode):
    from cases import RUNS
    from compare import check_gate
    from mutations import reject
    from portable import SOURCE_PIN, check_overrides, environment, guard_inputs
    check_overrides()
    run_id = secrets.token_hex(16)
    evidence = {label: dict(run=run_id, commands=[]) for label in RUNS[mode]}
    absent = mode == "absent"
    with environment(census=True, absent=absent):
        census_identity(absent)
        trusted = guard_inputs()
        if mode == "benchmark":
            benchmark(out, evidence)
        elif mode == "supplement":
            supplement(out, evidence)
            scripts(out, evidence)
        else:
            census(out, evidence, absent)
        labels = validate_capture(out, mode, run_id, evidence)
        require(guard_inputs() == trusted, "census input drift")
        record = dict(run=run_id, base=BASE, source=SOURCE_PIN, mode=mode, worker="Darwin-arm64",
                      inputs=trusted[2], labels=labels)
        path = out / "identity.json"
        with path.open("x") as stream:
            json.dump(record, stream, sort_keys=True)
        # Recompute from the original launch data and retained files before crediting any ID.
        replay = dict(record, labels=validate_capture(out, mode, run_id, evidence))
        retained = read(path)
        admit_census(retained, replay)
        crossed = dict(retained, run=secrets.token_hex(16))
        reject("K2 crossed census", admit_census, crossed, crossed)
        check_gate("baseline." + mode, [f"census.{mode}.{label}" for label in retained["labels"]])


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, required=True)
    choice = parser.add_mutually_exclusive_group()
    choice.add_argument("--absent", action="store_true")
    choice.add_argument("--supplement", action="store_true")
    choice.add_argument("--bench", action="store_true")
    args = parser.parse_args()
    run(args.out.resolve(), "benchmark" if args.bench else "supplement" if args.supplement
        else "absent" if args.absent else "live")

"""Compare K2 observations with the frozen archive, in ordinary and in assigned runs.

An ordinary run compares 150 probes and refuses evidence. An assigned run writes one frame for
each of the 1,610 cases of its mode. The coordinator gives it a ticket, and the join compares six.
"""
from functools import lru_cache
from io import BytesIO
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
from types import ModuleType

from compare import frame_stream, listing
from disclosure import run_child, runner_identity
from materialize import ROOT, WORKER_EXPORT, digest, read, regular_bytes, require, unique, worker_folder
from portable import canonical, tool_paths

ARCHIVE = Path(__file__).resolve().with_name("k2_cases.py")
PIN = "61f75a5eb6cba918095ff5983ddeb2ed6d4e76bf1bf626e07265e3f3e8cdd083"
TESTS = ["candidate::binding::k2::tests::" + name for name in
         ("direct", "routes", "flags", "replay", "confirmation", "audience", "bounds")]
TESTS.append("candidate::operational::values::k2_transfer")
FIELDS = ["case", "run", "key", "inputs", "request", "status", "diagnostics", "bindings",
          "settings", "edges", "transfers", "view", "work"]
ARGS = ["cargo", "test", "--locked", "--offline", "-p", "faro_engine", "--features",
        "m9-stage", "--lib", "--", "--exact", *TESTS]
SELECTORS = ("M10_GROUP", "M10_RUN", "M10_K2_MODE", "M10_OUTPUT")
VERSIONS = {"Darwin": "5.4.1", "Linux": "4.8.12"}


@lru_cache(maxsize=1)
def oracle():
    # Compile the authenticated bytes themselves. Never resolve a module or cached bytecode by name.
    source = regular_bytes(ARCHIVE)
    require(digest(source) == PIN, "K2 archive pin")
    cases = ModuleType("k2_cases")
    exec(compile(source, str(ARCHIVE), "exec"), cases.__dict__)
    require(list(cases.FIELD_NAMES) == FIELDS[2:], "K2 archive schema")
    check_groups(PROBES)
    return cases


def check_groups(groups):
    require(len(groups) == 10 and sum(count for count, _ in groups.values()) == 150,
            "K2 probe groups")


@lru_cache(maxsize=1)
def candidates():
    """Map each candidate case to the recorded values it must match on this machine.

    The mode belongs to the case. Some batches send cases of both modes in every run.
    """
    cases = oracle()
    live = dict.fromkeys(cases.filenames("candidate", "live"), platform.system())
    return live | dict.fromkeys(cases.filenames("candidate", "absent"), "absent")


@lru_cache(maxsize=None)
def metadata(name):
    return json.loads(oracle().metadata(name), object_pairs_hook=unique)


def encoded(name, run, fields):
    return b"".join(len(part).to_bytes(8, "little") + part
                    for key, value in (("case", name.encode()), ("run", run.encode()), *fields.items())
                    for part in (key.encode(), value))


def field_error(name, field, expected, actual):
    offset = next((i for i, (a, b) in enumerate(zip(expected, actual)) if a != b),
                  min(len(expected), len(actual)))
    start = max(0, offset - 128)
    preview = actual[start:start + 512].decode("utf-8", errors="replace")
    return (f"K2 {name} field {field} differs at byte {offset}, "
            f"actual {len(actual)} bytes from {start}: {preview!r}")


def checked_frame(raw, name, run, expected):
    try:
        report = frame_stream(BytesIO(raw), name, run, FIELDS)
    except ValueError as error:
        # Rust derives the inner case ID from the key. Diagnose a changed key
        # on this rejection path only. A stale ID can never pass the check.
        prefix = (4).to_bytes(8, "little") + b"case" + (64).to_bytes(8, "little")
        if str(error) == "stale or foreign" and raw.startswith(prefix):
            observed = raw[len(prefix):len(prefix) + 64].decode()
            key = frame_stream(BytesIO(raw), observed, run, FIELDS)["key"].encode()
            if key != expected["key"] and digest(key) == observed:
                raise ValueError(field_error(name, "key", expected["key"], key)) from error
        raise
    for field in FIELDS[2:]:
        actual = report[field].encode()
        if actual != expected[field]:
            raise ValueError(field_error(name, field, expected[field], actual))
    require(raw == encoded(name, run, expected), "K2 frame bytes")


def changed_expectation(raw, name, run, fields):
    altered = dict(fields, status=fields["status"] + b" ")
    try:
        checked_frame(raw, name, run, altered)
    except ValueError as error:
        require(str(error) == field_error(name, "status", altered["status"], fields["status"]),
                "K2 wrong expectation rejection")
    else:
        raise AssertionError("K2 accepted changed expectation")
    return altered


# SHA-256 of concatenated case filenames in each ordinary Rust assertion batch.
# The ten batches are disjoint. The archive also holds every case outside them.
PROBES = {
    "standalone-bounds": (1, "2d3bbcbc14abe6c917568033187d6c5a98d021bc5c0a68d5e0a194c89519d490"),
    "standalone-replay": (1, "2408a52cb0f1fadcf91062735bdeddad0d1c2f9d39e435a3744428aadbaaa484"),
    "standalone-direct": (3, "be46a495ab83dd8f15bcee1f0a39a639117a30d449c8d5fc74a40ef8457b64de"),
    "branch-0": (8, "ae870e02a3a32de8b85b29765e055628508d407d06555d596caf3907c302018c"),
    "branch-1": (7, "f3a9b39111aa6cb6d0f9a4bac733339ad4c563ecfaf6d2a91118bcae98a22a74"),
    "branch-2": (13, "add1856e484d1924c4caaf0c7eb629263de17bb51dd1be412e9303eb0e737366"),
    "branch-3": (11, "51258fc0d7de69040a1b92d45f718c2ed2bcb801aa8f572d4b30223820eb11d6"),
    "branch-5": (36, "296107ce0365cb0cad9f7a031aaeb7802279c4b7256bbac99b2ac7f12b699e70"),
    "branch-6": (34, "9e877c4a995885c7a6555370a1403b40c081662e47f4b8f1ed4470694c68e022"),
    "controls": (36, "7ca18afff0c52a1300a010d82796548cb2921826a587b5ebed053cfcb96ace96"),
}


def check_probes(group, stream):
    """Match each real observation to its frozen bytes and reject a changed expectation."""
    export = worker_folder(ROOT, os.environ[WORKER_EXPORT]) if WORKER_EXPORT in os.environ else None
    check_environment(os.environ, export)
    require(group in PROBES, "K2 probe groups")
    check_batch(stream, PROBES[group])


def check_batch(stream, expected):
    """Look up each case by the name it was sent with. Then require exactly the pinned names, in order."""
    run = "0" * 32
    cases = oracle()
    known = candidates()
    names = []
    while prefix := stream.read(64):
        require(len(names) < expected[0], "K2 extra probe")
        name = prefix.decode("ascii", errors="replace")
        require(name in known, "K2 probe identity")
        fields = cases.fields(name, known[name])
        key = json.loads(fields["key"], object_pairs_hook=unique)
        require(digest(canonical(key)) == name and len(key) == 8 and key[0] == "candidate"
                and key[1] == ("absent" if known[name] == "absent" else "live")
                and key[2] in TESTS, "K2 probe key")
        # The outer length comes from the actual batch, never the expected field sizes.
        size = stream.read(8)
        require(len(size) == 8, "K2 missing probe size")
        remaining = int.from_bytes(size, "little")
        chunks = []
        while remaining:
            chunk = stream.read(min(remaining, 65536))
            require(chunk, "K2 partial probe")
            chunks.append(chunk)
            remaining -= len(chunk)
        raw = b"".join(chunks)
        checked_frame(raw, name, run, fields)
        changed_expectation(raw, name, run, fields)
        names.append(name)
    require((len(names), digest("".join(names).encode())) == expected, "K2 probe inventory")


def check_environment(env, worker_export=None):
    selectors = {k: v for k, v in env.items() if k.startswith(("M9_", "M10_"))}
    allowed = {} if worker_export is None else {WORKER_EXPORT: str(worker_export)}
    require(selectors == allowed, "inherited K2 selector")


def selectors(run, mode, folder):
    return dict(zip(SELECTORS, ("k2", run, mode, str(folder)), strict=True))


def assigned_environment(env, worker_export=None):
    """Accept exactly the four selectors of an assigned run and its private folder."""
    found = {k: v for k, v in env.items() if k.startswith(("M9_", "M10_"))}
    if worker_export is not None:
        require(found.pop(WORKER_EXPORT, None) == str(worker_export), "K2 worker export")
    require(found.keys() == set(SELECTORS), "K2 selectors must be supplied together")
    group, run, mode, output = (found[key] for key in SELECTORS)
    require(group == "k2" and re.fullmatch("[0-9a-f]{32}", run) and mode in ("live", "absent"),
            "K2 selector value")
    folder = Path(output)
    require(folder.is_absolute() and folder.name == "m10-k2-" + run, "K2 selector folder")
    info = folder.lstat()
    require(stat.S_ISDIR(info.st_mode) and stat.S_IMODE(info.st_mode) == 0o700, "K2 private folder")
    require(os.path.realpath(output) == output, "K2 selector folder")
    return run, mode, folder


def pack(*parts):
    """Prefix each part with its length. A nested part is packed on its own first."""
    raw = (part if isinstance(part, bytes) else str(part).encode() for part in parts)
    return b"".join(len(part).to_bytes(8, "little") + part for part in raw)


@lru_cache(maxsize=1)
def sealed_rows():
    """Read what P2820 sealed for each candidate case. A row also holds expected values. Drop them here."""
    rows = {}
    for line in oracle().metadata("rows.jsonl").splitlines():
        row = json.loads(line, object_pairs_hook=unique)
        if row["key"][0] == "candidate":
            require(digest(canonical(row["key"])) == row["filename"], "K2 sealed key")
            rows[row["filename"]] = {name: row[name] for name in ("key", "inputs", "request")}
    return rows


@lru_cache(maxsize=2)
def owners(mode):
    """Map each case of one mode to the position of its test."""
    names = {name: TESTS.index(row["key"][2]) for name, row in sealed_rows().items()
             if row["key"][1] == mode}
    require(len(names) == 1610, "K2 case inventory")
    return names


def submitted(revision, order):
    """The files of one sealed revision, in their order of submission."""
    paths = metadata("sources.json")[revision]["paths"]
    require(sorted(order) == sorted(paths), "K2 sealed submission")
    parts = []
    for path in order:
        sha, size = paths[path]
        raw = oracle().asset(sha)
        require(digest(raw) == sha and len(raw) == size, "K2 sealed source")
        parts += [path, raw]
    return pack(*parts)


def named(text):
    """Split `Local(A)` or `Boundary(A)` into its name and namespace. Others have no namespace."""
    found = re.fullmatch(r"(Local|Boundary|WithBoundary)\((.*)\)", text)
    return pack(found[1], "" if found[2] == '""' else found[2]) if found else pack(text)


def focused(selection, probes):
    if selection in ("Targets", "Claims"):
        rows = [(p["binding"], p["spelling"]) if isinstance(p, dict) else p for p in probes]
        return pack(selection, *(part for row in rows for part in row))
    return named(selection)


def granted(scopes, files):
    sides = ("ceiling", "before", "after", "current")
    only = [right["Only"] if isinstance(right, dict) else right for right in map(files.get, sides)]
    return pack(*(named(scopes[side]) for side in sides),
                *(pack("All") if right == "All" else pack("Only", *right) for right in only))


def asked_kind(row):
    """The sealed request of one case and how its test builds it. A `table` case gets no sealed input."""
    asked = metadata("requests.json")[row["request"]]
    require(digest(canonical(asked)) == row["request"], "K2 sealed request")
    method, context = asked["method"], row["key"][4]
    kind = {"inspect": "inspect", "assess": "assess", "projected": "project",
            "inspect_authorized": "project"}.get(method, "table")
    if method == "Pair::project" and "context_mismatch" not in asked:
        kind = "pair"
    elif (method, context) == ("Assessment::projected", "cold"):
        kind = "assess"
    elif (method, context) == ("refresh", "explicit-retry"):
        kind = "retry"
    return asked, kind


def check_tables(mode, stream):
    """The Rust tables must hold every `table` case once, and beside it only paired cases of the audience test."""
    known, rows = sealed_rows(), [line.split() for line in stream.read().decode().splitlines()]
    tables = [(owner, name) for name, owner in owners(mode).items() if asked_kind(known[name])[1] == "table"]
    require(all(owners(mode).get(name) == 5 for test, name in rows if test == "paired"), "K2 paired cases")
    found = [(5 if test == "paired" else int(test), name) for test, name in rows
             if test != "paired" or (5, name) in tables]
    require(sorted(found) == sorted(tables), "K2 table cases")


def assigned_input(name, row):
    """Build one case from its sealed input and request alone, never from an expected field."""
    key, given = row["key"], row["inputs"]
    asked, kind = asked_kind(row)
    method, context, selection = asked["method"], key[4], asked.get("selection")
    if kind == "table":
        return pack(name, kind)
    prior = submitted(given["previous"], given["prior_submission"]) if given["prior_submission"] else b""
    current = submitted(given["current"], given["submission"])
    parts = [name, kind, canonical(key), canonical(given["recipe"]), canonical(asked), context,
             prior, current]
    if kind == "pair":
        third = asked.get("third_revision")
        files = metadata("sources.json")[third]["paths"] if third else ()
        resident = (submitted(third, sorted(files)) if asked["resident"] == "third" else
                    {"after": current, "current": current, "before": prior, "previous": prior}[asked["resident"]])
        kept, later = asked["retained"], asked.get("grants")
        parts += [resident, granted(kept, kept["files"]),
                  granted(later, later["files"]) if later else
                  granted(asked["scopes"], asked["file_rights"]), asked["budget"]]
    elif kind != "retry":
        viewer = asked.get("viewer") or asked["ceiling"]
        if kind != "inspect" and method != "assess":
            viewer = "Full"
        if method == "Assessment::projected":
            selection = asked.get("request", selection)
        parts += [named(viewer), focused(selection, asked.get("probes", [])),
                  asked.get("budget", 0), asked.get("repeat", 1)]
    return pack(*parts)


def assigned_inputs(owner, mode):
    """Every case of one test, the one with the largest sources first."""
    rows = [assigned_input(name, sealed_rows()[name]) for name, test in owners(mode).items()
            if test == owner]
    return pack(*sorted(rows, key=lambda row: (-len(row), row)))


def invocations(mode, chosen):
    """The listing never has selectors. Only an assigned execution has them."""
    require(mode in ("live", "absent"), "K2 invocation")
    return [("list", [*ARGS, "--list"], {}), ("execute", ARGS, chosen)]


def check_stdout(phase, data):
    from execute import legacy
    (listing if phase == "list" else legacy.check_run)(data.decode(), TESTS)


def write(path, data):
    with path.open("xb") as stream:
        stream.write(canonical(data))


def assertions_only(paths):
    require(not any(part.startswith("m10-k2-") or part == "k2-index.json"
                    for path in paths for part in Path(path).parts),
            "K2 assigned evidence in assertion run")


def run_tests(out, env, mode, worker_export, run, *, scope="ordinary", local=False):
    """List and execute the eight tests. An assigned run also writes one frame for each case."""
    require(scope in ("ordinary", "assigned"), "K2 scope")
    assigned = scope == "assigned"
    assertions_only(p.name for p in out.iterdir())
    check_environment(env, worker_export)
    require(out.resolve(strict=True) == out, "K2 audit location")
    folder = out / f"m10-k2-{run}"
    commands = []
    _, tools = tool_paths(mode == "absent")
    cargo = Path(shutil.which("cargo", path=env["PATH"])).resolve(strict=True)
    require(cargo.samefile(tools["cargo"]), "K2 cargo")
    cargo_hash = digest(regular_bytes(cargo))
    for phase, argv, chosen in invocations(mode, selectors(run, mode, folder) if assigned else {}):
        if phase == "execute":
            require(digest(regular_bytes(binary)) == executable,
                    "K2 changed listing")
            if assigned:
                folder.mkdir(mode=0o700)
                assigned_environment(chosen)
        stdout, stderr = out / ("k2." + phase), out / ("k2." + phase + ".stderr")
        with stdout.open("xb") as log, stderr.open("xb") as errors:
            result = subprocess.run(argv, cwd=ROOT, env={**env, **chosen}, stdout=log, stderr=errors)
        require(result.returncode == 0, ("K2 child", phase, result.returncode))
        require(tool_paths(mode == "absent")[1] == tools and digest(regular_bytes(cargo)) == cargo_hash,
                "K2 changed tools")
        output, error = regular_bytes(stdout), regular_bytes(stderr)
        check_stdout(phase, output)
        used, sha = runner_identity(error.decode(), env)
        if phase == "list":
            binary, executable = used, sha
        require((used, sha) == (binary, executable), "K2 changed runner")
        commands.append(dict(argv=argv, selectors=chosen, exit=result.returncode, sha256=cargo_hash,
                             executable=sha, stdout=digest(output), stderr=digest(error)))
    write(out / "k2-commands.json", commands)
    if local:
        write(out / "assigned-negatives.json", selector_faults(env, run, mode))
    if assigned:
        write(out / "k2-index.json", assigned_index(folder, run, mode, platform.system())[0])
        verify_assigned(out, run, mode, platform.system(), cargo_hash, executable, str(folder))
    else:
        assertions_only(p.name for p in out.iterdir())


def selector_faults(env, run, mode):
    """Give one real test every wrong set of selectors. It must stop before it writes anything."""
    commands, labels, logs = [], [], {}
    with tempfile.TemporaryDirectory(prefix="k2-selectors-") as name:
        private = Path(name).resolve()

        def refuse(label, reason, chosen):
            _, text = run_child(private, env, run, mode, [*ARGS[:-len(TESTS)], TESTS[1]], label,
                                chosen, commands, 101)
            require("FAILED. 0 passed; 1 failed; 0 ignored;" in text and reason in text,
                    "K2 wrong selector failure " + label)
            labels.append("K2 selector " + label)
            logs[label] = text

        folder = private / ("m10-k2-" + run)
        folder.mkdir(mode=0o700)
        valid = selectors(run, mode, folder)
        together, value, private_folder = ("K2 selectors must be supplied together", "K2 selector value",
                                           "K2 private folder")
        for key in valid:
            refuse("without-" + key, together, {k: v for k, v in valid.items() if k != key})
            refuse("only-" + key, together, {key: valid[key]})
        for label, reason, change in (
                ("inherited", together, {"M9_CASE": "x"}), ("group", value, {"M10_GROUP": "f"}),
                ("run", value, {"M10_RUN": "A" * 32}), ("mode", value, {"M10_K2_MODE": "z3"}),
                ("solver", "the solver changed", {"M10_K2_MODE": "absent" if mode == "live" else "live"}),
                ("other-run", "K2 selector folder", {"M10_RUN": "f" * 32})):
            refuse(label, reason, {**valid, **change})
        for label in ("linked", "open", "used"):
            target = private / label / folder.name
            target.parent.mkdir()
            if label == "linked":
                target.symlink_to(folder, target_is_directory=True)
            else:
                target.mkdir(mode=0o700)
                (target / "prior").touch() if label == "used" else target.chmod(0o750)
            refuse(label, private_folder, {**valid, "M10_OUTPUT": str(target)})
        (private / "child").mkdir()
        (private / "alias").symlink_to(private, target_is_directory=True)
        for label, way in (("ancestor", "alias"), ("parent", "child/..")):
            chosen = {**valid, "M10_OUTPUT": f"{private}/{way}/{folder.name}"}
            refuse(label, "K2 selector folder", chosen)
            rejected(label, "K2 selector folder", assigned_environment, chosen)
        require(not any(folder.iterdir()), "K2 refused test wrote evidence")
    return dict(rejected=labels, commands=[{**row, "test": TESTS[1]} for row in commands], stdout=logs)


def verify_commands(out, mode, cargo, executable, chosen, files=()):
    """Recalculate the command record from the logs."""
    records = {"k2-commands.json", "k2.list", "k2.list.stderr", "k2.execute", "k2.execute.stderr"}
    require({p.name for p in out.iterdir() if p.name.startswith(("k2.", "k2-"))} == records | {*files},
            "K2 audit files")
    commands = []
    runners = []
    for phase, argv, given in invocations(mode, chosen):
        stdout = regular_bytes(out / ("k2." + phase))
        stderr = regular_bytes(out / ("k2." + phase + ".stderr"))
        runners.append(re.findall(rb"^\s*Running unittests [^\n]*? \(([^\n]+)\)$", stderr, re.M))
        check_stdout(phase, stdout)
        commands.append(dict(argv=argv, selectors=given, exit=0, sha256=cargo,
                             executable=executable, stdout=digest(stdout), stderr=digest(stderr)))
    require(len(runners[0]) == 1 and runners[0] == runners[1] and
            re.fullmatch(rb"(?:.*/)?debug/deps/faro_engine-[a-f0-9]+", runners[0][0]),
            "K2 recorded runner")
    require(regular_bytes(out / "k2-commands.json") == canonical(commands), "K2 commands")
    return commands


def verify_receipt(out, ticket, cargo, outputs, scope, folder, cases=None):
    """Check the K2 part of one run for its receipt. The caller names the scope it assigned."""
    require(scope in ("ordinary", "assigned"), "K2 scope")
    run, mode = ticket["audit"], ticket["mode"]
    # The independent disclosure pair invokes the same staged engine unit-test binary.
    reference = read(out / "disclosure-commands.json")
    executable = reference[0]["executable"]
    require(re.fullmatch("[0-9a-f]{64}", executable) and len(reference) == 2
            and reference[1]["executable"] == executable, "K2 runner reference")
    if scope == "assigned":
        result = verify_assigned(out, run, mode, ticket["worker"].split("-")[0], cargo, executable, folder,
                                 cases)
        prefix = f"{out.name}/m10-k2-{run}/"
        frames = {path.removeprefix(prefix): sha for path, sha in outputs.items() if path.startswith(prefix)}
        index = json.loads(regular_bytes(out / "k2-index.json"))
        require(frames == {row["path"]: row["sha256"] for row in index}, "K2 receipt frames")
    else:
        assertions_only(p.name for p in out.iterdir())
        assertions_only(outputs)
        commands = verify_commands(out, mode, cargo, executable, {})
        result = dict(scope="assertions-only", archive=PIN, commands=commands)
    for path in out.iterdir():
        if path.name.startswith(("k2.", "k2-")):
            require(outputs.get(out.name + "/" + path.name) == digest(regular_bytes(path)),
                    "K2 receipt output " + path.name)
    return result


def assigned_files(folder, run, mode, system, cases):
    """Yield each file of a run with its recorded values. The caller compares them."""
    require(stat.S_ISDIR(folder.lstat().st_mode) and folder.name == "m10-k2-" + run, "K2 assigned folder")
    tests = {str(owner) for owner in cases.values()}
    require({p.name for p in folder.iterdir()} == tests, "K2 test folders")
    for test in tests:
        require(stat.S_ISDIR((folder / test).lstat().st_mode), "K2 test folder type")
        require({p.name for p in (folder / test).iterdir()} ==
                {name for name, owner in cases.items() if str(owner) == test}, "K2 frame files")
    values = system if mode == "live" else "absent"
    # Read in the order of storage. Any other order unpacks each archive member many times.
    index, _, blobs, _, _ = oracle()._directory()
    stored = index["cases"]
    for name in sorted(cases, key=lambda name: blobs[stored[name][values][-1]][0]):
        path = folder / str(cases[name]) / name
        info = path.lstat()
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "K2 frame file type")
        raw = regular_bytes(path)
        yield name, raw, oracle().fields(name, values)


def assigned_frames(folder, run, mode, system, cases):
    """Yield each frame of a run after comparing its raw bytes with the recorded values."""
    for name, raw, fields in assigned_files(folder, run, mode, system, cases):
        checked_frame(raw, name, run, fields)
        yield name, raw, fields


def assigned_index(folder, run, mode, system, cases=None):
    """Check every frame and every planned hit. Return one row per frame and what was given to the run."""
    cases = cases or owners(mode)
    rows, hits, labels, wrong = [], {}, [], None
    for name, raw, fields in assigned_files(folder, run, mode, system, cases):
        try:
            checked_frame(raw, name, run, fields)
        except ValueError as error:
            # Keep only the first text. An error would hold its whole frame in memory.
            wrong = wrong or str(error)
        # Take the hits from the frame itself. A missing one must be named before any other difference.
        try:
            hits[name] = json.loads(frame_stream(BytesIO(raw), name, run, FIELDS)["work"])["hits"]
        except (ValueError, KeyError, TypeError):
            raise ValueError(wrong) from None
        # The audience test takes the labels of a transfer from its table.
        if cases[name] == 5 and fields["transfers"] != b"[]":
            labels.append(name)
        rows.append(dict(case=name, key=json.loads(fields["key"]), path=f"{cases[name]}/{name}",
                         sha256=digest(raw), run=run, mode=mode))
    try:
        faults = check_hits(hits)
    except (KeyError, TypeError, IndexError):
        raise ValueError(wrong) from None
    require(wrong is None, wrong)
    given = dict(copied=["key", "recipe", "request text"], faults=faults, transfer_labels=sorted(labels))
    return sorted(rows, key=lambda row: row["case"]), given


def check_hits(found):
    """Name each planned fault and its clean partner, apart from the comparison of bytes."""
    plan = metadata("interventions.json")
    faults = {name: row for name, row in metadata("faults.json").items() if name in found}
    owned = set()
    for name, planned in faults.items():
        clean = planned["clean"]
        armed, partner = ([row for row in found.get(case, []) if row[0] == name] for case in (name, clean))
        require(len(armed) == len(partner) == 1, f"K2 {name} hit count")
        (armed,), (partner,) = armed, partner
        action = plan["schedules"][plan["links"][name][1]]
        require(armed[1] == partner[1] == clean, f"K2 {name} hit partner")
        require(armed[4:8] == [planned[key] for key in ("phase", "checkpoint", "revision", "operand")]
                and armed[8:11] == [action[key] for key in ("detail", "fault", "intervention")]
                and armed[2:11] == partner[2:11], f"K2 {name} hit place")
        require(armed[11:15] == [True, 1, 1, planned["private_discrepancy"]], f"K2 {name} hit result")
        require(partner[11:15] == [False, 1, 0, None], f"K2 {name} clean result")
        require(armed[15] in (None, partner[15]), f"K2 {name} hit original")
        owned |= {(name, name), (clean, name)}
    require(owned == {(case, row[0]) for case, rows in found.items() for row in rows}, "K2 unplanned hit")
    return sorted(faults)


def verify_assigned(out, run, mode, system, cargo, executable, folder, cases=None):
    """Check the whole K2 part of one assigned run again. `folder` is the path its worker saw."""
    frames = out / f"m10-k2-{run}"
    require([p.name for p in out.iterdir() if p.name.startswith("m10-k2-")] == [frames.name],
            "K2 assigned folder")
    commands = verify_commands(out, mode, cargo, executable, selectors(run, mode, folder),
                               ["k2-index.json"])
    index = regular_bytes(out / "k2-index.json")
    rows, given = assigned_index(frames, run, mode, system, cases)
    require(index == canonical(rows), "K2 index")
    return dict(scope="assigned", archive=PIN, commands=commands, index=digest(index),
                cases=len(rows), hits=len(given["faults"]), given=given)


def unpack(raw):
    parts = []
    while raw:
        size = int.from_bytes(raw[:8], "little")
        require(len(raw) >= 8 + size, "K2 partial text")
        parts.append(raw[8:8 + size])
        raw = raw[8 + size:]
    return parts


def chain(rows):
    """Hash the events of one section as the recorder does, in blocks of 65,536 bytes."""
    raw = rows if isinstance(rows, bytes) else pack(*map(json.dumps, rows))
    value = bytes(32)
    for start in range(0, len(raw), 65536):
        block = raw[start:start + 65536]
        value = hashlib.sha256(value + struct.pack("<Q", len(block)) + block).digest()
    return value.hex()


@lru_cache(maxsize=4096)
def section(trace):
    """The event text behind an observed section hash. The archive can only return that exact text."""
    require(trace in known_sections(), "K2 unknown section")
    raw = b"".join(oracle().segment(trace))
    require(chain(raw) == trace, "K2 section text")
    return raw


@lru_cache(maxsize=1)
def known_sections():
    return frozenset(oracle().segment_digests())


def events(trace):
    return [json.loads(row) for row in unpack(section(trace))]


def version_places(name):
    """Where a frozen live case names its solver version, as paths in `status` and `view`."""
    plan, places = metadata("paths.json"), set()

    def walk(row):
        if isinstance(row, list):
            if row and isinstance(row[0], list) and row[0][:1] in (["status"], ["view"]) \
                    and VERSIONS["Darwin"] in row:
                places.add(tuple(row[0]))
            for part in row:
                walk(part)
    walk(plan["schedules"][plan["refs"][name]])
    return places


def comparable(name, fields, system):
    """Make the parity01 comparison copy of one live frame. Only Linux frames of 65 cases change."""
    changes = {(window, at): (op, new) for at, window, op, _, new, _ in metadata("diffs.json").get(name, [])}
    if not changes:
        return fields
    old, new = VERSIONS[system], VERSIONS["Darwin"]
    places, seen, grown = version_places(name), set(), {}

    def replace(value, path):
        if isinstance(value, dict):
            return {key: replace(part, (*path, key)) for key, part in value.items()}
        if isinstance(value, list):
            return [replace(part, (*path, n)) for n, part in enumerate(value)]
        if path in places:
            require(value == old, f"K2 {name} version place")
            seen.add(path)
            return new
        require(value != old, f"K2 {name} unlisted version")
        return value

    result, work = dict(fields), json.loads(fields["work"])
    for field in ("status", "view"):
        value = replace(json.loads(fields[field]), (field,))
        result[field] = canonical(value)
        grown[field] = len(result[field]) - len(fields[field])
        position = FIELDS.index(field) - 2
        work["body"][position] = [size + grown[field] for size in work["body"][position]]
    require(seen == places, f"K2 {name} version places")
    if old == new:
        return fields
    work["bytes"] += sum(grown.values())
    for window in work["windows"]:
        for part in window[10]:
            mine = {at: row for (owner, at), row in changes.items() if owner == window[0] and part[0] <= at < part[1]}
            if not mine:
                continue
            rows = events(part[-1])
            for at, (op, wanted) in mine.items():
                row = rows[at - part[0]]
                text = unpack(bytes.fromhex(row[2][0])[1:])[0].decode()
                if op == "write-field":
                    sizes = [size + grown[text] for size in row[4]]
                    total, = (count for count in part[4] if count[1] == op)
                    total[7] += grown[text]
                else:
                    inside = [place for place in places if place[:2] == ("view", row[4][0])
                              and (text == "view" or text in place)]
                    sizes = [row[4][0], row[4][1] - len(inside) * (len(old) - len(new))]
                require(row[1] == op and sizes == wanted, f"K2 {name} event length")
                row[4] = sizes
                del changes[window[0], at]
            part[-1] = chain(rows)
    require(not changes, f"K2 {name} missing event")
    return {**result, "work": canonical(work)}


def matched(name, fields, expected):
    for field in FIELDS[2:]:
        if fields[field] != expected[field]:
            raise ValueError(field_error(name, field, expected[field], fields[field]))


@lru_cache(maxsize=1)
def partners():
    """Join each live case to the same case without a solver, by the rest of its key."""
    absent = {canonical(sealed_rows()[name]["key"][2:]): name for name in owners("absent")}
    pairs = {name: absent.get(canonical(sealed_rows()[name]["key"][2:])) for name in owners("live")}
    require(len(absent) == 1610 and set(pairs.values()) == set(absent.values()), "K2 mode partners")
    return pairs


def renamed(text):
    """Exchange each live case name for its partner, plain or packed in an event key."""
    pairs = partners()
    text = re.sub("(?<![0-9a-f])[0-9a-f]{64}(?![0-9a-f])", lambda at: pairs.get(at[0], at[0]), text)

    def packed(at):
        name = bytes.fromhex(at[0]).decode(errors="replace")
        return pairs.get(name, name).encode().hex() if name in pairs else at[0]
    return re.sub("(?<=0d4000000000000000)[0-9a-f]{128}", packed, text)


@lru_cache(maxsize=4096)
def unsolved_section(trace):
    raw = section(trace)
    if b"write-field" not in raw and not re.search(b'0d4000000000000000[0-9a-f]{128}|"[0-9a-f]{64}"', raw):
        return trace, 0
    rows, grown = json.loads(renamed(json.dumps(events(trace)))), 0
    for row in rows:
        if row[1] == "write-field" and unpack(bytes.fromhex(row[2][0])[1:]) == [b"key"]:
            row[4] = [size + 2 for size in row[4]]
            grown += 2
    return chain(rows), grown


def unsolved(work):
    """Calculate the work without a solver of a case which never names its solver.

    Only the mode text in the key is longer, by two bytes, and hits name the partner.
    """
    work = json.loads(work)
    work["hits"] = sorted(json.loads(renamed(json.dumps(work["hits"]))))
    work["body"][0] = [size + 2 for size in work["body"][0]]
    work["bytes"] += 2
    for window in work["windows"]:
        for part in window[10]:
            part[-1], grown = unsolved_section(part[-1])
            if grown:
                total, = (count for count in part[4] if count[1] == "write-field")
                total[7] += grown
    return canonical(work)


def solver_changes(left, right, path=()):
    """List every place where two values differ. Different lengths count as one place."""
    if isinstance(left, list) and isinstance(right, list) and len(left) == len(right):
        return [row for n, pair in enumerate(zip(left, right)) for row in solver_changes(*pair, (*path, n))]
    if isinstance(left, dict) and isinstance(right, dict) and left.keys() == right.keys():
        return [row for key in left for row in solver_changes(left[key], right[key], (*path, key))]
    return [] if left == right and type(left) is type(right) else [(path, left, right)]


def solver_free(rows):
    """Drop what a started solver alone changes: its start, its two counts and text sizes."""
    kept = []
    for kind, op, keys, result, data in rows:
        if op == "sample.external":
            data = [count for n, count in enumerate(data) if n not in (2, 7)]
        if op != "visit.spawn":
            kept.append([kind, op, keys, result, "size" if op in ("emit", "write-field", "fit") else data])
    return kept


def compare_modes(name, live, absent):
    """Compare every observation of one case which does not depend on the solver."""
    other = partners()[name]
    require(digest(live["key"]) == name and digest(absent["key"]) == other, f"K2 {name} partner")
    solver = name in metadata("diffs.json")
    for field in FIELDS[3:-1]:
        if not solver or field not in ("status", "view"):
            if live[field] != absent[field]:
                raise ValueError(field_error(other, field, live[field], absent[field]))
    if not solver:
        if (wanted := unsolved(live["work"])) != absent["work"]:
            raise ValueError(field_error(other, "work", wanted, absent["work"]))
        return
    left, right = (json.loads(fields["status"]) for fields in (live, absent))
    # Attempts hold the validation result, the exit and the reason.
    require([left[n] for n in (0, 3, 4, 5)] == [right[n] for n in (0, 3, 4, 5)], f"K2 {name} outcome")
    pairs = (("z3", "none"), (True, False), (VERSIONS["Darwin"], None), ([VERSIONS["Darwin"]], []))
    for field in ("status", "view"):
        found, frozen = (solver_changes(*(json.loads(side[field]) for side in sides)) for sides in (
            (live, absent), (oracle().fields(name, "Darwin"), oracle().fields(other, "absent"))))
        require(found == frozen, f"K2 {name} solver place")
        require(all((a, b) in pairs or type(a) is type(b) is int and a - b == 9 for _, a, b in found)
                and all(path[0] in (1, 2, 6) or path[0] > 6 if field == "status" else
                        "configuration" in path or path[-1] == "cost" for path, _, _ in found),
                f"K2 {name} solver value")
    left, right = (json.loads(fields["work"]) for fields in (live, absent))
    require(sorted(json.loads(renamed(json.dumps(left["hits"])))) == right["hits"], f"K2 {name} mode hits")
    require(left["v"] == right["v"] and len(left["windows"]) == len(right["windows"]), f"K2 {name} windows")
    for a, b in zip(left["windows"], right["windows"]):
        # A solver changes the two event counts of a window (5, 6). Of a section it changes only the
        # event positions, operation counts and hash.
        require([row for n, row in enumerate(a) if n not in (5, 6, 10)] ==
                [row for n, row in enumerate(b) if n not in (5, 6, 10)], f"K2 {name} window")
        require([[part[n] for n in (2, 3, 5)] for part in a[10]] ==
                [[part[n] for n in (2, 3, 5)] for part in b[10]], f"K2 {name} phases")
        a, b = (solver_free([row for part in window[10] for row in events(part[-1])]) for window in (a, b))
        same_events(name, a, b)


def same_events(name, live, absent):
    require(json.loads(renamed(json.dumps(live))) == absent, f"K2 {name} mode events")


def comparison_rows(ticket, audit, cases=None):
    """Build the parity01 comparison list of one live run from its checked frames."""
    run, system = ticket["audit"], ticket["worker"].split("-")[0]
    cases, rows = cases or owners("live"), []
    for name, _, fields in assigned_frames(audit / f"m10-k2-{run}", run, "live", system, cases):
        # The raw frame equals these values, so they are what the run observed.
        copy = comparable(name, fields, system)
        matched(name, copy, oracle().fields(name, "Darwin"))
        # The form of parity01: the frame without its run pair, and each row a plain list.
        frame = pack("case", name, *(part for field in FIELDS[2:] for part in (field, copy[field])))
        rows.append([name, json.loads(copy["key"]), f"{cases[name]}/{name}", "live", digest(frame)])
    return sorted(rows)


JOIN = [("Darwin-arm64", "local", "live"), ("Darwin-arm64", "local", "absent"), ("Darwin-arm64", "0", "live"),
        ("Darwin-arm64", "1", "live"), ("Linux-x86_64", "0", "live"), ("Linux-x86_64", "1", "live")]


def join(runs, cases=None):
    """Compare the K2 frames of six admitted runs, each a ticket with its audit folder."""
    require([tuple(ticket[key] for key in ("worker", "slot", "mode")) for ticket, _ in runs] == JOIN,
            "K2 join order")
    live = [comparison_rows(*run, cases) for run in runs if run[0]["mode"] == "live"]
    require(all(rows == live[0] for rows in live), "K2 joined frames")
    (first, audit), (second, other) = runs[:2]
    names = {absent: name for name, absent in partners().items()}
    folder = audit / f"m10-k2-{first['audit']}"
    without = cases and {partners()[name]: owner for name, owner in cases.items()}
    for name, _, absent in assigned_frames(other / f"m10-k2-{second['audit']}", second["audit"], "absent",
                                           "Darwin", without or owners("absent")):
        name = names[name]
        raw = regular_bytes(folder / str(owners("live")[name]) / name)
        fields = frame_stream(BytesIO(raw), name, first["audit"], FIELDS)
        compare_modes(name, {field: value.encode() for field, value in fields.items()}, absent)
    return dict(archive=PIN, comparison=[digest(canonical(rows)) for rows in live], cases=len(live[0]))


def rejected(label, reason, fn, *args):
    """Require the exact message. One which ends with a space is the start of a longer text."""
    try:
        fn(*args)
    except ValueError as error:
        require(str(error) == reason or reason[-1] == " " and str(error).startswith(reason),
                f"K2 wrong rejection {label}: {str(error)[:200]}")
        return "K2 " + label
    raise AssertionError("K2 accepted " + label)


def self_test(mode):
    """Exercise every check with recorded values only, without claiming a product observation."""
    cases, run, failures = oracle(), "0" * 32, []
    known = candidates()

    def reject(label, reason, fn, *args):
        failures.append(rejected(label, reason, fn, *args))

    # Five fixed examples of this mode, chosen by filename. The fifth never belongs to the batch.
    *names, spare = sorted(cases.filenames("candidate", mode))[:5]
    name, control = names[0], names.pop()
    fields = cases.fields(name, known[name])
    raw = encoded(name, run, fields)
    checked_frame(raw, name, run, fields)
    changed_expectation(raw, name, run, fields)
    failures.append("K2 changed expectation")
    for field in FIELDS[3:]:
        altered = {**fields, field: fields[field] + b" "}
        reject("changed " + field, field_error(name, field, fields[field], altered[field]),
               checked_frame, encoded(name, run, altered), name, run, fields)
    # Exercise the actual control envelope, including a change beyond the preview prefix.
    original = cases.fields(control, known[control])
    for field in ("status", "work", "key"):
        observed = original[field] + b" altered-control"
        inner = digest(observed) if field == "key" else control
        frame = encoded(inner, run, {**original, field: observed})
        stream = BytesIO(control.encode() + len(frame).to_bytes(8, "little") + frame)
        try:
            check_probes("controls", stream)
        except ValueError as error:
            require(str(error).startswith(f"K2 {control} field {field} ")
                    and "altered-control" in str(error), "K2 missing actual control text")
        else:
            raise AssertionError("K2 accepted changed control " + field)
    for label, reason, frame, case in (
            ("stale run", "stale or foreign", encoded(name, "1" * 32, fields), name),
            ("wrong case", "stale or foreign", raw, "0" * 64),
            ("duplicate field", "duplicate key: case", raw + raw, name),
            ("trailing bytes", "missing record size", raw + b"x", name),
            ("truncated", "partial record", raw[:-1], name),
            ("field order", "frame field order", encoded(name, run, dict(reversed(fields.items()))), name)):
        reject(label, reason, checked_frame, frame, case, run, fields)
    reject("missing group", "K2 probe groups", check_groups,
           {k: v for k, v in PROBES.items() if k != "controls"})
    reject("extra group", "K2 probe groups", check_groups, {**PROBES, "extra": (1, name)})
    reject("unknown group", "K2 probe groups", check_probes, "extra", BytesIO())

    def batch(sent):
        frames = ((n, encoded(n, run, cases.fields(n, known[n]))) for n in sent)
        return BytesIO(b"".join(n.encode() + len(f).to_bytes(8, "little") + f for n, f in frames))

    pinned = len(names), digest("".join(names).encode())
    check_batch(batch(names), pinned)
    for label, reason, sent in (
            ("missing case", "K2 probe inventory", names[1:]),
            ("extra case", "K2 extra probe", [*names, name]),
            ("crossed case", "K2 probe inventory", names[::-1]),
            ("repeated case", "K2 probe inventory", [name, name, names[2]]),
            ("exchanged case", "K2 probe inventory", [*names[:2], spare])):
        reject(label, reason, check_batch, batch(sent), pinned)
    for label, sent in (("unknown case", "0" * 64),
                        ("baseline case", cases.filenames("baseline", mode)[0])):
        reject(label, "K2 probe identity", check_batch, BytesIO(sent.encode()), pinned)
    reject("selector", "inherited K2 selector", check_environment, {"M10_RUN": run})
    reject("missing probe", "K2 probe inventory", check_probes, "branch-0", BytesIO())
    for path in ("due/k2-index.json", "audit/m10-k2-" + run + "/0/" + name):
        reject("assigned output " + path, "K2 assigned evidence in assertion run",
               assertions_only, [path])
    return failures


def main(action, argument):
    require(action in ("--check-probes", "--check-tables", "--inputs"),
            "expected --check-probes, --check-tables or --inputs")
    if action == "--check-probes":
        check_probes(argument, sys.stdin.buffer)
        return
    export = worker_folder(ROOT, os.environ[WORKER_EXPORT]) if WORKER_EXPORT in os.environ else None
    if action == "--check-tables":
        check_environment(os.environ, export)
        check_tables(argument, sys.stdin.buffer)
        return
    _, mode, _ = assigned_environment(os.environ, export)
    require(argument in [str(n) for n in range(len(TESTS))], "K2 input owner")
    sys.stdout.buffer.write(assigned_inputs(int(argument), mode))


if __name__ == "__main__":
    require(len(sys.argv) == 3, "expected an action and its argument")
    main(*sys.argv[1:])

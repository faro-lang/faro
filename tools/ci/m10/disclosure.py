"""One exact f root. Only run-independent observations enter the portable comparison."""
import hashlib
from io import BytesIO
import json
from pathlib import Path
import re
import shutil
import stat
import subprocess

from cases import DATA, DISCLOSURE as TEST, disclosure_oracle
from compare import frame_stream, listing
from disclosure_contract import Contract
from materialize import ROOT, WORKER_EXPORT, digest, read, regular_bytes, require, unique
from mutations import reject
from operations import exact

ARGS = ["cargo", "test", "--offline", "--locked", "-p", "faro_engine", "--features",
        "m9-stage", "--lib", "--", "--exact", TEST]
FIELDS = ["case", "run", "test", "mode", "join", "observation"]
CHALLENGES = ["unfiltered prerequisite", "private disclosure", "hidden debit",
              "changed witness site", "swapped execution"]


def compact(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), allow_nan=False)


def registry(frozen):
    assignments = frozen["assignments"]
    require(len(assignments) == 36 and "fault.6" in assignments, "disclosure inventory")
    portable = {}
    owners = {}
    refs = []
    for key, entry in assignments.items():
        scheduled = entry["schedule"]
        local = key == "fault.6"
        require(set(entry) == {"schedule", "cases"} and scheduled["case"] == key and
                scheduled["due"] == "f" and scheduled["solver"] == "both" and
                scheduled["runner"] == ("mutations" if local else TEST) and entry["cases"],
                ("disclosure registration", key))
        if local:
            continue
        require(re.fullmatch(r"(matrix|contract|risk)\.[0-9]+", key), "unsafe file key")
        portable[key] = entry["cases"]
        for member in entry["cases"]:
            if set(member) == {"ref"}:
                refs.append(member["ref"])
            else:
                require(set(member) == {"owner"} and member["owner"] not in owners, "owner")
                owners[member["owner"]] = key
    require(len(owners) == 544 and len(refs) == 627 and set(refs) <= owners.keys()
            and owners.keys() == frozen["requests"].keys(), "disclosure ownership")
    return portable, owners


def physical_join(run, mode, key, observation):
    h = hashlib.sha256()
    for part in (run, mode, TEST, key, observation):
        data = part.encode()
        h.update(len(data).to_bytes(8, "little"))
        h.update(data)
    return h.hexdigest()


def encode(key, run, mode, observation):
    stream = BytesIO()
    values = [key, run, TEST, mode, physical_join(run, mode, key, observation), observation]
    for name, value in zip(FIELDS, values, strict=True):
        for part in (name, value):
            data = part.encode()
            stream.write(len(data).to_bytes(8, "little"))
            stream.write(data)
    return stream.getvalue()


def checked(data, key, run, mode):
    stream = BytesIO(data)
    row = frame_stream(stream, key, run, FIELDS)
    require(list(row) == FIELDS[2:] and row["mode"] == mode and row["test"] == TEST,
            ("disclosure header", key))
    observation = row["observation"]
    require(row["join"] == physical_join(run, mode, key, observation), ("physical join", key))
    return row


def nonfinite(value):
    raise ValueError("nonfinite disclosure number: " + value)


def members(text, expected):
    decoder = json.JSONDecoder(object_pairs_hook=unique, parse_constant=nonfinite)
    require(text.startswith("["), "disclosure array")
    pos = 1
    for ordinal, spec in enumerate(expected):
        if ordinal:
            require(text.startswith(",", pos), "missing disclosure member")
            pos += 1
        start = pos
        item, pos = decoder.raw_decode(text, pos)
        if "ref" in spec:
            exact(spec, item, ["ordered reference", ordinal])
        else:
            require(isinstance(item, dict) and list(item) == ["owner", "private", "response"]
                    and item["owner"] == spec["owner"], ("ordered owner", ordinal))
        yield item, start, pos
        del item
    require(text[pos:] == "]", "unclaimed disclosure data")


def validate_disclosure(records, mode):
    frozen = disclosure_oracle()
    cases, owners = registry(frozen)
    require(mode in ("live", "absent") and records.keys() == cases.keys(), "portable disclosure")
    hashes = {}
    for key, expected in cases.items():
        row = records[key]
        require(set(row) == {"test", "mode", "members", "sha256", "seal"} and
                row["test"] == TEST and row["mode"] == mode and
                re.fullmatch("[a-f0-9]{64}", row["sha256"]) and
                len(row["members"]) == len(expected), ("portable disclosure case", key))
        for spec, member in zip(expected, row["members"], strict=True):
            tag, name = next(iter(spec.items()))
            require(set(member) == {tag, "sha256"} and member[tag] == name and
                    re.fullmatch("[a-f0-9]{64}", member["sha256"]), ("disclosure member", key))
            if tag == "owner":
                hashes[name] = member["sha256"]
        require(row["sha256"] == digest(json.dumps(row["members"], sort_keys=True).encode()) and
                row["seal"] == seal(key, row), ("disclosure seal", key))
    require(hashes.keys() == owners.keys(), "missing disclosure owners")
    for row in records.values():
        for member in row["members"]:
            if "ref" in member:
                require(member["sha256"] == hashes[member["ref"]], "unresolved disclosure reference")
    return cases


def seal(key, row):
    body = {k: v for k, v in row.items() if k != "seal"}
    return digest(json.dumps([key, body], sort_keys=True).encode())


def inventory(directory, run, cases):
    require(re.fullmatch("[0-9a-f]{32}", run) and directory.name == "m10-f-" + run
            and directory.resolve(strict=True) == directory and directory.is_dir()
            and stat.S_IMODE(directory.lstat().st_mode) == 0o700, "disclosure directory")
    entries = list(directory.iterdir())
    require(len(entries) == len(cases) and {p.name for p in entries} == cases.keys(),
            "disclosure file inventory")
    for path in entries:
        info = path.lstat()
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "disclosure file")


def consume(path, run, mode, expected, contract, offsets, hashes, version):
    data = regular_bytes(path)
    row = checked(data, path.name, run, mode)
    sha = digest(data)
    del data
    text = row["observation"]
    for item, start, end in members(text, expected):
        if "owner" in item:
            owner = item["owner"]
            contract.observe(owner, item)
            offsets[owner] = (start, end)
            hashes[owner] = portable_hash(item, version)
        del item
    index = dict(file=path.parent.name + "/" + path.name, test=TEST, join=row["join"],
                 frame_sha256=sha, observation_sha256=digest(text.encode()))
    return index


def challenges(directory, run, mode, contract, cases, owners, offsets, index):
    joins = []

    def reframe(owner, replacement, record=True):
        key = owners[owner]
        physical = regular_bytes(directory / key)
        require(digest(physical) == index[key]["frame_sha256"], "changed parent")
        text = checked(physical, key, run, mode)["observation"]
        del physical
        start, end = offsets[owner]
        changed = text[:start] + compact(replacement) + text[end:]
        del text
        data = encode(key, run, mode, changed)
        del changed
        row = checked(data, key, run, mode)
        require(row["join"] != index[key]["join"], "unchanged challenge")
        if record:
            joins.append(dict(owner=owner, parent=index[key]["join"], join=row["join"],
                              frame_sha256=digest(data)))
        del data
        found = []
        for item, _, _ in members(row["observation"], cases[key]):
            if item.get("owner") == owner:
                found.append(item)
            del item
        require(len(found) == 1, "challenge replacement")
        return found[0]

    failures = contract.challenge(reframe)
    def parent(owner):
        key = owners[owner]
        start, end = offsets[owner]
        data = checked(regular_bytes(directory / key), key, run, mode)["observation"]
        return json.loads(data[start:end], object_pairs_hook=unique)
    regressions(contract, parent, reframe)
    exact(CHALLENGES, failures, ["fault.6"])
    require(len(joins) == len({row["join"] for row in joins}) == len(failures), "fault joins")
    return dict(rejected=failures, joins=joins)


def validate_frames(directory, run, mode, local=False):
    """Check all parents before resolving shared references or changing any record."""
    frozen = disclosure_oracle()
    cases, owners = registry(frozen)
    inventory(directory, run, cases)
    contract = Contract(frozen, mode)
    offsets, index, hashes = {}, {}, {}
    version = native_version(mode)
    for key in sorted(cases):
        index[key] = consume(directory / key, run, mode, cases[key], contract, offsets, hashes, version)
    contract.finish()
    records = {}
    for key, expected in cases.items():
        variants = [dict(entry, sha256=hashes[next(iter(entry.values()))])
                    for entry in expected]
        row = dict(test=TEST, mode=mode, members=variants, sha256=digest(json.dumps(variants, sort_keys=True).encode()))
        records[key] = dict(row, seal=seal(key, row))
        index[key]["portable"] = records[key]["seal"]
    validate_disclosure(records, mode)
    faults = None
    if local:
        faults = challenges(directory, run, mode, contract, cases, owners, offsets, index)
        faults["framing"] = frame_faults(directory, run, mode, cases)
    inventory(directory, run, cases)
    for key in cases:
        require(digest(regular_bytes(directory / key)) == index[key]["frame_sha256"],
                "changed disclosure frame")
    return records, index, faults


def frame_faults(directory, run, mode, cases):
    """Keep the original physical parent immutable and isolate each framing error."""
    key = min((k for k, entries in cases.items()
               if len(entries) >= 2 and all("ref" in e for e in entries)),
              key=lambda k: (len(cases[k]), k))
    data = regular_bytes(directory / key)
    text = checked(data, key, run, mode)["observation"]
    other = ("0" if run[0] != "0" else "1") + run[1:]
    alternate = "absent" if mode == "live" else "live"
    rejected = [
        reject("mixed run", checked, data, key, other, mode),
        reject("mixed mode", checked, data, key, run, alternate),
        reject("wrong case", checked, data, key + ".wrong", run, mode),
        reject("partial frame", checked, data[:-1], key, run, mode),
        reject("repeated frame", checked, data + data, key, run, mode),
        reject("stale join", checked, data[:-1] + b" ", key, run, mode),
    ]

    def roundtrip(body):
        row = checked(encode(key, run, mode, body), key, run, mode)
        list(members(row["observation"], cases[key]))

    roundtrip(text)
    refs = json.loads(text, object_pairs_hook=unique)
    require(refs == cases[key] and refs[0] != refs[1], "reference controls")
    for label, changed in (("missing member", refs[:-1]), ("extra member", refs + refs[:1]),
                           ("repeated member", [refs[0], *refs[:1], *refs[2:]]),
                           ("exchanged refs", [refs[1], refs[0], *refs[2:]]),
                           ("foreign ref", [{"ref": "unregistered"}, *refs[1:]]),
                           ("false ownership", [{"owner": refs[0]["ref"]}, *refs[1:]])):
        rejected.append(reject(label, roundtrip, compact(changed)))
    rejected.append(reject("duplicate field", roundtrip, text.replace('{"ref":', '{"ref":0,"ref":', 1)))
    rejected.append(reject("partial member", roundtrip, text[:-1]))
    rejected.append(reject("unclaimed file", inventory, directory, run,
                           {k: v for k, v in cases.items() if k != key}))
    rejected.append(reject("missing file", inventory, directory, run, dict(cases, missing=[])))
    return rejected


def save(path, data):
    with path.open("x") as stream:
        json.dump(data, stream, sort_keys=True)
    exact(data, read(path), [path.name])


def runner_identity(stderr, env):
    names = re.findall(r"^\s*Running unittests [^\n]*? \(([^\n]+)\)$", stderr, re.M)
    require(len(names) == 1, "disclosure executable count")
    executable = (ROOT / names[0]).resolve(strict=True)
    target = (Path(env["CARGO_TARGET_DIR"]) / "debug/deps").resolve(strict=True)
    require(executable.parent == target and re.fullmatch("faro_engine-[a-f0-9]+", executable.name),
            "disclosure test executable")
    return executable, digest(regular_bytes(executable))


def run_child(out, env, run, mode, args, suffix, selectors, commands, expected=0):
    from portable import tool_paths
    require(not any(k.startswith(("M9_", "M10_")) and k != WORKER_EXPORT for k in env),
            "inherited harness selector")
    _, tools = tool_paths(mode == "absent")
    cargo = Path(shutil.which("cargo", path=env["PATH"])).resolve(strict=True)
    require(cargo.samefile(tools["cargo"]), "unreviewed cargo")
    before = digest(regular_bytes(cargo))
    stdout = out / ("disclosure." + suffix)
    stderr = out / ("disclosure." + suffix + ".stderr")
    with stdout.open("xb") as log, stderr.open("xb") as errors:
        proc = subprocess.run(args, cwd=ROOT, env=dict(env, **selectors), stdout=log, stderr=errors)
    require(proc.returncode == expected and digest(regular_bytes(cargo)) == before,
            ("disclosure status", suffix, proc.returncode))
    binary, sha = runner_identity(regular_bytes(stderr).decode(), env)
    require(tool_paths(mode == "absent")[1] == tools, "changed disclosure tools")
    commands.append(dict(argv=args, exit=proc.returncode, sha256=before, executable=sha,
                         run=run, mode=mode, selectors=selectors, test=TEST, phase=suffix,
                         stdout=digest(regular_bytes(stdout)), stderr=digest(regular_bytes(stderr))))
    return binary, regular_bytes(stdout).decode()


def check_commands(out, commands, run, mode):
    from execute import legacy
    from static_audit import TESTS
    require(len(commands) == 2 and TEST not in TESTS and len(set(TESTS)) == len(TESTS) == 18,
            "disjoint listings")
    listing(regular_bytes(out / "static.list").decode(), TESTS)
    legacy.check_run(regular_bytes(out / "static.execute").decode(), TESTS)
    static = read(out / "static-commands.json")[-2:]
    expected = ARGS[:-1] + TESTS
    require([c["argv"] for c in static] == [expected + ["--list"], expected] and
            [c["exit"] for c in static] == [0, 0], "static invocation")
    selectors = dict(M10_GROUP="f", M10_RUN=run, M10_OUTPUT=str(out / ("m10-f-" + run)))
    for cmd, phase, args in zip(commands, ("list", "execute"), (ARGS + ["--list"], ARGS), strict=True):
        stdout = regular_bytes(out / ("disclosure." + phase))
        stderr = regular_bytes(out / ("disclosure." + phase + ".stderr"))
        require(re.fullmatch("[a-f0-9]{64}", cmd["executable"]) and
                cmd["executable"] == commands[0]["executable"] and
                all(c["sha256"] == cmd["sha256"] for c in static), "changed disclosure executable")
        exact(dict(argv=args, exit=0, sha256=static[0]["sha256"], executable=commands[0]["executable"],
                   run=run, mode=mode, selectors=selectors, test=TEST, phase=phase,
                   stdout=digest(stdout), stderr=digest(stderr)), cmd, ["disclosure command", phase])
        (listing if phase == "list" else legacy.check_run)(stdout.decode(), [TEST])


def selector_faults(out, env, run, mode, selectors, executable):
    from execute import legacy
    commands = []
    private = out / "disclosure-negatives"
    private.mkdir(mode=0o700)

    def invoke(label, settings, args=ARGS, status=101):
        _, text = run_child(private, env, run, mode, args, label, settings, commands, status)
        require(commands[-1]["executable"] == executable, "selector executable drift")
        if status:
            require(text.count("test " + TEST + " ... FAILED") == 1 and
                    "test result: FAILED. 0 passed; 1 failed; 0 ignored;" in text,
                    ("unrelated selector rejection", label))
        return text

    legacy.check_run(invoke("ordinary", {}, status=0), [TEST])
    missing = invoke("missing", selectors, [*ARGS[:-1], TEST + ".missing", "--list"], 0)
    require("0 tests, 0 benchmarks" in missing, "unexpected failed listing")
    reject("failed listing", listing, missing, [TEST])
    for key in selectors:
        for keep in (True, False):
            partial = {k: v for k, v in selectors.items() if (k == key) == keep}
            text = invoke(("only-" if keep else "without-") + key, partial)
            require("must be supplied together" in text, "wrong partial selector failure")
    invoke("unknown-group", dict(selectors, M10_GROUP="g"))
    invoke("bad-run", dict(selectors, M10_RUN="A" * 32))
    invoke("reused", selectors)
    for label in ("linked", "permissions", "stale", "wrong-directory"):
        parent = private / label
        parent.mkdir(mode=0o700)
        target = parent / ("m10-f-" + run)
        if label == "linked":
            real = parent / "real"
            real.mkdir(mode=0o700)
            target.symlink_to(real, target_is_directory=True)
        else:
            if label == "wrong-directory":
                target = parent / "foreign"
            target.mkdir(mode=0o700)
            if label == "permissions":
                target.chmod(0o750)
            if label == "stale":
                (target / "prior").write_bytes(b"stale")
        invoke("reject-" + label, dict(selectors, M10_OUTPUT=str(target)))
        require(sorted(p.name for p in target.iterdir()) == (["prior"] if label == "stale" else []),
                "selector wrote unexpected evidence")
    save(private / "commands.json", commands)


def execute_disclosure(out, env, run, mode, commands, *, local):
    require(not commands and mode in ("live", "absent") and re.fullmatch("[0-9a-f]{32}", run),
            "disclosure invocation")
    directory = out / ("m10-f-" + run)
    directory.mkdir(mode=0o700)
    selectors = dict(M10_GROUP="f", M10_RUN=run, M10_OUTPUT=str(directory))
    binary, text = run_child(out, env, run, mode, ARGS + ["--list"], "list", selectors, commands)
    listing(text, [TEST])
    require(not any(directory.iterdir()), "early disclosure evidence")
    require(digest(regular_bytes(binary)) == commands[0]["executable"], "changed listed executable")
    used, _ = run_child(out, env, run, mode, ARGS, "execute", selectors, commands)
    require(binary == used, "wrong execution path")
    check_commands(out, commands, run, mode)
    if local:
        selector_faults(out, env, run, mode, selectors, commands[0]["executable"])
    require(digest(regular_bytes(binary)) == commands[0]["executable"], "changed test executable")
    records, index, faults = validate_frames(directory, run, mode, local)
    save(out / "disclosure-commands.json", commands)
    save(out / "disclosure-index.json", dict(run=run, mode=mode, test=TEST, version=native_version(mode),
         command_sha256=digest(regular_bytes(out / "disclosure-commands.json")), frames=index))
    if local:
        save(out / "disclosure-faults.json", faults)
    return records


def native_version(mode):
    import platform
    tools = read(DATA / "toolchains.json")[platform.system() + "-" + platform.machine()]
    return tools["z3"]["version"].split()[2] if mode == "live" else None


def portable_hash(item, version):
    """Project only typed physical solver version slots after raw admission."""
    replacement = "<run.z3>" if version else None

    def replace(node, field):
        exact(version, node[field], ["native version", field])
        node[field] = replacement

    def view(record):
        config = record["details"]["configuration"]
        if config is not None:
            replace(config, "solver_version")

    journal = item["private"]["journal"]
    for phase in journal["phases"]:
        view(phase["projection"])
    for phase in journal["phases"] + journal["replays"]:
        if phase["proof"] is None:
            continue
        run = phase["proof"]["run"]
        replace(run["versions"], 1)
        report = run["report"]
        solver = report["solver"]
        replace(solver["backend"], 1)
        for group in (solver, report["directions"]):
            for i in range(len(group["versions"])):
                replace(group["versions"], i)
        for guard in solver["guards"]:
            if guard["committed"] is not None:
                replace(guard["committed"], "version")
    if journal["boundary"]:
        for record in journal["boundary"].values():
            view(record)
    if item["response"][0] == "Scoped":
        view(item["response"][1]["inspection"])
    return digest(compact(item).encode())


def verify_index(out, run, mode, records):
    commands = read(out / "disclosure-commands.json")
    check_commands(out, commands, run, mode)
    index = read(out / "disclosure-index.json")
    exact(dict(run=run, mode=mode, test=TEST, version=native_version(mode),
               command_sha256=digest(regular_bytes(out / "disclosure-commands.json"))),
          {k: v for k, v in index.items() if k != "frames"}, ["disclosure metadata"])
    directory = out / ("m10-f-" + run)
    inventory(directory, run, records)
    require(index["frames"].keys() == records.keys(), "frame index inventory")
    for key, entry in index["frames"].items():
        raw = regular_bytes(directory / key)
        row = checked(raw, key, run, mode)
        exact(dict(file=directory.name + "/" + key, test=TEST, join=row["join"],
                   frame_sha256=digest(raw), observation_sha256=digest(row["observation"].encode()),
                   portable=records[key]["seal"]), entry, ["index", key])
        del raw, row
    return {k: v["observation_sha256"] for k, v in index["frames"].items()}


def fault_record(out, run, mode, records):
    verify_index(out, run, mode, records)
    row = read(out / "disclosure-faults.json")
    exact(CHALLENGES, row["rejected"], ["disclosure faults"])
    require(len(row["framing"]) == 16 and len(row["joins"]) == 5, "fault inventory")
    return row


class Transcript:
    """Compare the typed record with every field of events::frame, without executing the model."""
    def __init__(self, raw, cursor, owner):
        self.raw, self.cursor, self.owner = raw, cursor, owner
        self.names, self.ids = {}, {}

    def take(self, expected):
        stop = self.cursor + len(expected)
        exact(expected, self.raw[self.cursor:stop], [self.owner, "execution field", self.cursor])
        self.cursor = stop

    def length(self):
        size = int.from_bytes(self.raw[self.cursor:self.cursor+8], "big")
        self.cursor += 8
        require(self.cursor + size <= len(self.raw), "execution overrun")
        return self.cursor + size

    def identity(self, owner):
        # Kernel keys remain opaque. Each repeated declaration and each
        # repeated sequence of bytes must have a single counterpart.
        stop = self.length()
        data = self.raw[self.cursor:stop]
        require(data, "empty declaration key")
        exact(self.names.setdefault(compact(owner), data), data, [self.owner, "kernel bytes"])
        exact(self.ids.setdefault(data, owner), owner, [self.owner, "kernel declaration"])
        self.cursor = stop

    def n(self, *values):
        for value in values:
            self.take(value.to_bytes(8, "big"))

    def byte(self, *values):
        self.take(bytes(values))

    def short(self, value):
        self.take(value.to_bytes(2, "big"))

    def optional(self, value, visit):
        self.byte(value is not None)
        if value is not None:
            visit(value)

    def seq(self, items, visit):
        self.n(len(items))
        for item in items:
            visit(item)

    def field(self, items):
        data = items.encode() if isinstance(items, str) else bytes(items)
        self.n(len(data))
        self.take(data)

    def bindings(self, pairs):
        self.n(len(pairs))
        for k, v in pairs:
            self.field(k)
            self.value(v)

    def value(self, v):
        if isinstance(v, str):
            self.n({"Void": 0, "None": 1, "Skipped": 9}[v])
            return
        kind, first, *rest = v
        if kind == "Opaque" and first == ["Opaque", None]:
            self.n(7, *rest)
            return
        self.n(dict(Bool=2, Int=3, Tag=4, Record=5, Text=6, Distinct=8,
                    Instant=10, Opaque=11, Bytes=12)[kind])
        if kind == "Bool":
            self.byte(first)
        elif kind in ("Int", "Instant"):
            if rest:
                self.field(first)
            self.take(v[-1].to_bytes(8, "big", signed=True))
        elif kind == "Record":
            self.bindings(first)
        elif kind == "Distinct":
            self.identity(first)
            self.value(*rest)
        elif kind == "Opaque":
            while first[0] == "Distinct":
                self.n(9)
                self.identity(first[1])
                first = first[2]
            exact("Opaque", first[0], [self.owner, "opaque domain"])
            self.n(4)
            self.optional(first[1], self.identity)
            self.n(*rest)
        else:
            self.field(first)

    def world(self, world):
        for k in ("inputs", "invocation", "locals", "history"):
            self.bindings(world[k])

    def history(self, h):
        self.n(h["actor"])
        self.identity(h["step"])
        self.identity(h["port"])
        self.seq(h["key"], self.value)
        self.n(len(h["resources"]))
        for (ns, path), count in h["resources"]:
            self.seq(ns, self.field)
            self.seq(path, self.field)
            self.byte(count)

    def staging(self, states, counters):
        for records in (states, counters):
            self.n(len(records))
            for machine, slot, tag, *counter in records:
                self.short(machine)
                self.byte(slot, tag)
                if counter:
                    self.take(counter[0].to_bytes(1, "big", signed=True))

    def transaction(self, t):
        self.short(t["tx_idx"])
        self.short(t["datastore_idx"])
        self.staging(t["staged_states"], t["staged_counters"])
        self.n(*(t["staged_"+k] for k in ("actor_obls_set", "actor_obls_clear", "part_obls_set", "part_obls_clear")))
        self.optional(t["read_snapshot"], lambda s: self.staging(s["states"], s["counters"]))
        self.seq(t["read_machines"], self.short)
        self.seq(t["written_machines"], self.short)
        self.n(len(t["origins"]))
        for origin in t["origins"]:
            self.byte(origin["attempt"])
            self.seq([origin[k] for k in ("block", "pc", "port", "schema", "channel")], self.n)

    def actor(self, actor):
        self.optional(actor["cursor"], self.n)
        self.byte(actor["flow_idx"])
        kind, pc = actor["pc"]
        if kind == "Step":
            self.n(0, pc)
        elif isinstance(pc, str):
            self.n({"Ok": 1, "Crashed": 4}[pc])
        else:
            self.n({"LogicErr": 2, "EnvErr": 3}[pc[0]])
            self.field(pc[1])
        self.byte(actor["attempt"], actor["tx_attempt"])
        self.n(actor["obligations"])
        self.optional(actor["slot_idx"], self.n)
        self.byte(actor["had_callee_env"], actor["retry_callee_env"])
        self.n(len(actor["tracked_outcomes"]))
        for index, tag in actor["tracked_outcomes"]:
            self.short(index)
            self.field(tag)
        self.seq(actor["idem_applied"], self.short)
        self.seq(actor["data_facts"], self.field)
        self.n(len(actor["version_regs"]))
        for name, value in actor["version_regs"]:
            self.field(name)
            self.take(value.to_bytes(1, "big", signed=True))
        self.optional(actor["active_tx"], self.transaction)

    def state(self, s):
        self.seq(s["machine_states"], self.field)
        self.n(len(s["machine_counters"]))
        for machine in s["machine_counters"]:
            self.seq(machine, lambda slot: self.field(b"".join(n.to_bytes(1, "big", signed=True) for n in slot)))
        self.seq(s["locks"], lambda lock: self.optional(lock, lambda owner: self.take(bytes(owner))))
        self.seq(s["implicit_row_locks"], lambda lock: self.optional(lock, self.n))
        self.n(s["partition_obligations"])
        self.seq(s["actors"], self.actor)
        source = s["source"]
        self.byte(source is not None)
        if source is not None:
            self.short(source["events_spawned"])
            self.byte(*(source[k] for k in ("duplicates_used", "redeliveries_used", "slot_pending",
                                            "slot_inflight", "last_wave_callee_env", "wave_had_crash")))

    def key(self, key):
        self.state(key["state"])
        self.seq(key["bindings"], lambda space: self.seq(space, self.world))
        self.optional(key["payload"], self.bindings)
        self.n(len(key["applications"]))
        for slot, history in key["applications"]:
            self.n(slot)
            self.history(history)
        exact([], key["history"], [self.owner, "unbound history"])
        p = key["progress"]
        self.byte(p["mask"], p["switches"])
        self.optional(p["last"], self.n)

    def point(self, point):
        self.n(point["node"])
        self.optional(point["actor"], self.n)
        self.n(["Always", "FlowExit", "Quiescence"].index(point["trigger"]))
        self.state(point["state"])
        self.n(len(point["facts"]))
        for fact in point["facts"]:
            self.field(fact["name"])
            self.optional(fact["obligation"], self.n)
            self.byte(fact["holds"])

    def call(self, e):
        self.n(e["actor"])
        self.state(e["ready"])
        self.optional(e["staged"], self.transaction)
        op = e["operands"]
        d = op["disposition"]
        self.history(d["cumulative"])
        self.n(op["arm"])
        self.seq(op["reads"], self.n)
        channel = e["cause"][1]
        if channel == "Ok":
            self.n(0)
        else:
            self.n({"Logic": 1, "Environment": 2}[channel[0]])
            self.field(channel[1])
        self.optional(e["applied"], self.n)
        self.byte(e["aborted"])
        self.n(d["pc"])
        self.byte(d["attempt"], d["retry"])
        self.n(len(d["local"]))
        for index, bit in d["local"]:
            self.n(index)
            self.byte(bit)
        self.n(len(d["remote"]))
        for resource, bit in d["remote"]:
            self.byte(resource in d["suppressed"], bit)
        self.byte(d["publication"])
        self.seq(d["machines"], self.n)
        changes = op["changes"]
        self.byte(changes is not None)
        if changes is not None:
            self.n(*(changes[k] for k in ("creates", "clears", "conditional", "prior", "observed")))
            self.seq(changes["transforms"], lambda pair: self.n(*pair))
        self.seq(e["charges"], self.n)

    def selected(self, step):
        link, row, key = step["link"], step["row"], step["key"]
        kind, ordinal, event = link["action"]
        self.n(link["paid"]["segment"])
        self.seq(link["paid"]["balances"], self.n)
        self.n(["Edge", "Delivery"].index(kind), ordinal)
        self.byte(event["merged"])
        if kind == "Edge":
            exact([event["after"], event["progress"]], [key["state"], key["progress"]],
                  [self.owner, "paid destination"])
            self.call(event)
            group = row["grouped"]
            binding = group["binding"]
            self.n(group["ordinal"], binding["source"])
            self.byte(binding["normal"])
            self.bindings(binding["actuals"])
            self.value(binding["result"])
            for world in (group["input"], group["output"], row["transferred"], row["advanced"]):
                self.world(world)
            self.optional(row["destination"], self.n)
        else:
            self.n(event["channel"], event["ordinal"])
            self.identity(event["source"])
            self.bindings(event["input"])
        self.seq([event["id"][k] for k in ("node", "segment", "ordinal", "group", "vector")], self.n)
        self.optional(event["destination"], self.n)
        self.seq(link["actors"], lambda slot: self.optional(slot, self.n))
        self.seq(step["canonical"], self.n)
        self.key(key)
        self.n(len(step["actors"]))
        for actor in step["actors"]:
            self.n(actor["generation"])
            self.actor(actor["actor"])
            self.world(actor["world"])
            self.optional(actor["ordinal"], self.n)
            delivery = actor["delivery"]
            self.byte(delivery is not None)
            if delivery is not None:
                self.byte(delivery["slot"])
                self.n(delivery["wave"], delivery["event"])
        self.seq(step["checks"], self.point)
        for point in step["checks"]:
            settled = key["state"]
            node, actor, identity = event["destination"], None, None
            if point["trigger"] == "FlowExit":
                # verify_exit checks the same paid state before slot reuse.
                node, actor, identity = event["parent"], event["actor"], event["id"]
                actors = settled["actors"].copy()
                actors[actor] = dict(link["exits"])[actor][0]
                settled = dict(settled, actors=actors)
            exact([node, actor, identity, settled], [point[k] for k in ("node", "actor", "event", "state")],
                  [self.owner, "settled trigger"])

    def check(self, record, terminal):
        for owner in [*record["family"], record["target"][-1]]:
            self.identity(owner)
        root = record["root"]
        left, right, ready = root["descriptor"]
        self.field(left)
        self.field(right)
        self.byte(ready)
        self.seq([*root["ordinals"], root["paid"]["segment"]], self.n)
        self.seq(root["paid"]["balances"], self.n)
        self.key(record["initial"])
        self.seq(record["seed"], self.bindings)
        first = record["steps"][0]["link"]["action"]
        node = first[2]["parent" if first[0] == "Edge" else "node"]
        for check in record["checks"]:
            exact([node, None, None, record["initial"]["state"]],
                  [check[k] for k in ("node", "actor", "event", "state")], [self.owner, "root trigger"])
        self.seq(record["checks"], self.point)
        self.n(len(record["steps"]))
        for step in record["steps"]:
            stop = self.length()
            self.selected(step)
            exact(stop, self.cursor, [self.owner, "action frame"])
        self.point(terminal)
        exact(len(self.raw), self.cursor, [self.owner, "execution end"])


def identity(owner):
    def member(node):
        kind, origin = node["kind"], node["origin"]
        if isinstance(kind, list):
            exact("Top", kind[0], ["runtime binding"])
            kind = "Top(" + kind[1] + ")"
        product = origin[1] if isinstance(origin, list) and origin[0] == "Product" else None
        generated = [product[k] for k in ("rule", "version", "role")] if product else None
        return dict(kind=kind, name=node["name"], generated=generated)
    return dict(namespace="::".join(owner["namespace"]), path=list(map(member, owner["owners"])))


def machines(proof, blobs):
    from replay_contract import index, token
    tables = index(proof["machines"])
    result = {}
    for family, run in proof["run"]["report"]["runs"]:
        if run["admission"][0] != "Ok":
            continue
        table = tables.pop(token(family))
        model = bytes.fromhex(blobs[table["bytes"]])
        prefix = b"faro-compiled-model\0\x01"
        require(model.startswith(prefix), "machine model")
        cursor = len(prefix)
        def field(text):
            data = text.encode()
            return len(data).to_bytes(8, "big") + data
        for row in table["rows"]:
            labels, component = row["labels"], row["component"]
            data = field(row["fqn"]) + (b"\x00" if component is None else b"\x01" + field(component))
            data += field(row["owner"]["owners"][-1]["name"]) + len(labels).to_bytes(8, "big")
            data += b"".join(map(field, labels))
            start = model.find(data, cursor)
            require(start >= cursor and model.count(data) == 1, "unbound machine names")
            cursor = start + len(data)
        result[token(family)] = table["rows"]
    require(not tables, "orphan model table")
    return result


def search(families, tables, ledger):
    from replay_contract import token
    if not families or any(token(f) not in tables for f, _ in families):
        return None
    initial, visits, audits = [], [], []
    for family, run in families:
        a = run["audit"]
        audits.append(a)
        nodes = dict(a["nodes"])
        visits.extend(nodes.values())
        for root in a["roots"]:
            initial.append([[identity(m["owner"]), [m["labels"][state] for state in vector]]
                            for m, vector in zip(tables[token(family)], nodes[root]["machines"], strict=True)])
    return dict(roots=len(initial), visited=sum(n["visited"] for n in visits), frontier=ledger["frontier"],
                depth=max((n["depth"] for n in visits), default=0), initial=initial,
                capped=any(a["capped"] for a in audits), stopped=any(a["stopped"] for a in audits))


def hit_projection(key, run, rows):
    from replay_contract import index, token
    from disclosure_contract import location
    bindings = run["report"]["bindings"]
    selected, occurrences = index(run["outcomes"]), index(bindings["occurrences"])
    origins = {token(k): (claim, None) for k, claim in bindings["unavailable"]}
    for (claim, _), (origin, witness) in bindings["witnesses"]:
        if origin[0] == "Hit":
            origins[token([origin[1]["family"], origin[1]["index"]])] = (claim, witness)
    wanted = []
    for family, execution in run["report"]["runs"]:
        seen = set()
        direction = dict(zip(("entry", "peer"), map(identity, family), strict=True))
        for (_, trace, _), ordinal in zip(execution["audit"]["witnesses"], occurrences[token(family)], strict=True):
            claim, w = origins[token([family, ordinal])]
            if token(claim) not in selected:
                continue
            subject = dict(kind=claim[0].lower(), owner=identity(claim[-1]), entry=identity(claim[1]))
            primary = location(w["primary"]["location"]) if w else None
            related = [location(m["location"]) for m in w["related"]] if w else []
            wanted.append([subject, direction, trace["code"], ordinal not in seen, primary, related])
            seen.add(ordinal)
    exact(wanted, [[r["subject"], r["direction"], r["code"], r["retained"],
                    location(r["retained_site"]) if r["retained_site"] else None,
                    list(map(location, r["retained_related"]))] for r in rows], [key, "projected hits"])


def evidence_projection(key, proof, view, full, blobs):
    from replay_contract import index, token
    run, details = proof["run"], view["details"]
    report, work = run["report"], run["review"]["work"]
    def limitation(reason):
        kind, *args = [reason] if isinstance(reason, str) else reason
        category = {"MissingEvidence": "missing_evidence", "NoClaims": "no_claims",
                    "ProofBudget": "proof_budget", "Unsupported": "unsupported_semantics"}[kind]
        return dict(category=category, dimension=args[0] if args else None, bounds=args[1:] or None)
    categories = {limitation(w["reason"])["category"] for w in run["warnings"] if w["reason"][0] != "Vacuity"}
    exact(sorted(categories), view["reasons"], [key, "safe categories"])
    tables = machines(proof, blobs)
    def rows(kind):
        return [v for k, v in details["operations"] if k == kind]
    if not full:
        exact([[], []], [rows("Work"), rows("Hit")], [key, "restricted operations"])
        return
    outcomes = index(run["outcomes"])
    claims = [c for c in details["claims"] if c["kind"] not in ("conformance", "unenforced")]
    for item, owner in zip(claims, run["inventory"]["requested"], strict=True):
        expected = [limitation(r) for r in outcomes.get(token(owner), {}).get("reasons", [])]
        exact(sorted(expected, key=lambda r: (r["category"], r["dimension"], r["bounds"])),
              item["reasons"], [key, "claim limitations"])
    d = report["directions"]
    ledgers = index(report["ledgers"])
    directions, coverage = [], []
    for entry, direction in d["entries"]:
        def members_for(fields):
            return dict(entry=identity(entry), **{k: list(map(identity, direction[k])) for k in fields})
        directions.append(members_for(("eligible", "planned", "excluded")))
        families = [(f, r) for f, r in report["runs"] if f[0] == entry]
        seeds = {token([identity(peer), seed]) for _, r in families for peer, seed in r["peer_seeds"]}
        def seed_order(pair):
            owner, seed = pair
            return owner["namespace"], [(p["kind"], p["name"], p["generated"] or []) for p in owner["path"]], seed
        ordered = sorted(map(json.loads, seeds), key=seed_order)
        coverage.append(dict(members_for(("available", "selected", "explored", "omitted")),
                             seeds=ordered, search=search(families, tables, ledgers[token(entry)])))
    exact(directions, rows("Direction"), [key, "projected directions"])
    exact(coverage, details["coverage"], [key, "projected coverage"])
    exact([dict(direction=dict(entry=identity(entry), peer=identity(peer)), work=paid, caps=d["caps"])
           for (entry, peer), paid in work], rows("Work"), [key, "projected work"])
    hit_projection(key, run, rows("Hit"))


def regressions(contract, parent, reframe):
    """Omit or corrupt paid evidence without changing the registered fault.6 payload."""
    from disclosure_contract import TIMEOUT, view_digest
    from operations import Mismatch

    def reject(owner, field, reason):
        row = parent(owner)
        exact(contract.owners[owner], view_digest(row), [owner, "regression parent"])
        private = row["private"]
        journal = private["journal"]
        inspection = row["response"][1]["inspection"]
        if field == "control":
            trial = journal["trial"]
            record = trial["before"]["record"]
            trial["before"] = None
            inspection["details"]["operations"][-1][1]["replay_steps"] -= len(record["steps"])
            blobs = dict(private["blobs"])
            del blobs[record["bytes"]]
            private["blobs"] = [[k, v] for k, v in blobs.items()]
        elif field == "counter":
            step = journal["trial"]["after"]["record"]["steps"][-1]
            step["key"]["state"]["machine_counters"][0][0][0] += 1
        else:
            if field == "Hit":
                point = journal["replays"][0]["terminals"][0]["point"]
                runs = journal["phases"][0]["proof"]["run"]["report"]["runs"]
                hits = [(h["event"], t["code"]) for _, r in runs for h, t, _ in r["audit"]["witnesses"]]
                event = point["event"]
                require(event and (event, "E_INVARIANT_VIOLATED") in hits, "missing joint terminal")
                ordinal = hits.index((event, "E_OBLIGATION_LEAK"))
            for view in (journal["phases"][0]["projection"], inspection):
                if field == "category":
                    view["reasons"].remove("unsupported_semantics")
                else:
                    rows = view["details"]["operations"]
                    i = [i for i, (k, _) in enumerate(rows) if k == field][ordinal if field == "Hit" else 0]
                    if field == "Hit":
                        exact("E_OBLIGATION_LEAK", rows[i][1]["code"], [owner, "joint hit"])
                    del rows[i]
        replacement = reframe(owner, row, record=False)
        exact(row, replacement, [owner, "regression roundtrip"])
        try:
            contract._validate(owner, replacement)
        except Mismatch as mismatch:
            exact([owner, *reason], mismatch.path, [owner, "regression reason", field])
        else:
            raise ValueError((owner, "accepted corrupt evidence", field))
        exact(contract.owners[owner], view_digest(parent(owner)), [owner, "unchanged regression parent"])

    reject("mutation.confirm.remove.All", "control", ["required executions", 0])
    reject("mutation.held.two.All", "counter", ["paid destination", 0, "machine_counters", 0, 0, 0])
    reject("other.boundary", "category", ["safe categories"])
    reject(TIMEOUT, "Direction", ["projected directions"])
    reject(TIMEOUT, "Hit", ["projected hits"])

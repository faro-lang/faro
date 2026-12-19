"""M10c checked operation frames, exact independent comparisons and local corruptions."""
from copy import deepcopy
import json
import re
from cases import DATA
from compare import command, frame, listing
from materialize import ROOT, digest, regular_bytes, require, unique

PREFIX = "candidate::m10c_tests::"
GROUPS = {"boundary", "paths", "solver", "parity", "properties", "coverage", "bounds", "checkout"}
ORACLE = DATA / "expected/operations/c.json"
PIN = "3fd7901fbe50158ebf90f7a5953df71de41019587572d8ff4dad94c6e27fc735"


def registry(mode):
    raw = regular_bytes(ORACLE)
    require(digest(raw) == PIN and mode in ("live", "absent"), "operation oracle")
    cases = json.loads(raw, object_pairs_hook=unique)
    primary, members = {}, {}
    for case, modes in cases.items():
        require(set(modes) == {"live", "absent"} and modes[mode], case)
        ids = []
        for item in modes[mode]:
            if set(item) == {"ref"}:
                ids.append(item["ref"])
                continue
            require(set(item) == {"id", "group", "source", "request", "expected"}, case)
            key = item["id"]
            group = item["group"]
            require(group in GROUPS and key.startswith(group + ".") and key not in primary, key)
            primary[key] = item
            ids.append(key)
        require(len(set(ids)) == len(ids), case)
        members[case] = ids
    faults = [primary.pop(key) for key in members.pop("fault.3")]
    require(len(members) == 28 and len(faults) == 4 and len(primary) == 283 and
            set(primary) == {key for ids in members.values() for key in ids}, "operation coverage")
    return primary, members, faults


class Mismatch(ValueError):
    """First exact mismatch in the typed observation tree."""

    def __init__(self, path, expected, actual):
        super().__init__(path, str(expected)[:160], str(actual)[:160])
        self.path, self.expected, self.actual = path, expected, actual


def exact(expected, actual, path):
    if type(expected) is not type(actual):
        raise Mismatch(path, expected, actual)
    if isinstance(expected, dict):
        if expected.keys() != actual.keys():
            raise Mismatch(path, sorted(expected), sorted(actual))
        for key in expected:
            exact(expected[key], actual[key], [*path, key])
    elif isinstance(expected, list):
        if len(expected) != len(actual):
            raise Mismatch(path, len(expected), len(actual))
        for i, (left, right) in enumerate(zip(expected, actual)):
            exact(left, right, [*path, i])
    elif expected != actual:
        raise Mismatch(path, expected, actual)


def validate_operations(records, mode):
    primary, members, _ = registry(mode)
    require(records.keys() == primary.keys(), "operation variants")
    for key, spec in primary.items():
        expected = {k: spec[k] for k in ("id", "source", "request", "group")}
        exact(dict(expected, actual=spec["expected"]), records[key], [key])
    return members


def checked(row, run, key):
    require(set(row) == {"test", "join", "observation", "raw"} and row["raw"].strip(), key)
    require(row["test"] == PREFIX + key.split(".")[0], ("operation test", key))
    fields = [run, row["test"], key, row["observation"], row["raw"]]
    joined = b"".join(len(b).to_bytes(8, "little") + b for b in map(str.encode, fields))
    require(digest(joined) == row["join"], ("operation join", key))
    item = json.loads(row["observation"], object_pairs_hook=unique)
    raw = row["raw"]
    if identity := item["actual"].get("identity"):
        require(identity["source_digest"] == digest(item["source"].encode()) and
                re.match(r"^[0-9a-f]{64} Full ", raw) and "Report {" in raw, ("proof raw", key))
    if item["actual"].get("validation") == "INVALID":
        require(re.match(r"^[0-9a-f]{64} Diagnostics", raw), ("validation raw", key))
    return item


def execute_operations(out, env, run, mode, commands):
    from check_m9 import check_run
    from mutations import reject
    directory = out / "operations"
    directory.mkdir(mode=0o700)
    args = ["cargo", "test", "--locked", "--offline", "-p", "faro_engine", "--features",
            "m9-stage", "--lib", "--", PREFIX]
    tests = [PREFIX + group for group in sorted(GROUPS)]
    for phase in ("list", "execute"):
        log = out / ("operations." + phase)
        options = ["--list"] if phase == "list" else []
        with log.open("xb") as stream:
            command([*args, *options], commands, cwd=ROOT, stdout=stream,
                    env=dict(env, M10_RUN=run, M10_OPERATIONS=str(directory)))
        if options:
            listing(log.read_text(), tests)
            require(not any(directory.iterdir()), "early operation evidence")
        else:
            check_run(log.read_text(), tests)
    primary, _, _ = registry(mode)
    require({p.name for p in directory.iterdir()} == primary.keys(), "operation inventory")
    records, joins = {}, {}
    for key in primary:
        row = frame(directory / key, run)
        records[key] = checked(row, run, key)
        joins[key] = {"test": row["test"], "join": row["join"], "file": "operations/" + key}
        if key == "paths.overlap":
            reject("changed raw evidence", checked, dict(row, raw=row["raw"] + "x"), run, key)
    validate_operations(records, mode)
    (out / "operations-index.json").write_text(json.dumps(joins, sort_keys=True))
    (out / "operations-commands.json").write_text(json.dumps(commands))
    return records


def challenges(records, mode):
    validate_operations(records, mode)
    primary, _, faults = registry(mode)
    results = {}
    for fault in faults:
        key = fault["source"]["record"]
        control = records[key]["actual"]
        mutant = deepcopy(control)
        path, before, replacement = fault["request"]["corrupt"]
        field, index, column = path
        row = mutant[field][index]
        owner = row[0]
        exact(before, row[column], path)
        row[column] = replacement
        for name in ("owners", "verdict"):
            exact(control[name], mutant[name], [name])
        try:
            exact(primary[key]["expected"], mutant, [])
        except Mismatch as mismatch:
            require(mismatch.path == path, ("wrong rejection", mismatch.path))
            status, = [r[1] for r in mutant["owners"] if r[0] == owner]
            reason = {"checks": "feasibility", "omissions": "reason"}[field]
            # A local rejection has no proof verdict of its own.
            observed = dict(rejected=True, at=owner, path=mismatch.path, mismatch=reason,
                            expected=mismatch.expected, actual=mismatch.actual,
                            unchanged_status=status, verdict=None)
            exact(fault["expected"], observed, [fault["id"]])
            results[fault["id"]] = dict(control=key, corruption=fault["request"],
                                        aggregate=mutant["verdict"], rejection=observed)
        else:
            raise ValueError(f"accepted corruption: {fault['id']}")
    return results

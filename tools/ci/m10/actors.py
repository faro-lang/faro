"""Checked M10d primary frames and local, post-execution challenges."""
from collections import Counter
from copy import deepcopy
import json
from cases import DATA
from compare import command, frame, listing
from materialize import ROOT, digest, regular_bytes, require, unique
from operations import Mismatch, exact

PREFIX = "candidate::m10d_tests::"
GROUPS = dict(actors=19, directions=25, isolation=40, commit=49, waits=52,
              events=27, controls=182, bounds=48)
ORACLE = DATA / "expected/operations/d.json"
PIN = "33a3198fa468676bfa2729de23c13363fb7f5c8939d56ad9a69feb9462ffe387"


def compact(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=False, separators=(",", ":"))


def registry(mode):
    raw = regular_bytes(ORACLE)
    require(digest(raw) == PIN and mode in ("live", "absent"), "actor oracle")
    cases = json.loads(raw, object_pairs_hook=unique)
    primary, members = {}, {}
    references = 0
    for case, modes in cases.items():
        require(set(modes) == {"live", "absent"} and all(modes.values()), case)
        ids = []
        owned = 0
        for item in modes[mode]:
            if set(item) == {"ref"}:
                require(case != "fault.4", case)
                references += 1
                ids.append(item["ref"])
                continue
            require(set(item) == {"id", "group", "source", "request", "expected"}, case)
            key, group = item["id"], item["group"]
            require((group == "fault" if case == "fault.4" else group in GROUPS)
                    and key.startswith(group + ".") and key not in primary, key)
            primary[key] = item
            owned += 1
            ids.append(key)
        require(owned and len(set(ids)) == len(ids), case)
        members[case] = ids
    faults = [primary.pop(key) for key in members.pop("fault.4")]
    require(len(members) == 43 and len(faults) == 6 and len(primary) == 442 and references == 511
            and Counter(x["group"] for x in primary.values()) == GROUPS
            and set(primary) == {key for ids in members.values() for key in ids}, "actor coverage")
    return primary, members, faults


def validate_actors(records, mode):
    primary, members, _ = registry(mode)
    require(records.keys() == primary.keys(), "actor variants")
    for key, spec in primary.items():
        expected = {k: spec[k] for k in ("id", "source", "request", "group")}
        exact(dict(expected, actual=spec["expected"]), records[key], [key])
        identity = records[key]["actual"]["identity"]
        require(identity["mode"] == mode and
                identity["source_digest"] == digest(compact(spec["source"]).encode()), key)
    return members


def revision(source, manifest):
    # Match the managed input framing in catalog::snapshot::Snapshot::assemble.
    data = bytearray(b"faro-source\0\x01")
    for kind, path, text in [(1, "faro.toml", manifest),
                             *((2, k, v) for k, v in sorted(source.items()))]:
        data.append(kind)
        for value in (path.encode(), text.encode()):
            data.extend(len(value).to_bytes(8, "big"))
            data.extend(value)
    return digest(data)


# Independent scheduling counts shared with the derivations in accounting.rs.
# Branch order: descriptor, timer, crash, acquire, channel, transfer, group,
# applied, writer. Follow each vector with seed assignments and typed rows.
HAND = {
    "bounds.work_plain": ([1, 0, 0, 0, 1, 0, 0, 0, 0], 1, 0),
    "bounds.work_lock": ([1, 0, 0, 1, 1, 0, 0, 0, 0], 1, 0),
    "bounds.work_crash": ([1, 0, 1, 0, 1, 0, 0, 0, 0], 1, 0),
    "bounds.work_pair": ([2, 0, 0, 0, 5, 0, 0, 0, 0], 3, 0),
    "bounds.work_timer": ([1, 4, 0, 0, 2, 0, 0, 0, 0], 1, 0),
    "waits.self": ([1, 0, 0, 2, 1, 0, 0, 0, 0], 1, 0),
    "commit.bypass": ([1, 0, 5, 2, 8, 1, 0, 0, 8], 2, 3),
    "commit.origins": ([1, 0, 3, 2, 5, 0, 0, 0, 4], 1, 0),
    "controls.step_direct_omit": ([1, 0, 0, 0, 4, 0, 0, 0, 0], 1, 0),
    "isolation.full": ([3, 0, 58, 37, 58, 0, 0, 0, 0], 5, 0),
}
HAND["bounds.solver"] = HAND["bounds.work_plain"]
HAND["commit.through"] = HAND["commit.bypass"]
for _view in ("cold", "reverse", "refreshed"):
    HAND["actors." + _view] = HAND["isolation.full"]
for _policy in ("active", "inactive", "port"):
    HAND[f"controls.debit_inline_{_policy}_debit_once_baseline"] = (
        [1, 0, 3, 0, 6, 0, 0, 2 if _policy == "active" else 3, 0], 2, 6)

EARLY_CAP = [
    [0, "root", [0, 1, 0, 1], 2, "max_states", 2, 1, [2, 2, 0, 1, 1, 0]],
    [1, "families", [0], 1, "max_states", 2, 1, [3, 3, 0, 1, 1, 0]],
    [3, "destination", [0, 0, 0, 0], 1, "max_states", 2, 1, [3, 4, 0, 1, 1, 0]],
]


def natural(n):
    return type(n) is int and n >= 0


def vector(values, size=6):
    return isinstance(values, list) and len(values) == size and all(map(natural, values))


def check_entry(key, row, actual):
    entry = row["entry"]
    path = [key, "ledger", entry]
    totals = row["totals"]
    require(set(row) == {"entry", "totals", "before", "after", "validations", "recharged",
                         "segments", "denied"} and vector(totals) and vector(row["before"])
            and isinstance(row["segments"], list), ("ledger schema", key, entry))
    exact(row["before"], row["after"], path + ["after"])
    exact(0, row["recharged"], path + ["recharged"])
    count = row["validations"]
    paid = sum(totals[1:4])
    require(natural(count) and count <= 3 * paid and
            all(n <= count * limit for n, limit in zip(row["before"], totals))
            and paid <= actual["limits"][4] and totals[5] <= actual["limits"][2],
            ("ledger limits", key, entry))

    last, branches = [0] * 6, [0] * 9
    for i, segment in enumerate(row["segments"]):
        peer, node, slot, start, finish, charges = segment
        require(isinstance(segment, list) and isinstance(peer, str) and peer
                and (node is None or natural(node))
                and (slot is None or (node is not None and natural(slot) and slot < 2))
                and vector(finish) and vector(charges, 9), ("ledger segment", key, entry, i))
        exact(last, start, path + ["segments", i, "start"])
        delta = [b - a for a, b in zip(start, finish)]
        require(min(delta) >= 0 and sum(charges) == delta[1] and charges[0] == delta[0],
                ("ledger conservation", key, entry, i))
        branches = [a + b for a, b in zip(branches, charges)]
        last = finish
    exact(last, totals, path + ["totals"])

    # This is the only denied suffix among the registered Actors proofs.
    capped = key == "directions.early_cap"
    exact(EARLY_CAP if capped else [], row["denied"], path + ["denied"])
    if capped:
        exact([3, 4, 0, 1, 1, 0], totals, path + ["cap"])
        exact(4, len(row["segments"]), path + ["segments"])
        for index, *_, at in EARLY_CAP:
            exact(at, row["segments"][index][4], path + ["segments", index, "cutoff"])

    if key == "bounds.solver" and entry == "math.parity":
        exact([0] * 5 + [actual["queries"]], totals, path + ["standalone"])
        exact([[entry, None, None, [0] * 6, totals, [0] * 9]], row["segments"], path + ["query"])
        return
    hand = HAND.get(key)
    if key == "waits.partial":
        locks, calls = {"f": (20, 13), "g": (17, 18)}[entry]
        hand = ([3, 0, 0, locks, calls, 0, 0, 0, 0], 5, 0)
    if hand:
        exact(hand[0], branches, path + ["branches"])
        exact(list(hand[1:]), [totals[3], totals[2]], path + ["seeds", "typed"])


def check_ledger(key, actual, evidence):
    lines = [line[7:] for line in evidence.splitlines() if line.startswith("ledger=")]
    actors = "work" in actual and actual["identity"]["capability"] == "Actors"
    require(len(lines) == int(actors), ("actor ledger count", key))
    if not actors:
        return
    rows = json.loads(lines[0], object_pairs_hook=unique)
    require(isinstance(rows, list), ("actor ledger array", key))
    work = actual["work"]
    names = (["math.parity", "f"] if key == "bounds.solver" else ["f"])
    if "entries" in work:
        names = [entry[0] for entry in work["entries"]]
    path = [key, "ledger"]
    exact(names, [row["entry"] for row in rows], path + ["entries"])
    for row in rows:
        check_entry(key, row, actual)
    totals = [sum(row["totals"][i] for row in rows) for i in range(6)]
    exact(actual["queries"], totals[5], path + ["queries"])
    if "entries" in work:
        exact(work["descriptors"], totals[0], path + ["descriptors"])
        for row, (_, descriptors, roots, slots) in zip(rows, work["entries"]):
            exact(descriptors, row["totals"][0], path + [row["entry"], "descriptors"])
            require(roots <= row["totals"][4] and slots <= row["totals"][3],
                    ("ledger admission", key, row["entry"]))
    else:
        for index, field in enumerate(("combinations", "typed", "seed_assignments", "states"), 1):
            exact(work[field], totals[index], path + [field])
        exact(work["total"], sum(totals[1:4]), path + ["total"])


def checked(row, run, spec, mode):
    key = spec["id"]
    require(list(row) == ["test", "join", "observation", "raw"], ("actor fields", key))
    require(row["test"] == PREFIX + spec["group"], ("actor test", key))
    fields = [run, row["test"], key, row["observation"], row["raw"]]
    joined = b"".join(len(b).to_bytes(8, "little") + b for b in map(str.encode, fields))
    require(digest(joined) == row["join"], ("actor join", key))
    # emit wraps the original, compact fixture bytes and the exact actual string.
    prefix = ('{"id":"' + key + '","group":"' + spec["group"] + '","source":'
              + compact(spec["source"]) + ',"request":' + compact(spec["request"]) + ',"actual":')
    observation = row["observation"]
    require(observation.startswith(prefix) and observation.endswith("}"), ("actor request", key))
    item = json.loads(observation, object_pairs_hook=unique)
    raw = json.loads(row["raw"], object_pairs_hook=unique)
    manifest = regular_bytes(ROOT / "learn/snippets/first-spec/faro.toml").decode().replace(
        '"0.2"', '"0.3"')
    require(raw.get("id") == key and raw.get("mode") == mode
            and raw.get("manifest") == manifest
            and raw.get("revision") == revision(spec["source"], manifest)
            and raw.get("actual_digest") == digest(observation[len(prefix):-1].encode())
            and isinstance(raw.get("evidence"), str) and raw["evidence"].strip(),
            ("actor raw", key))
    stages = {"waits.bad_key": "Binding", "commit.missing_per": "Binding",
              "waits.no_arg": "Syntax", "waits.extra": "Syntax", "actors.bad_spread": "Syntax"}
    if key in stages:
        exact(stages[key], raw.get("stage"), [key, "raw", "stage"])
    check_ledger(key, item["actual"], raw["evidence"])
    return item


def execute_actors(out, env, run, mode, commands):
    from check_m9 import check_run
    from mutations import reject
    directory = out / "actors"
    directory.mkdir(mode=0o700)
    args = ["cargo", "test", "--locked", "--offline", "-p", "faro_engine", "--features",
            "m9-stage", "--lib", "--", PREFIX]
    tests = [PREFIX + group for group in sorted(GROUPS)]
    for phase in ("list", "execute"):
        log = out / ("actors." + phase)
        options = ["--list"] if phase == "list" else []
        with log.open("xb") as stream:
            command([*args, *options], commands, cwd=ROOT, stdout=stream,
                    env=dict(env, M10_RUN=run, M10_OPERATIONS=str(directory)))
        if options:
            listing(log.read_text(), tests)
            require(not any(directory.iterdir()), "early actor evidence")
        else:
            check_run(log.read_text(), tests)
    primary, _, _ = registry(mode)
    require({p.name for p in directory.iterdir()} == primary.keys(), "actor inventory")
    records, joins = {}, {}
    for key, spec in primary.items():
        row = frame(directory / key, run)
        records[key] = checked(row, run, spec, mode)
        joins[key] = {"test": row["test"], "join": row["join"], "file": "actors/" + key}
        if key == "isolation.strict_flow":
            reject("changed actor raw", checked, dict(row, raw=row["raw"] + " "), run, spec, mode)
            reject("stale actor join", checked, row, run + "x", spec, mode)
            reject("swapped actor", checked, row, run, primary["isolation.ordinary_flow"], mode)
            reject("cross-mode actor", checked, row, run, spec, "absent" if mode == "live" else "live")
    validate_actors(records, mode)
    (out / "actors-index.json").write_text(json.dumps(joins, sort_keys=True))
    (out / "actors-commands.json").write_text(json.dumps(commands))
    return records


def challenges(records, mode):
    validate_actors(records, mode)
    primary, _, faults = registry(mode)
    results = {}
    for fault in faults:
        key = fault["source"]["record"]
        control = records[key]["actual"]
        mutant = deepcopy(control)
        path, before, replacement = fault["request"]["corrupt"]
        field, index, column = path
        row = mutant[field][index]
        owner = next(name for name, *_ in control["owners"] if name.startswith("Safety("))
        exact(before, row[column], path)
        row[column] = replacement
        for name in ("owners", "verdict"):
            exact(control[name], mutant[name], [name])
        try:
            exact(primary[key]["expected"], mutant, [])
        except Mismatch as mismatch:
            require(mismatch.path == path, ("wrong rejection", mismatch.path))
            status, = [r[1] for r in mutant["owners"] if r[0] == owner]
            reason = {"policies": "policy", "transitions": "transition", "timers": "inhibition"}[field]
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

"""Reviewed case ownership, deadline and execution groups for M10a through f."""
import json
from materialize import ROOT, digest, read, regular_bytes, require, unique

DATA = ROOT / "tools/m10"
DISCLOSURE_PIN = "0fc0b311b025018ae474c07f5454b345ea7ccc1c2dc2f6724050bce6c7022292"
SCHEDULE_PIN = "dcb60ec1b1afa110c0d66b853e65ada3920c40c88f0109c9ddbaff6828122388"
DEADLINE_PIN = "cdb2848baecdc63de751e8bcebf829e1cd43c02cc02af0bedf71cf56dacd7d18"
RUNS = {"live": ("default", "staged"), "absent": ("default", "staged"),
        "supplement": ("live", "absent", "scripts"), "benchmark": ("bench",)}
DISCLOSURE = "candidate::m10_tests::driver::registered"
PORTABLE = {DISCLOSURE, "oracle", "snapshot", "isolation", "m10_catalogs", "m10_audit", "m10_operations"}
# Each tuple lists concrete matrix rows, excluding headings, audit fields
# (which have their own two schedules) and the non-normative decision log.
MATRICES = {
    "b": [(75, 83), (154, 164), (198, 207), (258, 264), (297, 301), (311, 313),
          (378, 384), (394, 396), (520, 527), (549, 553), (565, 569), (643, 645),
          (663, 668), (982, 1018)],
    "c": [(1038, 1040), (1043, 1043), (1047, 1049)],
    "d": [(1036, 1037), (1041, 1042), (1147, 1153)],
    "e": [(888, 894), (1138, 1141)],
    "f": [(1217, 1220), (1230, 1233), (1308, 1310), (1326, 1334)],
    "g": [(1354, 1360), (1431, 1438), (1496, 1499)],
    "h": [(1261, 1267), (1417, 1419)],
}
CONTRACTS = {
    "b": [159, 160, 161, 163, 165, 296, 311, 313, 314, 315, 432, 434],
    "c": [169, 171, 172, 173, 174, 176, 180, 182, 184, 188, 190, 191, 192, 193],
    "d": [197, 199, 200, 201, 202, 204],
    "e": [210, 211, 212, 213, 215, 292, 294],
    "f": [219, 221, 222, 223, 224, 228, 230, 232, 234, 236, 238, 240],
    "g": [244, 246, 304, 305, 306, 307, 348, 350, 351, 352, 354, 356, 358, 360, 362],
    "h": [250, 252, 366, 367, 368, 369, 373, 375, 424, 466],
    "i": [256, 258, 379, 380, 381, 382, 383, 436, 438, 511, 512, 513, 514],
}
RUNNERS = {"b": "m10_audit", "c": "m10_operations", "d": "m10_operations",
           "e": "m10_operations", "f": DISCLOSURE,
           "g": "m10_catalogs", "h": "m10_fixtures", "i": "handoff"}


def deadlines(rows):
    return digest(json.dumps(sorted((r["case"], r["due"]) for r in rows)).encode())


def disclosure_oracle():
    raw = regular_bytes(DATA / "expected/operations/f.json")
    require(digest(raw) == DISCLOSURE_PIN, "disclosure oracle")
    return json.loads(raw, object_pairs_hook=unique)


def resolved(rows):
    # The original schedule remains byte-pinned, including every future deadline.
    cases = read(DATA / "expected/audit/static.json")
    require(len(cases) == 280 and set(cases) == {r["case"] for r in rows if r["due"] == "b"},
            "static registration")
    operations = read(DATA / "expected/operations/c.json")
    require(len(operations) == 29 and set(operations) == {r["case"] for r in rows if r["due"] == "c"}
            and all(set(m) == {"live", "absent"} and all(m.values()) for m in operations.values()),
            "operations registration")
    actors = read(DATA / "expected/operations/d.json")
    due = [r for r in rows if r["due"] == "d"]
    require(len(due) == len(actors) == 44 and set(actors) == {r["case"] for r in due}
            and all(r["solver"] == "both" and r["runner"] ==
                    ("mutations" if r["case"] == "fault.4" else "m10_operations") for r in due)
            and all(set(m) == {"live", "absent"} and all(m.values()) for m in actors.values()),
            "actors registration")
    effects = read(DATA / "expected/operations/e.json")
    due = [r for r in rows if r["due"] == "e"]
    require(len(due) == 99 and len(effects["fault.5"]) == 6 and
            set(effects["cases"]) | {"fault.5"} == {r["case"] for r in due} and
            all(r["solver"] == "both" and r["runner"] ==
                ("mutations" if r["case"] == "fault.5" else "m10_operations") for r in due),
            "effects registration")
    assignments = disclosure_oracle()["assignments"]
    due = [r for r in rows if r["due"] == "f"]
    require(len(due) == len(assignments) == 36 and "fault.6" in assignments
            and set(assignments) == {r["case"] for r in due}, "disclosure registration")
    for row in due:
        key = row["case"]
        require(row == assignments[key]["schedule"] and row["solver"] == "both"
                and row["runner"] == ("mutations" if key == "fault.6" else DISCLOSURE)
                and row["owner"] == {"fault": "driver", "matrix": "04", "contract": "M10f",
                                     "risk": "release"}.get(key.partition(".")[0])
                and row["expected"] == "pending/f/" + key, ("disclosure ownership", key))
    result = []
    for row in rows:
        key = row["case"]
        if row["due"] == "b":
            require(row["expected"] == "pending/b/" + key and cases[key], key)
            row = dict(row, expected="expected/audit/static.json#" + key)
        if row["due"] == "c":
            require(row["expected"] == "pending/c/" + key, key)
            row = dict(row, expected="expected/operations/c.json#" + key)
        if row["due"] == "d":
            require(row["expected"] == "pending/d/" + key, key)
            row = dict(row, expected="expected/operations/d.json#" + key)
        if row["due"] == "e":
            require(row["expected"] == "pending/e/" + key, key)
            pointer = key if key == "fault.5" else "cases/" + key
            row = dict(row, expected="expected/operations/e.json#" + pointer)
        if row["due"] == "f":
            row = dict(row, expected="expected/operations/f.json#assignments/" + key)
        result.append(row)
    return result


def frozen():
    path = DATA / "schedule.json"
    rows = read(path)
    require(digest(path.read_bytes()) == SCHEDULE_PIN and deadlines(rows) == DEADLINE_PIN,
            "unreviewed schedule or deadlines")
    return [r for r in resolved(rows) if r["due"] in ("a", "b", "c", "d", "e", "f")]


def portable_cases():
    return {r["case"] for r in frozen() if r["runner"] in PORTABLE}


def gate_cases(runner):
    return {r["case"] for r in frozen() if r["runner"] == runner}


def version_rows():
    return [(key, owner.split("::")[1], outcome)
            for key, _, owner, _, outcome in read(ROOT / "tools/faro_ref/m9_cases.json")["assertions"]
            if owner.startswith("m9_snapshot::")]


def version_line(key):
    suffix = key.split(".", 2)[2]
    if suffix in ("exact", "omitted-headers", "all-headers", "mixed-headers", "comments", "layout"):
        return 1390
    if suffix in ("missing-both", "absent-catalog", "absent-libs", "no-language", "no-std", "explicit-headers"):
        return 1391
    if suffix in ("0.1", "0.2", "0.4"):
        return 1392
    if suffix in ("std02", "std04"):
        return 1393
    if suffix.startswith(("patch", "std-patch")) or suffix in (
            "0.30", "prefix", "range", "std-trailing-zero", "std-prefix", "std-range"):
        return 1394
    if suffix.startswith(("header", "unused", "broken-body")):
        return 1396
    if suffix.endswith(("header", "header-number")):
        return 1397
    return 1395


def version_groups():
    groups = {f"matrix.{n}": [] for n in range(1390, 1398)}
    groups["snapshot.authority"] = []
    for key, owner, outcome in version_rows():
        group = f"matrix.{version_line(key)}" if owner.startswith("version_") else "snapshot.authority"
        groups[group].append([owner, key, outcome])
    require(all(groups.values()) and sum(map(len, groups.values())) == 150, "snapshot inventory")
    return groups


def trajectory_id(suffix, row):
    return "evaluation.replay" + suffix + "." + ".".join(str(id_) for id_ in row[:4])


def gates(add):
    history = read(DATA / "history.json")
    for mode, labels in RUNS.items():
        for label in labels:
            add(f"census.{mode}.{label}", "a", "producer census", "fixtures.json", label,
                ["scenario", "caller", "boundary", "bytes", "multiplicity"], "baseline." + mode,
                "absent" if mode == "absent" or label == "absent" else "live", "fixtures.json")
    for case in ("acme", "iam", "self", "webhook"):
        add("work." + case, "a", "parallel::probe::measure", case, "native",
            ["primary operations", "queries", "states", "timing", "solver", "warm baseline"],
            "performance", "live", "performance/" + case + ".json")
    add("evaluation.authoring", "a", "Trial 1", "history.json", "shipping",
        ["four bugs", "scores", "blind recall"], "historical", "live", "evaluation/authoring.json")
    for task in history["tasks"]:
        add("evaluation.oracle." + task, "a", task, "history.json", "control",
            ["oracle", "buggy", "probes"], "historical", "live", "evaluation/oracles.json")
    for suffix, turns in history["turns"].items():
        for row in turns:
            if row[4] == 1:
                add(trajectory_id(suffix, row), "a", row[0], "history.json", "replay" + suffix,
                    [t[4:] for t in turns if t[:4] == row[:4]], "historical", "live",
                    "evaluation/replay" + suffix + ".json")
    for i, record in enumerate(read(DATA / "expected/audit/determinism.json")):
        add("portable." + str(i), "a", "verify_gates", "determinism.json", "two repeats",
            [record], "portable", "live", "audit/determinism.json")


def contrasts(add, plan, spec):
    for case, values in version_groups().items():
        add(case, "a", "snapshot", "m9_cases.json", "disk and overlay", values, "snapshot",
            "both", "tools/faro_ref/m9_cases.json")
    for stage in ("b", "h"):
        for n in range(1390, 1398):
            add(f"matrix.{n}.{stage}", stage, "versions", "04", "staged selectors",
                [spec[n-1]], RUNNERS[stage])
    for stage, ranges in MATRICES.items():
        for start, end in ranges:
            for n in range(start, end + 1):
                line = spec[n-1]
                require(line.startswith(("| ", "- ")), ("matrix row", n))
                add(f"matrix.{n}", stage, "04", "docs/lang/04-faro-v0.3-syntax-spec.md",
                    line.split("|")[1].strip() if line.startswith("|") else "contract",
                    [line], RUNNERS[stage])
    for stage, numbers in CONTRACTS.items():
        for n in numbers:
            line = plan[n-1]
            require(line.strip() and not line.startswith("#"), ("plan row", n))
            key = {350: "six argument errors", 351: "unmodified handler failure",
                   352: "canonical repair", 315: "recursive primary keys"}.get(n, "contrast")
            runner = {432: "postgres", 434: "postgres", 466: "historical", 436: "portable",
                      438: "portable"}.get(n, RUNNERS[stage])
            add(f"contract.{n}", stage, "M10" + stage, "m10-standard-library-migration.plan.md",
                key, [line], runner)
    for row in read(DATA / "decisions.json")["blocked"]:
        stage = row["owner"]
        add("intent." + row["subject"].replace(" ", "-"), stage, row["subject"], "decisions.json",
            "blocked until owner review", row["alternatives"], RUNNERS[stage])
    for name in ("rotate_password", "drain_notice", "hold_id", "recursive_keys"):
        for stage in ("b", "g"):
            add(f"D4A.{name}.{stage}", stage, name, "decisions.json", "audience and identity",
                ["visibility", "caller domain", "nominal key", "FK", "physical SQL"], RUNNERS[stage])
    for site, reason in zip(("pageSecurityOps", "escalateUnrevokedFamily", "recycleProcess"),
                            ("PagerUnavailable", "RevocationCacheUnavailable", "RecycleFailed")):
        add("D3A." + site, "g", site, "decisions.json", reason,
            ["empty channel", "environment failure", "outstanding obligation", "crash", "handoff"],
            "m10_catalogs")

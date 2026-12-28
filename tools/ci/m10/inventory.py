"""Reconcile reviewed 0.2 items, immutable 04 rows and producer sites."""
import re
import posixpath
import sys
from pathlib import Path
from collections import Counter

from cases import RUNNERS, RUNS, contrasts, gates, gate_cases, portable_cases
from materialize import (M9_CASES, M9_CHECK, ROLE_PAIRS, SPEC04, git, ROOT, authenticated,
                         digest, read, regular_bytes, require)

DATA = ROOT / "tools/m10"
sys.path.insert(0, str(ROOT / "tools/faro_ref"))
import faro_strict_parse as strict

CATALOGS = {"acme-platform": 94, "faro-self": 68, "iam-showcase": 15, "webhook-showcase": 16}
SPEC = ROOT / "docs/lang/04-faro-v0.3-syntax-spec.md"
PLAN = ROOT / "docs/plans/m10-standard-library-migration.plan.md"


class Items(strict.Parser):
    def __init__(self, src):
        super().__init__(strict.lex(src))
        self.rows = []
        self.src = src

    def parse_top_entry_counted(self):
        before = self.p
        super().parse_top_entry_counted()
        start = self.t[before].start
        end = self.t[self.p - 1].end
        raw = self.src[start:end]
        owner = self.src[self.declaration:end].strip().splitlines()[0]
        self.rows.append(dict(ordinal=len(self.rows), owner=owner, kind=self.kind,
                              span=[len(self.src[:i].encode()) for i in [start, end]],
                              sha256=digest(raw.encode())))

    def TopEntryTail(self):
        self.declaration = self.pk().start
        self.kind = self.pk().val
        return super().TopEntryTail()


def items(mirror=None):
    mirror = mirror or authenticated()
    result = {}
    totals = Counter()
    for row in mirror.rows:
        case = row["case"]
        if case not in CATALOGS:
            continue
        path = row["source"]
        src = mirror.cases[case][row["path"]].decode()
        rows = []
        if path.endswith(".faro"):
            parser = Items(src)
            parser.File()
            rows = parser.rows
            require(strict.parse_file_src(src, require_namespace=True) ==
                    (len(rows), len(rows), [], []), path)
            totals[case] += len(rows)
        else:
            rows.append(dict(ordinal=0, owner=case, kind=Path(path).suffix[1:],
                             span=[0, len(src.encode())], sha256=row["sha256"]))
        for entry in rows:
            key = row["id"] + "." + str(entry["ordinal"])
            entry.update(raw_id=key, targets=["g." + key], disposition="staged positive",
                         consumers=["catalog", "check", "prove", "sensitivity", "ddl"]
                         if path.endswith(".faro") else ["bindings" if path.endswith("yaml")
                                                         else "load"])
        result[path] = dict(case=case, source_sha256=row["sha256"], rows=rows)
    require(totals == CATALOGS and len(result) == 22, totals)
    return result


def fields():
    registry = read(ROOT / "tools/faro_ref/m9_fields.json")
    spec = SPEC.read_text().splitlines()
    result = {}
    for line in PLAN.read_text().splitlines():
        match = re.match(r"^\| (\d+)–(\d+) \| ([b-e]) · (.*?) \| (.*) \|$", line)
        if not match:
            continue
        start, end, due, owner, contrast = match.groups()
        for n in range(int(start), int(end) + 1):
            key = f"field-{n}"
            require(key not in result, key)
            row = registry[key]
            require(row["target_field"] in spec[n - 1], key)
            result[key] = dict(spec=spec[n - 1], heading=row["heading"], due=due,
                               owner=owner, contrast=contrast, placement=row["placement"])
    require(result.keys() == registry.keys() and len(result) == 123, "field IDs")
    return result


# Byte ranges are in the immutable input, before Rust string unescaping or
# formatting. Capture separately records the actual rendered producer values.
TOKENS = re.compile(rb"(?P<fence>```(?:faro|toml|opline)[^\n]*)"
                    rb"|(?P<builder>\b(?:parse_file|parse_document|parse_opline|parse_manifest(?:_str)?|parse_operation(?:_at)?|format_source|synthetic|standalone|handle_message|handle_line|"
                    rb"from_sources|load|with_changes|format_file|parse_line|lex|write_all|"
                    rb"format!|include_str!|push_str|write_text|write_bytes|Command::new|"
                    rb"subprocess.run|run_cmd|run_faro|run|fs::write|what_if)\s*\()"
                    rb"|(?P<header>faro 0\.[23]|\[catalog\]|\[libs\]|namespace [A-Za-z])"
                    rb'|(?P<operation>(?<=")(?:(?:set|del|add) [^"\n]+)|\b(?:add|set|del) [A-Za-z_]+::)'
                    rb"|(?P<library>std::(?:patterns|props|http|bus)::\w+)")
OWNER = re.compile(rb"(?m)^[ \t]*(?:(?:pub(?:\(\w+\))? )?(?:fn|def|const|class) (\w+)|"
                   rb"#+ ([^\n]+))")


SHIPPING = {
    36: ("shipping_syntax", "accept"), 37: ("shipping_syntax", "reject"),
    38: ("shipping_syntax", "reject"), 39: ("shipping_syntax", "reject"),
    40: ("shipping_syntax", "accept"), 47: ("shipping_format", "accept"),
    48: ("shipping_format", "reject"),
}


def producers(files, sources):
    result = {}
    for path in sorted(files):
        if path not in sources and not path.endswith((".rs", ".py", ".md", ".mdx", ".sh", ".faro", ".toml", ".ts",
                              ".mjs", ".js", ".cs", ".kt", ".json", ".yaml")):
            continue
        data = sources[path] if path in sources else regular_bytes(ROOT / path)
        rows = []
        owners = iter(OWNER.finditer(data))
        pending = next(owners, None)
        owner = path
        for match in TOKENS.finditer(data):
            while pending and pending.start() <= match.start():
                owner = (pending.group(1) or pending.group(2)).decode()
                pending = next(owners, None)
            rows.append([len(rows), match.start(), match.end(), match.lastgroup, owner])
        if rows or path in sources:
            if path in sources and not path.startswith("examples/"):
                disposition, consumer = "retained history", "h"
                if path.startswith(("learn/snippets/", "tools/v01_eval/authoring/specs/")):
                    disposition = "staged positive"
                if path.startswith("crates/faro_cli/"):
                    disposition = "production switch"
                if path.endswith("m9_shipping.rs"):
                    disposition = "split"
                if "/guide/" in path or "/benches/" in path or path.endswith("verify_gates.py"):
                    disposition = "staged positive"
            elif path.startswith("examples/"):
                disposition, consumer = "staged positive", "g"
            elif path.startswith(("tools/ci/", "tools/faro_ref/", "docs/lang/03", "docs/lang/04")):
                disposition, consumer = "retained history", "syntax and gate controls"
            elif path.startswith("editors/"):
                disposition, consumer = "production switch", "M11 editor adapters"
            else:
                disposition, consumer = "retained history", "archived examples or documentation"
            result[path] = dict(sha256=digest(data), occurrences=rows, disposition=disposition,
                                consumer=consumer)
    return result

def schedule(mirror=None):
    mirror = mirror or authenticated()
    rows = []

    def add(key, due, owner, source, variant, assertions, runner, solver="both", expected=None):
        rows.append(dict(case=key, due=due, owner=owner, source=source, variant=variant,
                         assertions=assertions, runner=runner, solver=solver,
                         expected=expected or (("catalogs/" + key + ".json" if runner == "m10_catalogs"
                                   else "audit/" + key + ".json") if due == "a"
                                   else f"pending/{due}/{key}")))

    for name, count in CATALOGS.items():
        add(name, "a", "shipping", f"examples/{name}", "0.2",
            ["items", count, "origins", "expanded", "claims", "mutants", "sql", "assumptions"],
            "m10_catalogs")
    add("discovery", "a", "pool", "first-spec", "0.2",
        ["zero", "one", "many", "relative", "containment", "truncated"], "m10_catalogs")
    add("oracles", "a", "syntax", "m9_cases", "shipping + staged", [240, "paired"], "oracle")
    add("isolation", "a", "cli", "m9_shipping", "default + unified",
        ["banner", "shipping_syntax", "shipping_format", "mcp_schema"], "isolation")
    for key, row in fields().items():
        add(key, "b", "library", "fields.json", "static",
            ["target", "binding", "omission", "wrong value", "wrong placement",
             "companion", "reference", "alias", "visibility", row["placement"]], "m10_audit")
        add(key + ".operation", row["due"], row["owner"], "fields.json", "operational",
            [row["spec"], row["contrast"]], "m10_operations")
    for name, source in items(mirror).items():
        for item in source["rows"]:
            add("g." + item["raw_id"], "g", source["case"], name, "migration",
                [item["owner"], item["sha256"]], "m10_catalogs")
    for row in mirror.rows:
        if row["group"] != "examples":
            add("fixture." + row["id"], "h", row["group"], row["source"], "migration",
                [row["sha256"]], "m10_fixtures")
    cases = read(ROOT / "tools/faro_ref/m9_cases.json")
    for key, _, owner, _, outcome in cases["assertions"]:
        if owner.startswith("m9_oracle::"):
            add("syntax." + key, "h", owner, "m9_cases.json", "legacy", [outcome], "m10_fixtures")
    contrasts(add, PLAN.read_text().splitlines(), SPEC.read_text().splitlines())
    gates(add)
    for line, (scenario, outcome) in SHIPPING.items():
        add(f"fixture.s0042.{line}", "h", scenario, "crates/faro_cli/tests/m9_shipping.rs",
            outcome, ["0.2 isolation", "preserve explicit parser outcome", outcome], "m10_fixtures")
    issues = ROOT / "docs/roadmap/known-issues-later.md"
    for i, due in enumerate("bdefff", 11):
        add(f"risk.{i}", due, "release", str(issues.relative_to(ROOT)), "contrast",
            [issues.read_text().splitlines()[i - 1]], RUNNERS[due])
    controls = 0
    pairs = 0
    for i, line in enumerate(PLAN.read_text().splitlines(), 1):
        if 325 <= i <= 346:
            name, clause, mutant = [x.strip() for x in line.split("|")[1:4]]
            entries, trigger = clause.split(" / ")
            controls += 1
            for entry in entries.split(","):
                add("parent." + name + "." + entry, "g", name, "items.json", entry,
                    [trigger, "parent"], "m10_catalogs")
                pairs += 1
            for variant in ["positive", "mutant"]:
                add(variant + "." + name, "g", name, "items.json", variant,
                    [trigger, mutant], "m10_catalogs")
    require((controls, pairs) == (22, 30), "invariant inventory")
    for i, line in enumerate(PLAN.read_text().splitlines(), 1):
        match = re.match(r"^\| (\d) · ([a-i])[^|]*\| (.*) \| (.*) \|$", line)
        if match:
            n, due, injection, detection = match.groups()
            add("fault." + n, due, "driver", PLAN.name, injection, [detection], "mutations",
                expected="decisions.json#fault.1" if n == "1" else None)
            if n == "8":
                add("fault.8.i", "i", "driver", PLAN.name, injection, [detection], "mutations")
    require(len({r["case"] for r in rows}) == len(rows), "duplicate case")
    return sorted(rows, key=lambda row: row["case"])


def base_files():
    from baseline import BASE
    files = git(ROOT, "ls-tree", "-r", "--name-only", BASE).decode().splitlines()
    # These are mutable handoff notes. They cannot supply a runnable fixture.
    return sorted(set(files) - {"docs/roadmap/progress.md", "docs/roadmap/roadmap.md"})


def exclusion(path, row, token):
    """Reviewed exclusions are pinned per ordinal and exact source hash in fixtures.json."""
    if path.startswith("tools/v01_eval/ab/"):
        return "frozen evaluation prompt, task or trajectory checked in history.json"
    if path.startswith("tools/v01_eval/authoring/"):
        return "blind input or historical authoring report checked in history.json"
    if path.startswith(("docs/lang/03", "docs/lang/04", "tools/faro_ref/")):
        return "oracle definition or excerpt, rendered separately by registered M9 corpus ID"
    if path.startswith(("docs/", "learn/src/", "README")):
        return "documentation outside the executable snippet and oracle lists"
    if path.startswith("editors/"):
        return "M11 editor grammar fixture, outside engine test binaries"
    if path.endswith(".yaml"):
        return "binding metadata, not language source"
    if path.startswith("examples/"):
        return "catalog metadata checked by item and sidecar hash"
    if "/benches/m9" in path:
        return "synthetic M9 benchmark, separate R performance workload"
    if path.startswith("tools/v01_eval/"):
        return "historical scorer or prompt-construction helper, covered by history.json"
    if path.endswith((".py", ".sh")):
        return "script support, not a registered command invocation"
    if path.endswith(".rs"):
        if token.startswith((b"format!", b"push_str", b"write_all", b"fs::write", b"include_str")):
            return "intermediate or output construction, not a separate parser or command entry"
        if row[3] in ("library", "header", "operation", "fence"):
            return "literal fragment, not a separate parser entry"
        if row[3] == "builder":
            if token == b"load(" and row[4] != "load":
                return "support read, not an observed catalog or snapshot loader"
            if token in (b"run(", b"what_if("):
                return "invocation or declaration, actual argv and variant builders captured separately"
            if token == b"Command::new(":
                return "process construction, argv captured at the argument builder for registered CLI scenarios"
            return "parser, formatter or loader implementation outside the outermost tracked caller"
    raise ValueError(f"unclassified producer: {path} {row}")


def register(files, observations, mirror):
    """Reference exact groups of (boundary, logical scenario, caller) within the frozen runs."""
    from collections import defaultdict
    groups = sorted({tuple(r[:3]) for runs in observations.values()
                     for records in runs.values() for r in records})
    numbers = {group: n for n, group in enumerate(groups)}
    calls, payloads = defaultdict(set), defaultdict(set)
    for runs in observations.values():
        for rows in runs.values():
            for site, scenario, caller, _, sha, _ in rows:
                n = numbers[site, scenario, caller]
                path, line, *_ = caller.split(":")
                calls[posixpath.normpath(path), int(line)].add(n)
                payloads[sha].add(n)

    sources = mirror.sources()
    # Independent byte checks on bindings where the public entry differs from
    # the literal's owner. Only the exact registered table is interpreted.
    table = sources["crates/faro_syntax/tests/m9_syntax.rs"]
    body = table.split(b"const OPERATIONS:", 1)[1].split(b"];\n", 1)[0]
    operations = re.findall(rb'\(\s*"[^"]+",\s*"([^"]+)"', body)
    require(len(operations) == 16, "indexed operations")
    operands = {}
    for i, operation in enumerate(operations, 7):
        sha = digest(i.to_bytes(8, "little") + operation)
        links = {n for n in payloads[sha] if groups[n][1] == "operations"
                 and groups[n][0].endswith(":parse_operation_at")}
        require(links, ("missing operation or index", i))
        operands[operation] = links
    for name in ("alpha_svc", "beta_svc"):
        text = f'[catalog]\nname = "{name}"\nfaro = "0.2"\nroot = ".faro"\n\n[libs]\nstd = "0.2"\n'
        require(any(groups[n][1] == "catalogs_budget_and_line_json_parity"
                    and groups[n][0].endswith(":parse_manifest")
                    for n in payloads[digest(text.encode())]), ("unobserved manifest", name))
    records = producers(files, sources)
    ids = {row["source"]: row["id"] for row in mirror.rows}
    catalogs = items(mirror)
    for path, evidence in records.items():
        key = ids.get(path, digest(path.encode())[:16])
        targets = []
        if path in catalogs:
            targets = [target for item in catalogs[path]["rows"] for target in item["targets"]]
        elif path in ids:
            targets = ["fixture." + key]
        elif evidence["disposition"] == "production switch":
            targets = ["contract.379"]
        evidence.update(id=key, targets=targets)
        data = sources[path] if path in sources else regular_bytes(ROOT / path)
        for row in evidence["occurrences"]:
            _, start, end, kind, owner = row
            token = data[start:end]
            line = data.count(b"\n", 0, start) + 1
            links = calls[path, line]
            disposition = evidence["disposition"]
            if path in catalogs or path.endswith(".faro") or path.endswith("faro.toml"):
                links = payloads[evidence["sha256"]]
            if path.endswith("/guide/content.rs") and owner.startswith("EXAMPLE_"):
                site = {"EXAMPLE_MANIFEST": "parse_manifest", "EXAMPLE_FARO_SOURCE": "parse_file",
                        "EXAMPLE_OPLINES": "parse_line"}[owner]
                links = {n for n, (boundary, name, _) in enumerate(groups)
                         if name == "guide_example_parses_formats_idempotently_and_proves_vacuity_clean"
                         and boundary.endswith(":" + site)}
                require(links, owner)
            if path.endswith("guide_and_pool.rs") and owner == "write_clean_catalog" and line <= 39:
                links = {n for n, (boundary, name, _) in enumerate(groups)
                         if name == "catalogs_budget_and_line_json_parity"
                         and boundary.endswith(":parse_manifest")}
                require(links, owner)
            if path.endswith("m9_syntax.rs") and owner == "OPERATIONS" and token in operands:
                links = operands[token]
            split = None
            if key == "s0042":
                number = 47 if line == 46 else line
                if number in SHIPPING:
                    scenario, outcome = SHIPPING[number]
                    links = {n for n in calls[path, number] if groups[n][1] == scenario}
                    require(links, (scenario, number))
                    split = f"fixture.{key}.{number}"
                    if split not in targets:
                        targets.append(split)
                    disposition = "paired rejection" if outcome == "reject" else "staged positive"
                else:
                    disposition = "production switch"
            if path.endswith("m9_syntax.rs") and token.startswith(b"parse_operation_at"):
                require(any(groups[n][0].endswith(":parse_operation_at") for n in links),
                        "missing authored operand")
            row.append(dict(links=sorted(links), exclusion=None if links else exclusion(path, row, token),
                            disposition=disposition, split=split))
    return records, groups


def unclassified(records):
    return sum(bool(info["links"]) == bool(info["exclusion"]) or not info["disposition"]
               for source in records.values() for *_, info in source["occurrences"])


def validate_targets(records, rows):
    expected = {r["case"] for r in rows if r["case"].startswith(("fixture.", "g."))}
    known = {r["case"] for r in rows}
    linked = {target for source in records.values() for target in source["targets"]}
    require(linked <= known and (linked & expected) == expected,
            ("orphan fixture target", sorted(linked - known), sorted(expected - linked)))


def capture_digest(rows):
    import json
    return digest(json.dumps(rows, separators=(",", ":")).encode())


def check_observations(mode, label, rows):
    pins = read(DATA / "decisions.json")["census"]
    require(rows and all(len(r) == 6 and r[5] > 0 and len(r[4]) == 64 for r in rows),
            "capture inventory")
    require(capture_digest(rows) == pins[mode][label], ("changed observations", mode, label))


def project_spec(record, historical, active):
    """Retain the original fixture and classify the active occurrences separately."""
    require(record["id"] == "s0405" and record["targets"] == ["fixture.s0405"]
            and len(record["occurrences"]) == 97 and record["sha256"] == digest(historical)
            and (digest(historical), digest(active)) == ROLE_PAIRS[SPEC04], "04 register")
    projection = producers([SPEC04], {SPEC04: active})[SPEC04]
    for ordinal, (old, new) in enumerate(zip(record["occurrences"], projection["occurrences"],
                                            strict=True)):
        index, start, end, kind, owner, classification = old
        shift = 1439 if ordinal >= 8 else 0
        require(index == ordinal and new == [ordinal, start+shift, end+shift, kind, owner],
                "04 ordinal or range")
        token = active[new[1]:new[2]]
        info = dict(links=[], exclusion=exclusion(SPEC04, new, token),
                    disposition=projection["disposition"], split=None)
        require(token == historical[start:end] and classification == info, "04 classification")
        new.append(info)
    return projection


def active_projection(manifest, mirror):
    raw = regular_bytes(DATA / "fixtures.json")
    require(manifest == read(DATA / "fixtures.json"), "fixture inventory")
    for path, key, count in ((M9_CASES, "d3d662a76899807e", 175), (M9_CHECK, "16abbdb417fcdc93", 16)):
        record = manifest["static"][path]
        old, new = ROLE_PAIRS[path]
        require(record["id"] == key and record["sha256"] == new and len(record["occurrences"]) == count
                and digest(regular_bytes(ROOT / path)) == new and raw.count(new.encode()) == 1,
                "live M9 registration")
        raw = raw.replace(new.encode(), old.encode())
    require(digest(raw) == "e3f4f7fb7df13d950e67756bb5f2da2e15b36eab60eb47b0da7aa4f5fc1be191",
            "historical fixture manifest")
    return project_spec(manifest["static"][SPEC04], mirror.sources()[SPEC04], regular_bytes(SPEC))


def verify_register(manifest, mirror=None, rows=None):
    from baseline import BASE
    from paths import PATH_SITES
    mirror = mirror or authenticated()
    require(manifest["input_revision"] == BASE and manifest["path_slots"] == PATH_SITES, "revision")
    require(set(manifest["runs"]) == set(RUNS), "capture modes")
    for mode, labels in RUNS.items():
        require(set(manifest["runs"][mode]) == set(labels), "capture scenarios")
        for label in labels:
            check_observations(mode, label, manifest["runs"][mode][label])
    require(manifest["runs"]["live"] == manifest["runs"]["absent"], "producer drift")
    for label, count in (("default", 269), ("staged", 1486)):
        require(len(manifest["listings"][label]) == count, label)
    observed = manifest["runs"]["benchmark"]["bench"]
    expected = manifest["benchmark_requests"]
    require(len(expected) == 8 and {digest(k.encode()): v for k, v in expected.items()} ==
            {sha: count for site, _, _, _, sha, count in observed
             if site.endswith(":run_what_if_session")}, "four impact/prove pairs")
    records, groups = register(base_files(), manifest["runs"], mirror)
    require(manifest["unclassified"] == unclassified(manifest["static"]) == 0,
            "unclassified producer")
    validate_targets(manifest["static"], rows or schedule(mirror))
    require(manifest["static"] == records and manifest["groups"] == list(map(list, groups)),
            "producer classification or observation drift")
    return active_projection(manifest, mirror)

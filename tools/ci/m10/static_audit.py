"""Static M10b. Join checked private assertions to fresh scoped views and parser results."""
from fnmatch import fnmatchcase
import json
from functools import lru_cache
from static_contract import errors, sites, warnings, stage
import subprocess
import re
from cases import DATA, frozen, version_groups
from compare import command, frame, listing
from inventory import CATALOGS, strict
from materialize import ROOT, authenticated, digest, read, require, unique

AUDIENCE = ("settlement_receipt", "iam_private_signatures", "orders_private_target", "recursive_primary_keys",
            "nominal_argument_evidence", "nominal_result_evidence", "scoped_key_owners")
PROJECTIONS = ("hold_contract", "iam_schema", "postgres", "typed_checklist_and_conformance")
CONTRASTS = ("nested_keys", "caps", "contextual_roots", "source_edges", "arguments", "placements", "policies", "invalid_policies", "narrowing", "syntax", "schema", "ownership")
TESTS = ["candidate::m10_tests::" + name for name in [
    "constructors", "routes_and_bounds", *("contrasts::" + k for k in CONTRASTS),
    *("projections::" + k for k in PROJECTIONS)]]
PROBES = """
event event-missing event-lock input input-missing input-source payload-qualified input-qualified
payload-exposed input-exposed over-limit bridge-absent bridge-matching bridge-unrelated bridge-spread
no-type braces no-equals retired-message spliced-call lock-empty lock-two scope-call scope-lock non-lock scope-port tx-pure
absolute simple default changed explicit private-store default-grant private-alias no-grant
empty-grant duplicate equal-duplicate renamed-field unused-zero unused-default unused-five
unused-seventeen forward forward-zero narrow two reverse missing repeat unknown positional
path sum wrong-bool wrong-int below above bad-default empty-prefix nested-set misplaced-visibility
misplaced-decorator empty-group suffix dotted list-spread ordinary-call two-prefixes list-call
local-call concurrency-call empty-retry empty-flow repeat-section bad-tag auto-uuid null-pk bad-pk
duplicate-pk unknown-fk fk-arity bad-fk-column deferrable-field deferrable-unique unique-value
table-cycle table-deferred column-deferred identity default-writers wrong-writer pure-write
guarded guarded-spread scope scope-spread scope-default async-ack unrelated-ack one-edge reverse-edge
""".split()
PROBES += [f"cap-{n}-{mode}-{label}" for n in (797, 859) for mode in ("inline", "fixed", "parameter")
           for label in ("zero", "one", "two", "three", "max", "overflow")]
PROBES += [f"nested-{kind}-{result}{ok}" for kind in ("extern", "compare", "unwrap")
           for result in ("true", "false") for ok in ("", "-ok")]
GENERATED = ('Identity { namespace: "App", path: [Member { kind: "Generator", name: "Topic", '
             'generated: None }, Member { kind: "Top(Obligation)", name: "Pending", '
             'generated: Some(("std::bus::message", "0.3", "Pending")) }] }')
AUTHORED = ('Identity { namespace: "App::Topic", path: [Member { kind: "Top(Obligation)", '
            'name: "Pending", generated: None }] }')


def interfaces():
    """Pin each public/subtree entry to the complete historical container, including nested types."""
    mirror = authenticated()
    inventory = read(DATA / "items.json")
    from audience import Signatures, complete
    records, parsers = {}, []
    for entry in mirror.rows:
        case, path = entry["case"], entry["source"]
        if case not in CATALOGS or not path.endswith(".faro"):
            continue
        text = mirror.cases[case][entry["path"]].decode()
        parsers.append((case, Signatures(text, path)))
        for token in strict.lex(text):
            if token.val != "pub":
                continue
            start = len(text[:token.start].encode())
            owner, = [r for r in inventory[path]["rows"] if r["span"][0] <= start < r["span"][1]]
            line = text[token.start:].splitlines()[0]
            disposition = "preserve"
            if line.startswith(("pub port rotate_password(", "pub port drain_notice(")):
                disposition = "isolated opaque user Id, verify all callers in g"
            elif line.startswith("pub schema orders "):
                disposition = "isolated hold Id + immediate FK, blocked order_id recursive public PK"
            elif line.startswith(("pub schema payments ", "pub schema reconciliation_outbox ")):
                disposition = "blocked recursive public PK, private dedicated type narrows audience"
            elif line.startswith("pub @"):
                disposition = "preserve generated signature and audience"
            key = owner["raw_id"] + "@" + str(start)
            require(key not in records, key)
            records[key] = dict(case=case, path=path, declaration=line, container=owner["sha256"],
                                disposition=disposition)
    require(set(CATALOGS) == {r["case"] for r in records.values()}, "audience inventory")
    return complete(records, parsers)


@lru_cache(maxsize=1)
def registry():
    """Use only the frozen builder contracts. Old observations cannot satisfy a new ID."""
    fields = read(ROOT / "tools/faro_ref/m9_fields.json")
    controls = read(ROOT / "tools/faro_ref/m9_cases.json")["assertions"]
    pairs = [("b.probe." + k, None) for k in PROBES]
    for key, _, test, group, outcome in controls:
        suite, owner = test.split("::", 1)
        label = key.split(".", 2)[2]
        if suite in ("m9_destinations", "m9_hooks"):
            name = "b." + group + "." + label
            if group.startswith("field-"):
                row = fields[group]
                outcome = row[label]
                n = int(group[6:])
                if label == "inline" and n in (705, 906, 929, 944):
                    pairs.extend([(f"b.{group}.parallel", "accept"),
                                  (f"b.{group}.same-display", "accept"),
                                  (f"b.{group}.private-owner", "E_VISIBILITY_VIOLATION"),
                                  (f"b.{group}.duplicate-owner", "E_DUPLICATE_NAME")])
                if label == "inline" and (n in (703, 709) or 904 <= n <= 911 or 915 <= n <= 917
                                          or 929 <= n <= 935 or 944 <= n <= 950 or 958 <= n <= 962):
                    pairs.append((f"b.{group}.transport", "E_PARSE"))
                if label == "invalid" and row["placement"] == "shareable":
                    pairs.append((name + "-spread", row["invalid_spread"]))
                    pairs.append(("b." + group + ".repeated", "E_DUPLICATE_ATTR"))
                    for suffix, code in (("wrong-target", "E_ATTR_TARGET"),
                                         ("hidden", "E_VISIBILITY_VIOLATION"),
                                         ("missing", "E_UNRESOLVED_SYMBOL")):
                        pairs.append((f"b.{group}.{suffix}", code))
            if group == "properties" or (group.startswith("field-") and 944 <= int(group[6:]) <= 950):
                pairs.append((name + "-trigger", outcome))
            pairs.append((name, outcome))
        elif suite == "m9_binding":
            pairs.append(("b.bind." + key, outcome))
        elif suite == "m9_preflight" and owner != "exports":
            pairs.append(("b.graph." + key, outcome))
        elif suite == "m9_expansion" and owner in ("forward", "collisions", "origins"):
            pairs.append(("b.expand." + key, outcome))
        elif suite == "m9_contexts" and (owner in ("billing", "imports", "retry", "static", "generated")
                                        or group.startswith("field-") or owner.endswith(("_inline", "_spread"))):
            if group.startswith("field-"):
                row = fields[group]
                outcome = row["inline" if label == "effective" else "omitted"]
                if label == "effective" and row["placement"] == "shareable":
                    pairs.append(("b.context." + key + "-spread", row["spread"]))
                    if re.search(r": (?:true|[0-9][0-9_]*)$", row["item"]):
                        for form in ("defaulted", "explicit"):
                            pairs.append((f"b.context.{key}-{form}", row["spread"]))
            pairs.append(("b.context." + key, outcome))
    return {k: errors(k, outcome, fields) for k, outcome in unique(pairs).items()}


@lru_cache(maxsize=1)
def stages():
    fields = read(ROOT / "tools/faro_ref/m9_fields.json")
    return {name: stage(name, expected, fields) for name, expected in registry().items()}


def fingerprint(row):
    return digest(json.dumps(row, sort_keys=True, ensure_ascii=False).encode())


def inspect(name, report, outcome):
    src = {k[7:]: s for k, s in report.items() if k.startswith("source/")}
    require(src and len(report) == len(src) + 4, name)
    status = report["status"]
    require(status == stages()[name], ("wrong stage", name))
    codes = report["diagnostics"].split(",") if report["diagnostics"] else []
    rejected = any(c.startswith("E_") for c in codes)
    require(rejected == (status != "Checked"), name)
    require(codes == (outcome or warnings(name, src)), ("ordered diagnostics", name))
    sites(name, src, report["Full"], codes)
    if name == "b.field-705.same-display":
        from field_sites import identity
        for owner in (identity("App", "Generator:Paid/@Obligation:Pending"),
                      identity("App::Paid", "Obligation:Pending")):
            require(report["Full"].count("target: " + owner) == 1, "aliased webhook owner")
    if name == "b.owners.aliases":
        for owner in (GENERATED, AUTHORED):
            require(report["Full"].count("target: " + owner) == 1, "aliased owner")
    for scope in ("Full", "Public"):
        prefix = f'Inspection {{ synthetic_versions: true, versions: ("0.3", "0.3"), scope: {scope}, '
        require(report[scope].startswith(prefix) and 'proof: "not checked"' in report[scope], name)
    rust = "Invalid(Some(" + status + "))" if rejected else status
    require("selection: All, status: " + rust + "," in report["Full"], name)
    parsed = {}
    for path, source in src.items():
        valid, total, lex, errors = strict.parse_file_src(source, require_namespace=True, authored=True)
        parsed[path] = [valid, total, len(lex), len(errors), digest(source.encode())]
    require(any(v[2] or v[3] for v in parsed.values()) == (status == "Syntax"), ("parser", name))
    return dict(status=status, diagnostics=codes, files=parsed, Full=digest(report["Full"].encode()),
                Public=digest(report["Public"].encode()))


def validate(name, row):
    if name.startswith(("b.message-inline.", "b.message-spread.", "b.step-inline.", "b.step-spread.",
                        "b.transaction-inline.", "b.transaction-spread.", "b.lock-inline.", "b.lock-spread.")):
        count = name.rsplit(".", 1)[1]
        bad = count in ("0", "256") or (count in ("17", "255") and name.startswith("b.message"))
        stage = "Expansion" if "-spread." in name and count in ("0", "256") else "Destination"
        require(row["status"] == (stage if bad else "Checked"), name)
        if bad:
            require(row["diagnostics"] == ["E_ATTR_RANGE"], name)


def field_faults(folder, run):
    from field_sites import identity, location
    from mutations import reject
    from static_contract import SITE

    def change(label, suffix, mutate):
        key = "b.field-" + suffix
        real = frame(folder / key, run)
        want = registry()[key]
        inspect(key, real, want)
        text = real["Full"]
        src = {k[7:]: value for k, value in real.items() if k.startswith("source/")}
        drift = mutate(text, src)
        require(text != drift, label)
        return reject(label, inspect, key, dict(real, Full=drift), want)

    def substitute(path, word):
        def replace(full, src):
            token = src[path].encode().index(word.encode())
            primary = SITE.search(full, full.index("Diagnostic {"))
            return full.replace(primary[0], location(src, (path, token, token + len(word))))
        return replace

    def lose_first(full, _):
        first, later = SITE.finditer(full, full.index("Diagnostic {"))
        return full.replace(first[0], later[0]).replace("related: [" + later[0] + "]", "related: []")

    def exchange(full, _):
        start = full.index("producers: [[") + len("producers: [")
        stop = full.index("]], restricted:", start) + 1
        left, right = full[start:stop].split("], [Origin {")
        return full[:start] + "[Origin {" + right + ", " + left + "]" + full[stop:]

    generated = identity("App", "Generator:Paid/@Obligation:Pending")
    authored = identity("App::Paid", "Obligation:Pending")
    return [
        change("wrong receiver occurrence", "705.wrong-target", substitute("app.faro", "...probe")),
        change("hidden path to alias", "705.hidden", substitute("viewer.faro", "alias")),
        change("dropped first declaration", "705.duplicate-owner", lose_first),
        change("dropped producer", "705.repeated",
               lambda full, _: re.sub(r"producers: \[\[.*?\], \[Origin", "producers: [[Origin", full, count=1)),
        change("reordered spread paths", "705.repeated", exchange),
        change("wrong receiver owner", "705.repeated",
               lambda full, _: full.replace('name: "Paid"', 'name: "Other"', 1)),
        change("collapsed webhook pending", "705.same-display",
               lambda full, _: full.replace("target: " + generated, "target: " + authored, 1)),
    ]


def challenges(folder, run):
    from mutations import reject
    name = "b.owners.aliases"
    actual = frame(folder / name, run)
    inspect(name, actual, [])
    changed = actual["Full"].replace("target: " + GENERATED, "target: " + AUTHORED)
    require(changed != actual["Full"], name)
    rejected = [reject("aliased generated owner", inspect, name, dict(actual, Full=changed), [])]
    name = "b.probe.duplicate"
    original = frame(folder / name, run)
    want = ["E_DUPLICATE_ATTR"]
    inspect(name, original, want)
    for label, codes in [("dropped diagnostic", ""), ("extra diagnostic", ",".join(want * 2))]:
        rejected.append(reject(label, inspect, name, dict(original, diagnostics=codes), want))
    from static_contract import SITE
    full = original["Full"]
    site = SITE.search(full, full.index("Diagnostic {"))
    shifted = site[0].replace("start: " + site[2], "start: " + str(int(site[2]) + 1)).replace(
        "character: " + site[5], "character: " + str(int(site[5]) + 1), 1)
    drift = full.replace(site[0], shifted)
    require(drift != full, name)
    rejected.append(reject("symmetric primary drift", inspect, name, dict(original, Full=drift), want))
    name = "b.probe.narrow"
    actual = frame(folder / name, run)
    want = registry()[name]
    inspect(name, actual, want)
    full = actual["Full"]
    start = full.index("Diagnostic {")
    first, second, third, *_ = SITE.finditer(full, start)
    head = full.index("producers: [[Origin {", start) + len("producers: [[")
    after = full.index("}, Origin {", head) + 3
    for label, drift in [
            ("coherent token drift", full.replace(first[0], second[0])),
            ("swapped related sites", full[:second.start()] + third[0] + full[second.end():third.start()]
             + second[0] + full[third.end():]),
            ("dropped receiver", full[:head] + full[after:]),
            ("reordered producer", full[:head] + full[head:].replace('role: "receiver"', 'role: "temp"', 1)
             .replace('role: "application"', 'role: "receiver"', 1).replace('role: "temp"', 'role: "application"', 1))]:
        require(drift != full, label)
        rejected.append(reject(label, inspect, name, dict(actual, Full=drift), want))
    for kind in ("inline", "spread"):
        name = f"b.message-{kind}.17"
        retry = f"b.step-{kind}.17"
        real = inspect(name, frame(folder / name, run), ["E_ATTR_RANGE"])
        other = inspect(retry, frame(folder / retry, run), [])
        validate(name, real)
        validate(retry, other)
        rejected.append(reject("message 17 as retry " + kind, validate, name, other))
        rejected.append(reject("wrong diagnostic " + kind, validate, name, dict(real, diagnostics=[])))
    return rejected + field_faults(folder, run)


def rows_for(result):
    actual = result["static"]
    tests = ["@" + k for k in AUDIENCE] + ["#" + k for k in PROJECTIONS] + ["!static_operations"]
    require(actual.keys() == {"probes", "tests", "audience", "integrations"} and actual["tests"] == sorted(tests),
            "static suites")
    require(actual["audience"] == read(DATA / "expected/audit/audience.json"), "audience drift")
    reports = actual["integrations"]
    require({k: v["codes"] for k, v in reports.items()} == integrations(), "integration outcomes")
    probes = actual["probes"]
    require(probes.keys() == registry().keys(), "missing or unexpected staged input")
    by_code = {}
    for key, row in probes.items():
        want = registry()[key]
        require(row["status"] == stages()[key], key)
        require([c for c in row["diagnostics"] if c.startswith("E_")] == want, key)
        validate(key, row)
        for code in want:
            by_code.setdefault(code, set()).add(key)
    index = read(DATA / "expected/audit/static.json")
    observations = {}
    for spec in frozen():
        if spec["due"] != "b" or spec["runner"] not in ("m10_operations", "m10_audit"):
            continue
        case = spec["case"]
        selected, checks, entry = set(), [], {}
        for match in index[case]:
            if match in tests:
                checks.append(match)
            elif match.startswith("!matrix."):
                versions = result["versions"][match[1:]]
                require(versions == version_groups()[match[1:]], case)
                entry["selectors"] = {key: result["views"][key]["selectors"] for _, key, _ in versions}
            else:
                found = (by_code.get(match) if match.startswith("E_") else
                         {k for k in probes if fnmatchcase(k, "b." + match)})
                require(found, (case, match))
                selected.update(found)
        if case.startswith("D4A.") or case in ("contract.163", "contract.311", "contract.313",
                                               "contract.314", "contract.315"):
            entry["interfaces"] = dict(path="portable.json#/static/audience", sha256=fingerprint(actual["audience"]))
        if selected:
            entry["probes"] = {
                k: dict(frame="static/" + k, status=probes[k]["status"],
                        revision={path: data[4] for path, data in probes[k]["files"].items()},
                        codes=probes[k]["diagnostics"], sha256=fingerprint(probes[k]))
                for k in sorted(selected)}
        if checks:
            entry["assertions"] = checks
            owners = [k[1:] for k in checks if k[0] in "@!"]
            if owners:
                entry["integration"] = {k: v for k, v in reports.items() if k.split(".")[0] in owners}
        require(entry, case)
        observations[case] = entry
    return observations


def integrations():
    private = "E_PRIVATE_IN_PUBLIC_SIGNATURE"
    wrong = "E_TYPE_MISMATCH"
    expected = {
        "settlement_receipt": [None, private],
        "iam_private_signatures": [private, None, wrong] * 2,
        "orders_private_target": [private, wrong, None],
        "recursive_primary_keys": ([wrong, None, wrong] + [wrong, private] * 3 +
                                   [wrong, None, wrong] * 3),
        "nominal_argument_evidence": [None, wrong],
        "nominal_result_evidence": [None, wrong],
        "scoped_key_owners": [wrong, wrong],
        "static_operations": ["E_RETIRED_FIELD" if explicit and n in (777, 823, 824, 825) else None
                              for n in (*range(771, 778), 787, 788, 823, 824, 825)
                              for explicit in (False, True)],
    }
    return {f"{owner}.{i}": ([code] if code else [])
            for owner, codes in expected.items() for i, code in enumerate(codes)}


def public_reports(folder, run):
    expected = integrations()
    require({p.name for p in folder.iterdir()} == expected.keys(), "integration files")
    reports = {}
    for key, codes in expected.items():
        row = frame(folder / key, run)
        require(set(row) == {"input", "Full", "Public"} and row["input"], key)
        actual = re.findall(r'Diagnostic \{ code: "([A-Z_]+)"', row["Full"])
        require(actual == codes and "scope: Public," in row["Public"], key)
        if not key.startswith("scoped_key_owners"):
            sites(key, {"a.faro": row["input"]}, row["Full"], codes)
            _, _, lex, errors = strict.parse_file_src(row["input"], require_namespace=True, authored=True)
            require(not (lex or errors), key)
        reports[key] = dict(codes=actual, frame="public/" + key, revision=digest(row["input"].encode()),
                            status="Invalid" if actual else "Checked", evidence=fingerprint(row))
    return reports


def execute_static(out, env, run, commands):
    from execute import cargo, legacy
    folder = out / "static"
    folder.mkdir()
    public = out / "public"
    public.mkdir()
    scoped = dict(env, M10_PUBLIC=str(public), M10_RUN=run)
    cargo(out, scoped, "faro_engine", "m10_audit", "m9-stage", ["audience::" + k for k in AUDIENCE], commands)
    audience = interfaces()
    require(audience == read(DATA / "expected/audit/audience.json"), "candidate interfaces")
    cargo(out, scoped, "faro_engine", "m10_operations", "m9-stage", ["static_operations"], commands)
    args = ["cargo", "test", "--offline", "--locked", "-p", "faro_engine", "--features",
            "m9-stage", "--lib", "--", "candidate::m10_tests::"]
    for phase, extra, check in [("list", ["--list"], listing), ("execute", [], legacy.check_run)]:
        data = command(args + extra, commands, env=dict(env, M10_STATIC=str(folder), M10_RUN=run),
                       cwd=ROOT, stdout=subprocess.PIPE)
        (out / ("static." + phase)).write_bytes(data)
        check(data.decode(), TESTS)
    expected = registry()
    require({p.name for p in folder.iterdir()} == expected.keys(), "static file inventory")
    reports = {key: inspect(key, frame(folder / key, run), want) for key, want in expected.items()}
    (out / "static-commands.json").write_text(json.dumps(commands))
    tests = ["@" + k for k in AUDIENCE] + ["#" + k for k in PROJECTIONS] + ["!static_operations"]
    return dict(probes=reports, tests=sorted(tests), audience=audience,
                integrations=public_reports(public, run))

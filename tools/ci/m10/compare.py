"""Fail closed on stale evidence, inventory drift and partial output."""
from pathlib import Path
import re
import subprocess
import shutil
import json
from materialize import STUDIO_BASE, git, digest, read, require, unique
from cases import DATA, gate_cases, portable_cases


def frame(path, run):
    require(not path.is_symlink() and path.is_file(), "report file")
    with path.open("rb") as stream:
        return frame_stream(stream, path.name, run)


def frame_stream(stream, name, run, fields=None):
    pairs = []
    while header := stream.read(8):
        row = []
        for n in range(2):
            if n:
                header = stream.read(8)
            require(len(header) == 8, "missing record size")
            size = int.from_bytes(header, "little")
            data = stream.read(size)
            require(size == len(data), "partial record")
            row.append(data.decode())
        pairs.append(row)
    report = unique(pairs)
    if fields is not None:
        require(list(report) == fields, "frame field order")
    require(report.pop("case", None) == name and report.pop("run", None) == run,
            "stale or foreign")
    require(report, "empty")
    return report


def projection(report):
    return {key: value if key.startswith(("states/", "claim/", "kill/", "answer/", "query/")) or
            key in {"bindings", "digest", "solver", "selection", "options", "diagnostics", "caveats"}
            else digest(value.encode()) for key, value in report.items()}


def compare(expected, actual):
    require(expected and actual.keys() == expected.keys(),
            ("missing or extra", sorted(actual.keys() ^ expected.keys())))
    for key in expected:
        require(expected[key] == actual[key], ("changed record", key))


def check_gate(runner, ids):
    required = portable_cases() if runner == "portable.audit" else gate_cases(runner)
    ids = list(ids)
    require(required and len(ids) == len(set(ids)) and set(ids) == required,
            ("gate inventory", runner, set(ids) ^ required))


def due(rows, current="f"):
    seen = set()
    now = {}
    for row in rows:
        key = row["case"]
        require(key not in seen and row["owner"] and row["assertions"] and row["runner"],
                "duplicate or unowned")
        seen.add(key)
        require(row["due"] in list("abcdefghi"), "deadline")
        if row["due"] <= current:
            require(not row["expected"].startswith("pending/"), "expired pending")
            now[key] = row
    require(now, "empty suite")
    return now


def listing(text, expected):
    tests = re.findall(r"^(.+): test$", text, re.M)
    require(tests and sorted(tests) == sorted(expected), "listing")


def evidence(directory, run, mode, cases):
    require({p.name for p in directory.iterdir()} == set(cases), "report inventory")
    records = {}
    for case in cases:
        actual = frame(directory / case, run)
        compare(reference(case, mode), projection(actual))
        records[case] = actual
    return records


def walk(root, cap):
    """Independently count complete directory batches in breadth-first order."""
    from collections import deque
    skip = {".git", "node_modules", "target", ".faro", "dist", "build", "vendor", ".venv", "__pycache__"}
    queue, seen, found = deque([root]), {root}, []
    count = 0
    while queue:
        path = queue.popleft()
        if (path / "faro.toml").is_file():
            found.append(path.relative_to(root))
        entries = sorted(path.iterdir(), key=bytes)
        count += len(entries)
        if count > cap:
            break
        for child in entries:
            if child.name in skip or not child.is_dir():
                continue
            resolved = child.resolve()
            if resolved.is_relative_to(root) and resolved not in seen:
                queue.append(resolved)
                seen.add(resolved)
    truncated = count > cap
    return "\t".join([str(cap), str(min(count, cap)), str(truncated).lower(),
                      "discovery_cap" if truncated else "-",
                      "E_DISCOVERY_INCOMPLETE" if truncated else "E_AMBIGUOUS_CATALOG",
                      *map(str, sorted(found))])


def prepare_discovery(directory, run):
    """Reconstruct tracked pre-stage path shapes. Only manifests need contents."""
    from materialize import ROOT, STUDIO, regular_bytes
    from baseline import BASE
    from studio_guard import candidate, inspect
    candidate()
    inspect()
    directory = directory.resolve()
    before, after = directory / "before", directory / "after"
    expected, roots = [run], []
    manifests = {}
    deltas = []
    for repo, revision, count in [(ROOT, BASE, 11), (STUDIO, STUDIO_BASE, 6)]:
        files = git(repo, "ls-tree", "-r", "--name-only", "-z", revision).decode().split("\0")
        manifests[repo.name] = sorted(Path(rel).parent for rel in files if Path(rel).name == "faro.toml")
        require(len(manifests[repo.name]) == count, "initial discovery")
        for rel in filter(None, files):
            path = before / repo.name / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            if path.name == "faro.toml":
                path.write_bytes(regular_bytes(repo / rel))
            else:
                path.touch()
    shutil.copytree(before, after)
    for repo in [ROOT, STUDIO]:
        mirror = repo / "tools/m10"
        staged = after / repo.name / "tools/m10"
        require(not mirror.is_symlink() and all(not p.is_symlink() and p.name != "faro.toml"
                and (p.is_dir() or p.is_file()) for p in mirror.rglob("*")), "unsafe staging")
        shutil.copytree(mirror, staged)
        deltas.append(1 + sum(1 for _ in mirror.rglob("*")))
    manifests[""] = sorted(Path(repo) / p for repo, paths in manifests.items() for p in paths)
    counts = []
    for parent in (before, after, ROOT.parent):
        for name in (ROOT.name, STUDIO.name, ""):
            root = parent / name
            roots.append(root)
            lines = [walk(root, cap) for cap in (1, 128, 10_000_000)]
            fields = lines[-1].split("\t")
            require(fields[2] == "false" and fields[5:] == list(map(str, manifests[name])),
                    "workspace manifest drift")
            require(all(line.split("\t")[2] == "true" for line in lines[:2]), "small cap")
            counts.append(int(fields[1]))
            expected.extend(lines)
    require([b - a for a, b in zip(counts[:3], counts[3:6])] == [*deltas, sum(deltas)],
            "inert staging changed traversal")
    # Exercise a real discovered stray in a separate disposable copy.
    rogue = directory / "rogue"
    shutil.copytree(after / ROOT.name, rogue)
    shutil.copyfile(rogue / "examples/acme-platform/faro.toml", rogue / "tools/m10/faro.toml")
    (rogue / "tools/m10/.faro").mkdir()
    roots.append(rogue)
    (directory / "roots").write_text("".join(f"{p}\n" for p in roots))
    (directory / "expected").write_text("\n".join(expected) + "\n")
    return expected


def check_discovery(directory, expected):
    from mutations import reject
    from materialize import regular_bytes
    actual = regular_bytes(directory / "actual").decode().splitlines()
    require(len(actual) == len(expected) + 3, "missing discovery report")
    compare({"discovery": expected}, {"discovery": actual[:-3]})
    extra = actual[-1].split("\t")
    require("tools/m10" in extra[5:], "stray did not reach discovery")
    tests = [reject("staged manifest", compare, {"candidates": expected[12].split("\t")[5:]},
                    {"candidates": extra[5:]})]
    changed = actual[:-3]
    fields = changed[-1].split("\t")
    fields[1] = str(int(fields[1]) + 1)
    changed[-1] = "\t".join(fields)
    tests.append(reject("visited count", compare, {"discovery": expected}, {"discovery": changed}))
    return tests


def reference(case, mode):
    expected = read(DATA / "expected/catalogs" / (case + ".json"))
    reference = expected[mode]
    if case != "discovery":
        from performance import WORK
        work = read(DATA / "expected/performance" / (WORK[case][0] + ".json"))
        for i, query in enumerate(work["work"][0][0]["queries"]):
            require(digest(query[-2].encode()) == reference[f"script/{i}"], "script owner")
            reference[f"query/{i}"] = "\t".join(query[:4])
    if case == "faro-self":
        reference["bindings"] = '["rust.yaml"] [8, 8, 5, 37, 8, 0]'
    return reference


def command(args, commands, **kwargs):
    exe = Path(shutil.which(str(args[0]))).resolve()
    sha = digest(exe.read_bytes())
    proc = subprocess.run(args, **kwargs)
    require(sha == digest(exe.read_bytes()), "changed executable")
    commands.append({"argv": list(map(str, args)), "exit": proc.returncode, "sha256": sha})
    require(proc.returncode == 0, ("child failed", args, proc.returncode))
    return proc.stdout


def catalog_fields(rows, cli):
    """Point to the checked, full Rust frames when no public field exists."""
    def subset(prefix):
        return {key[len(prefix):]: value for key, value in rows.items() if key.startswith(prefix)}

    models = sorted(k for k in rows if k.startswith("model/"))
    proof = {"record": "proof"}
    model = {"records": models}
    return dict(
        occurrence={"sources": sorted(k for k in rows if k.startswith("ast/")),
                    "query_sites": subset("query/"), "digest": rows["digest"]},
        entry=list(subset("states/")), claim=list(subset("claim/")), trigger=subset("claim/"),
        actor=model, peer_direction=model, fault=model, override=model,
        requested=rows["options"], effective=model, bounds=rows["options"],
        admitted=proof, omitted=proof, stop=proof, reached=subset("states/"),
        verdict={v["flow"]: v["status"] for v in cli["flows"]},
        reasons={"queries": subset("answer/"), "DDL": rows["caveats"], "flows": proof},
        diagnostics={"engine": rows["diagnostics"], "cli": cli["diagnostics"],
                     "warnings": cli["warnings"], "errors": cli["errors"]},
        origins={"record": "origins"}, witness=cli["vacuity"], control="proof",
        mutant=subset("kill/"))


def oracle_pairs(rust):
    """The shared runner calls both parsers. Neither runner loads a standard library."""
    require(set(rust) == {"shared", "authored"} and all(rust.values()), "oracle groups")
    return unique((key, dict(runner=test, languages=["0.2", "0.3"] if test == "shared" else ["0.3"],
                             std=None))
                  for test, results in rust.items() for key, _, _ in results)


def validate_oracle_pairs(pairs):
    import check_m9 as legacy
    _, due = legacy.inventory()
    languages = {"m9_oracle::shared": ["0.2", "0.3"], "m9_oracle::authored": ["0.3"]}
    expected = {key: dict(runner=owner.split("::")[1], languages=languages[owner], std=None)
                for key, (owner, _) in due.items() if owner.startswith("m9_oracle::")}
    compare(expected, pairs)


def staged_fields(record, actual, source):
    """Frame references are relative to the run folder. Keep observations lossless
    without replicating large expanded settings or diagnostic chains in every row.
    """
    record.update(pair=actual.get("selectors", ["0.3", "0.3"]), input_revision={"source": source})
    if "rejected" in actual:
        record.update(mutant=actual["rejected"], control="due/static", verdict="rejected")
        return
    frames = {**actual.get("probes", {}), **actual.get("integration", {})}
    views = actual.get("selectors", {})
    record["input_revision"].update({key: value["revision"] for key, value in frames.items()})
    record["entry"] = {key: value["frame"] for key, value in frames.items()}
    record["entry"].update({key: "portable.json#/views/" + key for key in views})
    record["diagnostics"] = {key: value["codes"] for key, value in frames.items()}
    record["control"] = actual.get("assertions", [])
    record["verdict"] = {"proof": "not checked", "validation": {k: v["status"] for k, v in frames.items()}}
    if record["entry"]:
        # Each field names the subrecord in *each* indexed Full inspection.
        record.update(occurrence={"scheduled": record["occurrence"], "inputs": actual.get("probes", {}),
                                  "public": actual.get("integration", {})},
                      requested="entry#Full.details.settings[].chain",
                      effective="entry#Full.details.settings", actor="entry#Full.details.activation",
                      claim="entry#Full.details.claims", trigger="entry#Full.details.claims[].trigger",
                      reasons="entry#Full.reasons", origins={"chains": "entry#Full.details.diagnostics[].producers",
                      "sites": "entry#Full.details.diagnostics", "declarations": "entry#Full.details.declarations",
                      "links": "entry#Full.details.dependencies", "settings": "entry#Full.details.settings[].chain"})
    if "interfaces" in actual:
        record["input_revision"]["historical"] = actual["interfaces"]
    if views:
        record["diagnostics"]["snapshots"] = "entry#Full.details.diagnostics or load error"
    if not frames and not views:
        record["witness"] = actual


def save_rows(out, run, mode, observations):
    """Bind the schedule, checked observations and actual command exits locally."""
    from cases import frozen
    from baseline import BASE
    from portable import SOURCE_PIN, check_tools
    import platform
    tools = check_tools(mode == "absent")[platform.system() + "-" + platform.machine()].copy()
    if mode == "absent":
        tools.pop("z3")
    schema = read(DATA / "decisions.json")["record_columns"]
    scheduled = unique((r["case"], r) for r in frozen())
    rows = {}
    for case, (commands, actual) in observations.items():
        spec = scheduled[case]
        exits = [c["exit"] for c in commands]
        require(commands and all(c["argv"] and c["sha256"] for c in commands), "missing command")
        require(exits == ([4] if case == "fault.1" else [0] * len(commands)), "command status")
        require(spec["solver"] in (mode, "both") and actual, "case evidence")
        record = dict.fromkeys(schema, None if spec["due"] in ("b", "c", "d", "e", "f") else "absent-0.2")
        record.update(case=case, input_revision=BASE,
                      implementation=dict(variant=spec["variant"], source=SOURCE_PIN,
                                          executables=[c["sha256"] for c in commands]),
                      pair=["0.2", "0.2"], source_kind=spec["runner"], owner=spec["owner"],
                      occurrence=spec["source"], command=[c["argv"] for c in commands],
                      status=exits, verdict=actual,
                      solver=tools.get("z3", "none") if spec["runner"] in
                      ("historical", "performance", "portable") else "not-applicable")
        if spec["due"] == "b":
            staged_fields(record, actual, SOURCE_PIN)
        elif spec["due"] in ("c", "d", "e", "f"):
            index = {"c": "operations", "d": "actors", "e": "effects", "f": "disclosure"}[spec["due"]] + "-index.json"
            fault = case in ("fault.3", "fault.4", "fault.5", "fault.6")
            record.update(pair=["0.3", "0.3"], solver=tools.get("z3", "none"),
                          input_revision={"source": SOURCE_PIN, "base": BASE},
                          control="due/" + index if fault else index)
            if spec["due"] == "e" and not fault:
                record["pair"] = {v["id"]: v["actual"].get("version", ["0.3", "0.3"])
                                  for v in actual["variants"]}
            if fault:
                record.update(mutant=actual, verdict="rejected")
        elif "records" in actual:
            engine = actual["records"]
            record.update(catalog_fields(engine, actual["cli"]))
            record["solver"] = {"name": engine["solver"], "identity": tools.get("z3", "none"),
                                "options": engine["options"]}
        elif spec["runner"] == "oracle":
            record["pair"] = oracle_pairs(actual["rust"])
            validate_oracle_pairs(record["pair"])
        elif spec["runner"] == "snapshot":
            record["pair"] = {key: view["selectors"] for key, view in actual["views"].items()}
            record["solver"] = tools.get("z3", "none")
        elif spec["runner"] == "historical":
            record["replay"] = actual
        require(set(record) == set(schema), "record schema")
        rows[case] = {"expected": spec, "actual": record, "run": run,
                      "observation_sha256": digest(json.dumps(actual, sort_keys=True).encode())}
    envelope = dict(run=run, mode=mode, tools=tools, source=SOURCE_PIN, rows=rows)
    path = out / "run.json"
    with path.open("x") as stream:
        json.dump(envelope, stream, sort_keys=True)
    require(read(path) == envelope and rows, "run metadata")

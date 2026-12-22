"""Independent joins over paid operational evidence. No search or transition evaluator."""
from collections import defaultdict
import json

from materialize import require
from operations import exact

MAX = 2**64 - 1
CAPS = [4096, 16384, 65536, 4096, 1000000]


def registered(path):
    return "Merged" if path == "busy.merge" else path.split(".")[-1].title()


def descriptor(m):
    if not m:
        return None
    op = m["operation"]
    if op == "compiled":
        rule = ["Ack", {"start": 1287 if m["original"] == "ack.incremental" else 932}]
    elif op in ("conditional", "delta"):
        rule = "Bounded" if op == "conditional" else "Capture"
    else:
        rule = ["Source", {"lock": "Unlock", "transfer": "Decline", "target": "Confirm",
                           "discharge": "Pop", "complements": "Blind"}.get(op, op.title())]
    return dict(original=m["original"], result=m["result"], rule=rule)


def token(value):
    return json.dumps(value, separators=(",", ":"), sort_keys=True, ensure_ascii=False)


def index(pairs):
    require(type(pairs) is list, "ordered pairs required")
    result = {token(k): v for k, v in pairs}
    require(len(result) == len(pairs), "duplicate structural key")
    return result


def keys(items):
    result = set(map(token, items))
    require(len(result) == len(items), "duplicate member")
    return result


def name(owner):
    return ".".join(member["name"] for member in owner["owners"])


def qualified(owner):
    return "::".join([*owner["namespace"], *(member["name"] for member in owner["owners"])])


def label(claim):
    kind, *args = claim
    arity = {"Requirement": 2, "Invariant": 2, "Safety": 1, "Escalation": 1, "Call": 1,
             "Return": 2, "Realizability": 1}
    require(len(args) == arity[kind], kind)
    return kind + "(" + ",".join(name(a) if type(a) is dict else str(a) for a in args) + ")"


def position(mark):
    site = mark["location"]
    return [site["path"], site["span"]["start"], site["span"]["end"]]


def witnesses(report):
    bindings = report["bindings"]
    joined = index(bindings["witnesses"])
    runs = index(report["runs"])
    ends = index(report["events"]["terminals"])
    sites = set(range(len(report["hit_sites"])))
    hits = {(family, i) for family, run in runs.items() for i in range(len(run["audit"]["hits"]))}
    for owner, outcome in report["results"]:
        for ordinal, actual in enumerate(outcome["witnesses"]):
            origin, recorded = joined.pop(token([owner, ordinal]))
            exact(recorded, actual, ["bound witness", label(owner), ordinal])
            if origin == "Static":
                require(owner[0] == "Escalation" and actual["runtime"] is None, "static owner")
                continue
            kind, at = origin
            i = at["index"]
            require(type(i) is int and i >= 0, "witness index")
            if kind == "Site":
                sites.remove(i)
                exact([at["at"], ordinal], report["hit_sites"][i], ["hit ordinal"])
                exact([at["at"]["mark"], at["at"]["node"]], [recorded["primary"], recorded["runtime"]],
                      ["hit site"])
                continue
            family = at["family"]
            fk = token(family)
            require(kind == "Hit" and family[0] == owner[1], "runtime owner")
            hits.remove((fk, i))
            hit = runs[fk]["audit"]["hits"][i]
            exact(hit, at["observed"], ["runtime hit"])
            exact("Safety" if hit["invariant"] is None else "Invariant", owner[0], ["runtime kind"])
            exact([i, runs[fk]["traces"][i]["code"]], [recorded["runtime"], recorded["code"]], ["trace"])
            edge_index = ends.pop(token([family, i]), None)
            exact(edge_index, at["terminal"], ["terminal"])
            if edge_index is not None:
                edge = report["events"]["edges"][edge_index]
                dest = edge["parent"] if edge["destination"] is None else edge["destination"]
                require(edge["id"] is not None, "terminal identity")
                exact([edge["id"], family, edge["parent"], dest],
                      [hit["event"], edge["family"], hit["predecessor"], hit["node"]], ["terminal edge"])
            else:
                exact(None, hit["predecessor"], ["nonterminal"])
    for (family, i), owner in bindings["unavailable"]:
        hits.remove((token(family), i))
        ends.pop(token([family, i]), None)
        require(family[0] == owner[1] and ["MissingEvidence", "origin"] in
                index(report["results"])[token(owner)]["reasons"], "missing witness origin")
    require(not (joined or sites or hits or ends), "orphan witness, hit or occurrence")


def audit(run, retained):
    a = run["audit"]
    require(len(a["occurrences"]) == len(a["occurrence_ids"]) == len(a["predicates"]), "occurrence joins")
    exact(len(a["hits"]), len(run["traces"]), ["trace length"])
    first = 0
    for (hit, code, exit_hit), (original, trace, terminal), n in zip(
            a["validated"], a["witnesses"], retained, strict=True):
        exact([original, trace["code"], terminal is not None], [hit, code, exit_hit], ["pre-dedup hit"])
        require(type(n) is int and 0 <= n <= first, "first occurrence")
        selected = a["hits"][n]
        exact(selected["invariant"], original["invariant"], ["occurrence invariant"])
        if n == first:
            chosen = dict(original, node=selected["node"], predecessor=original["node"]) if exit_hit else original
            exact([chosen, trace], [selected, run["traces"][n]], ["retained hit"])
            first += 1
    exact(len(a["hits"]), first, ["distinct hits"])
    nodes = index(a["nodes"])
    visited = sum(node["visited"] for node in nodes.values())
    return dict(roots=len(a["roots"]), visited=visited, pending=len(nodes)-visited, merges=len(a["merges"]),
                occurrences=len(retained), capped=a["capped"], stopped=a["stopped"])


def coverage(report, review, limit):
    d = report["directions"]
    exact(["Effects", CAPS, None], [d["edition"], d["caps"], report["events"]["invalid"]], ["admission"])
    entries, ledgers = index(d["entries"]), index(report["ledgers"])
    occurrences, roots = index(report["bindings"]["occurrences"]), index(d["roots"])
    policies, work = index(d["policies"]), index(review["work"])
    states, visited = defaultdict(int), defaultdict(set)
    for family, run in report["runs"]:
        fk, entry, peer = token(family), token(family[0]), token(family[1])
        require(fk in policies and family[1] in entries[entry]["planned"], "unplanned family")
        observed = audit(run, occurrences.pop(fk))
        exact(len(roots[fk]), observed["roots"], ["root counts"])
        exact(observed, work.pop(fk), ["family work"])
        states[entry] += observed["visited"] + observed["pending"]
        if family[1] in run["explored"]:
            visited[entry].add(peer)
    require(not (occurrences or work), "unclaimed family")
    for entry, direction in entries.items():
        selected, available = keys(direction["selected"]), keys(direction["available"])
        require(token(direction["selected"][0]) == entry and
                keys(direction["eligible"]) <= selected and keys(direction["planned"]) <= selected and
                keys(direction["excluded"]) == available-selected and
                keys(direction["explored"]) == visited[entry] and
                keys(direction["omitted"]) == selected-visited[entry], "direction coverage")
        exact(states[entry], ledgers[entry]["states"], ["state charges"])
    for ledger in ledgers.values():
        require(ledger["limit"] == limit and 0 <= ledger["states"] <= limit and
                0 <= ledger["remaining"] <= 65536 and ledger["recharged"] == 0, "ledger limits")
        for denial in ledger["denied"]:
            segment = ledger["segments"][denial["segment"]]
            require(denial["position"][-1] < denial["end"] and
                    all(lo <= n <= hi for lo, n, hi in zip(segment["start"], denial["at"],
                                                            segment["finish"], strict=True)), "unpaid suffix")


def verdict(violations, unknowns):
    return "Violated" if violations else "Unknown" if unknowns else "Proved"


def aggregate(run):
    report = run["report"]
    results = index(report["results"])
    outcomes = index(run["outcomes"])
    wanted = keys(report["selected"])
    require(wanted == outcomes.keys(), "selected outcomes")
    reasons, checks = defaultdict(set), defaultdict(list)
    warnings = set()
    if not wanted:
        warnings.add(token(dict(reason="NoClaims", claim=None, owner=None, site=None,
                                related=[], code="W_UNKNOWN_VERDICT")))
    for c, site, reason in report["omissions"]:
        require(isinstance(reason, list) and reason[0] in ("ProofBudget", "MissingEvidence", "Unsupported"),
                "invalid gap")
        reasons[token(c)].add(token(reason))
        if token(c) in wanted:
            owner = site["subject"] or (c[2] if c[0] == "Invariant" else c[1])
            warnings.add(token(dict(reason=reason, claim=c, owner=owner, site=position(site["mark"]),
                                    related=list(map(position, site["related"])), code="W_UNKNOWN_VERDICT")))
    for c, result in results.items():
        require(reasons.pop(c, set()) == keys(result["reasons"]), "unjoined omission")
    require(not reasons and warnings == keys(run["warnings"]), "assessment warnings")
    for i, (c, *_) in enumerate(report["checks"]):
        exact("Reached", results[token(c)]["trigger"], ["check trigger"])
        checks[token(c)].append(i)
    exact(dict(checks), index(run["review"]["checks"]), ["check positions"])
    violated, unknown = False, not outcomes
    for c, o in outcomes.items():
        exact(results[c], o, ["selected result"])
        exact(verdict(o["witnesses"], o["reasons"]), o["status"], ["claim status"])
        violated |= bool(o["witnesses"])
        unknown |= bool(o["reasons"])
    exact(verdict(violated, unknown), run["status"], ["aggregate"])
    exact(dict(violations=violated, unknowns=unknown), run["review"]["presence"], ["presence"])



def by_mode(values, mode):
    return values[mode] if isinstance(values, dict) else values


def claim_table(f, mode, key, asset, n, proof):
    run, seen = proof["run"], f["observations"][key]
    inventory = by_mode(f["claims"][asset], mode)
    actual_inventory = run["inventory"]["requested"]
    exact(sorted(x[0] for x in inventory), sorted(map(label, actual_inventory)), [key, "inventory", asset])
    selected = [x[:3] for x in inventory if "selected" not in seen or x[0] in seen["selected"]]
    if key in f["variants"]:
        selected = f["variants"][key]["rows"][n]["selected"]
    if key in f["vacuity"]["toggles"]:
        selected = by_mode(f["vacuity"]["toggles"][key]["parentOwners"], mode)
    observed = [[label(c), o["status"].upper(), o["trigger"].lower()] for c, o in run["outcomes"]]
    exact(sorted(row[:3] for row in selected), sorted(observed), [key, "claims", n])
    report = run["report"]
    exact(report["selected"], [c for c, _ in run["outcomes"]], [key, "ordered owners"])
    require(keys(actual_inventory) - keys(report["selected"]) == keys(proof["skipped"]) and
            keys(report["selected"]) <= keys(actual_inventory), (key, "claim subset"))
    for claim, mark in run["review"]["exits"]:
        exact(["Return", claim[2]], [claim[0], position(mark)[1]], [key, "return location"])


def solver(f, key, asset, mode, proof):
    run = proof["run"]
    report = run["report"]
    worker = report["solver"]
    versions = worker["versions"]
    exact(versions, report["directions"]["versions"], [key, "worker versions"])
    require(run["versions"][0].endswith("/operational-f") and run["complete"] is True, (key, "edition"))
    if versions:
        require(mode == "live" and versions[0] and len(set(versions)) == 1, (key, "solver identity"))
        expected = ["z3", versions[0]]
    else:
        expected = ["none", None]
    exact(expected, worker["backend"], [key, "worker"])
    exact(expected[0], proof["solver"], [key, "proof solver"])
    if mode == "absent":
        exact([[], 0], [worker["statuses"], worker["reaped"]], [key, "absence"])
    if asset in ("parity.unique", "parity.least"):
        frozen = f["antecedents"]["c"][asset][mode]["expected"]["queries"]
        exact([q[1] for q in frozen], worker["statuses"], [key, "protocol statuses"])
        if mode == "live":
            exact([q[0] for q in frozen], worker["scripts"], [key, "scripts"])
            require(versions and worker["reaped"] > 0, (key, "live solver"))
        else:
            require(not versions, (key, "absent worker"))


def overrides(req, lifted):
    if not lifted:
        return []
    return sorted({"A::permit" if name.endswith("::permit") else ns+"::"+name
                   for ns, name in req["lift"]})


def variant(f, key, private, phase, n, lifted):
    run = phase["proof"]["run"]
    submitted = private["submitted"]
    report = run["report"]
    trace = report["bindings"]["builds"]
    v = trace["variant"]
    requested = dict(submitted["options"])
    if key == "refresh.budget.0" and n == 1:
        requested["max_states"] = 3
    effective = dict(requested, max_trace_steps=MAX, exhaustive_reachability=True, validate_bindings=False)
    probes = submitted["request"]
    focus = None if probes == "All" else report["selected"]
    wanted = [] if probes == "All" else [p["binding"]+"::"+p["spelling"] for p in probes[1]]
    exact(sorted(wanted), sorted(map(qualified, v["targets"])), [key, "resolved targets"])
    exact(overrides(f["requests"][key], lifted), sorted(map(qualified, run["lifted"])), [key, "resolved overrides"])
    mutation = key in f["mutations"]
    plan = private["journal"]["trial"]["plan"] if mutation else None
    exact(dict(revision=phase["revision"], request=probes, targets=v["targets"], focus=focus,
               requested=requested, effective=effective, grants=private["grants"], lifted=run["lifted"],
               owner=key, origin=submitted["origin"], subsidiary=mutation,
               mutation=plan["site"] if n and plan else None), v, [key, "authorization", n])
    for build in trace["attempts"]:
        exact(v, build["variant"], [key, "build binding"])
        require(build["result"] and build["result"][0] in ("Ok", "Err"), "missing compilation outcome")
        if not mutation:
            exact(0, build["channel_applications"], [key, "unexpected override"])
    if key in f["variants"]:
        frozen = f["variants"][key]["rows"][n]
        for want, row in zip(frozen["builds"], trace["attempts"], strict=True):
            exact([want["active"], want["channelApplications"], True],
                  [list(map(qualified, row["active"])), row["channel_applications"], row["target"]],
                  [key, "observer build"])
            if want["rejection"]:
                require(row["result"][0] == "Err", "observer expected rejection")
                exact(want["rejection"], row["result"][1][1:4], [key, "rejected build"])
            exact([frozen["entry"]]*2, list(map(qualified, row["family"])), [key, "observer direction"])
            exact(want["compiledTargetPresent"], row["result"][0] == "Ok", [key, "compiled target"])
        exact(sorted(r[0] for r in frozen["excluded"]), sorted(map(label, phase["proof"]["skipped"])),
              [key, "excluded claim identities"])
        for observer, policy in frozen.get("observers", {}).items():
            owner = "Invariant(process_order," + observer + ")"
            omissions = {r[1] for c, _, r in report["omissions"] if label(c) == owner}
            require(set(policy["omissions"]) <= omissions, (key, "observer gaps", observer))
            if "rejected" in policy:
                require(policy["rejected"][0] in omissions, (key, "rejected invariant gap"))
        for _, policy in report["directions"]["policies"]:
            actor, = policy["actors"]
            exact(frozen["effectiveActorPremises"], list(map(qualified, actor["active"])), [key, "premises"])
            exact(frozen["crashes"], actor["crash"], [key, "crash option"])
    return v


def proof_contract(f, key, private, phase, asset, n, lifted, mode):
    proof = phase["proof"]
    v = variant(f, key, private, phase, n, lifted)
    claim_table(f, mode, key, asset, n, proof)
    solver(f, key, asset, mode, proof)
    run = proof["run"]
    aggregate(run)
    witnesses(run["report"])
    coverage(run["report"], run["review"], v["effective"]["max_states"])
    frozen_policy(f, key, asset, n, run)
    exact(run["status"], phase["projection"]["verdict"], [key, "projection verdict"])
    exact(run["review"]["presence"], phase["projection"]["presence"], [key, "projection presence"])
    vacuity(f, key, proof)



def decoded(value):
    kind, *args = value
    if kind == "Opaque":
        exact(["Opaque", None], args[0], ["opaque domain"])
        return "Uuid#" + str(args[1])
    if kind == "Tag":
        return args[0].strip("'")
    if kind == "Distinct":
        return decoded(args[1])
    if kind == "Record":
        return assignment(args[0])
    require(kind in ("Int", "Bool"), "unsupported frozen seed")
    return args[0]


def assignment(values):
    require(len(index(values)) == len(values), "assignment")
    return {k: decoded(v) for k, v in values}


def lineage(record, report):
    prior, previous = record["initial"], None
    node = None
    for step in record["steps"]:
        link, row, actors, current = step["link"], step["row"], step["actors"], step["key"]
        kind, ordinal, event = link["action"]
        exact(record["family"], event["family"], ["directed execution"])
        require(kind in ("Edge", "Delivery") and type(ordinal) is int and ordinal >= 0, "paid transition")
        parent = event["parent"] if kind == "Edge" else event["node"]
        if report is not None:
            collection = "edges" if kind == "Edge" else "deliveries"
            exact(report["events"][collection][ordinal], event, ["paid event", ordinal])
        if node is not None:
            exact(node, parent, ["predecessor"])
        node = event["destination"]
        require(type(node) is int and node >= 0, "missing destination")
        if row is not None:
            route = link["route"]
            require(kind == "Edge" and route["rows"].count(row) == 1, "selected world")
            grouped = row["grouped"]
            actor = event["actor"]
            source = link["actors"][actor]
            world = prior["bindings"][source][grouped["binding"]["source"]]
            exact(world, grouped["input"], ["typed input"])
            if previous is not None:
                exact([previous[source]["world"], previous[source]["ordinal"]],
                      [world, grouped["binding"]["source"]], ["world predecessor"])
            else:
                exact(record["seed"][source], world["inputs"], ["root assignment"])
            exact(row["advanced"], actors[actor]["world"], ["advanced world"])
        else:
            exact(None, link["route"], ["unexpected route"])
        exits = index(link["exits"])
        for i, (actor, source, space) in enumerate(zip(actors, link["actors"], current["bindings"], strict=True)):
            if source is None:
                require(kind == "Delivery" and actor["delivery"]["event"] == ordinal, "invocation delivery")
                old = previous[i] if previous is not None and i < len(previous) else None
                exact(old["generation"] + 1 if old else 0, actor["generation"], ["invocation generation"])
                exact(event["input"], actor["world"]["inputs"], ["delivery payload"])
            elif previous is not None:
                exact(previous[source]["generation"], actor["generation"], ["generation carried"])
            if actor["ordinal"] is None:
                require(not space and actor["actor"]["pc"][0] == "Done", "erased world")
                if token(i) in exits:
                    raw, erased = exits[token(i)]
                    exact(raw, actor["actor"], ["pre-clear state"])
                    require(actor["world"] in erased, "pre-clear world")
            else:
                exact(space[actor["ordinal"]], actor["world"], ["canonical world"])
                exact(current["state"]["actors"][i], actor["actor"], ["actor binding"])
        previous, prior = actors, current


def payment(path, record, frozen):
    remote = []
    for step in record["steps"]:
        kind, _, edge = step["link"]["action"]
        if kind != "Edge" or not edge["operands"]:
            continue
        d = edge["operands"]["disposition"]
        if d and d["remote"]:
            (_, apply), = d["remote"]
            remote.append([apply, sum(v for _, v in d["cumulative"]["resources"]), bool(d["suppressed"])])
    if path.startswith("checkout."):
        applied = bool(frozen["remote"])
        expected = [[applied, int(applied), False]]
        if path in ("checkout.timeout", "checkout.remote"):
            expected.append([False, int(applied), False])
        exact(expected, remote, [path, "applied execution"])
    if path.startswith("pay.") or path in ("masked", "split"):
        applied, suppressed = ".applied." in path, path.endswith(".suppressed")
        expected = [] if path == "split" else [[applied, int(applied), False]]
        last = path != "masked" and not suppressed
        expected.append([last, int(applied) + int(last), suppressed])
        exact(expected, remote, [path, "payment history"])
        if "chargeCount" in frozen:
            exact(frozen["chargeCount"], remote[-1][1], [path, "debit count"])


def terminal_contract(f, path, terminal, variant, report):
    frozen = f["paths"][path]
    record, point = terminal["record"], terminal["point"]
    exact(variant, record["variant"], [path, "replay identity"])
    exact(frozen["revision"], variant["revision"]["digest"], [path, "execution revision"])
    actions = [step["link"]["action"] for step in record["steps"]]
    exact(len(frozen["steps"]), len(actions), [path, "transition count"])
    seed = list(map(assignment, record["seed"]))
    if not frozen["actors"]:
        exact([], seed, [path, "no initial actors"])
        require(actions[0][0] == "Delivery" and actions[0][2]["accepted"], "missing delivery")
        payload = assignment(actions[0][2]["input"])
        seed = [payload] if payload else []
    exact(frozen["assignment"], seed, [path, "typed assignment"])
    exact(not frozen["actors"], record["root"]["descriptor"][2], [path, "source root"])
    exact([int(line.startswith("1:")) if act[0] == "Edge" else None
           for line, act in zip(frozen["steps"], actions, strict=True)],
          [e["actor"] if kind == "Edge" else None for kind, _, e in actions], [path, "actor sequence"])
    target = frozen["target"]
    if target.startswith("Safety("):
        trigger = "FlowExit"
    else:
        pair, when = target.split()
        trigger = {"always": "Always", "on_flow_exit": "FlowExit", "on_quiescence": "Quiescence"}[when]
        target = "Invariant("+pair.replace(".", ",", 1)+")"
    exact([target, trigger], [label(record["target"]), point["trigger"]], [path, "terminal target"])
    exact([point], [p for p in record["steps"][-1]["checks"] if p["trigger"] == trigger], [path, "terminal"])
    failures = ["E_INVARIANT_VIOLATED" if fact["obligation"] is None else "E_OBLIGATION_LEAK"
                for fact in point["facts"] if not fact["holds"]]
    exact(frozen["hits"], failures, [path, "simultaneous failures"])
    role_sites(f, path, record, point, report)
    payment(path, record, frozen)
    lineage(record, report)
    return len(actions)


def required_paths(f, key, names):
    req = f["requests"][key]
    if req["origin"] == "path":
        return [(0, [p]) for p in f["observations"][key]["executions"] if p != "history.stale"]
    rows = f["comparisons"].get(key)
    if not rows:
        return []
    if isinstance(rows, dict):
        rows = [rows["before"], rows["after"]]
    result = []
    for n, (asset, row) in enumerate(zip(names, rows, strict=True)):
        if not (asset.startswith("pay.") or asset == "transport.dispatched"):
            continue
        paths = [p["path"] for p in row.get("internalOnlyPaths", row["paths"])]
        if paths and (key == "limited.lift" or req["origin"] == "refresh"):
            result.append((n, paths))
        else:
            result.extend((n, [p]) for p in paths)
    return result


def replays(f, key, private, names):
    journal = private["journal"]
    exact("Site" if key == "path.history" else None, journal["stale"], [key, "stale generation"])
    required = required_paths(f, key, names)
    exact(len(required), len(journal["replays"]), [key, "replay count"])
    for (n, labels), run in zip(required, journal["replays"], strict=True):
        exact(n, run["phase"], [key, "replay phase"])
        proof = journal["phases"][n]["proof"]
        exact(proof, run["proof"], [key, "unfiltered replay"])
        report = proof["run"]["report"]
        v = report["bindings"]["builds"]["variant"]
        for path, end in zip(labels, run["terminals"], strict=True):
            terminal_contract(f, path, end, v, report)



def work_of(proof):
    run = proof["run"]
    report = run["report"]
    trace = report["bindings"]["builds"]
    return dict(variant=trace["variant"], outcomes=run["outcomes"], ledgers=report["ledgers"],
                families=run["review"]["work"], builds=len(trace["attempts"]))


def delta(f, key, trace, plan, n):
    m = f["mutations"][key]
    target, subject = plan["site"]["target"]
    for row in trace["attempts"]:
        if row["result"][0] == "Err":
            require(key == "variant.incremental" and len(row["active"]) == 3, "unexpected failed compile")
            continue
        require(row["target"] and row["result"][0] == "Ok", "unbound build")
        if m["operation"] in ("compiled", "conditional"):
            exact("Conditional", target, [key, "conditional"])
            exact("Pending", subject["pending"]["owners"][-1]["name"], [key, "obligation"])
            expected = ["Pending", None if n else subject["pending"]]
        elif m["operation"] == "delta":
            exact("Delta", target, [key, "delta"])
            expected = ["Add", n + 1]
        else:
            exact("Source", target, [key, "source"])
            expected = ["Source", plan["rule"][1], bool(n)]
        exact(expected, row["result"][1]["operand"], [key, "operand", n])
    if n and m["operation"] != "compiled":
        before = f["assets"][m["original"]]["files"]
        after = f["assets"][m["result"]]["files"]
        changed = dict(before)
        for edit in sorted(m["delta"], key=lambda e: -e["start"]):
            path, start, end = edit["path"], edit["start"], edit["end"]
            raw = changed[path].encode()
            exact(edit["before"], raw[start:end].decode(), [key, "operand preimage"])
            changed[path] = (raw[:start] + edit["after"].encode() + raw[end:]).decode()
        exact(after, changed, [key, "unauthorized edit"])


def refused(f, key, trial, results, report):
    m = f["mutations"][key]
    w, = f["witnesses"][m["result"]]
    failed = results[w["owner"]]
    exact("Violated", failed["status"], [key, "precondition"])
    witness, = failed["witnesses"]
    exact([w["code"], w["primary"]["site"][0], w["primary"]["site"][1], w["primary"]["site"][4]],
          [witness["code"], *position(witness["primary"])], [key, "refused call site"])
    exact([[p["site"][i] for i in (0, 1, 4)] for p in w["related"]],
          list(map(position, witness["related"])), [key, "refused call related"])
    exact("Proved", results["Invariant(f,once)"]["status"], [key, "unfiltered invariant"])
    exact(None, trial["after"], [key, "no completed execution"])
    if report is not None:
        exact([], report["events"]["edges"], [key, "refused call successors"])
        exact(1, len(report["hit_sites"]), [key, "refused occurrence"])
        exact(0, report["hit_sites"][0][1], [key, "refused ordinal"])
    # Credit is evaluated against the unfiltered evidence before display joins.
    exact(["Ok", ["Unavailable", "Precondition"]], trial["judgment"], [key, "unfiltered prerequisite"])


def executions(f, key, trial):
    exact([True, f["mutations"][key]["operation"] != "skip"],
          [trial[k] is not None for k in ("before", "after")], [key, "required executions"])


def trial_contract(f, key, trial, phases=None):
    executions(f, key, trial)
    spec = f["mutations"][key]
    plan = trial["plan"]
    old, new = trial["original"], trial["candidate"]
    exact(old, trial["control_replay"], [key, "fresh control"])
    exact(new, trial["candidate_replay"], [key, "fresh candidate"])
    exact([key, descriptor(spec)["rule"], spec["operation"] != "compiled"],
          [plan["id"], plan["rule"], plan["eligible"]], [key, "eligibility"])
    target = plan["site"]["claim"]
    exact("Invariant("+spec["target"].split()[0].replace(".", ",", 1)+")",
          label(target), [key, "designated claim"])
    for field in ("grants", "origin", "request", "focus", "targets", "requested", "effective", "lifted"):
        exact(old["variant"][field], new["variant"][field], [key, "immutable context", field])
    count = 0
    report = None
    for i, (work, rev, path, end) in enumerate((
            (old, spec["originalRevision"], spec["controlPath"], trial["before"]),
            (new, spec["resultRevision"], spec["path"], trial["after"]))):
        v = work["variant"]
        exact([key, rev, True, plan["site"] if i else None],
              [v["owner"], v["revision"]["digest"], v["subsidiary"], v["mutation"]], [key, "variant", i])
        if phases is not None:
            proof = phases[i]["proof"]
            exact(work_of(proof), work, [key, "trial work", i])
            report = proof["run"]["report"]
            delta(f, key, report["bindings"]["builds"], plan, i)
        if end is not None:
            exact(target, end["record"]["target"], [key, "bound target"])
            count += terminal_contract(f, path, end, v, report)
        require(work["builds"] > 0 and work["families"], "missing paid work")
    before = index(old["outcomes"])[token(target)]
    results = {label(c): o for c, o in new["outcomes"]}
    after = results[label(target)]
    if plan["eligible"]:
        exact(["Proved", "Reached", [], []],
              [before["status"], before["trigger"], before["witnesses"], before["reasons"]], [key, "control"])
        for work in (old, new):
            require(all(not (row["capped"] or row["stopped"] or row["pending"])
                        for _, row in work["families"]) and all(not row["denied"] for _, row in work["ledgers"])
                    and all(not o["reasons"] for _, o in work["outcomes"]), (key, "incomplete trial"))
    if spec["operation"] == "skip":
        refused(f, key, trial, results, report)
        status, reason = "Unavailable", "Precondition"
    elif not plan["eligible"]:
        require(trial["after"] and before["status"] == "Violated", "missing diagnostic counterexample")
        status, reason = "Unavailable", "Ineligible"
    elif spec["disposition"] == "survived":
        require(trial["after"] and after["trigger"] == "Reached" and
                all(o["status"] == "Proved" and not o["witnesses"] for o in results.values()), "survivor")
        status, reason = "Survived", "Completed"
    else:
        require(spec["disposition"] == "killed" and trial["after"] and after["status"] == "Violated"
                and after["trigger"] == "Reached" and
                any(w["code"] == "E_INVARIANT_VIOLATED" for w in after["witnesses"]), "missing named failure")
        status, reason = ["Killed", key], "NamedFailure"
    exact(["Ok", [status, reason]], trial["judgment"], [key, "trial judgment"])
    return status, reason, count


def classification(status):
    return status[0] if isinstance(status, list) else status


def vacuity(f, key, proof):
    run, request = proof["run"], f["requests"][key]
    review = run["review"]
    outcomes = index(run["outcomes"])
    enumeration = index(review["enumeration"])
    advisories = index(review["advisories"])
    published = index(proof["vacuity"])
    table = f["vacuity"]["toggles"]
    for c in run["inventory"]["requested"]:
        if c[0] != "Invariant":
            continue
        owner = token(c)
        record = enumeration.pop(owner)
        outcome = outcomes.get(owner)
        if outcome and outcome["status"] == "Proved" and c in run["report"]["vacuous"]:
            expected = {"Reached": "ConstantTrue", "Unreachable": "Unreachable"}[outcome["trigger"]]
            exact(expected, advisories.pop(owner), [key, "advisory"])
        if not request["options"]["check_vacuity"] or outcome is None:
            exact("Skipped" if request["options"]["check_vacuity"] else "NotRequested",
                  record, [key, "no enumeration"])
            continue
        spec = table["bounds.vacuity.auto.True" if key == "bounds.vacuity" else key]
        kind, data = record
        exact("Requested", kind, [key, "enumeration"])
        exact(data["summary"], published.pop(owner), [key, "vacuity publication"])
        exact([spec["nativeSummary"], spec["designatedSuiteSummary"]],
              list(map(classification, (data["summary"], data["suite"]))), [key, "summary"])
        plans = []
        for field, frozen in (("proposals", "native"), ("designated", "designated")):
            for i, (p, want) in enumerate(zip(data[field], spec[frozen], strict=True)):
                exact([i, want.get("label", "designated +2"), want["plan"], want["disposition"], True,
                       want["subsidiary"]], [p["ordinal"], p["label"], p["plan"], classification(p["disposition"]),
                                             p["admitted"], p["trial"] is not None], [key, field, i])
                if p["trial"]:
                    plans.append(p["plan"])
                    original = p["trial"]["original"]
                    exact([run["outcomes"], run["report"]["ledgers"], review["work"]],
                          [original["outcomes"], original["ledgers"], original["families"]], [key, "subsidiary"])
                    result, reason, _ = trial_contract(f, p["plan"], p["trial"])
                    exact([result, reason], [p["disposition"], p["reason"]], [key, "private credit"])
                elif p["plan"]:
                    exact(["ParentBudget", "max_states", 2, 1], p["reason"], [key, "parent cap"])
                else:
                    exact("Unmapped", p["reason"], [key, "no mapping"])
        exact(spec["subsidiaryWork"]["plans"], plans, [key, "subsidiary inventory"])
    require(not (enumeration or advisories or published), "orphan vacuity")


def mutation(f, key, journal, view):
    status, why, count = trial_contract(f, key, journal["trial"], journal["phases"])
    op, row = view["details"]["operations"][-1]
    description = dict(NamedFailure="replayed invariant violation", Completed="completed reached invariant",
                       Precondition="precondition violation", Ineligible="ineligible control")
    exact(["Mutation", "explicit", classification(status).lower(), description[why], 1, count],
          [op, row["kind"], row["status"], row["reason"], row["model_runs"], row["replay_steps"]],
          [key, "projected judgment"])



def shared_identity(private):
    """Compare phases of paired WhatIf/Sensitivity requests after each origin has been bound."""
    from materialize import digest

    phases = []
    for phase in private["journal"]["phases"]:
        if phase["proof"] is None:
            phases.append(phase)
            continue
        proof = phase["proof"]
        run = proof["run"]
        report = run["report"]
        links = report["bindings"]
        trace = links["builds"]
        v = dict(trace["variant"], owner=None, origin=None)
        builds = dict(variant=v, attempts=[dict(a, variant=v) for a in trace["attempts"]])
        data = dict(run, report=dict(report, bindings=dict(links, builds=builds)))
        phases.append(dict(phase, proof=dict(proof, run=data)))
    return digest(token(phases).encode())


def payments(f, asset, run, facts):
    report = run["report"]
    (_, policy), = report["directions"]["policies"]
    actor, = policy["actors"]
    exact(sorted(facts["active"]), sorted(map(name, actor["active"])), [asset, "active payment premises"])
    exact(not facts["noCrash"], actor["crash"], [asset, "crash choice"])
    charge, = [step for step in actor["steps"] if name(step["step"]).split(".")[-1] == "pay"]
    exact(facts["knownRollback"], charge["known_rollback"], [asset, "rollback"])
    incoming, first, retries = [], set(), set()
    for edge in report["events"]["edges"]:
        if not edge["operands"]:
            continue
        d = edge["operands"]["disposition"]
        if not d or not d["remote"]:
            continue
        kind, channel = edge["cause"]
        exact("Call", kind, ["payment call"])
        outcome = "ok" if channel == "Ok" else channel[1].strip("'")
        (_, remote), = d["remote"]
        (_, local), = d["local"]
        actor, = edge["after"]["actors"]
        owes = bool(actor["obligations"])
        total = sum(v for _, v in d["cumulative"]["resources"])
        values = [decoded(v) for v in d["cumulative"]["key"]]
        expected = [0 if x == "id" else 1 for x in facts["key"]]
        if values:
            require(len(values) == len(expected) and values[expected.index(0)] == "Uuid#0", "suppression keys")
        if outcome == "Timeout" and d["attempt"] == 1:
            first.add((local, remote))
            change = edge["operands"]["changes"]
            require(owes and change["creates"] and change["observed"] & change["creates"] == change["creates"],
                    "timeout must open obligation")
        if outcome == "ok" and d["attempt"] == 2:
            retries.add(total)
        incoming.append([edge["parent"], outcome, f"{int(local)}{int(remote)}",
                         edge["after"]["machine_counters"][0][0][0], owes, total,
                         edge["destination"], actor["pc"][0] == "Done" and owes])
    local = [False] if facts["knownRollback"] else [False, True]
    require(first == {(l, r) for l in local for r in (False, True)} and
            retries == {facts["appliedRetry"], facts["unappliedRetry"]}, "payment histories")
    if asset not in ("pay.defaults", "pay.key", "pay.reverse") and facts["knownRollback"] and facts["noCrash"]:
        table = "suppressed" if facts["suppression"] else "pay"
        exact(f["antecedents"]["e.tables"][table]["incoming"], incoming, [asset, "paid payment edges"])
        (_, ledger), = report["ledgers"]
        (_, work), = run["review"]["work"]
        extra = int(not facts["suppression"])
        exact([6, 4, 1, 2, 9, 26+extra, 6+extra],
              [ledger["states"], ledger["frontier"], ledger["descriptors"], ledger["seed_assignments"],
               ledger["typed"], ledger["combinations"]+ledger["typed"]+ledger["seed_assignments"], work["merges"]],
              [asset, "payment ledger"])


def frozen_policy(f, key, asset, n, run):
    report, observed = run["report"], f["observations"][key]
    phases = f["comparisons"].get(key)
    if phases:
        phase = phases[n] if type(phases) is list else phases[("before", "after")[n]]
        context, facts = phase["context"], phase["facts"]
        exact([key, asset, f["assets"][asset]["revision"]],
              [context["request"], context["asset"], context["revision"]], [key, "phase identity"])
        exact(sorted(context["lifts"]), sorted(map(qualified, run["lifted"])), [key, "signed lifts"])
        if "presence" in facts:
            presence = run["review"]["presence"]
            exact(facts["presence"], [presence["violations"], presence["unknowns"]], [key, "phase presence"])
    else:
        facts = observed.get("gateway", {})
    if asset.startswith("pay.") and "appliedRetry" in facts:
        payments(f, asset, run, facts)
    if asset in ("timer.both", "timer.veto"):
        signed = observed if n == 2 else f["observations"][asset]
        expected = signed["timers"]
        actual = {}
        for family, policy in report["directions"]["policies"]:
            first, second = map(name, family)
            timer, = policy["timers"]
            require(timer["resolved"] is True, "timer binding")
            expiry = any(e["family"] == family and e["cause"][0] == "Timer" for e in report["events"]["edges"])
            actual[first if first == second else first+second] = dict(
                expiry=expiry, inhibitors=list(map(name, timer["inhibitors"])),
                noCrashBoth=not any(actor["crash"] for actor in policy["actors"]))
        exact(expected, actual, [key, "directional timers"])
    if asset == "B.spread":
        exact([[], [], []], [report["runs"], report["events"]["edges"], report["events"]["deliveries"]],
              [key, "no caller"])
    if not report["selected"]:
        # Operational entries are discovered only from selected owners.
        exact([[]] * 5, [report["runs"], report["omissions"], report["ledgers"],
                          report["directions"]["entries"], report["bindings"]["builds"]["attempts"]],
              [key, "empty selection cannot pay for source work"])
    elif asset in ("transport.dispatched", "transport.ack", "ack.incremental"):
        reasons = {reason[1] for _, _, reason in report["omissions"]}
        require("source_uncovered_slots" in reasons, (key, "missing source omission"))
        if asset != "transport.dispatched":
            require("broker_response" in reasons, (key, "missing broker omission"))
    if asset in ("held.skip", "held.loose.skip"):
        (_, run_record), = report["runs"]
        (root, visit), = run_record["audit"]["nodes"]
        exact([0, [[[0]]], [[0]], True, []], [root, visit["counters"], visit["machines"], visit["visited"],
              report["events"]["edges"]], [key, "Free/0 and refused charge"])
    if asset == "directions.unreachable":
        exact(9, sum(len(o["witnesses"]) for c, o in run["outcomes"] if c[0] == "Call"),
              [key, "all directed witnesses"])
    if key in ("cap.auto.False", "cap.auto.True"):
        cap = f["vacuity"]["toggles"][key]["cap"]["omission"]
        ledger = report["ledgers"][0][1]
        suffix, = ledger["denied"]
        exact([cap["balances"], cap["kind"], cap["segment"], cap["position"], cap["end"]],
              [suffix["at"], suffix["kind"], suffix["segment"], suffix["position"], suffix["end"]],
              [key, "denied state suffix"])
        exact(sorted(cap["affected"]), sorted(label(c) for c, _, _ in report["omissions"]), [key, "gap owners"])


def changes(key, impacts):
    def end(id_):
        return id_["path"][-1]["name"]
    keys([[row["definition"], row["consumer"]] for row in impacts])
    if key in ("refresh.inventory.0", "refresh.inventory.1"):
        side, forbidden = ("lost", "gained") if key.endswith(".0") else ("gained", "lost")
        require(all(not i[forbidden] and (not i[side] or i["revisit"]) for i in impacts), "claim change")
        exact(["delivery", "escalation", "fifo", "invariant", "safety"],
              sorted({kind for i in impacts for kind in i[side]}), [key, "claim inventory"])
    if key in ("refresh.default.0", "refresh.explicitDefault.0"):
        for receiver in ("OrderCreated", "Submitted"):
            selected = key == "refresh.default.0" and receiver == "Submitted"
            row, = [i for i in impacts if end(i["definition"]) == "reliable_events" and end(i["consumer"]) == receiver]
            exact([selected, selected], [row["effective_changed"], row["revisit"]], [key, "effective default"])
            for side in ("before", "after"):
                application, = row[side]
                exact([selected, not selected], [bool(application["selected"]), bool(application["skipped"])],
                      [key, "spread occurrence", receiver, side])
    if key.startswith(("refresh.terminal.", "refresh.web.")):
        names = ["Pending", "NoSilentDrop", "nack", "dead_letter"] if ".terminal." in key else ["verify_signature"]
        kind = "Removed" if key.endswith(".0") else "Added"
        require(set(names) <= {end(i["consumer"]) for i in impacts if i["kind"] == kind} and
                all(not (i["lost"] or i["gained"]) for i in impacts), (key, "generated members"))
    if key == "refresh.move.3":
        require(any(i["review"] and end(i["definition"]) == "broker_durable" for i in impacts), "premise review")


def role_sites(f, path, record, point, report):
    # The retained parent ordinal may denote another path to this terminal.
    # Require the local ordered facts first. Join retained marks only by exact paid event.
    if path.startswith(("pay.inline.", "pay.spread.")) and path.split(".")[2] in ("applied", "unapplied"):
        path = ".".join(path.split(".")[:3])
    if path not in f["witnesses"]:
        return
    rows = f["witnesses"][path]
    ordinals = defaultdict(int)
    paid = record["steps"][-1]["link"]["action"][2]
    for row, fact in zip(rows, (x for x in point["facts"] if not x["holds"]), strict=True):
        owner = record["target"] if fact["obligation"] is None else ["Safety", record["family"][0]]
        claim = label(owner)
        exact([row["revision"], row["owner"], row["ordinal"]],
              [record["variant"]["revision"]["digest"], claim, ordinals[claim]], [path, "local ordinal"])
        ordinals[claim] += 1
        exact(paid["id"], point["event"], [path, "exit occurrence"])
        for mark in [row["primary"], *row["related"]]:
            file, start, _, _, end, *_ = mark["site"]
            raw = f["assets"][row["asset"]]["files"][file].encode()
            exact(mark["text"], raw[start:end].decode(), [path, "operand source"])
        if report is None:
            continue
        for (c, _), (origin, w) in report["bindings"]["witnesses"]:
            if c != owner or origin[0] != "Hit":
                continue
            hit = origin[1]["observed"]
            if hit["event"] != paid["id"] or hit["obligation"] != fact["obligation"]:
                continue
            def span(m):
                return [m["site"][i] for i in (0, 1, 4)]
            exact([row["code"], span(row["primary"]), list(map(span, row["related"]))],
                  [w["code"], position(w["primary"]), list(map(position, w["related"]))],
                  [path, "retained role sites"])


def execution_bytes(f, blobs, terminal):
    """Check length framing and the full source, profile, options and submitted request preimage."""
    def number(n):
        return n.to_bytes(8, "big")
    def field(text):
        raw = text.encode()
        return number(len(raw)) + raw
    record = terminal["record"]
    variant = record["variant"]
    owner = variant["owner"]
    request = f["requests"][owner]
    asset = next(a for a in f["assets"].values() if a["revision"] == variant["revision"]["digest"])
    raw = bytes.fromhex(blobs[record["bytes"]])
    prefix = b"faro-checked-execution\0\x01"
    require(raw.startswith(prefix), "execution schema")
    start = len(prefix)+8
    stop = start + int.from_bytes(raw[len(prefix):start], "big")
    require(raw[start:stop].startswith(b"faro-compiled-model\0\x01"), "missing model")
    rights = request["grant"]
    exact(["All"]*4, rights["files"], [owner, "replay file grants"])
    data = field("/".join(["operational-f", "Effects", *(s+":All" for s in rights["scope"]), request["selection"]]))
    data += field(asset["revision"]) + field(asset["manifest"]) + number(len(asset["files"]))
    for filename, text in sorted(asset["files"].items()):
        data += field(filename) + field(text)
    for options in (variant["requested"], variant["effective"]):
        data += number(3) + b"".join(number(options[k]) for k in ("max_states", "max_trace_steps", "max_post_violation_states"))
        data += bytes(options[k] for k in ("exhaustive_reachability", "check_vacuity", "validate_bindings"))
    data += field(owner) + number(["Proof", "Mutation", "Sensitivity", "WhatIf", "Refresh"].index(variant["origin"]))
    data += bytes([variant["mutation"] is not None])
    selector = request["claim"]
    data += number(0 if selector == "All" else 1 if selector[0] == "Targets" else 2)
    for group in ([] if selector == "All" else selector[1], request["lift"] if variant["lifted"] else []):
        data += number(len(group)) + b"".join(field(ns) + field(name) for ns, name in group)
    exact(data, raw[stop:stop+len(data)], [owner, "execution request preimage"])
    # Kernel identities are opaque. Preserve their bytes and rejoin repeated roles.
    cursor = stop + len(data)
    for group in (variant["targets"], variant["lifted"]):
        exact(number(len(group)), raw[cursor:cursor+8], [owner, "resolved identity count"])
        cursor += 8
        for _ in group:
            size = int.from_bytes(raw[cursor:cursor+8], "big")
            cursor += 8 + size
            require(size and cursor < len(raw), "truncated identity")
    from disclosure import Transcript
    Transcript(raw, cursor, owner).check(record, terminal["point"])
    return raw[start:stop]


def searches_paid(families):
    # roots::explore shares one entry queue across peer families and seeds.
    # Each nonempty queue enters search::bfs once, even if a later family is pending.
    return len({token(entry) for (entry, _), work in families if work["roots"]})


def work_contract(f, key, private, mode):
    journal, blobs = private["journal"], dict(private["blobs"])
    proofs = [p["proof"] for p in journal["phases"] if p["proof"]]
    builds = searches = launched = assessments = 0
    inner = []
    counts = [(p, 1) for p in proofs]
    for replay in journal["replays"]:
        # exercise restores the observer-off proof after every single script.
        # private_payments instead checks its pair in one shared traversal.
        counts.append((replay["proof"], 2 if len(replay["terminals"]) == 1 else 1))
        for terminal in replay["terminals"]:
            execution_bytes(f, blobs, terminal)
    if journal["stale"] is not None:
        counts.append((journal["phases"][0]["proof"], 1))  # rejected after a fresh traversal
    for proof, copies in counts:
        run = proof["run"]
        report = run["report"]
        assessments += copies
        builds += copies * len(report["bindings"]["builds"]["attempts"])
        searches += copies * searches_paid(run["review"]["work"])
        launched += copies * report["solver"]["reaped"]
        exact(mode == "live", bool(report["solver"]["versions"]), [key, "invocation backend"])
        for _, record in run["review"]["enumeration"]:
            if record[0] == "Requested":
                data = record[1]
                inner.extend(x["trial"] for x in data["proposals"] + data["designated"] if x["trial"])
    for trial in [*inner, *([journal["trial"]] if journal["trial"] else [])]:
        executions(f, trial["plan"]["id"], trial)
        explicit = trial is journal["trial"]
        for n, (work, execution) in enumerate(((trial["original"], trial["before"]),
                                                (trial["candidate"], trial["after"]))):
            copies = 1 if explicit else 2
            assessments += copies
            builds += copies * work["builds"]
            searches += copies * searches_paid(work["families"])
            if execution is None:
                exact("Source", trial["plan"]["site"]["target"][0], [key, "missing execution"])
                continue
            model = execution_bytes(f, blobs, execution)
            if explicit:
                trace = proofs[n]["run"]["report"]["bindings"]["builds"]
                last = [a["result"][1] for a in trace["attempts"] if a["result"][0] == "Ok"][-1]
                compiled = bytes.fromhex(blobs[last["bytes"]])
                if trial["plan"]["site"]["target"][0] == "Source":
                    edit, = f["mutations"][key]["delta"]
                    operand = edit["after" if n else "before"].encode()
                    model += edit["start"].to_bytes(8, "big") + len(operand).to_bytes(8, "big") + operand
                exact(compiled, model, [key, "bound compiled execution"])
    _, compiles, explores, attempts, spawns = private["work"]
    exact([builds, searches], [compiles, explores], [key, "paid builds and entry searches"])
    require(spawns >= launched and attempts >= assessments, (key, "missing worker work"))


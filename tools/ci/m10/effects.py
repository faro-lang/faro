"""M10e independent contracts over typed proof frames and paid event links."""
from collections import Counter, defaultdict
from copy import deepcopy
import json

from actors import compact, natural, revision, vector
from cases import DATA
from effects_contract import challenge_claims, proof_contract
from materialize import ROOT, digest, regular_bytes, require, unique
from operations import Mismatch, exact

PREFIX = "candidate::m10e_tests::"
GROUPS = dict(bounds=57, consent=52, effects=125, fields=218, obligations=65,
              retries=60, sources=101, transport=124)
ORACLE = DATA / "expected/operations/e.json"
PIN = "2074595f664d8193a25abef45ab4f3fd82626828ce749ec1064275db720d0d6d"
LIMITS = [4096, 16384, 65536, 4096, 1000000]
LEAK, INVARIANT = "E_OBLIGATION_LEAK", "E_INVARIANT_VIOLATED"


def registry(mode):
    raw = regular_bytes(ORACLE)
    require(digest(raw) == PIN and mode in ("live", "absent"), "effects oracle")
    data = json.loads(raw, object_pairs_hook=unique)
    primary, members = {}, {}
    refs = 0
    for case, ids in data["cases"].items():
        owned, members[case] = 0, []
        for item in ids:
            if type(item) is dict:
                key, = item.values()
                require(set(item) == {"ref"}, case)
                refs += 1
            else:
                key = item
                spec = data["variants"][key]
                require(key not in primary and spec["validation"] in
                        {"valid", "invalid", "legacy"}, (key, case))
                require(set(spec["expected"]) == {"live", "absent"} and
                            spec["expected"][mode]["mode"] == mode, key)
                primary[key] = dict(spec, id=key, group=key.split(".")[0])
                owned += 1
            members[case].append(key)
        require(owned and len(set(members[case])) == len(ids), case)
    faults = data["fault.5"]
    require(len(members) == 98 and refs == 204 and len(faults) == 6 and
            len({f["id"] for f in faults}) == 6 and
            set(primary) == set(data["variants"]) == {i for m in members.values() for i in m}
            and Counter(x["group"] for x in primary.values()) == GROUPS
            and Counter(x["validation"] for x in primary.values()) ==
            {"legacy": 41, "invalid": 295, "valid": 466}, "effects coverage")
    return primary, members, faults


def location(files, site):
    path, start, line, col, end, last, stop = site
    text = files[path].encode()
    require(vector(site[1:]) and start <= end <= len(text), ("invalid site", site))
    for pos, row, ch in [(start, line, col), (end, last, stop)]:
        before = text[:pos].decode()
        exact([before.count("\n"), len(before.split("\n")[-1].encode("utf-16-le")) // 2],
              [row, ch], [path, pos])
    return text[start:end].decode()


def kind(e):
    return e[4] if isinstance(e[4], str) else e[4][0]


def label(e):
    return e[4][1].strip("'") if kind(e) in ("logic", "env") else kind(e)


def branch(e):
    return e[5][4]


def mask(e):
    return "".join(branch(e)[2:4])


def total(balances):
    return sum(balances[1:4])


def ledger(key, a):
    """Conserve independent counters, including rejected and duplicate assignments."""
    amounts = Counter()
    vectors = [0] * 9
    paid = {}
    for entry, end, cost, frontier, validations, segments, denied in a["work"]:
        require(vector(end) and natural(cost) and cost == total(end) <= LIMITS[-1]
                and natural(frontier) and frontier <= end[4] <= a["effective"][0]
                and end[5] <= LIMITS[2] and natural(validations), (key, entry))
        last = [0] * 6
        for i, (peer, node, actor, start, finish, charges) in enumerate(segments):
            path = [key, "work", entry, i]
            require(vector(start) and vector(finish) and vector(charges, 9)
                    and (node is None or natural(node))
                    and (actor is None or natural(actor) and actor < 2), path)
            exact(last, start, path)
            delta = [y-x for x, y in zip(start, finish)]
            require(min(delta) >= 0 and charges[0] == delta[0] and sum(charges) == delta[1],
                    ("unpaid segment", path))
            if node is not None:
                require(total(delta) <= LIMITS[3], path)
            vectors = [x+y for x, y in zip(vectors, charges)]
            last = finish
            paid[entry, i] = (peer, node, actor, start, finish)
        if a["edition"] != "operational-c":
            exact(last, end, [key, entry, "totals"])
        for i, operation, position, stop, reason, detail, at in denied:
            peer, node, actor, start, finish = paid[entry, i]
            require(vector(at) and all(x <= y <= z for x, y, z in zip(start, at, finish))
                    and reason == "proof_budget" and position and position[-1] < stop,
                    (key, operation, position))
            dim, n, limit = detail
            exact(limit + 1, n, [key, operation, "first unpaid"])
            if dim in ("operation", "entry", "max_states"):
                value = {"operation": total(at) - total(start), "entry": total(at),
                         "max_states": at[4]}[dim]
                exact(limit, value, [key, operation, dim])
        amounts.update(dict(zip(("descriptors", "branches", "typed", "seeds", "states",
                                 "queries"), end)))
    exact(a["queries"], amounts["queries"], [key, "queries"])
    amounts.update(dict(zip(("descriptor", "timer", "crash", "acquire", "channel",
                             "transfer", "group", "applied", "writer"), vectors)))
    return paid, amounts


def fault_ordinals(spec, a):
    """Classify paid edge ordinals before any reverse reachability.

    Only Effects marks edges. Each environment alternative shares its parent,
    actor and source world with an enabled ordinary outcome iff adversarial.
    The two channels can have distinct transfer groups or result values.
    """
    if a["edition"] != "operational-e":
        return []
    key = spec["id"]
    enabled = defaultdict(set)
    for edge in a["events"]:
        if kind(edge) in ("ok", "logic", "conflict", "commit"):
            turn = (tuple(edge[1]), edge[2], edge[3])
            enabled[turn].update(binding[0] for binding in edge[5][5])
    result = []
    for i, edge in enumerate(a["events"]):
        cause = kind(edge)
        # Serialization conflict is a normal rollback. A writer's commit
        # error is adversarial for either applied disposition.
        fault = cause in ("timer", "crash", "commit")
        if cause == "env":
            turn = (tuple(edge[1]), edge[2], edge[3])
            feasible = [binding[0] in enabled[turn] for binding in edge[5][5]]
            require(feasible and all(v == feasible[0] for v in feasible),
                    (key, "mixed feasibility", i))
            exact(feasible[0], edge[5][1], [key, "events", i, 5, 1])
            unresolved = spec["control"].get("action") in ("ack", "nack")
            exact(unresolved, branch(edge)[7], [key, "events", i, 5, 4, 7])
            if unresolved:
                exact(None, edge[10], [key, "events", i, 10])
            # An unresolved broker prefix bypasses edge publication. Ordinary
            # destination budget cuts still record their adversarial bit.
            fault = feasible[0] and not unresolved
        if fault:
            result.append(i)
    return result


def graph(key, files, a, paid):
    """Check all independent incoming identities, including merged destinations."""
    states = {(tuple(f), n): s for f, n, s, worlds in a["states"]}
    require(len(states) == len(a["states"]), (key, "duplicate state"))
    policy = {tuple(f): (actors, {(p[0], p[1]): p for p in plans}, driver)
              for f, actors, plans, driver in a["plans"]}
    seen, exits, traces = set(), {}, {}
    worlds = {(tuple(f), n): w for f, n, s, w in a["states"]}
    exact(len(states), sum(w[1][4] for w in a["work"]), [key, "visited"])
    for entry, end, cost, frontier, validations, segments, denied in a["work"]:
        source_seen = set()
        for i, (peer, node, actor, start, finish, charges) in enumerate(segments):
            if node is None:
                continue
            family = (entry, peer)
            state = states[family, node]
            actors, plans, driver = policy[family]
            if actor is not None:
                flow = state[0][actor][0]
                exact(int(actors[flow][1]), charges[2], [key, "crash", i])
            elif driver and (peer, node) not in source_seen:
                exact([0, 0, 0, 0, 3, 0, 0, 0, 0], charges, [key, "source cursor", i])
                source_seen.add((peer, node))
            else:
                exact(sum(charges), charges[1], [key, "timer", i])
    last = {}

    def event(event_id, family, parent):
        f, n, participant, segment, ordinal, group, index, writer = event_id
        require(f == family and n == parent and (tuple(f), n) in states
                and vector([n, segment, ordinal, group, index], 5), (key, "event", event_id))
        encoded = compact(event_id)
        require(encoded not in seen, (key, "duplicate event", event_id))
        seen.add(encoded)
        peer, node, actor, start, finish = paid[f[0], segment]
        require(peer == f[1] and node == n and total(start) <= ordinal <= total(finish),
                (key, "event payment", event_id))
        return encoded

    for family, actors, plans, driver in a["plans"]:
        for flow, crash, active, steps in actors:
            for step, port, call, tx, decisions, handlers in steps:
                for mark in [call, tx, *(h[-1] for h in handlers)]:
                    if mark is not None:
                        owner, path, start, end = mark
                        require(owner and 0 <= start < end <= len(files[path].encode()), (key, mark))
        exact([[i, pc] for i, actor in enumerate(actors) for pc in range(len(actor[-1]))],
              [plan[:2] for plan in plans], [key, "plan order"])
    for e in a["events"]:
        eid, f, n, actor, cause, ops, ready, tx, abort, after, dest, merged, charges = e
        encoded = event(eid, f, n)
        require(vector(charges, 5) and natural(actor) and type(abort) is type(merged) is bool,
                (key, "edge"))
        previous = last.get(f[0], 0)
        require(eid[3] >= previous, (key, "event order"))
        last[f[0]] = eid[3]
        exact(cause[1:] if kind(e) == "commit" else None, eid[-1], [key, "writer"])
        if dest is not None:
            exact(states[tuple(f), dest], after, [key, "destination", dest])
        else:
            require(not merged, key)
        if kind(e) in ("ok", "logic", "env", "commit", "conflict"):
            before = states[tuple(f), n][0][actor]
            exact(["actor", actor, before[1]], eid[2], [key, "participant"])
            changes, enabled, arm, reads, b, bindings = ops
            ordinal, attempt, local, remote, suppressed, counts, keys, unresolved, published, machines = b
            exact([eid[6], before[2]], [ordinal, attempt], [key, "attempt"])
            require(set(local + remote) <= {"0", "1"} and vector(counts, len(remote))
                    and all(remote[i] == "0" and counts[i] > 0 for i in suppressed)
                    and all(x >= int(bit) for x, bit in zip(counts, remote)),
                    (key, "application", eid))
            plan = policy[tuple(f)][1][before[0], before[1]]
            exact([len(plan[5]), len(plan[6])], [len(local), len(remote)], [key, "axes"])
            if kind(e) in ("ok", "env", "logic"):
                require(cause in [r[0] for r in plan[8]], (key, "outcome"))
            for _, args, _, _ in bindings:
                exact([dict(args)[name] for _, name in plan[7]], keys, [key, "bound key"])
            if changes:
                masks, transforms = changes
                prior, creates, clears, conditional, actual = map(int, masks)
                active = (prior | creates) & ~(clears | conditional)
                for sources_mask, target in transforms:
                    if active & int(sources_mask):
                        active = (active & ~int(sources_mask)) | (1 << target)
                exact(active, actual, [key, "before transfer"])
            if unresolved:
                require(dest is None and not published, (key, "unresolved"))
            if not isinstance(after[0][actor][1], int):
                exits[encoded] = (after, actor, before[2])
    for eid, source, values, accepted, transient, dest, merged in a["deliveries"]:
        f, n, participant = eid[:3]
        event(eid, f, n)
        require(participant[0] == "source" and participant[1] in (0, 1, 2)
                and (not transient or participant[1] == 1)
                and (accepted or dest is None) and (dest is not None or not merged), key)
        if dest is not None:
            s = states[tuple(f), dest]
            require(s[4][3] and s[0], (key, "spawn"))
            require(any(space and space[0][0] == values for space in worlds[tuple(f), dest]),
                    (key, "delivered input"))
    exact([o[0] for o in a["observations"]], [p[0] for p in a["passes"]], [key, "runs"])
    for (f, triggers, hits, nodes), (_, passes, witnesses) in zip(a["observations"], a["passes"]):
        exact([[o[1], o[0]] for o in triggers], [[p[0], p[2]] for p in passes], [key, "passes"])
        for name, node, truth, eid in triggers:
            if eid is not None:
                require(compact(eid) in seen, (key, "trigger", eid))
        for eid, code, steps, terminal in witnesses:
            if terminal is not None and compact(eid) in exits:
                # finish_transition records the actual attempt. The canonical
                # successor clears completed attempt state in operational/edges.
                after, actor, attempt = exits[compact(eid)]
                exact(attempt, terminal[0][actor][2], [key, "terminal attempt"])
                canonical = deepcopy(terminal)
                for slot in canonical[0]:
                    if not natural(slot[1]):
                        slot[2], slot[7], slot[9] = 1, False, []
                exact(after, canonical, [key, "terminal"])
            if eid is not None:
                traces.setdefault(compact(eid), []).append(code)
    return states, traces


def projection(calls):
    """The full pre-transfer modifier observation is distinct from the final mask."""
    return [[label(e), mask(e), e[5][0][0][4], branch(e)[4]] for e in calls]


def expected_projection(table):
    return [[name, bits, str(int(active)), [0] if n == 4 and len(table) == 11 else []]
            for n, name, bits, _, active, *_ in table]


def payment(key, a, amounts, traces, c, tables):
    table = tables[c.get("projection", "pay")]
    incoming = deepcopy(table["incoming"])
    if c.get("reverse"):
        for i in [6, 10]:
            incoming[i:i+2] = reversed(incoming[i:i+2])
    if "prefix" in c:
        limit = a["effective"][0]
        if limit <= 2:
            incoming = incoming[:4]
        for row in incoming:
            if row[-2] >= limit:
                row[-2] = None
    calls = a["events"]
    plan, = a["plans"][0][2]
    exact(c["availability"], [x[0] if type(x[0]) is str else x[0][1].strip("'")
                              for x in plan[8]], [key, "channels"])
    if "resource" in c:
        exact([[[c["resource"]], []]], plan[6], [key, "external"])
        exact([[0, c["key"]]], plan[7], [key, "key"])
    exact(expected_projection(incoming), projection(calls), [key, "modifiers"])
    actual = []
    first = set()
    for e in calls:
        actor = e[9][0][0]
        net = e[9][2][0][0][0]
        exact(net, e[9][1][0][0], [key, "counter"])
        failed = actor[1] == "ok" and actor[4] != "0"
        actual.append([e[2], label(e), mask(e), net, actor[4] != "0",
                       sum(branch(e)[5]), e[10], failed])
        exact([INVARIANT, LEAK] if failed else [], traces.get(compact(e[0]), []),
              [key, "terminal", e[2], e[0][6]])
        if e[10] is not None:
            exact(e[10] in first, e[11], [key, "merge"])
            first.add(e[10])
    exact(incoming, actual, [key, "incoming"])
    if "prefix" not in c:
        exact(table["keys"], amounts["states"], [key, "states"])
        exact(table["queue"], a["work"][0][3], [key, "frontier"])
        exact(table["merged"], sum(e[11] for e in calls), [key, "merged"])
        exact(table["work"], {k: amounts[k] for k in table["work"]}, [key, "work"])
    elif not c["reverse"]:
        require(any(row[-1] for row in a["work"]), (key, "unpaid destination"))


def effects(key, c, a, calls, labels, codes, amounts, traces, tables):
    if "projection" in c or "prefix" in c:
        payment(key, a, amounts, traces, c, tables)
    if "vectors" in c:
        exact(c["vectors"], [mask(e) for e in calls if kind(e) == "env"], [key, "vectors"])
        exact(["1111"], [mask(e) for e in calls if kind(e) == "ok"], [key, "success"])
    if "down" in c or "writers" in c:
        plan = a["plans"][0][2]["writers" in c]
        write = key.startswith("effects.rw_") or "tail_rw" in key
        exact([0, 1, int(write), int(write)], [plan[2], *map(len, plan[3:6])], [key, "access"])
        if "writers" in c:
            exact(c["writers"], [[e[4][1][2], int(e[4][2])] for e in a["events"]
                                 if kind(e) == "commit"], [key, "origins"])
        else:
            exact(c["acquire"], amounts["acquire"], [key, "acquisitions"])
            exact(c["down"], ["1" in mask(e) for e in calls if label(e) == "Down"], [key, "down"])
            exact(c["ok"], "ok" in labels, [key, "normal"])
            exact(write and not c["ok"], "E_PORT_NON_TOTAL" in codes, [key, "totality"])
    if "timeout" in c:
        exact(c["timeout"], [mask(e) for e in calls if label(e) == "Timeout"], [key, "mixed"])
        if "logic_abort" in c:
            declines = [[e[8], e[9][1][0][0], e[9][2][0][0][0], e[9][0][0][8]]
                        for e in calls if label(e) == "CardDeclined"]
            exact([c["logic_abort"]], declines, [key, "declined staged write"])
        commits = [e for e in a["events"] if kind(e) == "commit"]
        exact(c["commit"], [e[4][2] for e in commits], [key, "commits"])
        for e in commits:
            exact([2, 2 * int(e[4][2]), "1"], [e[4][1][2], e[9][2][0][0][0], e[9][0][0][4]],
                  [key, "publication"])
        exact(c["crash"], "crash" in labels, [key, "crash"])
    if "first" in c:
        exact(c["first"], [mask(e) for e in calls if label(e) == "Timeout" and e[2] == 0],
              [key, "first failure"])
        if "disable" in c:
            require(all(kind(e) != c["disable"] for e in calls), key)
        if "creates" in c:
            require(all(e[5][0][0][1] == "0" for e in calls if label(e) == "Timeout"), key)
    if "suppression" in c:
        exact(c["suppression"], any(branch(e)[4] for e in calls), [key, "suppression"])
        require(all(not branch(e)[4] for e in calls if branch(e)[1] == 1), key)
    if "actors" in c:
        exact(c["actors"], sorted({e[3] for e in calls}), [key, "slots"])
    if "calls" in c:
        exact(c["calls"], sorted({e[0][2][2] for e in calls}), [key, "steps"])
    if "keys" in c:
        exact(c["keys"], [v[1] for v in a["plans"][0][2][0][7]], [key, "keys"])
    if "timeouts" in c:
        counts = Counter(branch(e)[1] for e in calls if kind(e) == "env")
        exact(c["timeouts"], [counts[n] for n in range(1, 4)], [key, "chains"])
        for e in calls:
            d = branch(e)
            require(all(n <= 1 for n in d[5]), key)
            exact([i for i, n in enumerate(d[5]) if n > int(d[3][i])], d[4], [key, "history"])
    if "failure" in c:
        exact(c["failure"] == "ordinary", "env" in labels, [key, "restored errors"])
        require("ok" in labels, key)
        if c["failure"] == "inactive":
            require(any(g[-1] == "missing_failure_behavior" for g in a["gaps"]), key)
    if "omit" in c:
        require(any(g[-1] == c["omit"] for g in a["gaps"]), (key, c["omit"]))


def retries(key, c, a, calls, labels):
    if "limits" in c:
        for i, (n, tag) in enumerate(c["limits"]):
            observed = set()
            for e in calls:
                if e[0][2][2] != i or kind(e) != "env":
                    continue
                attempt = branch(e)[1]
                observed.add(attempt)
                after = e[9][0][e[3]]
                if label(e) == tag and attempt < n:
                    exact([i, attempt+1], after[1:3], [key, "retry", i, attempt])
                    if c["owner"] == "lock":
                        require(any(e[9][5]), (key, "lost enclosing lock"))
                else:
                    require(not natural(after[1]) and not any(e[9][5]), (key, "catch"))
            exact(list(range(1, n+1)), sorted(observed), [key, "attempts", i])
    if c.get("owner") == "transaction":
        attempts = c["attempts"]
        origins, failures = defaultdict(list), defaultdict(set)
        for e in a["events"]:
            if kind(e) != "commit" and label(e) != "Busy":
                continue
            pc, _, attempt = e[6][0][e[3]][1:4]
            after = e[9][0][e[3]]
            require(after[8] is None and not any(e[9][6]), (key, "release"))
            if kind(e) == "commit":
                origins[attempt].append([e[4][1][2], int(e[4][2])])
            else:
                failures[attempt].add(pc)
                if pc == 0:
                    expect = {"goto": 3, "retry": "ok", "rethrow": ["env", "'Busy'"]}
                    exact(expect[c["inner"]], after[1], [key, "inner", attempt])
                    continue
            if attempt < attempts:
                exact([0, attempt+1], [after[1], after[3]], [key, "restart"])
            else:
                exact(["env", "'Busy'"], after[1], [key, "exhaustion"])
        exact(list(range(1, attempts+1)), sorted(origins), [key, "transaction attempts"])
        for attempt in range(1, attempts+1):
            exact([0, 1], sorted(failures[attempt]), [key, "immediate", attempt])
            exact(c["origins"], origins[attempt], [key, "commit", attempt])
    if "conflicts" in c:
        conflicts = [e for e in a["events"] if kind(e) == "conflict"]
        exact(list(range(1, c["conflicts"]+1)), sorted({e[6][0][e[3]][3] for e in conflicts}),
              [key, "conflict"])
    if "isolation" in c:
        if c["isolation"] == "three":
            require(any(g[-2] == "proof_budget" for g in a["gaps"]), key)
        else:
            exact(c["isolation"] == "strict", "conflict" in labels, [key, "isolation"])


def obligations(key, c, a, calls, labels, codes, traces):
    if "transform" in c:
        transforms = [e[5][0] for e in calls if e[5][0] and e[5][0][1]]
        require(transforms, key)
        for (prior, _, _, _, observed), steps in transforms:
            exact([c["transform"], [["5", 1]]], [[int(prior), int(observed)], steps],
                  [key, "transform"])
    if "outbox" in c:
        plan = a["plans"][0][2][-1]
        exact(c["write"], bool(plan[4]), [key, "outbox writer"])
        exact(c["outbox"], any(e[5][0] and e[5][0][1] for e in calls), [key, "handoff"])
        expected = key.rsplit(".", 1)[1] in ("outbox_direct", "outbox_manual", "outbox_no_grant",
                                              "outbox_unlocked")
        exact(expected, "E_DETERMINISTIC_ESCALATION" in codes, [key, "escalation"])
    if "trigger" in c:
        require(any(p[1] == c["trigger"] for _, passes, _ in a["passes"] for p in passes),
                (key, "invariant trigger"))
        require(any((e[9][3] if c["scope"] == "async" else e[9][0][0][4]) != "0"
                    for e in calls), (key, "obligation scope"))
    if "compensate" in c:
        require(any(e[5][0][0][0] == "1" and e[5][0][0][3:] == ["1", "0"] for e in calls), key)
        require(any(label(e) == "Down" and e[5][0][0][4] == "1" for e in calls), key)
        exact(c["crash"], "crash" in labels, [key, "crash"])
    if "exempt" in c:
        pairs = 0
        for e in a["events"]:
            actor = e[9][0][e[3]]
            if natural(actor[1]) or actor[4] == "0":
                continue
            pairs += 1
            hits = traces.get(compact(e[0]), [])
            require(INVARIANT in hits, key)
            exact(not (c["exempt"] and type(actor[1]) is list), LEAK in hits, [key, "leak"])
        require(pairs, key)
    if "cleanup" in c:
        clears = [e for e in calls if e[5][0][0][2] == "1"]
        exact(c["cleanup"], bool(clears), [key, "cleanup"])
        require(all(e[9][0][e[3]][4] == "0" for e in clears), key)
        leaks = [e for e in calls if e[9][0][e[3]][1] == "ok" and LEAK in traces.get(compact(e[0]), [])]
        exact(not c["cleanup"], bool(leaks), [key, "leaks on normal exit"])
    if "fire" in c or "timer" in c:
        if c.get("guard"):
            require(any(g[-1] == "timer_effect" for g in a["gaps"]), key)
        else:
            exact(c.get("fire", c.get("timer")), "timer" in labels, [key, "timer"])
    if "lease" in c:
        exact(sorted(c["lease"]), sorted({label(e) for e in calls if kind(e) == "logic"}),
              [key, "lease outcomes"])
    if "mail" in c:
        require(all(not branch(e)[4] for e in calls), key)
        require(any(branch(e)[1] == 2 and branch(e)[5] == [2] for e in calls), key)
    if "result" in c:
        values = set()
        for e in calls:
            for _, args, result, _ in e[5][5]:
                exact(dict(args)["x"], result, [key, "postcondition"])
                values.add(result)
        exact(c["result"], sorted(values), [key, "typed results"])
    if "inert" in c:
        exact([[], [], [], []], [a[k] for k in ("events", "states", "work", "plans")], [key])


def sources(key, c, a, amounts, states, tables):
    deliveries = a["deliveries"]
    ready, repeat, duplicate = [[d for d in deliveries if d[0][2][1] == i] for i in range(3)]
    hits = [h[1] for o in a["observations"] for h in o[2]]
    def target(d):
        return states[tuple(d[0][0]), d[5]]
    if "typed" in c:
        exact(c["typed"], amounts["typed"], [key, "typed"])
        exact([[i, ["int", str(i)], i == 0] for i in range(c["typed"]+1)],
              [[d[0][5], dict(d[2])["msg"], d[3]] for d in ready], [key, "assigned"])
        denied = [r for w in a["work"] for r in w[-1] if r[1] == "delivery"]
        exact(c["suffix"], [denied[0][2][2], denied[0][3]] if denied else [], [key, "suffix"])
    if "limit" in c:
        caps = {g[-1][0]: str(g[-1][1]) for g in a["gaps"] if g[-2] == "proof_budget"}
        exact(c["limit"], caps, [key, "bounds"])
        if not caps:
            require(ready and ready[0][3], key)
    if "width" in c:
        count = c["first_denied"]
        exact([format(i, "0128b") for i in range(count)],
              [branch(e)[3] for e in a["events"] if kind(e) == "env"], [key, "vectors"])
        denied, = [r for w in a["work"] for r in w[-1] if r[1] == "disposition"]
        exact([count, *map(int, format(count, "0128b"))], denied[2][2:], [key, "first unpaid"])
    if "ready" in c:
        if "prerequisite" in c:
            require(any(g[-2:] == ["proof_budget", c["prerequisite"]] for g in a["gaps"]), key)
        exact(c["ready"], bool(ready), [key, "dispatch"])
        exact(c["duplicate"], bool(duplicate), [key, "duplicate"])
        for d in ready:
            s = target(d)
            exact([1, 1, str(int(c["pending_bit"]))], [*s[4][3:5], s[3]], [key, "masks"])
        if c["ordinary"]:
            require(repeat and not repeat[0][4] and target(repeat[0])[4][2] == 1, key)
    if "block" in c:
        require(a["gaps"], (key, c["block"]))
        if "bounds" in c:
            exact(sorted(c["bounds"]), sorted([g[-1] for g in a["gaps"]
                                               if g[-2] == "proof_budget"]), [key, "source caps"])
    if "accept" in c:
        exact([[i == 1, accepted] for i, accepted in enumerate(c["accept"])],
              [[dict(d[2])["msg"], d[3]] for d in ready], [key, "Bool"])
        for d in deliveries:
            if d[3]:
                require(dict(d[2])["msg"] is True or c["accept"][0], key)
    if "pending" in c:
        declared = c["pending"]
        ack = c["replay"] == "ack"
        s = target(ready[0])
        exact([1, 1, str(int(declared))], [*s[4][3:5], s[3]], [key, "spawn"])
        ok = [e for e in a["events"] if e[9][0][0][1] == "ok"]
        require(ok, key)
        for e in ok:
            after = e[9]
            exact([0, int(not (ack and declared)), str(int(declared and not ack))],
                  [*after[4][3:5], after[3]], [key, "after"])
        if ack:
            # A sibling Busy can still rethrow before the ack step.
            ack_nodes = {(tuple(e[1]), e[10]) for e in ok}
            require(repeat and all((tuple(d[0][0]), d[0][1]) not in ack_nodes
                                   and d[4] for d in repeat), (key, "ack escape"))
        else:
            require(any(d[4] == (c["replay"] == "transient") for d in repeat), key)
    if "hit" in c:
        require(c["hit"] in hits, (key, hits))
        if key != "sources.guard_open":
            require(any(h[4] and h[1] == c["hit"] for o in a["observations"] for h in o[2]), key)
    if "graph" in c:
        graph_id = c["graph"]
        if graph_id == "closed":
            table = tables["closed"]
            ordered = [[e[2], label(e), e[10]] for e in a["events"]]
            ordered += [[d[0][1], "transient" if d[4] else "ready", d[5]] for d in deliveries]
            exact(table["incoming"], sorted(ordered, key=lambda e: e[0]), [key, "graph"])
            exact(table["deferred"], [n for f, n in a["inescapable"]], [key, "deferred"])
            exact(table["leak"], hits, [key, "hits"])
            exact(table["keys"], len(states), [key, "keys"])
            exact(table["work"], {k: amounts[k] for k in table["work"]}, [key, "work"])
        elif graph_id == "escape":
            require(a["deferred"] and not a["inescapable"], key)
        elif graph_id == "crash_escape":
            require(a["inescapable"] and hits.count(LEAK) >= 2, key)
        else:
            require(not a["inescapable"] and any(w[-1] for w in a["work"]), key)
    if "wave" in c:
        wave = c["wave"]
        if wave.startswith("mixed"):
            require(duplicate, (key, "missing duplicate"))
            ends = [e[9][4] for e in a["events"] if e[9][4][3] == 0]
            require(any(ss[5:] == [True, wave == "mixed_crash"] for ss in ends), key)
        else:
            expected = wave in ("wave_retry", "goto_env", "wave_pendingless")
            exact(expected, any(d[4] for d in repeat), [key, "transient"])
            if wave == "wave_forced":
                exact([LEAK], hits, [key, "forced"])
                exact([4, 16], a["work"][0][1][4:5] + a["work"][0][2:3], [key, "work"])


def transport(key, c, a, calls, labels, states):
    if "action" not in c:
        return
    deliveries = a["deliveries"]
    exact(c["source"], bool(deliveries), [key, "source"])
    if c["source"]:
        require(any(g[-1] == "source_uncovered_slots" for g in a["gaps"]), (key, "slot one"))
        require(not a["inescapable"], (key, "partial graph"))
        ready = [d for d in deliveries if d[0][2][1] == 0 and d[3]]
        require(ready, key)
        for d in ready:
            s = states[tuple(d[0][0]), d[5]]
            previous = states[tuple(d[0][0]), d[0][1]]
            exact([previous[4][0] + 1, 0, 0, 1, 1], s[4][:5], [key, "new wave"])
            exact(not c["terminal"], s[3] != "0", [key, "pending"])
            require(any(v[0] and v[0][0] == before[0][0] + c["counter"]
                        for before, v in zip(previous[2], s[2])) ,
                    (key, "delivery counter"))
        if c["webhook"]:
            require(any(d[0][2][1] == 2 and d[3] for d in deliveries), (key, "duplicate"))
        if c["action"] == "inspect" and not c["terminal"]:
            hits = [h[1] for o in a["observations"] for h in o[2]]
            require(LEAK in hits, (key, "safety"))
            exact(key != "transport.no_enforce", INVARIANT in hits, [key, "NoSilentDrop"])
    if c["action"] == "inspect":
        return
    plans = [p for _, _, rows, _ in a["plans"] for p in rows if p[-1]]
    require(plans and all(p[-1][5] == c["action"] for p in plans), (key, "broker"))
    if c["action"] == "publish":
        require(not deliveries and all(branch(e)[2] == "" and
                branch(e)[8] == (branch(e)[3] == "1") for e in calls), key)
        if key == "transport.publish":
            m = plans[0][-1][4]
            exact([[n, name, accepted, 1 if accepted else n] for n in (0, 1)
                   for name, accepted in (("ok", True), ("env", False), ("env", True))],
                  [[e[6][1][m][0], kind(e), branch(e)[8], e[9][1][m][0]] for e in calls],
                  [key, "acceptance"])
    if c["action"] in ("ack", "nack"):
        exact(c.get("attempts") != 1, "ok" in labels, [key, "pre-cap success"])
        require("env" in labels, key)
        for e in calls:
            require(not branch(e)[8], key)
            if kind(e) == "env":
                require(branch(e)[7] and e[10] is None and e[6][1:4] == e[9][1:4], key)
            elif kind(e) == "ok":
                exact(c["action"] == "ack", e[9][3] == "0", [key, "resolution"])
        exact(key == "transport.nack_three" or key.startswith("fields.attempt_message_"), any(label(e) == "MaxRetriesExhausted"
                                                for e in calls), [key, "cap"])
    if c["action"] == "dead_letter":
        require("ok" in labels and "env" not in labels, key)
        if "dlq" in c:
            exact(not c["dlq"], any(g[-1] == "missing_failure_behavior" for g in a["gaps"]),
                  [key, "DLQ"])


def validate_item(spec, item, mode, tables):
    key, c = spec["id"], spec["control"]
    exact({k: spec[k] for k in ("id", "group", "request")},
          {k: item[k] for k in ("id", "group", "request")}, [key])
    require(set(item) == {"id", "group", "source", "request", "actual"}, key)
    if spec["validation"] == "legacy":
        return validate_legacy(spec, item, mode)
    files, a = item["source"], item["actual"]
    r = spec["request"]
    require(digest(compact(files).encode()) == spec["source_digest"], (key, "source"))
    manifest = regular_bytes(ROOT / "learn/snippets/first-spec/faro.toml").decode().replace(
        '"0.2"', '"0.3"')
    exact(spec["revision"], revision(files, manifest), [key, "revision"])
    base = dict(identity=dict(mode=mode, capability=r["capability"],
                              source_digest=spec["source_digest"]),
                revision=spec["revision"], validation=spec["validation"].upper(),
                diagnostics=spec["diagnostics"], owners=[], queries=0, verdict=None)
    exact(spec["diagnostics"], a["diagnostics"], [key, "diagnostics"])
    for code, primary, related in a["diagnostics"]:
        location(files, primary)
        for site in related:
            location(files, site)
    if spec["validation"] == "invalid" or "request_error" in c:
        if "request_error" in c:
            base.update(error=c["request_error"], searches=0)
        else:
            exact(spec["codes"], [r[0] for r in a["diagnostics"]], [key, "diagnostics"])
        exact(base, a, [key])
        return
    expected = spec["expected"][mode]
    default = r.get("options") == "default"
    requested = [r.get("max_states", 100000), 12 if default else "usize::MAX",
                 False, not default, 4096, True]
    effective = [requested[0], "usize::MAX", False, True, 4096, False]
    edition = dict(Effects="operational-e", Operational="operational-c",
                   Actors="operational-d", Reference="checked-m9i-1")[r["capability"]]
    limits = [] if edition == "checked-m9i-1" else LIMITS
    base.update(requested=requested, effective=effective, edition=edition, limits=limits,
                backend=expected["backend"], transcript=expected["transcript"])
    if "field" in c:
        base["field"] = c["field"]
    extra = {"selected", "skipped", "proof_diagnostics", "omissions", "reason_set"}
    if limits:
        extra.update(("states", "work", "events", "plans", "deliveries", "directions", "gaps",
                      "faults", "deferred", "inescapable", "passes", "observations"))
    if edition == "operational-e":
        extra.update(("full_witnesses", "edge_steps", "delivery_steps", "gap_related"))
    exact(sorted(set(base) | extra), sorted(a), [key, "observation fields"])
    for field in sorted(base.keys() - {"diagnostics", "owners", "verdict"}):
        exact(base[field], a[field], [key, field])
    faults = fault_ordinals(spec, a)
    if limits:
        exact(faults, a["faults"], [key, "faults"])
    proof_contract(spec, files, a, faults)
    for row in a["proof_diagnostics"]:
        primary, related = row[-2:]
        if primary is not None:
            location(files, primary)
        for site in related:
            location(files, site)
    for gap in a.get("gaps", []):
        location(files, gap[4])
    if not limits:
        return
    paid, amounts = ledger(key, a)
    if "prior" in c:
        require(a["gaps"], (key, "expected omission"))
        return
    states, traces = graph(key, files, a, paid)
    calls = [e for e in a["events"] if kind(e) in ("ok", "env", "logic")]
    labels = {kind(e) for e in a["events"]}
    codes = {row[0] for row in a["proof_diagnostics"]}
    effects(key, c, a, calls, labels, codes, amounts, traces, tables)
    retries(key, c, a, calls, labels)
    obligations(key, c, a, calls, labels, codes, traces)
    sources(key, c, a, amounts, states, tables)
    transport(key, c, a, calls, labels, states)


def validate_effects(records, mode):
    primary, members, _ = registry(mode)
    crosswalk(primary["fields.crosswalk"]["request"]["sites"])
    require(records.keys() == primary.keys(), "effects variants")
    tables = json.loads(regular_bytes(ORACLE), object_pairs_hook=unique)["tables"]
    for key, spec in primary.items():
        try:
            validate_item(spec, records[key], mode, tables)
        except (KeyError, TypeError, IndexError, ValueError) as error:
            raise ValueError(f"{key}: {error}") from error
    return members


def challenges(records, mode):
    validate_effects(records, mode)
    return challenge_projection(records, mode)


def challenge_projection(records, mode):
    primary, _, faults = registry(mode)
    tables = json.loads(regular_bytes(ORACLE), object_pairs_hook=unique)["tables"]
    results = {}
    for fault in faults:
        key, path = fault["record"], fault["path"]
        control = records[key]
        a = control["actual"]
        mutant = deepcopy(control)
        edges = mutant["actual"]["events"]
        table = tables[primary[key]["control"]["projection"]]
        expected = expected_projection(table["incoming"])
        exact(expected, projection(edges), [key])
        before = projection(edges)[path[0]]
        if fault["mismatch"] == "suppression":
            b = branch(edges[path[0]])
            b[3:6] = ["0", [0], [0]]
        elif len(path) == 1:
            edges.pop(path[0])
        else:
            before = before[path[1]]
            if path[1] == 2:
                edges[path[0]][5][0][0][4] = fault["after"]
            else:
                branch(edges[path[0]])[4] = fault["after"]
        exact(fault["before"], before, path)
        for field in ("owners", "verdict"):
            exact(a[field], mutant["actual"][field], [field])
        # A local round trip binds both changed typed trees. This is separate
        # from the process join checked when ingesting the immutable control.
        test = PREFIX + mutant["group"]
        observation = compact(mutant)
        evidence = compact(mutant["actual"])
        join = physical_join(mode, test, key, observation, evidence)
        recovered = json.loads(observation, object_pairs_hook=unique)
        exact(json.loads(evidence, object_pairs_hook=unique), recovered["actual"], [key])
        changed = projection(recovered["actual"]["events"])
        try:
            exact(expected, changed, [])
        except Mismatch as mismatch:
            if fault["mismatch"] == "suppression":
                exact([path[0], 1], mismatch.path, ["wrong rejection"])
                exact(fault["after"], changed[path[0]], path)
            elif len(path) == 1:
                exact(expected[:path[0]] + expected[path[0]+1:], changed, ["missing disposition"])
            else:
                exact(path, mismatch.path, ["wrong rejection"])
                exact(fault["after"], mismatch.actual, path)
            results[fault["id"]] = dict(control=key, path=path, aggregate=a["verdict"],
                before=before, after=fault["after"], mismatch=fault["mismatch"],
                owner=next(row for row in a["owners"] if row[0] == "Safety(checkout)"),
                rejected=True, verdict=None, local_join=join)
        else:
            raise ValueError("accepted corruption " + fault["id"])
    return results


def validate_legacy(spec, item, mode):
    key, files = spec["id"], item["source"]
    manifest = regular_bytes(ROOT / "learn/snippets/first-spec/faro.toml").decode().replace(
        '"0.2"', '"0.3"')
    exact([spec["source_digest"], spec["revision"], spec["expected"][mode]],
          [digest(compact(files).encode()), revision(files, manifest), item["actual"]], [key])


def physical_join(run, test, key, observation, raw):
    parts = (run, test, key, observation, raw)
    return digest(b"".join(len(b).to_bytes(8, "little") + b for b in map(str.encode, parts)))


def checked(row, run, spec, mode):
    key = spec["id"]
    require(list(row) == ["test", "join", "observation", "raw"] and
            row["test"] == PREFIX + spec["group"], ("effect frame", key))
    obs = row["observation"]
    exact(physical_join(run, row["test"], key, obs, row["raw"]), row["join"], [key, "join"])
    item = json.loads(obs, object_pairs_hook=unique)
    raw = json.loads(row["raw"], object_pairs_hook=unique)
    require(set(raw) == {"id", "mode", "manifest", "revision", "actual_digest", "stage",
                         "evidence"}, (key, "raw fields"))
    prefix = ('{"id":"' + key + '","group":"' + spec["group"] + '","source":'
              + compact(item["source"]) + ',"request":' + compact(spec["request"]) + ',"actual":')
    require(obs.startswith(prefix) and obs.endswith("}"), (key, "request"))
    actual = obs[len(prefix):-1]
    manifest = regular_bytes(ROOT / "learn/snippets/first-spec/faro.toml").decode().replace(
        '"0.2"', '"0.3"')
    exact([key, mode, manifest, spec["revision"], digest(actual.encode())],
          [raw[k] for k in ("id", "mode", "manifest", "revision", "actual_digest")], [key, "raw"])
    head, sep, body = raw["evidence"].partition("\n")
    exact(["\n", actual+"\n"], [sep, body], [key, "raw content"])
    backend, sep, request = head.partition(" request=")
    exact([" request=", compact(spec["request"])], [sep, request], [key, "raw request"])
    if spec["validation"] == "legacy":
        exact(["shipping", "shipping=0.2"], [raw["stage"], backend], [key])
    else:
        require((backend.startswith('solver=Some("') and backend.endswith('/z3")'))
                if mode == "live" else backend == "solver=None", (key, "solver"))
        exact(spec["stage"], raw["stage"], [key, "stage"])
    return item


def execute_effects(out, env, run, mode, commands):
    from check_m9 import check_run
    from compare import command, frame, listing
    from mutations import reject
    directory = out / "effects"
    directory.mkdir(mode=0o700)
    args = ["cargo", "test", "--locked", "--offline", "-p", "faro_engine", "--features",
            "m9-stage", "--lib", "--", PREFIX]
    tests = [PREFIX + group for group in sorted(GROUPS)]
    for phase in ("list", "execute"):
        log = out / ("effects." + phase)
        options = ["--list"] if phase == "list" else []
        with log.open("xb") as stream:
            command([*args, *options], commands, cwd=ROOT, stdout=stream,
                    env=dict(env, M10_RUN=run, M10_OPERATIONS=str(directory)))
        if options:
            listing(log.read_text(), tests)
            require(not any(directory.iterdir()), "early effects evidence")
        else:
            check_run(log.read_text(), tests)
    require([c["argv"] for c in commands] == [[*args, "--list"], args] and
            [c["exit"] for c in commands] == [0, 0] and
            commands[0]["sha256"] == commands[1]["sha256"], "effects commands")
    primary, _, _ = registry(mode)
    require({p.name for p in directory.iterdir()} == primary.keys(), "effects inventory")
    records, joins = {}, {}
    tables = json.loads(regular_bytes(ORACLE), object_pairs_hook=unique)["tables"]
    for key, spec in primary.items():
        row = frame(directory / key, run)
        records[key] = checked(row, run, spec, mode)
        if key in ("effects.reads_duplicate", "consent.flow_veto", "effects.pay", "transport.ack",
                   "sources.peer_process", "sources.wave_forced",
                   "retries.retry_unknown", "retries.ledger_strict"):
            challenge_claims(row, run, spec, mode, tables, checked, physical_join, validate_item)
        joins[key] = {"test": row["test"], "join": row["join"], "file": "effects/" + key}
        if key == "effects.pay":
            reject("stale run", frame, directory / key, run + "x")
            reject("out of order", checked, dict(reversed(list(row.items()))), run, spec, mode)
            reject("extra field", checked, dict(row, extra=""), run, spec, mode)
            reject("missing field", checked, {k: v for k, v in row.items() if k != "raw"},
                   run, spec, mode)
            reject("changed evidence", checked, dict(row, raw=row["raw"]+" "), run, spec, mode)
            reject("wrong group", checked, row, run, primary["consent.pay"], mode)
            reject("wrong mode", checked, row, run, spec, "absent" if mode == "live" else "live")
            raw = json.loads(row["raw"], object_pairs_hook=unique)
            raw["evidence"] += " "
            altered = compact(raw)
            join = physical_join(run, row["test"], key, row["observation"], altered)
            reject("recomputed raw", checked, dict(row, raw=altered, join=join), run, spec, mode)
    validate_effects(records, mode)
    (out / "effects-index.json").write_text(json.dumps(joins, sort_keys=True))
    (out / "effects-commands.json").write_text(json.dumps(commands))
    return records


def crosswalk(sites):
    """Match retired operands at authenticated catalog sites, independent of fixture names."""
    from materialize import FARO_PIN, index_rows
    files, actual = {}, []
    for row in index_rows(ROOT, FARO_PIN):
        path = row["source"]
        if not (path.startswith("examples/") and path.endswith(".faro")):
            continue
        data = regular_bytes(ROOT / path)
        require(digest(data) == row["sha256"], ("crosswalk bytes", path))
        lines = data.decode().splitlines()
        for n, line in enumerate(lines, 1):
            if any(mark in line for mark in ("[uk]", "[effects:", "[cleanup_via:")):
                actual.append(dict(path=path, line=n, text=line, sha256=row["sha256"]))
        name = path.split("/")[-1][:-5]
        if name in {"checkout", "audit", "tokens", "engine", "query", "iam", "oauth", "host"}:
            require(name not in files, name)
            files[name] = lines
    exact(sites, actual, ["risk.13", "sites"])
    require(len(sites) == 12, "risk.13 inventory")
    for line, owner, member, call in [(106, "password_hasher", "argon2_hash", 234),
                                      (183, "mailer", "send_password_changed_email", 273)]:
        iam = files["iam"]
        require(f"component {owner} " in iam[line-2] and f"port {member}(" in iam[line]
                and f"{owner}.{member}(" in iam[call-1], ("IAM", owner))
    require("user_id: input.user_id" in iam[272] and "SmtpUnavailable" in iam[186],
            "mail failure or key")
    for file, line, table, column in [("checkout", 41, "inventory_holds", "order_id"),
                                      ("checkout", 68, "reconciliation_outbox", "order_id"),
                                      ("tokens", 36, "refresh_families", "family_ref")]:
        require(f"schema {table} " in files[file][line-3] and
                f"[uk] {column}:" in files[file][line-1], ("legacy key", table))
    for file, n, obligation, discharge, caller, calls in [
            ("checkout", 80, "StockObligation", 159, "checkout", [429, 484]),
            ("checkout", 83, "ChargeObligation", 214, "checkout", [418, 474]),
            ("checkout", 86, "RefundInFlight", 270, "checkout", [498]),
            ("audit", 33, "SecurityAuditObligation", 49, "oauth", [198]),
            ("tokens", 68, "RevokeFamilyObligation", 170, "oauth", [189]),
            ("engine", 28, "SolverFrameOpen", 101, "host", [400, 424]),
            ("query", 55, "ScratchPatchObligation", 86, "host",
             [555, *range(560, 582, 3), 667, *range(672, 697, 3)])]:
        lines = files[file]
        path = lines[n-1].removeprefix("[cleanup_via: ").removesuffix("]")
        owner, port = path.split(".")
        require(lines[n].endswith("obligation " + obligation)
                and any(f"component {owner} " in line for line in lines[:discharge])
                and any(f"port {port}(" in line for line in lines[discharge-10:discharge])
                and f"discharges_if_active [{obligation}]" in lines[discharge-1], path)
        exact(calls, [i for i, line in enumerate(files[caller], 1) if path + "(" in line],
              ["risk.13", path])

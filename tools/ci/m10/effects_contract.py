"""M10e claim and trace contracts over the paid graph.

There is no search here. A transition already paid for has one known parent,
a recorded outcome, and a committed result. Project the observations due at
that step, including losing paths into merged keys. For state predicates the
first incoming path owns the prefix. Source coordinates and expected claims
are frozen from the authored fixture texts in the shared mode contract.
"""
from collections import defaultdict
from copy import deepcopy
import json
import re

from actors import compact, natural
from materialize import digest, require
from operations import Mismatch, exact

LEAK = "E_OBLIGATION_LEAK"
INVARIANT = "E_INVARIANT_VIOLATED"
UNKNOWN = "W_UNKNOWN_VERDICT"


def framing(namespace, *parts):
    """Produce kernel identities from authored names without decoding observed IDs."""
    def frame(text):
        return f"{len(text.encode())}:{text}"

    names = namespace.split("::")
    result = f"n{len(names)}:" + "".join(map(frame, names)) + f"d{len(parts)}:"
    for kind, name, *generated in parts:
        origin = "Instance" if kind == "Generator" else "Authored"
        if generated:
            origin = 'Product { rule: "' + generated[0] + '", version: "0.3", role: "' + name + '" }'
        result += frame(kind) + frame(origin) + frame(name)
    return result


def unique_sites(sites):
    result = []
    for site in sites:
        if site is not None and site not in result:
            result.append(site)
    return result


class Authored:
    def __init__(self, spec, files):
        self.spec = spec
        self.key = spec["id"]
        self.control = spec["control"]
        self.ns, self.path, self.generator, self.steps = spec["bindings"]
        self.text = files[self.path].encode()
        self.flows = {self.top("Flow", f): f for f in self.steps}
        self.obligations = [self.identity("Top(Obligation)", n) for n in spec["obligations"]]
        self.inv, self.trigger = spec["invariant"] or (None, None)
        self.inv_id = self.identity("Top(Invariant)", self.inv) if self.inv else None
        self.tx = "guard" if self.key.startswith("effects.tx") else "change"

    def top(self, kind, name):
        return framing(self.ns, ("Top(" + kind + ")", name))

    def identity(self, kind, name):
        if not self.generator:
            return framing(self.ns, (kind, name))
        rule = "std::http::webhook" if self.generator == "Paid" else "std::bus::message"
        return framing(self.ns, ("Generator", self.generator), (kind, name, rule))

    def component(self, name):
        return "Generator" if name in {"Paid", "OrderCreated", "DeadLetters"} else "Top(Component)"

    def port(self, component, name):
        if self.component(component) == "Generator":
            return self.identity("Port", name)
        return framing(self.ns, ("Top(Component)", component), ("Port", name))

    def check_policy(self, actor):
        flow = self.flows[actor[0]]
        steps = self.steps[flow]
        expected = []
        for step, component, port, _, start, end, _ in steps:
            key = framing(self.ns, ("Top(Flow)", flow), ("Step", step))
            expected.append([key, [self.port(component, port), self.path, start, end]])
        exact(expected, [[s[0], s[2]] for s in actor[3]], [self.key, "policy", flow])
        return steps

    def site(self, start, end):
        def position(n):
            before = self.text[:n].decode()
            return [n, before.count("\n"), len(before.split("\n")[-1].encode("utf-16-le")) // 2]
        return [self.path, *position(start), *position(end)]

    def token(self, pattern, index=0):
        match = list(re.finditer(pattern.encode(), self.text))[index]
        return self.site(*match.span(1))

    def declaration(self, role, name):
        if self.generator and name in ("Pending", "NoSilentDrop", "ack", "dead_letter", "nack"):
            role = "webhook" if self.generator == "Paid" else "message"
            name = self.generator
        return self.token(r"\b" + role + r" (" + name + r")\b")

    def render(self, actors, steps, state, edge):
        """Check trace labels against the scheduled actor, outcome and retry disposition."""
        eid, _, _, slot, _, operands, _, _, aborted, after, *_ = edge
        cause = edge[4]
        kind = cause if isinstance(cause, str) else cause[0]
        if kind == "timer":
            timer = "expires" if "lease" in self.key else "close"
            return [self.ns, "env", timer, 0, f"timer {timer} slot {cause[2]}"], ["timer", cause[1]]
        flow, pc, attempt, tx_attempt = state[0][slot][:4]
        actor = actors[flow]
        name = self.flows[actor[0]]
        step, component, port = steps[flow][pc][:3]
        callee = framing(self.ns, (self.component(component), component)) + "." + port
        operation = actor[3][pc]
        tx = "change_again" if step in ("read_again", "write_again") else self.tx
        provenance = ["call", flow, operation[1]]
        target = after[0][slot]
        if kind == "crash":
            provenance = ["crash", flow]
            action = ("actor crashed mid-transaction (rolled back)" if state[0][slot][8]
                      else "actor crashed before step")
        elif kind == "lock":
            action = "waiting after partial acquisition"
        elif kind == "ok":
            action = callee + " -> ok"
            if operation[3] and target[8] is None and not aborted:
                action += f" (commit `{tx}`)"
        elif kind == "logic":
            action = f"{callee} -> logic_err {cause[1]}"
            if operation[3] and target[8] is None:
                action += " (tx rollback)" if aborted else " (tx commit)"
        else:
            require(kind in ("env", "commit", "conflict"), (self.key, eid))
            retry_tx = target[3] > tx_attempt
            if kind in ("commit", "conflict"):
                tag = "'Down'" if self.key.endswith('_down') and cause[1][2] == 1 else "'Busy'"
                if kind == "conflict":
                    tag = "'SerializationConflict'"
                disposition = "applied" if kind == "commit" and cause[2] else "not_applied"
                action = f"commit `{tx}` -> env_err {tag}[{disposition}]"
                if retry_tx:
                    action += f" (retry tx attempt {target[3]})"
            else:
                tag = cause[1]
                applied = "1" in "".join(operands[4][2:4])
                suffix = "[applied]" if applied else "[not_applied]"
                action = f"{callee} -> env_err {tag}{suffix}"
                if target[2] > attempt:
                    action += f" (retry attempt {target[2]})"
                elif retry_tx:
                    action += f" (rollback & retry tx `{tx}` attempt {target[3]})"
                elif operation[3] and target[8] is None and not operands[4][3]:
                    action += " (tx rollback)"
        return [self.ns, name, step, slot, action], provenance

    def delivery(self, record, before):
        channel = record[0][2][1]
        name = self.spec["source_name"]
        step, detail = [
            ("dispatch", "dispatched slot 0"),
            ("redeliver_timeout", "redelivered unacked slot 0"),
            ("duplicate_deliver", "delivered duplicate of slot 0"),
        ][channel]
        actor = next((i for i, a in enumerate(before[0]) if not natural(a[1])), len(before[0]))
        return [self.ns, name, step, actor, f"source `{name}` {detail}"]

    def machines(self, state):
        """Fixture-local machine alphabets and whether the operation drives each machine."""
        result = []
        if self.spec.get("payment_machine"):
            result.append(("gateway", "ChargeLifecycle", ["'Uncharged'", "'Captured'"],
                           ["net_captures"], True))
        if self.generator:
            web = self.generator == "Paid"
            alphabet = (["'Pending'", "'Received'", "'Processed'"] if web else
                        ["'Idle'", "'Queued'", "'Delivering'", "'Acked'", "'DeadLettered'"])
            driven = self.control.get("action") in ("ack", "nack", "dead_letter", "publish")
            result.append((None, "Lifecycle", alphabet, ["delivery_attempts"], driven))
        if self.key == "sources.replay":
            result.append(("worker", "Flag", ["'Open'", "'Done'"], [], True))
        if "source_machine" in self.spec:
            alphabet, counter = self.spec["source_machine"]
            result.append(("worker", "Slot", alphabet, ["attempts"] if counter else [],
                           self.control.get("replay") == "ack"))
        machines, summary = [], []
        for i, (component, name, alphabet, counters, driven) in enumerate(result):
            if component:
                fqn = framing(self.ns, ("Top(Component)", component), ("Top(Machine)", name))
            else:
                fqn = self.identity("Top(Machine)", name)
                i = -1  # Other message declarations precede OrderCreated in the DLQ fixtures.
            current = alphabet[state[1][i][0]]
            values = [[n, v] for n, v in zip(counters, state[2][i][0], strict=True)]
            machines.append([fqn, name, current, values])
            if driven:
                suffix = "(" + ",".join(f"{n}={v}" for n, v in values) + ")" if values else ""
                summary.append(f"{name}={current}{suffix}")
        return sorted(machines), ", ".join(summary)

    def active(self, bits):
        mask = int(bits)
        require(mask >> len(self.obligations) == 0, (self.key, "obligation", bits))
        return sorted(x for i, x in enumerate(self.obligations) if mask & (1 << i))

    def snapshot(self, state, trace, origin, actors, steps):
        machines, summary = self.machines(state)
        held, blocks = defaultdict(list), []
        for row in state[5]:
            if row and any(row[1:]):
                held[row[0]].append(self.top("Lock", "gate"))
        for owner in state[6]:
            if owner is not None:
                table = "payments" if self.spec.get("payment_machine") else "t"
                schema = framing(self.ns, ("Top(Datastore)", "db"), ("Schema", table))
                held[owner].append("row_lock:" + schema)
        for i, actor in enumerate(state[0]):
            if natural(actor[1]) and actors[actor[0]][3][actor[1]][3]:
                blocks.append([i, [self.tx + ":transaction(db)"]])
        locks = []
        if origin[0] == "call" and trace[2] == "recover" and b"lock: gate" in self.text:
            locks.append(self.top("Lock", "gate"))
        held = [[i, sorted(set(v))] for i, v in sorted(held.items())]
        per_actor = [[i, self.active(a[4])] for i, a in enumerate(state[0]) if int(a[4])]
        return [*trace, summary, [machines, held, locks, [], per_actor, self.active(state[3]), blocks],
                origin]


class Family:
    """One already-recorded family. No successor generation or event replay."""
    def __init__(self, source, a, plan, states, events, deliveries, witnesses):
        self.src, self.a = source, a
        self.f, self.actors, self.calls, self.driver = plan
        self.path = [source.key, "family", self.f]
        self.steps = [source.check_policy(actor) for actor in self.actors]
        self.states, self.events, self.deliveries = states, events, deliveries
        self.parent, self.actions = {}, {}
        self.nodes, self.deferred, self.closed = [], [], []
        self.truth, self.hits, self.passes, self.witness = [], [], [], []
        self.full = witnesses
        self.errors = {}
        self.entry = source.flows[self.f[0]]
        self.inv_claim = next((name for name, *_ in source.spec["owners"]
                               if name.startswith(f"Invariant({self.entry},")), None)
        self.safety = f"Safety({self.entry})"
        self.gaps = {(g[2], compact(g[7])) for g in a["gaps"] if g[1] == self.f}
        self.sites = {}

    def record(self, node, key, trace, origin, after, dest, merged):
        self.actions[key] = (trace, origin, after)
        if dest is not None and not merged:
            require(node < dest and dest not in self.parent, (*self.path, "new destination", dest))
            self.parent[dest] = node, key

    def index(self):
        for node, rows in self.events.items():
            for i, e in rows:
                trace, prov = self.src.render(self.actors, self.steps, self.states[node], e)
                exact(trace, self.a["edge_steps"][i], [self.src.key, "edge_steps", i])
                self.record(node, i, trace, prov, e[9], e[10], e[11])
        for node, rows in self.deliveries.items():
            for i, d in rows:
                trace = self.src.delivery(d, self.states[node]) if d[5] is not None else None
                exact(trace, self.a["delivery_steps"][i], [self.src.key, "delivery_steps", i])
                if trace:
                    self.record(node, ~i, trace, ["source"], self.states[d[5]], d[5], d[6])
        roots = [n for n in self.states if n not in self.parent]
        exact(list(range(len(roots))), roots, [*self.path, "roots"])
        require(roots or not self.states, self.path)

    def prefix(self, n):
        chain = []
        while n in self.parent:
            n, key = self.parent[n]
            chain.append(key)
        return list(reversed(chain))

    def failure(self, n, state):
        bad = self.src.spec.get("bad_dispatch")
        if not bad:
            return None
        wave = state[4]
        initial = bad == "dispatch"
        if initial and state[1][-1][0] != 1:
            return None
        if not initial and (wave[3] or not wave[4] or wave[2] or
                            bad == "transient" and not wave[5]):
            return None
        phase = int(not initial)
        work = next(w for w in self.a["work"] if w[0] == self.f[0])
        segment, row = next((i, r) for i, r in enumerate(work[5])
                            if r[:3] == [self.f[1], n, None])
        eid = [self.f, n, ["source", phase], segment, sum(row[3][1:4])+3, 0, 0, None]
        code = self.src.control["hit"]
        name = self.src.spec["source_name"]
        step = "dispatch" if initial else "redeliver_timeout"
        failed = deepcopy(state)
        if code == "E_REQUIRES_VIOLATED":
            failure = ["requires", 0]
            port = self.src.top("Component", "worker") + ".deliver"
            action = f"dispatch {port} violated port.requires"
            message = f"source `{self.src.top('Source', name)}` dispatch violated `requires` of `{port}`"
            if not initial:
                failed[1][-1][0], failed[2][-1][0][0] = 1, 0
        else:
            failure = ["counter", 0, 0, 2]
            failed[2][0][0][0] = 2
            if initial:
                failed[1][0][0] = 2
            action = f"counter `Slot.attempts` overflowed to 2 (bounds 0..1) on source {bad}"
            message = ("verification counter `Slot.attempts` overflowed to 2 outside declared range "
                       f"0..1 during source `{name}` {bad}")
        trace = [self.src.ns, name, step, 0, action]
        self.hit(n, code, None, None, eid, None, message,
                 (failure, self.src.snapshot(failed, trace, ["source"], self.actors, self.steps)))
        return failure

    def hit(self, node, code, invariant, obligation, eid, terminal, message, failure=None):
        inv = self.src.inv_id if invariant else None
        final = terminal is not None
        self.hits.append([node, code, final, eid, failure[0] if failure else None, inv, obligation])
        indices = self.prefix(node)
        if final:
            index, terminal = terminal
            indices.append(index)
        trace = []
        for i in indices:
            action, origin, state = self.actions[i]
            trace.append(self.src.snapshot(state, action, origin, self.actors, self.steps))
        if final:
            if invariant:
                trace[-1][4] += f" -> exit violated `{invariant}`"
            else:
                name = self.src.spec["obligations"][obligation]
                trace[-1][4] += f" -> leaked `{name}`"
        if failure:
            trace.append(failure[1])
        self.full.append([self.f, node, None, eid, inv, obligation, code, message, False, 0,
                          trace, terminal])
        self.witness.append([eid, code, [step[:5] for step in trace], terminal])
        owner = self.inv_claim if invariant else self.safety
        identity = (owner, code, obligation)
        if identity not in self.errors:
            self.errors[identity] = self.diagnostic(code, owner, indices, obligation, final)

    def check_invariant(self, n, state, trigger, terminal=None):
        if not self.inv_claim or self.src.trigger != trigger:
            return
        exit_edge = self.a["events"][terminal[0]] if terminal else None
        eid = exit_edge[0] if terminal else None
        actors = [state[0][exit_edge[3]]] if terminal else state[0]
        truth = not (int(state[3]) or any(int(actor[4]) for actor in actors))
        self.truth.append([self.src.inv_id, n, truth, eid])
        mode = "deferred" if n in self.closed and trigger == "quiet" else trigger
        self.passes.append([n, mode, self.src.inv_id])
        if not truth:
            message = {"state": "always invariant `{}` violated",
                       "quiet": "quiescence invariant `{}` violated",
                       "exit": "flow exit violated invariant `{}`"}[trigger].format(self.src.inv_id)
            self.hit(n, INVARIANT, self.src.inv, None, eid, terminal, message)

    def quiet(self, n):
        state = self.states[n]
        self.check_invariant(n, state, "quiet")
        for i, fqn in enumerate(self.src.obligations):
            if int(state[3]) & (1 << i):
                self.hit(n, LEAK, None, i, None, None,
                         f"async obligation `{fqn}` still active at quiescence")

    def exit(self, n, i, e):
        slot = e[3]
        if e[0][2][0] == "timer" or natural(e[9][0][slot][1]):
            return
        if e[5] and e[5][4] and e[5][4][7]:
            return
        before = self.states[n][0][slot]
        terminal = deepcopy(e[9])
        actor = terminal[0][slot]
        actor[2] = before[2]
        actor[9] = before[9]
        self.check_invariant(n, terminal, "exit", (i, terminal))
        if self.src.control.get("exempt") and isinstance(actor[1], list):
            return
        for bit, fqn in enumerate(self.src.obligations):
            if int(actor[4]) & (1 << bit):
                self.hit(n, LEAK, None, bit, e[0], (i, terminal),
                         f"actor {slot} exited with active obligation `{fqn}`")

    def observe(self):
        self.index()
        for n, state in self.states.items():
            root, depth = n, 0
            if n in self.parent:
                first = self.nodes[self.parent[n][0]]
                root, depth = first[3], first[4] + 1
            done = all(not natural(actor[1]) for actor in state[0])
            self.check_invariant(n, state, "state")
            failed = self.failure(n, state)
            channels = [d for _, d in self.deliveries.get(n, ()) if d[0][2][1] != 2]
            rows = self.events.get(n, ())
            timers = any(e[0][2][0] == "timer" for _, e in rows)
            unsettled = timers or failed or any(
                (n, compact(reason)) in self.gaps for reason in
                ("timer_effect", "source_payload_correlation", "empty_delivery"))
            quiet = bool(done and not unsettled and not channels)
            if done and not unsettled and any(d[3] and d[4] for d in channels):
                self.deferred.append(n)
            self.nodes.append([n, True, quiet, root, depth])
            if quiet:
                self.quiet(n)
            for i, edge in rows:
                self.exit(n, i, edge)
        self.closure()
        for n in self.closed:
            self.quiet(n)

    def closure(self):
        # The complete-graph condition is crucial. A cut or unsupported cursor
        # can never license a deferred leak by an absence of recorded escapes.
        if not self.deferred or self.driver[-1] or self.gaps:
            return
        predecessors = defaultdict(list)
        for parent, rows in self.events.items():
            for i, e in rows:
                if i not in self.src.faults:
                    if e[10] is None:
                        return
                    predecessors[e[10]].append(parent)
        for parent, rows in self.deliveries.items():
            for _, d in rows:
                if d[0][2][1] != 2 and d[3]:
                    if d[5] is None:
                        return
                    predecessors[d[5]].append(parent)
        escaped = {n for n, _, quiet, *_ in self.nodes if quiet}
        pending = list(escaped)
        while pending:
            for n in predecessors[pending.pop()]:
                if n not in escaped:
                    escaped.add(n)
                    pending.append(n)
        self.closed = [n for n in self.deferred if n not in escaped]

    def operation(self, index):
        event = self.a["events"][index]
        actor = self.states[event[2]][0][event[3]]
        step, _, port, label, start, end, stop = self.steps[actor[0]][actor[1]]
        return (self.src.site(label, label + len(step)), self.src.declaration("port", port),
                self.src.site(start, end), self.src.site(label, stop))

    def transfer(self, index):
        event = self.a["events"][index]
        cause = event[4]
        if cause == "crash":
            return self.operation(index)[3]
        if cause == "ok":
            row = self.operation(index)[3]
            start = row[4]
            after = self.src.text[start:]
            # The normal continuation lies after the handlers and before
            # any compensation section in these finite fixtures.
            body = after.split(b"compensate {")[0]
            choices = list(re.finditer(rb"return ok\([^)]*\)", body))
            if choices:
                return self.src.site(start + choices[-1].start(), start + choices[-1].end())
        elif isinstance(cause, list) and cause[0] in ("logic", "env", "commit"):
            tag = "'Busy'" if cause[0] == "commit" else cause[1]
            expr = re.escape(tag.encode()) + rb" => (return \w+\([^)]*\)|rethrow)"
            matches = list(re.finditer(expr, self.src.text))
            if matches:
                start = self.operation(index)[2][1]
                row = next((m for m in matches if m.start() > start), matches[-1])
                return self.src.site(*row.span(1))
        return self.operation(index)[2]

    def leak_sites(self, indices, slot):
        """Locate the last committed opening and its actual terminal transfer."""
        events = self.a["events"]
        calls = [i for i in reversed(indices) if i >= 0]
        if not calls:
            return []
        actor = events[calls[0]][3]
        bit = 1 << slot

        def active(state):
            return bool(int(state[3]) & bit or actor < len(state[0])
                        and int(state[0][actor][4]) & bit)

        publisher = next((i for i in calls if events[i][6] is not None
                          and active(events[i][9]) and not active(events[i][6])), None)
        if publisher is None:
            return []
        writer = publisher
        if self.src.spec.get("payment_machine") and self.operation(publisher)[1] != \
                self.src.declaration("port", "charge") and events[publisher][7]:
            writer = next((i for i in calls if self.operation(i)[1] ==
                           self.src.declaration("port", "charge")), publisher)
        callee = self.operation(writer)[2]
        name = self.src.spec["obligations"][slot]
        cause = events[writer][4]
        mod = callee
        if cause == "ok" or isinstance(cause, list) and cause[0] == "env":
            channel = b"ok: " if cause == "ok" else re.escape(cause[1].encode())
            matches = list(re.finditer(channel + rb"[^,\n}]*?(creates \[[^]]*\b" +
                                       name.encode() + rb"\b[^]]*\])", self.src.text))
            if matches:
                pos = int(len(matches) > 1 and self.src.text[callee[1]:callee[4]] == b"gateway.recharge")
                mod = self.src.site(*matches[pos].span(1))
        return [mod, self.transfer(calls[0]), self.operation(publisher)[2], callee]

    def diagnostic(self, code, owner, indices, slot, final):
        src = self.src
        entry = src.declaration("flow", self.entry)
        driver = []
        if self.driver:
            target = (src.declaration("obligation", "Pending") if src.generator
                      else src.declaration("port", "deliver"))
            driver = [src.declaration("source", src.spec["source_name"]), target]
        if code == "E_REQUIRES_VIOLATED":
            return [code, owner, driver[0], [driver[1], entry]]
        if code == "E_COUNTER_OVERFLOW":
            rule = src.token(r"(take: [^\n]+)")
            counter = src.token(r"(counter attempts: [^\n]+)")
            return [code, owner, rule, [driver[1], entry, counter, driver[0]]]
        index = indices[-1]
        marks = driver.copy() if index < 0 else list(self.operation(index)[:2])
        if slot is not None:
            primary = src.declaration("obligation", src.spec["obligations"][slot])
            if index >= 0:
                opening = self.leak_sites(indices, slot)
                if opening:
                    marks = opening
                elif self.driver:
                    marks.extend(driver)
            marks.append(entry)
        else:
            primary = src.declaration("invariant", src.inv)
            if index >= 0 and self.a["events"][index][4] == "crash":
                marks = [self.operation(index)[2 if src.generator and self.operation(index)[1] == primary else 3]]
            marks.append(src.declaration("obligation", src.spec["obligations"][0]))
            marks.append(entry)
            if index >= 0 and final and self.a["events"][index][4] != "crash":
                marks.append(self.operation(index)[2])
            for i in reversed(indices):
                if i >= 0 and self.a["events"][i][0][-1]:
                    flow = self.states[self.a["events"][i][2]][0][self.a["events"][i][3]][0]
                    _, _, _, _, a, b, _ = self.steps[flow][self.a["events"][i][4][1][2]]
                    marks.append(src.site(a, b))
        return [code, owner, primary, [m for m in unique_sites([*marks, *driver]) if m != primary]]


def trace_contract(source, a):
    """Cover every paid edge, delivery, node, predicate, pass and hit exactly once."""
    key = source.key
    exact(len(a["events"]), len(a["edge_steps"]), [key, "edge_steps"])
    exact(len(a["deliveries"]), len(a["delivery_steps"]), [key, "delivery_steps"])
    events, deliveries = (defaultdict(lambda: defaultdict(list)) for _ in range(2))
    states = defaultdict(dict)
    for f, n, state, _ in a["states"]:
        exact(len(states[tuple(f)]), n, [key, "state order", f])
        states[tuple(f)][n] = state
    for i, edge in enumerate(a["events"]):
        events[tuple(edge[1])][edge[2]].append((i, edge))
    for i, record in enumerate(a["deliveries"]):
        deliveries[tuple(record[0][0])][record[0][1]].append((i, record))
    plans = {tuple(p[0]): p for p in a["plans"]}
    require(len(plans) == len(a["plans"]) and set(states) | set(events) | set(deliveries) <= plans.keys(),
            (key, "coverage"))
    observations, passes, full, deferred, closed, errors = [], [], [], [], [], []
    for family, plan in plans.items():
        if family not in states:
            continue
        run = Family(source, a, plan, states[family], events[family], deliveries[family], full)
        run.observe()
        observations.append([run.f, run.truth, run.hits, run.nodes])
        passes.append([run.f, run.passes, run.witness])
        deferred.extend([run.f, n] for n in run.deferred)
        closed.extend([run.f, n] for n in run.closed)
        errors.extend(run.errors.values())
    for name, result in (("observations", observations), ("passes", passes),
                         ("full_witnesses", full), ("deferred", deferred), ("inescapable", closed)):
        exact(result, a[name], [key, name])
    return errors


def ordered_claims(source, a, errors):
    key, spec = source.key, source.spec
    names = source.control["selected"]
    if spec.get("escalation"):
        primary, *related = spec["escalation"]
        errors.append(["E_DETERMINISTIC_ESCALATION", "Escalation(f)", primary, related])
    if key.startswith("effects.rw_") and key.endswith("_disabled"):
        errors.append(["E_PORT_NON_TOTAL", "Safety(f)", source.token(r"\b(a): c.touch"),
                       [source.declaration("port", "touch"), source.declaration("flow", "f")]])
    # An applied unknown commit can expose a second write from Done on transaction retry.
    # A running lease timer can expire between hold and finish outside a transaction.
    c = source.control
    if key == "retries.step_in_tx" or (c.get("owner") == "transaction"
            and c["attempts"] > 1 and [0, 1] in c["origins"]):
        errors.append(["E_PORT_NON_TOTAL", "Safety(submit_flow)", source.token(r"\b(first): store.write_one"),
                       [source.declaration("port", "write_one"), source.declaration("flow", "submit_flow")]])
    if c.get("lease") and c.get("timer"):
        errors.append(["E_PORT_NON_TOTAL", "Safety(f)", source.token(r"\b(b): c.finish"),
                       [source.declaration("port", "finish"), source.declaration("flow", "f")]])
    violations = unique_sites(sorted((e for e in errors if e[1] in names),
                                     key=lambda e: names.index(e[1])))
    required = [name for name, status, _ in spec["owners"] if status == "VIOLATED"]
    exact(required, unique_sites([e[1] for e in violations]), [key, "violations"])
    order = [None, *names]
    kinds = ["missing_evidence", "no_claims", "proof_budget", "unsupported_semantics"]

    def sort_key(w):
        value = w[2]
        if w[1] == "proof_budget":
            value = [value[0], int(value[1]), value[2]]
        return kinds.index(w[1]), value, order.index(w[0]), w[3], w[4]

    warnings = sorted(authored_omissions(source), key=sort_key)
    gap_contract(source, a, warnings)
    expected = [[UNKNOWN, *w] for w in warnings] + violations
    exact(expected, a["proof_diagnostics"], [key, "proof_diagnostics"])
    omissions = sorted(warnings, key=lambda w: (order.index(w[0]), w[3]))
    exact(omissions, a["omissions"], [key, "omissions"])
    exact(unique_sites([w[:3] for w in omissions]), a["reason_set"], [key, "reason_set"])
    exact(spec["guarantees"], [w for w in omissions if (w[0] or "").startswith("Requirement")],
          [key, "declared guarantees"])
    for name, status, trigger in spec["owners"]:
        present = any(w[0] == name for w in warnings)
        if status != "VIOLATED":
            exact(status == "UNKNOWN", present, [key, "claim gaps", name])
        if name.startswith("Invariant(") and a["edition"] == "operational-e":
            reached = any(t for _, t, *_ in a["observations"])
            exact(trigger == "reached", reached, [key, "trigger", name])


def directions(src):
    """Every two-flow input declares reciprocal conflicts and allows peers."""
    c, key = src.control, src.key
    flows = sorted(src.steps)
    ids = {f: src.top("Flow", f) for f in flows}
    available = list(ids.values())
    result = []
    for f, entry in ids.items():
        if f"Safety({f})" not in c["selected"]:
            continue
        selected = [entry, *(peer for peer in available if peer != entry)]
        # Entry signatures admit all static candidates. In the source cases
        # successful root seeding also establishes eligibility without dispatch.
        blocked = c.get("block")
        rejected = (c.get("limit") or c.get("prerequisite") or
                    key in ("effects.ordinary_error", "retries.lock_tx") or
                    c.get("isolation") == "three" and f == "strict_flow" or
                    blocked and blocked not in ("dispatch_writes", "peer_peer", "peer_process"))
        planned = [] if rejected else [entry] if blocked else available
        # A writing dispatch fails driver binding after model construction.
        idle = (blocked == "dispatch_writes" or src.spec.get("bad_dispatch") == "dispatch" or
                c.get("ready") is False or
                key in ("sources.bool_impossible", "sources.closed_cutoff"))
        explored = [] if idle else planned
        omitted = [p for p in available if p not in explored]
        result.append([entry, available, selected, available, [], planned, explored, omitted])
    return result


def proof_contract(spec, files, a, faults):
    key = spec["id"]
    source = Authored(spec, files)
    source.faults = frozenset(faults)
    if a["edition"] != "checked-m9i-1":
        exact(directions(source), a["directions"], [key, "directions"])
    exact(spec["owners"], a["owners"], [key, "owners"])
    exact(spec["control"]["skipped"], a["skipped"], [key, "skipped"])
    exact(spec["control"]["selected"], a["selected"], [key, "selected"])
    statuses = {row[1] for row in spec["owners"]}
    verdict = "VIOLATED" if "VIOLATED" in statuses else (
        "UNKNOWN" if not statuses or "UNKNOWN" in statuses else "PROVED")
    exact(verdict, a["verdict"], [key, "verdict"])
    errors = trace_contract(source, a) if a["edition"] == "operational-e" else []
    if a["edition"] in ("operational-c", "operational-d"):
        pay = source.token(r"\b(pay): gateway")
        call = source.token(r"\b(gateway.charge)\(")
        charge = source.declaration("port", "charge")
        obligation = source.declaration("obligation", "ChargeObligation")
        checkout = source.declaration("flow", "checkout")
        inv_sites = [pay, charge, obligation, checkout]
        leak_sites = [pay, charge, checkout]
        if a["edition"] == "operational-d":
            inv_sites.append(call)
            leak_sites = [source.token(r"(creates \[ChargeObligation\])"),
                          source.token(r"(return ok\(\))", -1), call, checkout]
        errors.extend([[INVARIANT, "Invariant(checkout,NoOpen)",
                        source.declaration("invariant", "NoOpen"), inv_sites],
                       [LEAK, "Safety(checkout)", obligation, leak_sites]])
    ordered_claims(source, a, errors)


def challenge_claims(row, run, spec, mode, tables, checked, physical_join, validate_item):
    """Corrupt a valid frame, re-seal every join, and require the semantic mismatch."""
    key = spec["id"]
    item = checked(row, run, spec, mode)
    validate_item(spec, item, mode, tables)
    original = item["actual"]

    def reject(path, change=None, stage=None):
        value = deepcopy(original)
        if change:
            change(value)
        actual = compact(value)
        observation = row["observation"].split(',"actual":', 1)[0] + ',"actual":' + actual + '}'
        raw = json.loads(row["raw"])
        if stage:
            raw["stage"] = stage
        raw["actual_digest"] = digest(actual.encode())
        raw["evidence"] = raw["evidence"].split("\n", 1)[0] + "\n" + actual + "\n"
        altered = compact(raw)
        join = physical_join(run, row["test"], key, observation, altered)
        changed = dict(row, observation=observation, raw=altered, join=join)
        try:
            validate_item(spec, checked(changed, run, spec, mode), mode, tables)
        except Mismatch as mismatch:
            exact([key, *path], mismatch.path[:len(path)+1], [key, "corruption", *path])
            return
        raise ValueError((key, "accepted resealed corruption", path))

    def replace(path, new):
        def change(value):
            for part in path[:-1]:
                value = value[part]
            value[path[-1]] = new
        reject(path, change)

    if spec["validation"] == "invalid":
        reject(["stage"], stage="Binding" if spec["stage"] != "Binding" else "Static")
        replace(["diagnostics", 0, 1], original["diagnostics"][0][2][0])
        replace(["diagnostics", 0, 2], [original["diagnostics"][0][1]])
    elif key == "consent.flow_veto":
        replace(["diagnostics"], [])
        replace(["diagnostics", 0, 2], list(reversed(original["diagnostics"][0][2])))
    elif key == "sources.peer_process":
        replace(["directions"], [])
        entry = original["directions"][0]
        for col in range(1, 8):
            replace(["directions", 0, col], [] if entry[col] else [entry[0]])
        replace(["directions", 0, 2], list(reversed(entry[2])))
        replace(["omissions"], [])
    elif key in ("retries.retry_unknown", "retries.ledger_strict", "sources.wave_forced"):
        target = {"retries.retry_unknown": "commit", "retries.ledger_strict": "conflict",
                  "sources.wave_forced": "env"}[key]
        i = next(i for i, e in enumerate(original["events"])
                 if (e[4] if isinstance(e[4], str) else e[4][0]) == target)
        replace(["faults"], sorted(set(original["faults"]) ^ {i}))
        if target == "env":
            replace(["events", i, 5, 1], True)
    elif key == "transport.ack":
        env = next(i for i, e in enumerate(original["events"]) if e[4][0] == "env")
        replace(["faults"], sorted([*original["faults"], env]))

        def mutate_gap(value, remove):
            # Preserve the physical join, aggregate, hits, and claim status.
            # Alter every presentation of the same omitted alternative.
            reason = "broker_response"
            kept = []
            for gap, related in zip(value["gaps"], value["gap_related"]):
                if gap[-1] == reason:
                    if remove:
                        continue
                    gap[4] = value["gaps"][0][4]
                kept.append((gap, related))
            value["gaps"] = [g for g, _ in kept]
            value["gap_related"] = [r for _, r in kept]
            for field, column in (("omissions", 2), ("proof_diagnostics", 3), ("reason_set", 2)):
                if remove:
                    value[field] = [r for r in value[field] if r[column] != reason]
                elif field != "reason_set":
                    for record in value[field]:
                        if record[column] == reason:
                            record[column+1] = value["gaps"][0][4]

        reject(["gaps"], lambda v: mutate_gap(v, True))
        reject(["gaps", 3, 4], lambda v: mutate_gap(v, False))
        replace(["full_witnesses", 0, 10, 0, 7], ["deadlock"])
        replace(["gaps", 3, 3], None)
        replace(["gaps", 3, 2], 0)
        replace(["gaps", 3, 5], None)
    else:
        def omit_leak(value):
            value["proof_diagnostics"] = [d for d in value["proof_diagnostics"] if d[0] != LEAK]

        def false_proof(value):
            omit_leak(value)
            value["owners"][2][1] = "PROVED"

        def drop_terminal(value):
            # Remove the same paid observation, its compact witness and its
            # complete witness. The edge still requires all three.
            value["observations"][0][2].pop()
            value["passes"][0][2].pop()
            value["full_witnesses"].pop()

        replace(["faults"], [])
        replace(["faults", 0], 0)
        replace(["directions", 0, 0], "foreign")
        reject(["observations", 0, 2], drop_terminal)
        replace(["full_witnesses", 1, 5], 63)
        replace(["observations", 0, 2, 1, 6], 63)
        reject(["owners", 2, 1], false_proof)
        reject(["proof_diagnostics"], omit_leak)
        replace(["owners", 1, 2], "undetermined")
        replace(["observations", 0, 1, 0, 2], not original["observations"][0][1][0][2])
        replace(["observations", 0, 2], [])
        replace(["observations", 0, 3, 0, 4], 1)
        replace(["passes", 0, 1], [])
        replace(["passes", 0, 2, 0, 2, 0, 4], "incorrect action")
        replace(["edge_steps", 0, 4], "incorrect action")
        replace(["full_witnesses", 0, 10, 0, 4], "incorrect action")
        replace(["full_witnesses", 0, 10, 0, 6], None)
        replace(["full_witnesses", 0, 11], None)
        replace(["omissions", 0, 4], [original["omissions"][0][3]])


def authored_omissions(src):
    """Claim-level cuts come from the finite input contracts, never the gap stream."""
    k, c = src.key, src.control
    result = list(src.spec["guarantees"])
    names = c["selected"]
    if not names:
        return [[None, "no_claims", None, None, []]]

    def omit(value, primary, *related, only=None):
        kind = "proof_budget" if isinstance(value, list) else "unsupported_semantics"
        for name in names:
            if name.startswith(("Safety(", "Invariant(")) and (not only or name == only):
                result.append([name, kind, value, primary, list(related)])

    def step(flow, label, call=False):
        row = next(r for r in src.steps[flow] if r[0] == label)
        return src.site(row[4], row[5]) if call else src.site(row[3], row[3]+len(label))

    def flow(name):
        return src.declaration("flow", name)

    if c.get("prior"):
        if k == "effects.edition_reference":
            omit("mixed_effects", src.declaration("invariant", "NoOpen"), only=names[1])
            omit("mixed_effects", flow("checkout"), only=names[2])
        else:
            pay = step("checkout", "pay")
            mixed = step("checkout", "pay", True) if k.endswith("_actors") else pay
            omit("mixed_effects", mixed, pay)
            omit("retry_outcome_modifiers", src.token(r"('Timeout' creates \[ChargeObligation\])"), pay)
    if k == "effects.ordinary_error":
        omit("env_transition", flow("checkout"))
    if k == "retries.step_in_tx":
        omit("inner_step_retry_in_tx_unsupported", src.token(r"retry(\(on: \['Busy'\], max_attempts: 3\))"),
             step("submit_flow", "first"))
    if k == "retries.lock_tx":
        omit("lock_retry_in_transaction", flow("submit_flow"))
    if k == "obligations.error_transform":
        omit("error_transform", src.token(r"('Bad' transforms \[O\] => P)"), step("f", "y"))
    if k in ("fields.timer", "obligations.timer_guarded"):
        omit("timer_effect", src.token(r"(\[unless_relaxed_by: \[r, s\]\] expire: [^\n]+)"))
    if c.get("failure") in ("excluded", "inactive"):
        # The b peer vetoes the premise even when the focus selects a.
        omit("missing_failure_behavior", step("b", "send", True), step("b", "send"))

    if c.get("source"):
        # The generated receiver leaves slots outside the single driver projection.
        omit("source_uncovered_slots", src.declaration("obligation", "Pending"))
        if c["action"] in ("ack", "nack"):
            omit("broker_response", step("process_order", "handle_msg"))
        if c["action"] == "dead_letter" and (k == "transport.dead_letter" or c.get("dlq") is False):
            label = "handle_msg" if k == "transport.dead_letter" else "route"
            omit("missing_failure_behavior", step("process_order", label, True),
                 step("process_order", label))

    block = c.get("block")
    if block in ("peer_process", "peer_peer", "multiple"):
        omit("multiple_or_peer_sources", flow("peer" if block == "peer_peer" else "process"))
    elif block and not c.get("bounds"):
        omit("unresolved_source", flow("process"))
    if k == "sources.bool_impossible":
        omit("empty_delivery", src.declaration("source", "inbox"))
    if k == "sources.uncovered" or k.startswith("bounds.instances_") and k.endswith("_2"):
        omit("source_uncovered_slots", src.declaration("machine", "Slot"))

    # Rejection before self-family admission leaves the affected source autonomous.
    # A peer-only exclusion or a reached dispatch omission has narrower scope.
    if (block and block not in ("peer_process", "peer_peer", "dispatch_writes")
            or c.get("limit") or c.get("prerequisite")):
        omit("autonomous_events", src.declaration("source", "inbox"))
        if block == "multiple":
            omit("autonomous_events", src.declaration("source", "other"))
    if c.get("prerequisite"):
        omit(c["prerequisite"], flow("process"))
    for row in c.get("bounds", []):
        omit(row, src.token(row[0] + r": (\d+)"))
    for dim, count in c.get("limit", {}).items():
        if dim == "states":
            omit([dim, int(count), 31], src.token(r"states: (\[[^\]]+\])"))
        elif dim == "obligations":
            omit([dim, int(count), 63], flow("process"))
        else:
            omit([dim, count, 2], src.token(dim + r": (\d+|n)"))
    if c.get("isolation") == "three":
        omit(["max_actors", "3", 2], src.token(r"max_actors: (3)"), only="Safety(strict_flow)")
    if k in ("bounds.wide_remote", "bounds.delivery_4094"):
        mark = step("checkout", "pay") if "width" in c else src.declaration("source", "inbox")
        omit(["operation", 4097, 4096], mark)
    maximum = src.spec["request"].get("max_states")
    if maximum:
        if k == "sources.closed_cutoff":
            at = src.declaration("source", "inbox")
        elif k == "sources.before_replay":
            at = src.token(r"(inspect: worker.observe\(\))")
        else:
            at = src.token(r"(pay: gateway.charge\([^)]*\))")
        omit(["max_states", maximum+1, maximum], at)
    return result


def gap_contract(src, a, warnings):
    """Expand authored cuts over paid cursors, retaining multiplicity and raw order."""
    if a["edition"] == "checked-m9i-1":
        return
    states = {(tuple(f), n): s for f, n, s, _ in a["states"]}
    actors = {tuple(f): policies for f, policies, *_ in a["plans"]}
    names = src.control["selected"]
    positions = {
        "retry_outcome_modifiers": "'Timeout'", "mixed_effects": "'Timeout'",
        "inner_step_retry_in_tx_unsupported": "'Busy'", "error_transform": "'Bad'",
        "broker_response": "'BrokerUnavailable'", "missing_failure_behavior": None,
    }

    def cursors(claim, value, mark, related):
        tag = value[0] if isinstance(value, list) else value
        if tag == "declared_requirement":
            yield None, None, None, None
            return
        flow = re.match(r"\w+\((\w+)", claim)[1]
        entry = src.top("Flow", flow)
        family = [entry, entry]
        if tag == "multiple_or_peer_sources" and src.control.get("block") != "multiple":
            family[1] = src.top("Flow", "process" if flow == "peer" else "peer")
        if tag == "max_states":
            for edge in a["events"]:
                if edge[10] is None:
                    yield edge[1], edge[2], edge[3], edge[4]
            for d in a["deliveries"]:
                if d[3] and d[5] is None:
                    yield d[0][0], d[0][1], None, None
        elif tag == "operation":
            if src.key == "bounds.wide_remote":
                yield family, 0, 0, ["env", "'Timeout'"]
            else:
                yield family, 1, None, None
        elif tag == "empty_delivery":
            yield family, 1, None, None
        elif tag == "timer_effect":
            for f, n, *_ in a["states"]:
                if f[0] == entry and f[0] != f[1]:
                    yield f, n, None, None
        elif tag in positions:
            channel = ["env", positions[tag]] if positions[tag] else None
            if src.control.get("prior"):
                yield family, 0, 0, channel
                return
            # The blocked branch need not have an edge. Use each charged turn
            # of the specific step, including concurrent slots and retry visits.
            target = related[0] if related else mark
            for work in a["work"]:
                if work[0] != entry:
                    continue
                for peer, node, slot, *_ in work[5]:
                    if slot is None:
                        continue
                    f = (entry, peer)
                    index, pc = states[f, node][0][slot][:2]
                    name = src.flows[actors[f][index][0]]
                    label, _, _, offset, *_ = src.steps[name][pc]
                    if src.site(offset, offset+len(label)) == target:
                        yield list(f), node, slot, channel
        else:
            yield family, None, None, None

    def order(w):
        actor_limit = w[1] == "proof_budget" and w[2][0] == "max_actors"
        return not actor_limit, names.index(w[0]), w[3][:2]

    rows, sites = [], []
    for owner, kind, value, mark, related in sorted((w for w in warnings if w[0]), key=order):
        for f, n, slot, channel in cursors(owner, value, mark, related):
            rows.append([owner, f, n, slot, mark, channel, kind, value])
            sites.append(related)
    exact(rows, a["gaps"], [src.key, "gaps"])
    if a["edition"] == "operational-e":
        exact(sites, a["gap_related"], [src.key, "gap_related"])


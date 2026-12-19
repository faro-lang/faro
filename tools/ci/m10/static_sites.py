"""Authored token anchors for M10b. Offsets are measured in original bytes."""
import re
from materialize import require

# Each entry starts with the primary and continues in related-site order.
# prefix|token selects one byte occurrence. A/ and B/ select the two-file example.
BASIC = {
    "above": "10;n: Int(1..9)", "below": "n:|0;n: Int(1..9)",
    "wrong-bool": "again:|0;again: Bool = false", "wrong-int": "true;n: Int(1..9)",
    "bad-default": "Bool = |0;again: Bool = 0",
    "repeat": "n:2,|n;...ranked(|n;attrs |ranked", "unknown": "other;attrs |ranked",
    "missing": "...ranked(again:false);n: Int(1..9)",
    "positional": "...ranked(2);...ranked(|2",
    "sum": "...ranked(n: 1 + 1);n: 1 + 1",
    "path": "...ranked(n: input.id);n: input.id",
    "bad-tag": "'", "empty-flow": "flow |run;steps;concurrency;compensate",
    "repeat-section": "} |steps;{ |steps",
    "no-grant": "message |OrderCreated;...events(attempts: 5)",
    "empty-grant": "[];relaxed_by;message |OrderCreated",
    "private-store": "B/App::Platform::Policies::standard_database;A/attrs |standard_database",
    "private-alias": "B/reliable_events;A/attrs |reliable_events",
    "non-lock": "lock(|c;component |c",
    "auto-uuid": "auto_increment;] |id;[auto_increment] id: Uuid",
    "null-pk": "[|pk;] |id;[pk] id: Uuid?",
    "duplicate-pk": "Uuid |pk;[pk] id: Uuid",
    "bad-pk": "missing;schema |t", "unknown-fk": "missing;schema |u",
    "bad-fk-column": "missing;schema |u", "fk-arity": "id,|b;db.u;schema |t;schema |u",
    "deferrable-field": "deferrable;] |id", "deferrable-unique": "deferrable;schema |t",
    "unique-value": "true;unique;] |id",
    "pure-write": "db.t;writes;[db.t];port |save",
    "wrong-writer": "db.t;writes;[db.t];port |save;schema |t",
    "scope-port": "...local_scope;[|scope;scope:|flow;port |write",
    "table-cycle": "other: Fk<db.t(id)>;fk(other) -> db.u(id);schema |u;schema |t",
    "unrelated-ack": "Topic.ack;c.run;component |c;message |Topic",
    "reverse-edge": "deps:[|a;deps:[|b;component |b;component |a",
    "narrow": "limited(n:|m;n: Int(1..16);...limited(|n;...limited(n:m);m: Int;...forwarded(|m;17;...forwarded(m:17);broken",
    "unused-zero": "budget(n: |0;max_attempts;max_attempts: |n;n: Int = 0;...budget(|n;...budget(n: 0);broken",
    "unused-default": "Int = |0;max_attempts;max_attempts: |n;n: Int = 0;...budget();chosen",
    "forward-zero": "forward(m: |0;max_attempts;max_attempts: |n;n: Int = 0;...budget(|n;budget(n: |m;...budget(n: m);m: Int;...forward(|m;...forward(m: 0);broken",
    "no-type": "policy(n |=;attrs policy(n = 3) = [max_attempts: n]",
    "braces": "policy = |{;attrs policy = {pure}",
    "no-equals": "attrs policy|;attrs policy [pure]",
    "empty-prefix": "];[] lock l",
    "empty-group": "};use A::B::{}",
    "suffix": "} |as;as q",
    "dotted": "events|.;[...events.limit] lock gate",
    "list-spread": "...;[delivery: ...events] lock gate",
    "ordinary-call": "events|(;[events()] lock gate",
    "two-prefixes": "]|[;[...p]",
    "list-call": "events;[relaxed_by: [...events()]] lock gate",
    "local-call": "local|(;[relaxed_by: [...local()]] lock gate",
    "concurrency-call": "concurrency|(;flow f for c.run { concurrency(...limits) steps { a:c.work() } }",
    "empty-retry": "retry(|);a:c.work() retry()",
    "retired-message": "message;message! Name",
    "spliced-call": "...;a:c.work(...events)",
    "nested-set": "attrs;attrs p = [pure]",
    "misplaced-visibility": "[;pub [pure] port p()",
    "misplaced-decorator": "tx_rw|(;[pure] @tx_rw(db.t) port update()",
    "lock-empty": "lock(|);[atomic:lock()] port write()",
    "lock-two": "lock(a,|b;[atomic:lock(a,b)] port write()",
    "scope-call": "flow|(;[scope:flow()] obligation O",
    "scope-lock": "lock;[scope:lock(gate)] obligation O",
}
POLICY = "app/platform/policies.faro"
ORDERS = "app/orders.faro"


def anchor(src, text):
    path = next(iter(src))
    if text.startswith(("K/", "C/")):
        path = "keys.faro" if text.startswith("K/") else "a.faro"
        text = text[2:]
    if text.startswith(("A/", "B/")):
        path = POLICY if text.startswith("A/") else ORDERS
        text = text[2:]
    prefix, _, token = text.rpartition("|")
    start = src[path].encode().index((prefix + token).encode()) + len(prefix.encode())
    return path, start, start + len(token.encode())


def expected(key):
    if key == "b.message-inline.17":
        return [("17;[r], |max_attempts;message |Topic", [
            ("receiver field value", "message |Topic;[r], |max_attempts;17")])]
    if key == "b.message-spread.17":
        return [("...budget(n: 17);17;n: Int = 3;max_attempts: |n;max_attempts;message |Topic", [
            ("receiver application definition formal skipped_default explicit field value",
             "message |Topic;...budget(n: 17);attrs |budget;n: Int = 3;Int = |3;17;max_attempts;max_attempts: |n")])]
    if key.startswith("cap-") and key.endswith(("-zero", "-overflow")):
        _, field, mode, label = key.split("-")
        target, setting = ("machine |M", "instances") if field == "797" else ("flow |target", "max_actors")
        value = "0" if label == "zero" else str(2**127)
        if mode == "fixed":
            return [(f"{setting}: |{value};{setting};attrs |policy;...policy", [])]
        if mode == "inline":
            return [(f"{setting}: |{value};{setting};{target}",
                     [("receiver field value", f"{target};{setting};{setting}: |{value}")])]
        if label == "overflow":
            return [(f"{value};n: Int", [])]
        return [(f"policy(n:|0;{setting};{setting}: |n;n: Int;...policy(|n;...policy(n:0);{target}", [
            ("receiver application definition formal explicit field value",
             f"{target};...policy(n:0);attrs |policy;n: Int;policy(n:|0;{setting};{setting}: |n")])]
    if key == "diamond":
        left, right = "left = [|...base", "right = [|...base"
        chains = []
        for side, base in (("left", left), ("right", right)):
            chains.append(("receiver application definition application definition field value",
                           f"diamond;...{side};attrs |{side};{base};attrs |base;max_attempts;3"))
        return [("...right;...left;" + left + ";max_attempts;" + right + ";max_attempts", chains)]
    if key == "narrow":
        return [(BASIC[key], [("receiver application definition formal explicit application definition formal forwarded",
                                "broken;...forwarded(m:17);attrs |forwarded;m: Int;17;...limited(n:m);attrs |limited;n: Int(1..16);limited(n:|m")])]
    if key == "default-grant":
        call = "serializable(relaxed_by: broker_durable)"
        return [(f"A/{call};A/p: Int = {call}", []), (f"A/relaxed_by;A/{call}", [])]
    if key == "tx-pure":
        invocation = "@std::patterns::tx_rw(db.t)"
        return [(f"db.t;{invocation};update", [("generated operand", f"{invocation};db.t")])] * 3
    if key in ("renamed-field", "over-limit", "duplicate", "equal-duplicate"):
        dup = key.endswith("duplicate")
        value = "17" if key == "over-limit" else "5"
        call = "B/...events()" if dup else f"B/...events(attempts: {value})"
        roles = "receiver application alias import definition formal "
        tokens = (f"B/message |OrderCreated;{call};B/reliable_events as |events;B/reliable_events;"
                  "A/attrs |reliable_events;A/attempts: Int = 3;A/Int = |3;")
        if dup:
            roles += "selected_default field value"
            tokens += "A/max_attempts;A/max_attempts: |attempts"
            local = "3" if key == "equal-duplicate" else "1"
            return [(f"B/max_attempts;{call};A/max_attempts",
                     [(roles, tokens), ("receiver field value", f"B/message |OrderCreated;B/max_attempts;B/max_attempts: |{local}")])]
        roles += "skipped_default explicit "
        tokens += f"B/attempts: |{value};"
        if key == "renamed-field":
            return [(f"{call};A/...ordered_events;A/payload.order_id;A/fifo, |per;B/message |OrderCreated;B/payload: |OrderCreatedEvent;B/struct |OrderCreatedEvent",
                     [(roles + "application definition field value", tokens + "A/...ordered_events;A/attrs |ordered_events;A/fifo, |per;A/payload.order_id")])]
        return [(f"{call};B/attempts: |17;A/attempts: Int = 3;A/max_attempts: |attempts;A/max_attempts;B/message |OrderCreated",
                 [(roles + "field value", tokens + "A/max_attempts;A/max_attempts: |attempts")])]
    if key.startswith("nested-") and key != "nested-set" and not key.endswith("-ok"):
        _, kind, result = key.split("-")
        expr, ty = {"extern": ("K::score(input.k)", "Int"), "compare": ("input.k == input.u", "Bool"),
                    "unwrap": ("unwrap_or(input.u, input.k)", None)}[kind]
        outer = ("C/ok: " if result == "true" else "C/n: ") + ty if ty else "K/user_id: |Uuid"
        call = ";C/c.send;C/port |send" if result == "false" else ""
        return [(f"C/{expr};{outer}{call};K/session_id: |Uuid;K/user_id: |Uuid;K/schema |sessions;K/schema |users", [])]
    if key in ("bridge-absent", "bridge-unrelated"):
        return [("topic.admin;invokes:|w.enter;component |w;component |topic", [])]
    if key in ("event-lock", "event-missing", "input-source", "input-missing"):
        event = key.startswith("event-")
        policy = "by_event" if event else "by_input"
        value = "payload.events.id" if event else "input.events.id"
        target = {"event-lock": "lock |l", "event-missing": "message |Topic", "input-source": "source |inbox",
                  "input-missing": "flow |f"}[key]
        related = {"event-missing": ";payload: |OrderCreatedEvent;struct |OrderCreatedEvent",
                   "input-missing": ";port |enter"}.get(key, "")
        return [(f"...{policy};{value};[|per;{target}{related}",
                 [("receiver application definition field value", f"{target};...{policy};attrs |{policy};[|per;{value}")])]
    if key in ("payload-exposed", "input-exposed"):
        store = key.split("-")[0]
        return [(f"by_store;A::{store}.events.id;datastore {store}: relational {{ schema events {{ |id", [])]
    if key in BASIC:
        chains = []
        if key in ("wrong-writer", "pure-write"):
            chains = [("receiver field value reference alias resource",
                       "port |save;writes;[db.t];db.t;datastore |db;schema |t")]
        elif key in ("auto-uuid", "null-pk", "deferrable-field", "deferrable-unique"):
            field, owner, *_ = BASIC[key].split(";")
            chains = [("receiver field", owner + ";" + field)]
        elif key == "unique-value":
            chains = [("receiver field value", "] |id;unique;true")]
        elif key == "empty-grant":
            chains = [("receiver field value", "message |OrderCreated;relaxed_by;[]")]
        elif key == "scope-port":
            chains = [("receiver application definition field value", "port |write;...local_scope;attrs |local_scope;[|scope;scope:|flow")]
        elif key == "non-lock":
            chains = [("candidate", "")]
        elif key in ("unused-default", "unused-zero", "forward-zero"):
            forward = key == "forward-zero"
            default = key == "unused-default"
            receiver = "chosen" if default else "broken"
            usage = "...budget()" if default else "...budget(n: 0)"
            if forward:
                usage = "...forward(m: 0);attrs |forward;m: Int;forward(m: |0;...budget(n: m)"
            roles = "receiver application " + ("definition formal explicit application " if forward else "")
            roles += "definition formal " + ("selected_default" if default else "skipped_default " + ("forwarded" if forward else "explicit"))
            actual = "" if default else ";budget(n: |" + ("m" if forward else "0")
            chains = [(roles + " field value", f"{receiver};{usage};attrs |budget;n: Int = 0;Int = |0{actual};max_attempts;max_attempts: |n")]
        return [(BASIC[key], chains)]
    return None


def check(name, src, full, site):
    if name.startswith("b.field-") and name.split(".")[-1] in (
            "wrong-target", "hidden", "missing", "transport", "private-owner", "duplicate-owner", "repeated"):
        import field_sites
        return field_sites.check(name, src, full)
    key = "diamond" if name == "b.expand.T8.collisions.diamond" else name.removeprefix("b.probe.")
    contract = expected(key)
    if contract is None:
        return

    def locations(raw):
        return [(m[1], int(m[2]), int(m[3])) for m in site.finditer(raw)]

    def spans(tokens):
        return [anchor(src, token) for token in tokens.split(";")] if tokens else []

    diagnostics = full.split("Diagnostic { code: ")[1:]
    require(len(diagnostics) == len(contract), name)
    for raw, (tokens, chains) in zip(diagnostics, contract):
        diagnostic, producers = raw.split("producers: ", 1)
        require(locations(diagnostic) == spans(tokens), ("ordered authored sites", name, locations(diagnostic), spans(tokens)))
        chunks = producers.split("]], restricted:", 1)[0].split("}], [Origin {")
        if not chains:
            require(producers.startswith("[], restricted:"), name)
            continue
        require(len(chunks) == len(chains), ("chain count", name))
        for chunk, (roles, positions) in zip(chunks, chains):
            got = re.findall(r'role: "([^"]+)"', chunk)
            require(got == [v.replace("_", " ") for v in roles.split()], ("roles", name))
            require(locations(chunk) == spans(positions), ("chain sites", name))

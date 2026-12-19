"""Independent authored sites for M10b field rejection fixtures.

Locations and complete producer identities come from the field register and
the builder's grammar, never from an Analysis or a companion diagnostic.
"""
from functools import lru_cache
from materialize import ROOT, read, require


@lru_cache(maxsize=1)
def fields():
    return read(ROOT / "tools/faro_ref/m9_fields.json")


def identity(ns, spec):
    members = []
    for part in spec.split("/"):
        kind, name = part.split(":")
        generated = "None"
        if kind.startswith("@"):
            kind = kind[1:]
            generated = f'Some(("std::http::webhook", "0.3", "{name}"))'
        if kind not in ("Generator", "Schema", "Column", "Port", "Set", "Step", "Field"):
            kind = f"Top({kind})"
        members.append(f'Member {{ kind: "{kind}", name: "{name}", generated: {generated} }}')
    return f'Identity {{ namespace: "{ns}", path: [{", ".join(members)}] }}'


# Declaration path, then the unambiguous prefix of the owner's name.
def receiver(n):
    for lo, hi, spec, prefix in [
        (696, 701, "Generator:OrderCreated", "message "),
        (704, 707, "Generator:Paid", "webhook "),
        (758, 761, "Datastore:db", "datastore "),
        (771, 771, "Datastore:db/Schema:t", "schema "),
        (772, 774, "Datastore:db/Schema:t/Column:id", "...probe] "),
        (775, 775, "Datastore:db/Schema:u/Column:ref_id", "...probe] "),
        (776, 776, "Datastore:db/Schema:t", "schema "),
        (787, 788, "Component:target", "component "),
        (789, 791, "Lock:target", "lock "),
        (792, 797, "Machine:M", "machine "),
        (799, 800, "Obligation:target", "obligation "),
        (802, 802, "Invariant:target", "invariant "),
        (810, 822, "Component:c/Port:target", "port "),
        (845, 852, "Source:webhook_dispatch", "source "),
        (855, 861, "Flow:target", "flow "),
        (877, 878, "Flow:target/Step:a", "steps { "),
        (879, 880, "Flow:target/Step:tx", "steps { "),
        (881, 882, "Flow:target/Step:lk", "steps { "),
        (912, 913, "Component:c/Port:target", "port "),
        (926, 928, "Component:c/Machine:M", "machine "),
    ]:
        if lo <= n <= hi:
            return spec, prefix
    raise ValueError(("unregistered receiver", n))


def resources(n):
    for numbers, token, spec, prefix in [
        ((699,), "DeadLetters", "Generator:DeadLetters", "message "),
        ((771, 787), "c", "Component:c", "component "),
        ((788,), "topic", "Component:topic", "component "),
        ((789, 792, 926), "db.t.id", "Datastore:db/Schema:t/Column:id", "[pk] "),
        ((793, 927), "db.t.status", "Datastore:db/Schema:t/Column:status", "Uuid "),
        ((812, 813), "db.t", "Datastore:db/Schema:t", "schema "),
        ((815, 816), "gate", "Lock:gate", "lock "),
        ((817,), "db", "Datastore:db", "datastore "),
        ((845,), "settlement_worker.handle_webhook", "Component:settlement_worker/Port:handle_webhook", "port "),
        ((855,), "safe", "Invariant:safe", "invariant "),
        ((858,), "peer", "Flow:peer", "flow "),
    ]:
        if n in numbers:
            return token, spec, prefix
    return None


def transport(n, template):
    # The parser retains the enclosing recoverable item at the failed spread.
    if n in (703, 709):
        return "...probe"
    if 904 <= n <= 917:
        return template[template.index("@std"):].removesuffix(" }").replace("$", "...probe")
    if 929 <= n <= 935:
        return template[template.index("[per:"):].removesuffix(" }").replace("$", "...probe")
    if 944 <= n <= 950:
        return template[template.index("[check:"):].replace("$", "...probe")
    return {958: "...probe", 959: "...probe", 960: "a: c.p(...probe)",
            961: "port p() { returns { ok: void ...probe } }",
            962: "flow F for c.p { steps { a: c.p() } ...probe }"}[n]


def contract(n, variant, src):
    row = fields()[f"field-{n}"]
    ns = "App::Payments::Settlement" if 845 <= n <= 852 else "App"
    path = ns.lower().replace("::", "/") + ".faro"

    def at(token, prefix="", file=path, *, last=False):
        data = src[file].encode()
        key = (prefix + token).encode()
        i = data.rindex(key) if last else data.index(key)
        start = i + len(prefix.encode())
        return file, start, start + len(token.encode())

    if variant == "transport":
        body = row["template"].replace("$", "...probe")
        require(src[path].endswith(body), n)
        return [at("..."), at(transport(n, row["template"]))], []
    if variant in ("private-owner", "duplicate-owner"):
        owner, prefix = {705: ("Paid", "webhook "), 906: ("c", "component "),
                         929: ("c", "component "), 944: ("safe", "invariant ")}[n]
        original = at(owner, prefix)
        if variant == "private-owner":
            return [at("App::" + owner, "use ", "viewer.faro"), original], []
        extra = at(owner, "component " if n == 705 else prefix, last=True)
        require(extra != original, n)
        return [original, extra], []
    definition = at("probe", "attrs ")
    if variant == "hidden":
        return [at(ns + "::probe", "use ", "viewer.faro"), definition], []
    if variant == "missing":
        return [at(ns + "::unavailable", "use ", "viewer.faro")], []
    key, _, value = row["item"].partition(": ")
    head = "attrs probe = ["
    field = at(key, head)
    operand = [at(value, head + key + ": ")] if value else []
    policy = identity(ns, "Set:probe")
    leaf = [("definition", policy, definition), ("field", policy, field)]
    leaf.extend(("value", policy, v) for v in operand)
    ref = resources(n)
    if ref:
        token, spec, prefix = ref
        leaf.append(("reference", policy, at(token, head + row["item"][:row["item"].rindex(token)])))
        if spec.startswith("Datastore:db/"):
            leaf.append(("alias", identity(ns, "Datastore:db"), at("db", "datastore ")))
            if "/Column:" in spec:
                leaf.append(("alias", identity(ns, "Datastore:db/Schema:t"), at("t", "schema ")))
        if n == 845:
            leaf.append(("alias", identity(ns, "Component:settlement_worker"), at("settlement_worker", "component ")))
        leaf.append(("resource", identity(ns, spec), at(spec.split(":")[-1], prefix)))
    if 846 <= n <= 848:
        leaf.append(("reference", policy, operand[0]))
        leaf.append(("alias", identity(ns, "NamespaceAlias:Webhooks"), at("Webhooks", "as ")))
        generator = "Generator:PspSettlementWebhook"
        hook = "App::Payments::Webhooks"
        hook_site = at("PspSettlementWebhook", "webhook ", "app/payments/webhooks.faro")
        leaf.append(("alias", identity(hook, generator), hook_site))
        if n == 848:
            leaf.append(("alias", identity(hook, generator + "/@Type:Payload"), hook_site))
        spec, target, prefix = {
            846: ("@Machine:Lifecycle", "PspSettlementWebhook", "webhook "),
            847: ("@Port:receive", "PspSettlementWebhook", "webhook "),
            848: ("@Type:Payload/Field:order_id", "order_id", "Uuid, "),
        }[n]
        resource = identity("App::Payments::Webhooks", "Generator:PspSettlementWebhook/" + spec)
        leaf.append(("resource", resource, at(target, prefix, "app/payments/webhooks.faro")))
    if variant == "wrong-target":
        use = at("...probe", last=True)
        owner = at("Forbidden", "struct ")
        require(use != at("...probe"), n)
        target = identity(ns, "Struct:Forbidden")
        return [use, field, *operand, owner], [[("receiver", target, owner), ("application", target, use), *leaf]]
    require(variant == "repeated", variant)
    first, later = at("...probe"), at("...probe", "...probe, ")
    spec, prefix = receiver(n)
    target = identity(ns, spec)
    owner = at(spec.split(":")[-1], prefix)
    return [later, first, field, field], [
        [("receiver", target, owner), ("application", target, use), *leaf] for use in (first, later)]


def location(src, span):
    file, start, end = span
    def utf16(offset):
        text = src[file].encode()[:offset].decode()
        line = text.count("\n")
        col = len(text.rsplit("\n", 1)[-1].encode("utf-16-le")) // 2
        return f"Utf16Position {{ line: {line}, character: {col} }}"
    return (f'Site {{ path: "{file}", start: {start}, end: {end}, utf16: Utf16Range {{ '
            f'start: {utf16(start)}, end: {utf16(end)} }} }}')


def origin(src, role, owner, span):
    file, start, end = span
    token = src[file].encode()[start:end].decode()
    require('"' not in token and "\n" not in token, ("unsupported spelling", span))
    return (f'Origin {{ role: "{role}", owner: {owner}, site: Some({location(src, span)}), '
            f'spelling: Some("{token}") }}')


def check(name, src, full):
    _, group, variant = name.split(".")
    sites, chains = contract(int(group[6:]), variant, src)
    diagnostics = full.split("Diagnostic { code: ")[1:]
    require(len(diagnostics) == 1, name)
    related = ", ".join(location(src, s) for s in sites[1:])
    producers = ", ".join("[" + ", ".join(origin(src, *v) for v in c) + "]" for c in chains)
    expected = (f"primary: Some({location(src, sites[0])}), related: [{related}], "
                f"producers: [{producers}], restricted: false }}")
    require(expected in diagnostics[0], ("ordered authored field evidence", name))

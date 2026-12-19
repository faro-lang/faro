"""Ordered static contracts derived from 04 and the independent fixture builders."""
import re
from materialize import require

# Probe DSL below uses the same labels as contrasts.rs. Never infer a successful
# validation from the absence of a code in the observations.
ERRORS = {
    "E_WRONG_KIND": "non-lock",
    "E_PARSE": "no-type braces no-equals retired-message spliced-call lock-empty lock-two scope-call scope-lock empty-prefix nested-set misplaced-visibility misplaced-decorator empty-group suffix dotted list-spread ordinary-call two-prefixes list-call local-call concurrency-call empty-retry",
    "E_LEX_INVALID_TAG": "bad-tag",
    "E_DUPLICATE_SECTION": "repeat-section",
    "E_EMPTY_FLOW": "empty-flow",
    "E_VISIBILITY_VIOLATION": "private-alias private-store",
    "E_LIB_HIDDEN_ASSUMPTION": "no-grant empty-grant",
    "E_DUPLICATE_ATTR": "duplicate equal-duplicate",
    "E_PRIVATE_IN_PUBLIC_SIGNATURE": "payload-exposed input-exposed",
    "E_INVALID_PER_PATH": "event-missing event-lock input-missing input-source renamed-field",
    "E_ATTR_RANGE": "over-limit unused-zero unused-default forward-zero",
    "E_ARGUMENT_RANGE": "narrow below above",
    "E_ARGUMENT_TYPE": "wrong-bool wrong-int bad-default",
    "E_ARGUMENT_MISSING": "missing",
    "E_ARGUMENT_DUPLICATE": "repeat",
    "E_ARGUMENT_UNKNOWN": "unknown",
    "E_POLICY_CALL": "positional path sum",
    "E_ATTR_TYPE": "auto-uuid fk-arity unique-value",
    "E_ATTR_CONFLICT": "null-pk duplicate-pk",
    "E_ATTR_TARGET": "scope-port deferrable-field deferrable-unique",
    "E_UNRESOLVED_SYMBOL": "bad-pk unknown-fk bad-fk-column",
    "E_SCHEMA_FK_CYCLE": "table-cycle",
    "E_SCHEMA_WRITE_DENIED": "wrong-writer",
    "E_EFFECT_CONFLICT": "pure-write",
    "E_COMPONENT_CYCLE": "bridge-absent bridge-unrelated unrelated-ack reverse-edge",
}
# Some M9 controls compare only a prefix of analysis. A successful binding,
# expansion or preflight may still reject at the next validation boundary.
LATER = {
    "bind.T4.audiences.reexport-equal": "E_ATTR_TARGET",
    "bind.T4.audiences.explicit-std": "E_LIB_HIDDEN_ASSUMPTION",
    "bind.T4.audiences.hook-alias": "E_LIB_HIDDEN_ASSUMPTION",
    "bind.T4.audiences.grouped-rollback": "E_UNRESOLVED_SYMBOL",
    "bind.T9.field-699.valid": "E_LIB_HIDDEN_ASSUMPTION",
    "graph.T4.conditional.ambiguous": "E_AMBIGUOUS_ROUTE",
    "graph.T6.selectors.independent-namespace": "E_LIB_HIDDEN_ASSUMPTION",
    "graph.T6.selectors.inaccessible-no-charge": "E_DUPLICATE_ATTR",
    "expand.T8.origins.ordered-list": "E_ATTR_CONFLICT",
    "expand.T8.origins.direct-value": "E_ATTR_TARGET",
    "effects.reentry": "E_LOCK_RANK_INVERSION",
    "generators.publish": "E_UNHANDLED_PORT_OUTCOME",
    "worker.publish": "E_UNHANDLED_PORT_OUTCOME",
    "owners.ambiguous": "E_AMBIGUOUS_ROUTE",
}


def errors(name, outcome, fields):
    key = name[2:]
    label = name.split(".")[-1]
    if key.startswith("probe."):
        if label.startswith("cap-") and label.endswith(("-zero", "-overflow")):
            return ["E_ATTR_RANGE" if label.endswith("-zero") else "E_INTEGER_OVERFLOW"]
        if label == "tx-pure":
            return ["E_EFFECT_CONFLICT"] * 3
        if label != "nested-set" and label.startswith("nested-") and not label.endswith("-ok"):
            return ["E_TYPE_MISMATCH"]
        if label == "default-grant":
            return ["E_POLICY_DEFAULT", "E_HIDDEN_CONSENT"]
        return [code for code, labels in ERRORS.items() if label in labels.split()]
    if key in LATER:
        return [LATER[key]]
    if key.startswith("worker.") and key.count(".") == 2:
        return ["E_ARGUMENT_UNKNOWN"] * 6
    if key == "context.T12.static.lock-cycle":
        return ["E_LOCK_RANK_INVERSION", "E_LOCK_ORDER_CYCLE"]
    if key == "graph.T7.cycles.multiple-components":
        return ["E_POLICY_CYCLE"] * 2
    if outcome.startswith("E_"):
        return [outcome]
    if key.startswith("field-") and 845 <= int(key[6:9]) <= 854:
        return ["E_UNBOUND_STEP_OUTPUT", "E_UNHANDLED_PORT_OUTCOME"]
    if key.startswith("bind.T9.field-"):
        group = key.split(".")[2]
        if label == "inside-set" and group != "field-823":
            if group in ("field-777", "field-801", "field-824", "field-825"):
                return ["E_RETIRED_FIELD"]
            return ["E_UNKNOWN_ATTR" if group == "field-854" else "E_HIDDEN_CONSENT"]
        if label == "invalid-union":
            numeric = {"max_attempts", "replay_window_ms", "rank", "instances",
                       "max_events", "max_duplicates", "max_actors"}
            return ["E_ATTR_RANGE" if fields[group]["item"].split(":")[0] in numeric else "E_ATTR_TYPE"]
    if key.startswith("bind.T5.parameters.") and label in ("min", "max", "separated-negative"):
        return ["E_ATTR_RANGE"]
    if key.startswith("graph.T4.conditional."):
        return ["E_LIB_HIDDEN_ASSUMPTION"]
    if key.startswith("graph.T6.selectors."):
        if label == "independent-terminal":
            return ["E_LIB_HIDDEN_ASSUMPTION"] * 2
        if label.startswith("webhook-"):
            return ["E_LIBRARY_SIGNATURE", "E_LIB_HIDDEN_ASSUMPTION"]
    if key.startswith("graph.T7."):
        if label == "catalog1000000":
            # 243 receiver sites with deliberately absent input chains.
            return ["E_INVALID_PROJECTION"] * 243
        if label == "w10":
            return ["E_DUPLICATE_ATTR"]
    return []


SITE = re.compile(r'Site \{ path: "([^"]+)", start: (\d+), end: (\d+), utf16: Utf16Range \{ '
                  r'start: Utf16Position \{ line: (\d+), character: (\d+) \}, '
                  r'end: Utf16Position \{ line: (\d+), character: (\d+) \} \} \}')


def sites(name, sources, full, codes):
    import static_sites
    static_sites.check(name, sources, full, SITE)
    require(re.findall(r'Diagnostic \{ code: "([A-Z_]+)"', full) == codes,
            ("diagnostic order", name))
    # Derive byte/UTF-16 correspondence independently of the engine source map.
    encoded = {path: text.encode() for path, text in sources.items()}
    offsets = {}
    for match in SITE.finditer(full):
        path = match[1]
        a, b, line, col, last, end = map(int, match.groups()[1:])
        require(path in encoded and 0 <= a <= b <= len(encoded[path]), ("site", name))
        for byte, row, character in ((a, line, col), (b, last, end)):
            if (path, byte) not in offsets:
                prefix = encoded[path][:byte].decode()
                offsets[path, byte] = (prefix.count("\n"), len(prefix.rsplit("\n", 1)[-1].encode("utf-16-le")) // 2)
            require(offsets[path, byte] == (row, character), ("UTF-16", name))
    if name in ("b.probe.duplicate", "b.probe.equal-duplicate"):
        path = "app/orders.faro"
        anchor = b"max_attempts"
        at = encoded[path].index(anchor)
        site = SITE.search(full, full.index("Diagnostic {"))
        require((site[1], int(site[2]), int(site[3])) == (path, at, at + len(anchor)), name)


def warnings(name, sources):
    """The registered minimal fixtures have known, disjoint premise ledgers."""
    if name.endswith(".parallel"):
        return warnings(name.replace(".parallel", ".inline"), sources) * 2
    if name == "b.field-944.same-display":
        # The added hook consumes clock_ok, the nested authored property consumes no premise.
        return ["W_ASSUMPTION_UNWIRED"] * 7
    inactive = ["W_INACTIVE_GATE"]
    if name.startswith("b.context.T12.billing."):
        # Billing's local clock is only selected by the local enumeration.
        return (["W_ASSUMPTION_UNWIRED"] if not name.endswith(".local") else []) + (
            inactive if name.endswith(".port-veto") else [])
    if name in ("b.context.T12.static.ordinary-exclusion", "b.context.T12.static.omitted-writers"):
        return inactive
    text = next((s for s in sources.values() if "Łódź 🔭" in s), "")
    if "Łódź 🔭" not in text:
        return []
    declarations = {"r", "s", "broker_durable", "clock_ok"}
    if ".field-862." in name:
        declarations.add("Other::s")
        if "relaxed_by: [...local, Other::s]" in text:
            declarations.clear()
    if "unless_relaxed_by: [r, s]" in text:
        declarations -= {"r", "s"}
    for premise in ("r", "broker_durable", "clock_ok"):
        if "relaxed_by: [" + premise + "]" in text:
            declarations.discard(premise)
    extra = ["W_EXTERNAL_IO_IN_TXN"] if name == "b.context.T12.static.external-transaction" else []
    return ["W_ASSUMPTION_UNWIRED"] * len(declarations) + extra


def stage(name, expected, fields):
    if not expected:
        return "Checked"
    code = expected[0]
    _, family, label = name.split(".", 2)
    if family == "probe":
        if label.startswith("cap-"):
            if "-inline-" in label:
                return "Destination"
            return "Expansion" if label.endswith("parameter-zero") else "Binding"
        if label == "over-limit":
            return "Destination"
        if label.startswith("nested-") and label.endswith("-true"):
            return "Static"
        if label.endswith("-exposed"):
            return "Binding"
        if code in ("E_PARSE", "E_POLICY_DEFAULT", "E_LEX_INVALID_TAG", "E_DUPLICATE_SECTION",
                    "E_EMPTY_FLOW", "E_POLICY_CALL"):
            return "Syntax"
        if label == "narrow" or code in ("E_DUPLICATE_ATTR", "E_ATTR_RANGE"):
            return "Expansion"
        if code.startswith("E_ARGUMENT_") or code in ("E_WRONG_KIND", "E_VISIBILITY_VIOLATION"):
            return "Binding"
        if code in ("E_COMPONENT_CYCLE", "E_SCHEMA_FK_CYCLE"):
            return "Static"
    if family.startswith("field-"):
        if label == "transport":
            return "Syntax"
        if label in ("hidden", "missing", "private-owner", "duplicate-owner"):
            return "Binding"
        if label == "invalid-spread":
            return fields[family]["invalid_spread_stage"]
        if label == "repeated":
            return "Expansion"
        if code == "E_UNATTACHED_DOC_COMMENT":
            return "Syntax"
        if code == "E_UNKNOWN_PATTERN":
            return "Binding"
        if code == "E_UNBOUND_STEP_OUTPUT":
            return "Static"
    if family == "bind":
        if label in ("T5.parameters.min", "T5.parameters.max", "T5.parameters.separated-negative"):
            return "Expansion"
        return "Destination" if code in ("E_ATTR_TARGET", "E_LIB_HIDDEN_ASSUMPTION") else "Binding"
    if family == "graph":
        if label == "T6.selectors.demanded-before-budget":
            return "Preflight"
        if code == "E_DUPLICATE_ATTR":
            return "Expansion"
        if code not in ("E_LIB_HIDDEN_ASSUMPTION", "E_LIBRARY_SIGNATURE", "E_INVALID_PROJECTION"):
            return "Preflight"
    if family == "owners":
        return "Preflight"
    if family == "expand" and code == "E_DUPLICATE_ATTR":
        return "Expansion"
    if family == "context" and not label.startswith("T9.") and code not in (
            "E_SCHEMA_WRITE_DENIED", "E_EFFECT_CONFLICT"):
        return "Static"
    if family == "effects":
        if label in ("spread-idempotent-by-deep", "spread-idempotent-by-literal"):
            return "Binding"
        if label == "reentry":
            return "Static"
    if family in ("worker", "generators") and label == "publish":
        return "Static"
    if family.endswith("-spread") and label in ("0", "256"):
        return "Expansion"
    return "Destination"

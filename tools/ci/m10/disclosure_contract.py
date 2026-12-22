"""M10f admission and scoped disclosure contracts, independent of frame order."""
from collections import Counter
from copy import deepcopy
import json
import re

from materialize import digest, require, unique
from operations import Mismatch, exact
import replay_contract as replay

MAX = 2**64 - 1
FAULT = "mutation.held.skip.All"
PEER = "limited.surface.peer"
TIMEOUT = "path.checkout.timeout"
REMOTE = "path.checkout.remote"
BASE = "limited.surface"
BOUNDARIES = {PEER, BASE}
IDENTITY = {"refresh.unknown_backend", "refresh.reserved_profile"}


def packed(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()


def probe(pair):
    binding, spelling = pair
    return dict(binding=binding, spelling=spelling)


def selector(value):
    if isinstance(value, list) and value[0] in ("Targets", "Claims"):
        return [value[0], list(map(probe, value[1]))]
    return value


def grant(rights):
    scopes = [s if s in ("Full", "Public") else ["Local", s[6:-1]] for s in rights["scope"]]
    files = [f if f == "All" else ["Only", f] for f in rights["files"]]
    return dict(zip(["ceiling", "before", "after", "current", "files"], [*scopes, files], strict=True))


def revision(asset):
    if asset is None:
        return None
    return dict(digest=asset["revision"],
                origin="Standalone" if asset["sourceKind"] == "standalone" else "Overlay")


def snapshot(asset):
    manifest = asset["manifest"]
    return dict(digest=asset["revision"], manifest=None if manifest is None else dict(text=manifest),
                files=[[name, dict(text=text)] for name, text in sorted(asset["files"].items())])


def replacements(assets, req):
    changes, after = req["changes"], req["after"]
    if req.get("forbidden") == "changes":
        changes = [["Delete", ".faro/app/orders.faro"], ["Put", ".faro/app/orders/mod.faro"]]
        after = req["descriptor"]
    for i, (op, path) in enumerate(changes):
        require(op in ("Manifest", "Put", "Delete"), op)
        text = None
        if op == "Manifest":
            text = assets[after]["manifest"]
        if op == "Put":
            text = assets[after]["files"][path.removeprefix(".faro/")]
        yield dict(occurrence=i, path=path, text=text)


def request(f, key, private):
    req = f["requests"][key]
    assets = f["assets"]
    purpose = req["origin"].title().replace("_", "")
    trusted = req.get("trustedSource")
    after = req["after"]
    if "pairedRevision" in req:
        after = f["requests"][trusted]["after"]
        exact(req["pairedRevision"], assets[after]["revision"], [key, "paired input"])
    descriptor = dict(id=key, asset=req["asset"], after=req["after"], purpose=purpose, trusted=trusted)
    exact(descriptor, private["descriptor"], [key, "descriptor"])
    source, next_source = revision(assets[req["asset"]]), revision(assets.get(after))
    resident = presented = None
    if trusted:
        parent = f["requests"][trusted]
        exact(req["revision"], parent["revision"], [key, "trusted revision"])
        resident = source if req.get("stale") else next_source
        presented = next_source if req.get("verifiedPair", True) else source
    exact([source, next_source, resident, presented],
          [private[n] for n in ("source", "after", "resident", "presented")], [key, "revision"])
    exact(grant(req["grant"]), private["grants"], [key, "grants"])
    origin = "Proof" if purpose in ("Path", "Validation", "Limit") else purpose
    if purpose in ("Exclusion", "Navigation", "Edit"):
        origin = [purpose, probe(req.get("probe", req.get("edit")))]
    paths = req.get("paths", [])
    mutation = f["mutations"].get(key)
    if req.get("forbidden") == "paths":
        paths = [req["descriptor"]]
    if req.get("forbidden") == "mutation":
        mutation = f["mutations"]["mutation.one.leak.All"]
    expected = dict(id=key, changes=list(replacements(assets, req)),
                    request=selector(req["claim"]), selection=selector(req["selection"]),
                    options=req["options"], budget=MAX, origin=origin, lifts=list(map(probe, req["lift"])),
                    paths=[replay.registered(x) for x in paths], mutation=replay.descriptor(mutation))
    exact(expected, private["submitted"], [key, "submitted"])
    return req


# Closed record shapes transcribed from the private wire declarations.
# Optional values retain their slot. Structured maps travel as ordered pairs.
SHAPES = {frozenset(row.split()) for row in """
action paid actors exits route
actor operation owner field used active premises missing veto restricted
actor owner pc ordinal resource
actor owner_ns flow step action state_summary snapshot
actor step operation resource key
actor step port key resources
actors driver effects timers updates blocked_machines declared
attempt applied applications retained
available selected eligible excluded planned explored omitted
available selected explored omitted peer_seeds gaps excluded admission audit traces
backend versions scripts statuses guards reaped
before after changed
binding spelling
bindings selected owners directions events runs ledgers results omissions checks unresolved calls conditions branches edges hit_sites rechecks solver vacuous
block attempt pc port schema channel
broker call target reads writes stores resources keys channels backing
builds witnesses occurrences unavailable
call applied
call previous suppressed
calls returns ports
category dimension bounds
ceiling before after current files
changes disposition bindings choice arm reads key worlds
channel transfer non_env_enabled
claim target trigger
code message
code message primary related producers restricted
code message steps truncated dropped_prefix_steps
code primary related runtime
code primary related trace restricted
conjunct operands
consumed denied
core
crash active isolation rollback transactional_rollback origins
creates clears conditional transforms prior observed
cursor flow_idx pc attempt tx_attempt obligations tracked_outcomes idem_applied slot_idx data_facts version_regs had_callee_env retry_callee_env active_tx
definition consumer kind before after effective_changed review membership_changed revisit lost gained
deliveries deferred inescapable adversarial invalid typed_checks validation terminals exits overflows histories charges timer_suffix fork_suffix edges waits timers executed roots checked
descriptor ordinals paid
descriptor submitted grants source after resident presented work journal revisions blobs
digest manifest files
digest origin
direction actor step port occurrence attempt action policy effect changes applied aborted merged
direction invariant holds
direction source dispatch invoked accepted transient
direction work caps
edit owner port
edition policies caps seed additional_seeds interrupt timer_participants duplicate_initial initial_states roots entries versions
entry available selected explored omitted seeds search
entry eligible planned excluded
entry peer
events_spawned duplicates_used redeliveries_used slot_inflight slot_pending last_wave_callee_env wave_had_crash
exits presence advisories enumeration work checks
family index observed terminal
family node actor terminal footprint cause step channel mark guard related subject result
family node participant segment ordinal group vector writer
family ordinal label disposition plan reason admitted trial
family target variant root initial seed checks steps bytes fingerprint
flow active crash steps
flow_idx
flow_idx port_idx
flow_idx port_idx machine_idx counter_idx attempted
fqn name state counters
from to merged provenance step ordinary transient ready_count
generation delivery actor world ordinal
grouped transferred advanced destination
handlers flow step port call retry decisions transaction isolation known_rollback transaction_rollback explicit_transfer actions origins keyed
id asset purpose after trusted
id family source node channel ordinal input accepted transient destination merged
id rule site eligible
id timer_slots operands family parent actor cause ready staged aborted effect applied after destination merged charges progress
id version statuses
index at
input binding ordinal output
inputs locals history invocation
inspection outcome rendered artifact
kind consumer route target site
kind name generated
kind name origin
kind owner entry
kind owner entry site verdict trigger reasons witnesses vacuity
kind owners machines attempted
kind upstream path site via selected skipped
line character
link row key actors canonical checks
local remote attempt retry unresolved publication
machine before after
machine member counter port
machine state counters
machine_idx
machine_states machine_counters locks implicit_row_locks partition_obligations actors source
machines held_locks step_locks_used waiting_on actor_obligations partition_obligations active_blocks
mask last switches
max_states max_trace_steps check_vacuity exhaustive_reachability max_post_violation_states validate_bindings
mutation paths id changes request selection options budget origin lifts
name obligation holds
namespace owners
namespace path
namespace path applied suppressed cumulative
node actor event trigger state facts
normal source actuals result
ns location
occurrence path text
occurrence_ids source_edges roots frontier nodes triggers occurrences predicates merges hits witnesses validated capped stopped
operand bytes fingerprint
operation comparison replay
ordinal pc attempt local remote suppressed cumulative retry machines unresolved publication
original result rule
origins tx_idx datastore_idx staged_states staged_counters staged_actor_obls_set staged_actor_obls_clear staged_part_obls_set staged_part_obls_clear read_snapshot read_machines written_machines
owner before after
owner description rationale
owner key value resources chain restricted
owner primitive nullable primary
owner private response
owner site
owner text
path start end utf16
peer node actor start finish branches
phase proof terminals
phases replays stale trial boundary
plan original candidate before after control_replay candidate_replay judgment
port pending
product version payload lifecycle machine role triggers
progress state bindings payload applications history
proposals summary designated suite
reason claim owner site related code
record point
refresh impacts diagnostics claims configuration coverage premises declarations settings activation dependencies expansion summary operations replay
requested effective kernel solver_version inputs_complete solver
requested unenforced conformance
resource names
revision issues projection proof
revision path span operation utf16
revision request targets focus requested effective grants lifted owner origin subsidiary mutation
role owner site spelling
rollback choice boundary_error rows
root depth parent snapshot machines counters actors locks rows source waits quiescent visited
roots visited frontier depth initial capped stopped
roots visited pending merges occurrences capped stopped
rule version role
run skipped vacuity solver machines
rows bytes fingerprint
owner fqn component labels
same_source same_ownership same_model parses
scripts tentative queries committed failure reaped
segment balances
segment kind position end reason at
segments denied validation_in validation_out validations recharged descriptors states limit combinations typed seed_prefixes seed_stops seed_assignments omitted_products constructed preflight root_allocations duplicate_roots remaining_descriptors remaining frontier omitted_families
shorter first
signature site arguments constraints guards method
site block inside kind
site machine member transition from to writes reads counter_writes listed resolved inhibitors
slot wave event
source entry invoked slots dispatch uncovered broker
source_failure event node predecessor invariant obligation provenance
start
start end
states counters
status trigger witnesses contract reasons
subject direction code retained_site retained_related event retained attempted evidence
subject direction step site guard related terminal channel trigger limitation
subject kind status reason model_runs replay_steps
subject trigger holds leaked
synthetic_versions versions scope selection status proof targets verdict presence reasons restricted truncated summary_cost cost details
text
transition instance attempted
variant attempts
variant family active target channel_applications result
variant outcomes ledgers families builds
verdict presence reasons
versions complete inventory lifted outcomes warnings status report review
violations unknowns
""".strip().splitlines()}


def location(site):
    path = site["path"]
    span = site.get("span", site)
    a, b = site["utf16"]["start"], site["utf16"]["end"]
    return [path, span["start"], a["line"], a["character"], span["end"], b["line"], b["character"]]


def coordinate(text, offset):
    prefix = text[:offset].decode()
    return [prefix.count("\n"), len(prefix.split("\n")[-1].encode("utf-16-le")) // 2]


class Tables:
    """Check all sites against their own immutable revision and bind every blob exactly once."""
    def __init__(self, assets, private, key):
        self.key = key
        self.before = private["source"]["digest"]
        self.after = private["after"] and private["after"]["digest"]
        self.bytes = {}
        self.checked = set()
        self.references = set()
        self.blobs = set()
        self.by_hash = {}
        for asset in assets.values():
            self.by_hash[asset["revision"]] = asset
        revisions = private["revisions"]
        ordered = [v["digest"] for v in revisions]
        exact(sorted(set(ordered)), ordered, [key, "revision index"])
        for record in revisions:
            rev = record["digest"]
            asset = self.by_hash[rev]
            exact(snapshot(asset), record, [key, "source bytes", rev])
            self.bytes[rev] = {k: v.encode() for k, v in asset["files"].items()}
            if asset["manifest"] is not None:
                self.bytes[rev]["faro.toml"] = asset["manifest"].encode()
        self.walk(private)
        exact(sorted(self.references), ordered, [key, "source coverage"])
        exact(sorted(self.blobs), [h for h, _ in private["blobs"]], [key, "blob coverage"])
        for h, encoded in private["blobs"]:
            raw = bytes.fromhex(encoded)
            require(raw and raw.hex() == encoded and digest(raw) == h, (key, "blob digest"))

    def check_site(self, site, revisions):
        path, start, line, col, end, stop, last = location(site)
        coords = (start, line, col, end, stop, last)
        require(all(type(i) is int and i >= 0 for i in coords) and start <= end, (self.key, site))
        for rev in revisions:
            cache = (rev, path, *coords)
            if cache in self.checked:
                return
            raw = self.bytes[rev].get(path)
            if raw is None or end > len(raw):
                continue
            try:
                pair = coordinate(raw, start) + coordinate(raw, end)
            except UnicodeDecodeError:
                continue
            if pair == [line, col, stop, last]:
                self.checked.add(cache)
                return
        raise Mismatch([self.key, "source coordinate"], revisions, site)

    def walk(self, obj, public=None):
        if type(obj) is list:
            for v in obj:
                self.walk(v, public)
        elif type(obj) is dict:
            keys = frozenset(obj)
            if keys not in SHAPES:
                raise Mismatch([self.key, "record schema"], "closed record", sorted(keys))
            if keys == {"digest", "origin"}:
                require(public is None, (self.key, "private revision in response"))
                ref = obj["digest"]
                exact(revision(self.by_hash[ref]), obj, [self.key, "origin"])
                self.references.add(ref)
            if "utf16" in keys:
                if "revision" in keys:
                    require(public is None and obj["operation"] is None, (self.key, "private span"))
                    self.check_site(obj, [obj["revision"]])
                else:
                    self.check_site(obj, public or self.bytes)
            if "fingerprint" in keys:
                require(public is None, (self.key, "private blob"))
                exact(obj["bytes"], obj["fingerprint"], [self.key, "fingerprint"])
                self.blobs.add(obj["bytes"])
            for name, value in obj.items():
                side = public
                if keys == {"revision", "issues", "projection", "proof"} and name == "projection":
                    side = [obj["revision"]["digest"]]
                # Only Impact.before is an old application. Paired declarations,
                # references, and Impact.after are all anchored in the new input.
                if "effective_changed" in keys and name in ("before", "after"):
                    exact([self.after], public, [self.key, "paired impact"])
                    require(self.after is not None, "impact needs two revisions")
                    side = [self.before if name == "before" else self.after]
                self.walk(value, side)
        elif obj is not None and type(obj) not in (str, bool, int):
            raise Mismatch([self.key, "scalar"], "integer, text, bool or null", obj)


MESSAGES = {
    "E_UNRESOLVED_SYMBOL": "No accessible binding. Check the spelling or use a visible export.",
    "E_PATTERN_OWNED": "Edit the authored pattern application.",
    "E_AMBIGUOUS_ROUTE": "Use an unambiguous visible route.",
    "E_WRONG_KIND": "Select a visible relaxation.",
    "E_INVALID_REQUEST": "This operation requires a valid revision and a supported request.",
}


def denial(key, expected, private):
    error = expected.get("error")
    if key == "joint.reduce.unpaired":
        error = "E_INVALID_REQUEST"
    if error is not None:
        zero = (".deny." in key or key.startswith(("change.raw.", "split.act.")) or
                key in ("invalid.lift", "what_if/denied", "sensitivity/denied", "joint.reduce.unpaired"))
        if zero or expected.get("lookups") == 0:
            exact(0, private["work"][0], [key, "preauthorization lookup"])
        return ["Denied", dict(code=error, message=MESSAGES[error])]
    if "loadError" in expected:
        return ["Load", key.split(".")[1]]
    return None


def phase_names(req, key, f):
    if key in f["mutations"]:
        m = f["mutations"][key]
        return [m["original"], m["result"]]
    if req["origin"] == "refresh":
        return [req["asset"], req["asset"] if key in IDENTITY else req["after"]]
    if req["origin"] in ("what_if", "sensitivity"):
        return [req["asset"]] * 4
    if "pairedRevision" in req:
        return [f["requests"][req["trustedSource"]]["after"]]
    return [req["asset"]]


def diagnostics(key, f, name, phase, lifted):
    ref = revision(f["assets"][name])
    exact(ref, phase["revision"], [key, "phase", name])
    expected = f["diagnostics"].get(name, [])
    if lifted:
        overlay = key + "/" + name if key == "variant.lift" else key
        expected = f["lift-diagnostics"][overlay]
    if "trustedSource" in f["requests"][key]:
        expected = []
    actual = []
    for stage, code, primary, related in phase["issues"]:
        for loc in [primary, *related]:
            exact(ref["digest"], loc["revision"], [key, "diagnostic revision"])
        actual.append([stage, code, location(primary), list(map(location, related))])
    exact(expected, actual, [key, "diagnostics", name])
    return f["claims"][name] == "invalid" or any(code.startswith("E_") for _, code, *_ in expected)



def full_access(grants, selection):
    return selection in ("Changes", "All") and all(grants[k] == "Full" for k in
            ("ceiling", "before", "after", "current")) and grants["files"] == ["All"]*4


def visible_name(identity):
    return identity["namespace"]+"::"+".".join(m["name"] for m in identity["path"])


def claim_identity(owner):
    return "::".join(owner["namespace"])+"::"+replay.name(owner)


def proof_projection(key, proof, view, full, blobs):
    from disclosure import evidence_projection
    evidence_projection(key, proof, view, full, blobs)
    run, details = proof["run"], view["details"]
    v = run["report"]["bindings"]["builds"]["variant"]
    exact("all" if v["request"] == "All" else v["request"][0].lower(), view["proof"], [key, "request class"])
    if not full:
        exact(None, details["configuration"], [key, "withheld configuration"])
        for c in details["claims"]:
            require(c["vacuity"] is None and all(w["primary"] is not None for w in c["witnesses"]) and
                    all(r["dimension"] is None and r["bounds"] is None for r in c["reasons"]),
                    (key, "private evidence"))
        return
    exact(dict(requested=v["requested"], effective=v["effective"], solver=proof["solver"],
               kernel=run["versions"][0], solver_version=run["versions"][1], inputs_complete=run["complete"]),
          details["configuration"], [key, "configuration"])
    outcomes = replay.index(run["outcomes"])
    claims = [c for c in details["claims"] if c["kind"] not in ("conformance", "unenforced")]
    for item, owner in zip(claims, run["inventory"]["requested"], strict=True):
        kind = owner[0]
        category = owner[2] if kind == "Requirement" else kind
        operation = owner[2] if kind == "Invariant" else owner[1]
        entry = claim_identity(owner[1]) if kind in ("Safety", "Invariant") else None
        exact([category.lower().replace("replaywindow", "replay_window"), claim_identity(operation), entry],
              [item["kind"], visible_name(item["owner"]), visible_name(item["entry"]) if item["entry"] else None],
              [key, "scoped owner"])
        outcome = outcomes.get(replay.token(owner))
        if outcome is None:
            exact([None, "not checked", []], [item["verdict"], item["trigger"], item["witnesses"]],
                  [key, "unchecked claim"])
            continue
        exact([outcome["status"], outcome["trigger"].lower()], [item["verdict"], item["trigger"]], [key, "claim"])
        for projected, witness in zip(item["witnesses"], outcome["witnesses"], strict=True):
            exact([witness["code"], location(witness["primary"]["location"]),
                   [location(m["location"]) for m in witness["related"]]],
                  [projected["code"], location(projected["primary"]), list(map(location, projected["related"]))],
                  [key, "scoped witness"])


def compare_projection(key, private, view):
    """Rebuild only the comparison envelope over detached, fully projected facts."""
    journal = private["journal"]
    phases = journal["phases"]
    if private["descriptor"]["purpose"] == "Refresh":
        return
    result = phases[2 if len(phases) == 4 else -1]["projection"]
    expected = dict(result, cost=view["cost"], summary_cost=view["summary_cost"])
    if len(phases) > 1:
        details = dict(result["details"])
        invalid = result["status"] != "Checked"
        details["summary"] = dict(details["summary"], comparison="Invalid" if invalid else "Compared")
        if not invalid:
            before = phases[0]["projection"]
            left, right = [{k: side[k] for k in ("verdict", "presence", "reasons")} for side in (before, result)]
            changed = left != right or before["details"] != result["details"]
            comparison = ["Comparison", dict(before=left, after=right, changed=changed)]
            details["operations"] = [*details["operations"], comparison]
            if journal["trial"]:
                details["operations"].append(view["details"]["operations"][-1])
        expected["details"] = details
    exact(expected, view, [key, "projection before pricing"])


def billing(key, expected, view):
    d = view["details"]
    if "restrictedContribution" not in expected:
        (err,) = d["diagnostics"]
        want, = expected["diagnostics"]
        exact([want["caller"], want["message"], want["code"], False, [], []],
              [location(err["primary"]), err["message"], err["code"], err["restricted"], err["related"],
               err["producers"]], [key, "opaque lookup"])
        return
    active, = [a for a in d["activation"] if a["field"] == "active" and
               visible_name(a["actor"]) == "App::Billing::submit_bill"]
    exact([expected["visibleActive"], expected["restrictedContribution"], True, [], []],
          [list(map(visible_name, active["premises"])), active["restricted"], active["active"],
           active["missing"], active["veto"]], [key, "contribution"])
    sender = {row["key"]: row for row in d["settings"] if visible_name(row["owner"]) ==
              "App::Gateway::sender.submit"}
    setting = sender["relaxed_by"]
    exact([expected["restrictedSenderSetting"], ["App::Gateway::clock_ok", "App::Gateway::link_ok"],
           expected["visibleExcluded"]],
          [setting["restricted"], list(map(visible_name, setting["resources"])),
           list(map(visible_name, sender["without_relaxations"]["resources"]))], [key, "visible setting"])


def strings(tree):
    if type(tree) is str:
        yield tree
    elif isinstance(tree, (dict, list)):
        for child in tree.values() if type(tree) is dict else tree:
            yield from strings(child)


def exposure(f, key, scoped):
    req = f["requests"][key]
    expected = f["observations"][key]
    policy = f["projection"]["scopes"].get(key, {})
    view = scoped["inspection"]
    details = view["details"]
    if "restricted" in expected:
        exact(expected["restricted"], view["restricted"], [key, "restricted"])
    for facts in (policy, expected):
        if "verdict" in facts:
            status = facts["verdict"]
            exact(status.title() if status else None, view["verdict"], [key, "safe verdict"])
        if facts.get("presence") is not None:
            exact(facts["presence"], [view["presence"]["violations"], view["presence"]["unknowns"]],
                  [key, "safe presence"])
    if key.startswith("billing.") and key.endswith(".local"):
        billing(key, expected, view)
    diagnostic = f["projection"]["fields"]["diagnostic"]
    if key == diagnostic["source"]:
        err, = details["diagnostics"]
        exact([diagnostic["show"][0], diagnostic["primary"], diagnostic["related"], True],
              [err["code"], location(err["primary"]), list(map(location, err["related"])), err["restricted"]],
              [key, "duplicate provenance"])
        require(all(hidden not in packed(details).decode() for hidden in diagnostic["hide"]), "private setting")
    if key == "joint.local":
        first, gap, last = details["replay"]
        exact(["Event", "Restricted", "Event"], [first[0], gap, last[0]], [key, "opaque span"])
        exact(["VisibleCall82", "VisibleFinish83"],
              [row[1]["step"]["path"][-1]["name"] for row in (first, last)], [key, "visible steps"])
    if key == "limited.lift":
        exact([], details["replay"], [key, "internal execution only"])
    forbidden = set(expected.get("deny", [])) | set(policy.get("deny", []))
    forbidden.update(policy.get("denied", []))
    forbidden.update(policy.get("hide", []))
    for allowed in req["grant"]["files"]:
        if allowed != "All":
            forbidden.update(set(f["assets"][req["asset"]]["files"]) - set(allowed))
    artifact = scoped["artifact"]
    text = bytes.fromhex(artifact).decode() if artifact is not None else ""
    if artifact is not None:
        exact(text.encode().hex(), artifact, [key, "artifact bytes"])
        require(text and text in scoped["rendered"][0], (key, "unjoined preview"))
    if forbidden:
        # The requester's own scope and selection do not constitute a disclosed fact.
        data = "\n".join([*strings(details), *view["reasons"], *scoped["rendered"], text])
        for item in sorted(forbidden):
            encoded = "".join(f"%{c:02X}" for c in item.encode())
            if item in data or encoded in data:
                raise Mismatch([key, "private disclosure"], "withheld", item)
    if key.startswith("limited.surface") or "operation" in req:
        exact(4, len(scoped["rendered"]), [key, "renderings"])
        for rendered in scoped["rendered"]:
            for word in policy.get("allowed", []):
                require(word in rendered, (key, "missing authorized field", word))
        exact(req.get("operation") in ("packet", "export") and view["status"] == "Checked",
              artifact is not None, [key, "artifact authority"])
        rendered_contract(key, view, scoped["rendered"])
        if view["status"] == "Checked":
            packet = json.loads(scoped["rendered"][-1], object_pairs_hook=unique)
            rows = packet["records"]
            visible = ("Uuid pk=true nullable=false", "Cold -> Warm", "0 -> 1",
                       "VisibleEntry81 -> View::VisibleRule80", "VisibleCall82 -> View::VisibleOwner73.VisibleStep74")
            for pattern in visible:
                require(any(pattern in row for row in rows), (key, "authorized scenario", pattern))
            if "operation" in req:
                preview = rows[-2]
                exact(req["operation"]+" editAuthorized=false", rows[-1], [key, "read-only operation"])
                env = policy["envelope"]["authorized"]
                exact(req["revision"], env["revision"], [key, "proposal basis"])
                for site in (env["clause"], env["operation"]["site"], env["traceAnchor"]):
                    filename, a, line, col, b, last, stop = site
                    require(f"{filename}@{a}..{b}[{line},{col}-{last},{stop}]" in preview, "preview site")
                require('replace "<= 1" with "<= 2"' in preview and "editAuthorized=false" in preview,
                        "missing authorized edit")
                if artifact is not None:
                    exact(preview, text, [key, "complete authorized artifact"])
    else:
        exact([[], None], [scoped["rendered"], artifact], [key, "unrequested transport"])



def estimate(text):
    return max((len(text.encode()) + 3)//4, len(re.findall(r"[a-zA-Z_0-9]+|[^a-zA-Z_0-9\s]", text)))


def wire(kind, title, rows):
    if kind < 2:
        separator = (" | ", "\n  ")[kind]
        return separator.join([title, *rows]) if rows else title + separator
    if kind == 2:
        return "\n".join(packed(x).decode() for x in [title, *rows])
    return '{"status":'+packed(title).decode()+',"records":'+packed(rows).decode()+'}'


def rendered(header, rows):
    def price(kind, items, summary=None):
        cost = 0
        while True:
            title = f"{header} summary={summary if summary is not None else cost} cost={cost} truncated=false"
            packet = wire(kind, title, items)
            n = estimate(packet)
            if n == cost:
                return packet, n
            require(cost < n, "nonmonotone rendering")
            cost = n
    return [price(kind, rows, price(kind, [])[1])[0] for kind in range(4)]


def rendered_contract(key, view, encoded):
    details = view["details"]
    invalid = view["status"] != "Checked"
    scope = "restricted invalid source" if invalid and not details["diagnostics"] else 'Local("View")'
    result = view["verdict"].upper() if view["verdict"] else "INVALID" if invalid else "UNCHECKED"
    status = details["summary"]
    parts = [scope, status["operation"], status["comparison"], status["replay"], result]
    for flag in ("violations", "unknowns"):
        parts.append(flag+"="+str(view["presence"][flag]).lower())
    parts.extend(["reasons="+",".join(view["reasons"]), "restricted="+str(view["restricted"]).lower()])
    payload = json.loads(encoded[-1], object_pairs_hook=unique)
    rows = payload["records"]
    require(type(rows) is list and all(type(r) is str for r in rows), "malformed export")
    exact(rendered(" ".join(parts), rows), encoded, [key, "rendered cost and fields"])


def boundary(key, journal, view):
    pair = journal["boundary"]
    if key not in BOUNDARIES:
        exact(None, pair, [key, "unexpected boundary"])
        return
    short, first = pair["shorter"], pair["first"]
    if short == first:
        raise Mismatch([key, "hidden debit"], "first visible record", "clipped")
    for row in (short, first):
        require(row["truncated"] and row["summary_cost"] == view["summary_cost"], "clipping flags")
        exact(dict(view, truncated=True, cost=row["cost"], details=row["details"]), row, [key, "fixed summary"])
    exact(short["cost"], short["summary_cost"], [key, "empty prefix"])
    require(short["cost"] < first["cost"] <= view["cost"], "visible boundary")
    order = ("refresh", "impacts", "diagnostics", "configuration", "expansion", "claims", "coverage",
             "activation", "settings", "dependencies", "premises", "declarations", "operations", "replay")
    summary = view["details"]["summary"]
    exact([summary, summary], [short["details"]["summary"], first["details"]["summary"]],
          [key, "mandatory status"])
    taken = False
    for k in order:
        item = view["details"][k]
        empty = None if k in ("refresh", "configuration", "expansion") else []
        exact(empty, short["details"][k], [key, "empty prefix", k])
        prefix = empty
        if not taken and item != empty:
            taken = True
            prefix = item if empty is None else item[:1]
        exact(prefix, first["details"][k], [key, "first prefix", k])
    require(taken, (key, "missing visible prefix"))


def refresh(f, key, req, view):
    expected = f["observations"][key]
    info, summary = view["details"]["refresh"], view["details"]["summary"]
    exact(None, view["verdict"], [key, "no Changes verdict"])
    if req.get("stale"):
        exact(["Stale", None, []], [summary["comparison"], info, view["details"]["impacts"]], [key, "stale"])
    elif view["status"] != "Checked":
        exact(["Invalid", None], [summary["comparison"], info], [key, "invalid refresh"])
    elif "trustedSource" in req:
        exact("Incomplete", summary["comparison"], [key, "limited changes"])
        exact(dict(same_source=None, same_ownership=None, same_model=None, parses=None), info,
              [key, "restricted refresh"])
    else:
        require(info is not None and info["parses"] is not None, "fresh parse ledger")
        total = len(f["assets"][req["after"]]["files"])
        exact(total, sum(info["parses"]), [key, "parse count"])
        if "parseEligible" in expected:
            exact(len(expected["parseEligible"]), info["parses"][0], [key, "parse reuse"])
        if info["same_source"] is not None:
            exact("Refresh", summary["comparison"], [key, "paired refresh"])
            exact(req["revision"] == req["after_revision"], info["same_source"], [key, "source equality"])
        else:
            exact("Incomplete", summary["comparison"], [key, "incompatible context"])
        if expected.get("semanticComparison") in ("equal", "changed"):
            # A change in the exposure of a declaration or proof bounds changes
            # verification authority, even when the underlying model is identical.
            equal = expected["semanticComparison"] == "equal"
            authority = key in ("refresh.private.0", "refresh.privacy.0", "refresh.privacy.1")
            model_equal = equal or authority or key == "refresh.budget.0"
            exact(model_equal, info["same_model"], [key, "model equivalence"])
            if expected["ownershipChange"] or authority:
                exact(False, info["same_ownership"], [key, "changed binding"])
        if expected.get("semanticComparison") in ("invalid", "incompatible context"):
            exact([None, []], [info["same_model"], view["details"]["impacts"]], [key, "no paired model"])
        replay.changes(key, view["details"]["impacts"])


def scoped_response(f, key, private, response):
    req, journal = f["requests"][key], private["journal"]
    category, scoped = response
    exact("Scoped", category, [key, "response"])
    view = scoped["inspection"]
    status, summary = view["status"], view["details"]["summary"]
    require(type(view["cost"]) is int and type(view["summary_cost"]) is int and
            0 < view["summary_cost"] <= view["cost"] and view["truncated"] is False, (key, "pricing"))
    exact([private["grants"]["current"], private["submitted"]["selection"], summary],
          [view["scope"], view["selection"], scoped["outcome"]], [key, "scope and status"])
    if req["selection"] == "Changes":
        refresh(f, key, req, view)
    if journal["trial"]:
        replay.mutation(f, key, journal, view)
    if req["origin"] == "path":
        exact("Checked", summary["replay"], [key, "successful replay"])
        exact(len(journal["replays"]), sum(row[0] == "Terminal" for row in view["details"]["replay"]),
              [key, "visible terminal count"])
    elif key == "joint.local":
        exact("ObservedOnly", summary["replay"], [key, "reduced trace"])
    elif not journal["trial"] or f["mutations"][key]["operation"] == "skip":
        exact("NotRequested", summary["replay"], [key, "no replay credit"])
    else:
        exact("Checked", summary["replay"], [key, "variant replay"])
    if status != "Checked":
        exact(["Invalid", None], [summary["operation"], view["verdict"]], [key, "diagnostics only"])
    exposure(f, key, scoped)
    compare_projection(key, private, view)
    boundary(key, journal, view)


def ledger(f, key, private, response, mode):
    req, observed = f["requests"][key], f["observations"][key]
    work = private["work"]
    require(type(work) is list and len(work) == 5 and all(type(x) is int and x >= 0 for x in work)
            and work[4] <= work[3] and (mode == "live" or work[4] == 0), (key, "work counters"))
    journal = private["journal"]
    failed = denial(key, observed, private)
    if failed:
        exact(failed, response, [key, "failure only"])
        exact(dict(phases=[], replays=[], trial=None, stale=None, boundary=None), journal, [key, "no payload"])
        exact([0]*4, work[1:], [key, "no proof work"])
        return
    if "trustedSource" in req or req["origin"] in ("validation", "limit"):
        exact([0]*4, work[1:], [key, "no new proof"])
    exact(key in f["mutations"], journal["trial"] is not None, [key, "mutation request"])
    names = phase_names(req, key, f)
    phases = journal["phases"]
    exact(len(names), len(phases), [key, "phase count"])
    for n, (asset, phase) in enumerate(zip(names, phases, strict=True)):
        lifted = bool(req["lift"]) and (n == 2 or key in f["mutations"])
        invalid = diagnostics(key, f, asset, phase, lifted)
        view = phase["projection"]
        exact([0, 0, False], [view["summary_cost"], view["cost"], view["truncated"]], [key, "unpriced"])
        full = full_access(private["grants"], view["selection"])
        wanted = not invalid and req["origin"] not in ("validation", "limit") and "trustedSource" not in req
        exact(wanted, phase["proof"] is not None, [key, "proof admission", n])
        if invalid:
            stage = None if not full else next((stage for stage, code, *_ in phase["issues"] if
                                                code.startswith("E_")), None)
            exact(["Invalid", stage], view["status"], [key, "diagnostic phase"])
        else:
            exact("Checked", view["status"], [key, "status"])
        if wanted:
            replay.proof_contract(f, key, private, phase, asset, n, lifted, mode)
            proof_projection(key, phase["proof"], view, full, dict(private["blobs"]))
            if key.startswith("refresh.move."):
                site, = [e[1]["occurrence"]["site"] for e in view["details"]["operations"]
                         if e[0] == "Event" and e[1]["action"] == ["Call", "Ok"]][:1]
                filename = next(p for p in f["assets"][asset]["files"] if p.startswith("app/orders"))
                source = f["assets"][asset]["files"][filename].encode()
                start = source.index(b"OrderCreated.ack")
                exact([filename, start, start + 16], [site["path"], site["start"], site["end"]], [key, "paid ack"])
        elif "trustedSource" not in req or req["selection"] == "Changes":
            exact(None, view["verdict"], [key, "validation only"])
    if len(phases) == 4:
        for i in (1, 3):
            exact(phases[0], phases[i], [key, "empty and restored controls", i])
    replay.replays(f, key, private, names)
    replay.work_contract(f, key, private, mode)
    if key in IDENTITY:
        exact(["Identity", [False, key.endswith("reserved_profile"), False]], response, [key, "profile"])
    elif req["origin"] == "limit":
        expected = f["antecedents"]["d"][key][mode]["expected"]
        cause = expected["omission"]
        denied = ["ProofBudget", *cause[1:4]] if cause else None
        exact(["Limit", dict(consumed=expected["consumed"], denied=denied)], response, [key, "cursor"])
        exact([0]*5, work, [key, "narrow cursor"])
    else:
        scoped_response(f, key, private, response)



def view_digest(view):
    return digest(packed(view))


def substitute_site(row, old, updated):
    if type(row) is list:
        return sum(substitute_site(item, old, updated) for item in row)
    if type(row) is not dict:
        return 0
    if "utf16" in row and location(row) == old:
        row.get("span", row)["start"] = updated[1]
        row["utf16"]["start"] = dict(line=updated[2], character=updated[3])
        return 1
    return sum(substitute_site(v, old, updated) for v in row.values())


def exchanged(row, remote):
    """Rebind the paid remote execution to the timeout request and reframe its binary identity."""
    def framed(text):
        return len(text.encode()).to_bytes(8, "big") + text.encode()
    private = row["private"]
    other = remote["private"]
    end = deepcopy(other["journal"]["replays"][0]["terminals"][0])
    record = end["record"]
    record["variant"]["owner"] = TIMEOUT
    foreign = bytes.fromhex(dict(other["blobs"])[record["bytes"]])
    require(foreign.count(framed(REMOTE)) == 1, "unique execution identity")
    replacement = foreign.replace(framed(REMOTE), framed(TIMEOUT))
    record["bytes"] = record["fingerprint"] = digest(replacement)
    previous = private["journal"]["replays"][0]["terminals"][0]
    blobs = dict(private["blobs"])
    del blobs[previous["record"]["bytes"]]
    blobs[record["bytes"]] = replacement.hex()
    private["blobs"] = [[k, v] for k, v in sorted(blobs.items())]
    private["journal"]["replays"][0]["terminals"] = [end]
    private["journal"]["phases"][0]["projection"] = deepcopy(other["journal"]["phases"][0]["projection"])
    row["response"] = deepcopy(remote["response"])


class Contract:
    """One validated owner per call. References may precede their owner on disk."""
    def __init__(self, frozen, mode):
        self.f = frozen
        self.mode = mode
        self.done = False
        self.owners = {}
        self.faults = {}
        self.responses = {}
        self.views = {}
        self.boundaries = {}
        self.identities = {}
        self.normalized = {}
        items = [item for name, a in frozen["assignments"].items() if name != "fault.6" for item in a["cases"]]
        counts = Counter(k for x in items for k in x)
        require(mode in ("live", "absent") and counts == {"owner": 544, "ref": 627}, "owner coverage")
        require(replay.keys([x["owner"] for x in items if "owner" in x]) == set(map(replay.token, frozen["requests"]))
                and frozen["requests"].keys() == frozen["observations"].keys(), "oracle coverage")
        exact([{"ref": k} for k in (FAULT, TIMEOUT, PEER)], frozen["assignments"]["fault.6"]["cases"],
              ["challenge owners"])

    def _validate(self, key, actual):
        exact(["owner", "private", "response"], sorted(actual), [key, "receipt"])
        exact(key, actual["owner"], [key, "owner"])
        private = actual["private"]
        request(self.f, key, private)
        tables = Tables(self.f["assets"], private, key)
        public = private["after"] or private["source"]
        if key in self.f["mutations"]:
            public = private["journal"]["phases"][1]["revision"]
        tables.walk(actual["response"], [public["digest"]])
        ledger(self.f, key, private, actual["response"], self.mode)

    def observe(self, owner_id, actual):
        key = owner_id
        require(not self.done and key in self.f["requests"] and key not in self.owners, (key, "unexpected owner"))
        self._validate(key, actual)
        req, private = self.f["requests"][key], actual["private"]
        self.owners[key] = view_digest(actual)
        self.identities[key] = (private["source"], private["after"])
        if key in (PEER, FAULT, TIMEOUT, REMOTE):
            self.faults[key] = deepcopy(actual)
        if key in BOUNDARIES:
            self.boundaries[key] = view_digest(private["journal"]["boundary"])
        self.responses[key] = view_digest(actual["response"])
        if actual["response"][0] == "Scoped":
            view = actual["response"][1]["inspection"]
            self.views[key] = (view_digest(view), view_digest(view["details"]))
            if "identicalExceptCaller" in self.f["observations"][key]:
                caller = deepcopy(view)
                caller["details"]["diagnostics"][0]["primary"] = None
                self.normalized[key] = view_digest(caller)
        if key.startswith(("what_if/", "sensitivity/")) and req["origin"] in ("what_if", "sensitivity"):
            self.normalized[key] = replay.shared_identity(private)

    def finish(self):
        require(not self.done and self.owners.keys() == self.f["requests"].keys(), "missing owner")
        for key, req in self.f["requests"].items():
            if "trustedSource" in req:
                exact(self.identities[req["trustedSource"]], self.identities[key], [key, "trusted resident"])
            if "operation" in req:
                baseline = "limited." + req["asset"]
                exact(self.views[baseline], self.views[key], [key, "reinspection"])
            if key.startswith("what_if/"):
                other = "sensitivity/" + key.split("/", 1)[1]
                if other in self.owners:
                    exact(self.normalized[key], self.normalized[other], [key, "shared lift evidence"])
                    exact(self.responses[key], self.responses[other], [key, "origin independence"])
        for suffix in ("peer", "same", "rename", "nested"):
            exact(self.responses[BASE], self.responses[BASE+"."+suffix], [suffix, "hidden-only edit"])
        exact(self.boundaries[BASE], self.boundaries[PEER], ["visible boundary"])
        for suffix in ("failure", "witness", "unknown", "both"):
            exact(self.views[BASE][1], self.views[BASE+"."+suffix][1], [suffix, "safe summary only"])
        exact(self.responses[BASE+".failure"], self.responses[BASE+".witness"], ["private witness multiplicity"])
        for variant in ("audit_typo", "absent_invalid"):
            exact(self.normalized["billing.audit_ok.local"], self.normalized["billing."+variant+".local"],
                  ["failed lookup differential"])
        self.done = True

    def challenge(self, reframe):
        require(self.done and len(self.faults) == 4, "validate every parent before challenging")
        failures = []

        def reject(key, row, field, reason):
            framed = reframe(key, row)
            exact(row, framed, [key, "challenge roundtrip"])
            try:
                self._validate(key, framed)
            except Mismatch as mismatch:
                exact(field, mismatch.path, [key, "challenge reason"])
                failures.append(reason)
            else:
                raise ValueError((key, "undetected challenge", field))
            exact(self.owners[key], view_digest(self.faults[key]), [key, "corrupted parent"])

        row = deepcopy(self.faults[FAULT])
        row["private"]["journal"]["trial"]["judgment"] = ["Ok", [["Killed", FAULT], "NamedFailure"]]
        reject(FAULT, row, [FAULT, "unfiltered prerequisite", 1, 0], "unfiltered prerequisite")
        row = deepcopy(self.faults[PEER])
        response = row["response"][1]
        packet = json.loads(response["rendered"][-1], object_pairs_hook=unique)
        header = packet["status"].rsplit(" summary=", 1)[0]
        response["rendered"] = rendered(header, [*packet["records"], "PrivatePeer"])
        rendered_contract(PEER, response["inspection"], response["rendered"])
        reject(PEER, row, [PEER, "private disclosure"], "private disclosure")
        row = deepcopy(self.faults[PEER])
        boundary_pair = row["private"]["journal"]["boundary"]
        # At exactly the first complete price, even one unit of hidden work
        # forces the preceding prefix. Use its already paid, complete price.
        short, first = boundary_pair["shorter"], boundary_pair["first"]
        require(first["cost"] - 1 >= short["cost"], "missing visible threshold")
        boundary_pair["first"] = deepcopy(short)
        reject(PEER, row, [PEER, "hidden debit"], "hidden debit")
        row = deepcopy(self.faults[FAULT])
        site = self.f["witnesses"]["held.skip"][0]["primary"]["site"]
        raw = self.f["assets"]["held.skip"]["files"][site[0]].encode()
        changed = [site[0], site[1]+1, *coordinate(raw, site[1]+1), *site[4:]]
        require(substitute_site(row, site, changed) > 1, "missing primary joins")
        reject(FAULT, row, [FAULT, "refused call site", 2], "changed witness site")
        row = deepcopy(self.faults[TIMEOUT])
        exchanged(row, self.faults[REMOTE])
        reject(TIMEOUT, row, ["checkout.timeout", "applied execution", 0, 0], "swapped execution")
        for key, parent in self.faults.items():
            exact(self.owners[key], view_digest(parent), [key, "parent unchanged"])
        return failures

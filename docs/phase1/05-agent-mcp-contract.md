# Faro Studio v2 · Phase 1: Agent-First MCP Contract

> **Status:** Spike A deliverable. Implementation-ready contract for the v0.1 MCP surface. It replaces the 5-tool list in [`01`](./01-ir-and-visual-notation.md) §6.3 / [`02`](./02-pre-code-design-prover.md) §5.2 and the 7 candidates in [`04`](./04-notes-and-agent-first-ideas.md) §2.
> **Inputs:** the multi-model coding-agent roundtable (`coder-claude`: legacy refactor / cross-service, board #44; `coder-gpt`: greenfield / bug hunt, board #43) plus the synthesizer's own working-coder view (Claude Opus). Constraints come from [`03`](./03-critical-review-and-decisions.md) §5–§6, which fix the wedge, the ≤ 200 ms warm-prove gate, determinism and the verdict vocabulary.
> **Related:** [`06-dsl-and-abstraction-benchmark.md`](./06-dsl-and-abstraction-benchmark.md) (notation spike; see §8 for the patch-syntax tie-in).

---

## 0. Decision Summary

**The v0.1 agent surface has four tools.** `03` §6 also budgets four MCP tools; this contract keeps that count and changes what the tools do.

| # | Tool | One-line reason to exist | Warm p95 | Response cap |
| :-: | :--- | :--- | :-: | :-: |
| 1 | **`faro_slice`** | Learn the ~15 facts that matter in about 1.5k tokens, instead of reading 30–60 files. | ≤ 50 ms | 1.5k default, 4k max |
| 2 | **`faro_what_if`** | Stateless dry-run of 0–3 patch variants: verdict, blast radius, cycle delta, counterexample, minimal core, pre-checked repairs, and a comparison matrix. | ≤ 50 ms (`impact`) / ≤ 200 ms (`prove`) | 800 per variant, 2k total |
| 3 | **`faro_propose`** | The **only write path**. It persists a proposal and renders a visual diff for human approval, which then lands under CAS. | ≤ 100 ms | 200 |
| 4 | **`faro_packet`** | Exports the approved design as a pre-implementation checklist, work packages, scenarios or DDL. | ≤ 100 ms | 1.2k default, 3k max |

**Cut or merged (nothing is lost):** `faro_impact` → `what_if(depth:"impact")`. `faro_compare_plans` → `what_if(variants:{A,B,C})`. `faro_why_blocked` → each blocking finding carries `core[]` and `repairs[]`, and follow-ups go to `slice(targets:["finding:F1"])`. `faro_cycles` → the `cycles` delta in every `what_if`, and `include:["cycles"]` in `slice`. `faro_assume` → `what_if(assume:{lift|add|rank})`. `faro_prove` → `what_if` with no variants. `faro_apply_design_patch` → `propose` + human approve. `faro_export_blueprint` → `packet(format)`. `faro_present_proposal` → `faro_propose`.

---

## 1. Roundtable Synthesis

### 1.1 Where all three agents agreed

1. **`slice` is always the first call.** Orientation is the largest token sink today: coder-claude estimates 60–100k tokens to learn about 15 facts.
2. **`what_if` is the core tool.** A dry-run that returns a verdict and a concrete counterexample is the reason to use Faro at all.
3. **`why_blocked` should not be a separate round trip.** The minimal conflict set and repairs belong inline in the failing result.
4. **Patches must be a small op language, never a YAML rewrite.** All three named the same dealbreaker: *"60 lines of YAML to test a 3-line idea costs more than grep."*
5. **Latency must stay in the milliseconds, and output must be deterministic.** Any cold indexing step or second-scale call sends the agent back to grep.
6. **The counterexample must be a short step trace that maps to IR node IDs**, so the agent can act on it in one turn.

### 1.2 Where they differed, and how this contract resolves it

| Topic | coder-gpt | coder-claude | Opus (synthesizer) | **Resolution** |
| :--- | :--- | :--- | :--- | :--- |
| `impact` | Keep it as a separate tool | Merge it into `what_if` | Merge it; it is a strict subset of what_if | `what_if(depth:"impact")`: E0–E2 only, ≤ 50 ms, no state exploration |
| `compare_plans` | Fold it into `what_if` with `compare:true` | Keep it only if all patches share one base and return a small matrix | Fold it in; Claude's conditions become the semantics | `variants:{A,B,C}` + `shared` ops on one `base`. A matrix is appended when there are ≥ 2 variants |
| `present_proposal` | Keep it | Demote it; it is human-facing, not part of the agent loop | Keep it, but **reframe it as the only write path** | `faro_propose`. Agents never edit normative IR directly (CODEOWNERS / `proof.lock`) |
| Response format | JSON | Compact text, JSON on request | Token cost decides | **Fixed line grammar by default** (`content`). `format:"json"` returns `structuredContent` with the same fields. Never both, because that doubles tokens |
| Budget overrun | **Abort** the call | Truncate, with an `expand` hint | Aborting leaves the agent with nothing: dealbreaker | **Never abort.** Truncate in priority order (block > warn > info > context) and return a `more:` cursor |
| Missing primitive | `faro_assume(id,value)` | `faro_cycles`, `faro_bind`, `faro_commit_check` | Assumption-lifting is the critic's sensitivity report | `assume` param (v0.1). Cycle delta is built in (v0.1). Bindings anchor `packet`/`slice` when the sidecar exists (v0.1 best effort). `faro_drift` in v0.2 |
| Delta vs. full report | Not raised | Deltas vs. baseline by default | Agree; this is the main noise fix | `include_preexisting:false` by default. Pre-existing findings are reported as a count only |

### 1.3 Top non-obvious insights from asking working agents

1. **`faro_assume` and assumption-sensitivity ranking are the same primitive.** GPT wanted to inject a hypothesis cheaply. The critic (`03` §4.1) wanted every assumption lifted in turn to rank load-bearing risk. A single `assume:{lift:[…]|add:[…]|rank:true}` parameter gives both, at one extra exploration per assumption.
2. **`prove` is `what_if` with an empty patch.** Baseline proving and speculative proving share one code path, one cache key `(base_digest, ops_digest, assume, depth, bounds)` and one determinism test. This is what keeps the surface at four tools.
3. **Plan comparison without escalation share rewards the lazy design.** `03` §4.2 found that 61–70% of terminal states escalate. A matrix that compares only invariants passed would pick "escalate everything". Every variant row therefore reports `esc` (escalated / terminal), `asm_new` (newly load-bearing assumptions) and `locks_over_io`.
4. **An unchecked repair is a guess.** Exploration takes milliseconds, so Faro re-runs each suggested repair and marks it `✓<verdict>` or `?` (unchecked, budget exhausted). The agent applies a verified fix in the next turn without a second round trip.
5. **`why_blocked` is just a slice centred on a counterexample.** `slice(targets:["finding:F1"])` returns the neighbourhood of the failing trace. No extra tool is needed.
6. **Delta-first matters more than raw speed for trust.** Forty pre-existing debt findings that bury the one the agent introduced is the noise dealbreaker. Faro keeps a baseline verdict per `base_digest` and reports only what changed.
7. **Agents edit by analogy, so `like <existing_id>` is the highest-leverage patch op.** Cloning `beginRefund` and overriding two fields cuts patch tokens about 3–5× compared with spelling out a full port. The expanded form is always visible in the `propose` diff, so nothing is hidden.
8. **Large artifacts go to disk, never into context.** Scenario packs, DDL and full traces are written under `.faro/out/`. The tool returns `{path, digest, count}`.
9. **Honest coverage is a header field, not a footnote.** In v0.1 Faro cannot see code, so every response says `bind=0/6 code_sync=unverified` plus explicit `unknowns[]` (for example, *IdP timeout unmodeled*). A green verdict over a toy model that hides its scope is worse than no verdict, as coder-claude put it.

---

## 2. Agent Dealbreakers → Hard Design Rules

### 2.1 Dealbreakers (any one of these makes agents bypass Faro)

| ID | Failure mode | Raised by |
| :-: | :--- | :--- |
| D1 | Latency > ~1 s per call, or any cold-start or indexing step | all |
| D2 | Stale or unbound spec returning a clean "OK" | claude, opus |
| D3 | Patch authoring costs more tokens than grepping | all |
| D4 | Noisy, unranked output where pre-existing debt buries the new finding | claude |
| D5 | "VERIFIED" that hides its bounds and assumptions | claude, opus (`03` §7) |
| D6 | Token overrun: an unbounded dump, or an aborted call with no answer | gpt, claude |
| D7 | Non-determinism: two runs disagree, so results can be neither cached nor compared | gpt, opus |

### 2.2 Hard rules (testable; each is a CI gate or a contract test)

| Rule | Requirement | Kills |
| :--- | :--- | :-: |
| **R1 Latency** | Warm p95 on the reference example (`03` §6 gate): `slice` ≤ 50 ms, `what_if depth:impact` ≤ 50 ms, `what_if depth:prove` (k ≤ 2, p = 1) ≤ 200 ms per variant, 3 variants ≤ 300 ms wall (variants run in parallel). Cold first call ≤ 1.5 s, because the IR stays resident and a file watcher re-parses incrementally. Every call accepts `deadline_ms` (default 2000). On expiry it returns the partial findings plus `UNKNOWN(deadline)` instead of hanging. | D1 |
| **R2 Token caps** | Caps are hard and enforced server-side using the same `tok` estimator in every response header. Defaults are in §0. Overflow truncates deterministically in priority order and returns `more:<cursor>`. Calls are never aborted. | D6 |
| **R3 Stateless dry-runs** | `what_if` never mutates disk or the IR. The same input gives byte-identical output. The only stateful tool is `propose`, and it does not change canonical IR until a human approves. | D7 |
| **R4 Zero patch-syntax friction** | Ops are one-line strings (§4.5). They address nodes **by ID only**, never by array index or line number. They **never need double quotes or backslashes**, so there is no JSON-escaping trap. All parse errors come back at once, each with `op[i] col` and a `did_you_mean` that is a complete, valid op. | D3 |
| **R5 Delta-first** | Findings are relative to the baseline verdict at `base`. `include_preexisting` defaults to `false`; pre-existing findings appear as a count. | D4 |
| **R6 Honesty header** | Every response starts with one header line: `base` digest, verdict kind and bounds, `bind`/`code_sync`, `tok used/cap`, `truncated`. Verdicts use only the `02` vocabulary (`PROVEN`, `PROVEN_UNDER(A…)`, `BOUNDED_OK(k,p)`, `VIOLATED`, `UNKNOWN(reason)`) and always list assumptions and `unknowns[]`. | D2, D5 |
| **R7 Severity tiers** | `block` / `warn` / `info`, sorted in that order and never mixed. Only `block` makes a variant non-viable. | D4 |
| **R8 Observable counterexamples** | At most 8 steps, written as `actor step port:outcome[branch]` (G15: observable terms only, no internal state vector). They map 1:1 to a scenario test. The full trace is written to disk and returned as `trace_path`. | D6 |
| **R9 Stale-base safety** | `base` is the semantic IR digest (it excludes `description`, per `04` §6). A mismatch returns `E_STALE_BASE{current, changed_ids[]}`, so the agent can re-slice with `since` instead of starting over. | D2 |
| **R10 Single write path** | Normative changes (contracts, invariants, machines, obligations, assumptions) go through `propose` and need human approval. Non-normative edits (`description`, layout) may set `approval:"auto_if_non_normative"`. | D2 |

---

## 3. The Tool Surface

### 3.1 v0.1 (Weeks 1–4, matching `03` §6)

| Tool | v0.1 scope | Why a working agent needs it |
| :--- | :--- | :--- |
| `faro_slice` | Targets: IDs, flows, `finding:Fn`. `radius` 0–3. `include` filter. `view: full\|boundary`. `since` delta. Domain-namespaced IDs parsed, single domain loaded. | It replaces about 45k tokens of orientation reading (§7). Without it, nothing else gets called. |
| `faro_what_if` | `shared` + 0–3 `variants`. `depth: impact\|prove`. `assume: lift/add/rank`. Bounds k ≤ 2, p = 1. Cycle delta for all 4 codes. Pre-checked repairs. Comparison matrix. | Choosing the wrong design is the most expensive mistake an agent makes. This makes the choice in milliseconds, before any code is written. |
| `faro_propose` | Persists `.faro/proposals/P-nnnn.json`. Renders a **static HTML/Mermaid** diff with obligation lifelines and the counterexample path (the `03` §6 visual). Lists `open_questions[]`. Approval via `farocli proposal approve`, which applies the change under CAS. | Agents need a governed write path, and humans need a picture, not 300 lines of YAML. |
| `faro_packet` | `format: checklist \| work_package \| scenarios \| ddl`. `scenarios` and `ddl` are written to disk. Anchors come from the `.faro/bindings` sidecar if present, otherwise `unbound`. | Turns the proof into the exact guards, branches and tests the agent must write. This is the step that converts verification into fewer escaped bugs. |

**MCP resources** (`faro://system/overview`, `faro://flow/{id}`, …, from `01` §6.3) remain for humans and UI clients. Agents should use `slice`, because resources are not token-budgeted.

### 3.2 v0.2 (only after the `03` §6 exit gate passes)

| Addition | Trigger |
| :--- | :--- |
| **Multi-domain composition:** `slice(domains:["checkout","fulfillment@boundary"])`; `what_if` checks `Guarantees(A) ⇒ Requires(B)` across edges and reports cross-domain cycles (§6) | Second real domain diagram exists |
| **`faro_drift(diff_summary | paths)`**: spec ↔ code drift once Phase-2 bindings exist. This is coder-claude's `commit_check`, and it makes `code_sync` real | Phase-2 SCIP bindings |
| `include:["anchors"]` resolved through SCIP, replacing the hand-written sidecar | Phase-2 bindings |
| Bounds k = 3, `partitions ≥ 2` (the global SKU example from `03` Decision 6) | Prover v0.2 |
| `faro_import_schema` exposed over MCP (CLI-only in v0.1) | Brownfield onboarding |
| Interactive canvas approval in place of the static HTML | UI v0.2 gate |

### 3.3 Survival test: every tool against "would I call this before touching code?"

- `slice`: **always**, as the first call.
- `what_if`: **always** before committing to a design, and again after every repair idea.
- `propose`: **once per task**, whenever normative IR changes. Not calling it means the spec rots.
- `packet`: **once per task**, right before coding. It is what I paste into my working plan.
- Anything else I would call less than once per task, so it is a parameter, not a tool.

---

## 4. Shared Conventions

### 4.1 Response header (line format; always line 1)

```text
FARO <tool> dom=<domain> base=<digest7> [verdict] ms=<n> tok=<used>/<cap> bind=<b>/<n> code_sync=<unverified|ok|drift> truncated=<0|n> [more=<cursor>]
```

### 4.2 Finding object (shared by `what_if` and `slice`)

```json
{"id":"F1","sev":"block","code":"E_LOCK_HELD_ACROSS_EXTERNAL_IO","at":"flow.partial_refund.r3_refund_payment","new":true,
 "msg":"lock.order_row held r2..r5 across ext(payment_psp)",
 "cex":["A1 r2 beginRefund:ok[+lock.order_row]","A1 r3 refundPayment:GatewayTimeout[applied]","A2 s6 persistConfirmed:blocked(lock.order_row)"],
 "core":["lock.order_row.reentrant=false","flow.partial_refund.hold_locks r2..r5","comp.payment.refundPayment.effects ext(payment_psp)"],
 "repairs":[{"id":"R1","ops":["…"],"checked":"BOUNDED_OK"}],
 "trace_path":".faro/out/9f3c2a1/F1.trace.json"}
```

The caps are hard: `cex` ≤ 8 steps, `core` ≤ 5 items (minimal, not unique; `02` B12), `repairs` ≤ 3, `msg` ≤ 20 tokens.

### 4.3 Error codes the agent must handle

| Code | Meaning | Agent's next move |
| :--- | :--- | :--- |
| `E_OP_PARSE` | `{at:"variants.A[2]", col, got, expected[], did_you_mean}` | Resend the corrected op |
| `E_UNKNOWN_ID` | `{id, nearest[3]}` | Pick from `nearest` |
| `E_PATTERN_OWNED` | `{id, callsite, args[]}`: the target was expanded from a `std::patterns` call | Edit the pattern args instead |
| `E_DANGLING` | `{id, refs[]}`: `del` of a node that is still referenced | Re-point the `refs` first |
| `E_STALE_BASE` | `{current, changed_ids[]}` | `slice(since:<old base>)`, then retry |
| `E_BUDGET` | Never returned for output. Only returned if `max_tokens` is below the minimal header plus top finding (about 80 tokens) | Raise `max_tokens` |
| `UNKNOWN(deadline\|non_separable_realizability\|state_cap)` | Honest non-verdict (`02` §3.2) | Narrow the targets or bounds |

### 4.4 The three cycle classes (four codes, all delta-reported)

| Code | Layer | Witness format | Default |
| :--- | :--- | :--- | :--- |
| `E_COMPONENT_CYCLE` | L0 graph (`allowed_deps`, `invokes`) | `comp.a → comp.b → comp.a` | block; opt-out only with `async_feedback: true` on the edge |
| `E_SCHEMA_FK_CYCLE` | L1 schema | `orders.hold_id → inventory_holds.order_id → orders` (non-null FKs) | block unless the FKs are `deferrable` |
| `E_LOCK_ORDER_CYCLE` | L3 locks | `A1: order_row→inventory_hold ‖ A2: inventory_hold→order_row` | block |
| `E_UNBOUNDED_FLOW_CYCLE` | L3 flows | `s4 → c2 → s4` with no `max_attempts` | block |

`what_if` always returns `cycles:{added:[],removed:[]}`, empty when nothing changed, so agents can rely on the field being present. A full audit is `what_if` with no variants and `include_preexisting:true`.

### 4.5 Patch ops ("op lines"): the agent editing syntax

```text
add <kind> <id> [like <existing_id>] [<inline-body>]
set <id>.<field> (= | += | -=) <value>
del <id>
kinds: schema column port transition state step invariant assumption lock obligation flow export
```

- **No double quotes or backslashes anywhere.** Everything after `=` is a value or a `FaroExpr` that runs to the end of the line. Enum literals use single quotes (`'Held'`), which are safe inside JSON strings.
- **Types use the IR shorthand:** `Int?(0..100)`, `Text(1..128, bytes)`, `Id<orders>`, `Row<orders>`, `Pick<payments,[payment_id]>`.
- **`like` clones the full node, then later `set` ops override it.** It is deterministic, and the expansion is shown in the `propose` diff and in `what_if`'s `expanded_ops_digest`.
- **Removing a node that something references is an error, not an auto-rewire:** `del` of a referenced step returns `E_DANGLING{refs[]}`, listing every reference.
- **Op lines are the DSL's statement syntax, used as patch commands.** `<inline-body>` and `<value>` are literal `.faro` (Candidate B) clauses, parsed by the same `faro_core::ir` sub-parsers (`06` §5.2), so agents learn one notation. `description` values are raw rest-of-line text. Nodes produced by a pattern return `E_PATTERN_OWNED` (§8).

### 4.6 Domain-namespaced IDs (Day-1 guardrail from `04` §4)

- The canonical form is `<domain>::<local_id>`, for example `commerce_checkout::comp.payment.charge`.
- **Responses state the domain once in the header (`dom=`) and use local IDs inside it.** Qualified IDs appear only for cross-domain references, which saves about 6 tokens per ID.
- Inputs accept local IDs, resolved against `dom`, or qualified IDs.

---

## 5. Tool Schemas

### 5.1 `faro_slice`

**Input**
```json
{"targets":["comp.payment.refundPayment","flow.refund"],
 "radius":1,
 "include":["contracts","machines","locks","obligations","invariants","assumptions","cycles","unknowns"],
 "view":"full",
 "since":null,
 "max_tokens":1500,
 "format":"line"}
```
`targets` may be an ID, a flow, an invariant, a table, `finding:Fn`, or `domain::*@boundary` (v0.2). `radius` counts edges in the unified graph (invokes, reads/writes, FKs, lock co-acquisition, obligation create/discharge, invariant scope). `view:"boundary"` returns only `exports` (ports, events, public contracts and assumptions). `since:<digest>` returns only the nodes that changed.

**Output (JSON form; the line form is shown in §7, Turn 1)**
```json
{"hdr":{"dom":"commerce_checkout","base":"9f3c2a1","tok":[615,1500],"bind":[0,6],"code_sync":"unverified","truncated":0},
 "nodes":[{"id":"comp.payment.refundPayment","k":"port","sig":"(order_id, idem_key:Text(1..128)) ok|RefundRejected|env GatewayTimeout","fx":["ext(payment_psp)","writes(payments)"],"idem":["order_id","idem_key"],"asm":["A_idempotent_psp","A_remote_settles_before_next_call"],"obl":"discharges_if_active ChargeObligation"}],
 "invariants":[{"id":"inv.no_double_refund","scope":"always","expr":"refund_count in 0..1","load_bearing_for":["flow.refund"]}],
 "cycles":[],
 "unknowns":["U1 comp.auth.verifySession: no env_choices (IdP timeout unmodeled)"],
 "verdict_at_base":{"v":"BOUNDED_OK","k":2,"p":1,"esc":[4,9],"asm":7},
 "omitted":{"count":0,"expand":null}}
```

### 5.2 `faro_what_if`

**Input**
```json
{"base":"9f3c2a1",
 "shared":["add column orders.refunded_cents Int(0..10000000) = 0"],
 "variants":{"A":["…op lines…"],"B":["…op lines…"]},
 "depth":"prove",
 "bounds":{"k":2,"p":1},
 "assume":{"lift":[],"add":[],"rank":false},
 "include_preexisting":false,
 "check_repairs":true,
 "deadline_ms":2000,
 "max_tokens":2000,
 "format":"line"}
```
`variants` may be empty: that is a baseline prove, and replaces `faro_prove`. `depth:"impact"` runs only E0–E2 (graph, types, ranges): blast radius and cycles, no state exploration. `assume.rank:true` re-proves once per assumption and appends `asm_rank:[{id, breaks:[inv…]}]`. This is the `03` §4.1 sensitivity report.

**Output (per variant, JSON form)**
```json
{"v":"A","verdict":"VIOLATED","bounds":{"k":2,"p":1},
 "asm":7,"asm_new":["A_remote_settles_before_next_call@flow.partial_refund.r3"],
 "esc":[4,13],"locks_over_io":0,
 "impact":{"ports":4,"invariants":3,"tables":2,"flows":3,"ids":["flow.checkout.c2_refund_payment","…"]},
 "cycles":{"added":[],"removed":[]},
 "findings":[{"id":"F1","sev":"block","code":"E_UNMAPPED_INPUT","…":"see §4.2"}],
 "preexisting":0,
 "unknowns":["U1","U2"]}
```
**Comparison** (appended when there are ≥ 2 variants):
```json
{"compare":{"rule":"min(block) > verdict strength > min(asm_new) > min(esc share) > min(impact)",
  "cols":["verdict","block","warn","asm_new","esc","impact","locks_over_io"],
  "rows":{"A":["VIOLATED",1,2,1,"4/13",12,0],"A+R1":["BOUNDED_OK",0,2,1,"4/13",13,0],"B":["VIOLATED",2,1,1,"7/13",12,1]},
  "pick":"A+R1"}}
```
`pick` is a **deterministic lexicographic rule**, printed in the response, not an opinion. Rows for repaired variants (`A+R1`) appear only for repairs marked `checked`.

### 5.3 `faro_propose`

**Input**
```json
{"base":"9f3c2a1","ops":["…shared + A + R1…"],
 "title":"Partial refunds via ledger reservation",
 "rationale":"A+R1 is the only variant with 0 blocking findings; B holds lock.order_row across the PSP call.",
 "open_questions":["…"],
 "evidence":{"what_if":"wi-9f3c2a1-7c41"},
 "approval":"human"}
```
**Output**
```json
{"id":"P-0007","status":"pending","url":".faro/proposals/P-0007.html","digest_after":"4be81d0",
 "diff":{"add":{"port":3,"flow":1,"column":1,"invariant":1},"del":{"invariant":1},"mod":{"port":1,"step":2}},
 "normative_changes":2,"verdict_after":"BOUNDED_OK(k=2,p=1)"}
```
The server re-runs the evidence on `propose`, which costs milliseconds. It refuses with `E_EVIDENCE_MISMATCH` if the ops differ from what was proven. If `base` moves before approval, the approval fails with `409`, and the agent re-runs `what_if`.

### 5.4 `faro_packet`

**Input**
```json
{"proposal":"P-0007","format":"checklist","max_tokens":1200}
```
`target:"flow.x"` can replace `proposal` for an existing design. `format:"scenarios"|"ddl"|"work_package"` writes to `.faro/out/` and returns `{path, digest, count}` plus a summary of at most 100 tokens.

**Output (JSON form)**
```json
{"hdr":{"proposal":"P-0007","approved":true,"digest":"4be81d0","tok":[308,1200],"bind":[0,6]},
 "items":[{"id":"K1","kind":"txn","text":"reservePartialRefund: check refunded_cents+amount<=amount_cents and write in ONE db_txn","src":["inv.refund_total_bounded"],"anchor":"unbound","test":"S12"}],
 "artifacts":[{"format":"scenarios","path":".faro/out/P-0007.scenarios.json","count":6}]}
```
`kind ∈ {txn, guard, idem, branch, lock, call, asm, no, test, unk}`. Each item text is at most 30 tokens. If `approved:false`, the header says so and every item is prefixed `DRAFT`. Agents may still read it, but must not treat it as approved.

---

## 6. Multi-Diagram Composition Hooks

| Hook | v0.1 (Day-1 guardrail) | v0.2 |
| :--- | :--- | :--- |
| Namespaced IDs | `<domain>::<id>` parsed and stored; every response header carries `dom=` | Unchanged; cross-domain references are always qualified |
| `exports:` boundary | Accepted and validated in a single file: ports, events, public contracts and assumptions. `slice(view:"boundary")` returns exactly this | Imported by other domain files |
| Black-box queries | `slice(targets:["commerce_checkout::*@boundary"])` on the loaded domain | `slice(domains:["checkout","fulfillment@boundary"])` loads one domain fully and the other as a black box, in one call (coder-claude) |
| Composition check | None | `what_if` adds `E_CONTRACT_MISMATCH` (`Guarantees(A) ⇏ Requires(B)` on types, nullability, ranges, event schema, obligation handoff) and cross-domain `E_COMPONENT_CYCLE` |
| Impact across domains | `impact.domains:[]` is always present, and empty in v0.1 | It lists downstream domains whose imported boundary changed, without exploring their internals (G1: no flattening) |

---

## 7. Worked Agent Transcript: "Add partial refunds"

**Token counting:** Faro payload sizes below are **measured** on the exact blocks in this section with two proxies, `bytes / 4` and a word-and-punctuation lexical count. The tables report the **larger** of the two. No real tokenizer was available offline. The grep-first column is an **estimate** taken from the panel (coder-claude: 30–60 files, 60–100k tokens for a larger change), scaled down to this smaller change. It becomes a measured number in the Week-0 trial (§9).

**Turn 0: Operator intent**
> "Customers should be able to refund *part* of an order, several times, but never more than they paid. Don't break checkout."

**Turn 1: Agent → `faro_slice`**

<!-- T1-req -->
```json
{"targets":["comp.payment.refundPayment","flow.refund"],"radius":1,"include":["contracts","machines","locks","obligations","invariants","assumptions","cycles","unknowns"],"max_tokens":1500}
```
<!-- T1-resp -->
```text
FARO slice dom=commerce_checkout base=9f3c2a1 tok=615/1500 bind=0/6 code_sync=unverified truncated=0
# machines
ChargeLifecycle@payments.status Uncharged|Captured|Refunded ctr net_captures(0..2,ghost) refund_count(0..2,ghost)
  Captured->Refunded via refundPayment Δnet_captures-1 Δrefund_count+1
  Refunded->Refunded via refundPayment Δrefund_count+1
  env refundPayment#GatewayTimeout [not_applied|applied]
OrderLifecycle@orders.status None|Confirmed|Refunding|Refunded|RefundFailed
  Confirmed|RefundFailed->Refunding via beginRefund; Refunding->Refunded via completeRefund; Refunding->RefundFailed via abortRefund
# ports
comp.payment.refundPayment(order_id, idem_key:Text(1..128)) ok|RefundRejected|env GatewayTimeout ext(payment_psp) idem[order_id,idem_key] asm[A_idempotent_psp,A_remote_settles_before_next_call] discharges_if_active ChargeObligation
comp.order_ledger.beginRefund(order_id) ok Row<orders>|OrderNotFound|OrderNotRefundable|env LedgerWriteFailed txn lock.order_row creates RefundInFlight
comp.order_ledger.completeRefund(order_id) ok|env LedgerWriteFailed txn lock.order_row discharges RefundInFlight
comp.order_ledger.abortRefund(order_id) ok|env LedgerWriteFailed txn lock.order_row discharges RefundInFlight
callers(refundPayment): flow.refund.r3, flow.checkout.c2 (compensation)
# schemas
orders pk order_id; amount_cents Int(1..10000000); status Enum[Confirmed,Refunding,Refunded,RefundFailed]; fk user_id,hold_id
payments pk payment_id; uk(order_id,idem_key); amount_cents Int(1..10000000); status Enum[Captured,Refunded]
# invariants touching targets
inv.no_double_refund always: refund_count in 0..1   [load-bearing: full-refund-only design]
inv.no_double_charge always: net_captures in 0..1
inv.refund_completion_consistency on_invoke completeRefund: Charge=Refunded && Hold=Released
inv.order_settlement_conservation on_quiescence: 4 settled disjuncts | any_active(ReconciliationPending)
# flow.refund (7 steps)
r1 verifySession > r2 beginRefund > r3 refundPayment(retry<=2) > r4 releaseStock > r5 completeRefund
  r3 RefundRejected>rc1 abortRefund; r3 GatewayTimeout>rc2 escalate; r4,r5 env>rc2
# locks lock.order_row(rank1,non-reentrant) lock.inventory_hold(rank2); no hold_locks spans
# cycles none (component|fk|lock|flow)
# unknowns
U1 comp.auth.verifySession: no env_choices (IdP timeout unmodeled)
U2 partitions=1: cross-order races out of scope
# verdict@base BOUNDED_OK(k=2,p=1) esc(refund from Confirmed)=4/9 asm=7
```

The agent now knows the 15 facts it needs: two callers of `refundPayment` (including **checkout compensation**), that `inv.no_double_refund` encodes the full-refund-only design, that `r4` releases stock, which locks exist, and what is unmodeled. **No source files have been read yet.**

**Turn 2: Agent → `faro_what_if` (Option A: ledger reservation vs. Option B: serialize with the order lock)**

<!-- T2-req -->
```json
{"base":"9f3c2a1","depth":"prove","bounds":{"k":2,"p":1},
 "shared":[
  "add column orders.refunded_cents Int(0..10000000) = 0",
  "set comp.payment.refundPayment.in += amount_cents: Int(1..10000000)",
  "set ChargeLifecycle.counters += refunded_cents(0..10000000, ghost)",
  "del inv.no_double_refund",
  "add invariant inv.refund_total_bounded always: ChargeLifecycle.refunded_cents <= orders.amount_cents",
  "add flow flow.partial_refund like flow.refund",
  "del flow.partial_refund.r4_release_stock",
  "set flow.partial_refund.r3_refund_payment.next = r5_complete_refund",
  "set flow.partial_refund.r3_refund_payment.in_map.amount_cents = request.amount_cents",
  "set flow.refund.r3_refund_payment.in_map.amount_cents = r2_begin_refund.order.amount_cents"],
 "variants":{
  "A":[
   "add port comp.order_ledger.reservePartialRefund like comp.order_ledger.beginRefund",
   "set comp.order_ledger.reservePartialRefund.in += amount_cents: Int(1..10000000)",
   "set comp.order_ledger.reservePartialRefund.fails += RefundExceedsCapture",
   "set comp.order_ledger.reservePartialRefund.requires = orders.refunded_cents + in.amount_cents <= orders.amount_cents",
   "add port comp.order_ledger.abortPartialRefund like comp.order_ledger.abortRefund",
   "set flow.partial_refund.r2_begin_refund.invokes = comp.order_ledger.reservePartialRefund",
   "set flow.partial_refund.rc1_abort_refund.invokes = comp.order_ledger.abortPartialRefund"],
  "B":[
   "set flow.partial_refund.hold_locks = lock.order_row from r2_begin_refund to r5_complete_refund"]},
 "check_repairs":true,"max_tokens":2000}
```
<!-- T2-resp -->
```text
FARO what_if dom=commerce_checkout base=9f3c2a1 depth=prove k=2 p=1 variants=2 ms=171 tok=471/2000 bind=0/6 code_sync=unverified preexisting=0
A VIOLATED asm=7 asm_new=[A_remote_settles_before_next_call@partial_refund.r3] esc=4/13 cycles+0-0 impact ports=4 inv=3 tables=2 flows=3
  block F1 E_UNMAPPED_INPUT flow.checkout.c2_refund_payment.in_map.amount_cents (refundPayment gained a required input)
    core: refundPayment.in.amount_cents required · flow.checkout.c2 invokes refundPayment
    repair R1 ✓BOUNDED_OK: set flow.checkout.c2_refund_payment.in_map.amount_cents = s2c_price_cart.cart.total_cents
  warn F2 W_NORMATIVE_WEAKENED inv.no_double_refund removed; replaced by inv.refund_total_bounded (behaviour-extending: human approval)
  warn F3 W_ASSUMPTION_SCOPE_GROWN A_remote_settles_before_next_call now per refund request, not per order (late refund landing after abort)
B VIOLATED asm=7 asm_new=[A_remote_settles_before_next_call@partial_refund.r3] esc=7/13 locks_over_io=1 cycles+0-0
  block F4 E_LOCK_HELD_ACROSS_EXTERNAL_IO flow.partial_refund r2..r5 holds lock.order_row over ext(payment_psp)
    cex(4): A1 r2 beginRefund:ok[+lock.order_row] > A1 r3 refundPayment:GatewayTimeout[applied] > A2 checkout.s6 persistConfirmed:blocked(lock.order_row) > A1 r3 retry:GatewayTimeout > rc2 escalate
    core: lock.order_row.reentrant=false · partial_refund.hold_locks r2..r5 · refundPayment fx ext(payment_psp)
    repair R2 ✓BOUNDED_OK: = variant A ops 1-7 (reserve amount in txn, release lock before PSP call)
  block F5 E_UNMAPPED_INPUT (same as F1) repair R1
compare rule: min(block) > verdict > min(asm_new) > min(esc) > min(impact)
       verdict    block warn asm_new esc   impact locks_over_io
  A    VIOLATED   1     2    1       4/13  12     0
  A+R1 BOUNDED_OK 0     2    1       4/13  13     0
  B    VIOLATED   2     1    1       7/13  12     1
pick=A+R1
```

The **"don't break checkout"** risk surfaced as F1 before any code existed: checkout's compensation step would have refunded with no amount. The agent's intuitive design, B (serialize with the existing lock), is rejected with a 4-step counterexample, and its checked repair converges on A.

**Turn 3: Agent → `faro_propose` (visual handoff to the human)**

<!-- T3-req -->
```json
{"base":"9f3c2a1","ops":["<shared 10> + <A 7> + <R1 1>"],"evidence":{"what_if":"wi-9f3c2a1-7c41","variant":"A+R1"},
 "title":"Partial refunds via ledger reservation",
 "rationale":"Only variant with 0 blocking findings; B holds lock.order_row across the PSP call (F4).",
 "open_questions":[
  "Approve replacing inv.no_double_refund with inv.refund_total_bounded (F2)?",
  "Late-landing timed-out refunds (F3): accept A_remote_settles_before_next_call as an ops SLA, or require PSP void-by-key fencing?",
  "Partial refunds do not release inventory (r4 removed). Correct for the business?"],
 "approval":"human"}
```
<!-- T3-resp -->
```text
FARO propose dom=commerce_checkout base=9f3c2a1 P-0007 pending url=.faro/proposals/P-0007.html digest_after=4be81d0 tok=66/200
diff +port 2 +flow 1 +column 1 +invariant 1 -invariant 1 ~port 1 ~step 3 normative_changes=2 verdict_after=BOUNDED_OK(k=2,p=1) esc=4/13
```

The human opens `P-0007.html`, a static Mermaid flow with obligation lifelines, the F4 counterexample path highlighted, and the three open questions. They answer Q2 with "require fencing" and approve with `farocli proposal approve P-0007`. The change lands under CAS. Because of the fencing answer, the agent adds one checklist note rather than a new design round.

**Turn 4: Agent → `faro_packet` (pre-implementation checklist)**

<!-- T4-req -->
```json
{"proposal":"P-0007","format":"checklist","max_tokens":1200}
```
<!-- T4-resp -->
```text
FARO packet dom=commerce_checkout P-0007 approved digest=4be81d0 items=11 tok=308/1200 bind=0/6 anchors=unbound
K1  [txn]    reservePartialRefund: in ONE db_txn under lock.order_row check refunded_cents+amount<=amount_cents, write it, else RefundExceedsCapture  <inv.refund_total_bounded>
K2  [guard]  amount_cents in 1..10000000 at entry (comp.checkout.partialRefund.in)
K3  [idem]   refundPayment: per-request refund_idem_key; never derive it from order_id alone  <A_idempotent_psp>
K4  [branch] r3 GatewayTimeout -> escalate (rc2); NEVER abortPartialRefund after an ambiguous timeout
K5  [branch] r3 RefundRejected -> abortPartialRefund: subtract the reserved amount (deterministic, safe)
K6  [lock]   never hold lock.order_row across refundPayment  <F4>
K7  [call]   checkout c2 compensation passes amount_cents = cart.total_cents  <R1>
K8  [asm]    PSP adapter fences late refunds (void by idem key) before abort — operator decision on F3
K9  [no]     partial refund must NOT release the inventory hold
K10 [test]   6 scenarios -> .faro/out/P-0007.scenarios.json (S12: concurrent 60+60 of 100, second gets RefundExceedsCapture; S13: timeout[applied]+retry)
K11 [unk]    IdP timeout unmodeled (U1): follow existing auth handling
```

### 7.1 Token accounting

| Phase | Grep-first agent (estimate) | Faro-first agent (measured proxy, this section) |
| :--- | :-: | :-: |
| Orientation | ~45k: ~22 files (refund handler, PSP adapter, order repo, inventory service, migrations, lock util, checkout saga, tests) + ~8 greps | **T1:** 71 req + 615 resp ≈ **0.7k** |
| Compare two designs | ~12k: more reading and reasoning. B would usually be **implemented first** and its lock hazard found in review or production (coder-claude pain point #3) | **T2:** 398 req + 471 resp ≈ **0.9k** |
| Human handoff | ~1.5k of prose, no diagram, assumptions implicit | **T3:** 179 req + 74 resp ≈ **0.25k** |
| Checklist | None (the agent's own notes) | **T4:** 25 req + 308 resp ≈ **0.33k** |
| Implementation reading | Already loaded | ~12k, targeted: K1–K11 name the 6 places to touch |
| **Total before writing code** | **~58k** | **~2.1k** Faro (all 4 turns, 8 payloads) + ~12k targeted reads ≈ **~14k** |

**Honest reading:** Faro saves **orientation and design-selection** tokens (about 57k → about 2k).  All four Faro responses also stayed well under their caps (615/1500, 471/2000, 66/200, 308/1200). It does not save implementation reading. The bigger win is not tokens but **bugs that never get written**: F1 (checkout compensation without an amount), F4 (lock across PSP), and the S12 race (60+60 of 100). The grep-first path usually finds these in review, or not at all. Whether this holds is decided by the `03` §6 A/B gate, not by this transcript.

---

## 8. Coding-Agent Editability Verdict (cross-check with `06`)

`06` adopts the `.faro` DSL: Candidate B grammar plus Candidate C `std::patterns`, with one shared parser that also parses the op lines. This contract agrees with that choice. Agents never write whole spec files through MCP; they write **op lines**, whose bodies are **literal `.faro` (Candidate B) clauses**.

**Predicted syntax-error ranking, fewest errors first.** These are hypotheses to be measured in Week 0, not results.

| Rank | Edit form | Why |
| :-: | :--- | :--- |
| 1 | **Op lines + `.faro` B clauses** (`set comp.x.requires = orders.refunded_cents + in.amount_cents <= orders.amount_cents`) | One line, addressed by ID, no indentation, no `"` or `\` inside JSON. Errors point to `op[i] col` |
| 2 | Whole-file `.faro` B edits | Brace-delimited and `faro fmt` canonical. The main risk is unbalanced braces in long blocks; multi-error recovery mitigates it |
| 3 | `.faro` C pattern calls | Wrong argument arity or meaning, and the expansion is invisible unless the agent reads `faro expand` |
| 4 | KDL 2.0 | v1 vs. v2 confusion (`true` vs `#true`), and expressions still live inside quoted strings |
| 5 | YAML / RFC 6902 JSON Patch | Indentation plus nested quotes, or array indices that drift between `slice` and `what_if` |

**Two rules this adds to §4.5:**

1. **Raw-text values.** `"text"` literals (`description`, ticket `reason`) are the only place `.faro` uses `"`. In op lines, `set <id>.description = <rest of line>` takes raw text with no quotes, so the zero-escape rule holds everywhere.
2. **Pattern-owned nodes.** If an op targets a node that a C pattern expanded (for example a `two_phase_lease` transition), Faro returns `E_PATTERN_OWNED{callsite, args[]}`. The agent then edits the pattern's arguments; it never patches expanded output that `faro fmt` would discard. v0.2 adds `detach <id>`, which inlines the expansion at that call site so it can be hand-edited.

**Unchanged rules:**

- Address nodes by ID, never by index or line number.
- One statement per line.
- Use `like` plus `set` overrides, which match how agents edit by analogy.

**Week-0 metric:** first-try parse and typecheck pass rate for 20 seeded edit tasks per notation, run by at least 2 agent models.

---

## 9. Implementation Notes (AGENTS.md layering) & Week-0 Additions

| Concern | Lives in | Notes |
| :--- | :--- | :--- |
| Slice graph, radius walk, token-budgeted renderer, finding/verdict model, op-line parser, `like` expansion, cycle detection (4 codes), proposal store | `faro_core::query`, `faro_core::patch`, `faro_core::prove`, `faro_core::proposal` | The line and JSON renderers are pure functions of one core result struct, which guarantees format parity |
| MCP transport, DTOs, `structuredContent` vs `content` selection, `deadline_ms` enforcement | `faro_server` | Thin layer. DTOs are translated to core types (AGENTS.md) |
| `farocli proposal approve\|list\|show` | `src/farocli/src/pages/proposals/` (`state.rs`, `ui.rs`, `http_client.rs`) | Follows the farocli page convention |
| Contract tests: latency (R1), caps (R2), byte-identical output (R3), `did_you_mean` is always a valid op (R4), delta-only (R5) | `src/Faroe2e/` HTTP + MCP scenarios | Each rule in §2.2 maps to at least one e2e |

**Week-0 metric added to `03` §6:** *orientation tokens per task*, for the same task with and without Faro, on the 3 trial flows. This turns §7.1's estimate column into a measurement.

---

## 10. Open Questions for the Engineer

1. **Default `format`:** this contract picks the line grammar (cheaper; agents read it fluently). If MCP clients converge on feeding `structuredContent` to models, flip the default to JSON. The core struct is the same either way.
2. **`check_repairs` cost:** each checked repair is one more exploration, so up to 3 per block finding. That fits 200 ms on the reference example. On larger models it may need `check_repairs:"first"`.
3. **`approval:"auto_if_non_normative"`:** should agents be allowed to land `description`-only edits without a human? This contract says yes, because those edits never touch the proof digest.
4. **Repairs that edit a different flow than the one the agent targeted** (R1 edits `flow.checkout`): should these always be raised to `normative_changes` for human visibility? This contract says yes, through the `propose` diff.

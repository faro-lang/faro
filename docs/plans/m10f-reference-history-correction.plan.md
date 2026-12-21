# Staged Reference compiler correction for prior-step history

**Decisions locked. [Independent readiness passed](m10f-reference-history-correction.review.md#independent-readiness-verification). Implementation requires separate approval.** Checkpoint 2 failed. Preserve the [validator decisions](m10f-prior-outcome-validator.review.md#user-decisions) and the [M10 stop](../roadmap/milestones/m10.md). No correction, trial replay, validator acceptance, integration, pin change, or M10f work is authorized here. Even a successful correction cannot clear those later decisions.

## Problem and scope

A valid data comparison can suppress an obligation leak. The proposed validator would also expose stale step observations across loops and rollback, and a commit error can land on a step that cannot produce it. A checked program needs either supported execution with defensible attribution or an explicit limit on the affected claim. Refusing every outcome guard would lose required coverage.

F means faro-lang at `707a08657903517254edea1db2f1e32e27f25dc4`. S means sibling faro-studio at `0e25b7ca9dc123434c3a4007320d56b57352d185`. The untracked [validator plan](m10f-prior-outcome-validator.plan.md) and review match the trial manifest. Preserve them and the three independent roadmap edits. Follow [M10 §0 and §5](../roadmap/milestones/m10.md), [M10e handoff](m10e-implementation.review.md), [04 ordinary expressions](../lang/04-faro-v0.3-syntax-spec.md#other-syntax-and-metadata), [03 transfers](../lang/03-faro-v0.2-syntax-spec.md#L414), [04 checkout](../lang/04-faro-v0.3-syntax-spec.md#catalog-outcomes), [verification philosophy](../architecture/verification-philosophy.md) and [ADRs 004, 006, 008 and 009](../architecture/decisions/README.md). Preserve A, D1A–D4A, N1, U1, S1 and the independent language oracle.

### Evidence to preserve

Private trial 02, directory `/private/tmp/faro-m10fv02`. Preserve its README, independent High review, immutable freeze and all attempts outside both repositories. SHA-256 of `freeze/manifest.json` is `c796d1c0f2b1ad86dd94e644f44b2f28232ea8dcdabbacadae7696ccf78780f4`. Reconstruct portable fixtures independently from [the exact sources and edits](m10f-prior-outcome-validator.plan.md#3-ordered-feasibility-checkpoints). Never depend on a temporary path at build time.

Both modes reproduced the Static unresolved pair, then passed the isolated refund comparison. Original-validator controls exited 0. The trial safety batch exited 101 in both modes. Each saw 19 Checked, 16 admitted, three precise refusals and two invalid inputs. Use per-route evidence, even where an individual recording assertion passed.

| Family | What failed or held |
|---|---|
| M | In equality, membership and plain goto, naming the read step x made d compare Ready against slot 3 containing success. Safety was PROVED. Label-only rename yielded UNKNOWN. Plain goto reproduces before the validator edit. |
| H | On a success → p success → a Skip → b with O still open, stale success sent b to clear_it. First bypass and direct production distinguished the two unambiguous histories. |
| T1 | Abort restored Open, but b relied on p's earlier success and returned normally. The forced transfer exposed the leak. |
| T2 | Writer 0 supplies Busy. Exiting infallible read 1 was tracked and read at b. The commit assignment targets 1 on a feasible boundary. This follows from source, indices and execution together. No trace exposed that slot. T2_reach retained immediate and applied prefixes, **no distinct rollback prefix or merge record**. That comparison remains incomplete. |
| K | Both success and an explicit error spelling 'ok' matched. Six leaks, distinct named routes, plus Destination duplicate rejection. Preserve this positive evidence. |

## Example usage

With future correction authorization only, from F run the staged test under each pinned environment.

```sh
cargo test --locked --offline -p faro_engine --features m9-stage --lib candidate::evidence::input::history::tests::mixed_data -- --exact --nocapture
```

Use [M](m10f-prior-outcome-validator.plan.md#m-mixed-data-and-history-expected-stop) with k set to plain `goto h`. The critical lines are

```faro
x: let x = c.read_value()
d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
leak: c.open_it() return ok()
```

With only the step renamed to read_step, both inputs must remain Checked. Under A both Reference compilations return `CoverageGap::Unsupported("unsupported_step_guard")` and both `Claim::Safety(A::f)` results are UNKNOWN for that reason. Neither d reads history. The singleton Ready data value would require the leak on any future supported path.

## Decisions locked

The user accepted A + A1 and both operational safeguards in response to the [independent critique](m10f-reference-history-correction.review.md). Scope stays staged. Attribute the exact operation refused by the compiler and independently demonstrate the routes the refusal prevents us from visiting. A1 changes the evidence standard for a **future** trial. The original validator plan and trial 02 remain unmodified and failed at checkpoint 2.

### Closed decisions

| Decision | Choice | Status | Why / new facts |
|---|---|---|---|
| Binding | Direct equality and nonempty all-tag membership, earlier actual steps, normal first then compensation | Accepted | Earlier user decision. No validation edit. |
| A | Refuse unsupported Reference data guards, ambiguous Reference loop history and genuine tracked transaction outcomes in all staged editions | Accepted | Preserve proved and violated controls outside the refused operation. No new execution semantics. |
| A1 | Attributed guarded H/T refusals plus mandatory separate forced routes, including staged delta and merge evidence | Accepted | Requires a separately reviewed validator-plan amendment before any rerun. No retrospective change to acceptance. |
| Operational ambiguity | Probe first. Halt on actual data interpreted as history or inconclusive evidence | Accepted | A confirmed mismatch requires a separate correction plan and approval. |
| Operational precision | Preserve valid data-only execution on both labels. Narrow incidental tracking before the transaction check | Accepted | A label collision cannot justify refusal or a change to data semantics. |
| Shipping and authority | Shipping exposure unassessed. Independent plan clearance precedes separate implementation authority | Accepted | Any v0.2 investigation or shared repair needs separate scope. No authorization implied for validator work or M10f. |

**Out of scope.** No new grammar, AST, formatter, static typing, public bridge, profile, dependency, solver behavior, capability selection, assumptions, grants, proof reuse, kernel state or shipping change. No catalog, self-model, UI, CLI, MCP, transport, workflow, benchmark, evaluation, due-case or historical edits. No replacement validator, lexical bypass, edits to earlier assertions, waiver, f evidence or mutation credit. M10g owns the four catalog migrations and 22 identities with 30 enforcing pairs, h the remaining fixtures and evaluation, i the handoff, M11 production cutover and M12 extended reporting. Keep watchdog isolation mandatory.

## File tree for A + A1

C = F/crates/faro_engine/src/candidate, E = F/crates/faro_engine/src/check/e3, T = F/tools/ci/m10. The present work covers planning documents and the roadmap handoff only. All executable changes below require subsequent authorization. No S delta.

| Action | Paths | Purpose |
|---|---|---|
| A | F/docs/plans/m10f-reference-history-correction.plan.md, F/docs/plans/m10f-reference-history-correction.review.md | Draft, coordinator's separate critique and decisions |
| M | F/docs/roadmap/progress.md, F/docs/roadmap/milestones/m10.md, F/docs/roadmap/roadmap.md | Record the failed trial, decisions and pending authorization |
| A | F/docs/plans/m10f-reference-history-correction-implementation.review.md | Future correction evidence and limits |
| M | C/evidence/input.rs | Bind staged checks at the only checked statement compilation call |
| A | C/evidence/input/history.rs, C/evidence/input/history/tests.rs | Admission rules, opt-in decision capture and six staged test roots |
| M | C/m10c_tests.rs | Make only the existing test-only lexical_analyze helper pub(super) for the genuine private operational controls. Preserve its body and every assertion. |
| M | E/explore/audit.rs, E/explore/search.rs | Bounded test-only incoming edge observations for actual Reference searches |
| M | F/tools/ci/check_m10.py, T/materialize.py, T/technology.py, T/portable.py | Exact permissions, pairs, fingerprint review and normalized pin after targeted success |
| D | None | Preserve historical inputs and prior registrations |

## Reuse map

- [Bindings::compile_flow](../../crates/faro_engine/src/candidate/evidence/input.rs#L434-L501) already binds callee slots for every selected flow. Use its context, source table, lowered calls, checked signatures and [normal-first flat index](../../crates/faro_engine/src/check/e0_resolve/flows_cfg.rs#L56-L99). Respect [local and linked resolution](../../crates/faro_engine/src/candidate/calls.rs#L96-L141) and the expression tape from ordinary static checks.
- [Checked lowering](../../crates/faro_engine/src/check/e3/model/checked.rs#L123-L166) shares [tracking and transfer compilation](../../crates/faro_engine/src/check/e3/model/flows.rs#L141-L181) with shipping. [The common helper](../../crates/faro_engine/src/check/e3/model/helpers.rs#L14-L72) looks only at the first segment and drops non-tags. Constrain its input before tracking and check its result. Leave shipping Builder and the helper unchanged.
- [Reference slots](../../crates/faro_engine/src/check/e3/explore/eval_pred.rs#L271-L299) store strings. [Operational advance](../../crates/faro_engine/src/check/e3/explore/operational/edges.rs#L5-L29) and [value lookup](../../crates/faro_engine/src/candidate/operational/values.rs#L308-L344) distinguish first skip from lost evidence. Operational guards use typed choices. Keep that independent path and its existing forward-reference tests.
- [Reference discovery](../../crates/faro_engine/src/check/e3/explore/search.rs#L410-L454) already computes the canonical destination. [Audit](../../crates/faro_engine/src/check/e3/explore/audit.rs#L11-L122) keeps first parents, source edges and operational merges. None alone records a merged ordinary Reference transaction edge.

## Phases after approval

### 1. Authenticate and freeze independently

Repeat [baseline authentication](m10f-prior-outcome-validator.plan.md#1-authenticate-and-reproduce-red) on both owners including separate working, staged, ignored and untracked inventories, M9i identities, 87-path e manifest, both 425 + 24 owner indexes and blobs, 801-input pin, e reports, toolchain, exports, probe and selectors. Verify trial hashes and derivations separately. Reconcile all intervening documents. Stop on missing authority or unexplained drift. Keep all logs, targets, attempts and managed assets private outside both trees.

Freeze sources, expected ordinals and sites, hand-derived outcomes, directions, proof settings, selectors, stop conditions and raw evidence schema before observations. Use authenticated disposable copies and unchanged validation. Never apply the trial patch, execute trial selectors or activate another validation path for Reference. Reproduce the original M plain-goto differential first and the T2_reach observation limit separately.

### 2. First stop for operational ambiguity

Before any correction or tracking change, install only disposable test wiring for the two baseline probes in §1 and **operational_data** (test-only module declarations and assertions at the planned paths). Run the entire fixed comparison in both modes. Keep these tests in the eventual correction if it can proceed. Use the actual editions and report joins in §5. No direct evaluator substitution.

Use M's singleton no-crash harness. Add `struct R { outcome: Enum['Ready'] }` and `port read_record() { returns { ok: R, logic_err: ['Bad'] } }`. Use these steps, changing only the producer label x to read_step in each pair.

```faro
a: c.tick()
x: let x = c.read_record() catch { 'Bad' => goto d }
d: c.tick() if x.outcome == 'Ready' { goto good } else { goto bad }
good: c.tick() return ok()
bad: c.tick() return ok()
```

For the first-bypass pair replace the first step with `a: c.tick() goto d` in both. Require ordinary Checked. Match the exact family, actor, predecessor, PC d, path world, binding and guard in report.states, conditions, branches, omissions and actual successor visits. Separate success and Bad by channel and predecessor. Also freeze success only (omit logic_err and catch) and error only (`returns { ok: R when false, logic_err: ['Bad'] }`, retaining catch). Leave Bad enabled as in the [existing history controls](../../crates/faro_engine/src/candidate/m10c_tests/fixtures.rs#L1236-L1247). Omit ensures throughout, so there is no separate [Realizability claim](../../crates/faro_engine/src/candidate/claims.rs#L120-L121). Require the actual Bad edge. Record each comparison independently. On success require a record with Ready, true and good. On error and first bypass the local is absent. Require `MissingEvidence("binding")` at that guard, affected UNKNOWN, neither a Boolean nor a transfer for that world. A history-tag or Skipped comparison, any label-dependent fallback, or a masked result blocks progression. This risk follows from [local removal](../../crates/faro_engine/src/candidate/operational/paths.rs#L648-L660) and [runtime lookup](../../crates/faro_engine/src/candidate/operational/values.rs#L308-L344). It has **not** been reproduced here.

Add an infallible scalar pair using M's plain-goto steps with and without a clean transaction around the read. Copy only T's relational datastore declaration. Put `[reads: [db.rows]]` on read_value and wrap x alone in `transaction(db)` for the clean variant. Repeat with the success-only record and read_record. For the unrelated transaction replace h with `h: c.touch()` inside the transaction, adding `[reads: [db.rows]] port touch()` and keeping x outside. Leave ordinary tick outside transactions. Require a real data match and the leak on both labels, with the same admission and branch. Log the original incidental track flag separately. An unused extra slot alone is a tracking defect in scope. Mistaken evaluation, a missing required comparison, invalid setup or unrelated gap stops the correction before wider work. Preserve every attempt and request a separate decision on a confirmed ambiguity. Never use corrected tracking to erase the baseline failure.

### 3. Bind actual reads and record every admission attempt

At C/evidence/input.rs use the existing Bindings and flow index. Add parent-visible private methods in history.rs, `fn guards(&self, id: &DeclId, flat: &FlatFlowIndex<'_>) -> Result<Guards>` and `fn check_history(&self, flat: &FlatFlowIndex<'_>, program: &mut CompiledFlow, guards: &Guards) -> Result<()>`. No public signature change. Resolve once per flow. Keep guard sites and operands in source order within normal-first consumer order. Use the first failed operation deterministically.

**Attribution.** Build a private decision at the actual check before mapping a refusal to CoverageGap. Include declaring flow DeclId, consumer Site::Step or Site::Block and ID where available, arm ordinal, expression occurrence (file, node, byte range), operand ordinal, optional producer DeclId and flat index, stage (shape, binding, lowered, transaction or bypass), accepted or rejected and exact reason. Data has no history producer. Under cfg(test), use a scoped thread-local recorder in history.rs, disabled by default, with unwind-safe reset and a 256-attempt and 4096-decision cap. Mark overflow incomplete without changing the verifier. At compile_family entry capture entry ID, family argument, actual edition (None family means Reference), ordered active invariants, call sequence and participating flow checks. Capture actual admission or error on return including early exits, using a private inner body wrapper. Before gap conversion record the decision, including accepted earlier arms, checked track set and any offending edge or transaction. Record direct compilation and assessment separately. Keep public reasons and output unchanged. Independently corrupt consumer, producer, occurrence, stage and attempt number and force premature k refusal in the recorded comparison. Each must fail even with identical final UNKNOWN.

1. Preserve checked u16::MAX step and block counts before allocation. Pair guard expressions to the exact Role::Expression and Role::FieldPath tape using calls::flow_nodes, consuming catch returns and transfer values in [existing order](../../crates/faro_engine/src/candidate/calls/static_checks.rs#L235-L353). Check one-to-one pairing and reject missing structural evidence with `missing_checked_operand`. Use declaration identity, never span alone. Respect [lexical scope](../../crates/faro_engine/src/candidate/references.rs#L60-L106). For a step transfer at i, a non-discard binding is visible iff its first normal-first index ≤ i. Arguments and catches precede the current binding. Block transfers use the final environment. A later bind alone never shadows an earlier guard, even across a back edge or reversed physical section order. Reserve input, result, visible locals and resolved links for data.
2. Reference, in both feature builds, requires the [exact shape and domain](m10f-prior-outcome-validator.plan.md#2-trial-static-rule-in-the-disposable-copy) of every conditional step arm. Require one unqualified unlinked step.outcome, actual earlier same-flow Kind::Step, bound callee and effective signature. Preserve exact quoted success and both error channel keys, source order and duplicate list elements. Refuse data, malformed shapes and conditional block transfers with `Unsupported("unsupported_step_guard")` before permissive tracking. No partial lists or new Static codes. Preserve terminal targets and unconditional blocks.
3. For private operational editions retain typed transfer selection. Index genuine unshadowed, unlinked one-segment plus exact outcome-field references throughout step and block guards, including Boolean compositions and existing lexical forward references. Check the actual called-step identity. Derive visibility syntactically, independent of world contents. Call checked::compile_statements once. On its private operational result **before publication**, intersect the old tracked set with this genuine producer set. Require every genuine producer already tracked, and clear only proven incidental flags. Stop on any unclassified difference. Keep operational sentinel arms unchanged. Verify no transaction check sees an incidental slot, and no new world slot, value fallback or execution change follows. No change to shared lowering or runtime. Rerun §2 including the clean record and scalar transaction variants, requiring no data-only track even for x, and exact original valid routes and verdicts.
4. Check Reference's compiled ordered arms, producer slots, tags and complete track set against Guards. Ensure all consumers, producers and destinations are in range and representable, including handlers, retries and transaction entries. Preserve `Limit("steps",65536,65535)` and the block counterpart. Exercise the last valid index 65534, first excessive count and invalid synthetic condition index 65536. Never reach the [slot-zero fallback](../../crates/faro_engine/src/check/e3/explore/eval_pred.rs#L271-L299). Structural mismatch blocks publication. No operational sentinel may reach Reference evaluation.
5. For **all staged editions** reject genuine tracked transaction producers with `Unsupported("transaction_outcome_history")`, cross-checking enclosing metadata and compiled indices. This includes clean-only producers. Keep unrelated transactions admitted. [Rollback](../../crates/faro_engine/src/check/e3/explore/actor_tx.rs#L398-L407) discards staged state without clearing prior observations. [Commit fault assignment](../../crates/faro_engine/src/check/e3/explore/actor_tx.rs#L823-L841) and [operational edge bindings](../../crates/faro_engine/src/check/e3/explore/feasibility.rs#L186-L204) may both attach a block fault to the exiting tail. Require exclusion before either writer, including every selected peer and incremental compilation. Preserve immediate errors, block tags and channel routing. No general rollback repair.
6. For Reference only, traverse the compiled graph iteratively from fresh step 0 with an ordered visited set. Overapproximate every arm and else, fallthrough, step and enclosing handlers, commit errors and restarts to transaction entry. Step retry stays at its PC. Terminal and crash stop. Check fresh actor initialization on dispatch. Fail closed on any unaccounted PC change. A stale p requires both a reachable edge i ≥ p → j < p and a reachable skip k < p → l > p. Reject overlap at any tracked p with `Unsupported("ambiguous_outcome_history")`. Use checked interval counts for (j,i] and (k,l) and one ordinal scan. Visit reachable sources only. Require graph controls below. No dominance test.

| Graph control | Required history decision |
|---|---|
| p=2, 0→2 or 3→2, no other crossing | Admit. Landing on p is neither a bypass nor a backward crossing below p. |
| p=2, 2→0 plus 0→3 | Refuse if 2 reachable, including departure from p itself. Admit with the back edge unreachable, as in H_bypass. |
| 4→3 and 0→3, p=2 | Admit. Crossed intervals are disjoint. |
| p=2, 0→1 or 2, 1→3, 2→0 with mutually exclusive path predicates | Refuse despite possible incompatibility. This is a conservative limit. |
| Retry 4→1 plus 0→5 over synthetic outside producer 2 | Refuse for crossed intervals in the graph helper. Actual contiguous transactions cannot straddle an outside producer. Check legal retries adjacent to outside p remain admitted and inside p is rejected earlier by transaction ownership. |

### 4. Recover the missing transaction edge

Use an opt-in test-only scoped recorder in E/explore/audit.rs for one explicit checked, one-actor, source-free Reference assessment at a time. Reset on unwind. Bound to 256 edges, 8 steps, 2 machines, 1 instance each, 1 transaction and 8 tracked slots, rejecting overflow or truncation as incomplete evidence. Leave unrelated searches untouched. In search.rs capture before moving edge.state, alongside source_edges. Store source node, actor, provenance, action, edge.tx_error, source and destination actor states including PC, attempts, obligations, tracked slots and active_tx (transaction and datastore IDs, staged_states), committed machines, canonical lookup before discovery, returned destination ID and merge bit. Use actual discovery output. Compare original projections with observation off and on. Never alter keys, schedule, parents, deduplication, hit collection, budgets or public output.

From Open require writer p success → tail PC with globally Open and the exact transaction delta staging Done for Status instance 0. Match that destination to the pre-tail source. Require removal of active_tx on clean commit (Done), inner Abort (Open in T1) and both post-tail Busy boundaries (Done applied, Open rolled back in T2). Require `edge.tx_error = Some("'Busy'")` only for commit faults in T2, absent on immediate p Busy and clean success. Verify writer 0, exiting read 1 and declared channels independently. If rollback merges into immediate Busy require its own incoming tail edge to **that exact canonical b ID**. Follow the visited continuation b → leak → open-O exit from each error destination. Require separately recorded paths even with a common shortest hit. Delete only the staged delta, only the tag, or only the incoming rollback edge in separate copies. Each comparison must fail.

### 5. Executable correction controls

Under `candidate::evidence::input::history::tests::` use the following six exact suffixes with the example command, listing and executing each once in both [pinned environments](m10f-prior-outcome-validator.plan.md#1-authenticate-and-reproduce-red). Keep requested 100000 states, trace 64, exhaustive reachability, 4096 post-violation states, vacuity and binding validation off. Record actual effective options, claims, triggers, peers, admissions, audits and traces. Require unfiltered controls with no unintended gap, omitted required peer, cap, early stop or clipping. Join each retained witness to the hit, actor, operation, trigger and O.

- **operational_data** runs §2 first, then §3 postchecks. For ordinary Checked inputs use candidate::analyze, then `Analysis::assess_for(&Scope::Full, &ClaimRequest::All, options, cap)` for each of Capability::Operational, Actors and Effects. Confirm matching report.directions.edition. Recheck with Claims([Probe::new("A","f")]). Require the actual entry, guard and family. Any unexpected assertion or missing observation is a stop.
- **mixed_data** runs the plain M pair and record data variants with ordinary analysis, direct compile_entry and evidence::assess with NullSolver. For plain M require d=4, arm 0, no history producer, exact guard occurrence and unsupported_step_guard before lowering. Include an independent leaking flow to require its violation still visible. Check cold, refreshed, warm and selected access.
- **guard_binding** covers masks, shifted ordinals, lexical order, limits, labels, tags, both channels and structural compiler helpers on explicit operands. For p calling tick, b testing p.outcome, then later `let p` in compensation, require the earlier p read. Move the bind before b or onto b using a record with field outcome and require data, with compensation physically first and last. Repeat with a back edge landing on b. Never fabricate a checked model.
- **history_limits** checks §3 intervals, transaction ownership and fresh dispatch, plus Reference's [actual retry sequence](../../crates/faro_engine/src/candidate/evidence.rs#L234-L265). Add `[check:always] invariant safe {true}` and `[enforces:[safe]]` to M's flow. For full assessment require attempts [safe], [], [safe], actual d refusal in all three, no explored root or traces, Undetermined Safety and invariant UNKNOWN with the exact gap. Require the singleton M without invariant to produce two empty attempts on refusal.
- **edition_families** exercises the directed tests below, separately from any ordinary guarded assertion.
- **forced_routes** uses T1_reach, T2_reach and H_repeat with b's entire transfer replaced by return ok(). Require actual clean and error boundaries per §4. In H require first Skip closed and a success → p success → a Skip → b with O open and a real leak. These unguarded controls must remain admitted.

**Directed tests.** For private operational assertions only, reuse C/m10c_tests.rs lexical_analyze on the T1_abort and T2_commit sources and on T1 with an infallible tail and no Abort catch. No Reference assessment or validator credit on these models. Retain the single-actor self controls. For the directed variants give f and g separate entry ports on c and symmetric conflicts, max_actors 2, identical no-crash relaxation, no requires. Put the disputed guarded transaction in f and a single unconditional tick in g. Enforce safe as above on both. Add independent single-actor flow h with a distinct entry, tick and safe, also no-crash. Swap f/g bodies in a separate input. Use each actual capability with All and with individual Claims requests for each entry. Invoke only lexical_analyze for these private outcome fixtures, never on a failed ordinary request. Also call `evidence::controlled` with `Inputs { edition, reverse_entries: true, ..Default::default() }` and explicit focus sets of Safety only, then Safety plus that entry's invariant. Compare forward and reverse order for identical focus.

For f disputed, [Families::next_plan](../../crates/faro_engine/src/candidate/operational/admission.rs#L85-L159) must reject (f,f), (f,g), (g,f) during the empty active set with transaction_outcome_history on f, including when f is the peer. Assert no incremental attempt after this rejection, no Impossible or budget classification, no planned family, root, run, hit or edge for those pairs, and the actual family omissions and affected UNKNOWN. (g,g) and (h,h) must plan and visit roots, with [] then [safe] when selected and [] alone for Safety-only. Require h's Safety PROVED. Preserve g's peer limitation despite admitted self. For single-entry focus require only the selected entry's directions. Mirror expectations after swapping. Separately use the tick-only pair with the peer entry requiring false. Require Impossible and an empty root vector for the unreachable peer. Confirm each active-set attempt against the recorder and independently call compile_family with [] and [safe] for the disputed family to exercise both rejection inputs. Do not invent an incremental retry after failed empty admission.

**Durability and deferred comparisons.** External baseline logs alone retain the old positive-guard Static rejections. Never add permanent assertions requiring those rejections. Preserve genuine ordinary forward and current negatives, wrong producer and bad-domain controls, K_duplicate, and both existing m10c path_regressions negatives. A later approved validator rerun must check T2_bad_tag with its intended Static code. No durable new assertion depends on future acceptance of a presently invalid guard. Reconcile any later migration separately, keeping all baseline evidence.

Only after independent correction clearance, separate validator amendment and rerun authority require the exact original ordinary guarded inputs on the same corrected compiler as the forced controls. Require accepted k=1 reading p=0 before guarded M refuses d=4, H_repeat b=2 reading p=1 at bypass rejection, T1_abort b=2 reading p=0 and T2_commit b=2 reading tail=1 at transaction rejection. Each requires actual branch 0, exact expression, flow, stage and reason on every attempt. Verify affected UNKNOWN without execution of the refused model and all independent outcomes. Keep H_bypass, H_direct, all six K controls and both invalid cases unchanged. Missing authority or a masked discriminator holds the stop.

## Must-fail matrix

| Fault | Blocking observation, including the later authorized rerun where required |
|---|---|
| M aliases x or filters a mixed list | Both plain controls refuse precisely. Later all six M variants refuse at d. No slot 3 read or tracking. Supported standalone p guards still track the correct ordinal. |
| Binding or representation drift | Catch input, local, linked, alias, sibling, current, forward and oversized operands. Check shifted indices, reordered sections, repeated tags, generated signatures and exact targets. |
| H stale success or blanket cycle veto | Exact H_repeat limitation plus two forced prefixes. H_bypass must still leak via else. H_direct must discharge via clear_it and prove safety. |
| T1 retains rollback success | Exact guarded limitation plus forced clean and Abort observations. No definite skipped replacement. |
| T2 misattributes Busy or loses rollback | Exact guarded limitation, both writer exclusions, four forced boundaries and explicit merge evidence. T2_bad_tag remains Static E_UNKNOWN_OUTCOME_TAG at b without assessment in the later trial. |
| K conflates string and channel | Both logic and environment versions of both, normal-only and error-only reach the named paths and each retains a leak. K_duplicate stays Destination E_DUPLICATE_OUTCOME_TAG without assessment. |
| Masked refusal or operational ambiguity | Wrong operation, fallback from absent data to history, lost data route, contaminated peer, lost independent violation, missing edge or clipped audit blocks progression. |
| Evidence drift | Unreviewed file, wrong mode, substituted source, stale current pair, changed historical bytes, prior due frame or registry fails authentication. |

Nonblocking follow-ups include longer tag lists, more namespace permutations and wider safe transaction subsets under a later plan.

## Edge cases and soundness risks

| Risk | Required check |
|---|---|
| Determinism and cost | Use BTreeMap/BTreeSet, ordinal vectors and checked arithmetic. Index once, then linear graph and interval work apart from ordered lookups. No new search states or time-based verdicts. Measure allocation, work and warm latency on existing controls. |
| UNKNOWN obscures evidence | Assert exact affected gap and independent claim outcomes. Stop on newly refused required proof, unrelated gap, decreased existing coverage or unexplained drift. |
| Trigger or history hidden by merge | Corrupt destination, predecessor and action independently. Require comparison failure. Preserve original parents and witness ordering. |
| Private and public semantics diverge | Test both feature builds and all pre-existing operational regression paths. No new customer opt-in or test-only proof behavior. Preserve OriginSpan, E_PATTERN_OWNED, authority and inspection redaction. |

## Contract checklist

| Slot | Status | Limit |
|---|---|---|
| Studio and ownership | Accepted | F engine only. No UI, API, workspace, access or rendering change. Preserve honest verdicts and S compatibility. |
| Grammar, AST and IR | Accepted | Same parser, formatter, ordinary validator, settled identities, kernel and shipping path. No new public Rust surface. |
| Bounds and determinism | Accepted | Existing limits and gaps, checked indices, ordered traversal, recorder caps isolated from verdicts. |
| Diagnostics and provenance | Accepted | Exact §3 reasons on affected claims. Private admission records only. Preserve invalidity, origins, visibility and E_PATTERN_OWNED. |
| CLI and MCP | Accepted | No flags, RPC schema, token budget or line/JSON changes. |
| Self-model and examples | Accepted | Read-only faro-self, ACME, IAM and webhook checks. No change to proof reuse or proposal ownership. |
| Performance | Accepted | Preserve native workload, printed limits and old state vectors below. Report warm timings and graph cost. Stop on unexplained drift. |

## Success criteria and final implementation todo

1. After approval and the §2 stop check, target the six roots, existing static, proof, inspection, refresh, m10c path, d transaction and e controls and the three integration suites in the [validator gates](m10f-prior-outcome-validator.plan.md#success-criteria-and-final-implementation-todo). Confirm the non-test feature build. Use safe dependency-free Rust, no dead-code allowance, ≤1000 non-test lines per file, `///` and fallible error docs on exposed items. No new public items.
2. Only after targeted success and reviewed delta, follow [inventory authentication](m10f-prior-outcome-validator.plan.md#5-authenticate-only-the-reviewed-delta) with correction-specific arithmetic. Allow exactly these three planning and handoff documents and the two existing validator documents. Keep 37 e additions. Add the two exact Rust paths separately. Update current halves only for input.rs and audit.rs in 49 pairs. Preserve search.rs and m10c_tests.rs as previously permitted unpaired additions. Challenge each deletion and substitution too. Require 2 × (37 + 2 + 2 + 49) = 180 distinct rejections. Review technology matches on all touched Rust paths. Independently reconstruct the normalized 803-input pin last. Verify every projection against actual paths before any authorized pin change. Preserve historical manifests and all deadlines, 1651 rows, 123 fields, registry and expectations. No new due group.
3. Apply the [full sequential gate protocol](m10f-prior-outcome-validator.plan.md#success-criteria-and-final-implementation-todo) and [M10 performance contract](m10-standard-library-migration.plan.md#performance-contract). Exact workspace listings and all tests under both census environments must show 290 default unchanged and 1565 + 6 = 1571 unified. Run F `make m9-verify` including `make verify-gates`, `make ci`, `make m9-check` and hidden solver. Require zero warnings, ≥90% shipping and staged coverage, 193 parser checks, 2251 M9 assertions and historical 22/22 vacuity across four catalogs per mode.
4. Run `make m10-check` and `python3 -B tools/ci/check_m10.py --due --without-solver`. Require 462 portable cases, five local groups, 150 snapshot and 240 paired syntax observations, original/Static/public/operational/Actors/Effects frames 5/2046/59/283/442/802, fresh joins and exact e bytes in both modes. Run the determinism script with two native and two offline Linux live repeats and unchanged 17-entry export. Run `make verify-eval`, `make docs`, `make bench`, native work with live Z3 and unified Studio per the linked commands. Verify 1500/50/300 ms, three proofs and ACME/self/IAM/webhook vectors 11795/1598/340/634. Record actual solver presence and verified absence, counts and deviations.
5. Require independent engineering `fresh-context-review` and separate specification audit on the same final fingerprint. Recheck every fix. Record unresolved risks, inventories, commands, full evidence and exact limits. Any blocker, missing gate or unverified correction holds the stop.

### Later authority

After a separately approved and independently cleared correction, reconcile all overlapping paths, counts, selectors and pins from scratch. Require explicit validator-plan disposition, independent critique and readiness, then separate rerun authority. Reauthenticate the corrected tree in a fresh disposable copy, freeze expectations before observation and repeat original red, both managed pair cases and the entire 21-case safety batch with original controls in both modes in the prescribed order. No trial promotion, copied acceptance or selective reruns. Preserve trial 02 permanently. Stop on any mismatch or inconclusive evidence. Require later authorization and review for validator integration and another explicit decision for M10f resumption. Only then repeat the M10f isolated refund pair and the e two-handler checkpoint before dependent work. Preserve all 36 f assignments, projected 497 portable cases and six local groups, generated acknowledgement zero credit and distinct bounded control. Recompute inventory and listing projections. This plan earns no f credit.

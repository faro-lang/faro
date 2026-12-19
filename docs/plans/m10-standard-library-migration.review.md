## Verdict

Sound with fixes, pending resolution of the staging, proof-evidence and migration blockers below and the three open choices.

## Findings

1. **[Major] Checked-in mirrors can become live catalogs.** D1A and the file tree (lines 41, 88–89) put real manifests under `tools/m10/inputs/`. The shipping discovery walk checks every visited directory for `faro.toml`, and neither `tools` nor `inputs` is excluded (`crates/faro_engine/src/catalog/discover_core.rs:10–21,99–107`). A workspace rooted at either checkout can discover incompatible candidates or duplicate names. Store inert source bytes with an explicit logical-path index, including renamed manifests, or choose D1B. Materialize only outside discovered roots. Compare shipping discovery, catalog selection and truncation before and after staging, including a workspace rooted above both checkouts. Do not change production discovery to accommodate the harness.

2. **[Major] The catalog migration register skips an earlier visibility blocker.** The staged resolver exposes type references except opaque `Id` operands (`candidate/references.rs:185–187`), inherits column and parameter audiences (`candidate/headers.rs:306–317`) and checks exported dependencies (`candidate/binding.rs:594–649`). ACME's public `orders.hold_id` references private `inventory_holds` through `Fk`. IAM's public `rotate_password` and `drain_notice` signatures reference private `iam_db.users.user_id`. These need explicit rejection and repair controls before the six-error ACME test or the valid IAM comparisons. Inventory all four trees for this class. Review a public value type or equivalent non-exposing signature where valid and an appropriately scoped schema or API change where required. Preserve nominal key identity, FK semantics and intended audiences. Never silently widen a private schema or loosen the resolver.

3. **[Major] The plan promises checked solver assignments without a mechanism to obtain them.** M10c requires validated typed model values, actual predecessor feasibility and realizability evidence. `check/smt_solver.rs:9–16,34–39,141–179` returns a status-only `Sat`, reads one response line and has no model or value facility. `check/e2_interval/checked.rs:314–327` currently maps satisfiability directly to a conclusion. The file tree omits the solver adapter. Choose an explicit staged evidence path. Either derive a deterministic assignment independently and validate it against the complete typed prefix, or add a framed, bounded model/value query to the existing solver and validate its response. Specify supported terms for the actual checkout prefix, including record projections, option absence, `unwrap_or`, `min`/`max`, tier predicates and guarded outcomes. Pin satisfiable-but-malformed, partial, contradictory, unavailable and restart controls. Prevent different valid solver models from changing portable witness bytes.

4. **[Major] M10c–e lack an executable admission and budget contract for the new state space.** The current compiler rejects entire entries on preflight gaps, mixed policies, guarded outcomes and retry modifiers (`candidate/evidence/input.rs`, `input/ports.rs:75–92`, `check/e3/model/checked.rs:146–180`). M10c proposes an optional context, but does not specify which omissions block construction, which remove only an edge, how omitted edges affect dependent claims, or how symbolic histories and combinations are bounded before successor allocation. A port with many independent external effects can generate exponentially many combinations before the BFS state cap helps. Lock a finite operational state representation, checked enumeration and counters, ownership of the transition context, failure classifications and per-claim propagation. Include an adversarial large-resource case, a loop revisiting an operation with different retry history and a supported failure beside an unsupported branch. Require independent failures to survive without certifying absent behavior.

5. **[Major] The mandatory ACME branch can disappear behind an earlier witness.** `check/e3/explore/invariants.rs:200–202,238–240` and `explore/mod.rs:287–322` deduplicate by invariant or obligation identity. M10f's requirement to retain simultaneous hits does not guarantee that the exact unapplied-timeout → decline path survives a different earlier hit for the same property. The same issue affects bug-specific evaluation when only the first counterexample is retained. Add an exact path replay or bounded witness-selection mechanism over the unfiltered successor relation for the **unmodified** model as well as mutants. Give the two checkout failures a shared execution identifier and verify both against that single terminal state. Seed an earlier unrelated failure and require the designated witness to remain independently retrievable. Keep the aggregate, scope and original search bounds unchanged.

6. **[Major] The lift and replay consumers do not have a specified route into the staged assessment.** The only new public method (line 147) accepts `Scope`, `ClaimRequest` and `ProofOptions`. None carries an override or a selected mutation. `CheckedModel::lift` returns `Facts`, and `with_lift` consumes a model only under `cfg(test)` (`candidate/core.rs:259–279`). The existing `Assessment` borrows its model. A scratch model local to a call cannot outlive that call. Define either an owning staged scratch handle with borrowed assessment, or private module-test execution returning scoped detached records for the driver. Specify the request and result types, authority checks, invalid-variant representation, override identity, mutation ordering and replay evidence. Exercise this real path from the evaluation runner. Keep production what-if and sensitivity integration in M11.

7. **[Major] The release commands cannot verify the promised benchmark work.** `make bench` reports the last three state counts and checks only that they are positive (`benches/latency.rs:112–116,153–161`). The release test command on line 346 runs the small detector fixture unless `M9P_RUN` is set (`src/parallel/probe.rs:401–415`). Neither command establishes three fresh proofs, 21 entry completions and the solver work on every warm request. Add a separate exact release invocation of `parallel::probe::measure` with the required `M9P_*` environment for the adopted native policy, and a comparator for the observed sample records. Require 1/1 executed, distinct primaries, expected live solver identity and queries, full state vectors and no warm baseline execution. Keep the ordinary benchmark and existing adoption decision separate. Register the new benchmark with `harness = false` as well as `required-features`.

8. **[Major] The SQL and cross-platform checks require infrastructure absent from the execution plan.** Lines 221 and 295 require actual duplicate inserts, while the DDL emitter generates PostgreSQL SQL and the gates name no isolated database runner or SQL fixtures. The existing Docker recipe (`tools/ci/verify_linux_determinism.sh:22–43`) uses a floating image and distribution Z3, copies only selected paths and lacks the specifications and sibling checkout. The baseline already documents different native and Linux solver versions. Define a disposable, pinned PostgreSQL test path with exact expected outcomes for all three reviewed uniqueness sites and control for unrelated constraints. For determinism, enumerate the portable subset, required input paths, pinned Linux and native tool identities, repeated runs and separation from local-only sibling checks. Keep actual solver identity in evidence. A substituted solver or missing registered case must fail the relevant comparison.

9. **[Major] Historical replay is specified more strictly than the command verifies.** `make verify-eval` obtains line summaries and uses a shared `/tmp/faro_v01_auth_report.json`. `tools/v01_eval/score_ab.py:187–261,412–452` accepts available run files, checks a prompt reference only when present and prints a shortened digest in line mode. The proposed staged authoring invocation does not establish exact historical per-trajectory agreement or the new prompt-construction check. Add explicit driver commands using isolated paths and full JSON for each historical cohort, pin the complete task/arm/seed/model inventory and prompt/run hashes independently, and compare all 96 outcomes and six oracles. Include missing prompt, duplicate trajectory and changed later-turn controls. Name the isolated prompt generator and its input/output contract. Preserve the historical score and human-review records.

10. **[Minor] Disclosure and slice deadlines need narrower wording.** Line 184 says hidden edits cannot affect visible flags, while 04 requires preserving the full aggregate and presence of unresolved work even when all identifying details are withheld. Limit the equality test to edits that leave authorized facts and the required safe summary unchanged. Add a genuine private failure that must change the safe summary without revealing its cause. Also distinguish the internal evidence required by c–e from f's public disclosure and replay checks, and specify how integrated tests obtain materialized fixtures under ordinary staged Cargo, coverage and hidden-solver runs before the driver executes. Record those deadlines and the §7b contract statuses in the final consistency pass.

## Missed or underexplored

- The plan correctly preserves 22 invariant identities and 30 original entry pairs. Several proposed mutants change model rules that `vacuity::generate_mutants` cannot currently express. Specify how the new mutation descriptors update both the compiled model and its operational side data. Check pre/post differences and all unchanged relationships before replay.
- Approval modeling needs a concrete guarded contract for the candidate decision. The current `verifyCasAndVerdict` signature in `examples/faro-self/.faro/faro/host.faro` has only `proposal_id` and `force`. Enumerate the modeled evidence, ownership, review, validation, verdict and explicit unknown-acceptance inputs and their allowed transitions. A collection of unconstrained error tags cannot establish refusal of a bypass.
- Preserve the exact old expanded declarations, SQL and assumption evidence required by 04's migration section at the initial baseline. Identify which observations come from existing engine APIs and which need a test-only adapter. The dynamic source inventory in M10a also needs concrete interception points and a finite definition of completeness for generated inputs.
- This read-only critique covers Faro `39f1d9d`, Studio `0e25b7c`, the planning changes and draft SHA-256 `b478ca95528feced0f38eb29ce1b0b2b7ed1bca28fd367767fbfd989401d0710`. No build, test, formatter, benchmark or release gate ran. Historical results remain historical.

## Path options

### A — Inert mirrors and explicit failure paths (recommended)

- Choose D1A with inert filenames and an indexed, hash-checked materializer. Review whole inputs and current spans directly. Pay the additional storage cost.
- Choose D2A with a separately reviewed repair and immutable failing regression. Require evidence for both applied and unapplied timeouts, including valid compensation or handoff. Preserve every remaining unknown or violation.
- Choose D3A by default for each real external operation, with explicit environmental failures and handling. This requires more model and handler changes but gives stronger fault and recovery controls.
- Add the operational admission, scratch ownership, exact witness and gate corrections above before declaring readiness.

### B — Exact patches and a failure-led example

- Choose D1B with exact base and output hashes, confined temporary roots, zero fuzz and complete post-materialization comparisons. Review smaller source diffs at the cost of more substantial materializer testing.
- Choose D2B if teaching the checkout defect is the desired default. Preserve the separately proved positive control and repair, with explicit expectations for all candidate consumers.
- Choose D3B only for individually evidenced infallible operations. Require the exact direct contract and positive premise at every selected site, plus the inactive caller's unknown. Keep ordinary modeled failure for every other operation.
- Retain the same proof, migration and gate corrections. These choices do not reduce the evidence required for M10.

## Questions for you

- For D1, do you prefer inert whole-source mirrors or exact patches?
- For D2, should the candidate checkout example lead with the reviewed repair or the demonstrated failure?
- For D3, should pager, revocation and solver recycling all model environmental errors, or does any specific operation have an independently justified infallibility contract?
- Where existing public signatures expose narrower declarations, should migration preserve the documented public API through a reviewed non-exposing value type where equivalent, or explicitly change the declaration audience? Record any unavoidable API or visibility change before accepting its fixture.

---

## Independent verification and readiness

**Verdict — not ready.** One reproducible gate mismatch remains. The four accepted decisions stand. Correct the historical digest procedure and reverify that change before recording GO.

Reviewed `docs/plans/m10-standard-library-migration.plan.md` at SHA-256 `10f7f1ba7cd78987d1b9b61ffdfce67b16783820551f9393960cbe8cdf9db791` against `docs/plans/m10-standard-library-migration.review.md` at `5cd0ba1c`, Faro `39f1d9d`, Studio `0e25b7c`, milestone `3c548c8c`, progress `ff34fb8b` and roadmap `0ee32ecb`.

| Finding | Status | Evidence |
|---|---|---|
| 1 | Resolved in design | M10a isolates indexed inert sources, verifies reconstructed bytes and compares discovery, caps and selection. |
| 2 | Resolved in design | M10b/g isolate exposure errors before argument checks. D4A tests nominal identity, recursive keys and immediate FK enforcement, with review required for unavoidable changes. |
| 3 | Resolved in design | M10c uses framed status queries, deterministic typed assignments, complete prefix evaluation, exact unsatisfiability and protocol fault controls. |
| 4 | Resolved in design | M10c–e separate construction, transition omissions and dependent claims. Checked limits precede allocation and include adversarial branching and retry history. |
| 5 | Resolved in design | M10f/g retrieve designated paths before deduplication, including both failures on one original checkout execution. D2A retains this regression alongside the canonical repair. |
| 6 | Resolved in design | M10f/h specify scratch ownership, authority, detached records, mutation ordering and the module-test driver used by evaluation. |
| 7 | Resolved in design | The release command matches `parallel/probe.rs` selectors and sample labels. `parallel/observer.rs` exposes the required slots, proof keys and solver records. The comparator covers every warm sample. |
| 8 | Resolved in design | M10b/g/i specify isolated PostgreSQL transactions, constraint-specific outcomes, platform pins, repeated portable comparisons and local-only checks. |
| 9 | **Partial, blocking** | The scorer and prompt-generator arguments exist. The frozen files contain 96 distinct trajectories and 97 turns, including 2D's second AB-05 control turn. The specified sort order disagrees with all four digest pins. |
| 10 | Resolved in design | Ordinary Cargo fixture access, c–e internal evidence, f disclosure deadlines and safe-summary changes are explicit. |

### Required correction

**[Major] Historical gate fails on unchanged inputs.** Plan line 455 sorts the complete `<sha256>  <F-relative path>` lines by UTF-8 bytes. That produces prefixes `b6409639`, `380b7171`, `5bc55b3e` and `74952a80` for 2A–2D. Sorting **paths first** reproduces all four published digests exactly. Preserve the pins. Specify sorting the 17 F-relative paths by UTF-8 bytes, then emitting the lowercase hash, two spaces, path and LF in that order, then hashing the concatenation. Include a control that rejects sorting by hash.

### Nonblocking clarifications

- **[Minor]** At line 145 use `WorkbenchPool::resolve_session_with_cwd` for omitted and ambiguous selectors and `E_DISCOVERY_INCOMPLETE`. `Catalog::resolve_within_roots` handles one explicit path. The selection branches live in `query/pool/mod.rs:444–505,622–681`.
- **[Minor]** At line 356 narrow the guard prohibition to `env_err`. Guarded logic errors remain valid under 04's outcome rules and necessary for the approval model at line 360.

The additional critique points are covered by typed mutation and side-data comparisons, guarded approval and publication predicates, the historical expansion and SQL adapter, and the finite producer census. D3A covers all three explicit failure channels and retains unresolved obligations.

The example, milestone scope, file ownership, reuse map, eight discriminators, quality gates and two fresh independent reviews are present. All eight §7b slots are Accepted or Provisional. Per-site intent remains a fixture acceptance prerequisite. No additional soundness, authority or host-boundary blocker was identified.

This was a read-only source and data review. No build, test, formatter, benchmark, database or release gate ran. Planning readiness cannot authorize implementation.

---

## Final independent readiness verification

**GO — ready to implement.** No planning blockers remain.

Verified `docs/plans/m10-standard-library-migration.plan.md` at SHA-256 `a48b15d5314007b25d37b36fbd9d719c094ca1d1a8768ee65135937f6944b8c0` against the original critique `5cd0ba1c`, milestone `44f3a8e8`, progress `ff34fb8b`, roadmap `0ee32ecb`, Faro `39f1d9d` and Studio `0e25b7c`.

- **Historical replay resolved.** Independently recomputed all four published digests from 17 files per cohort using UTF-8 path order. Hash ordering produced four distinct mismatches, confirming the negative control.
- **Selector ownership resolved.** M10a now distinguishes explicit path resolution from `WorkbenchPool::resolve_session_with_cwd` selection, ambiguity and incomplete discovery. This matches `query/pool/mod.rs:444–505,622–681`.
- **Guard rules resolved.** D3A rejects guarded `env_err` with `E_ENV_GUARD` while preserving guarded `logic_err` application decisions, consistent with 04's outcome rules.

The revised dispositions and milestone §4 capture all three corrections. The earlier verification remains applicable to unchanged areas. All ten critique findings and additional design points are resolved at planning level. All eight §7b contracts are Accepted or Provisional. Per-site owner evidence remains mandatory before accepting the corresponding fixtures.

This read-only review included source inspection and digest recomputation. No build, test, formatter, benchmark or release gate ran. Implementation requires separate authorization.

The hashes above identify the snapshots before recording the verdict. Subsequent edits append these verification records and update planning status and handoff links only. The [plan dispositions](m10-standard-library-migration.plan.md#review-dispositions-and-contract-status) track the changes separately.

## Option A independent plan review

The following report covers the [pinned Git amendment](m10-standard-library-migration.plan.md#option-a--pinned-git-inputs) at plan SHA-256 `0dd8557a2039612c1d08de97df2bd21f19dd361352a6731bcb9ea1d4dc715400` before recording status.

## Verdict

**Sound. GO for the M10a storage revision only.** Reviewed the unstaged delta to Faro `docs/plans/m10-standard-library-migration.plan.md` and `docs/roadmap/milestones/m10.md` against the staged plan, `docs/plans/m10-standard-library-migration.review.md`, `docs/plans/m10a-implementation.review.md`, 04 §migration and the staged harness. No blocking design gaps. M10a exit still requires new gate evidence and independent review of the final code.

## Findings

1. **[Minor] Preserve the worker selection explicitly.** `portable.py:89–95` clears the environment and `execute.py:296` drops all `M10_*` values. Pass the validated export path explicitly across both boundaries and only to designated worker children. Exercise wrong, absent and corrupt exports while valid working sources are present.
2. **[Minor] Account for the staged Faro payloads.** `portable.py:123–129` inventories cached and untracked paths. Removing the 425 staged additions only from disk leaves missing files in that inventory. Remove just those superseded additions from the proposed changes as well, preserving both indexes and unrelated edits. Verify the resulting source inventory before repinning.
3. **[Minor] Align the handoff.** `docs/roadmap/progress.md` still directs the next session to recheck only the five corrected files, and `roadmap.md:6` says implementation pending. Include the storage delta and distinguish the previous mirror evidence from final exit.

## Missed or underexplored

- Apply the same read-only Git restrictions to the existing ancestry, discovery and census Git calls. In particular `baseline.py` uses `git archive` four times. Replacement refs must not alter independent evidence.
- `cases.py:142–151` and `inventory.py:205–225` read numbered plan lines. The current amendment preserves them. Append further review notes without shifting the registered lines.
- Independently compared every raw blob in both pinned commits with the current copies and reviewed length and SHA-256. All **425 Faro files in 15 cases and 24 Studio files in 6 cases matched**, all mode `100644`. Both index digests match. No build, test, formatter or Git mutation ran.

## Path options

### A — Verified host export and local Git reconstruction (recommended)

Keep the accepted design. Explicitly propagate the export to the isolated workers, preserve strict source checks, and retain the independent Git and export controls under `fault.1`.

### B — Reconstruct inside each worker

Requires Git objects and Git tooling inside isolated workers, conflicting with the approved offline contract. Reject.

## Questions for you

None. All eight applicable contract slots remain Accepted or Provisional. No changes to language semantics, proof outcomes or Studio ownership are required.

### Coordinator dispositions

1. The host supplies a separate verified export to both workers. The isolated environment and Cargo invocation explicitly pass the worker path. Ordinary checkouts reject it. See [materialization](../../tools/ci/m10/materialize.py) and [worker checks](../../tools/ci/m10/portable.py).
2. Compared both indexes with the pinned blobs and removed only the 425 Faro and 24 Studio payloads. The portable inventory now covers 658 files. The semantic schedule is unchanged.
3. [Progress](../roadmap/progress.md) and the [implementation report](m10a-implementation.review.md) distinguish the original mirror attempt from the Git revision. The amendment changes storage only. M10b remains outside scope.

## M10b.1 independent plan critique

Draft SHA-256 `aafd4d4be053b5f21afaba30cd3abac054eeb5a468fdbfca8c03d1c1d165b599`. The independent critic's report follows verbatim.

## Verdict

Sound with fixes. The private renderer preserves the ADR 003–005 boundary and keeps M10c separate, but the acceptance criteria need two corrections before GO.

## Findings

1. **[Major] The final gate requires incompatible fingerprints.** Lines 633, 657 and 701–702 require all M10b counts and digests while adding seven paths covered by `portable.py::source_list`, updating `SOURCE_PIN`, changing `candidate/calls.rs` in the 89-path inventory and adding tests. Freeze 685 inputs, the old source pin, working digest and test totals as **before** evidence. Expect 692 inputs with this file tree. Record the reviewed new source pin, working digest and test listings. Require all previous tests or mapped equivalents, preserved scheduled counts, historical pins, manifest and both semantic portable digests. The parent gate at line 423 already permits reviewed additions.
2. **[Major] Staged parity is underspecified at the shared renderer’s most consequential branch.** Lines 640, 649 and 700 require preservation of restricted projections. Shipping `ddl.rs` adds a comment and caveat for an out-of-scope column FK. Staged `operational/projections.rs::sql` emits the bare column and sets `restricted`. `m10_tests/projections.rs::postgres` tests a hidden **table** FK only. `contrasts.rs::schema` checks identity and a deferred column FK by substring. The new integration suite cannot call the `#[cfg(test)]` private adapter. Specify that the staged adapter omits the hidden reference entirely, sets the flag, and supplies no opaque label. Add exact Full/Public/Local block and flag assertions, including a hidden column FK and identity, inside the existing staged adapter’s own test module. Keep these separate from `static_audit.py`’s exact `candidate::m10_tests::` listing.
3. **[Minor] Characterization needs a reproducible capture route.** Lines 635 and 700 require pre/post CLI, MCP, diagnostic and proof captures across builds and solver modes. `faro_cli/src/lib.rs::cli_and_mcp_packet_work_package_and_ddl_parity` trims endings and compares current outputs. `m10/execute.py` runs historical catalog evidence with `m9-stage`. Specify external binary invocations, feature selection, isolated roots, capture locations and comparison of raw bytes within each transport. Capture the cleared b evidence before adding the suite so the old source pin still authenticates it.
4. **[Minor] T4 needs a direct renderer fixture.** `faro_syntax/src/syntax/lexer.rs::scan_ident_or_kw` accepts ASCII identifiers. Test UTF-8 truncation and embedded identifier quotes directly alongside `make_fk_constraint_name`. Use real catalogs for legal collisions and order controls.

## Missed or underexplored

- Require a duplicate-FQN characterization through the public helper or synthetic facts. The allocator claims names before map replacement. A single per-name count cannot by itself reproduce every consumed suffix.
- Check `RenderedTables` for unexpected caveats, deferred tail and unknowns before concatenating staged blocks. Otherwise a shared renderer regression could silently discard evidence.

## Path options

### A — Shared facts and renderer (recommended)

Keep the proposed split. Close the evidence gaps above and retain the conservative source guard. This delivers one SQL implementation with explicit audience handling.

### B — Separate internal rendering entry points

Share naming, types and statement assembly but make staged block-only restrictions explicit in a narrow wrapper. This reduces caller mistakes at the cost of another internal interface.

## Questions for you

None. These corrections preserve the accepted scope. M10g key-owner decisions remain deferred. This was a read-only review of `aafd4d4b` against the cleared b tree. No gates were run.

### M10b.1 dispositions

The coordinator chose path A. One shared renderer keeps the SQL rules together. Each caller retains authority over visibility and the staged adapter checks every result component. Path B would add an entry point solely for the test adapter. This choice leaves the approved M10a Option A for historical inputs unchanged.

1. Separate before and after inventories. Require reviewed source changes and unchanged historical and semantic evidence.
2. Assert exact staged blocks and flags across scopes. Distinguish binding rejection of a private column target, defensive adapter behavior and the reachable hidden table case. Correct the 04 field audit link.
3. Specify clean builds, disposable copies, raw transport captures and framed evidence before and after the change.
4. Exercise UTF-8 boundaries and identifier escaping directly in renderer tests.

Both additional concerns have checks. Preserve names consumed before duplicate map replacement and reject unexpected caveats, deferred output or unknowns in staged results.

### M10b.1 readiness verification

The following independent report covers the revision before the planning status and signoff link were updated. The coordinator checked the eight contract areas against the scope and exit criteria. The technical plan is unchanged since review.

**GO for M10b.1 planning readiness.** Reviewed Faro `docs/plans/m10-standard-library-migration.plan.md` at SHA-256 `50e5b5d57917c4037fbb888a19e31f56b578489e33fd6127aeeae6af57677f59` against `docs/plans/m10-standard-library-migration.review.md`. All four findings and both additional concerns are resolved. No blockers or unresolved user choices.

- Independently reproduced the 50-file `c9bc8f2a` fingerprint, 685-input `37440202` normalized pin, original and working 89-path digests, and both owner index hashes and counts. The proposed delta gives 692 inputs, nine modified source inputs and 20 historical/current pairs. Only `candidate/calls.rs` changes within the 89 paths. The original 569 plan lines remain intact.
- The revised staged tests correctly separate binding rejection for private column FK targets from direct defensive adapter coverage. They also cover missing side data checks, identity, deferral, scopes, duplicate naming claims and UTF-8 truncation without altering registered test listings.
- Checked the capture commands, CLI/MCP behavior, framed evidence paths, performance invocation and gate requirements against current source. All eight §7b slots are Accepted or Provisional. No new verdict authority, profile activation or host dependency.

Read-only assessment. No builds, tests or gates ran. Implementation and M10c each require separate authorization.

## M10b.2 independent plan critique

Draft SHA-256 `2e5a474b0d5a5d8d6ef8e7ece614e162355052dda4953f54c22d761278b63d97`. The independent critic's report follows verbatim.

## Verdict

Sound with fixes, provided the plan closes the observable compatibility choices and strengthens the collision, visibility and packet evidence before implementation.

## Findings

1. **[Major] The hidden-name test can pass with the defect present** — Lines 809, 837 and 848 add a private schema with a shared prefix. N1 hashes the entire spelling, so the public result ordinarily stays unchanged even if the private spelling participates in allocation. The shipping allocator also counts identical schema names before namespace qualification (`crates/faro_engine/src/profiles/postgres/ddl/mod.rs`, `allocate`). Add a filtered shipping case where an excluded namespace contains the **same** long schema name as the visible one. Prove that including both changes the logical spelling and physical result, then verify that filtering restores the original block and side data. For staging use a private same-name schema in a different datastore with `Scope::Public` only, or inspect the authorized candidate list directly. `candidate/operational/projections.rs` asserts globally unique visible schema names, so keep the all-scope staged fixture distinct. Demonstrate rejection when hidden names participate only in claiming and never appear as emitted tables.

2. **[Major] The proposed collision control does not exercise two competing generated names** — Lines 802 and 834 reserve synthetic short spellings and exercise one overlength candidate. This catches failure to reserve short names and re-fit suffixes. It cannot establish sorted ownership between two distinct long inputs with an equal generated candidate, correct reuse of the proposed retry cursor, or the behavior when previously different prefixes converge after re-fitting. Add a private test of the actual claim loop with supplied equal digest fragments and distinct raw strings, preserving the production SHA computation separately. Reverse input order, repeat an original spelling, and make two groups converge on a bumped candidate. Assert exact winners, suffixes, uniqueness and the probe bound. Keep genuine independent hash examples for the production entry point. This requires neither a new dependency nor a public hash override.

3. **[Major] The compatibility exception needs an explicit shipping decision** — The parent plan excludes default behavior changes at line 50 and preserves shipping inputs at line 161. Lines 733, 761, 793 and 811 intentionally change the ordinary 0.2 packet and public helper for a lone overlength name and for **every** `Literal::Str`, including non-text storage. For example, a string initializer on a JSONB-backed aggregate previously supplied JSON string delimiters to PostgreSQL. Removing them can change the stored JSON kind or cause CREATE to fail. The draft recognizes downstream input conversion but gives no concrete compatibility control for it. Lock the narrow exception to the parent rule explicitly, record whether uniform lexical decoding is intended for all storage classes, and add exact SQL examples for at least one non-text initializer and one previously unique long name. Document the changed bootstrap behavior and unchanged semantic digest in the handoff. Do not promise arbitrary typed defaults will execute or broaden this slice into a type checker.

4. **[Minor] Specify asymmetric local and remote key fixtures** — Lines 807, 824 and 836 require detection of using a local map on a remote field. With equal original column names and no competing claims the two maps normally return identical strings. Use different long names on the referencing and referenced sides, with the remote names absent from the local map. Order a composite key differently from declaration order and exercise both an inline reference and the ALTER tail. State that the self-reference must be nullable or deferrable and that a cycle must have a deferred or optional edge to pass the shipping immediate-cycle check (`check/e1_graph.rs`). Assert the intended successful packet and absence of unrelated static violations before testing the database.

5. **[Minor] Separate full U1 reasons from the displayed summary** — Lines 797 and 833 can be read as requiring a full rendered U1 reason at a generous packet budget. `query/packet/render.rs` applies `truncate_to_tokens(u, 16)` to every reason before applying the 100/200 artifact caps. Even the shortest proposed U1 sentence exceeds the first limit. Assert the exact full reason in `BuiltDdl.extra_unknowns`, SQL and the structured `PacketResult.unknown_reason` when it ranks first. Assert exact truncated text, completeness and dropped-reason counts separately in CLI/MCP. Include a second visible unknown and a higher-ranked violation control to distinguish SQL lexical sorting from packet ranking.

6. **[Minor] The supplemental runner needs a status-aware capture path** — Lines 791 and 819–823 require exact expected nonzero statuses, stderr and server notices. `tools/ci/m10/compare.py::command`, used by `postgres.py`, demands zero and returns stdout only. The existing runner's success path cannot supply that evidence unchanged. Specify a small local capture helper for expected CLI 1, MCP 0 and the uncorrected psql errors, preserving executable authentication and storing both streams before assertions. Keep unexpected statuses fatal. Verify the actual `standard_conforming_strings` setting inside each rollback transaction, alongside the server identity. Maintain the existing staged runner and registrations unchanged.

## Missed or underexplored

- The temporal baseline is real. I independently reproduced the full plan SHA-256 `2e5a474b0d5a5d8d6ef8e7ece614e162355052dda4953f54c22d761278b63d97`, preserved 729-line prefix `0da3dd9189c03bf75c330d70c584a57f78315e58ab1d6979f69d76e86e1c0048`, 16-path implementation digest `0ece2c0060e48ad2170048d7b63e0b7151f67a4e905dd260265c3ebb4be65184` and normalized 692-input pin `cbcf9af2585aa989bb155417eb48d42cb7227bf4de4fe268feadc7e7d1164145` over `bc8ae7b`, including staged files. The planned nine changed and two added portable files reconcile with the proposed inventory. Both halves of the `ddl_types.rs` pair match the stated prefixes. Preserve these independently of the final delta.
- The example suffixes `2e41c418`, `d296f001` and `2e5152e6` match independent calculation. The scanner preserves raw token text and `unescape_str_lit` already implements the ordinary and triple-quoted cases. A decoded zero byte and the authored pair `\0` are distinct. U1 fits the current sorted export limitations, artifact writes and CLI/MCP status behavior.
- The original allocation loop increments a numeric bump and rescans from one for repeated identities. The new N1 bound applies to the second allocation only. State that scope explicitly or preserve legacy outputs while making its probe count explicit. Avoid claiming that the new cursor bounds the entire legacy path.
- M10's milestone table reports b.1 complete while its §2 checkbox is open. Synchronize those entries when updating the handoff and insert b.2 ahead of c without assigning any scheduled credit.
- Read-only review only. No builds, tests, database executions, solver checks, historical reconstruction or workspace mutations were performed. Prior gate evidence comes from `docs/plans/m10b.1-implementation.review.md`.

## Path options

### A — U1 and N1 with explicit compatibility and discriminating controls (recommended)

- Keep decoded values in authorized engine facts, PostgreSQL quoting and bounded names in the private renderer, and the existing incomplete-artifact contract for NUL. Uniform shortening avoids reliance on silent server clipping and isolates ordinary authored names from generated spellings.
- Accept changed bootstrap names even for a single long identifier. Scope the shipping exception explicitly. Add the controls above within B2.1–B2.8 and the current file inventory. Preserve the checker, fixed source pins, immutable historical records and separate phase 6 runner.

### B — U1 and N2 with compatibility-first naming

- Retain the former server-clipped spelling where unique, reserving short authored names first and defining a deterministic collision winner. This reduces immediate changes for previously working long names.
- Adding another schema or column can then change an existing physical name. Implicit object conflicts and the choice of which name keeps the prefix require a separate policy and stronger database controls. Update the example, exact scripts and compatibility claims before choosing this path. U2 would independently require a wider helper and packet error contract.

## Questions for you

- Approve U1's incomplete artifact and explicit export unknown when a decoded string contains U+0000?
- Approve N1's generated spelling for every final name over 63 bytes, including names PostgreSQL previously clipped without a collision?
- Confirm that the 0.2 shipping exception applies to lexical decoding of every string initializer, including non-text storage with PostgreSQL-dependent input conversion?

### M10b.2 decisions and dispositions

The user selected **N1, U1 and S1** for the [M10b.2 plan](m10-standard-library-migration.plan.md#m10b2--postgresql-defaults-and-long-identifiers). These choices authorize planning a narrow change to 0.2 SQL output. A formerly unique clipped name will change. A NUL-bearing string loses only its DEFAULT and the export reports UNKNOWN. Every string is decoded once, including non-text inputs for which PostgreSQL conversion can change or fail. No live migration or implementation is authorized.

| Finding | Resolution in the revised appendix |
|---|---|
| 1 · Hidden claims | Phase 4 uses an identical excluded schema name and a naming-only fault, with a separate Public-only staged control. |
| 2 · Competing generated names | Phase 3 tests two groups converging after a prefix cut. Five claims take seven actual probes. Separate tests reserve the first ten candidates. The bound applies only to N1. |
| 3 · Shipping exception | The decision table and phase 1 pin the before/after singleton and JSONB examples and unchanged input digest. |
| 4 · FK fixtures | Phase 6 uses disjoint field names, reversed composite order, a nullable self-reference and a deferred forward edge. |
| 5 · Packet display | Phase 2 separates full reasons from the 16-token display limit, total budget, drop counts and violation ranking. |
| 6 · Capture | Phase 6 records both streams and exact expected statuses, verifies the active string setting and leaves the staged runner intact. |

### M10b.2 readiness verification

**GO for planning.** A separate independent High reviewer verified lines 730–891 at SHA-256 `32cf8d60ddaadddc32521b8e9bc3759833fa8135ff54782e5b52429f3e6840f2` before the final status link was added. All six findings were resolved. All eight contract areas are Accepted or Provisional. No open decision or blocker remains.

- Reproduced the 729-line prefix, the 16-path M10b.1 fingerprint with staged files, 692-input normalized pin, 89-path working digest and five identifier hash examples.
- Checked the collision bound, visibility controls, asymmetric foreign keys, cycle admission and JSONB conversion. The three U1 JSON summaries cost 149, 168 and 185 tokens at the default request. At 160 only the first ranked reason fits. Line summaries cost 68 or 66 tokens.
- Verified that the eight blocking controls, 694 planned inputs, 323 Rust sources, separate pinned runner, quality gates and future independent reviews fit the existing boundaries.

This was a read-only assessment. No builds, tests, solver runs or database executions were part of planning. Implementation and M10c each need separate authorization.

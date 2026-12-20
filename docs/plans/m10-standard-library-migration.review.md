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

## M10c independent plan critique

Reviewed draft SHA-256 `10f007112c10d07fed6f4560e64abeffa2b885dc056a365b737b9017c3c28363` against Faro `b57746a`. Verbatim report follows.

## Verdict

Sound with fixes. The private capability and shared kernel fit M10c, but the appendix leaves several ways to lose a reachable failure or accept incomplete evidence.

## Findings

1. **[Major] Give every operational subcheck a verdict owner.** Appendix lines 969 and 981 retain the M9 inventory while checking more than it represents. `candidate/claims.rs:71–80,117–133` and `check/e2_interval/checked.rs:66–72` create return claims only for numerically bounded or unresolved results, call claims only for selected constraints and realizability claims only for ports with `ensures`. A `Bool` port can legally produce `true` under `ensures: result == true` while its flow returns `false`. Its standalone realizability succeeds and there is no `Return` claim. Specify how each additional violation, omission and trigger contributes to a requested owner such as `Safety(entry)`, including focused requests. Add this Boolean case, an error return violating its entry channel guard and an unbounded result with an unresolved postcondition. Require the exact aggregate and exclusions without changing M9 identities.

2. **[Major] Preserve actor identity through canonicalization.** `check/e3/explore/mod.rs:962–974` sorts actors when locks and transactions are absent. Pairing that canonical state with a separate vector of typed values in original actor order can merge different futures. Two instances of the same flow can reach opposite PCs with the same ordered pair of inputs, leaving different values at the next constrained call. For c, retain actor order in the operational key or apply one proven permutation to every actor-associated fact, residual formula and trace mapping. Add a crossed-PC test in which only one pairing fails, plus a genuinely equal-state control. Keep the shipping key unchanged.

3. **[Major] Make admission lazy and request-aware before constructing plans.** The proposed `lower(&CheckedModel, &DeclId) -> Vec<OperationalPlan>` at line 971 receives neither selected observers nor the shared budget. `check/e3/model/checked.rs:279–291` currently consumes explicit enforced identities and `candidate/evidence/input/scope.rs:112–139` uses them to determine layout. `explore/mod.rs:851–934` materializes all roots. An eager per-family model vector can exceed the requested work before search, import an excluded predicate or duplicate the self root for each peer. Pass the selected requirements and entry ledger into a lazy family cursor, charge before construction, and define one stable root identity across compatible layouts. Pin a focused proof with an unrelated over-limit observer and two competing seed families at `max_states = 1`, including the exact omitted suffix.

4. **[Major] Repair table admission before extending `Bindings::test`.** `candidate/properties.rs:488–501` stores both machine and counter identities in `Table.columns`. `candidate/evidence/input/machines.rs:94–121` inserts those raw identities into the machine set, then calls `members` on each. A counter is not a machine or a generated lifecycle and can fail `candidate/evidence/input.rs:424–437` before predicate lowering. In the operational path normalize counter columns to their parent machines for layout, retain the original counter identities and written order for evaluation, and include the named escalation obligation explicitly. Test a counter-only table on a machine referenced solely by the property, and a table with state and counter columns on different machines. Preserve the reference gap.

5. **[Major] Separate standalone realizability from reachable state-dependent checks.** Lines 979–984 quantify data values but leave the state domain of `requires` and channel guards unspecified. Retained 03 §3.6 permits machine predicates, and `candidate/calls/static_checks.rs:480–536` permits them in those positions. A port whose success is enabled only in `Open` can appear contradictory by freely choosing an unreachable `Done` state. Conversely, testing only the initial state can hide a later failure. Define which state premises are independently established for a standalone query, retain an explicit gap where unavailable, and evaluate runtime permissions on the actual prefix. Test unreachable versus reached `Done` and an enabled error alternative. Keep contract realizability distinct from the existing non-environment write-totality check in `check/e3/explore/actor_outcomes.rs:298–319`.

6. **[Major] Make framed solver finalization enforceable by the caller.** Line 983 returns a plain `SmtResult` while making every dependent result provisional through clean EOF. A query can prune a branch, select an input or support a proof before a later trailer invalidates the process. The existing `check/smt_solver.rs:108–145` has an unframed version read and best-effort drop, neither providing that commit point. Specify an explicit `finish` result and session-scoped dependency tracking or buffer the entire dependent assessment until finalization. Include unique start and end markers so a stale status between queries cannot satisfy a missing response. Test a valid first result followed by a corrupt second frame or final trailer, including an earlier UNSAT-pruned branch, an independent exact witness and a new process with changed identity. Require bounded cleanup without a timing-based verdict.

7. **[Minor] Specify the protocol double’s observable model-order contrast.** The status-only path cannot see two different solver models. Lines 982–984 and 1009 should require two independently enumerated satisfying assignments in opposite preference order behind a status-only double, log the distinct internal choices and compare the emitted feasibility scripts, selected least assignment and independent evaluation. A pair of identical scripted `sat` responses would exercise no model-order difference.

8. **[Minor] Close the checkout source inventory.** Line 986 names five sources, while both `commerce/checkout.faro` and `commerce/pricing.faro` import `App::Security::Authentication`. The public `UserId`, `AccessToken`, `CustomerTier`, `VerifiedActor`, relaxation and service routes pass through `security/authentication/mod.faro`. Include that authenticated facade in the source map or explicitly record each intentional route substitution. The distinct private keys remain a path-fixture decision only. Preserve the checkout `order_id` binding as a chosen value since `reserveStock` has no corresponding `ensures`.

## Missed or underexplored

- Define a distinct representation for a skipped step outcome, a missing success binding and an unresolved guard. `check/e3/explore/eval_pred.rs:253–270` falls through on a missing tracked outcome, while a missing value cannot justify a Boolean branch. Exercise a loop whose earlier attempt populated the binding.
- Build balanced or iterative table predicates. `eval_pred_inst` and `candidate/evidence/runtime.rs` recursively traverse Boolean trees. A node count alone does not bound stack depth for a long left-associated expression.
- The frozen schedule reconciles to 28 c operation rows and one mutation row, with 12 b operation rows retained. `tools/ci/m10/portable.py:218–235` currently repeats live mode only. State explicitly whether the hidden comparison remains local or add a separately identified absent worker run if both modes are promised on both platforms.
- Reviewed the stated F and S revisions and confirmed the appendix digest. This was a read-only plan review. No builds, tests or gates ran.

## Path options

### A — Preserve M9 identities and attach operational evidence to explicit existing owners (recommended)

- Keep the private capability, one BFS, actor order and lazy request-scoped admission. Define ownership, trigger and completion rules for every additional subcheck and finalize solver-dependent evidence before aggregation.
- This limits public and historical impact. It requires precise per-occurrence records and a focused-request comparison for each attachment rule.

### B — Introduce a private operational claim inventory

- Derive a separate internal identity for each call constraint, guarded exit and postcondition, then provide an explicit mapping back to the existing requested scope.
- This makes omissions and focused checks easier to audit. It adds identity and projection work in c and requires revising the unchanged-inventory decision, the file tree and reviewed pins. Keep public assessment and independent designated-path replay outside c.

## Questions for you

- No new user choice is required for option A. Keep D1A–D4A, Option A storage and the separate implementation authorization intact. If the team wants standalone state-dependent contradictions established over arbitrary declared states, settle that semantic question against the locked specification before relying on such witnesses.

### M10c decisions and dispositions

The revision keeps existing M9 claims (critique path A). The parent requires continuity of requested identities. A second inventory would require additional mapping and risk changing focused scopes. No new public contract or user decision is proposed. This choice is independent of historical input storage.

| Finding | Revised plan and required comparison |
|---|---|
| 1 | Phase 2 assigns owners before focus. Compare Boolean success, guarded error and unresolved returns under full and focused requests. |
| 2 | Phase 4 retains operational actor order. Cross program counters and require the one failing pairing to survive. |
| 3 | Phase 3 selects observers before lazy construction. Compare the omitted peer at one state and an excluded observer. |
| 4 | Phase 6 resolves counter owners for layout and preserves ordered columns. Include separate machines and named obligations. |
| 5 | Phase 5 requires a checked invocation state. Contrast unreachable and reached Done, an enabled error and absent evidence. |
| 6 | Phase 5 commits dependent results only after validated completion. Test corrupt trailers and retain independent evidence. |
| 7 | Opposite internal model preferences must yield the same least assignment and scripts. |
| 8 | Include the authentication facade and label chosen order equality as a fixture input. |

Additional controls cover stale loop bindings and stack depth. Portable workers repeat live checks. Hidden-solver comparisons run locally. Implementation remains unauthorized.

## M10c independent delta verification

**Verdict — One blocking correction remains.** The revised ownership rules address the original issue, but one required focus test contradicts the existing resolver.

Verified plan SHA-256 `32082855511bc1fc74df49e7ead36e8233daf5412cf3bae07fd391529706ffaa` and review SHA-256 `79ec216a98adacab48c9e3de1658fb5f8776ee56e5342ab120a8c4bdce14b259` against the stated F and S revisions. F has only the two appended documents changed. No builds, tests or edits were performed.

1. **[Major] Partially resolved — ownership and focus.** Lines 970–984 give Boolean returns, guarded error exits, implicit exits and other subchecks explicit verdict owners. However, the proposed constrained-call test under step focus cannot run through `assess_for` with the existing request contract. `candidate/inspection/access.rs:66–83` resolves probes through `Table::probe`, and `candidate/routes.rs:332–359,651–680` explicitly rejects `Kind::Step`. Keep `flow.step` probes rejected with `E_UNRESOLVED_SYMBOL` before proof work. Test the dedicated `Call(step)` under All, its exclusion under flow focus and its isolated execution through the private evidence subset using an inventoried identity on a trusted full-scope model, following `candidate/proof_evidence/corrections.rs:441–448`. Do not widen lookup or public authority.
2. **Resolved — actor identity.** Line 998 bypasses the actor sort in `explore/mod.rs:962–974`, preserves typed state and trace alignment and requires crossed-PC and identical-state controls.
3. **Resolved — admission and budgets.** Lines 988–996 supply selected observers, lazy family and root cursors, a shared ledger, family-qualified evidence and specific one-state, duplicate-root and disconnected-observer controls.
4. **Resolved — table admission.** Lines 1023–1025 correct counter-parent layout and escalation dependencies before predicate lowering. Counter-only and cross-machine controls exercise the failure in `input/machines.rs:94–121`.
5. **Resolved — state-dependent realizability.** Lines 1006–1007 require independently established invocation contexts and completeness for a standalone proof. Reached and unreachable `Done`, legal errors, failed preconditions and write totality are distinguished.
6. **Resolved — solver finalization.** Lines 1009–1013 specify tentative batches, consuming finalization, framed identity and query boundaries, clean process exit, discarded dependent conclusions, charged work and harness-only supervision.
7. **Resolved — model order.** Line 1015 makes opposite internal choices observable while comparing scripts, least assignments and independent evaluations.
8. **Resolved — checkout source inventory.** Lines 1019–1021 include all six authenticated sources, require actual facade routes and identify order equality as a chosen assignment.

**Additional observations resolved.** Lines 998, 1025 and 1031 distinguish skipped, unavailable and unresolved values, require balanced or iterative processing, and limit cross-platform repeats to live mode. Independent path enumeration confirms 29 modified engine paths, 26 new indexed pairs and 27 unique portable additions, consistent with the projected 46 pairs and 721 inputs. The frozen schedule still assigns 28 portable cases and one local mutation group to c.

No further blocker or user decision identified. Implementation remains subject to separate authorization.

### M10c first readiness assessment

## Verdict — not ready

One blocking inconsistency remains in the M10c appendix of `F/docs/plans/m10-standard-library-migration.plan.md` (SHA-256 `32082855…6ffaa`) and its paired `m10-standard-library-migration.review.md` (`79ec216a…4b259`), reviewed against Faro `b57746a` and Studio `0e25b7c`.

**Major — The required step focus cannot resolve.** Plan lines 982–984 require a focused request selecting `Call(step)` under the existing algorithm. `candidate/inspection/access.rs:70–77` uses `Table::probe`, and `candidate/routes.rs:349–359,651–680` explicitly rejects `Kind::Step` members. Selecting the containing flow also excludes `Call(step)` because `Claim::entry()` returns `None` for calls and the operation is the step (`candidate/claims.rs:34–49`, `candidate/inspection.rs:152–168`). The mandatory comparison would fail before verification.

Preserve public resolution. Require `E_UNRESOLVED_SYMBOL` for a direct step probe, verify the dedicated call owner under `All`, and verify exclusion plus private prerequisite evidence under flow focus. If a positive call-only comparison is required, specify a test-only selection of the exact inventoried `Claim::Call` after authorized resolution of its containing flow under `Scope::Full`.

The other critique dispositions, checked solver commit, actor ordering, lazy admission, property layout, eight blocking groups and final gates are consistent with the reviewed scope. The 1,651-row schedule contains 28 c operation cases and one c mutation, with 12 existing b operation cases retained. No edits, builds, tests or gates ran during this read-only assessment.

## M10c final delta verification

**Verdict — Ready for implementation after separate authorization.** All eight findings are resolved at plan level. No remaining blocker or user decision identified.

Verified plan SHA-256 `abe1f41c0f158425808da42ccf9b9e4715ad4f245cc70f8a2bfcfb641f949529` and review SHA-256 `02529ba64dd58337802a202aa102f11a8b5fbb6495526ff54a49f7123ad431f3` against Faro `b57746a` and Studio `0e25b7c`.

**Finding 1 resolved.** Lines 970–990 preserve `Kind::Step` filtering and the existing focus algorithm. Both direct `f.s` probe forms must fail before proof work. All requests the call owner. Flow focus excludes it while retaining private prerequisites. The isolated positive control uses an authorized full-scope model and a uniquely matched inventoried identity, consistent with `candidate/proof_evidence/corrections.rs:441–448`. The blocking `boundary` comparison at line 1047 requires all four contrasts in both solver modes. No resolver or authority change is needed.

Findings 2–8 and the additional observations remain resolved. This read-only verification covered the plan and source contracts. No edits, builds, tests or gates ran.

### M10c readiness verification

## Verdict — GO for M10c planning

Verified `F/docs/plans/m10-standard-library-migration.plan.md` (`abe1f41c…49529`) and its paired review (`02529ba6…431f3`) against Faro `b57746a` and Studio `0e25b7c`.

The prior blocker is resolved. Lines 982–990 and 1047 preserve rejection of `f.s` before proof, require `Call(step)` under `All`, and keep it excluded under flow focus. The positive singleton comparison uses the existing private evidence pattern after full-authority flow resolution. This matches `candidate/routes.rs:349–359`, `inspection.rs:132–178`, `claims.rs:34–50` and `proof_evidence/corrections.rs:441–447`.

No unresolved critique, scope, determinism or soundness blockers remain. The eight blocking groups cover the 28 scheduled operation cases and one mutation. Implementation requires separate authorization. No edits, builds, tests or gates ran during this read-only review.

**Coordinator sign-off · 2026-12-19.** GO for the [M10c appendix](m10-standard-library-migration.plan.md#m10c-implementation-appendix--operational-evidence-contracts-and-reachable-paths). Only the draft status sentence changed in the plan after final review. The M9 ownership and access rules remain binding. M10c implementation and M10d remain outside this authorization.

## M10d independent plan critique

Draft SHA-256 `88af7964ba421784d6aae7143a909285b0e0c9ecc972e9a5610b68c4e6ef93f9` on Faro `85ccffc6cbf040ccabbf7555e6b58274250a8b60`. Independent read-only report follows.

## Verdict
Sound with fixes. Preserve the private kernel and watchdog gate, but resolve the transaction, wait, source and replay contracts before implementation.

## Findings
1. **[Major] Commit failures lack a path-specific origin** — Phase 4 (1187) requires a writing port’s tag even when another step exits the block. `check/e3/model/flows.rs::finalize_tx_blocks` unions tags across *all* lexical writers. `explore/actor_tx.rs::emit_single_tx_err_branch` falls back to the exiting step’s handler and applies that port’s modifiers. `candidate/core/flows.rs::Routing::route` removes locally caught tags before validating the outer catch. A skipped writer, locally handled error or shared tag can therefore supply an unjustified commit witness or route. Define the permitted origins and handler for each branch, retain the executed writer and site through merges, test a bypassed writer and two writers sharing a tag, and block ambiguous modifiers. Establish a statically valid distinct-handler fixture first. Follow the parent’s validator-review rule if that fails.
2. **[Major] Transaction entry relative to a wait is ambiguous** — Phases 4–5 (1184, 1192) require snapshot preservation and lexical locks, but `explore/feasibility.rs::prepare` and `explore/actor.rs::step_actor` currently enter the transaction after *all* acquisitions. An outer lock waiting before a transaction and an inner lock waiting inside it imply different snapshots. Specify one ordered entry sequence including transaction boundaries, persist its cursor and snapshot in the waiting successor, and test a peer commit during each wait. If a nesting is unsupported, require its scoped omission.
3. **[Major] The dispatched lift control is missing** — Phase 7 (1206–1209) covers B without a source and mentions reference dispatch separately. Locked 04, “Lifting an assumption” and “A dispatched message”, explicitly requires that lifting `broker_durable` in the dispatched variant preserve the independent quiescent `NoSilentDrop` failure and automatic leak, alongside unknown Delivery and FIFO. Require paired baseline/lifted reference executions with the ready seed, actual dispatch, successful return, actor ledger and both witnesses. Distinguish d’s source omission and e’s eventual operational obligation. A no-caller lift alone cannot demonstrate the actor lost consent.
4. **[Major] The dead-letter control has no specified reachable setup** — Phase 7 (1210) requires a conditional discharge while d omits sources. `expand/macros_bus.rs` starts Idle, enables `dead_letter()` only in Delivering or DeadLettered and creates Pending on `consume()` success. `consume()` returns the nominal payload, whereas `dead_letter()` takes zero arguments. Pin an authored `publish(msg)` → `consume()` → `dead_letter()` success prefix with legal error routing and actual Pending before and after the call, plus the inactive-Pending contrast. Include the generated payload *result* and lifecycle transitions in the admitted interface set. A state-only Delivering seed will not demonstrate discharge.
5. **[Major] Timer gaps can erase supported siblings or permit a false proof** — Phase 6 (1198–1202) needs an explicit change to both admission and dependency analysis. `candidate/evidence/input/machines.rs::member_gaps` currently records timer effects in the preflight set, `input.rs::compile_family` rejects any such set, and `machines.rs::transition` rejects them again. If the unsupported timer is simply removed, `operational/dependencies.rs::independent` sees only compiled transitions and can classify the affected machine as immutable. Retain the blocked member’s possible writes and reachable effects in independence checks. Require one machine with a supported expiry plus a guarded or updating sibling, a dependent unknown, an independent exact witness and a truly immutable control.
6. **[Major] Validation can repeat the same policy error** — Phase 6 (1200) says to recheck unfiltered transitions, but `explore/feasibility.rs::validate` invokes the same closure twice. `validate_event` assumes an active actor and a matching step. A timer after actor zero exits, or a mutual wait with no issued call, violates those assumptions. Specify event-specific predecessor checks using original occurrence, participants, locks and enabled alternatives independently of the emitted decision. Include an intentionally wrong participant, stale wait owner and fabricated commit origin that fail validation before projection. Phase 8’s post-hoc record corruptions test the comparator only.
7. **[Major] Scratch revalidation can change the validation mode** — Phase 7 (1209) relies on `CheckedModel::with_lift`, which calls `core.rs::lift` with `operational = false`. M10c’s `m10c_tests.rs::lexical_analyze` uses `complete_for(..., true)` for private lexical operands, including prior outcomes. An unrelated lift can reject an otherwise valid operational control. Require identical baseline and lifted validation modes, with an empty-lift identity control and a genuine handler invalidation. Either constrain lifted fixtures to the shared validator and state that limitation, or review the required private change to the currently read-only `core.rs`.
8. **[Minor] The proposed c test change is understated** — The tree at 1149 permits only frame-writer exposure. `candidate/m10c_tests/records.rs:219` exhaustively matches both existing capabilities. Adding `Actors` requires an explicit unavailable-in-c arm or equivalent separation. Record that adjustment and require unchanged c listing, frames and projection.

## Missed or underexplored
- A blocked first acquisition needs a retained state even when the only new fact is transaction entry. Reprobing an unchanged wait must not create progress or consume another retry.
- The watchdog prerequisite correctly precedes any non-test exposure. Preserve the distinction between an ordinary solver protocol failure in a completed assessment and a worker failure that invalidates the entire request.
- The 44 d deadlines match the frozen schedule. Cross-slice controls need explicit attribution of which execution supplies each assertion.

## Path options
### A — Integrated narrow cases (recommended)
- Keep the single private traversal and exact d deadlines. Add the discriminators above and name the reference-only source controls. This avoids a separate handoff while requiring a precise admission boundary and larger review.
### B — Separately reviewed prerequisite
- Isolate generated interfaces, retry application and any required validator changes before d. This narrows each review while adding an authorization boundary and blocking d until the prerequisite passes. Preserve all d deadlines and e/f obligations.

## Questions for you
- Do you accept path A with reference-only dispatched baseline/lift evidence and explicit d source omissions, or prefer a separately authorized prerequisite?
- If the checked validator cannot express separate inner and commit handlers for the same tag, should d stop for a validator scope decision under the parent plan’s existing rule?

### M10d user decisions

The user chose A, including reference-only dispatched lift evidence, explicit staged source omissions and unchanged e/f obligations. Preserve the validator stop rule. Demonstrate a valid distinct-handler example first. If that fails, stop for a separate validator decision before changing scope.

## M10d independent delta verification

## Delta verdict

**GO for the M10d plan.** All eight findings are resolved in draft SHA-256 `64f8b367e66e0b0bdb976a6f0eeec49c2467e59b240f0954904ac32088f9d72d` against Faro `85ccffc6cbf040ccabbf7555e6b58274250a8b60`. No remaining planning blocker.

## Findings verified

1. **Closed — Commit origins** (1171–1186, 1196–1198, 1205–1207). The two-writer fixture leaves one matching failure for the block catch under `Routing::route`. The negative control removes it. Execution tracks staged writers, excludes bypassed origins, checks equal tags and disallows exit-step fallback. The validator stop rule is explicit.
2. **Closed — Transaction entry and waits** (1212–1216). One lexical sequence governs preparation and application. The two gate nestings distinguish no snapshot from a retained Open snapshot during the wait. An unchanged reprobe cannot create progress.
3. **Closed — Dispatched lift** (1236–1244). Reference baseline and lifted runs require both seeds, the actual successful dispatch prefix, both violations at one terminal node and both unknown guarantees, consistent with `tests/support/proof/dispatch.rs`. Actors retains the source omission.
4. **Closed — Dead-letter reachability** (1247–1266). The explicit publish, consume and two dead-letter calls match `expand/macros_bus.rs`. The path establishes Pending before discharge and checks the inactive repeat. The webhook argument, errors and void result match `expand/macros.rs`.
5. **Closed — Timer omissions** (1222–1226). Both admission points defer unsupported members individually. Conservative dependency checks retain their possible effects. The same-machine sibling and blocked-only controls distinguish unknown, violated and independent proved outcomes.
6. **Closed — Independent event validation** (1149, 1228–1230). A separate predecessor check precedes deduplication and acceptance. Three injected inconsistencies exercise rejection before publication, independently of `fault.4`.
7. **Closed — Lift validation mode** (1131, 1238–1240). Baseline and lifted fixtures share the existing `false` validation mode. Empty-lift identity and stale strict-catch rejection constrain comparisons without changing the validator.
8. **Closed — c capability isolation** (1150, 1270–1272). The explicit rejection and exhaustive match preserve c’s behavior. The added event checker is reflected in the projected 744 portable inputs.

## Remaining gates

This was a read-only planning review. Implementation requires separate authorization and must start with the unchanged-validator checkpoint. The watchdog isolation gate remains open before any non-test exposure. No builds or tests were run.

### M10d readiness verification

## Verdict — GO for M10d planning

Reviewed F `docs/plans/m10-standard-library-migration.plan.md` (`64f8b367…d72d`) and its `.review.md` (`036bc97d…9854`) against F `85ccffc6` and S `0e25b7ca`. No unresolved planning blocker or open implementation decision remains. Implementation and watchdog isolation each require separate authorization.

- All eight critique findings have concrete dispositions. `candidate/core/flows.rs::Routing::route` removes locally handled tags, so the second writer supplies the block’s `Busy` channel. The positive and negative checkpoint must run first. Failure stops work for a separate validator decision. Both validator files stay read-only.
- The Ledger example matches 04. Executed writer origins, ordered transaction and lock entry, blocked timer dependencies, independent predecessor checks and shared lift validation address the identified soundness risks. Generated calls match `expand/macros_bus.rs` and `expand/macros.rs`. Reference-only dispatch expectations agree with `tests/support/proof/dispatch.rs` and the transient redelivery code. Actors preserves explicit source omissions. M10e/f retain their obligations.
- All applicable contract slots are Accepted or Provisional. The F-only tree and reuse map, eight blocking roots, deterministic counters and replay, diagnostic provenance, unchanged public surfaces and self-model, performance checks, final gates and separate engineering and specification reviews are specified.
- Independently matched all 44 d deadlines in the 1,651-row schedule, all 69 M10c manifest entries and their digest, and the normalized 726-input source pin. The 43 portable additions and one local fault match the plan.
- The mandatory gate covers the fatal exits in `check/smt_solver/staged.rs` before any non-test exposure. M10d remains test-only. Worker failure aborts the request without publishing evidence, and elapsed time cannot determine a verdict.

Read-only assessment. No builds, tests, formatters or gates ran. The validator checkpoint, proposed execution evidence and isolation rehearsal remain unverified implementation work.

### M10d handoff

Only the two pending readiness labels changed after review. The [approved plan](m10-standard-library-migration.plan.md#m10d-implementation-appendix--actors-transactions-and-waits) hashes to `73a09ff81aca117ef8a5940ab4f3e665af02b153036ddb84bd8e22cbb6787ecd`. The [watchdog isolation prerequisite](m10-standard-library-migration.plan.md#mandatory-watchdog-isolation-before-activation) remains open before any non-test exposure. No implementation authorized.

## M10e independent plan critique

## Verdict
Sound with fixes — keep the private Effects edition and the accepted validator stop, but settle the following execution and evidence ambiguities before GO.

## Findings
1. **[Major] A transaction retry can steal an inner handler’s error** — Lines 1418–1420 say to retry before a handler without specifying which handler. Under 03 §3.7 only uncaught inner failures bubble to the block. `candidate/core/flows.rs::Routing::route` removes caught failures, yet a second writer can still make the same tag eligible for transaction retry. `explore/actor_tx.rs::handle_tx_inner_db_env_err` tests the transaction retry set before looking up the step catch. Extend the unchanged-validator two-writer fixture with a transaction retry on their shared tag. Require the locally caught immediate failure to take its own handler on attempt one, the uncaught sibling and eligible commit failures to use the block policy, and exhaustion to use the correct enclosing route. Keep rethrow and explicit abort distinct. Preserve d unchanged.
2. **[Major] Inferred transaction ownership currently implies a write even for `@tx_ro`** — Lines 1403, 1410 and 1420 require separate application axes and read-only behavior. `candidate/library.rs:353–365` adds `atomic: db_txn(db)` to both decorators. `candidate/evidence/input/ports.rs:136–149` adds that owner to `writes_datastores` and derives `has_writes` from it. `operational/admission.rs::writes` independently treats `db_txn` as a write. Reusing these facts can invent an applied Down, writer origin or non-totality violation for a reader. In Effects separate transaction target, actual writes and eligible commit origins throughout admission, execution and validation. Compare `@tx_ro` and `@tx_rw` with the same Down, guard and backing under both rollback policies, including a read-only tail after another writer. Assert the reader contributes a read and no independent write, implicit writer lock or applied-write fork.
3. **[Major] Equal successor states can misattribute terminal hits to the wrong disposition** — Lines 1415, 1443–1445 require exact pre-merge evidence. `explore/feasibility.rs::publish` selects by violation key and `operational/edges.rs::emit` removes *all* pending terminals matching `state == edge.state`. Two final timeout vectors differing only in a remote debit can have identical actor, local and obligation state. The first edge can acquire the other edge’s evidence even when both successors were validated. Bind every unfiltered trigger, hit and terminal to a stable family, predecessor, actor and paid alternative ordinal before shortest-witness selection, then join that identity to the actual edge and destination or cutoff. Test both disposition orders and corrupt only the join while preserving both states, codes and aggregate.
4. **[Major] Source failures need an actor-free validation path** — Lines 1425–1426 require a false dispatch requirement or overflow at a root with no actor. Existing `sources_redeliver.rs` uses display actor zero for source failures. `feasibility.rs::validate_event` indexes `target.nodes[&node].actors[last.actor]` before checking provenance and then requires an active step. This can panic at an empty root or attribute a failed dispatch to an unrelated or finished handler. Specify the `StepProvenance::Source` branch before any actor lookup, validating source identity, slot, ordinary or transient evaluation view, attempted delta and original predecessor separately from spawn. Exercise empty, finished and occupied actor slots with no synthetic actor, edge, consumed event or spurious quiescence. Reject a swapped source or clone snapshot before publication.
5. **[Major] Deferred replay needs an explicit rule for callee faults and mixed waves** — Lines 1427–1429 alternate between a callee environment wave and a callee-error-only state. `invariants.rs:90–108` ORs a qualifying environment exit into `last_wave_callee_env` until wave reset. `actor_outcomes_env.rs:295–299` derives qualification from enabled non-environment work or prior retry evidence. A forced environment-only rethrow need not set this flag. A successful sibling need not clear it. Pin the inherited truth table for forced versus optional environmental outcomes, previously caught faults followed by explicit environment return, retry exhaustion, mixed success/error in both completion orders and crash veto. Give a feasible closed-cycle fixture with the qualifying event and all nonadversarial escape edges enumerated. Show a no-qualifying-fault control, real quiescent escape, adversarial-only escape and cutoff. A dead end fabricated by suppressing an enabled success cannot certify the reverse check.
6. **[Major] Handler input enumeration can bypass the shared cursor or lose the delivered value** — Lines 1426 and 1446 call for `Engine::seed` at dispatch and one shared source cursor. `candidate/operational.rs::seed_inputs` currently starts a fresh `consumed = 0`, charges `seed_assignments`, uses root assignment indexing and enumerates the whole entry domain. It accepts no delivered value. Specify a shared domain and requirement evaluator with separate root and dispatch payment paths. Bind the actual supported result to a declared compatible handler input, evaluate entry requirements against the post-dispatch view, and retain an omission for unresolved correlation. Require a payload-dependent control where one value passes and another fails, a duplicate or redelivery with unsupported correlation, and a first-excess case after earlier source debits. Check the exact single charge for the first assignment and no descriptor debit at spawn.
7. **[Major] A generated broker update needs an explicit resource association** — Lines 1410 and 1435–1437 withhold ambiguous unbacked effects while requiring actual applied `BrokerUnavailable` and accepted-publication counts. `expand/macros_bus.rs:159–181` supplies an unbacked Lifecycle and an uncertain publish transition. `candidate/products.rs:389–415` identifies generated members and external labels, but membership alone does not define a separate application axis for Lifecycle. Specify the checked product, member and transition links that make the generated update the application of that broker effect. Require exactly two publish-failure alternatives from Idle and distinguish application from unchanged Queued state. Contrast a same-spelled authored unbacked machine, missing association and an unsupported mixed association. Pin ack and nack errors separately so an unmodeled response cannot silently discharge Pending or establish acceptance.
8. **[Minor] Distinguish the pending slot bit from an optional async obligation** — Lines 1427–1428 and 1435 cover terminal messages and recurring sources. `model/sources.rs::resolve_source_pending_obligation` permits no obligation, `explore/sources.rs:465–478` sets `slot_pending` even then, and `actor_tx.rs::clear_slot_pending_if_discharged` requires an actual obligation. Add a terminal or custom no-obligation dispatch control. Record both masks, active-state eligibility and replay behavior after completion and acknowledgement. Never invent an async leak or disable a permitted replay solely because no obligation exists.

## Missed or underexplored
- A dispatch omission for an uncovered generator slot must not erase the locked 04 slot-zero witness. Identify which omissions invalidate the family’s reverse inference and which affect only broader coverage. Include a closed single-slot fixture for negative reachability if the generated two-slot family remains incomplete.
- The 99 due IDs and 98 portable plus one local split agree with `tools/m10/schedule.json`. The d report records 364 portable cases, 442 joins, 764 inputs, 48 pairs, 290 default and 1,557 unified tests, both solver modes and passing benchmarks. This was a read-only review of F `7a1007f3` and draft `4400c94f…` against S `0e25b7c`. No gates, builds or tests were run.

## Path options
### A — Integrated Effects with explicit acceptance checkpoints (recommended)
- Keep the proposed edition, schedule, eight roots and single FIFO search. Freeze the routing, write eligibility, event joins and source truth tables before execution. Validate actor-free dispatch and closed-cycle controls before claiming field completion. This preserves one verification boundary and requires more up-front fixture design.
### B — Two internal implementation checkpoints within M10e
- First establish effects, transaction routing, obligation timing and edge attribution on source-free cases. Then add typed dispatch and reverse reachability against those verified primitives. This narrows each review at the cost of a second interim fingerprint. Keep one final e exit, both independent reviews and all current gates. Neither checkpoint grants partial credit or authorizes f.

## Questions for you
- Prefer the integrated route with early acceptance checks or two separately reviewed internal checkpoints? Neither changes the accepted validator stop, scope or activation boundary.

### M10e user decision

2026-12-20 · The user chose **Option A — integrated review with early acceptance checks**. Use one combined M10e implementation review and a separate specification audit on the same snapshot. Require early checks of routing, write eligibility, event attribution and source behavior within the slice. Keep the 99 obligations, the validator stop and the production watchdog prerequisite. This decision authorizes planning only.

The critique above refers to draft SHA-256 `4400c94f656f88c661c165925bf7ea4ca7811f3dacecce19ebd05dbffd352e0b` on Faro `7a1007f3`.

## M10e independent delta verdict

**Sound.** All eight findings and the uncovered-slot concern are addressed at plan level under Option A. No blocking regression found.

| Finding | Verification against the revised plan and source |
|---|---|
| 1 · Handler ownership | Lines 1427, 1433–1441 follow `core/flows.rs::Routing::route`. The shared Busy fixture differentiates the first step’s local catch, the uncaught sibling and both commit origins on restart and exhaustion. |
| 2 · Read-only target | Lines 1406–1408 separate `library.rs`’s inferred transaction target from actual writes in `input/ports.rs` and `operational/admission.rs`. The read-only tail cannot supply a writer origin. |
| 3 · Equal-state attribution | Lines 1443–1445 replace `operational/edges.rs::emit`’s state matching with checked event identities before `feasibility::publish` selects witnesses. Swapped joins, merges and denied destinations are covered. |
| 4 · Actor-free failure | Line 1461 checks source provenance before `feasibility::validate_event` indexes actors. The controls distinguish empty roots, completed handlers, occupied slots and transient evaluation snapshots. |
| 5 · Deferred replay | Lines 1453 and 1463–1506 preserve `actor_outcomes_env.rs` and `invariants.rs` qualification and wave accumulation. The successful self-loop keeps Busy optional while preventing a nonadversarial escape. Cleanup, crash, forced Busy and cutoff distinguish the reverse traversal’s outcomes. |
| 6 · Typed delivery and work | Lines 1455–1459 separate root `seed_inputs` accounting from actual delivery. The post-dispatch Bool control preserves the delivered value. Three structural plus 4,093 typed debits exhaust 4,096 units, with the next assignment denied. |
| 7 · Broker association | Lines 1420–1422 join `products.rs`’s generated identities and triggers to `macros_bus.rs`’s publish transitions. Ack and nack lack that uncertain transition and retain explicit uncertainty on failure. |
| 8 · Pending versus obligation | Lines 1451 and 1508 preserve `sources.rs`’s unconditional pending bit and `actor_tx.rs::clear_slot_pending_if_discharged`’s optional obligation check. For the upper-bound-two variant, use both `Int(0..2)` and `when attempts < 2` so ordinary redelivery is enabled after success. |
| Uncovered slots | Lines 1449, 1510 and 1514 preserve the independent 04 slot-zero violation and reserve negative reverse inference for complete families. |

The revised file tree adds 34 Rust and two tool inputs to 764, yielding 800. The 99 obligations, 462 portable cases per mode, eight test roots, validator stop, watchdog isolation and independent final reviews remain intact.

Read-only comparison on F `7a1007f3`, plan `0dee8d48…`, review `ae482ec2…`. No builds, tests or gates ran. This verification covers planning only.

### M10e readiness verification

## Verdict — GO for M10e planning

The revised M10e appendix is ready for implementation **after separate authorization**. All eight critique findings and the uncovered-slot concern have concrete acceptance checks. I found no remaining blocker, unresolved contract slot or dependency on an Open decision.

### Review basis

I reviewed `docs/plans/m10-standard-library-migration.plan.md` lines 1316–1590, SHA-256 `0dee8d481dea080ac0d026f5905504b9adde3ac898bb00209d178deba9f8ce2b`, and the critique and Option A decision in `docs/plans/m10-standard-library-migration.review.md`, SHA-256 `ae482ec2585fa21f53430fb3c55f0f978fc99773a22c825c00c31504df424cf0`. Faro was at `7a1007f3` and Studio at `0e25b7c`. I checked M10 §0, the roadmap and progress, ADRs 001–006 and 008–009, retained 03, locked 04, the parent register, M10d review and relevant implementation and test paths.

### Critique closure

- **1–2.** The routing table distinguishes a caught immediate failure, an uncaught sibling and each staged writer’s commit failure through retry and exhaustion. This addresses the discrepancy between `candidate/core/flows.rs::Routing::route` and `explore/actor_tx.rs::handle_tx_inner_db_env_err` under 03 §3.7. The paired read/write controls separate the atomic target from actual writes in `candidate/evidence/input/ports.rs` and `operational/admission.rs`, as required by 04 rows 904–908. The unchanged-validator checkpoint and stop remain mandatory.
- **3–4.** Paid event identity, independent discovery checks and swapped joins address state-equality matching in `operational/edges.rs::emit` and early witness selection in `feasibility.rs::publish`. The source branch precedes actor lookup in the planned `validate_event` change. Empty roots, occupied and finished slots, attempted overflow and the transient evaluation view all have rejection controls.
- **5, 8 and uncovered slots.** The wave table matches `actor_outcomes_env.rs` and `invariants.rs`. The one-slot fixture retains enabled success, isolates the disconnected Idle root and distinguishes ordinary escape, crash-only escape and cutoff. `sources.rs`, `sources_redeliver.rs` and `model/sources.rs` support the separate slot, inflight and optional obligation checks. The generated slot-zero witness remains independently testable without granting reverse inference over omitted behavior.
- **6–7.** The dispatch cursor binds the actual result, evaluates entry requirements after dispatch and pays from the shared counter. Three structural charges plus 4,093 additional tuples reach 4,096 exactly. Assignment 4,094 first exceeds it. The generated broker association uses `candidate/products.rs` and `expand/macros_bus.rs` to distinguish accepted publication even on Queued → Queued. Ack and nack errors confer no unsupported discharge or acceptance.

### Consistency and evidence

I independently reproduced all 81 M10d file hashes and manifest digest `e1eadd3aa73916c89e3832afe28ba8289b6d0d6153de8090a364125eff27bbf7`, and the 764-input normalized source pin `f7d6ef3ecf640f4c073efc8828ea4e9276dc06802ed85726cc3d1d5db3c8ca7b`. The 1,651-row schedule matches all 99 IDs, including 79 field operations, 98 portable cases and local `fault.5`, each in both modes. The proposed paths reconcile to 52 modified Rust files, 30 outside the historical index, 21 existing pairs and one new pair for `sources_redeliver.rs`. The 34 Rust and two tool additions imply 800 portable inputs and 49 pairs.

The example, eight blocking roots, file actions, reuse and split points agree with the accepted scope. All contract slots are Accepted or Provisional. Ordered bounded exploration, independently validated joins, explicit omissions and preserved violations satisfy the planning soundness gate. Effects stays private to staged tests. Shipping 0.2, Studio, public interfaces, grammar, self-model and activation remain unchanged.

This was a read-only assessment. No builds, tests, solver runs, formatters or gates were executed. M10d results are baseline evidence only. Option A requires early checks before field credit, final gates and benchmarks, one integrated engineering review and a separate specification audit on the same fingerprint. No implementation credit or watchdog clearance is granted.

### M10e handoff

The [approved appendix](m10-standard-library-migration.plan.md#m10e-implementation-appendix--effects-retries-sources-and-faults) has plan SHA-256 `6d7550a66565ca91330abfca21566d5e0e9fb470bc5c00821338ecc853f61d4b`. After independent verification the coordinator changed two readiness labels and made the critic’s paired counter range and guard explicit for finding 8. The original 1,315 lines are unchanged. Implementation and [watchdog isolation](m10-standard-library-migration.plan.md#mandatory-watchdog-isolation-before-activation) remain separate work.

### M10f independent plan critique

F `bfa26d6d6b443afda076493cf059825afd78790a`, S `0e25b7ca9dc123434c3a4007320d56b57352d185`. Independent read-only critique of the [draft appendix](m10-standard-library-migration.plan.md#m10f-implementation-appendix--scoped-evidence-lifts-and-replay) at plan SHA-256 `97c8da1f48aba54af0244b545eda2b7ff54c3f8e38a69be4696c0257b3faee63`.

## Verdict

Sound with fixes. Resolve the checkout validator conflict, incomplete mutation controls, replay identity and registration blockers before GO.

## Findings

1. **[Major] The designated checkout path requires an operand the selected validator rejects.** Plan lines 1644 and 1736 require `complete_for(..., false)` and unmatched refund tags. The actual branch reads `c2_refund_payment.outcome` (`examples/acme-platform/.faro/app/commerce/checkout.faro:434–437`). Only the alternate validation mode registers those operands (`candidate/core.rs:238–244,285–292`, `candidate/calls/static_checks.rs:275–279,558–580`). `candidate/m10c_tests.rs:652–666` explicitly asserts ordinary analysis fails for this operand. Add the exact skipped-refund positive case and invalid-tag contrast to the first checkpoint. Preserve the validator stop and obtain a separate decision if the valid case fails. An unconditional else transfer loses the required evidence.
2. **[Major] Generated ack lacks a demonstrably proved control.** Lines 1714 and 1722 require a completed PROVED original before kill credit. The generated source has two lifecycle slots, so `operational/drivers.rs:64` and `explore/operational/roots.rs:92–105` report uncovered slots. An enabled ack environment error also yields `broker_response` (`explore/operational.rs:614–621`). `candidate/operational/dependencies.rs:17–19,126–149` preserves these gaps for quiescent invariants. Require a concrete complete bounded control or separate the generated success-path delta and leak with zero kill credit from a separately proved single-slot obligation control. Preserve the original gaps and never filter the error branch to earn credit.
3. **[Major] The earlier static harness will select the new test.** Lines 1630–1633 and 1740–1742 omit `tools/ci/m10/static_audit.py`. Its lines 17–19 and 392–398 run the `candidate::m10_tests::` prefix with `M10_RUN` alone and require the old listing. Adding `driver::registered` breaks that listing and violates f's partial-selector rule. Add this file and restrict the static run to its original 18 exact test names. Check both isolated listings and invocations, preserving the earlier projected hashes.
4. **[Major] The compiled-only mutation has no specified route into every compilation and replay.** Lines 1712–1716 construct a `Plan`, but `check(&Analysis, &PathCase, ProofOptions)` has no explicit prepared operand or resolved proof request. `candidate/operational/admission.rs:109–116,140–147` compiles the preliminary family and each incremental invariant set with an edition only. `candidate/evidence/input.rs:64–76,154–162` has no mutation context. Add `operational/admission.rs` to the tree and carry one immutable authorized variant context through both compilation paths, parent assessment and fresh replay. Include request, resolved focus, options, lifted identities and checked mutation operand. Reject a replay silently using the original generated modifier or another focus.
5. **[Major] World intersection across a transition is underspecified.** Lines 1731–1733 require a consistent assignment despite changing locals, history and actor reuse. `operational/paths/groups.rs:37–74` groups different bindings, `explore/feasibility.rs:186–206` clears rollback data, `explore/operational/edges.rs:9–29,45–50` removes definitions and deduplicates routed worlds, and `explore/operational.rs:49–56` clears completed slots. Record the actual relation from each `Binding.source` through its validated result to the routed canonical world before deduplication. Compose those relations with explicit invocation and slot generations. Test two distinct inputs converging after rollback, a skipped result on a back edge and a new delivery reusing the completed slot. Reject a splice even when the final state and local suffix agree.
6. **[Major] The grant contract needs an executable representation.** Lines 1663–1669 and 1695 require independent current, ceiling and revision grants. The proposed driver receives one `Scope`. Existing `Access` stores only viewer and ceiling (`inspection/access.rs:16–42`), and the assessment recreates `Access` from the same scope twice (`inspection.rs:180`). Two different local scopes can have different shared audiences and file rights. Specify a trusted harness-owned grant bundle and a private intersection checked before every probe and again during projection. Include different old/current locals, revoked file rights, an invalid lifted revision and a public-to-private change. Keep grants and private source preimages outside caller-controlled probes.
7. **[Major] Omitting empty vectors introduces an uncharged payload transition.** Line 1691 preserves the old empty `Debug` layout and appends two vectors to the existing budget mechanism. `inspection.rs:398–415,434–445` prices an empty summary and charges each element separately. The first element of a previously omitted field also introduces its label, delimiters and separator. Charge the first-field overhead exactly once for each vector and reserve mandatory comparison/replay status before optional details. Assert a bound against the complete emitted representation at first-record, both-vector and decimal-width boundaries, with unchanged earlier empty results.
8. **[Minor] A moved file still changes the operational comparison record.** Lines 1705–1707 require location-independent verification identity for unchanged semantics. `operational/report.rs:67–89` strips offsets but retains the file path in `Occurrence.site` (`check/e3/model/checked.rs:20–22`). `refresh/verification.rs:179–191` compares entire actor directions. Pin a moved-file control containing an actual executed call and generated broker or timer occurrence. Normalize source coordinates separately from structural occurrence identity for f, preserving current display locations and earlier contexts.

## Missed or underexplored

- Specify an explicit `check_vacuity` off/on comparison. `evidence.rs:769–805` currently constructs an empty operational vacuity map and uses `NoMutants` for a reached constant-true advisory. Keep bounded-unreachable, tautological, requested mutation work and unavailable replay separately observable.
- Reconcile the file tree, source-match records, existing digest pairs and negative-control counts after incorporating the actual harness and compilation changes. The reviewed 87-file M10e manifest reproduced `d7474f56d27f2cecabaa4cb4a3e9b502478cc72d993f81f3d5845511ab7214c7`.
- Read-only review of the supplied F and S revisions and draft digest. No edits, builds, tests, solver runs or quality gates were performed.

## Path options

### A — Integrated review with early feasibility checks (recommended)

- Keep one combined engineering review and separate specification audit. Require the exact validator pair, control eligibility, isolated test listings, variant propagation and world-lineage checks before the full sweep.
- Preserves the accepted scope and minimizes repeated review. A failed validator checkpoint still requires a separate decision.

### B — Separate authorization and disclosure checkpoint

- Review the grant bundle, lookup precedence, paired projection, invalid paths and complete budget accounting independently before connecting replay.
- Isolates disclosure failures earlier at the cost of another review snapshot. Retain all feasibility checks and final combined reviews.

## Questions for you

- Prefer A or B for the review sequence?
- If ordinary validation rejects the required refund-outcome control, should a separate narrowly scoped validator proposal be prepared before resuming f?
- For generated ack, accept a zero-credit exact generated-path comparison alongside an independently proved bounded control, or require a demonstrably complete generated original before proceeding?

### M10f user decisions

The user accepted all three recommendations on 2026-12-20 for planning only.

- **A · Integrated review.** Require early feasibility checks, then engineering review and a separate specification audit on the same combined snapshot.
- **Preserve the validator stop.** Check the exact skipped-refund pair first. If ordinary validation cannot distinguish the intended valid and invalid cases, preserve the evidence and stop for a separate validator decision. No change to validation is authorized.
- **Generated acknowledgement.** Record the exact generated path with zero mutation-kill credit. Require an independently proved bounded control before crediting its own mutation. Retain all unresolved source and broker behavior.

Implementation requires separate authorization.

### M10f critique disposition

**Verdict — All eight planning findings resolved.** The accepted validator stop remains an execution prerequisite. No additional blocking finding from this delta review.

Verified F `bfa26d6d6b443afda076493cf059825afd78790a`, S `0e25b7ca9dc123434c3a4007320d56b57352d185`, plan SHA-256 `81b7232f5cdddb6531e1729ea535fb6a00a43ad4c749bfe31e9186d0f97bac1e` and review SHA-256 `c672a61e3201bffaa2b80f9da40ed993958384bda5f913c265c6a0cd93242e8a`. Review lines 599–607 record the three user decisions.

| ID | Disposition and evidence |
|---|---|
| 1 | **Closed by mandatory stop.** Lines 1646–1658 require the actual skipped-refund guard and one-literal negative before other f work. `calls/static_checks.rs:275–279,558–580`, `calls.rs:153–168,218–233` and `m10c_tests.rs:652–666` support expecting ordinary validation to reject the intended positive. Preserve the observed pair and stop for a separate decision if so. No validator change or substitute is authorized. |
| 2 | **Closed.** Lines 1747 and 1754–1756 separate the generated S598 diagnostic mutation with zero credit from the authored one-slot S569 derivative. The fixture definitions and `expected/operations/e.json:61689–61723` support the distinction. The latter requires its own completed proof and legal replay. |
| 3 | **Closed.** Lines 1634 and 1771–1773 explicitly replace the earlier prefix selection with the exact 18 `static_audit.py:13–19` names. Both listing and execution are isolated from the single f root and its selector contract. |
| 4 | **Closed.** Lines 1628, 1734–1740 carry the authorized immutable variant through both `operational/admission.rs:109–116,140–147` compilation sites and fresh replay. Missing-plan, restored-operand and changed-focus challenges close the silent fallback. |
| 5 | **Closed.** Lines 1628–1630 and 1760–1763 preserve the binding relation before rollback, transfer, sorting, deduplication and slot clearing. Explicit generation and predecessor checks address `paths/groups.rs:37–74`, `feasibility.rs:186–206` and `operational/edges.rs:9–50`. |
| 6 | **Closed.** Lines 1677–1685 specify trusted preimages, four grants and path-specific file rights through binding, assessment and projection. The differing-local, revoked-file and invalid-revision controls address the earlier two-scope limitation. Apply the same restrictions to revision impact sites, including the namespace-only `refresh/impact.rs:288–300` path. |
| 7 | **Closed.** Lines 1709–1719 reserve mandatory status, charge first-field overhead and require the complete emitted representation to fit. `query/mod.rs:41–60` takes the maximum of lexical and byte estimates. Use the specified whole-representation repricing or track both components for incremental charging. |
| 8 | **Closed.** Lines 1725–1730 require an executed broker control, structural occurrence identities, coordinate-free policy comparison and current display mappings while retaining prior-edition identity behavior. |

**Additional checks.** Line 1693 separates trigger advisories, requested mutation work, individual dispositions and full enumeration. It accounts for the single-step skip in `check/e3/vacuity.rs:213–261`. Lines 1662 and 1777 reconcile the checkpoint sequence and revised inventory. The four added modification paths are outside the historical owner index. The proposed counts reconcile to 824 portable inputs, 55 pairs and 230 inventory challenges.

Read-only planning verification only. No edits, builds, tests, solver runs or quality gates were performed. Independent readiness, separate implementation authorization and the mandatory first validator checkpoint remain outstanding.

### M10f readiness verification

**GO — implementation plan ready.** No outstanding planning blocker or open contract slot. Implementation requires separate authorization. The likely validator failure remains a mandatory stop at the first feasibility checkpoint.

**Reviewed snapshot.** F `bfa26d6d6b443afda076493cf059825afd78790a`, S `0e25b7ca9dc123434c3a4007320d56b57352d185`, both on main. F has only appended planning changes. S retains its local ignore file, skill and owner index. Both indexes have no staged changes.

| F document | SHA-256 before this report |
|---|---|
| `docs/plans/m10-standard-library-migration.plan.md`, M10f appendix lines 1592–1817 and governing contract lines 217–240 | `81b7232f5cdddb6531e1729ea535fb6a00a43ad4c749bfe31e9186d0f97bac1e` |
| `docs/plans/m10-standard-library-migration.review.md`, critique, user decisions and disposition lines 556–628 | `dd3ced6be24d3680ad67abf0ed566c791fc82efa72f62f68d60cc338c8a05711` |

**Consistency and critique.** The concrete gateway example, checkout-qualified file tree, reuse map, eight blocking comparisons and final gates agree with M10 §0, shipping 03, locked 04, ADRs 001–009 and the prior staged boundaries. The three decisions at review lines 599–607 are preserved. All eight critique findings have executable dispositions.

- **1–2.** The skipped-refund guard matches `checkout.faro:434–438`. Ordinary validation omits the prior outcome domain in `candidate/core.rs:238–244` and `calls/static_checks.rs:275–279,558–580`. `m10c_tests.rs:652–666` supports expecting rejection. After baseline authentication, require the intended positive and one-tag negative in both modes. On failure retain both inputs and complete diagnostics and stop for a separate validator decision. No alternate validator or substituted branch. Generated S598 keeps its omissions, violations and zero kill credit. Only the distinct one-slot S569 derivative can earn its own credit after completed proof and legal replay.
- **3–5.** The 18 static tests and single registered f root have exact, disjoint selectors. The immutable variant covers both `operational/admission.rs` compilation sites and fresh replay. Binding lineage survives grouping, rollback, routing, deduplication and slot reuse. An unfiltered parent failure, precise trigger and single execution identity are required. No filtered kill, witness splice or replay repair.
- **6–8.** Trusted grants precede lookup and constrain both revisions and reinspection. Include the namespace-based file checks at `refresh/impact.rs:54,290` when enforcing revision-relative rights. Project before ordering or charging. Reprice the complete emitted representation or account for both components of `estimate_tokens`. Moved-file tests distinguish structural verification identity from current display sites without changing prior contexts.

**Contract locks.** Accepted ownership, Studio, grammar, IR, CLI/MCP, self-model and example boundaries preserve shipping behavior and keep f in private staged engine tests. Provisional kernel, disclosure, diagnostics, determinism, bounds and performance choices specify concrete checks. Ordered records, counter limits, full reason and witness joins, independent trigger and mutation dispositions, and aggregation before projection preserve mixed VIOLATED and UNKNOWN outcomes. No activation, proof reuse, catalog migration or host integration is credited.

**Independent evidence.** Recomputed the 87-file M10e manifest `d7474f56d27f2cecabaa4cb4a3e9b502478cc72d993f81f3d5845511ab7214c7` and normalized 801-source pin `fd0ba0e35caafe8d73fc099efde0606316fed8c394ab8da2bf4f5b999d60a192`. Both owner index hashes matched. Verified all 425 + 24 regular blobs against pinned local Git trees, lengths and SHA-256. Counted 1,651 schedule rows, 123 field rows and 36 f assignments, comprising 35 portable memberships and local `fault.6`. Proposed counts reconcile to 497 portable cases and six local groups per mode, 824 inputs, 55 historical pairs and 230 inventory challenges. These remain future execution requirements.

Read-only planning assessment. No edits, builds, tests, solver runs or quality gates. Require the ordered checkpoints, final gates and benchmarks, unified Studio regression, fresh engineering review and separate specification audit on the same final snapshot. Watchdog isolation remains mandatory before any non-test exposure.

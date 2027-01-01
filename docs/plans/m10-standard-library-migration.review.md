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

## M10g · Baseline and planning scope

**Decision pending.** This is a review of a conditional implementation plan. No catalog, expectation, validator, engine, CI, activation or shipping change is part of this review. The M10f reduced controls keep their original credit. They supply no evidence of full-catalog reachability. Author responses and separate implementation authorization are outstanding.

### Baseline authentication

F main `f67e3aff3eeeb6d3b48927b37aa8a1568cb3fb1e`, parent `8eed3da9f21cb262d3143fdfa6a5469da195ab48`. S main `0e25b7ca9dc123434c3a4007320d56b57352d185`. F began clean. S retained its local instructions, ignore rules, skill and owner index. Both indexes had no staged changes. The path checks in `tools/ci/check_m10.py::baseline` passed on 974 F and 561 S inputs including untracked paths.

Read-only checks with Python 3 and bytecode disabled, from F unless noted. Recompute these before implementation on the selected pair. No test binaries or solver jobs were run for this plan.

| Check | Result |
|---|---|
| Compare the 58 SHA-256 rows in `m10f-implementation.review.md` to file bytes and the path-sorted manifest to the reviewed hash | `f3541aa98ee1ef0dfcbb8cb6c98db03064a24314af60782a55b00ea255f7546b`. The only other files in the commit were the report and three roadmap files. |
| `tools/ci/m10/portable.py::sources` with sorted JSON, then `source_pin` | 829 files. Raw `98a01974be1793249a84fc8a09c290321cbd1b9b9f56eedf25e7e0f0ce7e65a2`, normalized `c74b6b0a2497728b1e7d0d1a25431e16cde9f7409b33d90eb61b629a168f91fe`. |
| `check_m10.registry()` sorted JSON and `expected/operations/f.json` | `4d9cf2590dc224ae1c16727cad7156d2e125263990c2478ec4fbd3edfb870a7c` and `0fc0b311b025018ae474c07f5454b345ea7ccc1c2dc2f6724050bce6c7022292`. |
| `materialize.authenticated` for both owners against their own local Git objects | 425 + 24 rows, both sides of 54 staged deltas. Index pins `c9ae0781dc2d1ab8aa1ecdcc1905d70650324ea52cacecb78b638e29611643f2` and `bf9fde0b0b97c0127efe1e92983fdbb82e88bfae64aa55efe0a94c702f92acd3`. |
| M9i's 89 paths read at `39f1d9d` with `git ls-tree` and `git cat-file --batch`, then `python3 -B tools/ci/check_m9.py --print-pins` and field registry | `38799595999f7816227585dbc89b40f1e8557ba7aad8a4954cb8e31c2dde5056` and all three pins in Starting evidence matched. |
| `inventory.items`, `inventory.fields`, `check_m10.validate_schedule` and `cases.frozen` | Strict inventory reproduced 94 + 68 + 15 + 16 = 193, plus five sidecars. 123 fields. 1,651 scheduled, 637 due through f with 497 portable. All 320 g rows still pending. The 167 earlier interface records split 83/72/4/8. |
| Prior evidence | Rechecked the existing compressed archive and four inventory digests against the close-out checksums. No extraction or regeneration. |

### M10g independent engineering critique

Draft plan SHA-256 `752ae35b2acd7085fd062091455f5e42cd7f70a6545775070c1f14f655fd7b97`, lines 1818–2066. Both independent reviewers used this snapshot. Reports reproduced below.

## Verdict

Rethink a major piece — the current engine cannot meet two mandatory exit conditions, and the proposed replay and registration work omits required dependencies.

## Findings

1. **[Critical] The required checkout witness has no path through the current parent assessment.** Plan lines 1984–1988 identify a risk that can already be traced to a definite stop. `examples/acme-platform/.faro/app/commerce/checkout.faro:294–300` combines a 10,000,001-value subtotal with Text and Instant. `crates/faro_engine/src/candidate/operational.rs:287–296` selects the wide-domain path, and `candidate/operational/relational.rs:105–159` rejects those field types. Even a pinned input reaches a second obstacle at `pricing.faro:8–10` and `checkout.faro:370–378`. Producing the wide cart requires `candidate/operational/paths.rs:512–524` and `regions.rs:180–202`, where a non-integer, non-Boolean prior scalar rejects projection. This precedes reserve, timeout and the exit required by 04 lines 1506–1515 in either solver mode. Move this to a named prerequisite before freezing the complete g oracle. Require independent confirmation of the first stop and a separately authorized capability decision. Keep the parent witness mandatory.

2. **[Critical] Both generated controls conflict with mandatory eligibility.** Plan lines 1994–1996 require generated origin, reached dispatch, no omissions and a completed proof. `crates/faro_engine/src/candidate/products/contracts.rs:85–91` requires exactly two lifecycle instances. `candidate/operational/drivers.rs:58–65` therefore records one uncovered slot, and `check/e3/explore/operational/roots.rs:92–105` emits `source_uncovered_slots`. `candidate/operational/mutation.rs:820–853` requires empty omissions. For bus acknowledgment, `check/e3/explore/effects/products.rs:148–152` and `explore/operational.rs:656–664` also preserve unresolved broker errors. A smaller source event count does not remove either rule. Resolve the generated-control capability prerequisite separately before committing to 22 eligible kills. Keep f’s diagnostic acknowledgment ineligible and retain both generated identities.

3. **[Major] The proposed parent call cannot supply a framed replay as written.** Plan lines 1990 and 1998 use `assess_operational` and existing replay. `crates/faro_engine/src/candidate/inspection.rs:259–288` supplies default controls, `operational/mutation.rs:46–55` leaves the intent ID and ordered probes absent, and `operational/events.rs:602,627–630` rejects either absence during framing. `mutation.rs:276–293` also rebuilds traversal with default seeds, so a separately pinned assignment is not preserved by that replay. Specify an authorized named request with explicit ordered probes, the exact relation between the baseline and observed assessments, and root selection from the actual admitted parent. Challenge a changed or absent seed and an unnamed replay. Keep diagnostic pinned runs separate.

4. **[Major] Catalog mutation authorization is hardcoded outside the file tree.** Changing `replacement` alone at plan line 1996 cannot admit a new proposal. `crates/faro_engine/src/candidate/operational/overrides.rs:83–115,539–578,581–669` binds f’s exact namespaces, entries, rules, IDs, revisions, requests and single-file operands. `mutation.rs:643–646,760` also restricts generated application and counting to `Rule::Ack`, which is ineligible at line 526. Add the authorization and rebinding path to the proposed tree and sequence it before G2’s first named mutant. Require rejection of a crossed owner, alternate occurrence, stale revision, wrong request and extra semantic edit. Preserve f’s frozen cases.

5. **[Major] Existing replay predicates cannot describe the required resource and retry histories.** `crates/faro_engine/src/check/e3/explore/operational/replay/hits.rs:257–344` accepts only the fixture lock `gate`, row ownership by actor zero and a transaction on `db` without staged counters or obligations. `replay.rs:621–665,700–728` accepts only spawn or call, slot zero and transaction attempt one. Compare `examples/faro-self/.faro/faro/host.faro:493,742,772` and `examples/iam-showcase/.faro/app/security/iam.faro:239–249`. Separately, `replay.rs:554–573` sorts state/counter tuples without machine or slot identities, allowing a swapped state to match that predicate. Specify which paths require checked replay, which use independent observation, and which require a separate capability decision. Add resource, slot, machine and transaction-attempt substitution negatives before parent credit.

6. **[Major] The binding extraction breaks historical authentication before g can run.** `tools/m10/inputs/index.json:416–424` identifies `bindings/validate.rs` as `s0046`. It is outside the present 54 pairs. `tools/ci/m10/materialize.py:372–386,408–424` compares every other indexed file byte-for-byte, including offline workers. `tools/ci/check_m10.py:338–369` also fixes the pair and negative counts. Plan lines 1955–1968 omit `materialize.py`. Add the exact old/current pair and both half-substitution checks after independent review, retaining the original index. With this sole new indexed edit the count becomes 55 pairs and 110 half checks. Reconcile all additional paths separately.

7. **[Major] The technology and registry checks need explicit integration.** `tools/ci/m10/technology.py:50–66,471–477,550–585` checks every Rust source against exact matched-line fingerprints and permits the staged PostgreSQL import only in `operational/projections.rs`. New catalog code using even `default`, `text` or `identity` can fail before the candidate runs. `tools/ci/check_m10.py:156–159` also omits `tools/m10/catalogs/{edits,decisions}.json` from its registry, although the portable source pin covers them. Add the technology audit to the file tree, preserve the existing renderer route through its parent module, and specify independent review of changed matched lines and explicit authentication of both new decision inputs. Recheck all prior technology probes.

## Missed or underexplored

- The schedule arithmetic checks out at 319 portable rows and one local fault group for g. Current read-only inventories matched 974 Faro and 561 Studio paths. The plan’s 88 GiB peak plus 32 GiB floor fits the observed 141 GiB free at review time. The estimate lacks a measured per-run evidence size. `tools/ci/m10/execute.py:419–425`, `compare.py:288–348` and `portable.py:211–245,268–291` retain multiple copies across four repeats. Measure a representative complete frame, projection and run envelope before the full sweep. Budget failed runs and archive verification separately.
- I reviewed the specified plan fingerprint and source only. No build, test, migration, cleanup or Git mutation was performed. The capability findings are source-derived.

## Path options

### A — Resolve execution prerequisites first (recommended)

- Keep per-site author review and the 319-row schedule intact. Record the checkout and generated-source blockers now. Separate evidence-only replay and registration work from changes affecting exploration or coverage. After independent review and authorization, validate the smallest representative real cases before investing in the full oracle. Re-estimate effort and disk from those observations.

### B — Retain an integrated plan with an explicit initial stop

- Limit the first authorized stage to authenticated, non-credit reproductions of both known blockers and replay restrictions. Freeze only their expectations initially. This yields concrete stop evidence but cannot deliver g under the current no-engine-change boundary. Require a new decision before dependent work.

## Questions for you

- Should the confirmed checkout and generated-source limitations be handled as separate prerequisite plans, or should the first authorized work end with their reproduced stop evidence?
- Which owner-approved bounded environment, if any, can preserve generated origin, actual dispatch and the original pending property while providing complete coverage? Until resolved, both kills remain outstanding.
- The per-site D2A–D4A choices, approval-model API and other author decisions remain independent GO blockers. None of the engineering corrections supplies those approvals.

### M10g independent specification audit

# spec-auditor

## Verdict

gaps

## Assignment

Delta audit of F `docs/plans/m10-standard-library-migration.plan.md:1818–2066` (P), SHA-256 `752ae35b2acd7085fd062091455f5e42cd7f70a6545775070c1f14f655fd7b97`. Planning only. F `f67e3aff`, S `0e25b7ca`. Read-only, no builds or tests. Paths below are relative to F. E denotes `crates/faro_engine/src`, A denotes `examples/acme-platform/.faro/app`, 04 denotes `docs/lang/04-faro-v0.3-syntax-spec.md`.

## Met

- **Option A and coverage** — Both owner index hashes match P:552–561. Independently checked all 22 catalog files against the pinned F Git blobs, all 193 item spans, hashes, names, ordinals and starting lines against `tools/m10/items.json`, and the 198 target IDs against `tools/m10/schedule.json`. P:1841–1865 reconciles 94/68/15/16 items, four manifests and one sidecar. The 167 audience records also match.
- **Named controls** — Extracting `enforces` from pinned sources reproduced all 30 scheduled entry pairs and both 22-identity sets with no differences. P:319–346,1994–2000,2010 preserves the original control register, separate bounded credit and 319 portable plus one local case.
- **Checkout and worker** — A `commerce/pricing.faro:13–39`, `commerce/checkout.faro:137–159,169–198,339–395,417–445` permit STANDARD, no discount, total 100, successful reservation, unapplied timeout creating charge duty, then decline and stock-only release. Skipped c2 matches neither failure, leaving both exit violation and automatic leak. A `pipeline/workers.faro:191,199,205,233–239` supplies the six rejected labels at five calls. P:1924–1932,1987 separates invalid, valid original and repair, with a genuine parent feasibility stop.
- **Owner review and isolation** — P:1831–1837,1865–1872,1885–1922,1943–1949,2066 retains the seven cleanup sites, three uniqueness forks, seven recursive PKs, three exposing signatures, 13 idempotence requests, guarded approval and explicit pending owner review. No live migration or authorization was inferred.

## Gaps

### blocking — Preferred checkout handoff creates a structural violation

- **Plan** — P:1933 prefers a direct decline-to-reconciliation comparison while both duties remain active.
- **Missing** — 04:915–918,1043 and E `candidate/evidence/structural.rs:54–87` require `E_DETERMINISTIC_ESCALATION` when a logic error transfers directly to a marked compensation operation with an ok transform. `@reconcile_outbox` supplies that marker. A `commerce/checkout.faro:196,274–287,393` supplies the relevant channel and existing operation.
- **Why it blocks the goal** — The preferred route can introduce a mandatory `VIOLATED` before runtime even with a valid receipt. Pin the direct edge as a structural negative with all four related sites. Require a reviewed ordinary handling decision that preserves duties before handoff, or stop for design review. Do not remove the marker merely to evade the rule.

### blocking — Revocation history is a forward reference in the proposed audit handler

- **Plan** — P:1939–1940 asks c2 to inspect c3 before testing c1.
- **Missing** — A `security/authentication/oauth.faro:189–221` declares c2 before c3. E `candidate/calls/static_checks.rs:174–175,201–215,230–236` accepts only strictly earlier same-flow producers for these direct guards. The runtime jump from c3 back to c2 does not change the ordinals.
- **Why it blocks the goal** — The stated route cannot pass ordinary validation with original ordering. Specify a reviewed R reorder to c1, c3, c2, c4 or separate valid continuations. Preserve the forward-reference rejection, skipped c3, successful c3, failed c3 and dual-failure comparisons. Catch arms admit only terminal transfers under `docs/lang/03-faro-v0.2-syntax-spec.md:339–343`.

### blocking — Refresh replay lacks an admitted starting state in the proposed parent

- **Plan** — P:1939–1940,1988–1994 requires actual D3A paths and T controls.
- **Missing** — A `security/tokens.faro:96–110,137–144` starts at None. Replay needs Active and a prior epoch commit. Only `exchange_code_flow` creates the family, and refresh selects itself alone (`security/authentication/oauth.faro:126,145–152`). Shipping E `check/e3/model/contracts.rs:191–249` adds an alternate active root. Staged E `candidate/effective.rs:85–91`, `candidate/evidence/input.rs:312` and `candidate/inspection.rs:259–287` default to None with no additional roots.
- **Why it blocks the goal** — The proposed ordinary parent cannot establish replay or either downstream failure from None. Compare actual root inventories explicitly. Require a separate reviewed Active/0 control with one successful rotation, a replaying peer, exhausted revoke retries and downstream outcomes. Preserve absent parent reach and stop for a separate decision if mandatory parent coverage cannot be supplied. Never silently inject an Active parent seed.

### note — Distinguish the three-attempt counter from total physical dispatches

- **Plan** — P:1924–1926 requests three RawTelemetry attempts and dispatch counts per accepted publication.
- **Missing** — 04:746–750,896 and E `check/e3/explore/sources_redeliver.rs:112–151` distinguish an extra transient replay without counter growth and incomplete accepted-record correlation.
- **Why it matters** — Explicitly compare ordinary third-attempt exhaustion, transient replay and crash veto. Withhold an exact publication-to-dispatch count where identity cannot be established.

## Accepted exceptions

None. Outstanding owner decisions, independent review and separate authorization remain explicit GO blockers under `docs/roadmap/progress.md:24,106` and P:1865,2066. They are separate from the correctable planning gaps.

## Summary

The inventories and original checkout witness reconcile. Resolve the structural handoff, guard ordering and refresh starting-state gaps before readiness review.

## Engineering delta verification

Verified the revised plan SHA-256 `5100a012021c3c330a7d1a6e7fec7379ce08c2624a1ff3941abd13b392a375eb`. All seven findings and the cost note have adequate planning dispositions.

- **E1 — Closed in planning.** Q1 identifies both checkout admission failures and requires the actual unpinned witness in both modes before G0 (1961).
- **E2 — Closed in planning.** Q2 requires genuine generated origin, complete slot and failure coverage, reached quiescence and an admissible mutation. Both identities remain blocked pending evidence (1962).
- **E3 — Closed in planning.** G1a separates the ordinary comparison from a named authorized assessment, reauthorizes lineage and rejects missing or injected roots (2005–2006).
- **E4 — Closed in planning.** The tree includes `overrides.rs`, the f exhaustive matches, independent revision binding and generated application counting before G2 (1973–1980, 2003–2004).
- **E5 — Closed in planning.** Q4 and G1a specify structural resource, state, slot and transaction comparisons. They require checked replay for causal claims and separate clearance when existing paid facts cannot support it (1964, 2008–2011).
- **E6 — Closed in planning.** The `s0046` historical/current pair and offline validation are explicit. Relative to f, 21 additions and 19 modifications reconcile to 850 inputs, 55 pairs and 304 inventory negatives (1973–1986, 2044).
- **E7 — Closed in planning.** Both decision files enter the registry, the renderer route stays in the parent, and changed technology matches receive independent review and negative coverage (2045).
- **Cost note — Closed in planning.** The estimate separates prerequisite discovery from unpriced corrections. Capacity checks include measured multiplicity, retained failures, worker repeats and archive verification (2073–2077).

**Readiness:** No new engineering planning blocker found in the delta. Ready for prerequisite and author decisions only. Implementation remains **NO GO** pending Q1–Q4 evidence, rebaseline, per-site approvals, independent clearance and separate authorization. Verification was read-only.

## Delta verification

Verified F `docs/plans/m10-standard-library-migration.plan.md` SHA-256 `5100a012021c3c330a7d1a6e7fec7379ce08c2624a1ff3941abd13b392a375eb`.

- **S1 closed for planning** — Lines 1934–1937 retain direct deterministic escalation as a negative. The proposed ordinary settlement operation requires actual correlation before discharge, with durable transfer on failure. The five related marks match `crates/faro_engine/src/candidate/evidence/structural.rs:86–96`.
- **S2 closed for planning** — Lines 1943–1944 reject the forward reference, place c3 before c2 and separate the unresolved revocation continuations. The direct earlier-step comparison fits `crates/faro_engine/src/candidate/calls/static_checks.rs:201–251`. Both failed duties survive dual failure.
- **S3 closed for planning** — Lines 1963,1966,2006 preserve the ordinary None root, require comparison with historical Active and isolate the authored Active/0 bounded control. Missing mandatory parent coverage requires a separate capability decision.
- **Dispatch note closed** — Lines 1926–1928 distinguish ordinary exhaustion, transient replay, unchanged counter, crash veto and incomplete publication identity, consistent with `docs/lang/04-faro-v0.3-syntax-spec.md:746–750,896`.

No new blocking planning faults found in the reviewed delta. **Implementation remains NO GO.** Q1–Q4 clearance and rebaseline, author decisions and separate authorization remain outstanding.

## M10g disposition and handoff

**Ready for author decisions. Implementation blocked.** Both independent High reviews of this conditional plan are complete. This supersedes the pending review label on the unchanged reviewed appendix for this pass only. The specification report's initial count of four related sites omitted the arm tag site. The revised plan and verification use all five. The static source checks establish current limitations. There has been no new executable trial or migration.

The coordinator rechecked the final appendix against the original plan prefix, historical item byte hashes, source lines, ordinals, all 198 scheduled target IDs, frozen field and case inventories, source and registry pins and both owner indexes. The eight blocking comparisons, staged boundary, public contracts, diagnostics, work limits, performance criteria and sequential implementation gates remain mandatory. No change to prior milestone credit.

**Next decision.** Prefer separate prerequisite plans Q1–Q4 over a full migration attempt. A reproduction-only alternative ends at independently confirmed stop evidence. Neither route is authorized by this review. Record the exact author choices in the [M10 milestone](../roadmap/milestones/m10.md) and [plan](m10-standard-library-migration.plan.md), including the sites in the register beginning at line 1839. Use the reviewed appendix fingerprint and the case IDs to scope approvals. Preserve rejected alternatives as controls. Review the resulting delta and rerun readiness before implementation. Rebaseline on the eventual prerequisite revisions. Reuse earlier checks only for unchanged inputs. A sign-off on planning cannot substitute for measured acceptance or a separate implementation request.

## M10g–M11 clean cutover review · 2026-12-22

Two independent read-only High reviews of the joint plan beginning at line 2102 and the roadmap, milestone and progress changes. Baselines Faro @f67e3af and Studio @0e25b7c. SHA-256 of the draft plan was `e24a5fe71062686b90c166991f339ace32ba2ce0a46e8f605e66f85139990ddc`. Four-file manifest `3eac6e11c70c32226180a51ec784ea5d72a948cfe7a0b5338215bd47be420ea9` hashes the output of `shasum -a 256` in this order, relative to Faro, for `docs/plans/m10-standard-library-migration.plan.md`, `docs/roadmap/milestones/m10.md`, `docs/roadmap/progress.md` and `docs/roadmap/roadmap.md`. References in the reviews use draft line numbers.

### Independent engineering critique

## Verdict

Sound with fixes as a blocked planning direction. Retain one coordinated switch and the separate prerequisite approvals.

## Findings

1. **Major — Invalid revisions lack an authorized inspection route.** `docs/plans/m10-standard-library-migration.plan.md:2164–2176` proposes inspection only after assessment. `crates/faro_engine/src/candidate/inspection.rs:315–321` rejects invalid analysis before creating that handle. The existing grant-aware `Analysis::inspect_authorized` is test-only at 395–425, while `inspect` at 432–445 accepts only a scope. Include grant-aware inspection without proof in M11a. Test invalid headers and broken overlays with independently restricted files, changed grants and no proof launch.

2. **Major — Establish whether safe publication is available before integration.** Plan line 2178 requires protected writes but leaves the mechanism and unsupported host behavior unspecified. `crates/faro_engine/src/query/propose/decide.rs:326–355` checks once before a sequence of replacements and rollback. `docs/lang/04-faro-v0.3-syntax-spec.md:1348–1350` requires protection at each replacement, including restoration against unrelated writers. Add a pre-switch feasibility decision covering supported publication modes, refusal before writes when protection is unavailable, and competing writers during replacement and rollback. Require a real successful protected approval as well.

3. **Major — The final commands can miss whole evidence groups.** Plan lines 2154 and 2205–2207 require complete coverage. `tools/ci/check_m10.py:391–414` delegates separate gates. `tools/ci/m10/cases.py:163–184,212` assigns eight census records and 104 historical records including fresh prompts. `Makefile:55–64` runs the scorers without `tools/ci/m10/historical.py:102–150`’s independent comparisons. Specify where adapted census, frozen replay and twice-generated current prompts execute. Require a final join of every retained or replacement ID to fresh evidence on the approved pair, rejecting a missing runner.

4. **Minor — Preserve the explicit large valid-input test.** Plan lines 2106 and 2207 supersede the invocation at 410. `crates/faro_engine/src/candidate/preflight_evidence.rs:645–669` ordinarily checks 243 invalid projections. Require `M9_FULL_PORT_INPUTS=1` on the adapted exact test and verify 1/1 executed with all 243 × 4,093 inputs bound.

## Missed or underexplored

- Q1–Q4, watchdog isolation, semantic choices and capacity estimates are acknowledged blockers. No additional finding for those. Reviewed the supplied fingerprint read-only. No gates run.

## Path options

### A — Lock the missing contracts first (recommended)

- Adds early feasibility work and keeps the single runtime switch.

### B — Resolve during integration

- Starts sooner but risks discovering unsupported publication or incomplete evidence after both repositories change.

## Questions for you

- Which host publication modes must support successful approvals at release?

### Independent specification audit

# spec-auditor

## Verdict

Gaps

## Assignment

Full planning audit of F `docs/plans/m10-standard-library-migration.plan.md` (P) from line 2102, its imports and roadmap changes. Verified supplied fingerprint `3eac6e11…420ea9` against F `f67e3af` and checked S `0e25b7c`. Read-only. No gates executed.

## Met

- One 0.3 runtime, 0.2 rejection, independent oracle and authorized read-only history agree with 04 lines 1368–1421 and 1531–1541. P:2104–2123, 2176–2184.
- P:2141–2158 retains 193 items, 123 field contrasts, 22 controls, 30 parent pairs, ACME repair and permanent regressions, Trial 1 and frozen Trial 2 checks. P:2204–2208 requires reviewed gate transition.
- P:2116 and `docs/roadmap/milestones/m10.md:101` supersede D4A equivalence while retaining direct safety tests.

## Gaps

### blocking — Q2 clearance depends on itself

- **Plan** P:2129–2134 imports P:1962 and 2003–2011.
- **Missing** An executable sequence for the admissible generated mutation. P:2004 requires Q2 before the new rule qualifies. Existing `crates/faro_engine/src/candidate/operational/mutation.rs:526` always excludes `Rule::Ack`.
- **Why it blocks the goal** Q2 cannot demonstrate its required mutation using the prescribed rule until Q2 passes. Separate verified slot/failure coverage, authorized test-only mutation and replay, then independent Q2 clearance before g credit. Identify the approved trial inputs for Q1–Q4 without relying on a completed g.

### blocking — Missing M11 milestone handoff

- **Plan** `docs/roadmap/roadmap.md:13,33,142`, `docs/roadmap/milestones/README.md:3–15`, `docs/roadmap/progress.md:9,49`.
- **Missing** F `docs/roadmap/milestones/m11.md`.
- **Why it blocks the goal** M11 now has four planned slices and shared exit dependencies, but lacks the required milestone tracker. Add a short blocked tracker linking P:2160–2184, open contracts, owner responsibilities, dependencies, gates and exit checklist.

### note — Residual caller freeze

- `docs/roadmap/milestones/m10.md:84` still instructs g to preserve the caller domain. Clarify that authorized redesign is permitted subject to intended authority, non-disclosure and tested key semantics. Keep P:1894–1896 as historical alternatives.

## Accepted exceptions

None. Owner decisions, watchdog clearance, capability fixes and pin reconciliation remain explicitly open.

## Summary

Resolve the Q2 cycle and M11 tracking gap before accepting the planning handoff. Implementation remains blocked.

### Clean cutover revision and independent delta checks

Adopt engineering option A for planning. Require approval of the remaining contracts and successful feasibility checks before integration. Hold the M11 tracker within the plan while the frozen path check applies. Revised plan SHA-256 `95b52bfc48546dc836394937bacb648e5bd03595c06ac90cd69fda267653fafb`. Four-file manifest `7d644e53960f6081674428b797e8951aab973853a9e6f4c9ed11a8d017691d27` in the same order as the draft. The review file itself is outside both manifests.

#### Engineering delta

Both requested hashes match. All four engineering findings are closed at the planning level in `docs/plans/m10-standard-library-migration.plan.md`.

1. Lines 2170–2181 specify authorized inspection of invalid revisions without launching proof.
2. Lines 2183–2187 require protected publication trials, competing writers, verified recovery and a demonstrated successful mode before integration.
3. Lines 2258–2262 assign all eight census and 104 historical cases, current prompt generation and a final evidence join with missing-receipt tests.
4. Line 2259 restores the full valid-input test and both expansion boundaries.

No new planning blockers identified in the delta. Implementation remains blocked by the open decisions and prerequisite exits at lines 2288–2299, including publication feasibility. Read-only verification only. No tests run.

#### Specification delta

**Delta verified. No remaining specification planning blockers.** Both requested hashes matched.

- **Q2 cycle closed.** F `docs/plans/m10-standard-library-migration.plan.md:2129–2135` separates approved trial inputs, slot coverage, Q4 replay checks, generated mutation trials and later g credit. `Rule::Ack` remains ineligible.
- **M11 handoff closed with a temporary location exception.** Plan lines 2195–2234 contain the complete tracker. `tools/ci/check_m10.py:183–196,303` rejects a new tracker path. Plan lines 2207 and 2243 require relocation after reviewed path and pin updates, before implementation. `docs/roadmap/progress.md:9,25,49` and `docs/roadmap/roadmap.md:33,142` agree.
- **Caller freeze removed.** `docs/roadmap/milestones/m10.md:84` permits reviewed redesign while preserving key semantics, authority and non-disclosure.

No new blockers found in the revised scope. Implementation remains blocked by the documented prerequisites and approval requirements. Read-only review, no tests run.

### Clean cutover disposition and §7b

**Reviewed planning direction. NO GO for implementation.** One paired review and one focused verification by the same two independent reviewers closed three major and one minor engineering findings, both blocking specification gaps and the caller note. The revised [joint plan](m10-standard-library-migration.plan.md) at line 2102 replaces pending delivery instructions. The prior 2,100 lines, except the entry notice, and the 803 earlier review lines retain their pre-cutover contents.

Ownership is accepted. Determinism, diagnostics and performance are provisional. Grammar and lowering, CLI and MCP, Studio, examples and the self-model remain open. Obtain the [site decisions](../roadmap/milestones/m10.md), lock contracts and supported publication modes, plan Q1–Q4 and watchdog isolation and review the gate changes. Verify resulting decisions against 04 and review the delta before requesting any implementation. No activation, new milestone credit, product gates or release action in this review.

## M10g author decisions and Q1 planning review · 2026-12-22

Two independent read-only High reviews of the plan at lines 2301–2474, the entry notice, M10 and progress. Faro @f67e3af and Studio @0e25b7c. Original plan SHA-256 `750e348ec245df95b0a66ab0dcd1e90a5a79a886ba1970459d0ab8c7e874b082`. Manifest `4143e634c8662e7af3e9cbab36cdc0334aac11e37ec0a8ff831058cd0870a208` hashes the output of `shasum -a 256` for `docs/plans/m10-standard-library-migration.plan.md`, `docs/roadmap/milestones/m10.md` and `docs/roadmap/progress.md` in that order relative to Faro. The review file itself is excluded. Draft line numbers follow.

### Independent engineering critique

## Verdict
Sound with fixes as a blocked planning draft. The recommended concrete search needs a feasibility decision before implementation.

## Findings
1. **Major — The retained checkout rows alone can exceed the cap.** Lines 2428–2435 split subtotal and total at 1, 50, 100 and 10,000,000, yielding seven positive cells each and 28 feasible cell pairs. Even one comparable literal (`checkout.faro:442`) gives five equality patterns for two Text keys. Two tiers and absent/present perks give 560 successful pricing rows. Six inputs alone plus three actor fields already cost 5,040 slots. `operational/paths/groups.rs:80–90` groups by reads, retry key and normal status, then drops the overflowing group. Pricing has no retry key. Require a preflight lower bound, a reviewed way to factor or split groups with complete paid lineage, or symbolic Q1d. Never assume lazy generation solves retained width.
2. **Major — Peer identity needs a concrete rule.** Lines 2428–2433 mention aliases and correlations. `explore/operational/roots.rs:205–257` seeds actors independently, `partition.rs:355–375` sees only one world, and `Key.bindings` holds separate spaces. Define how the joint relation constrains `per: input.order_id`, same versus different retry keys, machine and lock instances and actor permutations. Check impossible crossed pairs and stale relationships after one actor exits. Stop for a kernel decision if the required partition semantics are missing.
3. **Major — Q1 exit can depend on Q2/Q3 despite the stated separation.** Lines 2385 and 2445 require real mixed crossings. `dispatch_inputs.rs:91–95` rejects `processFrame(msg, now_ms)`, and `tokens.faro:96–106` requires Active for successful verification. Define each required crossing’s minimum evidence and owner. Distinguish checked invocation/result tests from actual parent reach. Sequence dependent checks after their prerequisites or mark Q1 partially blocked.
4. **Major — Webhook duplicate history is underspecified.** Lines 2332/2349 retain one claim per order. After D1 settles O and D2 with matching amount is acknowledged for O, reusing D2 for another order can evade a lookup if only D1 was stored. Specify whether D2 is rejected or durably bound before ack. Test that sequence and concurrent variants, including release and reacquisition.
5. **Minor — File map misses integration points.** Explicitly address `operational/relational.rs:578,798` for realizability and guard dispatch, and `operational/dispatch_inputs.rs` for payload cursor ownership. Identify any unchanged paths intentionally bypassed.

## Missed or underexplored
- A discovery-only reproduction needs a minimal revision list separate from the four-purpose capability suite at 2386.

## Path options
### A — Reproduce first (recommended)
- Lowest commitment. Freeze the original and independent probes, then review retained-width and peer feasibility before authorizing integration.

### B — Conditional combined authorization
- Saves a handoff but requires the above decisions and independent intermediate stops.

## Questions for you
- Resolve Q1a–d after these clarifications. Keep visibility and recovery mechanisms separately gated. No execution or clearance claimed.

### Independent specification audit

# spec-auditor

## Verdict

gaps

## Assignment

Full planning audit of Faro `docs/plans/m10-standard-library-migration.plan.md` (P) lines 3 and 2301–2474, M10 and progress. Both requested fingerprints matched. Read-only, with no build or test execution.

## Met

- All 26 user choices are identifiable at P2309–2334. P2336 keeps current visibility rejection pending explicit amendment. P2338–2361 distinguishes delegated example design and reserves capability changes for review.
- P2363–2386 keeps Q1a–d open, distinguishes reproduction from capability work and requires separate specification and modeling decisions. M10 §3 and progress lines 24, 106 and 135 preserve that status.
- P2441–2445 follows 04 lines 1467 and 1505–1515 for invalid input, the uninterrupted checkout witness, both simultaneous failures, and correlated repair. P2379 and 2442 preserve Q2–Q4 ownership.

## Gaps

### blocking — Reconcile the cache invariant with the new verification key

- **Plan** P2328 and 2355 adopt I10. P2147 imports P338’s `single_cache_commit_per_digest` control. 04 lines 1492–1497 require retaining that identity.
- **Missing** An explicit disposition for the invariant’s changed counting scope. `examples/faro-self/.faro/faro/host.faro` lines 30, 47, 53–60 and 78–83 count writes per catalog digest. I10 permits different verification configurations to commit for that same digest. P2359 retains the original request vector alone.
- **Why it blocks the goal** Two legitimate stores could satisfy the new per-verification property while violating the original per-digest property. Counting the revised result as the original proof would obscure a changed guarantee. Keep a separate original invariant and mutation comparison. Pin the canonical interpretation, test same digest with different configurations versus two misses for the same verification identity, and flag any change to 04’s required identity for user review.

### note — Make IAM notice correlation explicit

- P2329–2330 and 2359 should require that `rotation_atomically_revokes_and_queues` observes the notice created by that rotation. `examples/iam-showcase/.faro/app/security/iam.faro` lines 40–42 and 130–136 currently observe a user-scoped outbox. Test that an older queued or sent notice cannot satisfy a new rotation’s enqueue obligation.

## Accepted exceptions

None.

## Summary

The draft preserves the user’s decision authority and Q1 boundaries. Resolve the cache property’s changed meaning before treating example intent as complete.

### Author decisions and Q1 revision · independent delta checks

Plan SHA-256 `f8ba2d3161fa98fb7d62b0b6b82fef671b7bf4bf0842da81bf887071460cbfc2`. Three-file manifest `79204e3bce0ad1b06b5501d35a831e81bc92574430ec904e6044a89e32eb86fa` in the same order as the draft. The Q1 plan now begins at line 2371.

#### Engineering delta

**Verdict — All five findings and the reproduction-scope concern are resolved in the revised plan. No new engineering blocker found in the delta.**

1. **Capacity, 2385, 2431–2435, 2500.** The draft establishes the 5,040-slot lower bound, rejects flat grouping and requires reviewed capacity accounting before a prototype. Factoring remains unproven.
2. **Peer identity, 2386, 2451–2452.** Joint rows, permutations, lifetime changes and exit projection are explicit. Resource semantics match 04 lines 765, 783, 789–793 and 857.
3. **Sequencing, 2466–2475.** The draft separates typed boundary evidence from actual Q2/Q3 reach and requires later parent reruns before g.
4. **Webhook history, 2349–2351.** Durable per-delivery bindings cover D2 reuse, concurrency, rollback and reacquisition.
5. **File map, 2407–2410.** Both omitted modules and their integration points are covered.
6. **Discovery, 2395–2401, 2418–2427.** Validator pairs, Original and three probes form a distinct stop-only scope. Fragment evidence cannot clear the parent.

The milestone and progress handoffs agree. Both supplied fingerprints matched. The plan remains **NO GO** pending user decisions, prerequisite approvals and feasibility evidence. No tests or builds ran.

#### Specification delta

# spec-auditor

## Verdict

Met for the planning delta. Both requested fingerprints matched.

## Assignment

Faro joint plan, M10 and progress. Delta verification only.

## Met

- **Cache blocker resolved in planning.** Lines 2359–2361 preserve both digest invariants, bindings, triggers and replayed mutants. They distinguish the proposed per-verification guarantees and require a user decision before amending 04 or changing coverage counts. M10 lines 57–58 and progress line 106 carry the decision forward.
- **IAM note resolved.** Line 2363 requires correlation to the exact rotation and user. It covers stale notices, missing enqueue, rollback and uncertain commit.
- **No new specification blockers found.** Lines 2395–2397 and 2425 separate discovery from parent evidence. Lines 2431–2435 and 2451–2452 preserve capacity and resource limits. Lines 2470–2475 distinguish data checks from actual reach and dispatch.

## Gaps

None in the reviewed delta.

## Accepted exceptions

None.

## Summary

The planning findings are closed. I10, Q1a–e and implementation authorization remain open under line 2504.

### Q1 planning disposition and §7b

**Ready for author review. NO GO for execution.** One paired round and focused verification by the same two independent High reviewers. All four major and one minor engineering findings, the scope clarification, one blocking specification finding and one note closed in planning. No implementation evidence or new acceptance credit. The [plan](m10-standard-library-migration.plan.md) records accepted and delegated choices separately at 2301 and 2338. Its registered review scope is the three-file manifest above.

Ownership is settled. Keep the existing public interfaces, grammar and product paths. Diagnostics, provenance and performance are provisional. Typed lowering, coverage, representation, work accounting and evidence identity remain open. No retroactive change to 04, cache guarantees, visibility checks or previous case counts. The calculated slot excess applies to the proposed flat representation. No feasibility run has taken place.

Review Q1a first. Prefer a separately authorized reproduction ending at the observed stops. Review Q1b–e before capability work, including exact resource and cost boundaries. Obtain the applicable visibility and model decisions before relying on changed inputs. Review the I10 guarantee separately. Check each resulting delta and require explicit authorization before trials or implementation. See [M10](../roadmap/milestones/m10.md) and [progress](../roadmap/progress.md).

## Q1 planning decisions and independent delta checks · 2026-12-23

The user accepted the ten planning directions at lines 2336, 2343–2344, 2359–2361 and 2382–2386 of the [plan](m10-standard-library-migration.plan.md). This supersedes the earlier open decision list. Planning only. Both independent High reviewers checked the change from manifest `79204e3bce0ad1b06b5501d35a831e81bc92574430ec904e6044a89e32eb86fa` to `71f102d720fb7927160c81b194a274c97a8c3f24546421f44e25864b0469619c` using the three-file order at line 920. Plan SHA-256 `8be33890f911f7c2a8f558089238f6ba1c8d52fbe2b3b2560afa3eab504b0b2a`.

### Engineering decision check

**Verdict — All ten approved directions are represented. One minor clarification remains. No new blocker to planning.**

- **Q1a–e, lines 2373–2386, 2392–2397, 2418–2435 and 2447–2456.** Reproduction ends at independent review, with both modes and masked failures recorded. Native partitions, open tails, Decimal, joint actor data and existing resource semantics are preserved. Factoring still needs a conservative preflight against 4,096 slots.
- **Visibility, cache and recovery, lines 2336, 2343–2344, 2359–2361 and 2508–2522.** Explicit denials, separate digest regressions, independent settlement and durable-transfer checks match the decisions.
- **Minor — Cache replay feasibility, lines 2514–2516.** Clarify that the locked positive has concurrent requests with one successful store. Two misses before either store belong to the unlocked mutant. The original `host.faro:477–515` takes seven calls per actor through store. Fourteen actions exceed the default twelve enforced by `operational/replay.rs:357,652`. Explicitly apply line 321’s separately reviewed bounded-control route if needed. No parent credit or implicit bound increase.

The combined fingerprint matched. The milestone and progress handoffs agree. **No execution is authorized**, including fragments, amendment work or capacity analysis. No tests or builds ran.

### Specification decision check

# spec-auditor

## Verdict

Met for the planning delta.

## Assignment

Faro `docs/plans/m10-standard-library-migration.plan.md` (P), M10 and progress against all ten approved directions. The combined fingerprint matched before and after review.

## Met

- **Q1a–e** — P2382–2386, 2397 and 2418–2452 preserve the reproduction-only checkpoint, both solver modes, exact native partitions, open integer and Decimal representation, capacity preflight and joint actor data under unchanged resource semantics.
- **Visibility 1–2** — P2336 and 2508–2516 require separate amendments to 04 line 144. They preserve scalar FK rejection at P665, distinguish eligible non-key references and restrict disclosure.
- **Cache** — P2359–2361 and 2514–2516 preserve 04 lines 1492–1497 and 1521 until amendment. Both digest regressions retain independent bindings, proofs and mutant kills.
- **Recovery 1–2** — P2340–2345 and 2518–2522 require verified attempt history, finality, protected confirmations and durable transfer. Missing evidence retains UNKNOWN and requires separate review.
- **Authority** — P2303 and 2504, M10 lines 57–60 and 103, and progress lines 106 and 135 preserve prior author choices and withhold execution authorization.

## Gaps

None in the reviewed delta.

## Accepted exceptions

None.

## Summary

All ten directions are faithfully recorded. Specification amendments, feasibility and execution remain pending.

### Independent engineering check of the cache clarification

**Resolved.** Line 2514 distinguishes locked requests from the two-miss mutant, records the 14-step minimum against the default 12, and requires separately reviewed controls without parent credit or implicit bound increases. SHA-256 matched. No further finding.

### Independent specification check of the cache clarification

**Met.** The fingerprint matched. Line 2514 distinguishes locked requests from the two-miss mutant, correctly counts seven calls per actor through store, and preserves separate review for bounded controls without increasing parent bounds or awarding parent credit. No gaps.

### Decision disposition and §7b

**Planning complete. Execution remains NO GO.** The final correction changed only plan line 2514. Both reviewers checked SHA-256 `5b1f5f0b1eff14633367f769d6012bfc6c327da94f124eb965594de765700a9e`. Final three-file manifest `78f4846009f9af43c52d4e533e95fbab9b44f8ab71f0f526b53a488d9d5a4c83`. All ten choices are recorded. No outstanding finding in this planning delta. The existing specification, historical coverage requirements and validator controls remain binding until explicitly amended. No product or specification changes, tests, trials, migration or gate activation.

Follow [M10](../roadmap/milestones/m10.md) and [progress](../roadmap/progress.md). Review only the prerequisites applicable to Original first, including K2 under 04 line 144. Freeze and independently review exact Q1a inputs at plan lines 2392–2397. Require separate authorization for reproduction. End at 2425 or the first blocker, keeping actual and masked failures distinct in both modes. Obtain independent review before requesting any further work. Capacity, capability and recovery evidence remain unverified.

## Q1 Option 3 — Configurable operational budgets · 2026-12-23

Planning only. The user chose improved representation and configurable limits after the ten decisions above. This supersedes the earlier fixed-only policy for additional runs under the conditions at [plan](m10-standard-library-migration.plan.md) line 2531. The underlying safety requirements and default controls remain binding. No trial or implementation.

One fresh paired High review followed by focused checks from the same reviewers. Three-file fingerprints use the order at line 920, from prior `78f4846009f9af43c52d4e533e95fbab9b44f8ab71f0f526b53a488d9d5a4c83` to draft `f157942a23ce0e5e716387db9a8917c23f53e6f67ba4fa7c43172c6507103cf5`. Reports below refer to their respective snapshots.

### Engineering critique of Option 3

## Verdict

Sound with fixes for planning. Keep Q1a at unchanged defaults and retain the stop before capacity analysis or implementation.

## Findings

1. **[Major] Detached fork reservations can bypass the selected limits.** The file map at plan lines 2562–2563 omits `X/commit.rs:18–54`. `Turn` copies the local and entry counts and calls the static `EntryLedger::reserve` with no request context. Both `X/actor_tx.rs:465–474` and `X/actor_outcomes_env.rs:185–186` rely on it. `X/operational.rs:743–745` later debits the parent with `.expect("reserved fork")`. A smaller parent allowance can panic there, while a larger one can stop at the old cap. Carry the validated limits into both copies of `Turn`, use one reservation predicate, and test writer and applied forks at the last paid and first denied branch under lower and higher limits, including rollback pruning and exact suffix transfer.
2. **[Major] Formula accounting changes units without resolving the prior contract.** Lines 2531 and 2540 preserve existing units but specify a limit per formula, arena or layout. Retained c–e decisions at 1006, 1198 and 1527 specify a per-state bound. Current code has separate counters in `O/values.rs:276–295`, `O/relational.rs:70–72` and `O/properties.rs:201–216`. Explicitly distinguish temporary builder limits from all simultaneously retained formula nodes in a factored state, including both actors and residuals. Specify ownership, sharing, reset and denial rules. Test two individually fitting formulas whose simultaneous retained total exceeds the limit. Route a unit change for separate review under line 2435.
3. **[Major] The proposed independent policy has an ambiguous, potentially impossible acceptance gate.** Lines 2529, 2555, 2561 and 2586 can require full repeat and parity runs for *each approved vector*. The illustrative independent box contains roughly 5.76 × 10²³ positive tuples before presence bits and joint exclusions. Separate the safety argument covering all admissible requests from the finite, independently pinned case manifest to which the full run gates apply. Include interactions, simultaneous maxima, each single-dimension boundary, presence and rejection cases. If every authorized tuple must be exercised, constrain authorization to a finite reviewed list.
4. **[Minor] The formula propagation map misses the family admission boundary.** `O/admission.rs:85–108,132–140,163–171` passes only edition and optional tracing into `C/evidence/input.rs:181–205,267–282`. Add this path explicitly at 2563 and require the selected policy in the initial build and each incremental invariant build, including rejected builds. Keep budget selection independent of tracing. Verify two invariants where only the second exceeds the selected cap and the first retains its verdict.
5. **[Minor] Mixed native and solver query usage needs an independent reconciliation rule.** Lines 2541 and 2576 require a shared allowance and usage summary. Existing `C/m10_tests/driver/claims.rs:787–802,1075–1099` reconciles solver scripts, statuses or guard batches to debits. Define native probe units and ordered provenance in the new frame. Reconcile native probes, solver status attempts and guard queries to consumed allowance, including abandoned batches and denied attempts. Reject exchanging a native debit for a solver debit with the same total.

## Missed or underexplored

- The private method at 2548–2553 has no visible trusted policy source. Specify how a test host supplies a tighter ceiling to the full assessment and every subsidiary run without deriving it from the request or grants. Include omitted-default rejection and no-target controls.
- The milestone and progress updates preserve the Q1a barrier and clean cutover consistently. The budget policy remains open.

## Path options

### A — Independent bounded settings with a finite review manifest (recommended)

- Retains bottleneck isolation and single-limit comparisons. Requires a cross-platform joint safety argument and deterministic admission for every accepted combination. Apply full parity checks to the separately frozen manifest.

### B — Approved complete vectors

- Simplifies exhaustive review of admitted effective combinations. Specify whether partial requests normalize to a listed tuple and preserve the original presence bits. Include explicit single-dimension contrasts in the list.

## Questions for you

- Should the engine admit every independently selected combination that passes the reviewed safety check, or only individually listed combinations? No ceiling is approved yet.

Verified the requested snapshot hash `f157942a23ce0e5e716387db9a8917c23f53e6f67ba4fa7c43172c6507103cf5` on S `0e25b7c` and F `f67e3af`. Read-only review. No execution, edits or cleanup.

### Specification audit of Option 3

# spec-auditor

## Verdict
Gaps

## Assignment
Read-only delta audit of `faro-lang/docs/plans/m10-standard-library-migration.plan.md`, `docs/roadmap/milestones/m10.md` and `docs/roadmap/progress.md`. Confirmed Studio `0e25b7c`, Faro `f67e3af` and the requested three-file fingerprint `f157942a23ce0e5e716387db9a8917c23f53e6f67ba4fa7c43172c6507103cf5`.

## Met
- Option 3 adds bounded selection to exact factoring. Both the engine policy and ceilings remain open. Q1a stays at defaults with separate authorization and an independent stop. Plan lines 2373–2397, 2504, 2528–2531 and 2561 agree with M10 lines 57–67 and progress lines 106–112.
- The five defaults and accounting units match `crates/faro_engine/src/candidate/operational/limits.rs` lines 3–8, 142–165 and 234–266. Plan lines 2568–2572 distinguish routing, solver width and evidence protections from configurable work.
- Plan lines 2553, 2562–2564 and 2576–2580 preserve authorization order, full identity, independent replay and private staging. This aligns with `candidate/inspection.rs` lines 304–324, `candidate/operational/mutation.rs` lines 196–219 and 276–293, ADRs 004, 006, 008 and 009, and 04 lines 1304–1318.
- Invalid requests, budget exhaustion and same-run witnesses remain distinct. Plan lines 2458, 2495 and 2585 retain violations and unresolved reasons.

## Gaps

### Blocking — Preserve applicable violations across a smaller subsequent assessment
- **Plan** — Lines 2578–2585 require fresh assessment, reject crossed evidence and test the common paid prefix. Lines 2283 and 2495 cover a witness before exhaustion.
- **Missing** — A governed comparison where the **same candidate** has a confirmed violation under a larger allowance, then a smaller fresh run stops before reaching that witness. 04 lines 1340 and 1360 explicitly preserve independently established applicable witnesses and prohibit approval even with `allow_unknown`.
- **Why it blocks the goal** — Rejecting the prior frame as proof for the new request is correct, but discarding its applicable violation could turn a blocked candidate into an approvable UNKNOWN. Require separate applicability checking against current claim and model, preserve the violation and new gap without transferring any coverage or paid work, and block approval if applicability cannot be resolved. Include a changed-candidate control where the witness no longer applies. Exercise staged records in Q1 and real approval in M11.

### Note — Identify the trusted policy source
- **Plan** — Lines 2535, 2548–2553 and 2584 require a trusted policy, tighter host ceilings and tests for changed policy.
- **Missing** — The proposed `assess_budgeted` signature receives no policy and the Q1 map does not identify where the assessment obtains it.
- **Why it matters** — Specify the trusted test fixture or resident authority that supplies the policy to `resolve` and reauthorization. Keep that value independent of request and replay records.

## Accepted exceptions
None.

## Summary
The planning direction and authorization boundaries hold. Close the cross-budget witness case before treating the proposed proof and replay contract as complete. No files changed or trials run.

### Engineering check of the budget revision

**Delta verdict — Sound with two remaining fixes.** Verified manifest `ba6c98f5438d3f854ef8edb82ca6307030ee67f7ddb581c7b02b77e990cfe834`. Formula accounting, finite gate coverage, admission, trusted policy and query provenance are resolved at plan lines 2555, 2586 and 2590–2610.

1. **Major — Tampering one reservation copy still panics.** Lines 2598–2600 require checked rejection. `X/operational/edges.rs:167–168` calls `X/feasibility.rs:238–255`, which asserts equality and discards the second result. Add `X/feasibility.rs` to line 2563 and require a fallible comparison before `edges.rs:258–266` publishes violations or the parent transfers debits.
2. **Minor — Separate the two applied paths in the test plan.** Lines 2598–2600 target `actor_outcomes_env.rs:185`, but authorized Effects builds populate `O/actors.rs:41–50` and `X/actor_outcomes_env.rs:177–186` bypasses that extra fork for prepaid dispositions. Test selectable Effects limits at `X/effects/products.rs:280–289,333–338` with exact unpaid vector coordinates. Preserve the legacy `Turn::charge(None)` control at defaults or as an isolated reservation test under line 2584.

No changes to the Q1a stop or earlier choices. Read-only verification only.

### Specification check of the budget revision

# spec-auditor

**Verdict — Met for the planning delta.** Verified the three-file fingerprint `ba6c98f5438d3f854ef8edb82ca6307030ee67f7ddb581c7b02b77e990cfe834`.

- **Prior violations resolved.** Plan lines 2578 and 2606–2608 independently establish applicability, preserve the smaller run’s UNKNOWN and the applicable VIOLATED, block promotion and approval, and require changed-candidate controls. This satisfies 04 lines 1340–1342 and 1360.
- **Trusted policy resolved.** Plan lines 2549, 2562, 2590 and 2610 identify the trusted source, forbid fallback and require fresh authorization on policy changes.
- **No new gaps.** Lines 2540, 2555 and 2592–2610 preserve per-state accounting, distinguish safety over the admitted range from the finite test manifest, and cover denial and replay checks. M10 line 67 and progress line 136 agree.

No accepted exceptions. Engine policy, ceilings and execution authorization remain open. No files changed or trials run.

### Final engineering check of transaction branches

Both findings resolved. Lines 2563 and 2598 require fallible comparison before publication or debit transfer. Line 2600 separates prepaid Effects vectors from legacy applied forks. Fingerprint matched. No remaining engineering findings in this delta. Execution remains blocked.

### Final specification check of transaction branches

**Met.** The final fingerprint matches. Lines 2563, 2598 and 2600 cover fallible comparison before publication, single debit transfer, prepaid Effects and the separate legacy control. No new specification gaps.

### Disposition and contract status

**Ready for the policy decision. NO GO for execution.** All review findings closed in planning. Only lines 2563, 2598 and 2600 changed after the first revision. The final plan SHA-256 is `26e0a3f5dfe4969d1e8362037ffede0807a89030ebe710a5be067dd9ad52c067`. Final three-file fingerprint `faf2fd7b45feecf01c37cdedfd4cf33bc79108f0f9e54db038424c8182d8d3b1`. No safety ceiling or larger run approved.

The [M10 tracker](../roadmap/milestones/m10.md) and [progress](../roadmap/progress.md) retain the policy choice at plan line 2529. Keep the existing default-only Q1a sequence and stop. Require separate authorization and independent review of safety over the admitted range and the finite case inventory before any dependent implementation. Keep the prior violation checks at 2606–2608 even if a later assessment exhausts its budget. The staged design grants no shipping behavior, changed gates, claims or host permissions.

## Q1 operational limits — Policy A accepted · 2026-12-23

The user selected independent settings for all five limits at [plan](m10-standard-library-migration.plan.md) line 2529. This closes the policy choice above. Both High reviewers checked the change from manifest `faf2fd7b45feecf01c37cdedfd4cf33bc79108f0f9e54db038424c8182d8d3b1` to `7da69d4883def3e8c0433cf468b663f0ebcccec54e8e8f7032e985760fbf4627` in the order at line 920. Plan SHA-256 `33e7710b65e0e4fcf1d4e7a65f21cf51a45ac2933f7580a731c5f56664a23235`.

### Engineering decision check

**No engineering findings.** The fingerprint matched. Plan lines 2529, 2555 and 2561, milestone lines 60, 67 and 104, and progress lines 112, 136 and 290 consistently record policy A. The finite test manifest grants no admission authority. Numerical ceilings, the joint safety check and execution remain unapproved.

### Specification decision check

**Met.** The fingerprint matches. Plan lines 2373, 2504, 2529, 2555 and 2561 confirm policy A for five independent settings, prohibit preset fallback and reserve numeric ceilings, joint safety and execution for separate approval. M10 lines 60, 67, 104 and progress lines 112, 136, 290 agree. No gaps.

### Disposition

**Policy settled for planning. Execution remains NO GO.** Keep Q1a at the defaults after its input, visibility and authorization prerequisites. Stop for independent review before capacity analysis. The illustrative figures at 2555 are unapproved. Require separate review of the proposed ceilings and deterministic joint safety check, user approval and explicit implementation authorization. No prior gate, specification or default result changes.

## K2 public FK amendment preparation · 2026-12-23

One independent paired High review and a focused check by each reviewer. The [plan](m10-standard-library-migration.plan.md) at 2612 contains the exact unapplied amendment at 2621. The three-file manifest, ordered as at 920, went from `7da69d4883def3e8c0433cf468b663f0ebcccec54e8e8f7032e985760fbf4627` to draft `42ea237122b139d311b8a99f55e40ae425d15c2cf0e3d73fe2f5c3014eeaa069`. The two reports below refer to that draft.

### K2 engineering review

## Verdict

**Sound with fixes as an unapplied K2 proposal.** The narrow exception supports the intended ACME relationship. Resolve the validation-order question before adoption. Keep implementation and Q1a blocked.

## Findings

1. **[Major] Eligibility depends on facts computed after binding.** P2630 and P2641 leave this conditional, but `C/binding.rs:170–175,594–648` checks exports before expansion (`C/mod.rs:176–179`). `C/receivers.rs:404–427,499–538,636–663` establishes the primary key and checks FK members later. The diagnostic for an unknown private target member therefore cannot simply be described as an “ordinary earlier” error. Specify expected stages and precedence for missing members, composite or conflicting PKs, unresolved producers, spread `pk` and `deferrable`, and table `pk(k)`. Preserve independent binding errors, budgets and paired controls under 04:604–607,678,972. Require a separate validator design before any change to that order.
2. **[Major] Current SQL evidence cannot establish all scoped claims.** P2632, P2643 and P2653 require boundary and restricted views. `O/projections.rs:25–45,80–91` hardcodes `Selection::All`, takes a single scope and assumes unique table names and prior emission of the referenced table. `C/calls.rs:784–805` supports only a limited set of fixture types. Keep the isolated PostgreSQL control, add a separate review of selection-aware evidence for `Boundary(A)` and `WithBoundary(A)` under full grants, and avoid treating this helper as proof of full ACME rendering. Clarify that each relationship is withheld when its own target is inaccessible, including in an otherwise authorized mixed view.
3. **[Minor] Preserve the candidate fingerprint in the plan.** P2508 calls for old and new input hashes. P2652 gives only the old hash. The private JSON contains the proposed one. I independently confirmed 265,506 bytes, 1,573 lines and SHA-256 `96a99d7b76d1124ca146b3962f3c731e779c73d758ee38545c61510eaa2bb18f` for the P2621 replacement. Recompute if wording changes.
4. **[Minor] Name the additional regression owners.** P2640 refers to **plan** line 665. The actual scalar case is `O/projections.rs:371–398`. Add `C/receivers.rs`, `crates/faro_engine/tests/support/m10/audience.rs:133–159,324–381` and `T/static_audit.py:343–359` to P2653. These cover the existing recursive target rejection, Id-plus-table control and scoped nominal-owner diagnostics.

## Missed or underexplored

- Require exact endpoint and occurrence counting on the real orders schema. Its additional accepted payment FK at P2322 makes a global one-edge assertion incorrect. `O/projections.rs:281–313` counts table constraints and assumes one outgoing edge.
- Include a consumer comparison between two public projections backed by different private tables sharing `HoldKey`. Preserve nominal mismatch without disclosing either owner. Keep public bare `HoldKey` assignment behavior under the existing one-sided rule at P2645.

## Path options

### A — Preserve observable binding order (recommended)

Review a bounded, stage-preserving eligibility check using the existing source graph and ordinary setting semantics. Preserve the final effective-key consistency check and halt on disagreement. This retains the proposed scope and requires explicit validator design.

### B — Review a change to validation order

If eligibility cannot be established within existing ordering and budget constraints, review a separate amendment to 04:604–607 and 972, including diagnostic precedence and historical controls. This exceeds the line-144-only proposal.

## Questions for you

- Can independent validator review establish effective eligibility without changing observable binding order? Treat this as a prerequisite to adoption.

Verified both requested HEADs, the three-file manifest `42ea2371…aa069`, patch bytes, base and proposed spec hashes. Read-only review. No tests, builds, writes or cleanup performed.

### K2 specification review

# spec-auditor

## Verdict

Gaps in amendment preparation. Implementation remains blocked.

## Assignment

Delta review of F `docs/plans/m10-standard-library-migration.plan.md` (P2612–2655), notice and roadmap handoff, plus the unapplied K2 patch and manifest. Verified both main revisions and the three-file digest `42ea237122b139d311b8a99f55e40ae425d15c2cf0e3d73fe2f5c3014eeaa069`.

## Met

- P2621, 2626–2632 preserve author lookup, narrow the exception to one direct public FK occurrence, retain private identity internally and restrict derived views. Consistent with 03:134–135, 04:181,209,1201–1220 and ADR 009. No ADR conflict identified.
- P2638–2643 distinguish scalar rejection, existing Id plus table FK, direct opaque FK, immediately enforced PostgreSQL relationship and restricted projection. Verified against `candidate/operational/projections.rs:324,371–398` and `candidate/m10_tests/projections.rs:48–57,176–204`.
- P2614, 2655 preserve adoption, validator, site and authorization barriers. Unapplied patch changes only 04:144, preserving the prefix and 1,573 lines. Verified candidate length 265,506 bytes and SHA-256 `96a99d7b76d1124ca146b3962f3c731e779c73d758ee38545c61510eaa2bb18f`.

## Gaps

### Blocking — Diagnostic precedence

- P2641 calls unknown members and bad key shapes “earlier diagnostics.” Binding can reject private exposure first. `candidate/mod.rs:176–179`, `destination.rs:382–390`, `receivers.rs:410–427,638–662` establish this order.
- Distinguish parse and route errors, settled ineligible binding denial, and later member or shape errors only on inputs reaching those checks. Include those files in P2653. Preserve 04:604–609,972.

### Blocking — Durable candidate identity

- P2508 requires both old and new hashes. P2652 records only the old hash. The verified candidate identity exists in the separate scratch manifest. Include its exact byte count and hash in the retained proposal or an explicitly referenced retained receipt.

### Note — Ownership through an intermediate scalar

- P2642–2645 cover direct mismatches and stop on new conversion rules. Add a control passing a twin table key through bare public `HoldKey` and back to the required owner. `candidate/calls/types.rs:320–326` compares only two keyed owners. `candidate/operational/values.rs:70–116` strips and reapplies table tags at scalar boundaries. Keep projection separate from retyping and refer any required semantic change to independent review.

### Note — Citation

- P2640’s “at 665” refers to P665. The actual scalar test is `candidate/operational/projections.rs:371–398`.

## Accepted exceptions

None.

## Summary

Correct the diagnostic ordering and retain the candidate hash before closing preparation. No tests, builds, writes or cleanup performed.

### K2 engineering revision check

**Verdict — Sound for amendment preparation.** All four earlier findings are addressed. No new blocking issue in the revision.

- P2630, 2657–2668 now require bounded eligibility review, downstream confirmation and stage-specific controls before adoption.
- P2640, 2652–2653 correct the scalar test reference, preserve both fingerprints and identify the additional regression owners.
- P2670–2674 distinguish direct from one-sided transfers and require selection-aware SQL evidence for each applicable FK.
- Milestone 57, 67 and progress 106, 136, 294 preserve the approval barriers.

Verified manifest `e44a5f81ebe372a0789486e2ef913ec5b8dccff451bd1480e3fe8428dd721249` and unchanged P2621 candidate bytes. Bounded classification and real scoped SQL remain unproven prerequisites. No adoption, implementation or Q1a clearance. Read-only review.

### K2 specification revision check

# spec-auditor

**Verdict — Met for amendment preparation only.** Verified the revised three-file fingerprint `e44a5f81ebe372a0789486e2ef913ec5b8dccff451bd1480e3fe8428dd721249` and unchanged normative candidate at P2621.

- P2630, 2641, 2659–2668 resolve diagnostic precedence and require bounded eligibility review before adoption.
- P2640 corrects the scalar control citation. P2652–2653 retain both hashes and expand the review scope.
- P2670 covers both directions of scalar transfer and limits ownership claims. P2672–2674 require independent visibility and enforcement checks per FK.
- Milestone lines 57, 67 and progress lines 106, 136, 294 preserve all authorization barriers.

No remaining gaps or accepted exceptions in the assigned delta. Adoption, validator changes and execution remain blocked.

### K2 disposition

**Ready for author review of scope. No adoption or execution.** Revised plan SHA-256 `8a0fc601dc9ff3ad5f27ebff82c192e966797c8efe77440b4941ed40458a99fd`. The proposal changes only [04](../lang/04-faro-v0.3-syntax-spec.md) line 144. The applicability check passed with the original 1,573 lines and the same proposed bytes in both rounds. Patch SHA-256 `f5c1d8e8f7478d9bedee3678e50c903cb87819e2ceffa7a585afcaac2f658bdd`. The plan records the full input identities at 2652. An unchanged line count does not preserve subsequent byte offsets.

The proposal limits the exception to the direct, required, immediate public column relationship described at 2621. It does not publish private types or grant access to data. Before adoption resolve the exact eligibility with the user, independently establish a bounded check respecting the existing validation order, and review the input and pin transition. Review enforcement and restricted projections on their own evidence. The current validator, historical comparisons, site and authorization requirements still apply. No clearance for reproduction.

## K2 scope A selected · 2026-12-23

The user selected the narrow exception at [plan](m10-standard-library-migration.plan.md) line 2621. This closes the scope choice above. The three-file manifest changed from `e44a5f81ebe372a0789486e2ef913ec5b8dccff451bd1480e3fe8428dd721249` to `299a82f6cc2ed6a39b17628a19e7136424c66bfe977df8ddbf1ab855162f9f82` in the order at 920. Plan SHA-256 `eebb66a156c28e3fa43798a915c1fe78f360ec998d4aaecc5bcfb3bf4a3b8dbc`.

### Engineering decision check

**Verified. No findings.** The three-file manifest matches `299a82f6…9f82`, and P2621 is byte-identical to the reviewed candidate. P2614–2630, milestone 57/67 and progress 106/134–136/294 consistently record scope A selection. Bounded design review, pin review and explicit adoption remain outstanding. No implementation or Q1a authorization.

### Specification decision check

**Verdict — Met.** Verified manifest `299a82f6cc2ed6a39b17628a19e7136424c66bfe977df8ddbf1ab855162f9f82` and unchanged wording at P2621. P2614–2630, milestone 57/67 and progress 106/134–136/294 consistently record scope A as selected. Bounded design review, pin review, adoption and execution remain outstanding. No gaps or exceptions.

### Disposition

**Scope settled. Amendment unapplied.** Keep current 04 and tests binding. Independently review the eligibility design at 2657 and affected input identities before requesting adoption. Preserve the existing order of diagnostics and stop on a mismatch. The scope decision provides no implementation or reproduction authorization.

## K2 validator design and input transition review · 2026-12-23

**Closed for planning only.** The [joint plan](m10-standard-library-migration.plan.md) at 2657–2749 resolves the earlier engineering findings on conditional routes, state and cost bounds, and forwarding visibility. It also specifies the M9 dependency and independent historical and active input checks. Scope A at 2621 is unchanged. Current 04 and all existing denials remain binding.

The initial independent review covered Faro `f67e3af` and Studio `0e25b7c`. Both High reviewers verified the correction against that review, then checked only the clarification and status changes. Manifest SHA-256 covers the SHA-256 listing of the joint plan, M10 milestone and progress, in that order with repository-relative paths. The review log is external to this manifest.

| Snapshot | Manifest SHA-256 |
|---|---|
| Input to the correction | `299a82f6cc2ed6a39b17628a19e7136424c66bfe977df8ddbf1ab855162f9f82` |
| Design and transition | `c15e078c08c04656935fbf15ae78d07be9de4cc5cbfc9ffcc5236161916f543b` |
| Final | `8fd48c69831b80644bd022f7f62ad4466665334d48c63b0894c8e324c2a19e58` |

### Engineering verification · verbatim

````markdown
## Delta verdict

**Clear for the validator design on paper.** All three prior Major findings are resolved. No new adoption blocker or author decision emerged in the reviewed delta. Implementation, pin-guard approval and reproduction remain separate.

- **Replay and ordering resolved** at P2659–2667, P2703–2707. Only settled routes supply K2 evidence. The conditional flag, grouped alias and opaque type examples distinguish Binding, definitive Preflight replay, ambiguity and independent failures correctly. This matches `C/routes.rs:627–644`, `C/graph.rs:165–248` and `C/selectors.rs:888–896`.
- **Bound and witnesses resolved** at P2689–2697, P2709. The written-site index, saturated counts, independent uncertainty, ordered links and iterative component traversal are feasible. The stated bound is conservative with dense indices, indexed key membership, shared predecessor links and ordinary work accounted separately. The progress premise matches `C/selectors.rs:842–895`.
- **Audience resolved** at P2699, P2743. The design distinguishes an author’s local namespace spelling from a required narrower forwarding route, and preserves ordinary export traversal and exact exposure evidence.

**Minor clarification for implementation** at P2693, P2704. Treat an invalid inline `[deferrable: true]` as a known dependent failure, with no pending selector hold. Preserve ordinary limits and duplicate checks before Destination `E_ATTR_TYPE`. The equivalent invalid definition fails at Binding. See `C/binding.rs:444–457`, `C/substitute.rs:397–400`, `C/destination.rs:496–516`. When rebuilding K2 summaries, preserve the current revision’s accumulated ordinary shape decisions as required by `C/graph.rs:187–202` and `C/selectors.rs:852–859`. These are future implementation checks.

Both HEADs matched. Verified `draft.patch` SHA-256 `e01ba97da692da6aa9a9fe26f15baf832a9a1c8d8ec43e2c9baadafae417d8c3`, frozen manifest `c15e078c08c04656935fbf15ae78d07be9de4cc5cbfc9ffcc5236161916f543b` and prior manifest `299a82f6cc2ed6a39b17628a19e7136424c66bfe977df8ddbf1ab855162f9f82` reconstructed in memory. Trackers preserve the stop. Read-only review, no edits or gates.
````

### Specification and input verification · verbatim

````markdown
# spec-auditor

## Verdict

**Met for the delta design and input fingerprints. Adoption and execution remain NO GO.**

## Assignment

Read-only review of the revised Faro plan P2659–2667, P2676–2749, milestone lines 57 and 67, and progress lines 106, 136 and 294. Verified Studio `0e25b7c`, Faro `f67e3af`, the exact `e01ba97d…` patch and its manifest transition `299a82f6…` → `c15e078c…`.

## Met

- **Eligibility finding addressed in design.** P2691–2709 separates settled contributors, independent disqualifiers, failed calls, grouped imports and conditional holds. Definitive replay precedes budgets and preserves ordinary cycle and duplicate precedence under 04:577–581,653 and `candidate/graph.rs:165–248`. The bound and required measurements are explicit.
- **M9 finding addressed in design.** All historical triplet bytes match BASE, HEAD and working files. The exact candidate SHA-256 values at P2719–2721 independently match. Only lines 144, 5 and 29 change respectively. File sizes are 265,506, 297,583 and 29,714 bytes. All 97, 175 and 16 token spans, IDs, kinds, owners and token bytes agree with P2723 and P2729. M9 deadlines and field pins match.
- **Guard finding addressed in design.** P2727–2732 preserves historical s0405, 54 existing pairs, worker identity and scheduled rows. The three new pairs require six additional failures, giving 266 inventory controls. M9 runs against active bytes and has separate historical census parity checks. `SOURCE_PIN` comes last, after guard and registry inputs.
- **Derived expectations only.** Replacing just the two static hashes at P2729 yields fixtures SHA-256 `e2e9bb88499ae7ceb7aee18eac63f26e3591298049925a940d4859147cc967e5` and sorted registry SHA-256 `b23b17a1539db20f12b13acf0ca9211b449768ace2a6b82bb4631d0ea3adbcc7`. Neither authenticates final guard code.

## Gaps

No new blocking specification or fingerprint gaps in the changed lines. P2731–2749 correctly keeps final source pin, measured bounds, validator controls, corpus parity, gates, site clearance and adoption outstanding. No tests, builds, gate commands, edits or cleanup performed.

## Accepted exceptions

None.

## Summary

The delta addresses the earlier findings on paper. Existing 04 and validator denials remain binding until separately authorized adoption and implementation.
````

### Engineering clarification check · verbatim

````markdown
**Clear for the validator design.** P2693 resolves malformed flag precedence. P2704 preserves accumulated shape decisions within a revision and rebuilds K2 summaries on replay. No remaining engineering finding or author decision.

P2614, 2655, 2678, 2749, milestone 57/67 and progress 106/136/294 retain the adoption and execution stops. My clearance covers validator design. The three-file byte-pair confirmation at P2723 rests on the separate fingerprint review.

Verified `revision.patch` SHA-256 `e5287554202bb2382fd795165e1c10540364871871843400391945a2111120cb`, frozen manifest `8fd48c69831b80644bd022f7f62ad4466665334d48c63b0894c8e324c2a19e58` and prior manifest `c15e078c08c04656935fbf15ae78d07be9de4cc5cbfc9ffcc5236161916f543b` by in-memory reversal. No edits or gates.
````

### Specification and input clarification check · verbatim

````markdown
**Met for the final delta.** Verified revision patch `e5287554…1120cb` links the previously reviewed manifest `c15e078c…6f543b` to `8fd48c69…a19e58`. No new blocking findings.

- P2693 and P2704 clarify malformed flags and replay without changing the selected wording or triplet. Earlier byte and guard findings still apply to P2719–2732.
- P2614, P2655, P2678, P2713 and P2749 accurately limit clearance to design and proposed bytes. Milestone lines 57 and 67 and progress lines 106, 136 and 294 agree.

Final guard bytes, independent pin review, adoption, validator and site clearance remain outstanding. **NO GO for implementation or reproduction.** No gates or tests run.
````

### Disposition and remaining evidence

The minor clarification is incorporated at 2693 and 2704. No open design finding or new author choice remains for this correction. The coordinator independently checked the original mirrors, current 829-file inventory, registry, schedule and proposed substitutions in memory. All proposed hashes above are conditional on the specified edits. The six added inventory controls are planned. No new control has been run.

**NO GO for adoption, implementation or Q1a reproduction.** Prepare the proposed guard changes in isolation only with authorization. Verify the complete candidate and final pins independently before explicit adoption. Keep the validator, audience and SQL evidence, site review and reproduction permissions separate under 2393–2397 and 2725–2749. Preserve every historical receipt.

## K2 validator implementation plan review · 2026-12-23

Independent critique of the new section at 2751–2866. Draft SHA-256 `c86c75e2bc0b3cfeb5c47badfffd3eeed617f1684f834795b8d46e5e0d77af68`.

## Verdict

Sound with fixes for separately authorized case preparation, but not ready for validator implementation until the observable contract, failure handling and evidence protocol are locked and the frozen cases independently cleared.

## Findings

1. **[Major] The restricted view can pass while losing the permitted opaque identity.** The example at plan line 2772 requires a visible column, a withheld relationship and restriction. Those checks cannot establish the remaining value identity required by 04 line 144 and plan line 2632. `C/inspection/settings.rs` lines 389–410 drop the entire hidden reference, and lines 468–475 emit declarations individually. `C/inspection/api.rs` lines 39–50 and 97–110 give no column type through a declaration alone. Declare two visible opaque types in both revisions. Changing only the private owner while preserving its type must leave the restricted view unchanged. Changing only the used public type must distinguish the permitted column identity. Pin the authorized local evidence separately from full-only graph edges. If no existing view can express this distinction, apply the stop at 2840 before freezing an impossible positive. Decide explicitly whether to review a narrow projection change separately or leave this requirement blocked.
2. **[Major] A review stop does not define the executable failure path.** Lines 2834, 2838 and 2854 prohibit publication on stalled replay, unexplained holds, confirmation disagreement or excess work. `C/graph.rs` lines 161–248 and `C/destination.rs` lines 386–409 return ordinary diagnostics or successful results. `C/core/edges.rs` lines 414–438 return no failure value. `C/core.rs` lines 237–264 and `C/mod.rs` lines 71–74 admit only a model or diagnostics. Specify how a private comparison failure reaches each publication boundary in a normal staged build, preserving ordinary errors and avoiding a panic, empty invalid result or fabricated language error. Distinguish test-only measured acceptance bounds from runtime invariants. Require injected disagreement to exercise refusal of publication as well as comparison failure. Reconcile any extra paths before fixing transition counts.
3. **[Major] The matrix does not isolate several eligibility predicates.** Lines 2817–2821 cover many PK and routing errors but leave out a private target in another datastore, a nonrelational datastore, a subtree-visible source and a subtree-visible target. Each can defeat the exact line 144 test independently. `crates/faro_syntax/src/syntax/parser/schemas_types.rs` lines 13–38 accept a datastore kind identifier, `C/headers.rs` lines 306–319 give columns their schema audience, and `C/core/edges.rs` lines 176–184 check cross-datastore relationships later. Add paired cases under `direct` and `routes`, retaining the ordinary stage for visible or already-invalid controls. Include two eligible references between the same tables and a neighboring ineligible occurrence so bypassing an entire table cannot pass.
4. **[Major] A reversed input list alone cannot exercise reversed binding traversal.** Lines 2809, 2820 and 2852 need separate expectations for submission order and actual traversal. `crates/faro_engine/src/catalog/snapshot.rs` lines 197–203 and 273–284 sort by path before framing. `C/identity.rs` lines 211–235 traverse the sorted document map. `catalog/versions.rs` lines 310–323 enforce namespace paths even on synthetic inputs. Preserve both submitted orders with one revision digest and distinct order evidence. Also use a second valid namespace layout that sorts the consumer after the provider, pinning its own structural IDs, paths and diagnostics. Do not assign different snapshot hashes to identical path maps.
5. **[Major] The oracle and multi-test execution need a precise join.** Lines 2807–2809 and 2845–2846 leave the old and new expectation roles, selector contract and canonical frame comparison underspecified. `T/compare.py` lines 17–36 accept arbitrary field order unless a field list is supplied. `C/m10_tests/driver.rs` lines 431–463 assume a single test owning an empty output directory. Eight tests sharing that assumption can race. Freeze the exact row key, observation schema, ordered field list, permitted dynamic envelope fields, selector tuple, disjoint owner outputs and rejection controls. Distinguish baseline predictions from physical baseline observations and say which revision runs which expectations. Require one cross-run check over both local and four worker receipts. `T/portable.py` lines 423–438 and 598–617 currently check local and worker groups separately. Its parity check at 543–546 compares only the two existing artifacts, so identify the separate K2 comparison explicitly.

## Missed or underexplored

- Add `Selection::Changes` to the edited hidden-twin and grant-reduction cases. `C/inspection.rs` lines 579–585 send it down a separate path. `C/refresh.rs` lines 154–177 expose changes and impacts through that path. Rechecking `All` on a refreshed model leaves this projection untested.
- The example’s 266 bytes, source digest, synthetic revision and stated byte slices reproduce. The accepted ten-path binary diff and normalized 829-path source map also reproduce. All five modified production Rust files are in the 425-entry mirror and outside existing staged pairs. `O/values.rs` already belongs to the reviewed set. With the proposed file tree unchanged, 59 pairs, 84 other reviewed paths, 292 inventory failures, 453 Rust paths, 837 source paths and 14 listing pairs are consistent. The eight prospective names fit their proposed modules. The 290 default and 1,589 staged counts follow from `docs/plans/m10f-implementation.review.md` line 34. These are projections, not executed listings. The schedule contains 637 due and 1,014 pending IDs.
- The earlier tracker language is superseded for the accepted ten paths only. No change to 03, ADRs, the public API, real catalogs, SQL, Q1a, workflows or activation follows. No tests, builds, gates or cleanup ran in this read-only review.

## Path options

### A — Freeze the discriminating cases first (recommended)

- Revise the matrix, observability checks, order distinctions and evidence protocol before requesting preparation. Prepare independent expected rows externally and stop at any unrepresentable result. Resolve the private failure path and reconcile the tree before requesting implementation.
- Preserves scope A and the existing guards. A projection limitation may require another review before implementation.

### B — Review the missing interfaces first

- Specify a private publication failure path and, only if needed, a narrowly scoped way to project the permitted type association. Review affected paths and recalculate all dependent guard counts before freezing the complete oracle.
- Reduces the chance of reworking a large case inventory. It expands the immediate design review and requires separate authorization for any added scope.

## Questions for you

- If existing inspection cannot associate the visible column with its permitted public type, should preparation stop with that documented gap or proceed to a separate projection design review?
- Should the old expectations remain independently derived predictions, or is a separately authorized baseline observation run required before validator implementation?

## Independent delta verdict

**GO for limited external preparation after separate authorization. NO GO for full case freeze or implementation.** Verified plan lines 2751–2909 at SHA-256 `3f947a8ada9c97f9b9f05a3a4230f9fbbb07eb2cdde3b5ef43b7ea452b158956` against the five findings and Changes omission at review lines 1453–1461.

## Disposition

1. **Open for full freeze.** Lines 2772 and 2790–2792 distinguish changing a hidden owner from changing the permitted opaque type. The current projection drops the hidden dependency and lists declarations separately. `C/inspection/settings.rs` lines 389–410 and 468–475 cannot establish the association. The explicit stop and separate projection review address the preparation risk.
2. **Open for full freeze.** Lines 2794–2798, 2852 and 2897 separate runtime refusal from measured acceptance bounds and require publication tests through cold analysis and refresh. The unavailable state and caller behavior remain proposals. `C/mod.rs` lines 71–74 and `C/refresh.rs` lines 120–150 confirm the missing failure channel. The seven named conditional paths already have historical pairs in `T/materialize.py`. Reconcile the final tree after interface review.
3. **Resolved for planning.** Lines 2848–2849 and 2857–2859 isolate datastore kind, cross-store access, subtree audiences, nested visibility and adjacent eligible and ineligible occurrences. The eight-test limit remains intact.
4. **Resolved for planning.** Lines 2822, 2851 and 2895 distinguish submission order from sorted traversal. The App and Zed layouts place the consumer on opposite sides of Topic while preserving namespace-path validity.
5. **Resolved for planning.** Lines 2786, 2826–2840 and 2885–2889 distinguish predictions from executions and specify ordered frames, per-test ownership, selector checks and a six-receipt comparison beyond existing parity. Exact field schemas and expected bytes still require independent review before import.
6. **Changes omission resolved for planning.** Lines 2853 and 2877 exercise the separate path at `C/inspection.rs` lines 579–585 and `C/refresh.rs` lines 154–177, including grant reductions and parse reuse.

Line 2820 correctly limits preparation to discriminating inputs, predictions and gap records outside the worktrees. Stop before the full inventory. Lines 2865 and 2906 preserve the subsequent approval gates. No edits, builds, tests, gates or cleanup ran during this review.

## Coordinator readiness assessment · 2026-12-23

**Not ready for validator implementation.** The current specification and guard acceptance stands. The implementation plan preserves ownership, syntax, ordinary diagnostic order, provenance, determinism and proof boundaries. The eight proposed staged test IDs and the projected guard counts depend on the final interface decisions. The selection-aware association and refusal behavior remain open. No shipping, Studio, CLI, MCP, site or SQL change is authorized.

The next decision concerns limited preparation under line 2820. Prepare only inputs, independent predictions and documented gaps for the two opaque contrasts and internal refusal cases if authorized. Return those results before completing an inventory. Require separate decisions on the scoped projection and publication behavior, then reconcile the file tree, estimates and all count and pin changes. No execution credit follows from these predictions.

## K2 public opaque column identity · independent plan review

Draft at lines 2911–2970, SHA-256 `3ec87fcbc42cbaa4d22f1e795efcf97a02998ff0389d30a8e7ae6f802f0e5bb9`.

## Verdict

Sound with fixes for an author decision on the common row, with the Changes disclosure rule unresolved and implementation still blocked.

## Findings

1. **Major — Changes can disclose a hidden forwarding route.** Plan 2940 requires route evidence authorized across both revisions. `C/refresh/impact.rs` lines 205–213 rejects an ID missing from either revision. Keep both types public in V and a public namespace facade in B. Let the hidden key use `B::Keys::HoldKey` in one catalog and `V::HoldKey` in another. Remove the facade in both and switch both keys directly to `V::TwinKey`. Applying the two-revision ID test to every hop suppresses the changed row only for the former. That identifies the hidden route through row presence, comparison and price. Require the source and both disclosed endpoints to pass both revisions. Validate each actual exposure chain in its own revision under the complete grant intersection, without re-resolving or displaying it. Pin both directions of this contrast, including a narrowed facade. Stop for disposition if the comparison contract requires a different interpretation. See 04 lines 144, 209, 1201–1205 and 1219, and `C/routes.rs` lines 278–298.

2. **Major — The proposed suffix has two insertion points.** Plan 2927, 2935 and 2940–2946 place value rows after ordinary dependencies. `C/inspection/operations/changes.rs` lines 293–321 and 395–404 append paired references after `Delta::project` has already produced the value rows. A changed identity with one independent stable reference therefore has an ambiguous prefix at the budget cut. Specify that pairing temporarily separates the value suffix, clears it on stale input and restores it after all permitted paired references on a valid pair. Pin both row orders and a cut between them through actual `Pair::project`. Preserve the existing stale-resident exception for independent anchors.

3. **Minor — Derived selection controls need positive and negative expectations.** Plan 2934 and 2946 distinguish selection by source from visibility of external endpoints. `Access::selected` checks lexical descendants only, while `references::record_link` records a Pick mask separately (`C/inspection/access.rs` lines 360–370 and `C/references.rs` lines 406–438). Specify one selected column or containing schema with an external public type, one selected return or alias alone and a combined selection. Require one value in the first and combined cases, none or extra column-derived marker in the second, and identical permitted ordinary dependencies across matched forms. Include a real unrelated binding namespace for the entitled hidden-versus-absent control. The prepared single-file Public probes never reach lookup (`C/routes.rs` lines 660–665).

4. **Minor — Make unequal-length substitutions required before acceptance.** Plan 2968 leaves this optional. Equal-length owner substitutions cannot detect hidden offset or length effects in sorting, clipping or comparisons. Vary the hidden name before a later public declaration and compare complete restricted results and cuts. Preserve actual moved sites for entitled viewers. See 04 lines 1203 and 1220–1222.

## Missed or underexplored

- The planned 61 pairs, 85 other paths, 298 negative controls, 454 Rust paths and 838 source paths reconcile arithmetically with 2881–2883 and the listed tree. `T/materialize.py` lines 290 and 353–359 and `tools/ci/check_m10.py` lines 29–32 support the classification. They remain estimates pending final bytes.
- The prepared packet contains five revisions, no matched plain case and no executable rows. It supplies no measured price or grant evidence. Keep the existing dependency sequence control and private Id fixture intact (`C/view_tests.rs` lines 345–398 and `C/m10_tests/projections.rs` lines 48–77). No tests or gates ran during this read-only review.

## Path options

### A — Common dependency with explicit comparison rules (recommended)

- Reuses both existing pricing paths and preserves structural identity. Requires author acceptance of lost plain-column provenance, restriction and reference-only impacts, plus the fixes above. Keep the independent refusal blocker at 2794–2798.

### B — Keep the projection decision open

- Preserves current direct-type output and avoids approving an ambiguous comparison. The permitted association remains blocked. A dedicated vector still needs equivalent normalization and comparison rules.

## Questions for you

- Do you accept the plain-column transformation and its documented impact and budget effects under option A?
- May authorization for an undisclosed forwarding hop be checked in the revision where it is used, while every disclosed identity must pass both revisions under the complete grant intersection?

## Delta verification

Verified plan lines 2911–2983 at SHA-256 `e5de8554c635056c7f33b45c71d6d6ac5b9991837c13adca5bf161350318dade`.

1. **Forwarding route disclosure — addressed for author decision.** Lines 2945–2951 separate both-revision identity checks from authorization of undisclosed hops where used. The removal, narrowing, reverse and invalid controls distinguish the proposed reading of 04 line 1219.
2. **Paired suffix ordering — resolved in design.** Lines 2955–2957 specify detachment, stale handling, restoration after paired references and exact budget cuts.
3. **Derived selections and probes — resolved in design.** Lines 2939–2941 pin one, zero and one value rows and distinguish authority-first denial from actual lookup in Reader.
4. **Unequal-length substitutions — resolved in design.** Line 2981 makes both directions mandatory and preserves entitled site movement.

**Ready for the two author choices at 2924–2925.** Implementation and full case freeze remain blocked by those choices, the separate refusal contract and the outstanding review and authorization steps. No tests or gates ran during this read-only check.

## K2 internal publication refusal · independent plan review

Draft at lines 2999–3073, SHA-256 `d289c203ddc8979ff9d99eafd57c00e4d63f58af45ec437215369a68ee097dd4`.

## Verdict

Sound with fixes for author choice at lines 3012–3013, with implementation and full oracle approval still blocked.

## Findings

1. **[Major] The proposed migration misses three readers.** `crates/faro_engine/src/ide/workspace.rs:603–634` returns `Result<Status, LoadError>` and installs the analysis unconditionally. `C/m10_tests/driver/claims.rs:2136–2148` and `C/operational/projections.rs:371–390` read `stage` and `issues` directly. Lines 3048–3055 would leave all three uncompilable. Include the two language-only readers and explicitly scope the test-only workspace adapter, preserving its withdrawal behavior. The latter is indexed at `tools/m10/inputs/index.json:1930–1931`. The other two already have allowances at `tools/ci/check_m10.py:35,207`. With these changes alone, project 76 pairs, 85 other paths and 328 negative controls. Reconcile the technology fingerprints at `T/technology.py:74,241,365` and all final pins.
2. **[Major] The automatic mutation fault has no identified operand.** Lines 3059–3067 require a real injected disagreement. `C/inspection/operations.rs:492–510`, `C/m10_tests/driver/mutants.rs:1350–1378` and `C/operational/overrides.rs:582–615` restrict admission to exact revisions. The registered `held` control at `tools/m10/expected/operations/f.json:20717–20727` has no FK. The five external revisions cannot replace it. Identify a checked indexing operand genuinely visited on those pinned inputs or separately review a narrowly scoped test fixture and admission path. Exercise both applications, including a refusal after the first trial succeeds. Preserve all ordinary revision checks and the ban on injecting return values.
3. **[Major] Atomic publication needs a concrete borrowing and capture design.** `C/m10_tests/driver.rs:269–311,401–428` passes an owned `Assessment` borrowing each analysis to an observer, drops scratch and borrows a temporary on repeat. A later refusal cannot undo callbacks. `driver/records.rs:190–233,1032–1117` also depends on phase order. Keep the four analyses alive in named locals through the final decision, retain their borrowed assessments locally and deliver observations in order only then. Stage journal writes privately, including children and replays. Test a late repeat refusal after earlier successful phases, with zero callbacks and no published records. Preserve ordinary error and budget behavior.
4. **[Minor] The fault tests need reachable entry points.** The proposed tests live under `C/binding/k2/tests`, while `C/m10_tests.rs:2`, `C/m10_tests/driver.rs:342–349`, `C/m10d_tests.rs:9` and `C/m10d_tests/records.rs:283–292` hide the driver or lexical constructor from that sibling. Specify narrow test-only wrappers in the owning modules, including any needed parent module change. Keep the eight existing test IDs and account for each added path.
5. **[Minor] Mixed failures need an explicit discriminator.** Lines 3022–3025 and 3065 establish the intended priority, but a scalar denial alone stops before confirmation. Pair an eligible FK discrepancy with an independent Static cycle and separately pair an indexing fault with a different Binding error. Assert the injected hit, exact ordered ordinary diagnostics and absence of publication. Mutate the observation after ordinary cycle collection so the injection cannot manufacture or remove the cycle at `C/core/edges.rs:428–437` and `C/core.rs:237–264`.

## Missed or underexplored

- The proposed authorization order is defensible under 04 lines 1205–1209. Pin denied scope plus zero `max_states`, authorized absent lookup plus zero `max_states`, and empty assessment lists separately across checked, invalid and unavailable inputs. `C/inspection.rs:314–325,532–550` currently orders real lookup before option rejection. Preserve that order on checked inputs.
- Explicitly document the new reachable error and the meaning of successful loading on `analyze`, `refresh`, `inspect` and `assess`. The current comments at `C/mod.rs:71,114–116`, `C/refresh.rs:114–120` and `C/inspection.rs:220–224` do not cover refusal. Preserve the pinned doctest.
- The external packet contains 152 reserved rows and eight fault descriptions, with no executable expectations or observed runs. This was a read-only review. No builds, gates or fault executions were run.

## Path options

### A — Unavailable analysis with fixed request refusal (recommended)

- Preserves construction signatures, consuming refresh, load failures and repeat inspection. Requires explicit handling in every compound operation and documentation that `Ok` reports loading only. Resolve the findings before freezing the tree.

### B — Immediate construction refusal

- Makes unavailability explicit at construction and prevents a refused handle from entering comparisons. Requires a separate API and migration review, including the function pointer at `C/m10c_tests.rs:48`, and replacement of repeat-handle observations.

## Questions for you

- Do you accept option A, including authority-first denial, the unavailable-only option precedence, cold recovery and withdrawal of the complete dependent result on internal refusal? This choice would settle the staged contract for planning only.

## Delta verdict

All five findings and both contract notes are resolved for design in lines 2999–3103, SHA-256 `aa126c3a6701668d56ea4fdd4644f569ad597926c8a83ba57b19c6297be2d974`. Ready for author disposition of options A and B. Full oracle approval and implementation remain blocked.

## Resolved

1. **Reader migration.** Lines 3035 and 3068–3075 cover both omitted evidence readers and the test-only workspace adapter. The projected 76 pairs, 85 other paths and 328 negative controls agree with `tools/m10/inputs/index.json:1930–1931` and `tools/ci/check_m10.py:35,207,230`.
2. **Mutation reachability.** Lines 3083–3085 identify actual `enforces` operands in `tools/m10/expected/operations/f.json:20769–20786` and distinguish both applications at `C/inspection/operations.rs:661–672`. The design preserves pinned admission and requires a real checked join at `C/binding.rs:258–316`.
3. **Atomic capture.** Lines 3053–3059 and 3086 retain live analysis owners, defer callbacks and isolate journals through pricing and repeat. The late-failure control uses the registered empty lift at `C/m10_tests/driver/cases.rs:1725–1730,2775` and the written spread at `f.json:19800–19803`.
4. **Test access.** Lines 3068–3071 and 3081 specify narrow forwarding functions through the private module boundaries identified in the initial review.
5. **Mixed failures.** Line 3089 isolates the existing cycle and missing-premise controls at `C/m10_tests/contrasts.rs:451–457` and `C/binding_tests.rs:326–332`. It requires an actual fault hit, unchanged diagnostics and refusal after removing the independent error.
6. **Contract notes.** Lines 3033 and 3037–3051 preserve the doctest, load variants, authorization order and empty-focus semantics against `C/inspection.rs:314–325,532–550` and `C/evidence.rs:602–605`.

## Still open

The author must select the staged contract. Before freeze, verify that the final index really visits each pinned operand or stop under line 3083. Reconcile all final paths, fingerprints, controls and oracle bytes separately. This read-only review ran no builds, gates or fault executions.

## K2 combined inventory · 2026-12-23

**Accepted for planning only.** The staged contract was selected at plan lines 3105–3111. The author subsequently accepted the 78-path inventory at 3113 onward. Mixed run `M10g-Q1-K2-inventory01` used High preparation, independent High specification audit and a same-reviewer check of the two clarifications. The audit covered the combined inventory and reused the completed design reviews.

The auditor reproduced the applied ten-file transaction, normalized 829-file pin, 447 Rust files, current hashes, classifications, line counts, dialect counts and nine revision identities. Four additional readers require explicit Language handling. Only `proof_evidence/corrections.rs` adds a historical pair. The revised 77 pairs and 85 other reviewed paths imply 330 negative controls including six role substitutions. These are prospective requirements. The live guards remain unchanged.

Both notes were resolved in the inventory at lines 43 and 57. In replay `app.faro`, the path `Topic::Pending` occupies [281,295) and the entire spread [278,295). In `operational/mutation.rs:447–456` the held join can target cold analysis only. Lift at `core.rs:274–292` reruns validation without binding and the held fixtures have no eligible FK. Keep the separate lifted branch limitation in the plan. The 152 reserved rows include 32 fault rows, with zero executable rows or observed hits. The freeze order remains undecided.

The retained external packet is identified by the following SHA-256 values. Its input anchors refer to the unchanged 3,111-line plan and 1,603-line review prefixes before this decision.

| Record | SHA-256 |
|---|---|
| `inventory/paths.json` | `a19157a01c936ad0ac919d3b9f90529161773b0e72b9ac481979876741be0479` |
| `inventory/inventory.md` | `baef3b7830c94a10e52aa420b27ea00299054efbe5967449e864e1eebbf5b8e0` |

## K2 sequencing proposal · 2026-12-23

Independent High plan critique of lines 3129–3141 at SHA-256 `0a9e5ae46742af006a4d65bc487b2c395760fa145bb9c09f4a76d792edcf19ae`. The timing change awaits author disposition. The accepted inventory and all authorization boundaries remain in force.

## Verdict

Sound for the sequencing decision only. Lines 3132–3139 preserve independent expectations before code and require observed fault hits before evidence can count.

## Findings

No blocking or nonblocking findings in lines 3129–3141.

- **Independence.** Lines 3134–3135 retain the reviewed pre-code freeze at 2820–2840 and 2865. Binding the final source pin to the frozen oracle externally avoids self-reference under `tools/ci/m10/portable.py:139–155`.
- **Detection.** `core/edges.rs:428–437` collects ordinary cycles before the proposed comparison fault. An unchanged `E_SCHEMA_FK_CYCLE` alone cannot distinguish a missed injection. Line 3136 requires the actual hit, the control and the discrepancy. Lines 3137–3139 reject failed attempts before sealing and again at admission, preserving the six-run join at 2887–2889.
- **Scope.** Line 3141 correctly separates cold analysis from lifted revalidation at `operational/mutation.rs:447–456` and `core.rs:274–292`. Neither hit substitutes for the other. The proposal grants no execution or acceptance.

## Missed or underexplored

- No additional sequencing gap. A changed imported `tools/ci/m10/k2_cases.py` falls under both retry rules at 3139 because `portable.py:139–145` includes `tools/ci` in the source pin. Repeat the freeze and both final reviews in that case.

## Path options

### A — Adopt the proposed timing change (recommended)

- Preserves independent predictions and rejects unobserved cases. An unreachable operand discovered during execution costs a new review and complete sweep.

### B — Retain the current block

- Preserves the existing decisions unchanged. Lines 2865 and 3111 leave no route to observing candidate-only hits before the pre-code freeze without another separately reviewed change.

## Questions for you

- None for this timing decision. Keep the coverage disposition at 3141 separate and unresolved before freeze.

## K2 direct lifted mutation control · 2026-12-23

Independent High plan critique of the initial lines 3150–3165 at SHA-256 `381a0f2c55c28db9485889c80624bf2fc09de43c40d93d363dfedf1135740247`. The same reviewer checked the revision at lines 3150–3169 at SHA-256 `1794a67b008738c619f7bd75136cb6c5d7de9f3f6cbda55cd7263664d5c4c08d`. The author requested direct coverage. The proposed admission and inventory extension await adoption.

## Verdict
Sound with fixes. The proposed isolated admission can reach the real after-side lift while preserving all 19 existing IDs and their pins.

## Findings
1. **[Minor] Distinguish the admission denials at lines 3159–3163.** `operational/overrides.rs:590–608` checks request context before ID lookup. With no permit, the new ID and Sensitivity request fail with `Context` before unknown-ID denial. Also submit that ID with the ordinary Mutation, All and empty-lift defaults to require `Revision` from lookup. With a permit, cross to `variant.lift` while keeping the extended triple and identical request, then separately submit the original valid triple to rule out fallback. For context mismatch alone use a same-byte Scratch copy at `catalog/snapshot.rs:232–236,351–356`. Require unchanged digest, changed origin, `Revision` and zero binds or hits. A swapped triple alone cannot establish context enforcement.
2. **[Minor] Reconcile helper placement at lines 3068 and 3161.** Line 3068 places conversions in `C/mod.rs` and reserves little space in the 992-line `operational/mutation.rs`. Put the shared candidate-visible rejection conversion in the already listed `C/mod.rs` under test configuration, or explicitly supersede that placement and account for the helper. Preserve `INVALID` for ordinary manual rejections and the fixed unavailable error only for `Refused`.
3. **[Minor] Define the observation window at line 3161.** Complete first-spec reconstruction and original admission before measuring the extended proposal. `tools/m10/rust/fixtures.rs:8–19` performs external fixture preparation. `driver/mutants.rs:1255–1280` assesses and publishes after successful authorization. Measure each direct call separately through rejection conversion or tuple disposal. Require zero solver attempts, starts, compiles and explorations. Keep actual journal and callback assertions on the existing driver controls, since `Proposal::authorize` itself accepts neither sink.

## Missed or underexplored
- The 19 registered IDs resolve to 25 distinct revisions represented in `tools/m10/expected/operations/f.json`. None supplies an FK. The held inputs each have 623 bytes including LF and differ only at byte 381. The owner input has 294 bytes and a 12-byte namespace prefix. Its member at [244,287) maps to [855,898), the full member span used at `core/edges.rs:168–184`. It satisfies the exception in 04 line 144.
- `operational/mutation.rs:447–477` resolves `nc` before the lift. `C/mod.rs:97–100` installs the selected set only on success. Record the attempted after-side selection before the fault and require an empty installed set on refusal. Verify the before lift succeeded and the after cold check completed. A missing after-side selection cannot establish the intended hit.
- The accepted inventory has 78 distinct paths and excludes `overrides.rs`. Its existing allowance and technology entry support the projected 79 paths, 70 modifications and nine additions. Final matched lines, pins, observations and sizes remain subject to independent review. Static inspection establishes no hits.

## Path options
### A — Isolated permit with explicit denial controls (recommended)
- Keep the proposed managed recipe, private permit, fixed helper and shared authorization body. Apply the distinctions above. Preserve the separate cold, direct-lift and publication controls, the independent freeze and the six-run admission requirements.

### B — Private fixed admission wrapper
- Keep the ordinary proposal constructors unchanged and route them and one fixed test helper through a shared private authorization body. This avoids a permit field but changes the exact entry point under observation. It would require separate approval against the direct-branch requirement.

## Questions for you
- None beyond explicit adoption and revised inventory review. No fixture preparation, implementation or execution follows from this review.

## Delta verdict

Sound for author decision. The revised lines 3150–3169 match the supplied digest and resolve all three findings. Lines 3161–3165 separate setup from measurement, distinguish attempted from installed lifts, place the shared conversion in `C/mod.rs` and independently test context, lookup and permit denials.

The one-file extension is supported. `C/operational/overrides.rs` is absent from the accepted 78 paths and already covered by the existing guards. The revised projection is 79 paths, 70 modifications and nine additions. No blocker remains for the author decision. Revised inventory review and independent freeze remain separate. Static review establishes no execution hits.

## K2 validator acceptance · 2026-12-28

**Replaced on 29 December 2026.** See the [next acceptance](#k2-validator-acceptance--2026-12-29). This section stays as history.

**Accepted by the user with the limits below.** Exact words: "yes, I accept the K2 result with these limits". This supersedes the earlier statements in this file, the joint plan and the trackers that K2 is partial, that its assigned runs are deferred or that its acceptance is open. Earlier entries stay as history.

| Accepted item | SHA-256 |
|---|---|
| Source pin over 839 files | `210920f1b85d480c818266762f3931148fadcc339fc3da31f7e2998733e2a0e6` |
| freeze09 archive | `61f75a5eb6cba918095ff5983ddeb2ed6d4e76bf1bf626e07265e3f3e8cdd083` |
| Binding record with both reviews | `6ff661dfbe520a1bc4ac4a4cba800d0be74b048a058fff4dc94e6e941ed860d2` |
| Evidence archive `official01.tar.zst` | `9bd97321e9e26199f929e8b9157c323b5a1c75e5a9905c711d28bff25de7b028` |

The custodian keeps the evidence, notes, audit and acceptance record locally at `~/.local/share/faro/M10g-Q1-K2/sessions-20261227/` (`official01`, `official01-notes`, `final02`, `accept01`).

### Evidence

- **Reviews before the runs:** one engineering review and one review of plan against code, both GO on exactly this pin.
- **Six assigned runs and their join passed at the first attempt:** local with a solver, local without, two macOS workers and two Linux workers. Each covered 1,610 cases and reached all 180 planned faults.
- **Repeatability:** the three macOS runs with a solver agree, and so do the two Linux runs. macOS and Linux differ in exactly the 65 known cases.
- **Tests:** 290 default and 1,599 staged tests listed, run and passed, with and without a solver. The plan text still says 1,589 staged tests. The user accepted 1,599. Line coverage is 90.62% shipping and 93.68% staged.
- **Required cases:** evidence for 637 of 637. The repository gates run for this version all passed.
- **Independent audit after the runs:** evidence complete, no blocking finding.

### Limits accepted with the result

1. The runs show that the program meets the frozen values every time. They do not show that those values are right.
2. The 1,956 baseline cases are predictions. They were not recorded.
3. Four checks in `paths::replay` have no event, so K2 cannot fully check them.
4. No Linux run without a solver and no run on a real x86 machine. The Linux workers ran in x86 containers on an ARM Mac.
5. The other 1,014 cases get no credit.
6. `make verify-determinism` downloads packages and uses a container image without a fixed version. The six runs are not affected: they use a pinned image without network.
7. The staged speed check ran on a busy machine. Its slowest gated p95 was 76 ms against a limit of 200 ms. Do not use these times as a reference.
8. The runs used isolated copies without 16 local `.claude` files of the sibling Studio checkout. No test uses their content for a verdict. The Studio baseline guard is unchanged and still stops on them.

### Still closed

- Site clearance, Q1a, activation, a new freeze and any commit each need separate permission. K2 acceptance is no Q1a clearance (plan line 2747).
- Any edit to the 839 files leaves the accepted version. It then needs both reviews and the complete round again.
- The accepted version is not committed. The Git index holds older K2 versions and must not be committed as it is.

### Changes after the acceptance

A later review by a different model led to fixes for nine medium and three low issues. They changed nine of the 839 files, so the working tree no longer holds the accepted version. The source pin in `tools/ci/m10/portable.py` identifies the new version. The user decided on 28 December 2026 to keep it. Both final reviews are GO on exactly pin `7181ae270a590d6b939e5064a6411b5773561c960664b5d8abab3cb3452338de`, and the binding record is `bba000f5134ae7c63d350f9292b2b2c2a72c718df874988d75a90cf14476f7c5` (`final03`). It has no acceptance and no official runs. The custodian keeps the accepted source as `accepted-source.tar.zst` beside the other evidence.

- **Failed joins in `binding/k2.rs` and `binding/k2/written.rs`:** a failed settings join on a private key invented a privacy error. A failed join of a setting, a set or a column also hid real errors which the other facts prove. All of them need an internal fault. No valid input is known to cause one, and no frozen case expects the wrong result.
- **Assigned runs:** both readers now refuse a folder whose path is not canonical. The K2 tests no longer need Unix imports to compile.
- **Doctest:** the `Assessment` example is back at its pinned line 97.

#### Known limits of this version

The user decided on 28 December 2026 to leave the first limit as it is. The final reviews require no fix for any of them before the official runs. Consider all of them at the next edit of these files, which needs both final reviews and the complete round again.

1. **A privacy error can come one step late.** With a private target `{ [...Missing] other: OrderKey  hold_id: HoldKey }` and a public FK to `hold_id`, only `E_UNRESOLVED_SYMBOL` is reported. `E_PRIVATE_IN_PUBLIC_SIGNATURE` follows once `Missing` is fixed, although `hold_id` cannot be the key in either case. With a pending spread it can come at `Preflight` instead of `Binding`, or not at all if the selector fails. The program is never accepted. The accepted version does the same. Plan line 2703 lets a proven disqualifier win, while line 121 of the measurement plan (`accounting01`) skips unavailable dependent tests. Check the measured work of the frozen cases before changing this in `target_keys` and `key_column` of `binding/k2.rs`.
2. **An index which stops early can still report a false privacy error.** This needs a broken engine invariant. No input is known to cause it.
3. **Some refusals have no test**, such as a failed key column which is not an FK. The first check in `classify` can no longer be true.
4. **The wrong letter case in the output path stops an official round late.** Use the exact spelling.
5. **Some runner checks have no control of their own:** a wrong donor or stage number, the 65,536-byte border and two steps of the join.

#### New Linux image, 28 December 2026

A Docker cleanup removed the pinned Linux image `sha256:4ae73b8a…` before the official runs of this version. It was built locally and no copy existed. The user allowed a rebuild and the change of the pins.

- **Investigation** (required by `m10a-implementation.review.md` for a different build): the recipe, the base image and the Z3 package have the recorded hashes. `rustc`, `cargo`, `python3`, `z3` and `rustup` in the new image have the pinned hashes. Two builds in a row also gave two image IDs. They differ only in the content of `var/log/dpkg.log` and in file times. The lost image can no longer be compared directly. The K2 test program built in it on the same day equals the one built in the new image byte for byte.
- **Changed pins:** `linux` in `tools/m10/toolchains.json` is now `sha256:b944c9224ff1c366eedbe7a5989836075f1792b28bfa296f84ff54f0c21a3b4c`. `TOOL_PIN` and `SOURCE_PIN` in `tools/ci/m10/portable.py` and `REGISTRY_PIN` in `tools/ci/check_m10.py` follow from it. The source pin is now `175e5f2afad1db52c87016bab1ce9c5daa327d6006f5bacd9e81139a10184531`. Nothing else in the 839 files changed. Plan line 2881 asks to keep the registry identical. Its other 31 entries are identical, and the user allowed this change by name under plan line 430 ("Rebaseline identities explicitly before any permitted change").
- **Failed first attempt:** version `e342d583…` (commit `bfe60b3`) lacked the new `REGISTRY_PIN`. Both final reviews missed it. The official round `official04` stopped at the start of the six runs with `registry pin`. Nothing of it counts. In an isolated copy of the corrected version the complete M10 program passes with and without the solver, and the ordinary macOS and Linux workers match.
- **Reviews:** no earlier GO or binding record covers this version. Both final reviews were repeated and are GO on the new source pin. The new binding record is `e553f56471fbcfb2a3226f87ff2f068e3e5e5a2f59ebfd1f0188a0def2f02024` (`pin02`). Its official runs and its [acceptance](#k2-validator-acceptance--2026-12-29) followed on 29 December 2026.
- **Earlier evidence keeps the old image ID.** Do not rewrite it. The Linux runs of older versions, including the accepted `210920f1…`, cannot be repeated unchanged.
- **Backup:** the custodian keeps a saved copy of the new image as `image01/save/faro-m10-linux.tar`, SHA-256 `aefddf4bb870e78844401073ffd63f2cfb320c220fa61abb43d2ae920b9def7e`. It was loaded back with the same ID.
- **Outdated above:** version `7181ae27…` was committed on local `main` as `7612889`. That commit has the old image pin. The version with all new pins is the commit after `bfe60b3`. The warnings about an uncommitted version and an old Git index no longer apply.

## K2 validator acceptance · 2026-12-29

**Historical result.** The [2027-01-01 acceptance](#k2-validator-acceptance--2027-01-01) supersedes this version. The inventory, guard behavior and measurements below describe `official05`.

**Accepted by the user with the limits below.** Asked "Do you accept the K2 result with these limits?", the user answered: "yes, go ahead and create a prompt for a next session". This version replaces `210920f1…` as the accepted one. It adds the fixes and the new Linux image described above.

| Accepted item | SHA-256 |
|---|---|
| Source pin over 839 files, commit `40f4eb9` | `175e5f2afad1db52c87016bab1ce9c5daa327d6006f5bacd9e81139a10184531` |
| freeze09 archive | `61f75a5eb6cba918095ff5983ddeb2ed6d4e76bf1bf626e07265e3f3e8cdd083` |
| Binding record with both reviews | `e553f56471fbcfb2a3226f87ff2f068e3e5e5a2f59ebfd1f0188a0def2f02024` |
| Evidence archive `official05.tar.zst` | `820d9f442efafd21c6e09f151bcab3e33486a2086c6c3b6e0ae071e0ce34336d` |

The custodian keeps the evidence, notes, audit, reviews and acceptance record (`official05`, `official05-notes`, `pin02`, `accept02`).

### Evidence for this version

- **Reviews before the runs:** one engineering review and one review of plan against code, both GO on exactly this pin.
- **Six assigned runs and their join passed:** local with a solver, local without, two macOS workers and two Linux workers. Each covered 1,610 cases and reached all 180 planned faults.
- **Repeatability:** the three macOS runs with a solver agree, and so do the two Linux runs. macOS and Linux differ in exactly the 65 known cases. All 9,660 results equal the frozen values.
- **Tests:** 290 default and 1,599 staged tests listed, run and passed, with and without a solver. Line coverage is 90.62% shipping and 93.69% staged.
- **Required cases:** evidence for 637 of 637. All other checks of the round passed.
- **Independent audit after the runs:** evidence complete, no blocking finding.
- **Earlier attempts:** three attempts stopped before the six runs could finish and count for nothing. The reasons were a temporary path that was too long for one test, the lost Linux image and the missing `REGISTRY_PIN`.

### Limits accepted with this version

1. The runs show that the program meets the frozen values every time. They do not show that those values are right.
2. The 1,956 baseline cases are predictions. They were not recorded.
3. Four checks in `paths::replay` have no event, so K2 cannot fully check them.
4. No Linux run without a solver and no run on a real x86 machine.
5. The other 1,014 cases get no credit.
6. `make verify-determinism` downloads packages and uses a container image without a fixed version, so this step cannot be repeated exactly. The six runs are not affected.
7. The speed checks ran on a quiet but not idle machine. All are within their limits. The slowest gated p95 was 274 ms against a limit of 300 ms.
8. The runs used isolated copies without 16 local `.claude` files and two untracked skill entries of the sibling Studio checkout. The Studio baseline guard is unchanged and still stops on them.
9. The [known limits](#known-limits-of-this-version) of the fixed version still apply.

### Closed after this acceptance

- Site clearance, Q1a, activation, a new freeze and a push each need separate permission. K2 acceptance is no Q1a clearance (plan line 2747).
- Any edit to the 839 files leaves the accepted version. It then needs both reviews and the complete round again. This document and the roadmap are not among them.

## K2 validator acceptance · 2027-01-01

**The user accepted the `site41` K2 validator result only, with the limits below.** This replaces the [2026-12-29 result](#k2-validator-acceptance--2026-12-29). The official round paired Faro `b9696ee` with Studio `4b99861`.

The [Studio guard](../../tools/ci/m10/studio_guard.py) checks the reviewed agent files and link targets against Git and disk. The isolated pair contained all 985 Faro and 580 Studio entries from the two commits. Local Studio settings stayed outside the copies. The guard change brought the [source inventory](../../tools/ci/m10/portable.py) to 840 files. The frozen cases stayed unchanged.

| Accepted item | SHA-256 |
|---|---|
| Source pin over 840 files | `d501905138009adbc27d903fcb7f2130460b5c2745d4975052579328b9580a39` |
| freeze09 archive | `61f75a5eb6cba918095ff5983ddeb2ed6d4e76bf1bf626e07265e3f3e8cdd083` |
| Runner manifest | `a39651c41132961efaca66c3cdbfbb8da3d1cbdc72cbb4139273859be71a9e61` |
| Review binding | `901a066f07b19c2efe2e877b250a5d12b0c5365d70e9103b0256b487eff66d55` |
| Six-run join file | `764fc4e4297e9bd68025ada47140e37bde1fb3e7b60eb5fbd8be0b247286b91b` |
| Evidence archive `site41.tar.zst` | `99924be05c189c776488f45765597607476ef5019f84dd5b0ae7414965046877` |
| Archive manifest `site41.json` | `9946fc63d1398c5c68bab44189ec4b20c3ef0c4ee0c7028344cd029c6f5964bc` |

The custodian retains the original round (`site41`), independent audits, archive and cleanup record (`site42`), and the owner’s decision (`site43`).

### Evidence from site41

- Engineering and plan reviewers both gave GO on the same source and case archive. All 34 gates passed in this round. Earlier attempts contributed no results.
- Six runs covered 1,610 cases each and hit all 180 planned faults per run. The two local runs exercised both solver modes. Two macOS and two Linux workers ran with Z3. All 9,660 frames matched their platform and solver references. The 65 known cross-platform differences recurred.
- Both solver modes passed 290 default and 1,599 staged tests. Line coverage reached 90.62% for shipping code and 93.69% for staged code. All timing checks passed. The highest shipping proof p95 was 196.25 ms against 300 ms.
- Two independent audits checked the gate evidence and the six runs, including 38,990 receipt entries and evidence for all 637 scheduled cases. Neither found a blocking issue.

### Limits and scope of site41

- Agreement with frozen values leaves their correctness open. The 1,956 predictions remain unrecorded. The 1,014 pending cases receive no credit. Four checks in `paths::replay` still lack events. The [known validator limits](#known-limits-of-this-version) remain relevant.
- Linux ran under x86 emulation with Z3 only. The six-run image was pinned and offline. The separate `verify-determinism` check depends on a moving image and network packages. Local solver absence was checked through the search path and mode checks without a separate OS error transcript. The auditors checked recorded hashes for temporary worker binaries.
- Historical replay reproduced the 0.5× cost miss and failures in 2A and 2B. Human review and timing remain pending. Trials 2C and 2D remain provisional. Varying load limits timing comparisons, and disk samples cannot establish peak use.
- Any edit to the 840 pinned inputs requires both final reviews and a complete new official round. This review and the three roadmap documents sit outside that inventory.
- Site clearance remains open and Q1a stays blocked. This decision authorizes no SQL work, migration, baseline recording, freeze, import, reproduction, activation or release. See the [joint plan](m10-standard-library-migration.plan.md) at lines 2392–2397 and 2747.

# M9i scoped inspection and refresh · 2026-12-18

**M9i and M9 complete.** Both independent reviewers cleared the authorized third round. T1–T16, all eight discriminators, G, R and the separate Studio check passed on the [reviewed implementation](#final-reviewed-inputs). Shipping remains v0.2. No M10 work, cutover, host changes, proposal writes or proof reuse.

## Inputs and boundaries

Faro main `58e5e56a6ec8f09c69d6c5cdc4e3114a993690aa` contained M9h. Its [88 reviewed paths](m9h-implementation.review.md#final-reviewed-inputs) reproduced `8dd1352635c6bfbb7ce3900ae6c84369c3b6362b576a5537a3d9dc9ce0799320`. Studio main `0e25b7ca9dc123434c3a4007320d56b57352d185` retained its local ignore and orchestration files. The [approved plan](m9-named-attribute-sets.plan.md#m9i--scoped-inspection-refresh-and-handoff), review decisions A4/B3 and A5/B4, [04](../lang/04-faro-v0.3-syntax-spec.md) and [ADR 009](../architecture/decisions/009-semantic-identity-and-edit-ownership.md) govern the additive `m9-stage` feature.

- Candidate inspection borrows the analyzed revision for assessment. It checks probe authority before lookup, projects visible sites and ordered producer chains and reserves summary cost. Shared checked E2/E3 and audited search now feed the staged library. An internal sidecar preserves shipping flow construction. A compile-fail example exercises the lifetime across consuming refresh.
- The resident adapter withdraws the old value before installing a reload. Parse reuse requires exact compatible files. Invalid readable inputs carry diagnostics alone. Cross-root comparisons withhold prior details. Source, authored ownership and verification inputs are separate. Conservative model comparison never enables proof reuse.
- Paired tests keep the older private checks, compare raw results with public views, then compare fresh per-run records. The driver enforces exact listings and rejects missing or unexpected evidence. Standalone Cargo tests do not attest sibling runs. The separate Studio feature-unification check is outside the 2,251.
- Additional files split policy, impact graph, verification identity, diagnostics, evidence and typed comparison helpers. Catalog validation supplies parse hits. The solver supplies version information. The staged benchmark uses the public consumer path.

## Schedule

The original `make m9-check` passed 1,433 tests with 91.82% lines and 2,146 due observations. The only inventory edit is h → i. Before editing, the in-memory byte substitution reproduced the new hash. The driver verified all 240 shared parser observations, 98 authored syntax, 9 isolation, 4 shipping and 13 fault controls plus 150 snapshot, 275 binding, 67 preflight, 193 expansion, 633 destination, 55 hook, 337 context and 72 proof observations. The literal contexts owner remains `static` with Rust listing `r#static`. The two external entries remain separate.

| Input | SHA-256 |
|---|---|
| h | `829c4016ee14f8fef4ec38f58def7016a8c1b774a1d1093f56b72efea40b37ba` |
| i | `3db3f0ff45977af4726655bc86eb3323f467b82cc26991fdac28503b5a8cab84` |
| Deadlines | `0c79685d7a1d8d75f1f10dd65cdab6fb99413aa2af1918eb1e9f3d23145defe7` |
| 123 fields | `44dc1c648c331381a26281343dad699af27e412ecc5f190aaf71e4479b7052ce` |

## Independent reviews

Round one covered 83 changed paths at `c82eff6f1e46c803ac64e65715dc8ee7e98a566a8438fc88ec3c89d3e2f41eb3`. Both reviewers required changes. Corrections removed private inferred edges and global enforcement signals from narrow views, normalized hidden prefixes and unknown hooks, scoped invalid producers and suppressed cross-root comparisons. They restored generated chains, eliminated duplicate concurrency rows, marked premise prose for review, normalized empty generator parentheses, preserved impact joins and included changed peer availability. Version checks now distinguish synthetic and managed revisions and exercise resident reloads. The exact manifest example changes only the message spread. Raw comparators check activation, witnesses, traces, trigger, bounds and provenance, with negative controls for dropped evidence.

Round two reviewed 89 paths at `893d6bdea68d2eef4f10220c81a5b3fd72a33d7aa39f28d8115b1b15debbe0d8`. Both reviewers confirmed the earlier cases and found two related disclosures in `candidate/refresh/impact.rs`. Whole-model membership and revisit flags can reveal a hidden peer when the visible actor changes. Renaming a private port can create a public component change row because the parent comparison includes child tokens. These cases kept discriminator 8 open after round two.

Round three changed only `candidate/refresh.rs`, `candidate/refresh/{impact,model,policy,tests,verification}.rs`, `candidate/inspection/api.rs` and the driver's supplemental listings. The engineering reviewer returned **clear** and the specification auditor returned **met** on the same frozen revision. Both checked the delta against round two. All 30 focused tests passed. Four new supplemental controls run outside the pinned assertion count.

- Restricted comparison now uses the previous audience chain and the current immutable declaration table under the original assessment ceiling. A private peer cannot change a visible membership or revisit flag. Only the directly owned tokens of a declaration can establish an authored change. A private port rename, addition or removal no longer creates a public parent row. Full comparison retains both kinds of change. Narrow comparisons remain explicitly restricted. Absence of a demonstrated change cannot authorize reuse.
- [Differential tests](../../crates/faro_engine/src/candidate/refresh/tests.rs#L746) exercise both directions, peer multiplicity, mixed edits, documentation, public and local scopes, narrowed assessments followed by wider readers, container permissions, exact fit, clipping and insufficient budgets. Visible scalar changes and the authorized lock-to-port-to-component path remain observable.
- [Verification identity](../../crates/faro_engine/src/candidate/refresh/verification.rs#L152) distinguishes a known absent solver from a present solver whose version is unknown. The latter is incomplete. An absent backend cannot compare equal to a versioned backend. Two fresh required SMT queries to the absent backend both returned `UNKNOWN(missing_evidence)` with a solver limitation. This is input comparison only.
- The eight discriminators cover feature and inventory isolation, ambiguous or hidden routes and structural slots, narrowing and defaults, preflight precedence, duplicate and generated producers, local consent, independent evidence and scoped refresh. The final differential tests close the eighth. No assertion was rescheduled.

## Release handoff

The 22 [v0.2 obligations](../lang/04-faro-v0.3-syntax-spec.md#catalog-outcomes) remain attached to their original enforcing entries. Each row below retains every listed entry direction, including repeated obligations. M9i has not assessed the full v0.3 operational matrix. For each entry retain reached, skipped, unreachable or undetermined triggers, active and omitted peers, fault cases and independent unknowns. Keep unassessed entries explicit.

| Catalog | Enforcing entries | Obligations |
|---|---|---|
| ACME | checkout_flow, refund_flow | no_double_charge, no_double_refund, no_unhandled_actor_obligations, order_settlement_conservation |
| ACME | refresh_session_flow | single_commit_per_epoch, compromised_family_revoked_on_replay, no_leaked_breach_obligations |
| ACME | process_telemetry_flow | at_most_one_warehouse_write, RawTelemetry::NoSilentDrop |
| Self | prove_catalog_flow | no_leaked_solver_frames, bounded_solver_depth, solver_stack_conservation |
| Self | mcp_what_if_flow | single_cache_commit_per_digest, cache_conservation, stateless_what_if_isolation |
| Self | mcp_propose_flow | stateless_what_if_isolation |
| Self | approve_proposal_flow, reject_proposal_flow | single_proposal_decision, proposal_decision_conservation |
| IAM | rotate_password_flow | rotation_atomically_revokes_and_queues, at_most_one_rotation_per_stamp, no_leaked_notification |
| IAM | drain_mail_outbox_flow | rotation_atomically_revokes_and_queues |
| Webhook | handle_settlement | at_most_one_settlement, PspSettlementWebhook::NoSilentDrop |

M10 owns the complete matrix, ACME repair, migration and evaluations. M11 owns production scope enforcement, proposal receipts and verified reuse decisions. Preserve the M9b proposal guard, field 823, M9p and M9h controls and the coordinated cutover.

## Driver results by owner

Both public and private records are required for each paired owner. The [registry](../../tools/faro_ref/m9_cases.json) gives each ID, deadline, fixture and expected outcome.

| Owner | Retained | Newly due | Verified |
|---|---:|---:|---:|
| `driver::faults` | 13 | 0 | 13/13 |
| `m9_binding::actors_fixed` | 2 | 0 | 2/2 |
| `m9_binding::actors_parameter` | 1 | 0 | 1/1 |
| `m9_binding::audiences` | 8 | 0 | 8/8 |
| `m9_binding::exports` | 2 | 0 | 2/2 |
| `m9_binding::field_394` | 1 | 0 | 1/1 |
| `m9_binding::field_395` | 1 | 0 | 1/1 |
| `m9_binding::field_396` | 1 | 0 | 1/1 |
| `m9_binding::field_696` | 2 | 0 | 2/2 |
| `m9_binding::field_697` | 2 | 0 | 2/2 |
| `m9_binding::field_698` | 2 | 0 | 2/2 |
| `m9_binding::field_699` | 2 | 0 | 2/2 |
| `m9_binding::field_700` | 2 | 0 | 2/2 |
| `m9_binding::field_701` | 2 | 0 | 2/2 |
| `m9_binding::field_702` | 1 | 0 | 1/1 |
| `m9_binding::field_704` | 2 | 0 | 2/2 |
| `m9_binding::field_705` | 2 | 0 | 2/2 |
| `m9_binding::field_706` | 2 | 0 | 2/2 |
| `m9_binding::field_707` | 2 | 0 | 2/2 |
| `m9_binding::field_708` | 1 | 0 | 1/1 |
| `m9_binding::field_758` | 2 | 0 | 2/2 |
| `m9_binding::field_759` | 2 | 0 | 2/2 |
| `m9_binding::field_760` | 2 | 0 | 2/2 |
| `m9_binding::field_761` | 2 | 0 | 2/2 |
| `m9_binding::field_771` | 2 | 0 | 2/2 |
| `m9_binding::field_772` | 2 | 0 | 2/2 |
| `m9_binding::field_773` | 2 | 0 | 2/2 |
| `m9_binding::field_774` | 2 | 0 | 2/2 |
| `m9_binding::field_775` | 2 | 0 | 2/2 |
| `m9_binding::field_776` | 2 | 0 | 2/2 |
| `m9_binding::field_777` | 1 | 0 | 1/1 |
| `m9_binding::field_787` | 2 | 0 | 2/2 |
| `m9_binding::field_788` | 2 | 0 | 2/2 |
| `m9_binding::field_789` | 2 | 0 | 2/2 |
| `m9_binding::field_790` | 2 | 0 | 2/2 |
| `m9_binding::field_791` | 2 | 0 | 2/2 |
| `m9_binding::field_792` | 2 | 0 | 2/2 |
| `m9_binding::field_793` | 2 | 0 | 2/2 |
| `m9_binding::field_794` | 2 | 0 | 2/2 |
| `m9_binding::field_795` | 2 | 0 | 2/2 |
| `m9_binding::field_796` | 2 | 0 | 2/2 |
| `m9_binding::field_797` | 2 | 0 | 2/2 |
| `m9_binding::field_798` | 1 | 0 | 1/1 |
| `m9_binding::field_799` | 2 | 0 | 2/2 |
| `m9_binding::field_800` | 2 | 0 | 2/2 |
| `m9_binding::field_801` | 1 | 0 | 1/1 |
| `m9_binding::field_802` | 2 | 0 | 2/2 |
| `m9_binding::field_810` | 2 | 0 | 2/2 |
| `m9_binding::field_811` | 2 | 0 | 2/2 |
| `m9_binding::field_812` | 2 | 0 | 2/2 |
| `m9_binding::field_813` | 2 | 0 | 2/2 |
| `m9_binding::field_814` | 2 | 0 | 2/2 |
| `m9_binding::field_815` | 2 | 0 | 2/2 |
| `m9_binding::field_816` | 2 | 0 | 2/2 |
| `m9_binding::field_817` | 2 | 0 | 2/2 |
| `m9_binding::field_818` | 2 | 0 | 2/2 |
| `m9_binding::field_819` | 2 | 0 | 2/2 |
| `m9_binding::field_820` | 1 | 0 | 1/1 |
| `m9_binding::field_821` | 1 | 0 | 1/1 |
| `m9_binding::field_822` | 2 | 0 | 2/2 |
| `m9_binding::field_823` | 1 | 0 | 1/1 |
| `m9_binding::field_824` | 1 | 0 | 1/1 |
| `m9_binding::field_825` | 1 | 0 | 1/1 |
| `m9_binding::field_845` | 2 | 0 | 2/2 |
| `m9_binding::field_846` | 2 | 0 | 2/2 |
| `m9_binding::field_847` | 2 | 0 | 2/2 |
| `m9_binding::field_848` | 2 | 0 | 2/2 |
| `m9_binding::field_849` | 2 | 0 | 2/2 |
| `m9_binding::field_850` | 2 | 0 | 2/2 |
| `m9_binding::field_851` | 2 | 0 | 2/2 |
| `m9_binding::field_852` | 2 | 0 | 2/2 |
| `m9_binding::field_853` | 1 | 0 | 1/1 |
| `m9_binding::field_854` | 1 | 0 | 1/1 |
| `m9_binding::field_855` | 2 | 0 | 2/2 |
| `m9_binding::field_856` | 2 | 0 | 2/2 |
| `m9_binding::field_857` | 2 | 0 | 2/2 |
| `m9_binding::field_858` | 2 | 0 | 2/2 |
| `m9_binding::field_859` | 2 | 0 | 2/2 |
| `m9_binding::field_860` | 2 | 0 | 2/2 |
| `m9_binding::field_861` | 2 | 0 | 2/2 |
| `m9_binding::field_862` | 1 | 0 | 1/1 |
| `m9_binding::field_863` | 1 | 0 | 1/1 |
| `m9_binding::field_877` | 2 | 0 | 2/2 |
| `m9_binding::field_878` | 2 | 0 | 2/2 |
| `m9_binding::field_879` | 2 | 0 | 2/2 |
| `m9_binding::field_880` | 2 | 0 | 2/2 |
| `m9_binding::field_881` | 2 | 0 | 2/2 |
| `m9_binding::field_882` | 2 | 0 | 2/2 |
| `m9_binding::field_912` | 2 | 0 | 2/2 |
| `m9_binding::field_913` | 2 | 0 | 2/2 |
| `m9_binding::field_914` | 1 | 0 | 1/1 |
| `m9_binding::field_918` | 1 | 0 | 1/1 |
| `m9_binding::field_926` | 2 | 0 | 2/2 |
| `m9_binding::field_927` | 2 | 0 | 2/2 |
| `m9_binding::field_928` | 2 | 0 | 2/2 |
| `m9_binding::field_936` | 1 | 0 | 1/1 |
| `m9_binding::hidden` | 10 | 0 | 10/10 |
| `m9_binding::instances_fixed` | 2 | 0 | 2/2 |
| `m9_binding::instances_parameter` | 1 | 0 | 1/1 |
| `m9_binding::message_grants` | 2 | 0 | 2/2 |
| `m9_binding::negative` | 36 | 0 | 36/36 |
| `m9_binding::parameters` | 29 | 0 | 29/29 |
| `m9_binding::routes` | 15 | 0 | 15/15 |
| `m9_binding::union` | 3 | 0 | 3/3 |
| `m9_binding::webhook_grants` | 2 | 0 | 2/2 |
| `m9_contexts::billing` | 7 | 0 | 7/7 |
| `m9_contexts::dead_letter_activation` | 5 | 0 | 5/5 |
| `m9_contexts::external_activation` | 5 | 0 | 5/5 |
| `m9_contexts::field_394` | 2 | 0 | 2/2 |
| `m9_contexts::field_395` | 2 | 0 | 2/2 |
| `m9_contexts::field_396` | 2 | 0 | 2/2 |
| `m9_contexts::field_696` | 2 | 0 | 2/2 |
| `m9_contexts::field_697` | 2 | 0 | 2/2 |
| `m9_contexts::field_698` | 2 | 0 | 2/2 |
| `m9_contexts::field_699` | 2 | 0 | 2/2 |
| `m9_contexts::field_700` | 2 | 0 | 2/2 |
| `m9_contexts::field_701` | 2 | 0 | 2/2 |
| `m9_contexts::field_702` | 2 | 0 | 2/2 |
| `m9_contexts::field_703` | 2 | 0 | 2/2 |
| `m9_contexts::field_704` | 2 | 0 | 2/2 |
| `m9_contexts::field_705` | 2 | 0 | 2/2 |
| `m9_contexts::field_706` | 2 | 0 | 2/2 |
| `m9_contexts::field_707` | 2 | 0 | 2/2 |
| `m9_contexts::field_708` | 2 | 0 | 2/2 |
| `m9_contexts::field_709` | 2 | 0 | 2/2 |
| `m9_contexts::field_758` | 2 | 0 | 2/2 |
| `m9_contexts::field_759` | 2 | 0 | 2/2 |
| `m9_contexts::field_760` | 2 | 0 | 2/2 |
| `m9_contexts::field_761` | 2 | 0 | 2/2 |
| `m9_contexts::field_771` | 2 | 0 | 2/2 |
| `m9_contexts::field_772` | 2 | 0 | 2/2 |
| `m9_contexts::field_773` | 2 | 0 | 2/2 |
| `m9_contexts::field_774` | 2 | 0 | 2/2 |
| `m9_contexts::field_775` | 2 | 0 | 2/2 |
| `m9_contexts::field_776` | 2 | 0 | 2/2 |
| `m9_contexts::field_787` | 2 | 0 | 2/2 |
| `m9_contexts::field_788` | 2 | 0 | 2/2 |
| `m9_contexts::field_789` | 2 | 0 | 2/2 |
| `m9_contexts::field_790` | 2 | 0 | 2/2 |
| `m9_contexts::field_791` | 2 | 0 | 2/2 |
| `m9_contexts::field_792` | 2 | 0 | 2/2 |
| `m9_contexts::field_793` | 2 | 0 | 2/2 |
| `m9_contexts::field_794` | 2 | 0 | 2/2 |
| `m9_contexts::field_795` | 2 | 0 | 2/2 |
| `m9_contexts::field_796` | 2 | 0 | 2/2 |
| `m9_contexts::field_797` | 2 | 0 | 2/2 |
| `m9_contexts::field_798` | 2 | 0 | 2/2 |
| `m9_contexts::field_799` | 2 | 0 | 2/2 |
| `m9_contexts::field_800` | 2 | 0 | 2/2 |
| `m9_contexts::field_802` | 2 | 0 | 2/2 |
| `m9_contexts::field_810` | 2 | 0 | 2/2 |
| `m9_contexts::field_811` | 2 | 0 | 2/2 |
| `m9_contexts::field_812` | 2 | 0 | 2/2 |
| `m9_contexts::field_813` | 2 | 0 | 2/2 |
| `m9_contexts::field_814` | 2 | 0 | 2/2 |
| `m9_contexts::field_815` | 2 | 0 | 2/2 |
| `m9_contexts::field_816` | 2 | 0 | 2/2 |
| `m9_contexts::field_817` | 2 | 0 | 2/2 |
| `m9_contexts::field_818` | 2 | 0 | 2/2 |
| `m9_contexts::field_819` | 2 | 0 | 2/2 |
| `m9_contexts::field_820` | 2 | 0 | 2/2 |
| `m9_contexts::field_821` | 2 | 0 | 2/2 |
| `m9_contexts::field_822` | 2 | 0 | 2/2 |
| `m9_contexts::field_845` | 2 | 0 | 2/2 |
| `m9_contexts::field_846` | 2 | 0 | 2/2 |
| `m9_contexts::field_847` | 2 | 0 | 2/2 |
| `m9_contexts::field_848` | 2 | 0 | 2/2 |
| `m9_contexts::field_849` | 2 | 0 | 2/2 |
| `m9_contexts::field_850` | 2 | 0 | 2/2 |
| `m9_contexts::field_851` | 2 | 0 | 2/2 |
| `m9_contexts::field_852` | 2 | 0 | 2/2 |
| `m9_contexts::field_853` | 2 | 0 | 2/2 |
| `m9_contexts::field_855` | 2 | 0 | 2/2 |
| `m9_contexts::field_856` | 2 | 0 | 2/2 |
| `m9_contexts::field_857` | 2 | 0 | 2/2 |
| `m9_contexts::field_858` | 2 | 0 | 2/2 |
| `m9_contexts::field_859` | 2 | 0 | 2/2 |
| `m9_contexts::field_860` | 2 | 0 | 2/2 |
| `m9_contexts::field_861` | 2 | 0 | 2/2 |
| `m9_contexts::field_862` | 2 | 0 | 2/2 |
| `m9_contexts::field_863` | 2 | 0 | 2/2 |
| `m9_contexts::field_877` | 2 | 0 | 2/2 |
| `m9_contexts::field_878` | 2 | 0 | 2/2 |
| `m9_contexts::field_879` | 2 | 0 | 2/2 |
| `m9_contexts::field_880` | 2 | 0 | 2/2 |
| `m9_contexts::field_881` | 2 | 0 | 2/2 |
| `m9_contexts::field_882` | 2 | 0 | 2/2 |
| `m9_contexts::field_904` | 2 | 0 | 2/2 |
| `m9_contexts::field_905` | 2 | 0 | 2/2 |
| `m9_contexts::field_906` | 2 | 0 | 2/2 |
| `m9_contexts::field_907` | 2 | 0 | 2/2 |
| `m9_contexts::field_908` | 2 | 0 | 2/2 |
| `m9_contexts::field_909` | 2 | 0 | 2/2 |
| `m9_contexts::field_910` | 2 | 0 | 2/2 |
| `m9_contexts::field_911` | 2 | 0 | 2/2 |
| `m9_contexts::field_912` | 2 | 0 | 2/2 |
| `m9_contexts::field_913` | 2 | 0 | 2/2 |
| `m9_contexts::field_914` | 2 | 0 | 2/2 |
| `m9_contexts::field_915` | 2 | 0 | 2/2 |
| `m9_contexts::field_916` | 2 | 0 | 2/2 |
| `m9_contexts::field_917` | 2 | 0 | 2/2 |
| `m9_contexts::field_918` | 2 | 0 | 2/2 |
| `m9_contexts::field_926` | 2 | 0 | 2/2 |
| `m9_contexts::field_927` | 2 | 0 | 2/2 |
| `m9_contexts::field_928` | 2 | 0 | 2/2 |
| `m9_contexts::field_929` | 2 | 0 | 2/2 |
| `m9_contexts::field_930` | 2 | 0 | 2/2 |
| `m9_contexts::field_931` | 2 | 0 | 2/2 |
| `m9_contexts::field_932` | 2 | 0 | 2/2 |
| `m9_contexts::field_933` | 2 | 0 | 2/2 |
| `m9_contexts::field_934` | 2 | 0 | 2/2 |
| `m9_contexts::field_935` | 2 | 0 | 2/2 |
| `m9_contexts::field_936` | 2 | 0 | 2/2 |
| `m9_contexts::field_944` | 2 | 0 | 2/2 |
| `m9_contexts::field_945` | 2 | 0 | 2/2 |
| `m9_contexts::field_946` | 2 | 0 | 2/2 |
| `m9_contexts::field_947` | 2 | 0 | 2/2 |
| `m9_contexts::field_948` | 2 | 0 | 2/2 |
| `m9_contexts::field_949` | 2 | 0 | 2/2 |
| `m9_contexts::field_950` | 2 | 0 | 2/2 |
| `m9_contexts::field_958` | 2 | 0 | 2/2 |
| `m9_contexts::field_959` | 2 | 0 | 2/2 |
| `m9_contexts::field_960` | 2 | 0 | 2/2 |
| `m9_contexts::field_961` | 2 | 0 | 2/2 |
| `m9_contexts::field_962` | 2 | 0 | 2/2 |
| `m9_contexts::generated` | 9 | 0 | 9/9 |
| `m9_contexts::imports` | 1 | 0 | 1/1 |
| `m9_contexts::lock_inline` | 6 | 0 | 6/6 |
| `m9_contexts::lock_spread` | 6 | 0 | 6/6 |
| `m9_contexts::message_inline` | 4 | 0 | 4/4 |
| `m9_contexts::message_spread` | 4 | 0 | 4/4 |
| `m9_contexts::peers` | 8 | 0 | 8/8 |
| `m9_contexts::retry` | 4 | 0 | 4/4 |
| `m9_contexts::retry_activation` | 5 | 0 | 5/5 |
| `m9_contexts::static` | 15 | 0 | 15/15 |
| `m9_contexts::step_inline` | 6 | 0 | 6/6 |
| `m9_contexts::step_spread` | 6 | 0 | 6/6 |
| `m9_contexts::transaction_inline` | 6 | 0 | 6/6 |
| `m9_contexts::transaction_spread` | 6 | 0 | 6/6 |
| `m9_destinations::actors_direct` | 2 | 0 | 2/2 |
| `m9_destinations::arguments` | 9 | 0 | 9/9 |
| `m9_destinations::consent` | 10 | 0 | 10/10 |
| `m9_destinations::dead_letter_gate` | 8 | 0 | 8/8 |
| `m9_destinations::domains` | 17 | 0 | 17/17 |
| `m9_destinations::effects` | 41 | 0 | 41/41 |
| `m9_destinations::external_gate` | 8 | 0 | 8/8 |
| `m9_destinations::field_394` | 3 | 0 | 3/3 |
| `m9_destinations::field_395` | 3 | 0 | 3/3 |
| `m9_destinations::field_396` | 3 | 0 | 3/3 |
| `m9_destinations::field_696` | 4 | 0 | 4/4 |
| `m9_destinations::field_697` | 4 | 0 | 4/4 |
| `m9_destinations::field_698` | 4 | 0 | 4/4 |
| `m9_destinations::field_699` | 4 | 0 | 4/4 |
| `m9_destinations::field_700` | 4 | 0 | 4/4 |
| `m9_destinations::field_701` | 4 | 0 | 4/4 |
| `m9_destinations::field_702` | 3 | 0 | 3/3 |
| `m9_destinations::field_703` | 3 | 0 | 3/3 |
| `m9_destinations::field_704` | 4 | 0 | 4/4 |
| `m9_destinations::field_705` | 4 | 0 | 4/4 |
| `m9_destinations::field_706` | 4 | 0 | 4/4 |
| `m9_destinations::field_707` | 4 | 0 | 4/4 |
| `m9_destinations::field_708` | 3 | 0 | 3/3 |
| `m9_destinations::field_709` | 3 | 0 | 3/3 |
| `m9_destinations::field_758` | 4 | 0 | 4/4 |
| `m9_destinations::field_759` | 4 | 0 | 4/4 |
| `m9_destinations::field_760` | 4 | 0 | 4/4 |
| `m9_destinations::field_761` | 4 | 0 | 4/4 |
| `m9_destinations::field_771` | 4 | 0 | 4/4 |
| `m9_destinations::field_772` | 4 | 0 | 4/4 |
| `m9_destinations::field_773` | 4 | 0 | 4/4 |
| `m9_destinations::field_774` | 4 | 0 | 4/4 |
| `m9_destinations::field_775` | 4 | 0 | 4/4 |
| `m9_destinations::field_776` | 4 | 0 | 4/4 |
| `m9_destinations::field_777` | 3 | 0 | 3/3 |
| `m9_destinations::field_787` | 4 | 0 | 4/4 |
| `m9_destinations::field_788` | 4 | 0 | 4/4 |
| `m9_destinations::field_789` | 4 | 0 | 4/4 |
| `m9_destinations::field_790` | 4 | 0 | 4/4 |
| `m9_destinations::field_791` | 4 | 0 | 4/4 |
| `m9_destinations::field_792` | 4 | 0 | 4/4 |
| `m9_destinations::field_793` | 4 | 0 | 4/4 |
| `m9_destinations::field_794` | 4 | 0 | 4/4 |
| `m9_destinations::field_795` | 4 | 0 | 4/4 |
| `m9_destinations::field_796` | 4 | 0 | 4/4 |
| `m9_destinations::field_797` | 4 | 0 | 4/4 |
| `m9_destinations::field_798` | 3 | 0 | 3/3 |
| `m9_destinations::field_799` | 4 | 0 | 4/4 |
| `m9_destinations::field_800` | 4 | 0 | 4/4 |
| `m9_destinations::field_801` | 3 | 0 | 3/3 |
| `m9_destinations::field_802` | 4 | 0 | 4/4 |
| `m9_destinations::field_810` | 4 | 0 | 4/4 |
| `m9_destinations::field_811` | 4 | 0 | 4/4 |
| `m9_destinations::field_812` | 4 | 0 | 4/4 |
| `m9_destinations::field_813` | 4 | 0 | 4/4 |
| `m9_destinations::field_814` | 4 | 0 | 4/4 |
| `m9_destinations::field_815` | 4 | 0 | 4/4 |
| `m9_destinations::field_816` | 4 | 0 | 4/4 |
| `m9_destinations::field_817` | 4 | 0 | 4/4 |
| `m9_destinations::field_818` | 4 | 0 | 4/4 |
| `m9_destinations::field_819` | 4 | 0 | 4/4 |
| `m9_destinations::field_820` | 3 | 0 | 3/3 |
| `m9_destinations::field_821` | 3 | 0 | 3/3 |
| `m9_destinations::field_822` | 4 | 0 | 4/4 |
| `m9_destinations::field_823` | 3 | 0 | 3/3 |
| `m9_destinations::field_824` | 3 | 0 | 3/3 |
| `m9_destinations::field_825` | 3 | 0 | 3/3 |
| `m9_destinations::field_845` | 4 | 0 | 4/4 |
| `m9_destinations::field_846` | 4 | 0 | 4/4 |
| `m9_destinations::field_847` | 4 | 0 | 4/4 |
| `m9_destinations::field_848` | 4 | 0 | 4/4 |
| `m9_destinations::field_849` | 4 | 0 | 4/4 |
| `m9_destinations::field_850` | 4 | 0 | 4/4 |
| `m9_destinations::field_851` | 4 | 0 | 4/4 |
| `m9_destinations::field_852` | 4 | 0 | 4/4 |
| `m9_destinations::field_853` | 3 | 0 | 3/3 |
| `m9_destinations::field_854` | 3 | 0 | 3/3 |
| `m9_destinations::field_855` | 4 | 0 | 4/4 |
| `m9_destinations::field_856` | 4 | 0 | 4/4 |
| `m9_destinations::field_857` | 4 | 0 | 4/4 |
| `m9_destinations::field_858` | 4 | 0 | 4/4 |
| `m9_destinations::field_859` | 4 | 0 | 4/4 |
| `m9_destinations::field_860` | 4 | 0 | 4/4 |
| `m9_destinations::field_861` | 4 | 0 | 4/4 |
| `m9_destinations::field_862` | 3 | 0 | 3/3 |
| `m9_destinations::field_863` | 3 | 0 | 3/3 |
| `m9_destinations::field_877` | 4 | 0 | 4/4 |
| `m9_destinations::field_878` | 4 | 0 | 4/4 |
| `m9_destinations::field_879` | 4 | 0 | 4/4 |
| `m9_destinations::field_880` | 4 | 0 | 4/4 |
| `m9_destinations::field_881` | 4 | 0 | 4/4 |
| `m9_destinations::field_882` | 4 | 0 | 4/4 |
| `m9_destinations::field_904` | 3 | 0 | 3/3 |
| `m9_destinations::field_905` | 3 | 0 | 3/3 |
| `m9_destinations::field_906` | 3 | 0 | 3/3 |
| `m9_destinations::field_907` | 3 | 0 | 3/3 |
| `m9_destinations::field_908` | 3 | 0 | 3/3 |
| `m9_destinations::field_909` | 3 | 0 | 3/3 |
| `m9_destinations::field_910` | 3 | 0 | 3/3 |
| `m9_destinations::field_911` | 3 | 0 | 3/3 |
| `m9_destinations::field_912` | 4 | 0 | 4/4 |
| `m9_destinations::field_913` | 4 | 0 | 4/4 |
| `m9_destinations::field_914` | 3 | 0 | 3/3 |
| `m9_destinations::field_915` | 3 | 0 | 3/3 |
| `m9_destinations::field_916` | 3 | 0 | 3/3 |
| `m9_destinations::field_917` | 3 | 0 | 3/3 |
| `m9_destinations::field_918` | 3 | 0 | 3/3 |
| `m9_destinations::field_926` | 4 | 0 | 4/4 |
| `m9_destinations::field_927` | 4 | 0 | 4/4 |
| `m9_destinations::field_928` | 4 | 0 | 4/4 |
| `m9_destinations::field_929` | 3 | 0 | 3/3 |
| `m9_destinations::field_930` | 3 | 0 | 3/3 |
| `m9_destinations::field_931` | 3 | 0 | 3/3 |
| `m9_destinations::field_932` | 3 | 0 | 3/3 |
| `m9_destinations::field_933` | 3 | 0 | 3/3 |
| `m9_destinations::field_934` | 3 | 0 | 3/3 |
| `m9_destinations::field_935` | 3 | 0 | 3/3 |
| `m9_destinations::field_936` | 3 | 0 | 3/3 |
| `m9_destinations::field_944` | 3 | 0 | 3/3 |
| `m9_destinations::field_945` | 3 | 0 | 3/3 |
| `m9_destinations::field_946` | 3 | 0 | 3/3 |
| `m9_destinations::field_947` | 3 | 0 | 3/3 |
| `m9_destinations::field_948` | 3 | 0 | 3/3 |
| `m9_destinations::field_949` | 3 | 0 | 3/3 |
| `m9_destinations::field_950` | 3 | 0 | 3/3 |
| `m9_destinations::field_958` | 3 | 0 | 3/3 |
| `m9_destinations::field_959` | 3 | 0 | 3/3 |
| `m9_destinations::field_960` | 3 | 0 | 3/3 |
| `m9_destinations::field_961` | 3 | 0 | 3/3 |
| `m9_destinations::field_962` | 3 | 0 | 3/3 |
| `m9_destinations::instances_direct` | 2 | 0 | 2/2 |
| `m9_destinations::lock_inline` | 8 | 0 | 8/8 |
| `m9_destinations::lock_spread` | 8 | 0 | 8/8 |
| `m9_destinations::message_consent` | 5 | 0 | 5/5 |
| `m9_destinations::message_inline` | 8 | 0 | 8/8 |
| `m9_destinations::message_spread` | 8 | 0 | 8/8 |
| `m9_destinations::owners` | 5 | 0 | 5/5 |
| `m9_destinations::products` | 5 | 0 | 5/5 |
| `m9_destinations::ranges` | 4 | 0 | 4/4 |
| `m9_destinations::retry_gate` | 8 | 0 | 8/8 |
| `m9_destinations::step_inline` | 8 | 0 | 8/8 |
| `m9_destinations::step_spread` | 8 | 0 | 8/8 |
| `m9_destinations::transaction_inline` | 8 | 0 | 8/8 |
| `m9_destinations::transaction_spread` | 8 | 0 | 8/8 |
| `m9_destinations::webhook_consent` | 5 | 0 | 5/5 |
| `m9_expansion::actors_parameter` | 1 | 0 | 1/1 |
| `m9_expansion::collisions` | 9 | 0 | 9/9 |
| `m9_expansion::cost_cold_f` | 9 | 0 | 9/9 |
| `m9_expansion::cost_warm_f` | 9 | 0 | 9/9 |
| `m9_expansion::field_696` | 2 | 0 | 2/2 |
| `m9_expansion::field_697` | 2 | 0 | 2/2 |
| `m9_expansion::field_698` | 2 | 0 | 2/2 |
| `m9_expansion::field_699` | 2 | 0 | 2/2 |
| `m9_expansion::field_700` | 2 | 0 | 2/2 |
| `m9_expansion::field_701` | 2 | 0 | 2/2 |
| `m9_expansion::field_704` | 2 | 0 | 2/2 |
| `m9_expansion::field_705` | 2 | 0 | 2/2 |
| `m9_expansion::field_706` | 2 | 0 | 2/2 |
| `m9_expansion::field_707` | 2 | 0 | 2/2 |
| `m9_expansion::field_758` | 2 | 0 | 2/2 |
| `m9_expansion::field_759` | 2 | 0 | 2/2 |
| `m9_expansion::field_760` | 2 | 0 | 2/2 |
| `m9_expansion::field_761` | 2 | 0 | 2/2 |
| `m9_expansion::field_771` | 2 | 0 | 2/2 |
| `m9_expansion::field_772` | 2 | 0 | 2/2 |
| `m9_expansion::field_773` | 2 | 0 | 2/2 |
| `m9_expansion::field_774` | 2 | 0 | 2/2 |
| `m9_expansion::field_775` | 2 | 0 | 2/2 |
| `m9_expansion::field_776` | 2 | 0 | 2/2 |
| `m9_expansion::field_787` | 2 | 0 | 2/2 |
| `m9_expansion::field_788` | 2 | 0 | 2/2 |
| `m9_expansion::field_789` | 2 | 0 | 2/2 |
| `m9_expansion::field_790` | 2 | 0 | 2/2 |
| `m9_expansion::field_791` | 2 | 0 | 2/2 |
| `m9_expansion::field_792` | 2 | 0 | 2/2 |
| `m9_expansion::field_793` | 2 | 0 | 2/2 |
| `m9_expansion::field_794` | 2 | 0 | 2/2 |
| `m9_expansion::field_795` | 2 | 0 | 2/2 |
| `m9_expansion::field_796` | 2 | 0 | 2/2 |
| `m9_expansion::field_797` | 2 | 0 | 2/2 |
| `m9_expansion::field_799` | 2 | 0 | 2/2 |
| `m9_expansion::field_800` | 2 | 0 | 2/2 |
| `m9_expansion::field_802` | 2 | 0 | 2/2 |
| `m9_expansion::field_810` | 2 | 0 | 2/2 |
| `m9_expansion::field_811` | 2 | 0 | 2/2 |
| `m9_expansion::field_812` | 2 | 0 | 2/2 |
| `m9_expansion::field_813` | 2 | 0 | 2/2 |
| `m9_expansion::field_814` | 2 | 0 | 2/2 |
| `m9_expansion::field_815` | 2 | 0 | 2/2 |
| `m9_expansion::field_816` | 2 | 0 | 2/2 |
| `m9_expansion::field_817` | 2 | 0 | 2/2 |
| `m9_expansion::field_818` | 2 | 0 | 2/2 |
| `m9_expansion::field_819` | 2 | 0 | 2/2 |
| `m9_expansion::field_822` | 2 | 0 | 2/2 |
| `m9_expansion::field_845` | 2 | 0 | 2/2 |
| `m9_expansion::field_846` | 2 | 0 | 2/2 |
| `m9_expansion::field_847` | 2 | 0 | 2/2 |
| `m9_expansion::field_848` | 2 | 0 | 2/2 |
| `m9_expansion::field_849` | 2 | 0 | 2/2 |
| `m9_expansion::field_850` | 2 | 0 | 2/2 |
| `m9_expansion::field_851` | 2 | 0 | 2/2 |
| `m9_expansion::field_852` | 2 | 0 | 2/2 |
| `m9_expansion::field_855` | 2 | 0 | 2/2 |
| `m9_expansion::field_856` | 2 | 0 | 2/2 |
| `m9_expansion::field_857` | 2 | 0 | 2/2 |
| `m9_expansion::field_858` | 2 | 0 | 2/2 |
| `m9_expansion::field_859` | 2 | 0 | 2/2 |
| `m9_expansion::field_860` | 2 | 0 | 2/2 |
| `m9_expansion::field_861` | 2 | 0 | 2/2 |
| `m9_expansion::field_877` | 2 | 0 | 2/2 |
| `m9_expansion::field_878` | 2 | 0 | 2/2 |
| `m9_expansion::field_879` | 2 | 0 | 2/2 |
| `m9_expansion::field_880` | 2 | 0 | 2/2 |
| `m9_expansion::field_881` | 2 | 0 | 2/2 |
| `m9_expansion::field_882` | 2 | 0 | 2/2 |
| `m9_expansion::field_912` | 2 | 0 | 2/2 |
| `m9_expansion::field_913` | 2 | 0 | 2/2 |
| `m9_expansion::field_926` | 2 | 0 | 2/2 |
| `m9_expansion::field_927` | 2 | 0 | 2/2 |
| `m9_expansion::field_928` | 2 | 0 | 2/2 |
| `m9_expansion::forward` | 5 | 0 | 5/5 |
| `m9_expansion::instances_parameter` | 1 | 0 | 1/1 |
| `m9_expansion::narrow` | 7 | 0 | 7/7 |
| `m9_expansion::ordinary` | 1 | 0 | 1/1 |
| `m9_expansion::origins` | 7 | 0 | 7/7 |
| `m9_expansion::substitutions` | 2 | 0 | 2/2 |
| `m9_hooks::generators` | 18 | 0 | 18/18 |
| `m9_hooks::lease_inline` | 6 | 0 | 6/6 |
| `m9_hooks::lease_spread` | 6 | 0 | 6/6 |
| `m9_hooks::properties` | 11 | 0 | 11/11 |
| `m9_hooks::worker` | 14 | 0 | 14/14 |
| `m9_identity::comparison` | 0 | 29 | 29/29 |
| `m9_identity::isolation` | 0 | 5 | 5/5 |
| `m9_identity::refresh` | 0 | 4 | 4/4 |
| `m9_identity::resident` | 0 | 7 | 7/7 |
| `m9_isolation::isolated_pair` | 1 | 0 | 1/1 |
| `m9_isolation::ordinary_loader` | 4 | 0 | 4/4 |
| `m9_isolation::shipping_manifests` | 4 | 0 | 4/4 |
| `m9_oracle::authored` | 217 | 0 | 217/217 |
| `m9_oracle::shared` | 23 | 0 | 23/23 |
| `m9_preflight::conditional` | 5 | 0 | 5/5 |
| `m9_preflight::cost_cold_e` | 9 | 0 | 9/9 |
| `m9_preflight::cost_warm_e` | 9 | 0 | 9/9 |
| `m9_preflight::cycles` | 7 | 0 | 7/7 |
| `m9_preflight::exports` | 4 | 0 | 4/4 |
| `m9_preflight::limits_cold` | 8 | 0 | 8/8 |
| `m9_preflight::limits_warm` | 8 | 0 | 8/8 |
| `m9_preflight::selectors` | 15 | 0 | 15/15 |
| `m9_preflight::summary_cold` | 1 | 0 | 1/1 |
| `m9_preflight::summary_warm` | 1 | 0 | 1/1 |
| `m9_proof::actors_direct` | 2 | 0 | 2/2 |
| `m9_proof::actors_fixed` | 2 | 0 | 2/2 |
| `m9_proof::actors_parameter` | 2 | 0 | 2/2 |
| `m9_proof::aggregate` | 6 | 0 | 6/6 |
| `m9_proof::attempts` | 3 | 0 | 3/3 |
| `m9_proof::cap` | 3 | 0 | 3/3 |
| `m9_proof::cleanup` | 4 | 0 | 4/4 |
| `m9_proof::dispatch` | 9 | 0 | 9/9 |
| `m9_proof::escalation` | 2 | 0 | 2/2 |
| `m9_proof::execution` | 12 | 0 | 12/12 |
| `m9_proof::feasibility` | 8 | 0 | 8/8 |
| `m9_proof::independent` | 3 | 0 | 3/3 |
| `m9_proof::instances_direct` | 2 | 0 | 2/2 |
| `m9_proof::instances_fixed` | 2 | 0 | 2/2 |
| `m9_proof::instances_parameter` | 2 | 0 | 2/2 |
| `m9_proof::messages` | 4 | 0 | 4/4 |
| `m9_proof::slots` | 5 | 0 | 5/5 |
| `m9_proof::structural` | 1 | 0 | 1/1 |
| `m9_scope::budget` | 0 | 1 | 1/1 |
| `m9_scope::impact` | 0 | 2 | 2/2 |
| `m9_scope::integration` | 0 | 28 | 28/28 |
| `m9_scope::probe_authorized` | 0 | 8 | 8/8 |
| `m9_scope::probe_privileged` | 0 | 8 | 8/8 |
| `m9_scope::projection` | 0 | 13 | 13/13 |
| `m9_shipping::banner` | 1 | 0 | 1/1 |
| `m9_shipping::mcp_schema` | 1 | 0 | 1/1 |
| `m9_shipping::shipping_format` | 1 | 0 | 1/1 |
| `m9_shipping::shipping_syntax` | 1 | 0 | 1/1 |
| `m9_snapshot::actuals` | 3 | 0 | 3/3 |
| `m9_snapshot::decoys` | 2 | 0 | 2/2 |
| `m9_snapshot::load` | 12 | 0 | 12/12 |
| `m9_snapshot::malformed` | 13 | 0 | 13/13 |
| `m9_snapshot::pair_disk` | 3 | 0 | 3/3 |
| `m9_snapshot::pair_overlay` | 3 | 0 | 3/3 |
| `m9_snapshot::recovery` | 2 | 0 | 2/2 |
| `m9_snapshot::revision` | 14 | 0 | 14/14 |
| `m9_snapshot::version_disk` | 49 | 0 | 49/49 |
| `m9_snapshot::version_overlay` | 49 | 0 | 49/49 |
| `m9_syntax::format` | 34 | 0 | 34/34 |
| `m9_syntax::operations` | 16 | 0 | 16/16 |
| `m9_syntax::recovery` | 8 | 0 | 8/8 |
| `m9_syntax::sites` | 28 | 0 | 28/28 |
| `m9_syntax::v02` | 12 | 0 | 12/12 |
| Total | 2,146 | 105 | 2,251/2,251 |

## Coordination and review accounting

Three paired rounds used Astra 6.3 High, including the separately authorized third round. High handled readiness, engine invariants, performance and sensitive corrections. Medium handled locked fixtures and the harness. Coordinator model settings, credits and tokens are unavailable. The coordinator counted six high and eight medium findings in round one, then two high disclosure cases in round two. All 16 were resolved. Minor field documentation was corrected separately. No new findings in round three.

The earlier Studio Rider toolchain failure and two shipping latency misses are recorded below with their full retries. Third-round development checks also caught a test closure lifetime error, an assertion that expected the backend's check-sat wrapper before dispatch and a nested helper lint. Each was corrected before the review snapshot.

## Final local verification

Apple M1 Max, 10 CPUs, 64 GiB, macOS 27.2.1 arm64, rustc and Cargo 1.95.0, cargo-llvm-cov 0.9.0, LLVM 22.1.2, live Z3 5.4.1, Docker 28.4.0 with daemon 29.10.1, Node 24.8.0, pnpm 12.21.0 and .NET 11.0.100. All checks ran sequentially with normal test-runner parallelism. Default Cargo outputs, staged `.m9/target` and a fresh temporary unified target stayed separate. No proposal contention recurrence was observed.

| Check | M9h | M9i final |
|---|---|---|
| Shipping package tests | 21 + 210 + 38 | Syntax 21/21, engine 210/210, CLI 38/38 |
| Shipping workspace | 269/269 at 90.54% | 269/269 at 90.54% |
| Staged engine | 1,366/1,366 | 1,419/1,419 including 747 library, 17 E2/E3, 13 SQL and one lifetime doctest |
| Staged workspace | 1,433/1,433 at 91.82% | 1,486/1,486 at 91.94%. Coverage ran 1,485 without the compile-fail doctest |
| Solver absent | 269 and 1,433 | 269/269 and 1,486/1,486, four catalogs with smt=none |
| External unified Studio | 23/23 | 23/23 in a new target for T1.studio.unified.i |
| Studio | 63 Rust at 90.10%, 34 UI | 63/63 at 90.10%, 34/34 UI |

- Ran `cargo test -p` for each shipping package, then `cargo test --workspace`. Ran `cargo test -p faro_engine --features m9-stage` with each `--test m9_*` separately, then the whole staged engine. Snapshot 10/10, binding 104/104, preflight 10/10, expansion 81/81, destinations 145/145, hooks 5/5, contexts 134/134, proof 18/18, scope 6/6 and identity 4/4. The explicit `M9_FULL_PORT_INPUTS=1` run of `--lib candidate::preflight_evidence::catalog_parameters -- --exact` ran 1/1 in 93.96 s, exercising 243 ports × 4,093 inputs.
- `make m9-verify` passed `verify-gates` including CI, `m9-check` and `m9-without-solver`. Formatting, warning-denied lint, workspace tests, line coverage, both independent oracles, 46/46 strict items, 18/18 operations, 193/193 items in 17 files, four catalogs and 22/22 vacuity obligations passed. The live negative probe caught the unrealizable contract. All eight self-model bindings remain in place.
- `make verify-eval` reproduced 96 offline trajectories and six oracles. Historical 2A had no measurable reduction and 2B reached 48.4% against 50%. Both 2C and 2D still await human triage. `make docs` verified four snippets and built 25 pages. `make jetbrains-plugin` passed. `make verify-determinism` compared 17/17 identical SHA-256 entries on macOS and Linux amd64.
- Ran `cargo test --manifest-path ../faro-studio/Cargo.toml -p faro_studio_core --features faro_engine/m9-stage` with a fresh target. Studio `ci-all`, `plugins-check`, `jetbrains-plugin` and `test-conformance-csharp` passed, including 21 C# checks. In round two the first Studio Rider run could not discover Java 25 with Temurin 21. The full retry and the final run passed using `JAVA_HOME=/Applications/Rider.app/Contents/jbr/Contents/Home` (25.0.5.1) and `RIDER_LOCAL_PATH=/Applications/Rider.app/Contents`. The UI build warned about chunks over 500 kB.
- Development checks caught test-only dependencies, visibility and lint errors, old status callers, incorrect application spans, distinct subcases under a shared ID, separate shipping and authored op errors, lock ordering, missing obligations, duplicate indirect links and missing containment. The corrected driver passed repeatedly with no changes to expectations. The trace negative control uses dispatch because an initial-state violation can legitimately have zero steps. macOS blocked sandboxed RSS measurement. The timed rerun used system access.

### Shipping latency

The round-two ACME p95 was 263.34 ms. On final inputs the first two runs exceeded 300 ms even though `make bench` exited successfully. After the first miss the 10-CPU host showed a one-minute load of 56.59, 44,894 MiB swap in use and no thermal warning. All catalogs slowed. The repeat began at load 74.03. After load fell below 10, two further full shipping and staged repetitions were run in that order without changing settings, samples or work. Both cleared the ACME target. The last shipping run started at 7.21 and ended at 44.80, with renewed variance later in that run. This is consistent with host contention. It does not isolate a cause or repeat the M9p adoption experiment.

| Shipping three-variant p95 ms | M9h | Initial | Repeat | After wait 1 | After wait 2 | States per variant |
|---|---:|---:|---:|---:|---:|---:|
| ACME | 255.43 | 415.45 | 307.21 | 276.39 | 253.94 | 11,795 |
| Self | 52.88 | 99.27 | 53.58 | 54.15 | 145.33 | 1,598 |
| IAM | 7.74 | 17.46 | 8.19 | 7.25 | 43.96 | 340 |
| Webhook | 19.64 | 45.28 | 18.68 | 20.72 | 60.35 | 634 |

The first run after waiting stayed below load 10 at both shipping endpoints. Its cold load, warm load p95, slice p95, impact p95 and proof p50 in ms were ACME 6.30/5.06/2.03/6.68/245.67, self 4.79/4.23/1.04/5.31/50.18, IAM 1.25/0.95/0.27/0.86/6.63 and webhook 1.27/1.11/0.36/1.04/18.05.

### Staged latency

`CARGO_TARGET_DIR="$PWD/.m9/target" /usr/bin/time -l cargo bench -p faro_engine --features m9-stage --bench m9` measured synthetic load, analysis or refresh and fresh all-claim proof. Inspection was outside timing. Two warm-ups preceded 30 measured warm samples except for the single ungated million-unit stress repeat. Canonical BFS seeds, Z3 -in defaults, 100,000 states, exhaustive reachability, 4,096 post-violation states, uncapped trace, vacuity and binding flags off. No requested claims skipped. Dispatch retained two unknowns alongside two witnesses. An earlier isolated lock outlier at 39.214 ms had unchanged work. A separate repeat gave 15.413/13.440 ms p95. All final representative p95s were below 200 ms.

The following table gives the first complete run after waiting, followed by p95s from all four runs in chronological order. Each pair retained equal explored states, frontier, seeds, claims and traces. No requested claim was skipped. Renewed load affected the final transfer measurement. The highest representative p95 across all four runs was 111.333 ms against a strict 200 ms ceiling.

| Workload | Cold ms | Warm p50 ms | P95 ms in run order | Units / depth | States / frontier / search depth per entry | Suite peak RSS bytes |
|---|---:|---:|---|---:|---|---:|
| dispatch inline | 5.990 | 4.969 | 8.334 / 5.695 / 8.857 / 20.093 | 21 / 2 | 5/2/2 | 9453568 |
| dispatch composed | 4.968 | 4.722 | 59.424 / 7.716 / 10.792 / 15.817 | 37 / 2 | 5/2/2 | 9453568 |
| lock inline | 11.909 | 9.530 | 14.948 / 12.919 / 14.199 / 23.955 | 0 / 0 | 700/19/72 | 25608192 |
| lock composed | 13.028 | 9.791 | 14.771 / 17.698 / 13.980 / 15.244 | 14 / 1 | 700/19/72 | 25608192 |
| transfers inline | 5.315 | 4.591 | 7.930 / 7.879 / 8.196 / 6.791 | 0 / 0 | 26/10/4, 26/10/4 | 8929280 |
| transfers composed | 4.886 | 4.600 | 6.378 / 8.207 / 7.654 / 111.333 | 16 / 1 | 26/10/4, 26/10/4 | 8929280 |
| depth | 5.278 | 5.134 | 9.110 / 8.913 / 10.721 / 101.951 | 560 / 32 | 3/2/1 | 9666560 |
| work | 22.897 | 21.044 | 22.341 / 24.660 / 24.135 / 52.752 | 4096 / 1 | 3/2/1 | 20152320 |
| catalog | 12979.580 | 13,517.532 single | Untimed gate | 1000000 / 1 | 3/2/1 | 9516498944 |

The excess depth 33, root work 4,097 and catalog work 1,000,001 failed at preflight in 0.539, 6.226 and 8,128.248 ms respectively. The million-unit public assessment reached 246 claims with 243 idempotence unknowns.

- dispatch inline `9a541d14df78dc30b63b22d40d356eaec3acb573b525bb9b753c5ce338d68b78`
- dispatch composed `73c83e1f59459947abfb9a6a98ff7453d3fe9b5bfc84b4f606292b90c48d16db`
- lock inline `94d528ee3863aa47a5f08d09ac723d7ef5a0c351088611ff5e254903fbce7252`
- lock composed `25ee6cf9d80174639c257722fd9db47ae89b580329ea3052501767cf958c7378`
- transfers inline `252a34e60aec283dd05ddf6428cc1938228790b69b08b61b029d3fee3ca86f8c`
- transfers composed `5c8db39300b8cd2289a1d30e3e9a6198eeca62cef87cb7c6f63017f84845347f`
- depth `51c9ee0f514619ab416a17246919b9f318a24a895f8b491997388499a4a286de`
- depth excess `f5b00b7d243abc3dcb3fa94f8fc6b5394f51989688a8be2a536c1d4540abf429`
- work `ff0ac6fafe63240f74fd9f50c95cfd2dee6be4070f4eeb154c105743690c5092`
- work excess `5f88b867c6ab2b0228da6d2e39d1270ff70fee36682a79d95013cac3595e2adf`
- catalog `eaded969d181081e3ba1286d36bc6e3e1373056581e835658debab50d823a986`
- catalog excess `88cff80fc06055287ff53c74da3c2aa2559054028756b496da0bba2a76531012`

## Final reviewed inputs

SHA-256 of the UTF-8 byte-sorted `shasum -a 256` output for the following paths is `38799595999f7816227585dbc89b40f1e8557ba7aad8a4954cb8e31c2dde5056`. This record, milestone and progress are separate.

- `crates/faro_engine/Cargo.toml`
- `crates/faro_engine/benches/m9.rs`
- `crates/faro_engine/benches/m9/workload.rs`
- `crates/faro_engine/src/candidate/binding.rs`
- `crates/faro_engine/src/candidate/binding_evidence.rs`
- `crates/faro_engine/src/candidate/calls.rs`
- `crates/faro_engine/src/candidate/claims.rs`
- `crates/faro_engine/src/candidate/contexts_evidence.rs`
- `crates/faro_engine/src/candidate/core.rs`
- `crates/faro_engine/src/candidate/destination.rs`
- `crates/faro_engine/src/candidate/destinations_evidence.rs`
- `crates/faro_engine/src/candidate/destinations_evidence/private.rs`
- `crates/faro_engine/src/candidate/diagnostics.rs`
- `crates/faro_engine/src/candidate/effective.rs`
- `crates/faro_engine/src/candidate/evidence.rs`
- `crates/faro_engine/src/candidate/evidence/contracts.rs`
- `crates/faro_engine/src/candidate/evidence/input.rs`
- `crates/faro_engine/src/candidate/expansion_evidence.rs`
- `crates/faro_engine/src/candidate/failure.rs`
- `crates/faro_engine/src/candidate/graph.rs`
- `crates/faro_engine/src/candidate/headers.rs`
- `crates/faro_engine/src/candidate/hooks_evidence.rs`
- `crates/faro_engine/src/candidate/identity_evidence.rs`
- `crates/faro_engine/src/candidate/inspection.rs`
- `crates/faro_engine/src/candidate/inspection/access.rs`
- `crates/faro_engine/src/candidate/inspection/api.rs`
- `crates/faro_engine/src/candidate/inspection/diagnostics.rs`
- `crates/faro_engine/src/candidate/inspection/proof.rs`
- `crates/faro_engine/src/candidate/inspection/settings.rs`
- `crates/faro_engine/src/candidate/inspection/tests.rs`
- `crates/faro_engine/src/candidate/mod.rs`
- `crates/faro_engine/src/candidate/preflight_evidence.rs`
- `crates/faro_engine/src/candidate/products/contracts.rs`
- `crates/faro_engine/src/candidate/proof_evidence.rs`
- `crates/faro_engine/src/candidate/properties.rs`
- `crates/faro_engine/src/candidate/refresh.rs`
- `crates/faro_engine/src/candidate/refresh/cases.rs`
- `crates/faro_engine/src/candidate/refresh/impact.rs`
- `crates/faro_engine/src/candidate/refresh/model.rs`
- `crates/faro_engine/src/candidate/refresh/policy.rs`
- `crates/faro_engine/src/candidate/refresh/tests.rs`
- `crates/faro_engine/src/candidate/refresh/verification.rs`
- `crates/faro_engine/src/candidate/routes.rs`
- `crates/faro_engine/src/candidate/scope_evidence.rs`
- `crates/faro_engine/src/candidate/snapshot_evidence.rs`
- `crates/faro_engine/src/candidate/substitute.rs`
- `crates/faro_engine/src/candidate/view_tests.rs`
- `crates/faro_engine/src/candidate/view_tests/chains.rs`
- `crates/faro_engine/src/candidate/view_tests/proofs.rs`
- `crates/faro_engine/src/catalog/versions.rs`
- `crates/faro_engine/src/check/e2_interval/mod.rs`
- `crates/faro_engine/src/check/e2_interval/requires.rs`
- `crates/faro_engine/src/check/e2_smt/mod.rs`
- `crates/faro_engine/src/check/e3/explore/actor.rs`
- `crates/faro_engine/src/check/e3/explore/audit.rs`
- `crates/faro_engine/src/check/e3/explore/invariants.rs`
- `crates/faro_engine/src/check/e3/explore/mod.rs`
- `crates/faro_engine/src/check/e3/explore/sources.rs`
- `crates/faro_engine/src/check/e3/model/checked.rs`
- `crates/faro_engine/src/check/e3/model/mod.rs`
- `crates/faro_engine/src/check/smt_solver.rs`
- `crates/faro_engine/src/ide/workspace.rs`
- `crates/faro_engine/src/query/scoped.rs`
- `crates/faro_engine/tests/m9_binding.rs`
- `crates/faro_engine/tests/m9_contexts.rs`
- `crates/faro_engine/tests/m9_destinations.rs`
- `crates/faro_engine/tests/m9_expansion.rs`
- `crates/faro_engine/tests/m9_hooks.rs`
- `crates/faro_engine/tests/m9_identity.rs`
- `crates/faro_engine/tests/m9_preflight.rs`
- `crates/faro_engine/tests/m9_proof.rs`
- `crates/faro_engine/tests/m9_scope.rs`
- `crates/faro_engine/tests/m9_snapshot.rs`
- `crates/faro_engine/tests/support/binding/cases.rs`
- `crates/faro_engine/tests/support/contexts/cases.rs`
- `crates/faro_engine/tests/support/destination/common.rs`
- `crates/faro_engine/tests/support/destination/public.rs`
- `crates/faro_engine/tests/support/expansion/cases.rs`
- `crates/faro_engine/tests/support/inspection/common.rs`
- `crates/faro_engine/tests/support/inspection/example.rs`
- `crates/faro_engine/tests/support/inspection/identity.rs`
- `crates/faro_engine/tests/support/inspection/integration.rs`
- `crates/faro_engine/tests/support/inspection/scope.rs`
- `crates/faro_engine/tests/support/m9_snapshot.rs`
- `crates/faro_engine/tests/support/preflight/cases.rs`
- `crates/faro_engine/tests/support/public_views.rs`
- `crates/faro_engine/tests/support/views.rs`
- `tools/ci/check_m9.py`
- `tools/faro_ref/m9_cases.json`

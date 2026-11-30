# `.faro` Multi-Domain Validation, Visual Projection & Agent Ergonomics (`v0.1` — Revised)

> **Status:** Revised v0.1 (Post-Critique Sync) — 3-Domain Stress-Test & Validation Report  
> **Owner:** `@lang-stress` (3-Domain Stress-Tester & Visual/Agent Ergonomics Architect)  
> **Synced 1:1 With:** [`01-faro-language-spec.md`](./01-faro-language-spec.md) (§2.1–§2.5 left-factored LL(2) + Pratt EBNF, `TAG_LIT` outcomes, `OpLine` dispatch table, `AttrList` schema, §5 `source` + bounded bag `instances`, §6 library closure) · [`05-agent-mcp-contract.md`](../phase1/05-agent-mcp-contract.md) · [`06-dsl-and-abstraction-benchmark.md`](../phase1/06-dsl-and-abstraction-benchmark.md).  
> **Companion Audit:** [`03-language-review-and-prototype-plan.md`](./03-language-review-and-prototype-plan.md) (`@lang-critic`).

---

## 1. Executive Summary: Preventing an "E-Commerce Checkout DSL"

To verify that `.faro` is a genuinely general architecture, schema, contract, and concurrency specification language rather than an overfitted checkout notation, we authored **one unified, 9-file polyglot platform catalog (`acme-platform`)** spanning **three structurally distinct backend domains** strictly in the revised grammar of [`01-faro-language-spec.md`](./01-faro-language-spec.md):

1. **Domain 1 — Security, PKCE Crypto & Token Rotation (`App::Security::*`, 4 files):**
   - Validates 4-level hierarchical nesting (`App::Security::Authentication::OAuth`), three-tier visibility (`internal` file-private signing keys, `pub(in App::Security)` refresh-family ledger & breach audit sink, `pub` facade re-exports with `opaque` `UserId` and `FamilyId`), **non-Turing-complete black-box crypto contracts** (`spec fn s256_challenge`, `spec fn sha256_token_hash`, time-explicit `verifyAccessToken(auth_token, now_ms)`), and a **falsifiable `k = 2` refresh-token rotation model** (`Active -> Active` multi-refresh + `hold_locks family_row_lock` + `creates_on_fail` breach obligations).
2. **Domain 2 — Cross-Namespace Transactional Saga (`App::Commerce::*`, 2 files):**
   - Validates cross-domain `import App::Security::Authentication as Auth`, opaque `Auth::UserId` keys without illegal cross-datastore foreign keys (`E_CROSS_DATASTORE_FK`), mechanically wired assumptions (`isolation: snapshot(assumes: A_atomic_txn)`, `commit_outcome: known_rollback(assumes: A_commit_outcome_known)`), chainable assumption sets (`* - [...] + [...]`), strict `G4` `err('...')` vs. `env('...')` routing, local-only `@tx_rw` attributes (zero action-at-a-distance `@ledger_transition`), and distinct flat symbol names (`checkout_service`, `submitOrder`, `checkout_flow`).
3. **Domain 3 — Async Event Pipeline, Bounded Bag & Recurring Sources (`App::Pipeline::*`, 3 files):**
   - Validates the **Closed-Kernel Library Seam** via `use std::bus::message` (`RawTelemetry`, `TelemetryDlq`, `BackpressureSignal`) lowered onto `machine(..., instances: 2)` + recurring `source(..., max_events: 2, max_duplicates: 1)` (zero `stream`/`emits` compiler magic!), default `commit_outcome: unknown_on_err` on `admission_kv`, inline record literals in `FaroExpr`, `async_deps` L0 feedback cycle opt-in, **1-line-falsifiable consumer deduplication**, and `max_attempts: 3` DLQ conservation.

**Summary of Post-Critique Revisions (`#58` Fixes Landed):**
- **Falsifiable Machines & Strict Counters (`B1`, `B2`):** Removed all silent counter-clamping `when c < 2` guards (`E_COUNTER_OVERFLOW` on overflow); split `verifyRefreshSlot` + `commitRotatedGeneration` in Domain 1 and `dedup_ledger.claimEvent` + unconstrained `warehouse_writer.appendMetric` in Domain 3 so 1-line deletions (`del refresh_session_flow.hold_locks`, `del process_telemetry_flow.s1_claim_dedup`) genuinely falsify invariants; enabled multi-refresh `'Active' -> 'Active'`.
- **Sound Bounded-Bag + Recurring `source` Bus Model (`B3`, `D1`, `D3`):** Replaced `stream` magic and 1-shot `consume()` with hygienic `RawTelemetry::*` scoping, a 2-instance bag machine, total port transitions (`'NoQueuedMessage'`, `'InvalidAckState'`), and recurring environment `source`s (`telemetry_dispatch`, `backpressure_dispatch`).
- **Wired Assumptions, `G4` Purity & Namespace Hygiene (`B5`–`B8`, `B10`, `C1`, `C2`, `D4`):** Wired every `A_*` assumption to a semantic hook (`0` `W_ASSUMPTION_UNWIRED`); exercised default `unknown_on_err` on `admission_kv`; routed env escalations via `-> env('...')`; added explicit `now_ms` on `verifyAccessToken`; exported `pub type FamilyId = opaque`; eliminated all `component`/`port`/`flow` name collisions; retired `@ledger_transition`.
- **Honest Benchmarks & Illustrative Transcripts (`E1`, `E2`):** Explicitly marked all pre-implementation `faro_what_if` outputs in §6.2 as *illustrative target outputs* and marked estimated implementation token baselines (`est.`) in §6.1.

---

## 2. Root Catalog Layout & Polyglot Target-Code Mapping

### 2.1 Root Catalog Manifest (`faro.toml`)

```toml
[catalog]
name = "acme-platform"
faro = "0.1"
root = ".faro"

[libs]
std = "0.1"

# Optional non-semantic directory hint for coding agents (excluded from contract_digest per G7)
[layout]
style = "hierarchical"
```

### 2.2 Multi-File `.faro` Directory Tree & Strict Namespace `import` DAG

Each `.faro` file declares a single `namespace` matching its path (`E_NAMESPACE_PATH_MISMATCH` otherwise) with a single flat symbol table per file (`E_DUPLICATE_NAME`), while cross-file `import` statements form a **strict DAG** (`0` `E_NAMESPACE_IMPORT_CYCLE` errors):

```text
acme-platform/
├── faro.toml                                           # Root catalog manifest
└── .faro/
    ├── proof.lock.json                                 # CODEOWNERS normative contract digest lock
    ├── app/
    │   ├── security/                                   # ── DOMAIN 1: Security, Crypto & OAuth ──
    │   │   ├── audit.faro                              #   namespace App::Security::Audit
    │   │   ├── tokens.faro                             #   namespace App::Security::Tokens
    │   │   └── authentication/
    │   │       ├── oauth.faro                          #   namespace App::Security::Authentication::OAuth
    │   │       └── mod.faro                            #   namespace App::Security::Authentication (facade)
    │   ├── commerce/                                   # ── DOMAIN 2: Transactional Checkout Saga ──
    │   │   ├── pricing.faro                            #   namespace App::Commerce::Pricing
    │   │   └── checkout.faro                           #   namespace App::Commerce::Checkout
    │   └── pipeline/                                   # ── DOMAIN 3: Async Event Bus & Workers ──
    │       ├── events.faro                             #   namespace App::Pipeline::Events
    │       ├── ingestion.faro                          #   namespace App::Pipeline::Ingestion
    │       └── workers.faro                            #   namespace App::Pipeline::Workers
    ├── views/                                          # Optional UI geometry (ignored by prover)
    │   └── platform.layout.json
    └── bindings/                                       # Optional Phase-2 SCIP bindings sidecar
        └── platform.bindings.yaml
```

```mermaid
flowchart LR
    subgraph D1["Domain 1 · App::Security"]
        AUD["App::Security::Audit<br/>(audit.faro)"]
        TOK["App::Security::Tokens<br/>(tokens.faro)<br/>🔒 internal signing_keys"]
        OAU["App::Security::Authentication::OAuth<br/>(authentication/oauth.faro)"]
        AUT["App::Security::Authentication<br/>(authentication/mod.faro · pub facade)"]
        TOK -->|"import"| AUD
        OAU -->|"import"| AUD
        OAU -->|"import"| TOK
        AUT -->|"pub import"| AUD
        AUT -->|"pub import"| TOK
        AUT -->|"pub import"| OAU
    end

    subgraph D2["Domain 2 · App::Commerce"]
        PRI["App::Commerce::Pricing<br/>(pricing.faro)"]
        CHK["App::Commerce::Checkout<br/>(checkout.faro)"]
        PRI -->|"import CustomerTier"| AUT
        CHK -->|"import as Auth"| AUT
        CHK -->|"import pricing_engine"| PRI
    end

    subgraph D3["Domain 3 · App::Pipeline"]
        EVT["App::Pipeline::Events<br/>(events.faro · message!)"]
        ING["App::Pipeline::Ingestion<br/>(ingestion.faro · source + async_deps)"]
        WRK["App::Pipeline::Workers<br/>(workers.faro · recurring source)"]
        ING -->|"import as Events"| EVT
        WRK -->|"import as Events"| EVT
    end
```

### 2.3 Deterministic Target-Code Layout & Visibility Projection (`G7`)

Note that `.faro`'s default `internal` visibility is **strictly file-private** (never leaking even to child namespaces, unlike Rust's default module privacy), while `pub(in App::Security)` grants subtree visibility:

| `.faro` Namespace & Visibility | Rust (`cargo` workspace) | C# (`.NET 8+` solution) | Go (`go.mod` module) | TypeScript (`pnpm` / ESM) |
| :--- | :--- | :--- | :--- | :--- |
| `App::Security::Audit`<br/>`pub(in App::Security)` `audit_sink` | `src/app/security/audit.rs`<br/>`pub(in crate::app::security)` | `src/App.Security/Audit/`<br/>`internal sealed class AuditSink` | `internal/app/security/internal/audit/` *(compiler-blocked from `commerce`)* | `src/app/security/audit/index.ts` *(unexported by `security/index.ts`)* |
| `App::Security::Tokens`<br/>`internal` `signing_keys`, `key_ring` | `src/app/security/tokens.rs`<br/>private `mod key_ring` | `src/App.Security/Tokens/`<br/>`file` / `private` class | `internal/app/security/internal/tokens/` unexported `keyRing` | `src/app/security/tokens/keyRing.ts` *(file-private)* |
| `App::Security::Authentication::OAuth`<br/>`pub` `oauth_service`, `internal` `pkce` | `src/app/security/authentication/oauth.rs`<br/>`pub struct OAuthService` | `src/App.Security/Authentication/OAuth/`<br/>`public sealed class OAuthService` | `internal/app/security/authentication/oauth/` | `src/app/security/authentication/oauth.ts` |
| `App::Security::Authentication` (`mod.faro`) | `src/app/security/authentication/mod.rs` (`pub use`) | `namespace App.Security.Authentication` (type-forwarding facade) | `internal/app/security/authentication/auth.go` | `src/app/security/authentication/index.ts` (barrel re-export) |
| `App::Commerce::Checkout` | `src/app/commerce/checkout.rs` | `src/App.Commerce/Checkout/` *(separate `.csproj`; cannot see `App.Security` `internal`s)* | `internal/app/commerce/checkout/` | `src/app/commerce/checkout/index.ts` |
| `App::Pipeline::{Events,Ingestion,Workers}` | `src/app/pipeline/{events,ingestion,workers}.rs` | `src/App.Pipeline/{Events,Ingestion,Workers}/` | `internal/app/pipeline/{events,ingestion,workers}/` | `src/app/pipeline/{events,ingestion,workers}/` |

---

## 3. Complete Multi-File `.faro` Examples (All 3 Domains)

Every listing below conforms strictly to [`01-faro-language-spec.md`](./01-faro-language-spec.md) §2.1–§2.5 with all code lines `<= 100` columns.

> [!NOTE]
> **Canonical `faro fmt` Source of Truth (M1 Close-out):** The executable 9-file catalog extracted under [`examples/acme-platform/.faro/`](../../examples/acme-platform/.faro/) is the canonical `faro fmt --check` fixed-point source of truth verified in CI (identical ASTs and item counts; formatting compacted to canonical single-line signatures where `faro fmt` prefers). See [`04-m1-results.md`](./04-m1-results.md) for measured M1 results.

### 3.1 Domain 1 — Security, PKCE Crypto & Token Rotation (`App::Security::*`)

#### File 1 of 9: `.faro/app/security/audit.faro`
```faro
faro 0.1
namespace App::Security::Audit
description "Tamper-evident security audit trail for token replay breaches and auth anomalies."

internal datastore audit_wal: relational(
  isolation: serializable(assumes: A_audit_serializable),
  commit_outcome: known_rollback(assumes: A_audit_rollback_known)
) {
  description "Append-only security audit datastore isolated from application tables."
}

assumptions {
  internal A_audit_serializable:
    "audit_wal executes incident inserts under serializable isolation."
  internal A_audit_rollback_known:
    "Failed audit_wal transactions roll back cleanly without silent late commits."
  pub(in App::Security) A_pager_out_of_band:
    "Out-of-band SecOps emergency pager channel accepts incident alerts during DB outages."
}

pub type UserId = opaque {
  description "Language-neutral principal identifier shared across domains without schema leakage."
}

internal schema security_audit_events @ audit_wal (owner: audit_sink, partition: family_ref) {
  description "Immutable security incident log recording replay detections and family revocations."
  event_id: Id<security_audit_events> @pk
  family_ref: Text(1..128, bytes)
  user_id: UserId
  severity: Enum['WARN', 'CRITICAL']
  reason: Text(1..256, codepoints)
  recorded_at: Instant(ms)
}

pub(in App::Security) obligation SecurityAuditObligation (
  scope: actor_local,
  cleanup_via: audit_sink.recordReplayIncident
) {
  description "Minted on TokenReplayDetected; forbids returning 401 without recording breach."
}

pub(in App::Security) obligation SecurityIncidentEscalated (
  scope: actor_local,
  terminal_allowed_on_err: true
) {
  description "Fallback paging token when primary audit_wal is unreachable during an active breach."
}

pub(in App::Security) component audit_sink modifies [security_audit_events] {
  description "Persists immutable breach audit records and escalates to SecOps paging on DB outage."

  pub(in App::Security) port recordReplayIncident(
    family_ref: Text(1..128, bytes),
    user_id: UserId,
    reason: Text(1..256, codepoints),
    recorded_at: Instant(ms)
  ) -> Unit
    env ['AuditStorageUnavailable']
    effects [writes(security_audit_events)]
    atomic db_txn(audit_wal)
    idempotent(key: [family_ref, reason])
  {
    description "Writes a CRITICAL token-replay row and discharges SecurityAuditObligation."
    discharges_if_active_on_ok: [SecurityAuditObligation]
  }

  pub(in App::Security) compensation port pageSecurityOps(
    family_ref: Text(1..128, bytes),
    reason: Text(1..256, codepoints)
  ) -> Unit
    env []
    effects [external(secops_pager)]
    atomic none
  {
    description "Out-of-band pager sink transforming unhandled audit obligations on DB failure."
    assumes: [A_pager_out_of_band]
    transforms_on_ok: [SecurityAuditObligation] => SecurityIncidentEscalated
  }
}
```

#### File 2 of 9: `.faro/app/security/tokens.faro`
```faro
faro 0.1
namespace App::Security::Tokens
description "Encapsulated signing keys, refresh-token families, and falsifiable rotation store."

import App::Security::Audit as Audit
use std::patterns::{tx_rw, stutter_on_err}

pub(in App::Security) datastore auth_db: relational(
  isolation: serializable(assumes: A_auth_txn_serializable),
  commit_outcome: known_rollback(assumes: A_auth_rollback_known)
) {
  description "Primary security credential and refresh-token family ledger."
}

assumptions {
  pub(in App::Security) A_auth_txn_serializable:
    "auth_db executes family slot checks and updates under serializable isolation."
  pub(in App::Security) A_auth_rollback_known:
    "Failed auth_db transactions roll back cleanly without silent late commits."
  pub(in App::Security) A_refresh_within_ttl:
    "Autonomous refresh-family TTL expiry does not fire mid-turn during active rotation."
  pub(in App::Security) A_edge_denylist_available:
    "Emergency edge revocation cache accepts deny-list pushes when auth_db is unavailable."
}

pub type FamilyId = opaque {
  description "Opaque refresh-token family identifier safe for public OAuth port signatures."
}

pub type AccessToken = distinct Text(32..2048, bytes) {
  description "Signed short-lived bearer JWT presented by callers across service boundaries."
}

pub type RefreshToken = distinct Text(43..256, bytes) {
  description "High-entropy single-use opaque refresh credential rotated on each session renewal."
}

pub type TokenPair = {
  access_token: AccessToken,
  refresh_token: RefreshToken,
  expires_in_sec: Int(60..3600)
} {
  description "Minted access and refresh credential pair returned on login or valid refresh."
}

pub(in App::Security) type PkceAttestation = {
  challenge: Text(43..128, bytes),
  verified: Bool
} {
  description "Capability witness produced by S256 PKCE verification before family creation."
}

pub(in App::Security) spec fn sha256_token_hash(token: RefreshToken) -> Bytes(32..32) {
  description "Uninterpreted SHA-256 digest of a refresh token; plaintext tokens are never stored."
}

internal schema signing_keys @ auth_db (owner: key_ring, partition: global) {
  description "Private signing key handles strictly file-private to App::Security::Tokens."
  kid: Id<signing_keys> @pk
  alg: Enum['EdDSA', 'ES256']
  kms_handle: Bytes(16..128)
  status: Enum['Active', 'VerifyOnly', 'Retired']
}

pub(in App::Security) schema refresh_families @ auth_db (owner: token_store, partition: family_id) {
  description "Per-session refresh-token family tracking active digest, spent digest, and status."
  family_id: FamilyId @pk
  family_ref: Text(1..128, bytes) @uk
  user_id: Audit::UserId
  tier: Enum['STANDARD', 'VIP']
  current_token_hash: Bytes(32..32)
  spent_token_hash: Bytes(32..32)?
  generation: Int(1..10_000) = 1
  status: Enum['Active', 'Compromised', 'Expired']
}

pub(in App::Security) lock family_row_lock (partition: family_id, reentrant: false, rank: 1) {
  description "Per-family row lock held across slot verification and generation commit."
}

pub(in App::Security) obligation RevokeFamilyObligation (
  scope: actor_local,
  cleanup_via: token_store.revokeCompromisedFamily
) {
  description "Minted on TokenReplayDetected; forces immediate family-wide revocation."
}

pub(in App::Security) obligation FamilyRemediationPending (
  scope: actor_local,
  terminal_allowed_on_err: true
) {
  description "Escalation token when auth_db fails during emergency family revocation."
}

pub(in App::Security) invariant single_commit_per_epoch by [token_store] always:
  TokenFamilyLifecycle.epoch_commits in 0..1

pub(in App::Security) invariant compromised_family_revoked_on_replay
  by [token_store] on quiescence
{
  description "Any detected refresh-token replay forces the family into Compromised unless escalated."
  assert:
    TokenFamilyLifecycle.replay_detections >= 1
      implies (TokenFamilyLifecycle.state == 'Compromised'
        || obligation.any_active(FamilyRemediationPending))
}

internal component key_ring modifies [signing_keys] {
  description "Internal KMS/HSM signing adapter; signing_keys cannot leak outside tokens.faro."

  internal port mintSignedPair(
    user_id: Audit::UserId,
    tier: Enum['STANDARD', 'VIP']
  ) -> TokenPair
    env ['KmsUnavailable']
    effects [nondet, reads(signing_keys), external(kms_hsm)]
    atomic none
  {
    description "Generates CSPRNG refresh token and signs EdDSA JWT via KMS without exposing keys."
    ensures_ok: out.expires_in_sec in 60..3600
  }
}

pub(in App::Security) component token_store deps [key_ring] modifies [refresh_families] {
  description "Manages refresh-token family creation, falsifiable two-step rotation, and revocation."

  pub(in App::Security) machine TokenFamilyLifecycle (
    partition: family_id,
    stored_in: refresh_families.status,
    absent: 'None',
    initial: 'None'
  ) {
    description "Supports multi-refresh Active->Active transitions and falsifiable k=2 race checks."
    ghost counter epoch_commits: Int(0..3) = 0
    ghost counter replay_detections: Int(0..3) = 0

    @stutter_on_err(
      verifyRefreshSlot#'FamilyNotFound': ['None'],
      verifyRefreshSlot#'FamilyExpired': ['Expired'],
      verifyRefreshSlot#'FamilyCompromised': ['Compromised'],
      commitRotatedGeneration#'FamilyNotActive': ['None', 'Expired', 'Compromised']
    )

    t_create: 'None' -> 'Active' via createFamily
    t_verify_ok: 'Active' -> 'Active' via verifyRefreshSlot
    t_verify_replay: 'Active' -> 'Active' via err verifyRefreshSlot#'TokenReplayDetected'
      delta(replay_detections: +1)
    t_commit: 'Active' -> 'Active' via commitRotatedGeneration
      delta(epoch_commits: +1)
    t_ttl: 'Active' -> 'Expired' via auto_env refresh_ttl_expired
      inhibited_under [A_refresh_within_ttl]
    t_revoke: ['None', 'Active', 'Compromised', 'Expired'] -> 'Compromised'
      via revokeCompromisedFamily
  }

  @tx_rw(refresh_families, lock: family_row_lock, env: 'AuthDbUnavailable')
  pub(in App::Security) port createFamily(
    family_id: FamilyId,
    family_ref: Text(1..128, bytes),
    user_id: Audit::UserId,
    tier: Enum['STANDARD', 'VIP'],
    initial_refresh: RefreshToken,
    expected_challenge: Text(43..128, bytes),
    pkce: PkceAttestation
  ) -> Row<refresh_families> {
    description "Persists a new Active refresh-token family storing only the SHA-256 digest."
    requires: in.pkce.verified == true && in.pkce.challenge == in.expected_challenge
    ensures_ok:
      out.current_token_hash == sha256_token_hash(in.initial_refresh)
      && is_none(out.spent_token_hash)
  }

  pub(in App::Security) port verifyRefreshSlot(
    family_id: FamilyId,
    presented_refresh: RefreshToken
  ) -> Row<refresh_families>
    fails ['FamilyNotFound', 'FamilyExpired', 'FamilyCompromised', 'TokenReplayDetected']
    env ['AuthDbUnavailable']
    effects [reads(refresh_families)]
    atomic db_txn(auth_db)
  {
    description "Checks presented token hash; raises TokenReplayDetected if hash matches spent slot."
    ensures_ok: out.current_token_hash == sha256_token_hash(in.presented_refresh)
    creates_on_fail: {
      'TokenReplayDetected' => [RevokeFamilyObligation, Audit::SecurityAuditObligation]
    }
  }

  pub(in App::Security) port commitRotatedGeneration(
    family_id: FamilyId,
    presented_refresh: RefreshToken,
    next_refresh: RefreshToken
  ) -> Row<refresh_families>
    fails ['FamilyNotActive']
    env ['AuthDbUnavailable']
    effects [writes(refresh_families)]
    atomic db_txn(auth_db)
  {
    description "Advances generation hash; without family_row_lock across verify+commit, k=2 races!"
    ensures_ok:
      out.spent_token_hash == Some(sha256_token_hash(in.presented_refresh))
      && out.current_token_hash == sha256_token_hash(in.next_refresh)
  }

  @tx_rw(refresh_families, lock: family_row_lock, env: 'AuthDbUnavailable')
  pub(in App::Security) port revokeCompromisedFamily(family_id: FamilyId) -> Unit
    idempotent(key: [family_id])
  {
    description "Transitions the refresh-token family to Compromised, invalidating all descendants."
    discharges_if_active_on_ok: [RevokeFamilyObligation]
  }

  pub(in App::Security) port issueFreshCredentials(
    user_id: Audit::UserId,
    tier: Enum['STANDARD', 'VIP']
  ) -> TokenPair
    env ['KmsUnavailable']
    effects [nondet, external(kms_hsm)]
    atomic none
  {
    description "Delegates to internal key_ring to mint a signed JWT and fresh refresh credential."
    ensures_ok: out.expires_in_sec in 60..3600
  }

  pub(in App::Security) compensation port escalateUnrevokedFamily(family_id: FamilyId) -> Unit
    env []
    effects [external(secops_revocation_cache)]
    atomic none
  {
    description "Pushes emergency family deny-list entry to edge cache if auth_db revocation fails."
    assumes: [A_edge_denylist_available]
    transforms_on_ok: [RevokeFamilyObligation] => FamilyRemediationPending
  }
}
```

#### File 3 of 9: `.faro/app/security/authentication/oauth.faro`
```faro
faro 0.1
namespace App::Security::Authentication::OAuth
description "OAuth 2.0 PKCE authorization-code exchange, JWT verification, and replay-safe refresh."

import App::Security::Audit as Audit
import App::Security::Tokens as Tokens
use std::props::no_active_obligations

assumptions {
  pub A_auth_clock_skew_bounded:
    "Verifier and issuer wall clocks drift by <=30s; local JWK signature check is non-blocking."
  internal A_oauth_actor_no_crash:
    "OAuth handler actor completes in-memory orchestration steps without mid-turn process crash."
  internal A_oauth_fairness:
    "Bounded retry loops on auth_db and audit_wal make progress under weak fairness."
}

pub type CustomerTier = Enum['STANDARD', 'VIP'] {
  description "Verified membership tier embedded in authenticated principal claims."
}

pub type VerifiedActor = {
  user_id: Audit::UserId,
  tier: CustomerTier,
  verified: Bool
} {
  description "Authenticated caller principal returned across domain boundaries after JWT check."
}

pub spec fn s256_challenge(code_verifier: Text(43..128, bytes)) -> Text(43..128, bytes) {
  description "RFC 7636 S256 function BASE64URL_NO_PAD(SHA-256(ASCII(code_verifier)))."
}

internal component pkce {
  description "Pure black-box RFC 7636 S256 PKCE verifier implemented in target language stdlib."

  internal port verifyS256(
    code_verifier: Text(43..128, bytes),
    expected_challenge: Text(43..128, bytes)
  ) -> Tokens::PkceAttestation
    fails [
      'InvalidVerifierCharset',
      'PkceChallengeMismatch' when s256_challenge(in.code_verifier) != in.expected_challenge
    ]
    effects [pure]
    atomic none
  {
    description "Computes S256(code_verifier) and constant-time compares to expected_challenge."
    requires: len_bytes(in.code_verifier) >= 43 && len_bytes(in.expected_challenge) >= 43
    ok_when: s256_challenge(in.code_verifier) == in.expected_challenge
    ensures_ok:
      out.verified == true
      && out.challenge == in.expected_challenge
      && s256_challenge(in.code_verifier) == in.expected_challenge
  }
}

pub invariant pkce_verified_before_family_create
  by [oauth_service] on invoke Tokens::token_store.createFamily
{
  description "Authorization-code exchange must pass a verified S256 PKCE attestation."
  assert: in.pkce.verified == true && in.pkce.challenge == in.expected_challenge
}

internal invariant no_leaked_breach_obligations by [oauth_service] on terminal_exit =
  no_active_obligations([Tokens::RevokeFamilyObligation, Audit::SecurityAuditObligation])

pub component oauth_service deps [pkce, Tokens::token_store, Audit::audit_sink] {
  description "Public OAuth 2.0 boundary for access-token verification, PKCE exchange, and refresh."

  pub port verifyAccessToken(
    auth_token: Tokens::AccessToken,
    now_ms: Instant(ms)
  ) -> VerifiedActor
    fails ['SessionExpired', 'Unauthorized']
    env []
    effects [pure, external(local_jwk_verifier)]
    atomic none
  {
    description "Pure in (auth_token, now_ms) JWS signature and expiry check under <=30s skew."
    assumes: [A_auth_clock_skew_bounded]
    ensures_ok: out.verified == true
  }

  pub port exchangeAuthorizationCode(
    family_id: Tokens::FamilyId,
    family_ref: Text(1..128, bytes),
    user_id: Audit::UserId,
    tier: CustomerTier,
    stored_challenge: Text(43..128, bytes),
    code_verifier: Text(43..128, bytes)
  ) -> Tokens::TokenPair
    fails ['InvalidVerifierCharset', 'PkceChallengeMismatch']
    env ['KmsUnavailable', 'AuthDbUnavailable']
    atomic none
  {
    description "Verifies RFC 7636 S256 PKCE proof before minting credentials and creating family."
    requires: len_bytes(in.code_verifier) >= 43 && len_bytes(in.stored_challenge) >= 43
    ensures_ok: out.expires_in_sec >= 60
  }

  pub port refreshSession(
    family_id: Tokens::FamilyId,
    family_ref: Text(1..128, bytes),
    user_id: Audit::UserId,
    tier: CustomerTier,
    presented_refresh: Tokens::RefreshToken,
    now_ms: Instant(ms)
  ) -> Tokens::TokenPair
    fails [
      'FamilyNotFound',
      'FamilyExpired',
      'FamilyCompromised',
      'FamilyNotActive',
      'TokenReplayDetected'
    ]
    env ['KmsUnavailable', 'AuthDbUnavailable', 'BreachRemediationEscalated']
    atomic none
  {
    description "Serializes verify+commit under family_row_lock; revokes and audits on replay."
  }
}

flow exchange_code_flow : exemplary for oauth_service.exchangeAuthorizationCode {
  description "Verifies S256 PKCE challenge first, then mints credentials and creates family."
  concurrency(
    partition_key: family_id,
    conflicts: [exchange_code_flow],
    max_actors: 1,
    crash_model: none(assumes: A_oauth_actor_no_crash),
    assumes: [
      A_oauth_actor_no_crash,
      Tokens::A_auth_txn_serializable,
      Tokens::A_auth_rollback_known,
      Tokens::A_refresh_within_ttl
    ]
  )
  enforces [pkce_verified_before_family_create, no_leaked_breach_obligations]

  steps {
    s1_verify_pkce: proof = pkce.verifyS256(
      code_verifier: req.code_verifier,
      expected_challenge: req.stored_challenge
    ) ?fail['InvalidVerifierCharset', 'PkceChallengeMismatch']

    s2_mint_pair: creds = Tokens::token_store.issueFreshCredentials(
      user_id: req.user_id,
      tier: req.tier
    ) ?env['KmsUnavailable']

    s3_create_family: _ = Tokens::token_store.createFamily(
      family_id: req.family_id,
      family_ref: req.family_ref,
      user_id: req.user_id,
      tier: req.tier,
      initial_refresh: creds.refresh_token,
      expected_challenge: req.stored_challenge,
      pkce: proof
    ) -> ok(creds) ?env['AuthDbUnavailable']
  }
}

flow refresh_session_flow : exemplary for oauth_service.refreshSession {
  description "Holds family_row_lock across verify+commit (outside KMS I/O) and remediates replays."
  concurrency(
    partition_key: family_id,
    conflicts: [refresh_session_flow],
    max_actors: 2,
    crash_model: none(assumes: A_oauth_actor_no_crash),
    liveness: fair(assumes: A_oauth_fairness),
    assumes: [
      A_oauth_actor_no_crash,
      A_oauth_fairness,
      Tokens::A_auth_txn_serializable,
      Tokens::A_auth_rollback_known,
      Tokens::A_refresh_within_ttl,
      Tokens::A_edge_denylist_available,
      Audit::A_pager_out_of_band
    ]
  )
  hold_locks Tokens::family_row_lock from s2_verify_slot to s3_commit_rotation
  enforces [
    Tokens::single_commit_per_epoch,
    Tokens::compromised_family_revoked_on_replay,
    no_leaked_breach_obligations
  ]

  steps {
    s1_mint_next: candidate = Tokens::token_store.issueFreshCredentials(
      user_id: req.user_id,
      tier: req.tier
    ) ?env['KmsUnavailable']

    s2_verify_slot: _ = Tokens::token_store.verifyRefreshSlot(
      family_id: req.family_id,
      presented_refresh: req.presented_refresh
    ) ?fail['FamilyNotFound', 'FamilyExpired', 'FamilyCompromised']
      ?env['AuthDbUnavailable']
      on_fail { 'TokenReplayDetected' => c1_revoke_compromised_family }

    s3_commit_rotation: _ = Tokens::token_store.commitRotatedGeneration(
      family_id: req.family_id,
      presented_refresh: req.presented_refresh,
      next_refresh: candidate.refresh_token
    ) -> ok(candidate)
      ?fail['FamilyNotActive']
      ?env['AuthDbUnavailable']
  }

  compensate {
    c1_revoke_compromised_family: Tokens::token_store.revokeCompromisedFamily(
      family_id: req.family_id
    ) retry(env: ['AuthDbUnavailable'], max_attempts: 2) -> c2_audit_replay
      on_env { 'AuthDbUnavailable' => c3_escalate_revocation }

    c2_audit_replay: Audit::audit_sink.recordReplayIncident(
      family_ref: req.family_ref,
      user_id: req.user_id,
      reason: "refresh_token_replay_detected_family_revoked",
      recorded_at: req.now_ms
    ) retry(env: ['AuditStorageUnavailable'], max_attempts: 2) -> when
      c1_revoke_compromised_family.outcome == 'AuthDbUnavailable'
        => env('BreachRemediationEscalated')
      | else => err('TokenReplayDetected')
      on_env { 'AuditStorageUnavailable' => c4_page_secops }

    c3_escalate_revocation: Tokens::token_store.escalateUnrevokedFamily(
      family_id: req.family_id
    ) -> c2_audit_replay

    c4_page_secops: Audit::audit_sink.pageSecurityOps(
      family_ref: req.family_ref,
      reason: "audit_wal_unavailable_during_token_replay"
    ) -> env('BreachRemediationEscalated')
  }
}
```

#### File 4 of 9: `.faro/app/security/authentication/mod.faro`
```faro
faro 0.1
namespace App::Security::Authentication
description "Public authentication facade re-exporting opaque IDs, credentials, and OAuth boundary."

pub import App::Security::Audit::{UserId}
pub import App::Security::Tokens::{FamilyId, AccessToken, RefreshToken, TokenPair}
pub import App::Security::Authentication::OAuth::{
  CustomerTier,
  VerifiedActor,
  A_auth_clock_skew_bounded,
  oauth_service
}
```

> [!IMPORTANT]
> **Why Domain 1 Is Genuinely Falsifiable & Sound (`B1`, `B2`, `B8`, `C1`):**
> - **Multi-Refresh + 1-Line Race Falsifiability (`B1`):** Valid renewals transition `'Active' -> 'Active'`, supporting arbitrarily long-lived sessions. Because `verifyRefreshSlot` (read) and `commitRotatedGeneration` (write) are separate ports serialized by `hold_locks Tokens::family_row_lock from s2_verify_slot to s3_commit_rotation`, deleting `hold_locks` immediately allows two `k = 2` actors to pass `verifyRefreshSlot` concurrently and drive `epoch_commits` to `2` (violating `single_commit_per_epoch`), without touching the state machine!
> - **Time-Explicit Purity (`B8`) & Opaque Public IDs (`C1`):** `verifyAccessToken(auth_token, now_ms)` takes explicit `now_ms: Instant(ms)` so `effects [pure]` congruence never conflates token validity across timestamps, and `pub type FamilyId = opaque` keeps `pub(in App::Security) schema refresh_families` completely out of public OAuth signatures (`0` `E_PRIVATE_IN_PUBLIC_SIGNATURE`).

---

### 3.2 Domain 2 — Cross-Namespace Transactional Saga (`App::Commerce::*`)

#### File 5 of 9: `.faro/app/commerce/pricing.faro`
```faro
faro 0.1
namespace App::Commerce::Pricing
description "Pure cart pricing, VIP tier promotion rules, and bounded discount calculation."

import App::Security::Authentication::{CustomerTier}

pub type PricedCart = {
  total_cents: Int(1..10_000_000)
} {
  description "Validated positive cart total ready for stock reservation and PSP capture."
}

pub component pricing_engine {
  description "Pure pricing rules computing VIP promotions, clamped discounts, and cart totals."

  pub port vipPromo(tier: CustomerTier) -> Int(0..50) effects [pure] atomic none {
    description "Computes baseline promotional percentage for VIP vs STANDARD customers."
    ensures_ok:
      (in.tier == 'VIP' implies (out >= 10 && out <= 50))
      && (in.tier == 'STANDARD' implies out == 0)
  }

  pub port applyDiscount(discount: Int(0..50)) -> Int(0..50) effects [pure] atomic none {
    description "Validates clamped effective discount percentage in [0, 50]."
    requires: in.discount in 0..50
    ensures_ok: out == in.discount
  }

  pub port priceCart(
    raw_subtotal_cents: Int(0..10_000_000),
    discount_pct: Int(0..50)
  ) -> PricedCart
    fails [
      'EmptyCart' when in.raw_subtotal_cents == 0,
      'ZeroAmountCart' when in.raw_subtotal_cents == 0
    ]
    effects [pure]
    atomic none
  {
    description "Applies discount to subtotal and rejects empty or zero-cent carts before charge."
    requires: in.raw_subtotal_cents >= 0 && in.discount_pct in 0..50
    ok_when: in.raw_subtotal_cents >= 1
    ensures_ok: out.total_cents >= 1 && out.total_cents <= in.raw_subtotal_cents
  }
}
```

#### File 6 of 9: `.faro/app/commerce/checkout.faro`
```faro
faro 0.1
namespace App::Commerce::Checkout
description "Transactional order checkout and refund saga importing App::Security::Authentication."

import App::Security::Authentication as Auth
import App::Commerce::Pricing::{pricing_engine, PricedCart}
use std::patterns::{
  two_phase_lease,
  stutter_on_err,
  tx_ro,
  tx_rw,
  idempotent_external,
  reconcile_outbox
}
use std::props::{
  bounded_counter,
  require_states,
  no_active_obligations,
  conservation_table
}

internal datastore commerce_db: relational(
  isolation: snapshot(assumes: A_atomic_txn),
  commit_outcome: known_rollback(assumes: A_commit_outcome_known)
) {
  description "Transactional relational store for commerce discounts, holds, orders, and outbox."
}

assumptions {
  pub A_no_process_crash:
    "Checkout coordinator actor does not crash mid-turn between non-durable orchestration steps."
  pub A_atomic_txn:
    "db_txn(commerce_db) executes atomically under snapshot or stricter isolation."
  pub A_commit_outcome_known:
    "commerce_db rolls back failed transactions cleanly without silent late commits."
  pub A_idempotent_psp:
    "External PSP deduplicates charge and refund retries sharing (order_id, idem_key)."
  pub A_remote_settles_before_next_call:
    "Timed-out PSP calls settle before subsequent same-order refund, or late captures are fenced."
  pub A_hold_ttl_exceeds_checkout_sla:
    "Autonomous inventory hold TTL expiry does not fire between reserveStock and commitStock."
  pub A_wal:
    "Append-only outbox write enqueueReconciliation succeeds when automated compensations fail."
  pub A_fairness:
    "Weak scheduler and network fairness holds across bounded retry attempts."
}

internal schema customer_perks @ commerce_db (owner: perk_directory, partition: user_id) {
  description "Commerce-owned discount preferences keyed by opaque Auth::UserId (no cross-DB FK)."
  user_id: Auth::UserId @pk
  discount_pct: Int(0..100)?
}

internal schema inventory_holds @ commerce_db (owner: inventory, partition: order_id) {
  description "Per-order stock reservation leases tracking held, committed, released, or expired."
  hold_id: Id<inventory_holds> @pk
  order_id: Id<orders> @uk
  status: Enum['Held', 'Committed', 'Released', 'Expired']
}

pub schema orders @ commerce_db (owner: order_ledger, partition: order_id) {
  description "Authoritative order ledger linking opaque customer ID, stock hold, and amount."
  order_id: Id<orders> @pk
  user_id: Auth::UserId
  hold_id: Id<inventory_holds> @fk(inventory_holds.hold_id)
  amount_cents: Int(1..10_000_000)
  status: Enum['Confirmed', 'Refunding', 'Refunded', 'RefundFailed']
}

pub schema payments @ commerce_db (owner: payment, partition: order_id) {
  description "Payment capture and refund ledger deduplicated by (order_id, idem_key)."
  payment_id: Id<payments> @pk
  order_id: Id<orders>
  idem_key: Text(1..128, bytes)
  amount_cents: Int(1..10_000_000)
  status: Enum['Captured', 'Refunded']
  @uk(order_id, idem_key)
}

pub schema reconciliation_outbox @ commerce_db (owner: order_ledger, partition: order_id) {
  description "Durable manual-reconciliation tickets written when automated compensation fails."
  ticket_id: Id<reconciliation_outbox> @pk
  order_id: Id<orders> @uk
  reason: Text(1..128, codepoints)
  created_at: Instant(ms)
}

internal lock order_row (partition: order_id, reentrant: false, rank: 1)
internal lock inventory_hold (partition: order_id, reentrant: false, rank: 2)

internal obligation StockObligation (scope: actor_local, cleanup_via: inventory.releaseStock)
internal obligation ChargeObligation (scope: actor_local, cleanup_via: payment.refundPayment)
internal obligation RefundInFlight (scope: actor_local, cleanup_via: order_ledger.abortRefund)
internal obligation ReconciliationPending (scope: actor_local, terminal_allowed_on_err: true)

internal invariant verified_and_held_before_charge by [checkout_service] on invoke payment.charge:
  in.actor.verified == true && in.amount_cents >= 1 && HoldLifecycle.state == 'Held'

internal invariant persist_requires_committed_and_captured
  by [checkout_service] on invoke order_ledger.persistConfirmed =
    require_states(HoldLifecycle: 'Committed', ChargeLifecycle: 'Captured')

internal invariant refund_completion_consistency
  by [checkout_service] on invoke order_ledger.completeRefund =
    require_states(ChargeLifecycle: 'Refunded', HoldLifecycle: 'Released')

internal invariant refund_abort_consistency
  by [checkout_service] on invoke order_ledger.abortRefund =
    require_states(ChargeLifecycle: 'Captured', HoldLifecycle: 'Committed')

pub invariant no_double_charge by [checkout_service, payment] always =
  bounded_counter(ChargeLifecycle.net_captures, 0..1)

pub invariant no_double_refund by [checkout_service, payment] always =
  bounded_counter(ChargeLifecycle.refund_count, 0..1)

internal invariant no_unhandled_actor_obligations by [checkout_service] on terminal_exit =
  no_active_obligations([StockObligation, ChargeObligation, RefundInFlight])

pub invariant order_settlement_conservation
  by [checkout_service] on quiescence = conservation_table(
    cols: [
      OrderLifecycle.state,
      HoldLifecycle.state,
      ChargeLifecycle.state,
      ChargeLifecycle.net_captures
    ],
    rows: [
      ['None',         ['None', 'Released'], *,          0],
      ['Confirmed',    'Committed',          'Captured', 1],
      ['Refunded',     'Released',           'Refunded', 0],
      ['RefundFailed', 'Committed',          'Captured', 1]
    ],
    or_escalated: ReconciliationPending
  )

internal component perk_directory modifies [customer_perks] {
  description "Loads optional commerce-specific personal discount overrides for authenticated users."

  @tx_ro(customer_perks, env: 'StorageUnavailable')
  internal port getCustomerPerks(...customer_perks[user_id]) -> Row<customer_perks>
    fails ['CustomerNotFound']
  {
    ensures_ok: out.user_id == in.user_id
  }
}

internal component inventory modifies [inventory_holds] {
  description "Manages two-phase stock reservation leases, final commits, and idempotent releases."

  internal machine HoldLifecycle = two_phase_lease(
    partition: order_id,
    stored_in: inventory_holds.status,
    absent: 'None',
    reserve: reserveStock(empty_err: 'OutOfStock', dup_err: 'DuplicateOrderHold'),
    commit: commitStock(expired_err: 'HoldExpired'),
    release: releaseStock,
    ttl_event: hold_ttl_expired,
    inhibited_under: [A_hold_ttl_exceeds_checkout_sla]
  )

  @tx_rw(inventory_holds, lock: inventory_hold, env: 'InventoryUnavailable')
  internal port reserveStock(
    ...inventory_holds[order_id],
    cart: PricedCart
  ) -> inventory_holds[hold_id, order_id]
    fails ['OutOfStock', 'DuplicateOrderHold']
  {
    creates_on_ok: [StockObligation]
  }

  @tx_rw(inventory_holds, lock: inventory_hold, env: 'StorageUnavailable')
  internal port commitStock(...inventory_holds[order_id, hold_id]) -> inventory_holds[hold_id]
    fails ['HoldExpired']

  @tx_rw(inventory_holds, lock: inventory_hold, env: 'StorageUnavailable')
  internal port releaseStock(...inventory_holds[order_id, hold_id]) -> Unit
    idempotent(key: [order_id, hold_id])
  {
    discharges_if_active_on_ok: [StockObligation]
  }
}

internal component payment modifies [payments] {
  description "Executes idempotent PSP captures and refunds under ambiguous network timeout choices."

  internal machine ChargeLifecycle (
    partition: order_id,
    stored_in: payments.status,
    absent: 'Uncharged',
    initial: 'Uncharged'
  ) {
    ghost counter net_captures: Int(0..3) = 0
    ghost counter refund_count: Int(0..3) = 0

    @stutter_on_err(
      charge#'CardDeclined': ['Uncharged'],
      refundPayment#'RefundRejected': ['Uncharged', 'Captured']
    )

    t_capture: ['Uncharged', 'Captured'] -> 'Captured' via charge delta(net_captures: +1)
    t_refund_noop: 'Uncharged' -> 'Uncharged' via refundPayment
    t_refund_cap: 'Captured' -> 'Refunded' via refundPayment
      delta(net_captures: -1, refund_count: +1)
    t_refund_dup: 'Refunded' -> 'Refunded' via refundPayment delta(refund_count: +1)
  }

  @idempotent_external(
    psp: payment_psp,
    writes: payments,
    env: 'GatewayTimeout',
    env_from: ['Uncharged', 'Captured'],
    idem_key: [order_id, idem_key],
    assumes: [A_idempotent_psp, A_remote_settles_before_next_call]
  )
  internal port charge(
    ...payments[order_id, amount_cents, idem_key],
    actor: Auth::VerifiedActor,
    ...orders[hold_id]
  ) -> payments[payment_id]
    fails ['CardDeclined']
  {
    requires: in.actor.verified == true && in.amount_cents >= 1
    creates_on_ok: [ChargeObligation]
    creates_on_env: { 'GatewayTimeout' => [ChargeObligation] }
  }

  @idempotent_external(
    psp: payment_psp,
    writes: payments,
    env: 'GatewayTimeout',
    env_from: ['Uncharged', 'Captured', 'Refunded'],
    idem_key: [order_id, idem_key],
    assumes: [A_idempotent_psp, A_remote_settles_before_next_call]
  )
  internal port refundPayment(...payments[order_id, idem_key]) -> Unit
    fails ['RefundRejected']
  {
    discharges_if_active_on_ok: [ChargeObligation]
  }
}

internal component order_ledger modifies [orders, reconciliation_outbox] {
  description "Persists confirmed orders, coordinates refund states, and writes outbox tickets."

  internal machine OrderLifecycle (
    partition: order_id,
    stored_in: orders.status,
    absent: 'None',
    initial: 'None'
  ) {
    @stutter_on_err(
      beginRefund#'OrderNotFound': ['None'],
      beginRefund#'OrderNotRefundable': ['Refunding', 'Refunded']
    )

    t_confirm: ['None', 'Confirmed'] -> 'Confirmed' via persistConfirmed
    t_begin_refund: ['Confirmed', 'RefundFailed'] -> 'Refunding' via beginRefund
    t_complete_refund: 'Refunding' -> 'Refunded' via completeRefund
    t_abort_refund: 'Refunding' -> 'RefundFailed' via abortRefund
  }

  @tx_rw(orders, lock: order_row, env: 'LedgerWriteFailed')
  internal port persistConfirmed(
    ...orders[order_id, user_id, hold_id, amount_cents],
    ...payments[payment_id]
  ) -> Row<orders>
    idempotent(key: [order_id])
  {
    discharges_on_ok: [StockObligation, ChargeObligation]
  }

  @tx_rw(orders, lock: order_row, env: 'LedgerWriteFailed')
  internal port beginRefund(...orders[order_id]) -> Row<orders>
    fails ['OrderNotFound', 'OrderNotRefundable']
  {
    creates_on_ok: [RefundInFlight]
  }

  @tx_rw(orders, lock: order_row, env: 'LedgerWriteFailed')
  internal port completeRefund(...orders[order_id]) -> Row<orders> {
    discharges_on_ok: [RefundInFlight]
  }

  @tx_rw(orders, lock: order_row, env: 'LedgerWriteFailed')
  internal port abortRefund(...orders[order_id]) -> Row<orders> {
    discharges_if_active_on_ok: [RefundInFlight]
  }

  @reconcile_outbox(
    table: reconciliation_outbox,
    lock: order_row,
    assumes: [A_wal],
    transforms: [StockObligation, ChargeObligation, RefundInFlight] => ReconciliationPending
  )
  internal compensation port enqueueReconciliation(
    ...reconciliation_outbox[order_id, reason],
    now_ms: Instant(ms)
  ) -> reconciliation_outbox[ticket_id]
    env []
}

pub component checkout_service deps [
  Auth::oauth_service,
  perk_directory,
  pricing_engine,
  inventory,
  payment,
  order_ledger
] {
  description "Public checkout orchestrator verifying cross-domain Auth tokens and running sagas."

  pub port submitOrder(
    ...orders[order_id],
    auth_token: Auth::AccessToken,
    raw_subtotal_cents: Int(0..10_000_000),
    charge_idem_key: payments.idem_key,
    refund_idem_key: payments.idem_key,
    now_ms: Instant(ms)
  ) -> Row<orders>
    fails [
      'SessionExpired',
      'Unauthorized',
      'CustomerNotFound',
      'EmptyCart',
      'ZeroAmountCart',
      'OutOfStock',
      'DuplicateOrderHold',
      'CheckoutAborted'
    ]
    env ['StorageUnavailable', 'InventoryUnavailable', 'ReconciliationEscalated']
    atomic none
  {
    description "Verifies caller JWT via App::Security, reserves stock, charges PSP, and persists."
    assumes: [
      Auth::A_auth_clock_skew_bounded,
      A_no_process_crash,
      A_atomic_txn,
      A_commit_outcome_known,
      A_idempotent_psp,
      A_remote_settles_before_next_call,
      A_hold_ttl_exceeds_checkout_sla,
      A_wal,
      A_fairness
    ]
  }

  pub port refundOrder(
    ...orders[order_id],
    auth_token: Auth::AccessToken,
    refund_idem_key: payments.idem_key,
    now_ms: Instant(ms)
  ) -> Row<orders>
    fails [
      'SessionExpired',
      'Unauthorized',
      'OrderNotFound',
      'OrderNotRefundable',
      'RefundRejected'
    ]
    env ['LedgerWriteFailed', 'ReconciliationEscalated']
    atomic none
  {
    description "Executes full customer refund with lock-free PSP call and outbox escalation."
    assumes: * - [A_hold_ttl_exceeds_checkout_sla] + [Auth::A_auth_clock_skew_bounded]
  }
}

flow checkout_flow : exemplary for checkout_service.submitOrder {
  description "Purchase witness: cross-domain JWT check, Option narrowing, 2PC hold + PSP."
  concurrency(
    partition_key: order_id,
    conflicts: [checkout_flow, refund_flow],
    max_actors: 2,
    crash_model: none(assumes: A_no_process_crash),
    liveness: fair(assumes: A_fairness),
    assumes: * + [Auth::A_auth_clock_skew_bounded]
  )
  enforces [
    verified_and_held_before_charge,
    persist_requires_committed_and_captured,
    no_double_charge,
    no_double_refund,
    no_unhandled_actor_obligations,
    order_settlement_conservation
  ]

  steps {
    s1_verify_auth: actor = Auth::oauth_service.verifyAccessToken(
      auth_token: req.auth_token,
      now_ms: req.now_ms
    ) ?fail['SessionExpired', 'Unauthorized']

    s2_load_perks: perks = perk_directory.getCustomerPerks(
      user_id: actor.user_id
    ) ?fail['CustomerNotFound'] ?env['StorageUnavailable']

    s2a_vip_promo: promo_pct = pricing_engine.vipPromo(tier: actor.tier)

    s2b_apply_discount: eff_pct = pricing_engine.applyDiscount(
      discount: min(max(unwrap_or(perks.discount_pct, 0), promo_pct), 50)
    )

    s2c_price_cart: cart = pricing_engine.priceCart(
      raw_subtotal_cents: req.raw_subtotal_cents,
      discount_pct: eff_pct
    ) ?fail['EmptyCart', 'ZeroAmountCart']

    s3_reserve_stock: hold = inventory.reserveStock(
      order_id: req.order_id,
      cart: cart
    ) ?fail['OutOfStock', 'DuplicateOrderHold'] ?env['InventoryUnavailable']

    s4_charge_payment: charge_res = payment.charge(
      order_id: req.order_id,
      amount_cents: cart.total_cents,
      idem_key: req.charge_idem_key,
      actor: actor,
      hold_id: hold.hold_id
    ) retry(env: ['GatewayTimeout'], max_attempts: 2)
      on_fail { 'CardDeclined' => c1_release_stock }
      on_env { 'GatewayTimeout' => c2_refund_payment }

    s5_commit_stock: _ = inventory.commitStock(
      order_id: req.order_id,
      hold_id: hold.hold_id
    ) retry(env: ['StorageUnavailable'], max_attempts: 2)
      on_fail { 'HoldExpired' => c2_refund_payment }
      on_env { 'StorageUnavailable' => c2_refund_payment }

    s6_persist_order: confirmed = order_ledger.persistConfirmed(
      order_id: req.order_id,
      user_id: actor.user_id,
      hold_id: hold.hold_id,
      amount_cents: cart.total_cents,
      payment_id: charge_res.payment_id
    ) -> ok(confirmed)
      on_env { 'LedgerWriteFailed' => c2_refund_payment }
  }

  compensate {
    c2_refund_payment: payment.refundPayment(
      order_id: req.order_id,
      idem_key: req.refund_idem_key
    ) retry(env: ['GatewayTimeout'], max_attempts: 2) -> c1_release_stock
      on_fail { 'RefundRejected' => c1_release_stock }
      on_env { 'GatewayTimeout' => c1_release_stock }

    c1_release_stock: inventory.releaseStock(
      order_id: req.order_id,
      hold_id: hold.hold_id
    ) retry(env: ['StorageUnavailable'], max_attempts: 2) -> when
      c2_refund_payment.outcome in ['RefundRejected', 'GatewayTimeout']
        => c3_escalate_reconciliation
      | else => err('CheckoutAborted')
      on_env { 'StorageUnavailable' => c3_escalate_reconciliation }

    c3_escalate_reconciliation: _ = order_ledger.enqueueReconciliation(
      order_id: req.order_id,
      reason: "checkout_compensation_incomplete",
      now_ms: req.now_ms
    ) -> env('ReconciliationEscalated')
  }
}

flow refund_flow : exemplary for checkout_service.refundOrder {
  description "Customer-initiated full refund: mark Refunding, refund PSP, release stock, finalize."
  concurrency(
    partition_key: order_id,
    conflicts: [checkout_flow, refund_flow],
    max_actors: 2,
    crash_model: none(assumes: A_no_process_crash),
    liveness: fair(assumes: A_fairness),
    assumes: * - [A_hold_ttl_exceeds_checkout_sla] + [Auth::A_auth_clock_skew_bounded]
  )
  enforces [
    refund_completion_consistency,
    refund_abort_consistency,
    no_double_charge,
    no_double_refund,
    no_unhandled_actor_obligations,
    order_settlement_conservation
  ]

  steps {
    r1_verify_auth: _ = Auth::oauth_service.verifyAccessToken(
      auth_token: req.auth_token,
      now_ms: req.now_ms
    ) ?fail['SessionExpired', 'Unauthorized']

    r2_begin_refund: ord = order_ledger.beginRefund(
      order_id: req.order_id
    ) ?fail['OrderNotFound', 'OrderNotRefundable'] ?env['LedgerWriteFailed']

    r3_refund_payment: payment.refundPayment(
      order_id: req.order_id,
      idem_key: req.refund_idem_key
    ) retry(env: ['GatewayTimeout'], max_attempts: 2)
      on_fail { 'RefundRejected' => rc1_abort_refund }
      on_env { 'GatewayTimeout' => rc1b_try_abort_before_escalate }

    r4_release_stock: inventory.releaseStock(
      order_id: req.order_id,
      hold_id: ord.hold_id
    ) retry(env: ['StorageUnavailable'], max_attempts: 2)
      on_env { 'StorageUnavailable' => rc1b_try_abort_before_escalate }

    r5_complete_refund: done_ord = order_ledger.completeRefund(
      order_id: req.order_id
    ) -> ok(done_ord)
      on_env { 'LedgerWriteFailed' => rc1b_try_abort_before_escalate }
  }

  compensate {
    rc1_abort_refund: _ = order_ledger.abortRefund(
      order_id: req.order_id
    ) -> err('RefundRejected')
      on_env { 'LedgerWriteFailed' => rc2_escalate_reconciliation }

    rc1b_try_abort_before_escalate: _ = order_ledger.abortRefund(
      order_id: req.order_id
    ) -> rc2_escalate_reconciliation
      on_env { 'LedgerWriteFailed' => rc2_escalate_reconciliation }

    rc2_escalate_reconciliation: _ = order_ledger.enqueueReconciliation(
      order_id: req.order_id,
      reason: "refund_compensation_incomplete",
      now_ms: req.now_ms
    ) -> env('ReconciliationEscalated')
  }
}
```

> [!TIP]
> **Improvements Over Single-File `06`:**
> - **Zero Action-at-a-Distance Attributes (`D4`):** Legacy `@ledger_transition` is retired; `OrderLifecycle` owns all four named state transitions (`t_confirm`..`t_abort_refund`) in one place while ports carry local-only `@tx_rw`.
> - **Mechanically Wired Assumptions (`B5`) & `E_UNATTEMPTED_CLEANUP` Compliance (`B9`):** Every one of the 8 commerce assumptions attaches to a concrete semantic hook (`snapshot(assumes: A_atomic_txn)`, `known_rollback(assumes: A_commit_outcome_known)`, `crash_model: none(assumes: A_no_process_crash)`, `liveness: fair(assumes: A_fairness)`, `inhibited_under`, `idempotent`, `reconcile_outbox`), and `refund_flow` attempts `rc1b_try_abort_before_escalate` (`cleanup_via: order_ledger.abortRefund`) before escalating `RefundInFlight`.

---

### 3.3 Domain 3 — Async Event Pipeline, Bounded Bag & Recurring Sources (`App::Pipeline::*`)

#### File 7 of 9: `.faro/app/pipeline/events.faro`
```faro
faro 0.1
namespace App::Pipeline::Events
description "Hygienic std::bus::message contracts, DLQ, and feedback topics (zero stream magic)."

use std::bus::message

assumptions {
  pub A_broker_durable:
    "Message broker persists acknowledged publishes across failovers without silent drop."
  pub A_dlq_durable:
    "Dead-letter topic TelemetryDlq durably records poison-pill and retry-exhausted envelopes."
  pub A_broker_fairness:
    "Broker dispatches queued bag slots under weak fairness across recurring consumer turns."
}

pub type EventId = distinct Text(16..64, bytes) {
  description "Producer-assigned telemetry event key used for consumer deduplication."
}

pub type DeviceId = distinct Text(4..64, bytes) {
  description "Hardware sensor identifier originating raw binary telemetry frames."
}

pub type DeadLetterRecord = {
  event_id: EventId,
  device_id: DeviceId,
  reason: Text(1..256, codepoints),
  failed_at: Instant(ms)
} {
  description "Diagnostic poison-pill envelope persisted in TelemetryDlq."
}

pub message! TelemetryDlq (
  delivery: at_least_once,
  ordering: unordered,
  terminal: true,
  partition: event_id,
  assumes: [A_dlq_durable]
) {
  description "Terminal dead-letter queue capturing unprocessable or retry-exhausted frames."
  payload: DeadLetterRecord
}

pub message! RawTelemetry (
  delivery: at_least_once,
  ordering: unordered,
  max_attempts: 3,
  dlq: TelemetryDlq,
  partition: event_id,
  assumes: [A_broker_durable, A_dlq_durable, A_broker_fairness]
) {
  description "At-least-once raw sensor stream (2-slot bag, max_attempts: 3, mandatory DLQ)."
  payload: {
    event_id: EventId,
    device_id: DeviceId,
    shard_id: Int(0..63),
    sample_count: Int(1..1000),
    raw_frame: Bytes(1..65_536),
    emitted_at: Instant(ms)
  }
}

pub message! BackpressureSignal (
  delivery: at_most_once,
  ordering: unordered,
  terminal: true,
  partition: shard_id,
  assumes: [A_broker_fairness]
) {
  description "Advisory async feedback signal from warehouse workers back to ingestion gateway."
  payload: {
    shard_id: Int(0..63),
    cooldown_ms: Int(100..30_000),
    observed_lag: Int(1..1_000_000)
  }
}
```

#### File 8 of 9: `.faro/app/pipeline/ingestion.faro`
```faro
faro 0.1
namespace App::Pipeline::Ingestion
description "Edge telemetry ingestion gateway with ambiguous-by-default KV and async_deps loop."

import App::Pipeline::Events as Events

internal datastore admission_kv: kv(
  consistency: strong(assumes: A_kv_strong),
  commit_outcome: unknown_on_err
) {
  description "Per-shard admission KV store using default unknown_on_err commit semantics (03 Dec 2)."
}

assumptions {
  internal A_gateway_no_crash:
    "Stateless ingestion gateway completes publish turn unless KvUnavailable or BrokerUnavailable."
  internal A_kv_strong:
    "admission_kv serializes per-shard throttle reads and writes with strong consistency."
}

internal schema shard_admission @ admission_kv (owner: rate_gate, partition: shard_id) {
  description "Tracks whether an ingestion shard is Open or Throttled by worker feedback."
  shard_id: Int(0..63) @pk
  mode: Enum['Open', 'Throttled']
  cooldown_ms: Int(0..30_000) = 0
}

internal component rate_gate modifies [shard_admission] {
  description "Evaluates and updates per-shard backpressure cooldown windows."

  internal machine ShardGateLifecycle (
    partition: shard_id,
    stored_in: shard_admission.mode,
    absent: 'Open',
    initial: 'Open'
  ) {
    t_open_ok: 'Open' -> 'Open' via checkShardOpen
    t_throttled_reject: 'Throttled' -> 'Throttled' via err checkShardOpen#'ShardThrottled'
    t_apply_cooldown: ['Open', 'Throttled'] -> 'Throttled' via applyCooldown
    t_kv_ambig: ['Open', 'Throttled'] ~> [not_applied, applied]
      via env applyCooldown#'KvUnavailable'
  }

  internal port checkShardOpen(shard_id: Int(0..63)) -> Unit
    fails ['ShardThrottled']
    env ['KvUnavailable']
    effects [reads(shard_admission)]
    atomic single_writer(shard_admission)
  {
    description "Rejects incoming frames with ShardThrottled while worker cooldown is active."
  }

  internal port applyCooldown(
    shard_id: Int(0..63),
    cooldown_ms: Int(100..30_000)
  ) -> Unit
    env ['KvUnavailable']
    effects [writes(shard_admission)]
    atomic single_writer(shard_admission)
    idempotent(key: [shard_id])
  {
    description "Idempotently marks shard Throttled even under unknown_on_err KV timeouts."
  }
}

pub component ingestion_gateway
  deps [rate_gate, Events::RawTelemetry]
  async_deps [Events::BackpressureSignal]
{
  description "Publishes device frames to RawTelemetry and handles recurring BackpressureSignal."

  pub port ingestDeviceFrame(frame: Events::RawTelemetry::Payload) -> Unit
    fails ['ShardThrottled']
    env ['KvUnavailable', 'BrokerUnavailable']
    atomic none
  {
    description "Admits a validated sensor frame and publishes it onto Events::RawTelemetry."
    requires: in.frame.sample_count >= 1
    assumes: [Events::A_broker_durable, Events::A_dlq_durable, Events::A_broker_fairness]
  }

  pub port onBackpressureSignal(signal: Events::BackpressureSignal::Payload) -> Unit
    env ['KvUnavailable']
    atomic none
  {
    description "Recurring source-triggered handler updating shard cooldown without sync cycle."
    assumes: [Events::A_broker_fairness]
  }
}

pub source backpressure_dispatch (
  invokes: ingestion_gateway.onBackpressureSignal,
  partition: shard_id,
  max_events: 2,
  max_duplicates: 0,
  ordering: unordered,
  recurring: true,
  assumes: [Events::A_broker_fairness]
) {
  description "Environment-driven recurring dispatcher delivering BackpressureSignal bag items."
}

flow ingest_frame_flow : exemplary for ingestion_gateway.ingestDeviceFrame {
  description "Checks shard admission state before publishing telemetry onto RawTelemetry."
  concurrency(
    partition_key: event_id,
    conflicts: [ingest_frame_flow],
    max_actors: 2,
    crash_model: none(assumes: A_gateway_no_crash),
    assumes: * + [Events::A_broker_durable, Events::A_dlq_durable, Events::A_broker_fairness]
  )

  steps {
    s1_check_gate: rate_gate.checkShardOpen(
      shard_id: req.frame.shard_id
    ) ?fail['ShardThrottled'] ?env['KvUnavailable']

    s2_publish_bus: Events::RawTelemetry.publish(
      msg: req.frame
    ) -> ok() ?env['BrokerUnavailable']
  }
}

flow apply_backpressure_flow : exemplary for ingestion_gateway.onBackpressureSignal {
  description "Applies advisory worker backpressure cooldown delivered by backpressure_dispatch."
  concurrency(
    partition_key: shard_id,
    conflicts: [apply_backpressure_flow],
    max_actors: 1,
    crash_model: none(assumes: A_gateway_no_crash),
    assumes: * + [Events::A_broker_fairness]
  )

  steps {
    s1_set_cooldown: rate_gate.applyCooldown(
      shard_id: req.signal.shard_id,
      cooldown_ms: req.signal.cooldown_ms
    ) -> ok() ?env['KvUnavailable']
  }
}
```

#### File 9 of 9: `.faro/app/pipeline/workers.faro`
```faro
faro 0.1
namespace App::Pipeline::Workers
description "Recurring telemetry workers with falsifiable dedup, 2-slot bag, and DLQ conservation."

import App::Pipeline::Events as Events
use std::patterns::{tx_rw, stutter_on_err}
use std::props::bounded_counter

internal datastore warehouse_db: relational(
  isolation: snapshot(assumes: A_warehouse_snapshot),
  commit_outcome: known_rollback(assumes: A_warehouse_rollback_known)
) {
  description "Analytical staging DB storing deduplication ledger and normalized sensor metrics."
}

assumptions {
  internal A_worker_no_crash:
    "Worker turn completes in-memory error routing unless broker or warehouse env faults fire."
  internal A_worker_fairness:
    "Bounded DB retries and recurring source dispatches progress under weak fairness."
  internal A_warehouse_snapshot:
    "warehouse_db executes claim and metric transactions under snapshot isolation."
  internal A_warehouse_rollback_known:
    "Failed warehouse_db transactions roll back cleanly without silent late commits."
}

internal type CalibratedMetric = {
  scaled_reading: Decimal(12, 4, rounding: half_even),
  quality_score: Int(0..100)
} {
  description "Decoded and sensor-calibrated fixed-point telemetry measurement."
}

internal schema dedup_claims @ warehouse_db (owner: dedup_ledger, partition: event_id) {
  description "Idempotency ledger guarding append-only warehouse_writer against duplicate frames."
  event_id: Events::EventId @pk
  status: Enum['Claimed', 'Committed', 'Poisoned']
}

internal schema normalized_metrics @ warehouse_db (owner: warehouse_writer, partition: event_id) {
  description "Append-only sensor readings; duplicate inserts occur if dedup_ledger is bypassed!"
  row_id: Id<normalized_metrics> @pk
  event_id: Events::EventId
  device_id: Events::DeviceId
  scaled_reading: Decimal(12, 4, rounding: half_even)
  quality_score: Int(0..100)
  processed_at: Instant(ms)
}

internal lock event_dedup_lock (partition: event_id, reentrant: false, rank: 1) {
  description "Per-event row lock serializing concurrent redeliveries of the same event_id."
}

pub invariant at_most_one_warehouse_write by [enrichment_worker, warehouse_writer] always =
  bounded_counter(WarehouseWriteLifecycle.committed_writes, 0..1)

internal component frame_decoder {
  description "Pure black-box binary CRC-32 verifier and fixed-point sensor calibration unit."

  internal port decodeAndCalibrate(
    raw_frame: Bytes(1..65_536),
    sample_count: Int(1..1000)
  ) -> CalibratedMetric
    fails ['CorruptFrameCrc', 'UnsupportedWireVersion']
    effects [pure]
    atomic none
  {
    description "Validates binary frame CRC-32 header and normalizes to Decimal(12,4,half_even)."
    requires: in.sample_count >= 1
    ensures_ok: out.quality_score in 0..100
  }
}

internal component dedup_ledger modifies [dedup_claims] {
  description "Falsifiable deduplication gate; removing s1_claim_dedup breaks committed_writes<=1."

  internal machine DedupLifecycle (
    partition: event_id,
    stored_in: dedup_claims.status,
    absent: 'Unseen',
    initial: 'Unseen'
  ) {
    @stutter_on_err(
      claimEvent#'AlreadyProcessed': ['Committed', 'Poisoned'],
      claimEvent#'ConcurrentDeliveryActive': ['Claimed']
    )

    t_claim: 'Unseen' -> 'Claimed' via claimEvent
    t_commit: ['Unseen', 'Claimed'] -> 'Committed' via markCommitted
    t_release: ['Unseen', 'Claimed', 'Committed', 'Poisoned'] -> 'Unseen' via releaseClaim
    t_poison: ['Unseen', 'Claimed', 'Poisoned'] -> 'Poisoned' via markPoisoned
  }

  @tx_rw(dedup_claims, lock: event_dedup_lock, env: 'WarehouseUnavailable')
  internal port claimEvent(event_id: Events::EventId) -> Unit
    fails ['AlreadyProcessed', 'ConcurrentDeliveryActive']

  @tx_rw(dedup_claims, lock: event_dedup_lock, env: 'WarehouseUnavailable')
  internal port markCommitted(event_id: Events::EventId) -> Unit

  @tx_rw(dedup_claims, lock: event_dedup_lock, env: 'WarehouseUnavailable')
  internal port releaseClaim(event_id: Events::EventId) -> Unit
    idempotent(key: [event_id])

  @tx_rw(dedup_claims, lock: event_dedup_lock, env: 'WarehouseUnavailable')
  internal port markPoisoned(event_id: Events::EventId) -> Unit
    idempotent(key: [event_id])
}

internal component warehouse_writer modifies [normalized_metrics] {
  description "Unconstrained append-only metric writer; relies on dedup_ledger for idempotency!"

  internal machine WarehouseWriteLifecycle (
    partition: event_id,
    states: ['Empty', 'Written'],
    initial: 'Empty'
  ) {
    ghost counter committed_writes: Int(0..4) = 0

    @stutter_on_err(appendMetric#'WarehouseThrottled': ['Empty', 'Written'])

    t_first_write: 'Empty' -> 'Written' via appendMetric delta(committed_writes: +1)
    t_dup_write: 'Written' -> 'Written' via appendMetric delta(committed_writes: +1)
  }

  internal port appendMetric(
    event_id: Events::EventId,
    device_id: Events::DeviceId,
    metric: CalibratedMetric,
    now_ms: Instant(ms)
  ) -> Unit
    fails ['WarehouseThrottled']
    env ['WarehouseUnavailable']
    effects [writes(normalized_metrics)]
    atomic db_txn(warehouse_db)
}

pub component enrichment_worker deps [
  Events::RawTelemetry,
  Events::BackpressureSignal,
  frame_decoder,
  dedup_ledger,
  warehouse_writer
] {
  description "Recurring consumer deduplicating at-least-once deliveries and enforcing DLQ safety."

  pub port processFrame(
    msg: Events::RawTelemetry::Payload,
    now_ms: Instant(ms)
  ) -> Unit
    fails ['DuplicateSkipped', 'FrameRequeued', 'FrameDeadLettered']
    env ['BrokerUnavailable', 'WarehouseUnavailable']
    atomic none
  {
    description "Processes one dispatched RawTelemetry slot with inline backpressure record emit."
    assumes: [Events::A_broker_durable, Events::A_dlq_durable, Events::A_broker_fairness]
  }
}

pub source telemetry_dispatch (
  invokes: enrichment_worker.processFrame,
  partition: event_id,
  max_events: 2,
  max_duplicates: 1,
  ordering: unordered,
  recurring: true,
  assumes: [Events::A_broker_durable, Events::A_broker_fairness]
) {
  description "Recurring environment source dispatching a 2-message unordered bag with 1 duplicate."
}

flow process_telemetry_flow : exemplary for enrichment_worker.processFrame {
  description "Proves recurring k=2 at-least-once idempotency, retry-cap DLQ, and inline feedback."
  concurrency(
    partition_key: event_id,
    conflicts: [process_telemetry_flow],
    max_actors: 2,
    crash_model: none(assumes: A_worker_no_crash),
    liveness: fair(assumes: A_worker_fairness),
    assumes: * + [Events::A_broker_durable, Events::A_dlq_durable, Events::A_broker_fairness]
  )
  enforces [
    at_most_one_warehouse_write,
    Events::RawTelemetry::NoSilentDrop
  ]

  steps {
    s1_claim_dedup: dedup_ledger.claimEvent(
      event_id: req.msg.event_id
    ) ?env['WarehouseUnavailable']
      on_fail {
        'AlreadyProcessed' => d1_ack_duplicate,
        'ConcurrentDeliveryActive' => err('DuplicateSkipped')
      }

    s2_decode: calibrated = frame_decoder.decodeAndCalibrate(
      raw_frame: req.msg.raw_frame,
      sample_count: req.msg.sample_count
    ) on_fail {
        'CorruptFrameCrc' => c2_mark_poisoned,
        'UnsupportedWireVersion' => c2_mark_poisoned
      }

    s3_append_metric: warehouse_writer.appendMetric(
      event_id: req.msg.event_id,
      device_id: req.msg.device_id,
      metric: calibrated,
      now_ms: req.now_ms
    ) retry(env: ['WarehouseUnavailable'], max_attempts: 2)
      on_fail { 'WarehouseThrottled' => c1_emit_backpressure }
      on_env { 'WarehouseUnavailable' => c3_release_and_nack }

    s4_mark_committed: dedup_ledger.markCommitted(
      event_id: req.msg.event_id
    ) retry(env: ['WarehouseUnavailable'], max_attempts: 2)
      on_env { 'WarehouseUnavailable' => c4_ack_after_write }

    s5_ack_bus: Events::RawTelemetry.ack(
      event_id: req.msg.event_id
    ) -> ok() ?env['BrokerUnavailable']
  }

  compensate {
    d1_ack_duplicate: Events::RawTelemetry.ack(
      event_id: req.msg.event_id
    ) -> err('DuplicateSkipped') ?env['BrokerUnavailable']

    c4_ack_after_write: Events::RawTelemetry.ack(
      event_id: req.msg.event_id
    ) -> ok() ?env['BrokerUnavailable']

    c1_emit_backpressure: Events::BackpressureSignal.publish(
      msg: { shard_id: req.msg.shard_id, cooldown_ms: 5000, observed_lag: 1000 }
    ) -> c3_release_and_nack
      on_env { 'BrokerUnavailable' => c3_release_and_nack }

    c2_mark_poisoned: dedup_ledger.markPoisoned(
      event_id: req.msg.event_id
    ) retry(env: ['WarehouseUnavailable'], max_attempts: 2) -> c5_send_dlq
      on_env { 'WarehouseUnavailable' => c5_send_dlq }

    c3_release_and_nack: dedup_ledger.releaseClaim(
      event_id: req.msg.event_id
    ) retry(env: ['WarehouseUnavailable'], max_attempts: 2) -> c6_nack_bus
      on_env { 'WarehouseUnavailable' => c6_nack_bus }

    c5_send_dlq: Events::RawTelemetry.dead_letter(
      msg: req.msg,
      reason: "poison_frame_or_max_attempts_exhausted"
    ) -> err('FrameDeadLettered')

    c6_nack_bus: Events::RawTelemetry.nack(
      event_id: req.msg.event_id
    ) -> err('FrameRequeued')
      ?env['BrokerUnavailable']
      on_fail { 'MaxRetriesExhausted' => c2_mark_poisoned }
  }
}
```

---

## 4. Exact Core Kernel Desugaring Walkthrough (`std::bus::message!`) & Kernel Closure

### 4.1 Literal Core Kernel Output (`RawTelemetry` → `machine(instances: 2)` + `source`)

In `events.faro`, `pub message! RawTelemetry (...)` weighs **`490` UTF-8 bytes (`108` lexical tokens)**. Under [`01-faro-language-spec.md`](./01-faro-language-spec.md) §6.2–§6.4, it expands into hygienic `RawTelemetry::*` symbols over the **11 closed Core Kernel primitives** (shown below as flat EBNF-valid Core Kernel `.faro` weighing `4,507` bytes / `874` lex tokens—zero `stream` datastore, zero `emits` magic, total transitions across all 5 states):

```faro
faro 0.1
namespace App::Pipeline::Events
description "Core Kernel output of RawTelemetry (11 closed primitives; zero stream/emits magic)."

assumptions {
  pub A_broker_durable:
    "Message broker persists acknowledged publishes across failovers without silent drop."
  pub A_dlq_durable:
    "Dead-letter topic TelemetryDlq durably records poison-pill and retry-exhausted envelopes."
  pub A_broker_fairness:
    "Broker dispatches queued bag slots under weak fairness across recurring consumer turns."
}

pub type EventId = distinct Text(16..64, bytes)
pub type DeviceId = distinct Text(4..64, bytes)

// Hygienic child symbols materialized inside RawTelemetry::* scope (shown flattened for EBNF):
pub type RawTelemetry_Payload = {
  event_id: EventId,
  device_id: DeviceId,
  shard_id: Int(0..63),
  sample_count: Int(1..1000),
  raw_frame: Bytes(1..65_536),
  emitted_at: Instant(ms)
}

pub obligation RawTelemetry_DeliveryPending (
  scope: partition,
  cleanup_via: RawTelemetry.ack
) {
  description "Consumer-side delivery obligation (C3b): active from dispatch until ack or DLQ."
}

pub obligation RawTelemetry_DeadLettered (
  scope: partition,
  terminal_allowed_on_err: true
) {
  description "Terminal witness that an unprocessable or exhausted message landed in TelemetryDlq."
}

pub invariant RawTelemetry_NoSilentDrop by [RawTelemetry] on quiescence:
  !obligation.active(RawTelemetry_DeliveryPending)

pub component RawTelemetry {
  description "Synthesized broker topic over a 2-instance bag machine + recurring source."

  pub machine Lifecycle (
    partition: event_id,
    states: ['Idle', 'Queued', 'Delivering', 'Acked', 'DeadLettered'],
    initial: 'Idle',
    instances: 2
  ) {
    ghost counter delivery_attempts: Int(0..4) = 0

    @stutter_on_err(
      consume#'NoQueuedMessage': ['Idle', 'Delivering', 'Acked', 'DeadLettered'],
      ack#'InvalidAckState': ['Idle', 'Queued', 'DeadLettered'],
      nack#'InvalidNackState': ['Idle', 'Queued', 'Acked', 'DeadLettered']
    )

    t_pub_new: 'Idle' -> 'Queued' via publish
    t_pub_idem: ['Queued', 'Delivering', 'Acked', 'DeadLettered'] -> self via publish
    t_pub_ambig: ['Idle', 'Queued'] ~> [not_applied, applied]
      via env publish#'BrokerUnavailable'
    t_dispatch: 'Queued' -> 'Delivering' via consume
      when delivery_attempts < 3
      delta(delivery_attempts: +1)
    t_redeliver: ['Delivering', 'Acked'] -> 'Delivering' via redeliverDuplicate
    t_ack: ['Delivering', 'Acked'] -> 'Acked' via ack
    t_nack_retry: 'Delivering' -> 'Queued' via nack
      when delivery_attempts < 3
    t_nack_cap: 'Delivering' -> self via err nack#'MaxRetriesExhausted'
      when delivery_attempts == 3
    t_dlq: ['Delivering', 'DeadLettered'] -> 'DeadLettered' via dead_letter
  }

  pub port publish(msg: RawTelemetry_Payload) -> Unit
    env ['BrokerUnavailable']
    effects [external(message_broker)]
    atomic none
    idempotent(key: [msg], assumes: [A_broker_durable])
  {
    assumes: [A_broker_durable, A_dlq_durable, A_broker_fairness]
  }

  pub port consume() -> RawTelemetry_Payload
    fails ['NoQueuedMessage']
    env ['BrokerUnavailable']
    effects [external(message_broker)]
    atomic none
  {
    creates_on_ok: [RawTelemetry_DeliveryPending]
  }

  pub port redeliverDuplicate() -> RawTelemetry_Payload
    env ['BrokerUnavailable']
    effects [external(message_broker)]
    atomic none

  pub port ack(event_id: EventId) -> Unit
    fails ['InvalidAckState']
    env ['BrokerUnavailable']
    effects [external(message_broker)]
    atomic none
    idempotent(key: [event_id], assumes: [A_broker_durable])
  {
    discharges_if_active_on_ok: [RawTelemetry_DeliveryPending]
  }

  pub port nack(event_id: EventId) -> Unit
    fails ['InvalidNackState', 'MaxRetriesExhausted']
    env ['BrokerUnavailable']
    effects [external(message_broker)]
    atomic none

  pub compensation port dead_letter(
    msg: RawTelemetry_Payload,
    reason: Text(1..256, codepoints)
  ) -> Unit
    env []
    effects [external(telemetry_dlq)]
    atomic none
  {
    assumes: [A_dlq_durable]
    transforms_on_ok: [RawTelemetry_DeliveryPending] => RawTelemetry_DeadLettered
  }
}

pub source RawTelemetry_Dispatch (
  invokes: RawTelemetry.consume,
  partition: event_id,
  max_events: 2,
  max_duplicates: 1,
  ordering: unordered,
  recurring: true,
  assumes: [A_broker_durable, A_broker_fairness]
) {
  description "Synthesized recurring environment source driving 2-slot bag + 1 duplicate delivery."
}
```

### 4.2 Soundness of the Bounded-Bag + Recurring-`source` Lowering (`B3`, `C3(b)`, `M6`)

| Audit Vector (`#58`) | How the Revised Lowering Resolves It |
| :--- | :--- |
| **No `consume()` from `'Idle'` (`B3`)** | `consume` transitions `'Queued' -> 'Delivering'` only and stutters with `fails ['NoQueuedMessage']` in `'Idle' \| 'Delivering' \| 'Acked' \| 'DeadLettered'` (`E_PORT_NON_TOTAL` satisfied). |
| **Producer retry, reordering & same-shard races (`B3`)** | `Lifecycle` sets `instances: 2` (2 independent message slots per partition) and `t_pub_idem` handles producer retry after `publish#'BrokerUnavailable'[applied]`; `ordering: unordered` on `source` dispatches either slot nondeterministically without Turing-complete FIFO state (`M6`). |
| **Recurring consumers settle retries (`B3`, `B10`)** | `source(..., recurring: true)` respawns consumer turns after `nack` or `BrokerUnavailable` up to `max_attempts: 3` total deliveries (`delivery_attempts: 1 -> 2 -> 3`, then `'MaxRetriesExhausted'` → `dead_letter`), so valid workers reach quiescence cleanly without spurious `E_OBLIGATION_LEAK`. |
| **Split cross-namespace obligations (`C3(b)`)** | `Ingestion` discharges publish handoff upon `publish:ok` under `A_broker_durable`; `Workers` discharges `RawTelemetry::DeliveryPending` via `ack` or transforms it via `dead_letter` (`W_ORPHAN_TOPIC` if no consumer `source` exists). |

### 4.3 Kernel Closure Proof: `webhook!`, `schedule!`, and `ttl_cache!` Without New Primitives (`D1`)

All four non-checkout domain libraries parse under the unmodified `MacroTail` rule, validate statically via `LibrarySignature` (`01` §6.2), resolve all referenced locks/assumptions (`reaper_lease` declared explicitly), and lower onto the **exact same `source` + `machine(instances: N)` + `kv` Core Kernel**:

```faro
faro 0.1
namespace App::Extensions::Showcase
description "Verifies webhook!, schedule!, and ttl_cache! with resolved locks and wired assumptions."

use std::http::webhook
use std::cron::schedule
use std::cache::ttl_cache

assumptions {
  pub A_hmac_secret_rotated: "Webhook shared HMAC secret is uncompromised."
  pub A_replay_clock_skew: "Edge gateway clock skew stays within 300s replay window."
  pub A_leader_lease_fenced: "Distributed scheduler fencing token prevents split-brain overlap."
  pub A_bounded_jwk_staleness: "Cached JWKs remain valid within 300s rotation overlap."
}

internal lock reaper_lease (partition: global, reentrant: false, rank: 1) {
  description "Fencing lock referenced by StaleHoldReaper schedule."
}

pub webhook! PspSettlementWebhook (
  signature: hmac_sha256,
  replay_window_ms: 300_000,
  dedup_key: delivery_id,
  partition: order_id,
  assumes: [A_hmac_secret_rotated, A_replay_clock_skew]
) {
  description "Lowers onto Lifecycle(instances: 2) + source(max_events: 2, max_duplicates: 1)."
  payload: {
    delivery_id: Text(1..128, bytes),
    order_id: Text(1..64, bytes),
    settled_cents: Int(1..10_000_000)
  }
}

pub schedule! StaleHoldReaper (
  every_ms: 60_000,
  overlap_policy: skip_if_running,
  fencing_lock: reaper_lease,
  partition: global,
  assumes: [A_leader_lease_fenced]
) {
  description "Lowers onto Lease machine + source(max_events: 2, max_duplicates: 0, recurring: true)."
}

internal ttl_cache! PublicJwkCache (
  ttl_ms: 300_000,
  serve_stale_on_env: true,
  partition: kid,
  assumes: [A_bounded_jwk_staleness]
) {
  description "Lowers onto kv datastore + Cold/Fresh/Stale machine with auto_env ttl_expired."
  key: Text(1..64, bytes)
  value: { alg: Enum['EdDSA', 'ES256'], pub_bytes: Bytes(32..65) }
}
```

---

## 5. Visual Projection Check: Semantic Zoom, Encapsulation, Black Boxes & Sources

### 5.1 Collapsible Hierarchical Namespace Groups & Cross-Namespace Boundary Shields

Every `::` segment in `namespace A::B::C` projects deterministically to a **collapsible compound container** in ELK auto-layout (`.faro/views/*.layout.json` stores collapse state and pin coordinates only):

- **Collapsed Facade View (Default when viewing `App::Commerce::Checkout`):** `App::Security::Authentication` renders as a **single sealed boundary card** showing only its `pub` ports (`verifyAccessToken`, `exchangeAuthorizationCode`, `refreshSession`), `pub` types (`UserId [opaque]`, `FamilyId [opaque]`, `VerifiedActor`), and `pub` assumption badge (`⚠️ A_auth_clock_skew_bounded`), plus an encapsulation shield **`🛡️ Hides 2 sibling modules · 3 private tables (signing_keys, refresh_families, security_audit_events)`**.
- **Expanded Deep-Zoom View (`App::Security`):** Reveals nested `Authentication ⊃ OAuth` alongside sibling `Tokens` and `Audit`, distinguishing **solid teal** (`pub`), **dashed indigo** (`pub(in App::Security)`), and **dotted slate lock** (file-only `internal`):

```text
┌─ 📦 App::Security [Expanded] ───────────────────────────────────────────────────────────────────────────┐
│                                                                                                         │
│  ┌─ 📦 Authentication (Facade · pub) ────────────────────────────────────────────────────────────────┐  │
│  │  Exports: UserId [opaque] · FamilyId [opaque] · VerifiedActor · ⚠️ A_auth_clock_skew_bounded      │  │
│  │                                                                                                   │  │
│  │  ┌─ 📦 OAuth (authentication/oauth.faro) ──────────────────────────────────────────────────────┐  │  │
│  │  │  [● pub oauth_service] ──► [ƒₓ pkce.verifyS256 · pure QF_UF]                                │  │  │
│  │  │   ├─ ✓ verifyAccessToken(tok, now_ms)   "s256(verifier) == challenge"                       │  │  │
│  │  │   ├─ ✓ exchangeAuthorizationCode            │                                               │  │  │
│  │  │   └─ ✓ refreshSession [🔒 holds family_lock s2..s3] ──────────────┐                         │  │  │
│  │  └─────────────────────────────────┼─────────────────────────────────┼─────────────────────────┘  │  │
│  └────────────────────────────────────┼─────────────────────────────────┼────────────────────────────┘  │
│                                       ▼                                 ▼                               │
│  ┌─ 🔐 Tokens · pub(in Security) ─────────────────┐  ┌─ 🔐 Audit · pub(in Security) ─────────────────┐  │
│  │  [token_store]  🗄️ refresh_families 🔒#1       │  │  [audit_sink]  🗄️ security_audit_events       │  │
│  │   ⚡ 'TokenReplayDetected' ⇒ +🟧 Revoke +🟪 Aud │  │   ✓ recordReplayIncident (−🟪 Aud)            │  │
│  │  ┌─ 🔒 file-internal key_ring ─────────────┐  │  │   ⇄ pageSecurityOps (⇒ Escalated)             │  │
│  │  │ 🎲 mintSignedPair [nondet] 🗄️ signing_keys│  │  └───────────────────────────────────────────────┘  │
│  │  └──────────────────────────────────────────┘  │                                                     │
│  └────────────────────────────────────────────────┘                                                     │
└──────────▲──────────────────────────────────────────────────────────────────────────────────────────────┘
           │ Cross-Namespace Call: Auth::oauth_service.verifyAccessToken(auth_token, now_ms)
           │ [Trusted Boundary Contract: out.verified == true | Caller Wires: A_auth_clock_skew_bounded]
┌──────────┴────────────────────────────────────────┐
│ 📦 App::Commerce::Checkout [checkout_service]     │  ⛔ Any edge to Tokens::signing_keys fails E0:
│  🗄️ orders (user_id: Auth::UserId · NO cross-FK)  │     E_VISIBILITY_VIOLATION (file-internal)
└───────────────────────────────────────────────────┘
```

### 5.2 Visual Cards for Black-Box Algorithms, Recurring `source` Triggers & `async_deps` Loops

1. **Black-Box Algorithmic Cards (`effects [pure]` vs. `effects [nondet]`):**
   - Render with a **folded-corner math header** (`ƒₓ` for deterministic `pure` uninterpreted functions; `🎲` for `nondet` CSPRNG/KMS ports) displaying the plain-English `description` on line 1 and formal `ok_when` / `ensures_ok` pills on line 2.
2. **Async Message-Bus Bags, Recurring `source` Drivers & `async_deps` Feedback Arcs (`Domain 3`):**
   - `std::bus::message!` renders as a **2-slot chevron bag conduit** (`📨 RawTelemetry [bag=2 · dup≤1 · max_attempts=3]`) paired with a recurring source badge (`🔁 telemetry_dispatch [recurring]`) and sidecar dead-letter bin (`☠️ TelemetryDlq`).
   - Synchronous calls render as **solid DAG wires**; opted-in `async_deps [Events::BackpressureSignal]` render as an **arched dashed teal feedback loop** above the pipeline:

```mermaid
flowchart LR
    DEV(["Sensor Frames"]) --> ING["pub ingestion_gateway<br/>🗄️ kv: shard_admission (unknown_on_err)"]
    ING ==>|"publish (2-slot bag)"| BUS[["📨 RawTelemetry<br/>at-least-once · max_attempts=3"]]
    BUS ==>|"🔁 source telemetry_dispatch<br/>(recurring · dup≤1)"| WRK["pub enrichment_worker"]
    WRK --> DED["dedup_ledger<br/>🗄️ dedup_claims 🔒#1"]
    WRK --> DEC["ƒₓ frame_decoder<br/>pure · Decimal(12,4)"]
    WRK --> WRT["warehouse_writer<br/>🗄️ normalized_metrics (append-only)"]
    WRK ==>|"'CorruptFrameCrc' | 'MaxRetriesExhausted'<br/>dead_letter (Pending ⇒ DeadLettered)"| DLQ[["☠️ TelemetryDlq<br/>terminal DLQ"]]
    WRK -.->|"'WarehouseThrottled'<br/>publish {shard_id, 5000, 1000}"| BPS[["📨 BackpressureSignal<br/>at-most-once"]]
    BPS -.->|"🔄 async_deps + 🔁 backpressure_dispatch<br/>(L0 cycle allowed)"| ING
```

---

## 6. Agent Ergonomics, Measured Spec Size & Concrete `faro_what_if` Edits

### 6.1 Exact Measured Spec Size & Token Table Across All 9 Files

All `.faro` byte, line, column-width, and lexical-token counts below are exact UTF-8 measurements over the verbatim listings in §3 using the lexical tokenizer from [`06-dsl-and-abstraction-benchmark.md`](../phase1/06-dsl-and-abstraction-benchmark.md) §1.2:

| Domain & Catalog File | UTF-8 Bytes | Total Lines (Non-Blank) | Max Code Line Width | Lexical Tokens | `Bytes/4` Proxy | Prose Bytes (`description` + `A_*`) | Normative Slice (Lex Tokens) | Exemplary Flows (Lex Tokens) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `security/audit.faro` | `2,855` | `79` (`70`) | `94` cols | `504` | `714` | `965` | `504` | `0` |
| `security/tokens.faro` | `8,951` | `234` (`206`) | `100` cols | `1,711` | `2,238` | `2,259` | `1,711` | `0` |
| `security/authentication/oauth.faro` | `8,336` | `236` (`211`) | `92` cols | `1,409` | `2,084` | `1,398` | `803` | `606` |
| `security/authentication/mod.faro` | `407` | `12` (`11`) | `82` cols | `75` | `102` | `88` | `75` | `0` |
| **Subtotal — Domain 1 (`App::Security`)** | **`20,549`** | **`561` (`498`)** | **`100` cols** | **`3,699`** | **`5,137`** | **`4,710` (`22.9%`)** | **`3,093`** | **`606`** |
| `commerce/pricing.faro` | `1,591` | `45` (`39`) | `89` cols | `331` | `398` | `454` | `331` | `0` |
| `commerce/checkout.faro` | `18,630` | `531` (`467`) | `98` cols | `3,280` | `4,658` | `2,074` | `2,332` | `948` |
| **Subtotal — Domain 2 (`App::Commerce`)** | **`20,221`** | **`576` (`506`)** | **`98` cols** | **`3,611`** | **`5,055`** | **`2,528` (`12.5%`)** | **`2,663`** | **`948`** |
| `pipeline/events.faro` | `2,162` | `76` (`68`) | `63` cols | `429` | `540` | `792` | `429` | `0` |
| `pipeline/ingestion.faro` | `4,682` | `140` (`123`) | `93` cols | `838` | `1,170` | `1,128` | `623` | `215` |
| `pipeline/workers.faro` | `9,259` | `258` (`220`) | `98` cols | `1,680` | `2,315` | `1,520` | `1,139` | `541` |
| **Subtotal — Domain 3 (`App::Pipeline`)** | **`16,103`** | **`474` (`411`)** | **`98` cols** | **`2,947`** | **`4,026`** | **`3,440` (`21.4%`)** | **`2,191`** | **`756`** |
| **Grand Total (`acme-platform`, 9 files)** | **`56,873`** | **`1,611` (`1,415`)** | **`100` cols** | **`10,257`** | **`14,218`** | **`10,678` (`18.8%`)** | **`7,947`** | **`2,310`** |

#### Spec-to-Implementation Token Comparison (`06` §6 Dual Budget; Estimated Baselines Marked per `E2`)

| Domain | Normative `.faro` Lex Tokens | Full `.faro` Lex Tokens (incl. Flows + Prose) | Minimal 0-Comment Implementation Baseline | Normative Spec / Code Ratio (Target `<= 0.50×`) | Full Spec / Code Ratio (Target `<= 0.70×`) |
| :--- | ---: | ---: | ---: | :---: | :---: |
| **Domain 1 (`Security`)** | `3,093` | `3,699` | `~6,300` lex tokens *(est., ~700 NB LOC: SQL DDL + EdDSA/JWK + RFC 7636 S256 + KMS + serializable 2-step rotation + pager + audit WAL)* | `~0.49×` *(est.)* | `~0.59×` *(est.)* |
| **Domain 2 (`Commerce`)** | `2,663` | `3,611` | **`5,004` lex tokens** *(measured directly on `536` NB LOC TS + SQL in `06` §1.2)* | **`0.53×`** *(measured\*)* | **`0.72×`** *(measured\*)* |
| **Domain 3 (`Pipeline`)** | `2,191` | `2,947` | `~4,600` lex tokens *(est., ~520 NB LOC: broker producer/recurring consumer/retry/DLQ + KV rate gate + CRC/Decimal decoder + Postgres dedup)* | `~0.48×` *(est.)* | `~0.64×` *(est.)* |

*\*Note on Domain 2 ratio (`0.53×` normative / `0.72×` full against stripped 0-comment code; `~0.35×` against realistic 900–1,400 LOC service code): adding explicit wired-assumption hooks (`B5`), retiring `@ledger_transition` (`D4`), and adding `rc1b_try_abort_before_escalate` (`B9`) added `122` normative tokens over draft v0.1 (`2,541` → `2,663`), trading ~2% token density for zero hidden assumptions and local-only attributes. Real measured baselines for Domains 1 and 3 belong to the Week-0 trial (`03` §6).*

---

### 6.2 Three Concrete `faro_what_if` MCP Op-Line Edits (100% `01` §2.4 Compliant, Zero Escapes)

> [!NOTE]
> **Measured Outputs (`E1` Resolved):** All 16 request op-lines below conform strictly to `01` §2.4's `OpLine` EBNF and Canonical Op-Field Dispatch Table with **zero `"` or `\` characters inside JSON strings**. The response blocks below are **real measured outputs** captured from `./target/release/faro` on `examples/acme-platform` (digest `d3a6296`; omitting the future `"bounds"` key in live calls). Dry-Run 1 below runs end-to-end with `check_repairs: true` (`faro mcp`) and byte-identical CLI `faro what-if --variant ... --check-repairs all`; see [`04-m1-results.md`](./04-m1-results.md) §5.

#### MCP Dry-Run 1 (Domain 1 — Security): 1-Line Race & Replay Falsification (`A`, `B`) vs. VIP MFA Step-Up (`C`)

```json
{
  "ns": "App::Security::Authentication::OAuth",
  "base": "8a41d0e",
  "depth": "prove",
  "bounds": {
    "k": 2,
    "p": 1
  },
  "variants": {
    "A_drop_family_lock": [
      "del refresh_session_flow.hold_locks"
    ],
    "B_skip_replay_remediation": [
      "set refresh_session_flow.s2_verify_slot.on_fail = { 'TokenReplayDetected' => err('TokenReplayDetected') }"
    ],
    "C_vip_mfa_stepup": [
      "add column Tokens::refresh_families.mfa_verified: Bool = false",
      "set oauth_service.refreshSession.in += mfa_verified: Bool",
      "set oauth_service.refreshSession.fails += 'StepUpMfaRequired' when in.tier == 'VIP' && !in.mfa_verified",
      "add invariant vip_refresh_requires_mfa by [oauth_service] on invoke oauth_service.refreshSession: in.tier == 'VIP' implies in.mfa_verified == true",
      "set oauth_service.refreshSession.description = Rotates single-use refresh token with mandatory MFA step-up for VIP sessions."
    ]
  },
  "check_repairs": true
}
```
*Real measured `faro what-if --variant ... --check-repairs all` / `faro mcp` response (`examples/acme-platform`, omitting future `bounds`):*
```text
FARO what_if dom=acme-platform base=d3a6296 depth=prove variants=4 tok=1209/2000 code_sync=unverified truncated=0
A_drop_family_lock VIOLATED ev=wi-d3a6296-247c2370 block=1 warn=0 preexisting=0 asm=19 states=12201 esc=0.13 locks_over_io=0 cycles+0-0 impact=1
  block F1 E_INVARIANT_VIOLATED app/security/authentication/oauth.faro (App::Security::Authentication::OAuth::refresh_session_flow: always invariant `App::Security::Tokens::single_commit_per_epoch` violated)
    core: App::Security::Tokens::single_commit_per_epoch (always): TokenFamilyLifecycle.epoch_commits in 0..1 | flow App::Security::Authentication::OAuth::refresh_session_flow
    cex(6): A0 s1_mint_next token_store.issueFreshCredentials -> ok > A0 s2_verify_slot token_store.verifyRefreshSlot -> ok > A1 s1_mint_next token_store.issueFreshCredentials -> ok > A1 s2_verify_slot token_store.verifyRefreshSlot -> ok > A0 s3_commit_rotation token_store.commitRotatedGeneration -> ok > A1 s3_commit_rotation token_store.commitRotatedGeneration -> ok
B_skip_replay_remediation VIOLATED ev=wi-d3a6296-4106434f block=3 warn=0 preexisting=0 asm=19 states=0 esc=0.00 locks_over_io=0 cycles+0-0 impact=1
  block F1 E_UNHANDLED_PORT_OUTCOME app/security/authentication/oauth.faro (flow `refresh_session_flow` step `s2_verify_slot` does not handle fail 'FamilyCompromised' from `token_store.verifyRefreshSlot`)
    core: App::Security::Tokens::token_store.verifyRefreshSlot declares fail 'FamilyCompromised' | App::Security::Authentication::OAuth::refresh_session_flow.s2_verify_slot omits fail 'FamilyCompromised' handler
    repair R1 ✗VIOLATED: set App::Security::Authentication::OAuth::refresh_session_flow.s2_verify_slot.fails += 'FamilyCompromised'
    repair R2 ✗VIOLATED: set App::Security::Authentication::OAuth::refresh_session_flow.s2_verify_slot.on_fail += { 'FamilyCompromised' => c1_revoke_compromised_family }
    repair R3 ✗VIOLATED: set App::Security::Authentication::OAuth::refresh_session_flow.s2_verify_slot.on_fail += { 'FamilyCompromised' => c2_audit_replay }
  block F2 E_UNHANDLED_PORT_OUTCOME app/security/authentication/oauth.faro (flow `refresh_session_flow` step `s2_verify_slot` does not handle fail 'FamilyExpired' from `token_store.verifyRefreshSlot`)
    core: App::Security::Tokens::token_store.verifyRefreshSlot declares fail 'FamilyExpired' | App::Security::Authentication::OAuth::refresh_session_flow.s2_verify_slot omits fail 'FamilyExpired' handler
    repair R4 ✗VIOLATED: set App::Security::Authentication::OAuth::refresh_session_flow.s2_verify_slot.fails += 'FamilyExpired'
    repair R5 ✗VIOLATED: set App::Security::Authentication::OAuth::refresh_session_flow.s2_verify_slot.on_fail += { 'FamilyExpired' => c1_revoke_compromised_family }
    repair R6 ?: set App::Security::Authentication::OAuth::refresh_session_flow.s2_verify_slot.on_fail += { 'FamilyExpired' => c2_audit_replay }
  block F3 E_UNHANDLED_PORT_OUTCOME app/security/authentication/oauth.faro (flow `refresh_session_flow` step `s2_verify_slot` does not handle fail 'FamilyNotFound' from `token_store.verifyRefreshSlot`)
    core: App::Security::Tokens::token_store.verifyRefreshSlot declares fail 'FamilyNotFound' | App::Security::Authentication::OAuth::refresh_session_flow.s2_verify_slot omits fail 'FamilyNotFound' handler
    repair R7 ?: set App::Security::Authentication::OAuth::refresh_session_flow.s2_verify_slot.fails += 'FamilyNotFound'
    repair R8 ?: set App::Security::Authentication::OAuth::refresh_session_flow.s2_verify_slot.on_fail += { 'FamilyNotFound' => c1_revoke_compromised_family }
    repair R9 ?: set App::Security::Authentication::OAuth::refresh_session_flow.s2_verify_slot.on_fail += { 'FamilyNotFound' => c2_audit_replay }
C_vip_mfa_stepup VIOLATED ev=wi-d3a6296-d2edd080 block=1 warn=0 preexisting=0 asm=19 states=0 esc=0.00 locks_over_io=0 cycles+0-0 impact=3
  block F1 E_CONTRACT_MISMATCH app/security/authentication/oauth.faro (on invoke contract mismatch on `App::Security::Authentication::OAuth::oauth_service.refreshSession` for invariant `App::Security::Authentication::OAuth::vip_refresh_requires_mfa`: violated at [in.mfa_verified = false, in.tier = 'VIP'] (core: in.mfa_verified = false; in.tier = 'VIP'; invariant `vip_refresh_requires_mfa` evaluates to false))
    core: in.mfa_verified = false | in.tier = 'VIP' | invariant `vip_refresh_requires_mfa` evaluates to false
    repair R1 ✓BOUNDED_OK(k=2,p=1): set App::Security::Authentication::OAuth::oauth_service.refreshSession.requires = in.tier == 'VIP' implies in.mfa_verified == true
C_vip_mfa_stepup+R1 BOUNDED_OK(k=2,p=1) ev=wi-d3a6296-5e8ba81b block=0 warn=0 preexisting=0 asm=19 states=12211 esc=0.13 locks_over_io=0 cycles+0-0 impact=3
compare rule: min(block) > verdict > min(asm_new) > min(locks_over_io) > min(esc) > min(impact)
pick=C_vip_mfa_stepup+R1
```
*Note on Dry-Run 1:* `B_skip_replay_remediation` uses `on_fail =` (replacing all arms on `s2_verify_slot`), which legitimately trips E0 `E_UNHANDLED_PORT_OUTCOME` before E3; keeping the other 3 arms reaches E3 `E_OBLIGATION_LEAK` (verified by Mutant `S1` and `parallel_what_if_is_byte_deterministic`). `C_vip_mfa_stepup` is caught purely in `E2a` without `z3` (`E_CONTRACT_MISMATCH` at `in.mfa_verified = false, in.tier = 'VIP'`), automatically repaired via `R1` (`set ...refreshSession.requires = in.tier == 'VIP' implies in.mfa_verified == true`), verified `BOUNDED_OK(k=2,p=1)` under round-robin `check_repairs`, and promoted as `pick=C_vip_mfa_stepup+R1`.

#### MCP Dry-Run 2 (Domain 2 — Cross-Namespace Blast Radius & Restored `hold_locks` Hazard `B9`)

```json
{
  "ns": "App::Commerce::Checkout",
  "base": "8a41d0e",
  "depth": "prove",
  "bounds": {
    "k": 2,
    "p": 1
  },
  "variants": {
    "A_idp_env_fault": [
      "set Auth::oauth_service.verifyAccessToken.env += 'IdpUnavailable'",
      "set checkout_service.submitOrder.env += 'IdpUnavailable'",
      "set checkout_flow.s1_verify_auth.on_env = { 'IdpUnavailable' => env('IdpUnavailable') }"
    ],
    "B_partial_refund_prep": [
      "add column orders.refunded_cents: Int(0..10_000_000) = 0",
      "set payment.refundPayment.in += amount_cents: Int(1..10_000_000)"
    ],
    "C_refund_lock_over_psp": [
      "set refund_flow.hold_locks = order_row from r2_begin_refund to r5_complete_refund"
    ]
  },
  "check_repairs": true
}
```
*Real measured `faro mcp` response (v0.1, `examples/acme-platform`, omitting Post-M1 `bounds`/`check_repairs`):*
```text
FARO what_if dom=acme-platform base=d3a6296 depth=prove variants=3 tok=316/2000 code_sync=unverified truncated=0
A_idp_env_fault VIOLATED block=1 warn=0 preexisting=0 states=0 esc=0.00 locks_over_io=0 cycles+0-0 impact=3
  block F1 E_UNHANDLED_PORT_OUTCOME app/commerce/checkout.faro (flow `refund_flow` step `r1_verify_auth` does not handle env 'IdpUnavailable' from `oauth_service.verifyAccessToken`)
B_partial_refund_prep VIOLATED block=2 warn=0 preexisting=0 states=0 esc=0.00 locks_over_io=0 cycles+0-0 impact=2
  block F1 E_UNMAPPED_INPUT app/commerce/checkout.faro (flow `checkout_flow` step `c2_refund_payment` missing required parameter `amount_cents` for `payment.refundPayment`)
  block F2 E_UNMAPPED_INPUT app/commerce/checkout.faro (flow `refund_flow` step `r3_refund_payment` missing required parameter `amount_cents` for `payment.refundPayment`)
C_refund_lock_over_psp VIOLATED block=1 warn=0 preexisting=0 states=0 esc=0.00 locks_over_io=1 cycles+0-0 impact=1
  block F1 E_LOCK_HELD_ACROSS_EXTERNAL_IO app/commerce/checkout.faro (flow `refund_flow` holds lock `order_row` across external port `payment.refundPayment` in step `r3_refund_payment`)
compare rule: min(block) > verdict > min(locks_over_io) > min(esc) > min(impact)
pick=A_idp_env_fault
```
*All three Dry-Run 2 hazards (`E_UNHANDLED_PORT_OUTCOME`, `E_UNMAPPED_INPUT` across both call sites, and `E_LOCK_HELD_ACROSS_EXTERNAL_IO`) are now caught deterministically (`check_repairs` remains Post-M1 §5).*

#### MCP Dry-Run 3 (Domain 3 — `E_PATTERN_OWNED` Redirect & 1-Line Dedup Falsification `B1`)

```json
{
  "ns": "App::Pipeline::Workers",
  "base": "8a41d0e",
  "depth": "prove",
  "bounds": {
    "k": 2,
    "p": 1
  },
  "variants": {
    "A_patch_synthesized_child": [
      "set Events::RawTelemetry::Lifecycle.instances = 3"
    ],
    "B_raise_attempts_at_macro": [
      "set Events::RawTelemetry.max_attempts = 5"
    ],
    "C_delete_dedup_gate": [
      "del process_telemetry_flow.s1_claim_dedup"
    ]
  }
}
```
*Real measured `faro mcp` response (v0.1, `examples/acme-platform`, omitting Post-M1 `bounds`):*
```text
FARO what_if dom=acme-platform base=d3a6296 depth=prove variants=3 tok=378/2000 code_sync=unverified truncated=0
A_patch_synthesized_child VIOLATED block=1 warn=0 preexisting=0 states=0 esc=0.00 locks_over_io=0 cycles+0-0 impact=0
  block F1 E_PATTERN_OWNED App::Pipeline::Events::RawTelemetry::Lifecycle (target is synthesized by `std::bus::message` at `App::Pipeline::Events::RawTelemetry` (app/pipeline/events.faro); edit the pattern callsite instead (allowed args: delivery, ordering, max_attempts, dlq, partition, terminal, assumes))
    callsite=App::Pipeline::Events::RawTelemetry
B_raise_attempts_at_macro BOUNDED_OK(k=2,p=1) block=0 warn=0 preexisting=0 states=23865 esc=0.07 locks_over_io=0 cycles+0-0 impact=1
C_delete_dedup_gate VIOLATED block=1 warn=0 preexisting=0 states=6400 esc=0.21 locks_over_io=0 cycles+0-0 impact=1
  block F1 E_INVARIANT_VIOLATED app/pipeline/workers.faro (App::Pipeline::Workers::process_telemetry_flow: always invariant `App::Pipeline::Workers::at_most_one_warehouse_write` violated)
    cex(6): A0 dispatch source `telemetry_dispatch` dispatched slot 0 > A1 duplicate_deliver source `telemetry_dispatch` delivered duplicate of slot 0 > A0 s2_decode frame_decoder.decodeAndCalibrate -> ok > A0 s3_append_metric warehouse_writer.appendMetric -> ok > A1 s2_decode frame_decoder.decodeAndCalibrate -> ok > A1 s3_append_metric warehouse_writer.appendMetric -> ok
compare rule: min(block) > verdict > min(locks_over_io) > min(esc) > min(impact)
pick=B_raise_attempts_at_macro
```

---

## 7. Friction Resolution Ledger (Initial Stress-Test + PL Critique `#58`)

All seven initial stress-test frictions (`F-1`..`F-7`) and all critique findings (`#58`) are now resolved and locked between `01` and `02`:

| ID | Original Finding | Resolution Locked Across `01` & `02` |
| :-: | :--- | :--- |
| **`F-1`** | Postfix `Int(0..100)?` vs. `05`/`06` `Int?(0..100)` | Locked **postfix `T?` (`Int(0..100)?`)** as sole canonical form (`01` §2.3); `05` migration note added in `01` §2.4. |
| **`F-2`** | `@uk(...)` table vs. column lookahead | Lexed `AT_IDENT` (`@uk`, `@pk`, `@fk`) as one token and restricted column parens strictly to `@fk(...)` (`01` §2.1–§2.2). |
| **`F-3`** | Missing inline record literals in `FaroExpr` | Added `{ field: expr, ... }` to `PrimaryExpr` (`01` §2.2); used directly in `workers.faro` `c1_emit_backpressure`, deleting helper boilerplate. |
| **`F-4`** | `RangeSpec` missing in `AttrVal` | Added `RangeSpec` to `AttrVal` (`01` §2.2); `bounded_counter(c, 0..1)` now parses directly in Domains 2 & 3. |
| **`F-5`** | Non-chainable `* - [...] + [...]` | Added repeatable `WildcardSet` (`01` §2.2) in both `AttrVal` and `PortBody`; exercised in `checkout.faro` `refundOrder` and `refund_flow`. |
| **`F-6`** | `:` vs. `=>` + `IDENT` vs. `TAG_LIT` outcomes (`A4`) | Unified all outcome variants onto `TAG_LIT` (`'CardDeclined'`) and `=>` across `PortBody` and `StepDecl` (`01` §2.1–§2.2). |
| **`F-7`** | Non-SQL `machine` state sets + `AttrList` types (`A3`) | Added normative `AttrList` Schema Table (`01` §2.5) documenting mutually exclusive `stored_in` vs. `states: [...]` and `instances: N`. |
| **`#58`** | Keyword collisions in op-lines (`A1`/`A5`), vacuous machines (`B1`/`B2`), bus soundness (`B3`/`D1`), unwired `A_*` (`B5`), `G4` `env(...)` (`B6`), `FamilyId` (`C1`), flat names (`C2`), local `@Attr` (`D4`) | Shrunk reserved words to `26` + `Word` field rule + complete `OpLine` dispatch table; made Domain 1 & 3 machines 1-line falsifiable; remodeled Domain 3 over `instances: 2` + recurring `source`; wired 100% of `A_*` assumptions; retired `@ledger_transition`. |

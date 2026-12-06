# Faro — Pre-Code Formal Verification & Agent Blueprints (`.faro`)

**Faro** (`faro-lang/faro`) is a language-agnostic architecture, schema, contract, and flow specification language + deterministic formal verifier built for **human–agent software engineering** across Rust, C#, Go, TypeScript, Python, and Java.

> **Status:** `v0.2.0` — Pure Rust `.faro 0.2` compiler, Deep `E3` SQL & concurrency verifier (`E0`–`E3` + `z3`), CLI, multi-root stdio MCP server (`faro mcp`), stdio LSP server (`faro lsp`) + JetBrains Rider plugin, compact blueprints, offline HTML/Mermaid renderer, and Astro Starlight Learn portal.
> **Documentation Portal:** **[https://faro-lang.github.io/faro/](https://faro-lang.github.io/faro/)** *(auto-deployed from `learn/` via GitHub Pages)*

---

## Why Faro?

Coding agents are fast at writing code — and fast at shipping subtle distributed bugs (double charges, locks held across external RPCs, missed idempotency keys, leaked cleanup obligations) that pass unit and smoke tests.

Faro catches those bugs **in milliseconds before executable code is written**:

1. **Model architecture, contracts, state machines, locks, obligations, and flows in `.faro`** — never Turing-complete algorithms (complex logic stays in your target language as contracted black-box `port`s).
2. **Prove every interleaving deterministically (`E0`–`E3` + optional `z3`):** Catch range/nullability errors, circular dependencies, PostgreSQL `read_committed` lost updates, post-commit crash leaks, lock deadlocks, locks across external I/O, obligation leaks, and concurrent races in milliseconds with minimal counterexample traces.
3. **Hand coding agents a Compact Blueprint (`faro packet --kind blueprint` / `faro mcp`):** In controlled Rust + C# A/B trials (`make verify-eval`), compact blueprints cut escaped bugs from **`24/120` → `0/120` (`-100%`)** across both `gemini-neon` and `gemini-flash` at **`1.40×`** total trajectory tokens.

| Measured Benchmark (`make verify-gates` / `make verify-eval` / `make bench`) | Result |
| :--- | :--- |
| **Rust + C# A/B Bug Prevention (Exp 2D — Compact Blueprint)** | **`24/120 → 0/120` escaped bugs (`-100.0%`)** |
| **Total Token Cost vs. No-Faro Control (Exp 2D)** | **`1.40×`** (`4,557` vs `3,255` tok; `avg_turns = 1.00`, smaller output than Control) |
| **Blind Historical OSS Bug Recall (Trial 1, live `v0.2` + `z3`)** | **`3/3` flows** (`0.67×` Wolverine, `0.60×` Hyperswitch; `JasperFx/wolverine#5439` & `juspay/hyperswitch#14931`) |
| **Warm Formal Proof Latency (all 4 catalogs)** | **`iam-showcase` `1.89 ms`**, **`webhook-showcase` `5.59 ms`**, **`faro-self` `≤ 13.08 ms`**, **`acme-platform` `≤ 124.96 ms`** (`p50`) |
| **Live `z3` Vacuity & Cross-OS Determinism** | **`22/22` vacuity kills** across all 4 shipped catalogs (`0` warnings); **`15/15` macOS↔Linux SHA-256 parity** |

---

## 2-Minute Quickstart

### Prerequisites
- Rust toolchain (`1.95+`, pinned via `rust-toolchain.toml`)
- Optional: `z3` on `$PATH` (e.g. `brew install z3` / `apt install z3`) for full `E2b` relational SMT checks. Without `z3`, `E0`, `E1`, `E2a`, and `E3` still run 100% natively in Rust and honestly report `smt=none`.

### 1. Build `faro`
```bash
make build-release
# Binary is at ./target/release/faro
```

### 2. Watch `E3` Catch a Real Concurrency Bug
Run `faro prove` on the intentionally buggy coupon-redemption tutorial spec:

```bash
./target/release/faro prove learn/snippets/first-spec-buggy
```

Faro immediately prints the minimal 2-actor counterexample:

```text
app/coupons.faro:62:1: error[E_INVARIANT_VIOLATED]: App::Coupons::redeem_coupon_flow: always invariant `App::Coupons::at_most_one_redemption` violated
  cex [E_INVARIANT_VIOLATED]: always invariant `App::Coupons::at_most_one_redemption` violated
    1. [actor 0] redeem_coupon_flow.s1_mark: coupon_store.mark_redeemed -> ok | CouponLifecycle='Redeemed'(redemptions=1)
    2. [actor 1] redeem_coupon_flow.s1_mark: coupon_store.mark_redeemed -> ok | CouponLifecycle='Redeemed'(redemptions=2)
```

Now prove the fixed spec, the PostgreSQL `read_committed` IAM showcase, and the full multi-service `acme-platform` catalog:

```bash
./target/release/faro prove --vacuity learn/snippets/first-spec
./target/release/faro prove --vacuity examples/iam-showcase
./target/release/faro prove --vacuity --assumption-sensitivity examples/acme-platform
```

### 3. Export an Agent-Ready Compact Blueprint (~340–900 tokens)
```bash
./target/release/faro packet examples/acme-platform \
  --target App::Commerce::Checkout::checkout_flow \
  --kind blueprint \
  --max-tokens 2500
```

---

## Connecting Coding Agents via MCP (`faro mcp`)

`faro mcp` runs a zero-network stdio JSON-RPC 2.0 MCP server (`protocolVersion: "2024-11-05"`) that works across **zero, one, or multiple open repositories** — and starts cleanly even when a repo has no `faro.toml` yet.

### 1. Register `faro` Once (Recommended — Global Multi-Repo Setup)

**Antigravity / Cursor / Claude Desktop / Windsurf (JSON config):**

```json
{
  "mcpServers": {
    "faro": {
      "command": "/absolute/path/to/faro/target/release/faro",
      "args": ["mcp"]
    }
  }
}
```

**Claude Code (CLI):**

```bash
claude mcp add faro -- /absolute/path/to/faro/target/release/faro mcp
```

IDEs that implement MCP `roots/list` automatically share your open workspace folders with `faro mcp` (including live updates via `notifications/roots/list_changed`).

### 2. Optional Startup Flags (`--root`, Single Catalog, `--max-sessions`)

For MCP clients that do not advertise workspace `roots`, or when you want to pin explicit directories:

```bash
# Multi-root allowlist (repeatable --root)
./target/release/faro mcp --root /abs/path/to/payments-api --root /abs/path/to/orders-svc

# Single catalog directory (or subdirectory inside a catalog)
./target/release/faro mcp /abs/path/to/your-catalog

# Optional: override LRU cached catalog limit (default: 16)
./target/release/faro mcp --root /abs/path/to/monorepo --max-sessions 32
```

### 3. The 6 Exposed MCP Tools

| Tool | Purpose |
| :--- | :--- |
| **`faro_guide`** | Version-locked, token-budgeted guide to `.faro` (`overview`, `syntax`, `semantics`, `std`, `ops`, `reverse_engineer`, `examples`, `mcp`). Works even before any `faro.toml` exists. CLI mirror: `faro guide [topic]`. |
| **`faro_catalogs`** | Lists open workspace roots and discovered `faro.toml` catalogs (with onboarding hints for repos without `.faro` specs yet). |
| **`faro_slice`** | Token-budgeted architectural slice (`full` or `@boundary`) returning `base` digest and local IDs. |
| **`faro_what_if`** | Stateless speculative dry-run of 0–3 op-line patch variants, or **empty-ops audit mode** (omitting ops automatically returns all findings, `line:col` parse/lex diagnostics, and optional `check_vacuity: true`). |
| **`faro_propose`** | Governed write path: validates `base` digest CAS and op-lines, re-verifies, and persists a pending proposal under `.faro/proposals/` for human `faro proposal approve`. |
| **`faro_packet`** | Exports `blueprint` (recommended), `checklist`, `work_package`, `scenarios`, or Postgres `ddl`. |

### 4. Common Agent Workflows

- **Reverse-engineer an existing codebase into `.faro` (no `faro.toml` yet):**
  1. Agent calls `faro_guide(topic: "reverse_engineer")` and `faro_guide(topic: "examples")` to learn `.faro` syntax, verification semantics, and code-to-spec mapping.
  2. Agent writes `faro.toml` + `.faro/<namespace>.faro` in the target repo.
  3. Agent validates immediately via `faro_what_if(catalog: "/abs/path/to/repo", depth: "prove", check_vacuity: true)` (or CLI `faro prove --vacuity`).
- **Work across multiple repositories in one IDE session:**
  - Call `faro_catalogs` to see all discovered catalogs across your open roots.
  - Pass `"catalog": "/abs/path/to/repo"` (or any file/subdirectory inside that repo) on `faro_slice`, `faro_what_if`, `faro_propose`, or `faro_packet`. If only one catalog exists, `catalog` can be omitted; if multiple exist, omitting `catalog` safely returns `E_AMBIGUOUS_CATALOG` listing all candidates.

### 5. CLI Quick Reference for Guide & Audit

```bash
./target/release/faro guide                          # Overview + topic index
./target/release/faro guide reverse_engineer         # Code-to-.faro modeling guide
./target/release/faro guide syntax --format json     # Machine-readable cheat sheet
./target/release/faro what-if examples/faro-self --vacuity
```

---

## Documentation & Learning Portal (`learn/`)

Read the online docs at **[https://faro-lang.github.io/faro/](https://faro-lang.github.io/faro/)**, or run the Astro Starlight portal locally (requires Node + `pnpm`):

```bash
make docs-serve
# Opens at http://localhost:9098/faro/
```

Or explore the technical specifications directly:
- [docs/lang/03-faro-v0.2-syntax-spec.md](./docs/lang/03-faro-v0.2-syntax-spec.md) — **Active `.faro 0.2` language specification**, EBNF grammar, defaults, `what-if` op-lines & Deep `E3` SQL semantics
- [docs/lang/01-faro-language-spec.md](./docs/lang/01-faro-language-spec.md) — Archived `.faro` v0.1 decidability-boundary & core design baseline
- [docs/phase1/04-v0.1-evaluation.md](./docs/phase1/04-v0.1-evaluation.md) — Full empirical evaluation report (Trial 1 + Experiments 2A–2D)
- [docs/phase1/05-agent-mcp-contract.md](./docs/phase1/05-agent-mcp-contract.md) — Agent MCP contract

---

## Workspace Layout & Licensing

This repository uses a clean **two-tier license split** (see [`LICENSE`](./LICENSE)):

| Path | License | Contents |
| :--- | :---: | :--- |
| **`crates/faro_syntax/`** | **MIT** ([`LICENSE-MIT`](./LICENSE-MIT)) | Pure Rust `.faro` lexer, parser, AST, diagnostics, and lossless canonical formatter — free for VS Code/Zed/JetBrains extensions, linters, and third-party tooling. |
| **`docs/`**, **`editors/`**, **`examples/`**, **`learn/`**, **`tools/`** | **MIT** ([`LICENSE-MIT`](./LICENSE-MIT)) | `.faro 0.2` spec, canonical TextMate grammar & JetBrains Rider plugin (`editors/`), 4 verified catalogs (`webhook-showcase`, `iam-showcase`, `acme-platform`, `faro-self`), Astro Learn portal, reference EBNF parser, and offline evaluation suite. |
| **`crates/faro_engine/`** | **BSL 1.1** ([`LICENSE-BSL`](./LICENSE-BSL)) | Resolver, `std::*` expanders, `E0`–`E3` + `z3` prover, Deep SQL semantics, vacuity, LSP engine, `slice`, `what_if`, `propose`, `packet`/`blueprint`, and HTML/Mermaid renderer. |
| **`crates/faro_cli/`** | **BSL 1.1** ([`LICENSE-BSL`](./LICENSE-BSL)) | Native `faro` CLI binary, stdio `faro mcp` server, and stdio `faro lsp` language server. |

**BSL 1.1 Summary:** Free for individuals, academics, open-source projects, and internal company software engineering use. Prohibits embedding, offering, or hosting as a competing commercial verification product, visual architecture workbench, or hosted verification service without a commercial license. Automatically converts to **Apache-2.0 on 2030-11-30**.

---

## Feedback, Feature Requests & Pull Requests

Due to our internal development and verification process, **we do not accept external pull requests** at this time.

However, we **strongly encourage you to open a GitHub Issue** for:
- **Feature requests & language ergonomics ideas** (missing patterns, target-language needs, MCP workflow improvements)
- **Bug reports & counterexample edge cases** (with a minimal `.faro` snippet if possible)
- **Questions & feedback** on the `.faro` syntax, blueprints, or documentation

Your issues directly shape the roadmap and future releases of Faro.

---

## Development & Verification Commands

```bash
make help          # List all targets
make build         # Build debug binaries into ./target/debug
make build-release # Build optimized binaries into ./target/release
make ci                 # Run rustfmt --check, clippy (-D warnings), and >=90% line coverage
make verify-gates       # Run make ci + .faro fmt-check + strict EBNF parse + 22/22 4-catalog live z3 vacuity
make verify-determinism # Verify byte-identical SHA-256 outputs across macOS and Linux Docker
make verify-eval        # Offline deterministic replay of Trial 1 (v0.2) + Trial 2A/2B/2C/2D
make bench              # Run 4-catalog warm latency benchmarks
make docs               # Verify learn/snippets/ with faro (--vacuity) and build Astro Learn site
make docs-serve         # Serve Astro Learn site locally at http://localhost:9098
make jetbrains-plugin   # Build and test the JetBrains Rider plugin (v0.2.0)
```

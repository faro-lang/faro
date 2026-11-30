# Faro — Pre-Code Formal Verification & Agent Blueprints (`.faro`)

**Faro** (`faro-lang/faro`) is a language-agnostic architecture, schema, contract, and flow specification language + deterministic formal verifier built for **human–agent software engineering** across Rust, C#, Go, TypeScript, Python, and Java.

> **Status:** `v0.1.1` Public Alpha — Pure Rust compiler, `E0`–`E3` + `z3` formal verifier, CLI, stdio MCP server (`faro mcp`), compact implementation blueprints, offline HTML/Mermaid renderer, and Astro Starlight Learn portal.
> **Documentation Portal:** **[https://faro-lang.github.io/faro/](https://faro-lang.github.io/faro/)** *(auto-deployed from `learn/` via GitHub Pages)*

---

## Why Faro?

Coding agents are fast at writing code — and fast at shipping subtle distributed bugs (double charges, locks held across external RPCs, missed idempotency keys, leaked cleanup obligations) that pass unit and smoke tests.

Faro catches those bugs **in milliseconds before executable code is written**:

1. **Model architecture, contracts, state machines, locks, obligations, and flows in `.faro`** — never Turing-complete algorithms (complex logic stays in your target language as contracted black-box `port`s).
2. **Prove every interleaving deterministically (`E0`–`E3` + optional `z3`):** Catch range/nullability errors, circular dependencies, lock deadlocks, locks across external I/O, obligation leaks, and concurrent races in `< 100 ms` with minimal counterexample traces.
3. **Hand coding agents a 20–37 line Compact Blueprint (`faro packet --kind blueprint` / `faro mcp`):** In controlled Rust + C# A/B trials (`make verify-eval`), compact blueprints cut escaped bugs from **`24/120` → `0/120` (`-100%`)** across both `gemini-neon` and `gemini-flash` at **`1.40×`** total trajectory tokens (~1.3k prompt tokens).

| Measured Benchmark (`make verify-eval`, offline & deterministic) | Result |
| :--- | :--- |
| **Rust + C# A/B Bug Prevention (Exp 2D — Compact Blueprint)** | **`24/120 → 0/120` escaped bugs (`-100.0%`)** |
| **Total Token Cost vs. No-Faro Control (Exp 2D)** | **`1.40×`** (`4,557` vs `3,255` tok; `avg_turns = 1.00`, smaller output than Control) |
| **Blind Historical OSS Bug Recall (Trial 1)** | **`3/3` flows** (including `JasperFx/wolverine#5439` & `juspay/hyperswitch#14931`) |
| **Warm Formal Proof Latency (`acme-platform`)** | **`p95 = 98.5 ms`** (`faro slice = 2.7 ms`) |
| **Live `z3` Vacuity Gate** | **`29/29` vacuity kills** across all 3 shipped example catalogs |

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
app/coupons.faro:67:1: error[E_INVARIANT_VIOLATED]: App::Coupons::redeem_coupon_flow: always invariant `App::Coupons::at_most_one_redemption` violated
  cex [E_INVARIANT_VIOLATED]: always invariant `App::Coupons::at_most_one_redemption` violated
    1. [actor 0] redeem_coupon_flow.s1_mark: coupon_store.markRedeemed -> ok | CouponLifecycle='Redeemed'(redemptions=1)
    2. [actor 1] redeem_coupon_flow.s1_mark: coupon_store.markRedeemed -> ok | CouponLifecycle='Redeemed'(redemptions=2)
```

Now prove the fixed spec (and the full multi-service `acme-platform` catalog):

```bash
./target/release/faro prove --vacuity learn/snippets/first-spec
./target/release/faro prove --vacuity --assumption-sensitivity examples/acme-platform
```

### 3. Export an Agent-Ready Compact Blueprint (~600–1,600 tokens)
```bash
./target/release/faro packet examples/acme-platform \
  --target App::Commerce::Checkout::checkout_flow \
  --kind blueprint \
  --max-tokens 2500
```

---

## Connecting Coding Agents via MCP (`faro mcp`)

Add `faro` to Claude Code, Cursor, Antigravity, or any MCP client over stdio JSON-RPC 2.0:

```json
{
  "mcpServers": {
    "faro": {
      "command": "/absolute/path/to/faro/target/release/faro",
      "args": ["mcp", "/absolute/path/to/your-catalog"]
    }
  }
}
```

Exposes 4 token-budgeted tools with byte-identical CLI parity:
- **`faro_slice`** — Token-budgeted architectural slice (`full` or `@boundary`)
- **`faro_what_if`** — Stateless speculative op-line verification and 3-way variant comparison
- **`faro_propose`** — Governed pending proposals with compare-and-swap (`base_digest`)
- **`faro_packet`** — Exports `blueprint` (recommended), `checklist`, `work_package`, `scenarios`, or Postgres `ddl`

---

## Documentation & Learning Portal (`learn/`)

Read the online docs at **[https://faro-lang.github.io/faro/](https://faro-lang.github.io/faro/)**, or run the Astro Starlight portal locally (requires Node + `pnpm`):

```bash
make docs-serve
# Opens at http://localhost:9098/faro/
```

Or explore the technical specifications directly:
- [docs/lang/01-faro-language-spec.md](./docs/lang/01-faro-language-spec.md) — `.faro` v0.1 language specification & EBNF grammar
- [docs/lang/02-multi-domain-validation.md](./docs/lang/02-multi-domain-validation.md) — 3-domain `.faro` validation & Core Kernel closure
- [docs/phase1/04-v0.1-evaluation.md](./docs/phase1/04-v0.1-evaluation.md) — Full empirical evaluation report (Trial 1 + Experiments 2A–2D)
- [docs/phase1/05-agent-mcp-contract.md](./docs/phase1/05-agent-mcp-contract.md) — Agent MCP contract

---

## Workspace Layout & Licensing

This repository uses a clean **two-tier license split** (see [`LICENSE`](./LICENSE)):

| Path | License | Contents |
| :--- | :---: | :--- |
| **`crates/faro_syntax/`** | **MIT** ([`LICENSE-MIT`](./LICENSE-MIT)) | Pure Rust `.faro` lexer, parser, AST, diagnostics, and lossless canonical formatter — free for VS Code/Zed/JetBrains extensions, linters, and third-party tooling. |
| **`docs/`**, **`examples/`**, **`learn/`**, **`tools/`** | **MIT** ([`LICENSE-MIT`](./LICENSE-MIT)) | `.faro` language spec, verified catalogs (`webhook-showcase`, `acme-platform`, `faro-self`), Astro Learn portal, reference EBNF parser, and offline evaluation suite. |
| **`crates/faro_engine/`** | **BSL 1.1** ([`LICENSE-BSL`](./LICENSE-BSL)) | Resolver, `std::*` expanders, `E0`–`E3` + `z3` prover, vacuity, `slice`, `what_if`, `propose`, `packet`/`blueprint`, and HTML/Mermaid renderer. |
| **`crates/faro_cli/`** | **BSL 1.1** ([`LICENSE-BSL`](./LICENSE-BSL)) | Native `faro` CLI binary and stdio `faro mcp` server. |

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
make ci            # Run rustfmt --check, clippy (-D warnings), and >=90% line coverage
make verify-gates  # Run make ci + .faro fmt-check + strict EBNF parse + 29/29 live z3 vacuity
make verify-eval   # Offline deterministic replay of Trial 1 + Trial 2A/2B/2C/2D
make docs          # Verify learn/snippets/ with faro and build Astro Learn site
make docs-serve    # Serve Astro Learn site locally at http://localhost:9098
```

# Contributing to Faro (`faro-lang/faro`)

Thank you for your interest in contributing to the `.faro` language and verification toolchain!

## Repository & License Boundaries

- **`crates/faro_syntax/`, `docs/`, `examples/`, `learn/`, `tools/`** are licensed under **MIT** (`LICENSE-MIT`).
- **`crates/faro_engine/` and `crates/faro_cli/`** are licensed under **BSL 1.1** (`LICENSE-BSL`, converting to Apache-2.0 on `2030-11-30`).

Please preserve the strict dependency boundary:
- `crates/faro_syntax` must have **zero** dependencies on `faro_engine`, `faro_cli`, async runtimes, or external crates.
- `crates/faro_engine` must remain pure, synchronous, deterministic (`BTreeMap`/`BTreeSet` everywhere, `#![forbid(unsafe_code)]`, zero network).
- `crates/faro_cli` stays a thin CLI + stdio MCP adapter over `faro_engine`.

## Quality Gates

Before opening a pull request, run from the repository root:

```bash
make ci            # rustfmt --check + clippy (pedantic + nursery, -D warnings) + >=90% line coverage
make verify-gates  # full CI + .faro fmt-check + strict EBNF parser + 3-catalog vacuity (+ live z3)
make docs          # if you edited learn/ or tutorial snippets
```

## Licensing Note for Contributions

By submitting a pull request to this repository, you agree that your contributions to MIT-licensed paths are licensed under `LICENSE-MIT`, and your contributions to BSL-1.1-licensed paths (`crates/faro_engine/`, `crates/faro_cli/`) are licensed under `LICENSE-BSL` (including its automatic conversion to Apache-2.0 on the Change Date) and may be included in commercial distributions by the Licensor.

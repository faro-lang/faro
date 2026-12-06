# Faro Plugin for JetBrains Rider & IntelliJ IDEs

Official MIT-licensed JetBrains IDE plugin for the [`.faro`](https://faro-lang.github.io/faro/) architecture, schema, contract, and flow specification language.

## Features

- **Instant Syntax Highlighting (TextMate):** Bundled from [`editors/grammars/faro.tmLanguage.json`](../grammars/faro.tmLanguage.json) with `///` Markdown doc comments, comment toggling (`//`, `/* */`), and bracket matching.
- **Semantic Highlighting & Live Intelligence (`faro lsp`):**
  - Context-aware, visibility-enforced autocompletion (`::`, `.`, `@`, `[`, `'`)
  - Live `E0`–`E2a` static diagnostics (`source: faro (E0-E2a)`)
  - Quick Documentation hover (`.faro` signatures, visibility, descriptions, macro parameters)
  - Go-to-Definition (`Ctrl`/`Cmd`+Click) across namespaces, ports, columns, and `std::*` macros
  - Canonical `Reformat Code` via `faro fmt`
  - Native Structure View (`textDocument/documentSymbol`) automatically enabled on **Rider 2025.3+**

> **Verification scope note:** Live editor squiggles run fast static checks (`E0`–`E2a`) to keep typing responsive (`< 50 ms`). Run `faro prove --vacuity` in the terminal for full `E2b` (`z3`) and `E3` bounded concurrency verification.

## Requirements

- **JetBrains Rider `2025.3+`** (or IntelliJ IDEA Ultimate, RustRover, GoLand, WebStorm, PyCharm Pro, CLion `2025.3+` with `com.intellij.modules.lsp` and bundled TextMate plugin).
- **`faro` CLI binary** installed on `PATH` (e.g. `cargo install --path crates/faro_cli` -> `~/.cargo/bin/faro`) or configured under **Settings -> Tools -> Faro**.

## Building Locally

Requires **JDK 21** (automatically detects `/Applications/Rider.app/Contents` on macOS, or downloads Rider `2025.3` otherwise):

```bash
./editors/jetbrains/gradlew -p editors/jetbrains test buildPlugin
```

Install the generated archive `editors/jetbrains/build/distributions/faro-jetbrains-*.zip` in Rider via **Settings -> Plugins -> Gear Icon -> Install Plugin from Disk...**.

# Feedback & Contributions (`faro-lang/faro`)

Thank you for your interest in Faro!

## Pull Request Policy

Due to our internal development and formal-verification process, **we do not accept external pull requests** at this time. Please do not spend time preparing code PRs before discussing ideas in an issue — unsolicited external PRs will be closed without merging.

## How You Can Help

We **warmly welcome GitHub Issues** and use them directly to prioritize future development:

- **Feature Requests:** Tell us which distributed patterns, standard-library helpers, CLI/MCP workflows, or target-language blueprint features would help your team most.
- **Bug Reports:** Share unexpected compiler diagnostics, missed counterexamples, formatter quirks, or documentation gaps (a small `.faro` reproducer helps tremendously).
- **Questions & Discussions:** Ask about modeling locks, obligations, sagas, or integrating `faro mcp` with your coding agents.

## Local Development (Maintainers & Forks)

If you are exploring the source or running checks on a personal fork:

```bash
make ci            # rustfmt --check + clippy (pedantic + nursery, -D warnings) + >=90% line coverage
make verify-gates  # full CI + .faro fmt-check + strict EBNF parser + 3-catalog vacuity (+ live z3)
make verify-eval   # deterministic offline replay of Trial 1 + Trial 2A/2B/2C/2D
make docs          # verify tutorial snippets + build Astro Starlight Learn site
```

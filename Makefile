.DEFAULT_GOAL := help

COVERAGE_MIN := 90
COVERAGE_IGNORE := crates/faro_cli/src/main\.rs
DOCS_PORT ?= 9098

.PHONY: help build build-release check fmt fmt-check lint test coverage bench ci verify-gates verify-determinism verify-eval docs docs-serve jetbrains-plugin clean

help: ## Show available targets
	@awk 'BEGIN {FS = ":.*## "} /^[a-zA-Z0-9_-]+:.*## / {printf "  \033[36m%-15s\033[0m %s\n", $$1, $$2}' $(MAKEFILE_LIST)

build: ## Build workspace debug binaries into ./target/debug
	env -u CARGO_TARGET_DIR cargo build --workspace

build-release: ## Build workspace release binaries into ./target/release
	env -u CARGO_TARGET_DIR cargo build --workspace --release

check: ## Type-check all workspace crates and targets
	cargo check --workspace --all-targets

fmt: ## Format all Rust source files with rustfmt
	cargo fmt --all

fmt-check: ## Verify Rust formatting without modifying files
	cargo fmt --all -- --check

lint: ## Run Clippy across all targets (warnings are errors)
	cargo clippy --workspace --all-targets -- -D warnings

test: ## Run all workspace unit and integration tests
	cargo test --workspace

coverage: ## Run tests with LLVM line coverage gate (>= $(COVERAGE_MIN)%)
	@command -v cargo-llvm-cov >/dev/null 2>&1 || { echo "error: cargo-llvm-cov not installed (run: cargo install cargo-llvm-cov --locked)"; exit 1; }
	cargo llvm-cov --workspace --ignore-filename-regex '$(COVERAGE_IGNORE)' --summary-only --fail-under-lines $(COVERAGE_MIN)

bench: ## Run workspace benchmarks
	cargo bench --workspace

ci: fmt-check lint coverage ## Run full local CI quality gates (fmt, clippy, coverage)

verify-gates: ci build ## Run make ci, .faro fmt-check, strict parser, and 4-catalog vacuity (+ live z3 if installed)
	./target/debug/faro fmt --check examples/acme-platform/.faro examples/faro-self/.faro examples/iam-showcase/.faro examples/webhook-showcase/.faro
	python3 tools/faro_ref/faro_strict_parse.py .
	find examples -type f -name '*.faro' | sort | xargs python3 tools/faro_ref/faro_strict_parse.py --files
	@if command -v z3 >/dev/null 2>&1; then \
		python3 tools/ci/verify_gates.py --faro-bin target/debug/faro --check-examples --require-z3; \
	else \
		python3 tools/ci/verify_gates.py --faro-bin target/debug/faro --check-examples; \
	fi

verify-determinism: ## Verify byte-identical SHA-256 manifests across native macOS and Linux Docker (requires Docker + z3)
	bash tools/ci/verify_linux_determinism.sh

verify-eval: build-release ## Deterministically replay Trial 1 authoring + Trial 2A/2B/2C/2D Rust+C# A/B evaluation offline
	set -eu; \
	work=$$(mktemp -d "$${TMPDIR:-/tmp}/faro-eval.XXXXXXXX"); \
	trap 'rm -f "$$work/authoring.json"; rmdir "$$work"' EXIT; \
	python3 -B tools/v01_eval/score_authoring.py --faro-bin target/release/faro --require-z3 --format line; \
	python3 -B tools/v01_eval/score_authoring.py --faro-bin target/release/faro --require-z3 --format json > "$$work/authoring.json"; \
	python3 -B tools/v01_eval/score_ab.py --check-oracle --runs-dir tools/v01_eval/ab/runs --authoring-report "$$work/authoring.json" --format line; \
	python3 -B tools/v01_eval/score_ab.py --runs-dir tools/v01_eval/ab/runs_2b --prompts-dir tools/v01_eval/ab/prompts_2b --authoring-report "$$work/authoring.json" --format line; \
	python3 -B tools/v01_eval/score_ab.py --runs-dir tools/v01_eval/ab/runs_2c --prompts-dir tools/v01_eval/ab/prompts_2c --authoring-report "$$work/authoring.json" --format line; \
	python3 -B tools/v01_eval/score_ab.py --runs-dir tools/v01_eval/ab/runs_2d --prompts-dir tools/v01_eval/ab/prompts_2d --authoring-report "$$work/authoring.json" --format line

docs: build ## Verify tutorial .faro snippets and build Faro Learn site (Astro Starlight)
	python3 -B learn/scripts/verify_snippets.py --faro-bin target/debug/faro
	@if [ ! -d learn/node_modules ]; then pnpm --dir learn install --frozen-lockfile; fi
	pnpm --dir learn run build

docs-serve: build ## Verify snippets and serve Faro Learn locally at http://localhost:$(DOCS_PORT)/faro/
	python3 -B learn/scripts/verify_snippets.py --faro-bin target/debug/faro
	@if [ ! -d learn/node_modules ]; then pnpm --dir learn install --frozen-lockfile; fi
	ASTRO_TELEMETRY_DISABLED=1 pnpm --dir learn exec astro dev --port $(DOCS_PORT) --host 127.0.0.1

jetbrains-plugin: ## Build and test the JetBrains Rider plugin (uses Rider JBR or JAVA_HOME)
	@java_home="$${JAVA_HOME:-}"; \
	if [ -z "$$java_home" ] && [ -d "/Applications/Rider.app/Contents/jbr/Contents/Home" ]; then \
		java_home="/Applications/Rider.app/Contents/jbr/Contents/Home"; \
	fi; \
	if [ -n "$$java_home" ]; then \
		JAVA_HOME="$$java_home" PATH="$$java_home/bin:$$PATH" ./editors/jetbrains/gradlew -p editors/jetbrains test buildPlugin; \
	else \
		./editors/jetbrains/gradlew -p editors/jetbrains test buildPlugin; \
	fi

clean: ## Remove Cargo build, coverage, and Learn site build artifacts
	env -u CARGO_TARGET_DIR cargo clean
	rm -rf target *.profraw *.profdata learn/_site learn/.astro

# Keep staged binaries and coverage cleanup outside the shipping target tree.
.PHONY: m9-check
m9-check: ## Check the isolated M9 candidate and its evidence inventory
	set -e; \
	export CARGO_TARGET_DIR="$(CURDIR)/.m9/target"; \
	export CARGO_LLVM_COV_TARGET_DIR="$$CARGO_TARGET_DIR/llvm-cov-target"; \
	cargo clippy --workspace --all-targets --features faro_engine/m9-stage -- -D warnings; \
	cargo test --workspace --features faro_engine/m9-stage; \
	cargo llvm-cov --workspace --features faro_engine/m9-stage --ignore-filename-regex '$(COVERAGE_IGNORE)' --summary-only --fail-under-lines $(COVERAGE_MIN); \
	python3 -B tools/ci/check_m9.py

.PHONY: m9-verify m9-without-solver
m9-verify: ## Run both local M9 verification passes, with and without Z3
	z3 --version
	$(MAKE) verify-gates
	$(MAKE) m9-check
	$(MAKE) m9-without-solver

m9-without-solver: ## Test shipping and staged builds with Z3 hidden from PATH
	python3 -B tools/ci/m9_without_solver.py

.PHONY: m10-check
m10-check: ## Verify M10 evidence due through the current slice
	CARGO_TARGET_DIR="$(CURDIR)/.m9/m10/target" python3 -B tools/ci/check_m10.py --due --require-z3

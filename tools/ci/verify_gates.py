#!/usr/bin/env python3
"""Deterministic CI verification gates for Faro Studio.

Zero external dependencies (Python 3 stdlib only). Supports:
  --check-examples [--require-z3]   Verify `faro prove --vacuity --format json` across all 4
                                    canonical example catalogs and (with `--require-z3`) run
                                    a live relational `z3` (`E2b`) unrealizability probe.
  --emit-determinism-manifest PATH  Run canonical CLI commands inside an isolated temp copy
                                    of `examples/`, assert zero temp-path leakage, and write
                                    a sorted SHA-256 manifest of all stdout + `.faro/out/` bytes.
  --diff-manifests A B              Assert two platform manifests are byte-for-byte identical.
"""

from __future__ import annotations

import argparse
import difflib
import hashlib
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

EXAMPLES = [
    "examples/acme-platform",
    "examples/faro-self",
    "examples/iam-showcase",
    "examples/webhook-showcase",
]


def run_cmd(args: list[str], cwd: Path | None = None) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(
        args,
        cwd=str(cwd) if cwd else None,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )


def check_examples(faro_bin: Path, repo_root: Path, require_z3: bool) -> None:
    for rel in EXAMPLES:
        cat_dir = repo_root / rel
        proc = run_cmd(
            [str(faro_bin), "prove", "--vacuity", "--format", "json", str(cat_dir)]
        )
        if proc.returncode != 0:
            sys.stderr.write(
                f"FAIL: `faro prove --vacuity` exited {proc.returncode} on {rel}\n"
                f"stderr:\n{proc.stderr.decode('utf-8', errors='replace')}\n"
            )
            sys.exit(1)
        payload = json.loads(proc.stdout.decode("utf-8"))
        if not payload.get("ok"):
            sys.exit(f"FAIL: {rel} returned ok={payload.get('ok')}")
        if payload.get("errors") != 0 or payload.get("warnings") != 0:
            sys.exit(
                f"FAIL: {rel} errors={payload.get('errors')} warnings={payload.get('warnings')}"
            )
        vac = payload.get("vacuity") or {}
        total = int(vac.get("total", 0))
        killed = int(vac.get("killed", 0))
        if total <= 0 or killed != total:
            sys.exit(f"FAIL: {rel} vacuity {killed}/{total} (expected 100% kills)")
        smt = payload.get("smt_solver")
        if require_z3 and smt != "z3":
            sys.exit(f"FAIL: {rel} expected smt_solver='z3', got {smt!r}")
        if rel == "examples/faro-self":
            bindings = payload.get("bindings") or {}
            bp = int(bindings.get("bound_ports", 0))
            bi = int(bindings.get("bound_invariants", 0))
            if bp <= 0 or bi != 8:
                sys.exit(
                    f"FAIL: {rel} expected bindings.bound_ports>0 and bound_invariants==8, got {bindings!r}"
                )
        print(f"OK {rel}: smt={smt} vacuity={killed}/{total} errors=0 warnings=0")

    if require_z3:
        run_live_z3_negative_probe(faro_bin)


def run_live_z3_negative_probe(faro_bin: Path) -> None:
    """Verify `z3` (`E2b`) catches a relational unrealizable contract that `E2a` cannot reject."""
    with tempfile.TemporaryDirectory(prefix="faro_z3_probe_") as td:
        root = Path(td)
        (root / ".faro" / "app").mkdir(parents=True)
        (root / "faro.toml").write_text(
            '[catalog]\nname = "z3-probe"\nfaro = "0.2"\nroot = ".faro"\n',
            encoding="utf-8",
        )
        (root / ".faro" / "app" / "z3probe.faro").write_text(
            "faro 0.2\n\n"
            "/// Coupled LIA parity contract that pure-Rust E2a interval analysis cannot reject.\n"
            "namespace App::Z3Probe\n\n"
            "pub component math {\n"
            "  [effects: [pure]]\n"
            "  pub port parity(x: Int(0..10)) {\n"
            "    returns {\n"
            "      ok: { a: Int(0..10), b: Int(0..10) },\n"
            "    }\n"
            "    ensures: result.a + result.b == input.x && result.a - result.b == 1\n"
            "  }\n"
            "}\n",
            encoding="utf-8",
        )
        proc = run_cmd([str(faro_bin), "prove", "--format", "json", str(root)])
        if proc.returncode == 0:
            sys.exit("FAIL: live z3 negative probe unexpectedly exited 0")
        payload = json.loads(proc.stdout.decode("utf-8"))
        if payload.get("smt_solver") != "z3":
            sys.exit(f"FAIL: live z3 probe smt_solver={payload.get('smt_solver')!r} != 'z3'")
        diags = payload.get("diagnostics") or []
        matched = any(
            d.get("code") == "E_CONTRACT_MISMATCH"
            and "SMT counterexample found" in (d.get("message") or "")
            for d in diags
        )
        if not matched:
            sys.exit(
                f"FAIL: live z3 probe did not emit E_CONTRACT_MISMATCH with 'SMT counterexample found': {diags}"
            )
        print("OK live-z3 negative probe: smt=z3 caught relational unrealizable contract")


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def assert_no_temp_leak(label: str, data: bytes, forbidden_tokens: set[str]) -> None:
    for tok in sorted(forbidden_tokens):
        if tok and tok.encode("utf-8") in data:
            sys.exit(f"FAIL: temp directory token `{tok}` leaked into `{label}`")


def emit_determinism_manifest(faro_bin: Path, repo_root: Path, out_path: Path) -> None:
    entries: dict[str, str] = {}
    with tempfile.TemporaryDirectory(prefix="faro_det_") as td:
        tmp_root = Path(td)
        forbidden_tokens = {str(tmp_root), str(tmp_root.resolve()), tmp_root.name}
        for rel in EXAMPLES:
            shutil.copytree(repo_root / rel, tmp_root / rel)

        # Inline deterministic FactsBundle fixture for `examples/faro-self` (`conformance:faro-self`).
        facts_fixture = tmp_root / "faro_self_facts.json"
        facts_fixture.write_text(
            json.dumps(
                {
                    "schema_version": 1,
                    "extractor": {
                        "lang": "rust",
                        "tool": "ci-fixture",
                        "version": "0.2.0",
                    },
                    "file_unknowns": {},
                    "symbols": [
                        {
                            "symbol": "faro_syntax::parse_file",
                            "file": "crates/faro_syntax/src/lib.rs",
                            "kind": "fn",
                            "outcomes_complete": True,
                        },
                        {
                            "symbol": "faro_engine::catalog::Catalog::load",
                            "file": "crates/faro_engine/src/catalog/mod.rs",
                            "kind": "method",
                            "outcomes_complete": False,
                        },
                        {
                            "symbol": "faro_engine::check::check_catalog",
                            "file": "crates/faro_engine/src/check/mod.rs",
                            "kind": "fn",
                            "outcomes_complete": True,
                        },
                        {
                            "symbol": "faro_engine::query::diff::diff_catalogs",
                            "file": "crates/faro_engine/src/query/diff/mod.rs",
                            "kind": "fn",
                            "outcomes_complete": True,
                        },
                        {
                            "symbol": "faro_engine::conformance::run_conformance",
                            "file": "crates/faro_engine/src/conformance/mod.rs",
                            "kind": "fn",
                            "outcomes_complete": True,
                        },
                    ],
                    "tests": [
                        {
                            "symbol": "disk_faro_self_proves_all_eight_flows_zero_vacuous_and_catches_self_mutants",
                            "file": "crates/faro_engine/tests/prove_and_mutants.rs",
                            "kind": "test",
                        },
                        {
                            "symbol": "what_if_variants_scoped_lock_unwrap_pattern_owned_and_determinism",
                            "file": "crates/faro_engine/tests/query_and_what_if.rs",
                            "kind": "test",
                        },
                        {
                            "symbol": "propose_cas_evidence_approve_reject_tamper_and_session_refresh",
                            "file": "crates/faro_engine/tests/propose_and_packet.rs",
                            "kind": "test",
                        },
                    ],
                },
                sort_keys=True,
            ),
            encoding="utf-8",
        )

        commands: list[tuple[str, list[str]]] = [
            (
                "prove:acme-platform",
                ["prove", "--vacuity", "--format", "json", str(tmp_root / "examples/acme-platform")],
            ),
            (
                "prove:faro-self",
                ["prove", "--vacuity", "--format", "json", str(tmp_root / "examples/faro-self")],
            ),
            (
                "prove:iam-showcase",
                ["prove", "--vacuity", "--format", "json", str(tmp_root / "examples/iam-showcase")],
            ),
            (
                "prove:webhook-showcase",
                ["prove", "--vacuity", "--format", "json", str(tmp_root / "examples/webhook-showcase")],
            ),
            (
                "slice:acme-checkout",
                [
                    "slice",
                    str(tmp_root / "examples/acme-platform"),
                    "--target",
                    "App::Commerce::Checkout::checkout_service.submitOrder",
                    "--radius",
                    "1",
                    "--format",
                    "json",
                ],
            ),
            (
                "diff:iam-vs-webhook",
                [
                    "diff",
                    str(tmp_root / "examples/iam-showcase"),
                    str(tmp_root / "examples/webhook-showcase"),
                    "--format",
                    "json",
                ],
            ),
            (
                "what-if:acme-prove",
                [
                    "what-if",
                    str(tmp_root / "examples/acme-platform"),
                    "--depth",
                    "prove",
                    "--format",
                    "json",
                ],
            ),
            (
                "packet:acme-checklist",
                [
                    "packet",
                    str(tmp_root / "examples/acme-platform"),
                    "--target",
                    "App::Commerce::Checkout",
                    "--kind",
                    "checklist",
                    "--format",
                    "json",
                ],
            ),
            (
                "packet:acme-scenarios",
                [
                    "packet",
                    str(tmp_root / "examples/acme-platform"),
                    "--target",
                    "App::Commerce::Checkout",
                    "--kind",
                    "scenarios",
                    "--format",
                    "json",
                ],
            ),
            (
                "packet:acme-work_package",
                [
                    "packet",
                    str(tmp_root / "examples/acme-platform"),
                    "--target",
                    "App::Commerce::Checkout",
                    "--kind",
                    "work_package",
                    "--format",
                    "json",
                ],
            ),
            (
                "packet:acme-ddl",
                [
                    "packet",
                    str(tmp_root / "examples/acme-platform"),
                    "--target",
                    "App::Commerce::Checkout",
                    "--kind",
                    "ddl",
                    "--format",
                    "json",
                ],
            ),
            (
                "packet:iam-ddl",
                [
                    "packet",
                    str(tmp_root / "examples/iam-showcase"),
                    "--target",
                    "App::Security::Iam",
                    "--kind",
                    "ddl",
                    "--format",
                    "json",
                ],
            ),
            (
                "conformance:faro-self",
                [
                    "conformance",
                    str(tmp_root / "examples/faro-self"),
                    "--facts",
                    str(facts_fixture),
                    "--format",
                    "json",
                ],
            ),
        ]

        for label, cli_args in commands:
            proc = run_cmd([str(faro_bin), *cli_args])
            if proc.returncode != 0:
                sys.stderr.write(
                    f"FAIL: `{label}` exited {proc.returncode}\n"
                    f"stderr:\n{proc.stderr.decode('utf-8', errors='replace')}\n"
                )
                sys.exit(1)
            assert_no_temp_leak(label, proc.stdout, forbidden_tokens)
            entries[f"stdout:{label}"] = sha256_bytes(proc.stdout)

        for cat_name, cat_rel, min_files in (
            ("acme-platform", "examples/acme-platform", 3),
            ("iam-showcase", "examples/iam-showcase", 1),
        ):
            out_dir = tmp_root / cat_rel / ".faro/out"
            if not out_dir.is_dir():
                sys.exit(f"FAIL: expected {cat_rel}/.faro/out artifacts were not created")
            artifact_files = sorted(p for p in out_dir.iterdir() if p.is_file())
            if len(artifact_files) < min_files:
                sys.exit(
                    f"FAIL: expected >= {min_files} packet artifacts in {cat_name}, found {len(artifact_files)}"
                )
            for art in artifact_files:
                data = art.read_bytes()
                art_label = f"artifact:{cat_name}/{art.name}"
                assert_no_temp_leak(art_label, data, forbidden_tokens)
                entries[art_label] = sha256_bytes(data)

    lines = [f"{entries[k]}  {k}\n" for k in sorted(entries)]
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("".join(lines), encoding="utf-8")
    print(f"OK wrote determinism manifest ({len(lines)} entries) -> {out_path}")


def diff_manifests(path_a: Path, path_b: Path) -> None:
    text_a = path_a.read_text(encoding="utf-8").splitlines(keepends=True)
    text_b = path_b.read_text(encoding="utf-8").splitlines(keepends=True)
    if text_a != text_b:
        diff = "".join(
            difflib.unified_diff(text_a, text_b, fromfile=str(path_a), tofile=str(path_b))
        )
        sys.stderr.write(f"FAIL: cross-machine determinism mismatch!\n{diff}\n")
        sys.exit(1)
    print(f"OK cross-machine byte-determinism verified ({len(text_a)} identical SHA-256 entries)")


def main() -> None:
    parser = argparse.ArgumentParser(description="Faro Studio CI verification gates")
    parser.add_argument("--faro-bin", type=Path, help="Path to compiled `faro` binary")
    parser.add_argument(
        "--repo-root",
        type=Path,
        default=Path(__file__).resolve().parents[2],
        help="Repository root directory",
    )
    parser.add_argument("--check-examples", action="store_true")
    parser.add_argument("--require-z3", action="store_true")
    parser.add_argument("--emit-determinism-manifest", type=Path)
    parser.add_argument("--diff-manifests", nargs=2, type=Path, metavar=("A", "B"))
    args = parser.parse_args()

    ran_any = False
    if args.check_examples:
        if not args.faro_bin:
            sys.exit("--faro-bin is required with --check-examples")
        check_examples(args.faro_bin, args.repo_root, args.require_z3)
        ran_any = True
    if args.emit_determinism_manifest:
        if not args.faro_bin:
            sys.exit("--faro-bin is required with --emit-determinism-manifest")
        emit_determinism_manifest(args.faro_bin, args.repo_root, args.emit_determinism_manifest)
        ran_any = True
    if args.diff_manifests:
        diff_manifests(args.diff_manifests[0], args.diff_manifests[1])
        ran_any = True
    if not ran_any:
        parser.print_help()
        sys.exit(2)


if __name__ == "__main__":
    main()

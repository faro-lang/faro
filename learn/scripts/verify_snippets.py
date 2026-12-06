#!/usr/bin/env python3
"""Verify every tutorial .faro catalog under learn/snippets/ with the real faro binary.

Guarantees that all documentation snippets parse strictly, pass `faro fmt --check`,
pass `faro check`, and match their expected `faro prove` verdict:
- Positive snippets: `faro prove --vacuity --format json` returns exit 0, 0 errors,
  0 warnings, and 100% vacuity kills (`killed == total > 0`).
- Negative snippets (`expect_violated.txt`): `faro prove --format json` returns non-zero,
  reports every expected diagnostic code in `diagnostics[].code`, and has zero `E_PARSE`
  or `E_PORT_NON_TOTAL` noise.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path


def run(cmd: list[str]) -> tuple[int, str, str]:
    proc = subprocess.run(cmd, capture_output=True, text=True)
    return proc.returncode, proc.stdout, proc.stderr


def main() -> int:
    repo_root = Path(__file__).resolve().parents[2]
    strict_parser = repo_root / "tools/faro_ref/faro_strict_parse.py"

    parser = argparse.ArgumentParser(description="Verify learn/snippets/ .faro catalogs")
    parser.add_argument("--faro-bin", type=Path, default=repo_root / "target/debug/faro")
    parser.add_argument("--snippets-dir", type=Path, default=repo_root / "learn/snippets")
    args = parser.parse_args()

    if not args.faro_bin.exists():
        sys.stderr.write(f"error: faro binary not found at {args.faro_bin}\n")
        return 1

    catalogs = sorted(p.parent for p in args.snippets_dir.glob("*/faro.toml"))
    if not catalogs:
        sys.stderr.write(f"error: no snippet catalogs found under {args.snippets_dir}\n")
        return 1

    all_faro_files = sorted(args.snippets_dir.glob("*/*/**/*.faro"))
    if not all_faro_files:
        sys.stderr.write(f"error: no .faro files found under {args.snippets_dir}\n")
        return 1
    rc, out, err = run(
        ["python3", "-B", str(strict_parser), "--files", *(str(p) for p in all_faro_files)]
    )
    if rc != 0:
        sys.stderr.write(f"FAIL strict parse on learn/snippets:\n{out}{err}\n")
        return 1

    for cat in catalogs:
        faro_dir = cat / ".faro"
        rc_fmt, out_fmt, err_fmt = run([str(args.faro_bin), "fmt", "--check", str(faro_dir)])
        if rc_fmt != 0:
            sys.stderr.write(f"FAIL fmt --check on {cat}:\n{out_fmt}{err_fmt}\n")
            return 1

        rc_chk, out_chk, err_chk = run([str(args.faro_bin), "check", str(cat)])
        if rc_chk != 0:
            sys.stderr.write(f"FAIL check on {cat}:\n{out_chk}{err_chk}\n")
            return 1

        expect_file = cat / "expect_violated.txt"
        if expect_file.exists():
            expected_codes = [
                line.strip()
                for line in expect_file.read_text(encoding="utf-8").splitlines()
                if line.strip() and not line.strip().startswith("#")
            ]
            if not expected_codes:
                sys.stderr.write(f"FAIL {cat}: {expect_file} contains no expected diagnostic codes\n")
                return 1
            rc_pr, out_pr, err_pr = run([str(args.faro_bin), "prove", "--format", "json", str(cat)])
            if rc_pr == 0:
                sys.stderr.write(f"FAIL {cat}: expected VIOLATED ({expected_codes}), got PROVED\n")
                return 1
            try:
                payload = json.loads(out_pr)
            except json.JSONDecodeError as exc:
                sys.stderr.write(f"FAIL {cat}: invalid prove JSON ({exc}):\n{out_pr}\n{err_pr}\n")
                return 1
            diag_codes = {d.get("code", "") for d in payload.get("diagnostics", [])}
            for forbidden in ("E_PARSE", "E_PORT_NON_TOTAL"):
                if forbidden in diag_codes:
                    sys.stderr.write(
                        f"FAIL {cat}: unexpected diagnostic {forbidden!r} in negative snippet (got {sorted(diag_codes)})\n"
                    )
                    return 1
            for code in expected_codes:
                if code not in diag_codes:
                    sys.stderr.write(
                        f"FAIL {cat}: expected {code!r} in diagnostics[].code (got {sorted(diag_codes)})\n"
                    )
                    return 1
            print(f"OK snippet {cat.name}: expected VIOLATED ({', '.join(expected_codes)})")
        else:
            rc_pr, out_pr, err_pr = run(
                [str(args.faro_bin), "prove", "--vacuity", "--format", "json", str(cat)]
            )
            if rc_pr != 0:
                sys.stderr.write(f"FAIL prove --vacuity on {cat}:\n{out_pr}\n{err_pr}\n")
                return 1
            try:
                payload = json.loads(out_pr)
            except json.JSONDecodeError as exc:
                sys.stderr.write(f"FAIL {cat}: invalid prove JSON ({exc}):\n{out_pr}\n{err_pr}\n")
                return 1
            errors = int(payload.get("errors", 0))
            warnings = int(payload.get("warnings", 0))
            vac = payload.get("vacuity") or {}
            total = int(vac.get("total", 0))
            killed = int(vac.get("killed", 0))
            if errors != 0 or warnings != 0 or total == 0 or killed != total:
                sys.stderr.write(
                    f"FAIL {cat}: expected 0 errors, 0 warnings, killed==total>0; "
                    f"got errors={errors}, warnings={warnings}, vacuity={killed}/{total}\n{out_pr}\n"
                )
                return 1
            print(f"OK snippet {cat.name}: PROVED (vacuity={killed}/{total}, warnings=0)")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())

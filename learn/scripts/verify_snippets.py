#!/usr/bin/env python3
"""Verify every tutorial .faro catalog under learn/snippets/ with the real faro binary.

Guarantees that all documentation snippets parse strictly, pass `faro fmt --check`,
pass `faro check`, and match their expected `faro prove` verdict (either PROVED or
an explicitly declared `expect_violated.txt` diagnostic code for negative examples).
"""

from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path


def run(cmd: list[str]) -> tuple[int, str, str]:
    proc = subprocess.run(cmd, capture_output=True, text=True)
    return proc.returncode, proc.stdout, proc.stderr


def main() -> int:
    parser = argparse.ArgumentParser(description="Verify learn/snippets/ .faro catalogs")
    parser.add_argument("--faro-bin", type=Path, default=Path("target/debug/faro"))
    parser.add_argument("--snippets-dir", type=Path, default=Path("learn/snippets"))
    args = parser.parse_args()

    if not args.faro_bin.exists():
        sys.stderr.write(f"error: faro binary not found at {args.faro_bin}\n")
        return 1

    catalogs = sorted(p.parent for p in args.snippets_dir.glob("*/faro.toml"))
    if not catalogs:
        sys.stderr.write(f"error: no snippet catalogs found under {args.snippets_dir}\n")
        return 1

    all_faro_files = sorted(args.snippets_dir.glob("*/*/**/*.faro"))
    if all_faro_files:
        rc, out, err = run(
            ["python3", "-B", "tools/faro_ref/faro_strict_parse.py", "--files", *(str(p) for p in all_faro_files)]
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
        rc_pr, out_pr, err_pr = run([str(args.faro_bin), "prove", str(cat)])
        combined = f"{out_pr}\n{err_pr}"
        if expect_file.exists():
            expected_codes = [
                line.strip()
                for line in expect_file.read_text(encoding="utf-8").splitlines()
                if line.strip() and not line.strip().startswith("#")
            ]
            if rc_pr == 0:
                sys.stderr.write(f"FAIL {cat}: expected VIOLATED ({expected_codes}), got PROVED\n")
                return 1
            for code in expected_codes:
                if code not in combined:
                    sys.stderr.write(f"FAIL {cat}: expected {code!r} in prove output:\n{combined}\n")
                    return 1
            print(f"OK snippet {cat.name}: expected VIOLATED ({', '.join(expected_codes)})")
        else:
            if rc_pr != 0:
                sys.stderr.write(f"FAIL prove on {cat}:\n{combined}\n")
                return 1
            print(f"OK snippet {cat.name}: PROVED")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())

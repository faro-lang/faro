#!/usr/bin/env python3
"""Shared deterministic utilities for Faro v0.1/v0.2 Exit-Gate Evaluation.

Zero third-party dependencies (Python 3 stdlib only). Mirrors `estimate_tokens` from
`crates/faro_engine/src/query/mod.rs` and `tools/agent_edit_eval/score.py`, plus temp-dir
catalog isolation from `tools/ci/verify_gates.py`.
"""

from __future__ import annotations

import hashlib
import json
import math
import re
import shutil
import subprocess
from pathlib import Path
from typing import Any


def repo_root() -> Path:
    return Path(__file__).resolve().parent.parent.parent


def estimate_tokens(text: str) -> int:
    """Deterministic token estimator matching `faro_lang::query::estimate_tokens`."""
    byte_proxy = math.ceil(len(text.encode("utf-8")) / 4)
    lex_count = 0
    in_word = False
    for ch in text:
        if ch.isascii() and (ch.isalnum() or ch == "_"):
            if not in_word:
                lex_count += 1
                in_word = True
        else:
            in_word = False
            if not ch.isspace():
                lex_count += 1
    return max(byte_proxy, lex_count)


# Matches v0.2 `///` doc-comment lines (exact 3 slashes, not `////+`) and legacy v0.1 `description "..."`.
_FARO_DOC_COMMENT_RE = re.compile(r"^[ \t]*///(?!/).*$\n?", re.MULTILINE)
_FARO_DESC_RE = re.compile(r'\bdescription\s+"(?:\\.|[^"\\])*"', re.DOTALL)


def strip_faro_descriptions(text: str) -> str:
    """Remove `///` doc comments (and legacy `description "..."`) for normative-only token accounting."""
    without_docs = _FARO_DOC_COMMENT_RE.sub("", text)
    return _FARO_DESC_RE.sub("", without_docs)


def count_non_blank_lines(text: str) -> int:
    return sum(1 for line in text.splitlines() if line.strip())


def slice_lines(text: str, ranges: list[list[int]] | list[tuple[int, int]]) -> str:
    """Extract audited 1-indexed inclusive [start_line, end_line] slices from text."""
    lines = text.splitlines(keepends=True)
    if not ranges:
        return text
    out: list[str] = []
    for start, end in ranges:
        if start < 1 or end < start or end > len(lines):
            raise ValueError(
                f"Invalid line range [{start}, {end}] for file with {len(lines)} lines"
            )
        out.extend(lines[start - 1 : end])
    return "".join(out)


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    return sha256_bytes(path.read_bytes())


def sha256_text(text: str) -> str:
    return sha256_bytes(text.encode("utf-8"))


def canonical_json(obj: Any) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=True)


def sha256_json(obj: Any) -> str:
    return sha256_text(canonical_json(obj))


def copy_catalog_to_temp(src_catalog_dir: Path, tmp_root: Path, name: str | None = None) -> Path:
    """Copy a `.faro` catalog to an isolated temp directory so `examples/` stays read-only."""
    dest = tmp_root / (name or src_catalog_dir.name)
    if dest.exists():
        shutil.rmtree(dest)

    def _ignore(_dir: str, entries: list[str]) -> set[str]:
        return {e for e in entries if e in {".faro_tmp", "target", "__pycache__"}}

    shutil.copytree(src_catalog_dir, dest, ignore=_ignore)
    # Strip any pre-existing `.faro/out` or `.faro/proposals` inside the temp copy
    for sub in (".faro/out", ".faro/proposals"):
        p = dest / sub
        if p.exists():
            shutil.rmtree(p)
    return dest


def run_faro(
    faro_bin: Path,
    args: list[str],
    cwd: Path | None = None,
    timeout_sec: int = 60,
) -> tuple[int, str, str]:
    """Run the `faro` CLI binary with deterministic environment and timeout."""
    proc = subprocess.run(
        [str(faro_bin), *args],
        cwd=str(cwd) if cwd else None,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        timeout=timeout_sec,
        check=False,
    )
    return proc.returncode, proc.stdout, proc.stderr


def load_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def write_json(path: Path, obj: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(obj, indent=2, sort_keys=True, ensure_ascii=True) + "\n",
        encoding="utf-8",
    )

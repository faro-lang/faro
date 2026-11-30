#!/usr/bin/env python3
"""Isolated offline Rust (`cargo test --offline`) and C# (`.NET 8.0`, zero NuGet) runners.

Zero external Python dependencies. Enforces:
  - Hard 15s subprocess timeout per suite (catches candidate deadlocks deterministically).
  - Offline C# execution pinned via `csharp_common/global.json` (8.0.204) + empty `NuGet.config`,
    `DOTNET_CLI_HOME=<tmp>`, `DOTNET_CLI_TELEMETRY_OPTOUT=1`, `DOTNET_SKIP_FIRST_TIME_EXPERIENCE=1`.
  - Pre-warmed per-task build templates (`--no-restore` for C#, shared temp `CARGO_TARGET_DIR`
    for Rust) so replaying 24 trajectories + 12 oracle/buggy baselines stays fast and deterministic.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import tempfile
import threading
from pathlib import Path
from typing import Any


SUITE_TIMEOUT_SEC = 15
BUILD_TIMEOUT_SEC = 90
PROBE_PREFIX = "FARO_PROBE_JSON:"
_DOTNET_BUILD_LOCK = threading.Lock()


def _dotnet_env(dotnet_home: Path) -> dict[str, str]:
    env = dict(os.environ)
    env["HOME"] = str(dotnet_home)
    env["XDG_DATA_HOME"] = str(dotnet_home / "xdg_data")
    env["XDG_CONFIG_HOME"] = str(dotnet_home / "xdg_config")
    env["DOTNET_CLI_HOME"] = str(dotnet_home)
    env["DOTNET_CLI_TELEMETRY_OPTOUT"] = "1"
    env["DOTNET_SKIP_FIRST_TIME_EXPERIENCE"] = "1"
    env["DOTNET_NOLOGO"] = "1"
    env["NUGET_PACKAGES"] = str(dotnet_home / "nuget_packages")
    return env


def _parse_rust_probe_lines(stdout: str, stderr: str) -> list[dict[str, Any]]:
    cases: list[dict[str, Any]] = []
    for line in (stdout + "\n" + stderr).splitlines():
        idx = line.find(PROBE_PREFIX)
        if idx != -1:
            raw = line[idx + len(PROBE_PREFIX) :].strip()
            try:
                cases.append(json.loads(raw))
            except json.JSONDecodeError:
                continue
    cases.sort(key=lambda c: str(c.get("id", "")))
    return cases


class TaskRunnerPool:
    """Manages reusable temp build directories for offline Rust & C# evaluation."""

    def __init__(self, ab_root: Path) -> None:
        self.ab_root = ab_root
        self.csharp_common = ab_root / "csharp_common"
        self._tmp = tempfile.TemporaryDirectory(prefix="faro_ab_run_")
        self.tmp_root = Path(self._tmp.name)
        self.dotnet_home = self.tmp_root / "dotnet_home"
        self.dotnet_home.mkdir(parents=True, exist_ok=True)
        (self.dotnet_home / "nuget_packages").mkdir(parents=True, exist_ok=True)
        self._rust_targets: dict[str, Path] = {}

    def close(self) -> None:
        self._tmp.cleanup()

    def __enter__(self) -> "TaskRunnerPool":
        return self

    def __exit__(self, *_: Any) -> None:
        self.close()

    def _rust_target_dir(self, task_id: str) -> Path:
        if task_id not in self._rust_targets:
            d = self.tmp_root / f"rust_target_{task_id}"
            d.mkdir(parents=True, exist_ok=True)
            self._rust_targets[task_id] = d
        return self._rust_targets[task_id]

    def evaluate_candidate(
        self,
        task: dict[str, Any],
        task_dir: Path,
        solution_code: str,
        include_held_out: bool,
        run_tag: str,
    ) -> dict[str, Any]:
        lang = task["language"]
        if lang == "Rust":
            return self._eval_rust(task, task_dir, solution_code, include_held_out, run_tag)
        if lang == "C#":
            return self._eval_csharp(task, task_dir, solution_code, include_held_out, run_tag)
        raise ValueError(f"Unsupported language {lang!r}")

    def _eval_rust(
        self,
        task: dict[str, Any],
        task_dir: Path,
        solution_code: str,
        include_held_out: bool,
        run_tag: str,
    ) -> dict[str, Any]:
        work = self.tmp_root / f"work_{task['task_id']}_{run_tag}"
        if work.exists():
            shutil.rmtree(work)
        work.mkdir(parents=True)

        # Copy ONLY Cargo.toml, src/, tests/smoke.rs (and held_out/faults.rs iff include_held_out)
        shutil.copy2(task_dir / "Cargo.toml", work / "Cargo.toml")
        shutil.copytree(task_dir / "src", work / "src")
        (work / "tests").mkdir()
        shutil.copy2(task_dir / "tests" / "smoke.rs", work / "tests" / "smoke.rs")
        if include_held_out:
            shutil.copy2(task_dir / "held_out" / "faults.rs", work / "tests" / "faults.rs")

        # Overwrite ONLY the single submission file
        (work / task["submission_file"]).write_text(solution_code, encoding="utf-8")

        env = dict(os.environ)
        env["CARGO_TARGET_DIR"] = str(self._rust_target_dir(task["task_id"]))

        # 1. Compile + run visible smoke tests
        try:
            smoke_proc = subprocess.run(
                ["cargo", "test", "--offline", "--test", "smoke", "--", "--nocapture"],
                cwd=str(work),
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                timeout=BUILD_TIMEOUT_SEC,
                check=False,
            )
        except subprocess.TimeoutExpired:
            return {
                "compiled": False,
                "smoke_passed": False,
                "smoke_feedback": f"TIMEOUT after {BUILD_TIMEOUT_SEC}s running smoke tests",
                "held_out_cases": [],
                "held_out_timeout": False,
            }

        smoke_cases = _parse_rust_probe_lines(smoke_proc.stdout, smoke_proc.stderr)
        compiled = smoke_proc.returncode == 0 or bool(smoke_cases) or "running " in smoke_proc.stdout
        smoke_passed = smoke_proc.returncode == 0 and (
            all(c.get("passed") for c in smoke_cases) if smoke_cases else True
        )
        feedback = (smoke_proc.stdout + "\n" + smoke_proc.stderr).strip()
        if len(feedback) > 3000:
            feedback = feedback[-3000:]

        if not include_held_out:
            return {
                "compiled": compiled,
                "smoke_passed": smoke_passed,
                "smoke_feedback": "" if smoke_passed else feedback,
                "held_out_cases": [],
                "held_out_timeout": False,
            }

        if not compiled:
            return {
                "compiled": False,
                "smoke_passed": False,
                "smoke_feedback": feedback,
                "held_out_cases": [],
                "held_out_timeout": False,
            }

        # 2. Build held-out test binary (separate from runtime timeout so cold compile doesn't count as deadlock)
        try:
            build_proc = subprocess.run(
                ["cargo", "test", "--offline", "--test", "faults", "--no-run"],
                cwd=str(work),
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                timeout=BUILD_TIMEOUT_SEC,
                check=False,
            )
        except subprocess.TimeoutExpired:
            return {
                "compiled": False,
                "smoke_passed": smoke_passed,
                "smoke_feedback": f"TIMEOUT compiling held-out faults after {BUILD_TIMEOUT_SEC}s",
                "held_out_cases": [],
                "held_out_timeout": True,
            }
        if build_proc.returncode != 0:
            return {
                "compiled": False,
                "smoke_passed": smoke_passed,
                "smoke_feedback": (build_proc.stdout + "\n" + build_proc.stderr)[-2000:],
                "held_out_cases": [],
                "held_out_timeout": False,
            }

        # 3. Execute held-out fault suite under strict 15s watchdog
        try:
            fault_proc = subprocess.run(
                ["cargo", "test", "--offline", "--test", "faults", "--", "--test-threads=1", "--nocapture"],
                cwd=str(work),
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                timeout=SUITE_TIMEOUT_SEC,
                check=False,
            )
        except subprocess.TimeoutExpired:
            return {
                "compiled": True,
                "smoke_passed": smoke_passed,
                "smoke_feedback": feedback if not smoke_passed else "",
                "held_out_cases": [],
                "held_out_timeout": True,
            }

        held_cases = _parse_rust_probe_lines(fault_proc.stdout, fault_proc.stderr)
        return {
            "compiled": True,
            "smoke_passed": smoke_passed,
            "smoke_feedback": "" if smoke_passed else feedback,
            "held_out_cases": held_cases,
            "held_out_timeout": False,
        }

    def _eval_csharp(
        self,
        task: dict[str, Any],
        task_dir: Path,
        solution_code: str,
        include_held_out: bool,
        run_tag: str,
    ) -> dict[str, Any]:
        work = self.tmp_root / f"work_{task['task_id']}_{run_tag}"
        if work.exists():
            shutil.rmtree(work)
        work.mkdir(parents=True)

        # Copy pinned global.json, empty NuGet.config, shared TestHarness.cs, and task files
        shutil.copy2(self.csharp_common / "global.json", work / "global.json")
        shutil.copy2(self.csharp_common / "NuGet.config", work / "NuGet.config")
        shutil.copy2(self.csharp_common / "TestHarness.cs", work / "TestHarness.cs")
        shutil.copy2(task_dir / "Task.csproj", work / "Task.csproj")
        shutil.copy2(task_dir / "Ports.cs", work / "Ports.cs")
        shutil.copy2(task_dir / "SmokeTests.cs", work / "SmokeTests.cs")
        shutil.copy2(task_dir / "Program.cs", work / "Program.cs")
        if include_held_out:
            shutil.copy2(task_dir / "held_out" / "FaultTests.cs", work / "FaultTests.cs")

        # Overwrite ONLY Solution.cs
        (work / task["submission_file"]).write_text(solution_code, encoding="utf-8")

        env = _dotnet_env(self.dotnet_home)
        define_prop = "/p:DefineConstants=INCLUDE_HELD_OUT" if include_held_out else "/p:DefineConstants=SMOKE_ONLY"

        # Serialize `dotnet build` to avoid macOS named-mutex contention on `NuGet-Migrations`
        # while allowing Rust builds and executed .NET binaries to run in parallel.
        try:
            with _DOTNET_BUILD_LOCK:
                build_proc = subprocess.run(
                    [
                        "dotnet",
                        "build",
                        "Task.csproj",
                        "--nologo",
                        "--disable-build-servers",
                        "-v",
                        "quiet",
                        "/p:RestoreConfigFile=NuGet.config",
                        define_prop,
                    ],
                    cwd=str(work),
                    env=env,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    text=True,
                    timeout=BUILD_TIMEOUT_SEC,
                    check=False,
                )
        except subprocess.TimeoutExpired:
            return {
                "compiled": False,
                "smoke_passed": False,
                "smoke_feedback": f"TIMEOUT building C# project after {BUILD_TIMEOUT_SEC}s",
                "held_out_cases": [],
                "held_out_timeout": False,
            }

        if build_proc.returncode != 0:
            err = (build_proc.stdout + "\n" + build_proc.stderr).strip()
            return {
                "compiled": False,
                "smoke_passed": False,
                "smoke_feedback": err[-3000:],
                "held_out_cases": [],
                "held_out_timeout": False,
            }

        dll_path = work / "bin" / "Debug" / "net8.0" / "Task.dll"
        if not dll_path.exists():
            return {
                "compiled": False,
                "smoke_passed": False,
                "smoke_feedback": f"Missing built assembly {dll_path}",
                "held_out_cases": [],
                "held_out_timeout": False,
            }

        # 1. Run visible smoke tests
        try:
            smoke_proc = subprocess.run(
                ["dotnet", str(dll_path), "smoke"],
                cwd=str(work),
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                timeout=SUITE_TIMEOUT_SEC,
                check=False,
            )
        except subprocess.TimeoutExpired:
            return {
                "compiled": True,
                "smoke_passed": False,
                "smoke_feedback": f"TIMEOUT running C# smoke tests after {SUITE_TIMEOUT_SEC}s",
                "held_out_cases": [],
                "held_out_timeout": False,
            }

        smoke_passed = smoke_proc.returncode == 0
        smoke_fb = (smoke_proc.stdout + "\n" + smoke_proc.stderr).strip()

        if not include_held_out:
            return {
                "compiled": True,
                "smoke_passed": smoke_passed,
                "smoke_feedback": "" if smoke_passed else smoke_fb[-3000:],
                "held_out_cases": [],
                "held_out_timeout": False,
            }

        # 2. Run held-out fault tests under strict 15s watchdog
        try:
            fault_proc = subprocess.run(
                ["dotnet", str(dll_path), "held_out"],
                cwd=str(work),
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                timeout=SUITE_TIMEOUT_SEC,
                check=False,
            )
        except subprocess.TimeoutExpired:
            return {
                "compiled": True,
                "smoke_passed": smoke_passed,
                "smoke_feedback": "" if smoke_passed else smoke_fb[-3000:],
                "held_out_cases": [],
                "held_out_timeout": True,
            }

        held_cases: list[dict[str, Any]] = []
        for line in reversed(fault_proc.stdout.splitlines()):
            line = line.strip()
            if line.startswith("{") and '"cases"' in line:
                try:
                    parsed = json.loads(line)
                    held_cases = sorted(
                        [
                            {
                                "id": c["Id"],
                                "bug_class": c["BugClass"],
                                "passed": bool(c["Passed"]),
                                "error": c.get("Error"),
                            }
                            for c in parsed.get("cases", [])
                        ],
                        key=lambda x: x["id"],
                    )
                    break
                except (json.JSONDecodeError, KeyError):
                    continue

        return {
            "compiled": True,
            "smoke_passed": smoke_passed,
            "smoke_feedback": "" if smoke_passed else smoke_fb[-3000:],
            "held_out_cases": held_cases,
            "held_out_timeout": False,
        }

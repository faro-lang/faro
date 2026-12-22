"""Offline byte comparison across isolated Linux and macOS workers."""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import platform
import re
import shutil
import secrets
import stat
import subprocess
import sys
import tempfile
from materialize import ROOT, digest, read, require, regular_bytes
from inventory import DATA
from materialize import (BASE, FARO_PIN, WORKER_EXPORT, authenticated, exported, git,
                         worker_folder)

TOOL_PIN = "27b61b31d68537d95e13ca76b453307fdac1fec0016329736d4d0ba12cfa5450"


SOURCE_PIN = "c74b6b0a2497728b1e7d0d1a25431e16cde9f7409b33d90eb61b629a168f91fe"
SHIMS = {
    "Darwin-arm64": "ec1b9233e7f72990ecd8e62063fa7f6c3dfc2bec8e97f88bff165f9100ac696a",
    "Linux-x86_64": "4acc9acc76d5079515b46346a485974457b5a79893cfb01112423c89aeb5aa10",
}
DOTNET = "747662f4b2421b718c8da43775e2ba6e9716f4c3939d201421fe6af591e832ed"
DOCKER = "11e2a0b80dbfe736f2203397712361efba03be355fe95c8e82b8afc47ff53c8d"


def checked_executable(name, sha):
    path = shutil.which(name)
    require(path and digest(regular_bytes(Path(path).resolve())) == sha, "untrusted " + name)
    return Path(path).resolve()


def tool_paths(absent=False):
    path = DATA / "toolchains.json"
    require(digest(regular_bytes(path)) == TOOL_PIN, "unreviewed environment")
    config = read(path)
    require(digest(regular_bytes(DATA / "linux/Dockerfile")) == config["dockerfile"], "image spec")
    identity = platform.system() + "-" + platform.machine()
    rustup = checked_executable("rustup", SHIMS[identity])
    paths = {"rustup": rustup}
    for name, tool in config[identity].items():
        if name == "z3" and absent:
            require(shutil.which(name) is None, "solver on PATH")
            continue
        if name in ("cargo", "rustc"):
            command = [rustup, "which", "--toolchain", "1.95.0", name]
            executable = Path(subprocess.check_output(command, text=True).strip()).resolve()
            require(digest(regular_bytes(executable)) == tool["sha256"], name)
            selected = shutil.which(name)
            require(selected and (Path(selected).samefile(rustup) or Path(selected).samefile(executable)),
                    "untrusted shim")
        else:
            executable = checked_executable(name, tool["sha256"])
        if name == "python3":
            require(executable.samefile(sys.executable), "untrusted interpreter")
        paths[name] = executable
    return config, paths


def check_overrides():
    for key in os.environ:
        require(not key.startswith(("RUSTC", "RUSTFLAGS", "RUSTDOC", "CARGO_BUILD_",
                                    "CARGO_ENCODED_RUSTFLAGS", "CARGO_PROFILE_", "CARGO_ALIAS_",
                                    "DYLD_", "LD_PRELOAD", "LD_LIBRARY_PATH")) and
                (not key.startswith("CARGO_TARGET_") or key == "CARGO_TARGET_DIR"),
                "unreviewed tool override: " + key)


def check_cargo_config(cwd):
    directory = cwd.resolve(strict=True)
    for root in (directory, *directory.parents):
        for name in ("config", "config.toml"):
            path = root / ".cargo" / name
            try:
                path.lstat()
            except FileNotFoundError:
                continue
            raise ValueError(f"unexpected Cargo config: {path}")


def check_tools(absent=False):
    check_overrides()
    config, paths = tool_paths(absent)
    identity = platform.system() + "-" + platform.machine()
    for name in paths.keys() - {"rustup"}:
        version = subprocess.check_output([name, "--version"], text=True).strip()
        require(config[identity][name]["version"] == version, name)
    if not absent:
        require(subprocess.check_output(["z3", "-in"], input=b"(check-sat)\n") == b"sat\n", "z3")
    return config


@contextmanager
def environment(*, history=False, absent=False, census=False, worker_export=None):
    """Select the actual pinned binaries, independent of shell and Cargo overrides."""
    previous = os.environ.copy()
    with tempfile.TemporaryDirectory(prefix="m10-tools-") as directory:
        folder = Path(directory).resolve()
        try:
            os.environ.clear()
            for key in ("HOME", "PATH", "TMPDIR", "RUSTUP_HOME", "CARGO_TARGET_DIR", "LANG"):
                if key in previous:
                    os.environ[key] = previous[key]
            if worker_export is not None:
                os.environ[WORKER_EXPORT] = str(worker_export)
            os.environ.update(CARGO_HOME=str(folder / "cargo-home"), CARGO_NET_OFFLINE="true",
                              RUSTUP_TOOLCHAIN="1.95.0", PYTHONDONTWRITEBYTECODE="1")
            check_cargo_config(ROOT)
            config, paths = tool_paths()
            if census:
                # The native workspace census includes compile-fail doctests.
                paths["rustdoc"] = paths["rustc"].with_name("rustdoc")
            if history:
                paths["dotnet"] = checked_executable("dotnet", DOTNET)
            for name, path in paths.items():
                (folder / name).symlink_to(path)
            os.environ["PATH"] = f"{folder}:/usr/bin:/bin:/usr/sbin:/sbin"
            if absent:
                sys.path.insert(0, str(ROOT / "tools/ci"))
                from m9_without_solver import without_z3
                os.environ["PATH"] = without_z3(folder)
                require(shutil.which("z3") is None, "solver on PATH")
            require(check_tools(absent) == config, "execution environment")
            yield config
            require(check_tools(absent) == config, "tool drift")
            if history:
                checked_executable("dotnet", DOTNET)
        finally:
            os.environ.clear()
            os.environ.update(previous)


def source_list():
    files = git(
        ROOT, "ls-files", "-co", "--exclude-standard", "-z", "--",
        "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo", "crates", "examples",
        "docs/lang", "tools/ci", "tools/faro_ref", "tools/m10", "tools/v01_eval",
        "learn/snippets").decode().split("\0")
    return sorted(filter(None, files))


def source_pin(hashes):
    # The sole self-reference is the fixed-width pin literal in this module.
    name = "tools/ci/m10/portable.py"
    raw = regular_bytes(ROOT / name)
    marker = f'SOURCE_PIN = "{SOURCE_PIN}"'.encode()
    require(raw.count(marker) == 1 and hashes.get(name) == digest(raw), "pin owner")
    normalized = {**hashes, name: digest(raw.replace(marker, b'SOURCE_PIN = "' + b'0' * 64 + b'"'))}
    return digest(json.dumps(normalized, sort_keys=True).encode())


def checked_inventory(hashes):
    require(len(hashes) == 829 and source_pin(hashes) == SOURCE_PIN, "source pin")


def sources(worker=False):
    if worker:
        paths = []
        for p in ROOT.rglob("*"):
            require(not p.is_symlink(), "linked worker path")
            if p != ROOT / "inventory.json" and not p.is_dir():
                paths.append(str(p.relative_to(ROOT)))
    else:
        paths = source_list()
    parents = {parent for p in paths for parent in (ROOT / p).parents}
    require(all(stat.S_ISDIR(p.lstat().st_mode) for p in parents), "source parent")
    hashes = {}
    for rel in paths:
        path = ROOT / rel
        require(stat.S_ISREG(path.lstat().st_mode), "source type")
        hashes[rel] = digest(path.read_bytes())
    require(len(paths) == len(hashes), "duplicate source")
    checked_inventory(hashes)
    if worker:
        require(read(ROOT / "inventory.json") == hashes, "worker source inventory")
    return hashes


def create_export(folder):
    mirror = authenticated()
    folder.mkdir(mode=0o700)
    for row in mirror.rows:
        path = folder / row["id"]
        with path.open("xb") as stream:
            stream.write(mirror.cases[row["case"]][row["path"]])
        path.chmod(0o444)
    identity = folder / "identity"
    identity.write_bytes(f"{BASE} {FARO_PIN}\n".encode())
    identity.chmod(0o444)
    folder.chmod(0o555)
    require(exported(folder, mirror.rows) == mirror, "export drift")
    return mirror


def worker(out, export):
    from execute import execute, executed_cases
    from compare import check_gate, command, save_rows
    actual = sources(worker=True)
    require(worker_folder(ROOT, os.environ.get(WORKER_EXPORT)) == export, "worker selection")
    original = authenticated()
    out.mkdir(mode=0o700)
    config = check_tools()
    identity = platform.system() + "-" + platform.machine()
    (out / "identity.json").write_text(json.dumps({identity: config[identity]}))
    (out / "inventory.json").write_text(json.dumps(actual, sort_keys=True))
    for n in range(2):
        folder = out / str(n)
        folder.mkdir()
        with tempfile.TemporaryDirectory(prefix="faro-build-") as temp:
            os.environ["CARGO_TARGET_DIR"] = temp + "/target"
            commands = []
            command(["cargo", "build", "--locked", "--offline", "--bin", "faro"], commands)
            manifest = folder / "manifest"
            command([sys.executable, "-B", "tools/ci/verify_gates.py", "--faro-bin",
                            temp + "/target/debug/faro", "--emit-determinism-manifest", manifest], commands)
            expected = read(DATA / "expected/audit/determinism.json")
            require(manifest.read_text().splitlines() == expected and len(expected) == 17,
                    "legacy manifest")
            result = execute(folder / "audit", "live", worker_export=export)
            executed_cases(result)
            checked = {f"portable.{i}": (commands, {"digest": line})
                       for i, line in enumerate(manifest.read_text().splitlines())}
            check_gate("portable", checked)
            save_rows(folder, secrets.token_hex(16), "live", checked)
            data = (folder / "audit/portable.json").read_bytes()
            require(all(os.fsencode(p) not in data for p in (ROOT, temp, export)), "path leak")
            require(check_tools() == config, "tool drift")
    require(authenticated() == original, "worker export drift")
    require(sources(worker=True) == actual, "worker drift")
    from disclosure import verify_index
    observations = []
    runs = []
    for n in range(2):
        audit = out / str(n) / "audit"
        run = read(audit / "run.json")["run"]
        runs.append(run)
        observations.append(verify_index(audit, run, "live", read(audit / "portable.json")["disclosure"]))
    distinct_runs(runs)
    require(observations[0] == observations[1], "repeated physical disclosure drift")
    parity(out / "0", out / "1")


def distinct_runs(runs):
    require(all(isinstance(run, str) and re.fullmatch("[0-9a-f]{32}", run) for run in runs),
            "invalid worker audit run")
    require(len(set(runs)) == len(runs), "reused worker audit run")


def parity(left, right):
    for name in ("manifest", "audit/portable.json"):
        a, b = (left / name).read_bytes(), (right / name).read_bytes()
        require(a and a == b and digest(a) == digest(b), f"{name}: {left} vs {right}")
        print(name, digest(a))


def compare_workers(out):
    config = check_tools()
    docker = checked_executable("docker", DOCKER)
    require(config["linux"].startswith("sha256:") and len(config["linux"]) == 71, "runner")
    out.mkdir(mode=0o700)
    linux = out / "linux"
    linux.mkdir()
    with tempfile.TemporaryDirectory(prefix="m10-workers-") as private:
        parent = Path(private).resolve()
        require(not parent.is_relative_to(ROOT.parent) and ".m9" not in parent.parts, "worker location")
        tree, export = parent / "src", parent / "inputs"
        original = create_export(export)
        manifest = sources()
        for rel in manifest:
            source = ROOT / rel
            dest = tree / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, dest)
            dest.chmod(0o444)
            require(digest(dest.read_bytes()) == manifest[rel], "copy drift")
        (tree / "inventory.json").write_text(json.dumps(manifest, sort_keys=True))
        command = [sys.executable, "-B", "tools/ci/m10/portable.py", "--due", "--repeat", "2"]
        env = dict(os.environ, M10_WORKER_EXPORT=str(export), M10_OUT=str(out / "native"), CARGO_NET_OFFLINE="true")
        subprocess.run(command, cwd=tree, env=env, check=True)
        require(exported(export, original.rows) == original, "native export drift")
        subprocess.run([docker, "run", "--rm", "--pull", "never", "--network", "none",
                        "--platform", "linux/amd64", "-v", f"{tree}:/work/src:ro", "-v", f"{linux}:/out",
                        "-v", f"{export}:/work/inputs:ro", "-e", "M10_WORKER_EXPORT=/work/inputs",
                        "-w", "/work/src", "-e", "M10_OUT=/out/run", "-e", "CARGO_NET_OFFLINE=true",
                        "-e", "RUSTUP_TOOLCHAIN=1.95.0", config["linux"], "python3", *command[1:]], check=True)
        require(exported(export, original.rows) == original, "Linux export drift")
    require(sources() == manifest, "source drift")
    left, right = out / "native", linux / "run"
    require(read(left / "inventory.json") == read(right / "inventory.json") == manifest,
            "different workers")
    for folder, arch in [(left, "Darwin-arm64"), (right, "Linux-x86_64")]:
        require(read(folder / "identity.json") == {arch: config[arch]}, "worker identity")
    runs = [read(folder / repeat / "audit/run.json")["run"]
            for folder in (left, right) for repeat in ("0", "1")]
    distinct_runs(runs)
    # Keep the four independent audit locations and change only the last ID.
    try:
        distinct_runs([*runs[:-1], runs[0]])
    except ValueError as error:
        require(str(error) == "reused worker audit run", "wrong duplicate rejection")
    else:
        raise ValueError("accepted reused worker audit run")
    parity(left / "0", right / "0")
    print("M10 native and Linux manifests match", out)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--due", action="store_true", required=True)
    parser.add_argument("--repeat", type=int, choices=[2], required=True)
    parser.add_argument("--compare", action="store_true")
    args = parser.parse_args()
    if args.compare:
        compare_workers(Path(os.environ["OUT"]).resolve() if "OUT" in os.environ else
                        Path(tempfile.mkdtemp(prefix="m10-portable-")).resolve() / "reports")
    else:
        destination = Path(os.environ["M10_OUT"]).resolve()
        export = worker_folder(ROOT, os.environ.get(WORKER_EXPORT))
        with environment(worker_export=export):
            worker(destination, export)

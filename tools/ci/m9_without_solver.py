"""Run the M9 no-solver checks locally without changing installed tools."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def without_z3(temp: Path) -> str:
    """Keep tools such as cc available even when Z3 is in /usr/bin."""
    paths = []
    for entry in dict.fromkeys(os.get_exec_path()):
        directory = Path(entry)
        if os.access(directory / "z3", os.X_OK):
            mirror = temp / str(len(paths))
            mirror.mkdir()
            for tool in directory.iterdir():
                if tool.name != "z3" and tool.is_file() and os.access(tool, os.X_OK):
                    (mirror / tool.name).symlink_to(tool.absolute())
            entry = str(mirror)
        paths.append(entry)
    return os.pathsep.join(paths)


def main() -> None:
    with tempfile.TemporaryDirectory(prefix="faro-m9-") as tmp:
        path = without_z3(Path(tmp))
        if shutil.which("z3", path=path):
            sys.exit("Z3 is still on PATH")
        root = Path.cwd() / ".m9" / "without-solver"
        env = dict(os.environ, PATH=path, CARGO_TARGET_DIR=str(root / "shipping/target"))
        subprocess.run(["cargo", "test", "--workspace"], env=env, check=True)
        subprocess.run(["cargo", "build", "--bin", "faro"], env=env, check=True)
        result = subprocess.run(
            [sys.executable, "-B", "tools/ci/verify_gates.py", "--faro-bin",
             str(root / "shipping/target/debug/faro"), "--check-examples"],
            env=env, check=True, stdout=subprocess.PIPE, text=True,
        )
        print(result.stdout, end="", flush=True)
        if sum("smt=none " in line for line in result.stdout.splitlines()) != 4:
            sys.exit("Expected four catalogs with smt=none")
        env["CARGO_TARGET_DIR"] = str(root / "staged/target")
        subprocess.run(
            ["cargo", "test", "--workspace", "--features", "faro_engine/m9-stage"],
            env=env, check=True,
        )


if __name__ == "__main__":
    main()

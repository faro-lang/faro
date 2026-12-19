"""Checked reconstruction of a single immutable historical case."""
import argparse
from dataclasses import dataclass
import hashlib
import io
import subprocess
import json
import os
from pathlib import Path
import re
import shutil
import stat
import tempfile
import unicodedata

ROOT = Path(__file__).resolve().parents[3]
STUDIO = ROOT.parent / "faro-studio"
FARO_PIN = 'c9ae0781dc2d1ab8aa1ecdcc1905d70650324ea52cacecb78b638e29611643f2'
STUDIO_PIN = 'bf9fde0b0b97c0127efe1e92983fdbb82e88bfae64aa55efe0a94c702f92acd3'


def require(ok, message):
    if not ok:
        raise ValueError(message)


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate key: {key}")
        result[key] = value
    return result


def regular_bytes(path):
    require(path.is_absolute() and ".." not in path.parts, "unconfined path")
    for parent in reversed(path.parents):
        require(stat.S_ISDIR(parent.lstat().st_mode), f"unsafe parent: {parent}")
    require(stat.S_ISREG(path.lstat().st_mode), f"not a regular file: {path}")
    return path.read_bytes()


def read(path):
    return json.loads(regular_bytes(path), object_pairs_hook=unique)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def component(value):
    require(type(value) is str and re.fullmatch(r"[a-z0-9][a-z0-9_-]*", value),
            f"unsafe ID {value!r}")


def parts(path):
    require(type(path) is str and not re.search(r"[\\:\x00-\x1f]", path), "unsafe path")
    names = path.split("/")
    require(all(n not in ("", ".", "..") and not n.endswith((" ", ".")) for n in names),
            "unsafe segment")
    return names


def inventory(base):
    require(stat.S_ISDIR(base.lstat().st_mode), "linked or missing directory")
    result = set()
    for path in base.iterdir():
        mode = path.lstat().st_mode
        if stat.S_ISDIR(mode):
            result.add(path)
            result.update(inventory(path))
        else:
            require(stat.S_ISREG(mode), f"link or special file: {path}")
            result.add(path)
    return result


@dataclass(frozen=True)
class Mirror:
    rows: list
    cases: dict

    def sources(self):
        return {r["source"]: self.cases[r["case"]][r["path"]] for r in self.rows}


BASE = "39f1d9d097d060e4b84bf78c424591422db73f82"
STUDIO_BASE = "0e25b7ca9dc123434c3a4007320d56b57352d185"
PROBE_PIN = "86695106afc9151eee3e4e2ad8e4bd9a1a993bcdac519591f3da3e3388a3b488"
WORKER_EXPORT = "M10_WORKER_EXPORT"


def git(repo, *args, data=b""):
    """Read only this checkout, without inherited Git redirection or network access."""
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_ALLOW_PROTOCOL="",
               GIT_OPTIONAL_LOCKS="0", GIT_NO_LAZY_FETCH="1", GIT_NO_REPLACE_OBJECTS="1")
    directory = repo / ".git"
    require(not directory.is_symlink(), "linked git directory")
    result = subprocess.run(["git", "--no-lazy-fetch", "--no-replace-objects",
                             "--literal-pathspecs", f"--git-dir={directory}",
                             f"--work-tree={repo}", "-c", "core.fsmonitor=false", *args],
                            cwd=repo, env=env, input=data, capture_output=True)
    require(result.returncode == 0, f"{repo.name}: git {args[0]}: {result.stderr.decode(errors='replace')}")
    return result.stdout


def batch(requests, raw):
    stream = io.BytesIO(raw)
    for oid, kind, size in requests:
        header = stream.readline()
        match = re.fullmatch(oid + b" " + kind + rb" (0|[1-9][0-9]*)\n", header)
        require(match, f"missing or wrong object: {oid!r}")
        length = int(match[1])
        require(length <= len(raw) and (size is None or length == size), "object size")
        content = stream.read(length)
        require(len(content) == length and stream.read(1) == b"\n", "object framing")
        identity = hashlib.sha1(kind + b" " + match[1] + b"\0" + content).hexdigest().encode()
        require(identity == oid, "object identity")
        yield content
    require(not stream.read(), "extra objects")


def tree_ids(rows, raw):
    expected = {r["source"].encode() for r in rows}
    ids = {}
    require(raw.endswith(b"\0"), "truncated tree")
    for record in raw[:-1].split(b"\0"):
        match = re.fullmatch(rb"100644 blob ([0-9a-f]{40})\t(.+)", record)
        require(match and match[2] in expected and match[2] not in ids, "unexpected tree entry")
        ids[match[2]] = match[1]
    require(ids.keys() == expected, "missing tree entry")
    return ids


def git_blobs(repo, revision, blobs):
    requests = [(revision.encode(), b"commit", None)]
    requests.extend((oid, b"blob", size) for oid, size in blobs)
    raw = git(repo, "cat-file", "--batch", data=b"".join(k + b"\n" for k, _, _ in requests))
    return list(batch(requests, raw))[1:]


def git_inputs(repo, revision, rows):
    try:
        # Literal pathspecs only. Batch by object ID to avoid rev:path parsing and filters.
        tree = git(repo, "ls-tree", "-rz", revision, "--", *(r["source"] for r in rows))
        ids = tree_ids(rows, tree)
        return git_blobs(repo, revision, [(ids[r["source"].encode()], r["length"]) for r in rows])
    except (ValueError, OSError) as exc:
        raise ValueError(f"{repo.name}: local inputs unavailable at {revision}: {exc}") from exc


def index_rows(repo, pin):
    base = repo / "tools/m10/inputs"
    index = base / "index.json"
    data = regular_bytes(index)
    require(digest(data) == pin, "unreviewed index")
    require(inventory(base) == {index}, "index inventory")
    return json.loads(data.decode(), object_pairs_hook=unique)


def check_names(paths):
    names, files = {}, set()
    for path in paths:
        prefix = ""
        for part in parts(path):
            prefix += "/" + part
            normalized = unicodedata.normalize("NFC", prefix).casefold()
            require(names.setdefault(normalized, prefix) == prefix and prefix not in files,
                    "path collision")
        require(not any(p.startswith(prefix + "/") for p in names.values()), "prefix")
        files.add(prefix)


def check_rows(rows, groups):
    require(rows and rows == sorted(rows, key=lambda x: (x["case"].encode(), x["path"].encode())),
            "index order")
    ids = set()
    for row in rows:
        require(set(row) == {"case", "path", "id", "group", "length", "sha256", "source"},
                "index schema")
        for field in ("case", "id", "group"):
            component(row[field])
        require(row["group"] in groups and row["id"] not in ids, "group or ID")
        ids.add(row["id"])
        require(type(row["length"]) is int and row["length"] >= 0 and
                re.fullmatch("[a-f0-9]{64}", row["sha256"]), "index metadata")
    check_names(r["source"] for r in rows)
    check_names(r["case"] + "/" + r["path"] for r in rows)


def checked(rows, contents):
    require(len(contents) == len(rows), "input count")
    cases = {}
    for row, content in zip(rows, contents):
        require(len(content) == row["length"] and digest(content) == row["sha256"],
                f"changed bytes: {row['id']}")
        cases.setdefault(row["case"], {})[row["path"]] = content
    return Mirror(rows, cases)


def current_sources(repo, mirror):
    for source, content in mirror.sources().items():
        current = regular_bytes(repo / source)
        if source == "crates/faro_engine/src/parallel/probe.rs":
            require(digest(current) == PROBE_PIN, "unreviewed instrumentation")
            current = current.replace(b"mod work;\n", b"", 1).replace(
                b"        work::emit(label, ns, &rows);\n", b"", 1)
        require(current == content, f"changed source: {source}")


def exported(folder, rows):
    identity = folder / "identity"
    paths = [folder / row["id"] for row in rows]
    require(inventory(folder) == {identity, *paths}, "export inventory")
    require(regular_bytes(identity) == f"{BASE} {FARO_PIN}\n".encode(), "export identity")
    for p in (folder, identity, *paths):
        info = p.lstat()
        require(not info.st_mode & 0o222 and (p == folder or info.st_nlink == 1), "mutable export")
    return checked(rows, [regular_bytes(p) for p in paths])


def worker_folder(repo, value):
    require(repo.name == "src" and not os.path.lexists(repo / ".git")
            and regular_bytes(repo / "inventory.json"), "export outside worker")
    folder = repo.parent / "inputs"
    require(value == str(folder), "missing or misplaced worker export")
    return folder


def authenticated(repo=ROOT, pin=FARO_PIN):
    require((repo, pin) in ((ROOT, FARO_PIN), (STUDIO, STUDIO_PIN)), "index owner")
    rows = index_rows(repo, pin)
    faro = repo == ROOT
    groups = {"trial1"}
    if faro:
        groups.update(("bench", "examples", "fixtures", "guide", "learn", "probe"))
    check_rows(rows, groups)
    require((len(rows), len({r["case"] for r in rows})) == ((425, 15) if faro else (24, 6)),
            "owner inventory")
    if WORKER_EXPORT in os.environ or (repo.name == "src" and os.path.lexists(repo / "inventory.json")):
        require(faro, "worker owner")
        mirror = exported(worker_folder(repo, os.environ.get(WORKER_EXPORT)), rows)
    else:
        mirror = checked(rows, git_inputs(repo, BASE if faro else STUDIO_BASE, rows))
    current_sources(repo, mirror)
    return mirror


def materialize(files):
    temp = Path(tempfile.gettempdir()).resolve()
    require(not temp.is_relative_to(ROOT.parent) and ".m9" not in temp.parts, "temp location")
    root = Path(tempfile.mkdtemp(prefix="faro-m10-", dir=temp))
    try:
        expected = set()
        for logical, content in files.items():
            path = root
            for part in parts(logical):
                path /= part
                expected.add(path)
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("xb") as stream:
                stream.write(content)
        require(inventory(root) == expected, "output inventory")
        for logical, content in files.items():
            require((root / logical).read_bytes() == content, "output bytes")
        return root
    except BaseException:
        shutil.rmtree(root)
        raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("case")
    args = parser.parse_args()
    print(materialize(authenticated().cases[args.case]))

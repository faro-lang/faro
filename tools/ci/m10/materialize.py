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


STAGED_DELTAS = {
    "crates/faro_engine/src/query/packet/ddl_types.rs": (
        "3142be9ac0f28bf703ab1de0a3672a12a95820501b04612575a8d91ac20c7bd1",
        "5a60c95c53d06b353f48adf4b02ecec9a722af345c4cb6e77d382849fbcffecb"),
    "crates/faro_engine/src/lib.rs": (
        "b10aad3565e8c5c34217cfce451a48e0cea4514c839df2be591481b7c65d0d66",
        "eb7de6430a897300eb4d0be6aeb74d37f8ecf36e75e9ea9a3fbef79d347d1745"),
    "crates/faro_engine/src/candidate/binding_evidence.rs": (
        "b36a7c1484b0b8f05186663b14d92f3d24d1530f800abcb875799e6eebfab558",
        "04a60151991b842f8da83b2394201b85f6b87e26f0bd2745bd402e22d781480f"),
    "crates/faro_engine/src/candidate/calls.rs": (
        "3f21efbdc26a5b5358ed5d1eff42de0d24326cf40bdf4061f5ec9203ff130b5f",
        "c4edf63122cc44d46ff24598dda25efca136989cb5d0f6af5bb7f85a4eba2d17"),
    "crates/faro_engine/src/candidate/calls/static_checks.rs": (
        "bd09363ed24f76712f09b840872778083101172225d1106cd4dc008b75dd6877",
        "ed8b8b6a4afca2345d29b7c3a4a172112da612ee57d1e8b128ff9dff22494a59"),
    "crates/faro_engine/src/candidate/calls/types.rs": (
        "81ab7d0f8b108c7eaba53b79b6fdc10d0213c934d6d5e920397aadf35cf6ca66",
        "3c9b189fd772eb6c74ee8451b96c4a67555ee08c0c85a472d61bb22f6674a2e7"),
    "crates/faro_engine/src/candidate/contexts_evidence.rs": (
        "3c06a7d110acac38804dafa70e6771fd461ba93468bbecbae0537556784be7c8",
        "2fcdb4bcb27916ddb8a5039371c589afa45c6d274ae11c4500871a7ab9da0b3d"),
    "crates/faro_engine/src/candidate/contexts_evidence/fields.rs": (
        "56c71c534f67069ddf96223339ee035892cb5fc6cc9f599add8c554544a6ad6e",
        "da7e01812c89b1b6ee7c662f489296e079317ccfb4cc7ea8f385c527eeed37c8"),
    "crates/faro_engine/src/candidate/destinations_evidence.rs": (
        "805c989fc139798cfcf21a7ba74db8ee5821be5dadb272b7c364f9e631583a05",
        "fd1f771ddf9dd9c836daf5c13cf0403d8f5cb51e41076d00f4c5df6b1aeefa79"),
    "crates/faro_engine/src/candidate/destinations_evidence/challenges.rs": (
        "498218f16037945b609f4fed124b6c0c5362b8558317f1d6f518a58fcfe72de8",
        "dc3d66c53ce696b5771cf9c30aa17745b7073f6713cd764fd0100bef15743778"),
    "crates/faro_engine/src/candidate/destinations_evidence/repairs.rs": (
        "7ad582c0f06e65f3b9d7c74de8b37195e36277c28590d869c56fc900a03dd32a",
        "6cccada8f99940491b24a298d08ebb3db1449c413f0c55a15dfda05c78e65030"),
    "crates/faro_engine/src/candidate/expansion_evidence.rs": (
        "f55a5286ef73210ff4ddfb7ca7f5056a0df0e6fcd98749f0986d1a480d505354",
        "149de6b164256871364f0ffb0adf01dfdb896c8f5f3ad01f7f8248a6d51801dd"),
    "crates/faro_engine/src/candidate/hooks_evidence.rs": (
        "30abeae799cf96a6a8ea1c2668a9ff245b79a6e269caeb758f8ac781d7065f66",
        "ae50d7acf01404b8e6b23442d4f9007cf11f94a3e949596128e12d0b8ccfc933"),
    "crates/faro_engine/src/candidate/mod.rs": (
        "6a796a44d755bbdd56d31d24dd16df34abcdfa88d247beacbb1fcd48a68f2391",
        "91f8dabf78aed37859d862ea5449bb535f5d5791a7159b6638c4e2c7960eca70"),
    "crates/faro_engine/src/candidate/preflight_evidence.rs": (
        "86f4425e446e7a9be4ed227936e4ae1152b4fff8c85f2cbacc8a9c93e6fb83a8",
        "07d5a7ea1d5867b593c06e9d37c1390f89d292d81c8fdf773e47fb542ee5d3da"),
    "crates/faro_engine/src/conformance/eval_flow.rs": (
        "fe481b29e082f01304a156cca7e2cf8203f7e972c1fc4c0b175c8a30fed4fb46",
        "b7a41931968cf57b6a28cefa861afd88cfa6bf788a818f1991a94f3b38f94e90"),
    "crates/faro_engine/src/conformance/mod.rs": (
        "263e2a8ab7ab145edd756e24803ab5cc24cad73b8a4e601be1006f46cedec564",
        "53f21bbc60b6624d2191f2c981a96057c25d1241d4c594377116021c1d91ddb7"),
    "crates/faro_engine/src/query/packet/checklist.rs": (
        "76fe0e7a77dd52ca0879865901f10ab6ca24530c00f99ff0b30f5c774c09b631",
        "79a61a383324b0e8ab78a535a6a98c108969d8d0c1a11c3d3915c3ba1bb09b4c"),
    "crates/faro_engine/src/query/packet/ddl.rs": (
        "2d64469b18058b93219af30c10e11461f75eb446990ea10f0c7dfe66557bae6e",
        "c287cc37a789676b9f238f97e9f59d6ec0df7b146fe010276523718749a6881b"),
    "crates/faro_engine/src/query/packet/mod.rs": (
        "98da41e1649e170a4f8d8547fd507b41726fc548a86e9260e537aedc25388051",
        "8cf7cf9c931f47343772316b3e4fb6b382aeee7853f602bb6a87a67bd64f79a9"),
}


def current_sources(repo, mirror):
    sources = mirror.sources()
    if repo == ROOT:
        require(len(STAGED_DELTAS) == 20 and STAGED_DELTAS.keys() <= sources.keys(),
                "staged delta inventory")
    for source, content in sources.items():
        current = regular_bytes(repo / source)
        if source in STAGED_DELTAS:
            require((digest(content), digest(current)) == STAGED_DELTAS[source],
                    f"unreviewed staged change: {source}")
            continue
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

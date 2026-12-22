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
    "crates/faro_engine/src/check/e3/explore/sources_redeliver.rs": (
        "8b872b253306dd9406aeb91c112549a69e93ece537b2bc91d0c75f6eac587908",
        "13a077faad20e5058f4b42ce2030bf2afa3fee6676b97e16908b99e508dba698"),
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
        "94546684109d1629be4bd950fff315cc092206d135c7abec8791bbdc29bf1d74"),
    "crates/faro_engine/src/candidate/calls/static_checks.rs": (
        "bd09363ed24f76712f09b840872778083101172225d1106cd4dc008b75dd6877",
        "4af2035742e582a9bb2d9ee7f37a0d40d5fc7c91edfc3f49c08ee79d7861adbb"),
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
        "5db799ada0a50b7e7b6c8138fda705f664fe69dd8d1dfaf6f1568ddc64a19516"),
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
        "d1c58841c88cc2c1bc5323ce87b840812fce18a5f04640702acabfc06d510d33"),
    "crates/faro_engine/src/candidate/mod.rs": (
        "6a796a44d755bbdd56d31d24dd16df34abcdfa88d247beacbb1fcd48a68f2391",
        "0cd2f93aec2fe7affea08bddce0f77b6f66e4ea970621dc73e01d39155e795ec"),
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
    "crates/faro_engine/src/candidate/evidence.rs": (
        "8c1de9fa9acb41a15df72a160e528e9ef59307fb212abfa086f00b2591d7b8be",
        "84e97ff342affeb4a0e3050970325061ec7c1b0a47713c9982c5cf3c465dfca0"),
    "crates/faro_engine/src/candidate/evidence/contracts.rs": (
        "61b9aec2d7c730af6c3cf9f0dba24b2817b29e210f3eda2b6a9a039620cec0d6",
        "b7fc4cb88b524ee3104179e45802b1d1302d4d4323551063ca9826eb9b7e9309"),
    "crates/faro_engine/src/candidate/evidence/input.rs": (
        "871a0cd614d37d2fc9c5331c626f357c8a25de053d0d8a96e1b8af72a8277b27",
        "47e446f2e2a10288f3c3daecb7074e8b3e44ff91ef93b1babebd24c193c2a3f2"),
    "crates/faro_engine/src/candidate/evidence/input/machines.rs": (
        "71d8ef55d2e542cdc1143c93098349fa85d74398d6d63ef3029a22431804dbc2",
        "3e5e69fc925f9f77b017b53d100a9d9dc2221d3f24a0145fdc4f3d1284f1f7b0"),
    "crates/faro_engine/src/candidate/evidence/input/ports.rs": (
        "6443829a6aec3bfe2a33f605ef65f4cbf5198f76eb233000c536bec83367ec3e",
        "8bb385b2c71db327b38c004b13b1ad94b7152c53e18a5f25e015d7d03f136553"),
    "crates/faro_engine/src/candidate/evidence/input/predicates.rs": (
        "81b8435377075f16a63c577e3e8931eff4a37cb56b8fa699ac15f24549fcb1ef",
        "ac70f36150bca3b721baddd80c716f14bf9fc1752fac0c79b4315033118367e7"),
    "crates/faro_engine/src/candidate/evidence/input/scope.rs": (
        "32aa49febe147b55aaf49c1d027ac4ca7f755b23d504e08527be03522a12f6b5",
        "4ce2dc2ca44f33de6c2198e9632f4e6c13b8266009f420793549892aa022db1e"),
    "crates/faro_engine/src/candidate/evidence/runtime.rs": (
        "5e543a51fe92aa655036d43162d121148931aab049eabc5a080e17aba3c2865c",
        "0c52becd0fffe84b0b772c963026665905aeaa8de050ce7d1af6e11bb949b07b"),
    "crates/faro_engine/src/candidate/inspection.rs": (
        "7a60007da18f30eb8eb7a1b92801bf0e84147571ec9ee5d698b0aa78f2e8da33",
        "115d33a5ee51e684dd99e95cbe80e17a9213931016d6260e2b125c3ea1fa3f02"),
    "crates/faro_engine/src/candidate/refresh/verification.rs": (
        "fc463f9c8f87acf82c349ef9b8ba2a1425f6f5679e06f9fb1f0d1268fb20d287",
        "1c96e9439b88b128f3949f63df4594966d186620ee7f3cbf3a6d0b5914241edf"),
    "crates/faro_engine/src/check/e2_smt/mod.rs": (
        "f2d9f9f76a708aa2597813bc3ae198dee8e40daf3f8a6d12a758771dd708cc24",
        "30309dfa1301de08c5cc23b0912a9140b8f510e958ca4f5ee5651d194fc50139"),
    "crates/faro_engine/src/check/e3/explore/actor_outcomes.rs": (
        "a10a38bfcc1248066fb59813018acd3bd8d39f2a7a22ff9702cb1a564fb4a796",
        "bdb2fbed6001da09e5d80c9419623b63340406af67c277da963c95667105c834"),
    "crates/faro_engine/src/check/e3/explore/audit.rs": (
        "6848ddd7205fe1578165639f40cbcf0c1934e91ff3049758fbe8e137cd3c61d3",
        "5253c46a5fe3968d51faa964416e5babe4460619c35409d06f6706e2d147c7e3"),
    "crates/faro_engine/src/check/e3/explore/mod.rs": (
        "ffbb891f68be4089b63998bb170e51a98d3d0ec0bbf27505a6e6294833d2c144",
        "390ba0f7ee8cbf4fd653f760329c49c28d72c6e6683d4398915666b626edaa44"),
    "crates/faro_engine/src/check/e3/model/flows.rs": (
        "8d8a30e9347abca164237a1d5c96122bd266f2e676bc6d0e1ed5d8d2e121780d",
        "99614b25a5e6fa3216135a148342d65ae980091743f8b94f7bd323f21fbe5a8b"),
    "crates/faro_engine/src/check/e3/model/mod.rs": (
        "c9623bc38731d9be585d5b2f1b1608f58442be86f8f40d61097a01b4d67d4e4f",
        "ec41ef3d2e2e65d227bd2c704c63b20c65e4a6c567823d5b12e7ed32e15ab5ff"),
    "crates/faro_engine/src/check/smt_solver.rs": (
        "7a6c5e8c9028d6b6ab3e461e5065954b6b085ffa0a8926338c45246f23ad314b",
        "2b66a0ad2edde84340fd74da890772b492353a5dca1e667d6a3f8cdd9588d622"),
    "crates/faro_engine/src/check/e3/explore/actor_tx.rs": (
        "74e919a8ed5d3ed339f84f373e847d064477d645a9b1256774db1f21c7440262",
        "17df6c096aa757cf596de3e6f4bc2235592bbbfa3f907926246d290eb4b06f7f"),
    "crates/faro_engine/src/check/e3/explore/invariants.rs": (
        "f68eccad92a60487feea3b88396dd96802023218ee8a031dbaf4d3e554a757c6",
        "333c7236899c80ef34d00fbbe5d9e6d672ac283c81c8f7ba9068e35e1c1c1d1b"),
    "crates/faro_engine/src/check/e3/model/checked.rs": (
        "a60e58f4e024eba6990707bcade7defc34b7c1faea4212d8e4729b017a3549d2",
        "cc164240646d7bc39a4be65a52cbb12827fe729572a0edba8e4175fa20bb35bf"),
    "crates/faro_engine/src/check/e3/explore/eval_pred.rs": (
        "af92f1b7abb837e68ec15c5bfa0fa59dd1a54a2517ad26c6aa8d8af7aac9c922",
        "7360126d69b471177d56ad25f259cf6cca1bcfe513716e05bbb6eb049ea2e9d5"),
    "crates/faro_engine/src/check/e3/explore/actor_tx_iso.rs": (
        "f5e2e18bcf2647671dca2c9c72bf6f47b76de647345ba662cb2e72b0a1456fc7",
        "de6bd188b9bdedd0ade2084e761a76008d6ec87404b3a3e47668a848d9038002"),
    "crates/faro_engine/src/candidate/core.rs": (
        "aaf10236536b26a39814039fb67ea739413bd1f1f7c63f7b387f2a424df1f4af",
        "9fcc320078cd06b63548d2099c1e56b9204805ea6a2790a047750c76610ebc7e"),
    "crates/faro_engine/src/check/e3/explore/actor.rs": (
        "1dd174fea70cdbe4e4c0a8774bbb53f6b33b8376e1e6ae3b3c19bab8d5d5223f",
        "ee1559b546cee81fd00c3cd732de33cfaf1a69f6f81ad4cf701543678333183a"),
    "crates/faro_engine/src/check/e3/explore/sources.rs": (
        "6d03296b4f5820235feb7e9cc57b8809ac309789259b9ed0e8f25423888ee8f0",
        "2113fa1bc42ba6eb23684cefb68df72fbdf409e2cf5337e6ef3daf8903709e02"),
    "crates/faro_engine/src/check/e3/explore/actor_locks.rs": (
        "2b4be3bbf6043269e24e316fb09a40ebdf1c4f1a345d9439cd5ea01bed7b6a6d",
        "3b60dd8d10cf265e9ddd3f6655c709ed678aa7a3c878de1e6656ff3fa23e8106"),
    "crates/faro_engine/src/check/e3/explore/actor_outcomes_env.rs": (
        "36030bf9bddd3de80bc61a1d626edc24bfcf840e9746cb7cbaa4d1042460ccfe",
        "4d8a6a0fa6bb99b58ab1ce40f3f5ec57eb12a645e7b4dabd90c0a3d58788e0f5"),
    "crates/faro_engine/src/candidate/refresh.rs": (
        "5c79ad9ea8d79384c53e3669e79dbc39383a45ece6b5fa33d91008d847bde743",
        "4aa22a8ca046ed8af9fb4bf827f47ec4c5905361ea26a33aac18909b8503a87b"),
    "crates/faro_engine/src/candidate/inspection/access.rs": (
        "9be0899d2074d33dbc5099a494f37f96a2a36a3bd5c74313a544a68ce613051d",
        "ed74fd514a8dab1e28400cd99bdc4ccca67efaba0f09329ec556cd1f8c49114c"),
    "crates/faro_engine/src/candidate/inspection/api.rs": (
        "eab70c4b0b25d66005b8f4667e75a3ae0912e0351cbcc407abac763efa961f88",
        "bdb89122525faa5d10fc596ad82b8c50f8bea36727ee646ceccfd8046ec34924"),
    "crates/faro_engine/src/candidate/inspection/proof.rs": (
        "57fec9f3c0ecb8b36a62065cd2d6fc3eab858ee5cf773bf1f840f84a29c8bb44",
        "4f53b4e7df65603c0786b855efd0c9c7837a3aea0d4a27ff672ee90d4ce7fa70"),
    "crates/faro_engine/src/candidate/inspection/settings.rs": (
        "8b11a3e92b5c8e67f17498bc0102444e0d7fe09b009c3e1839567bd667474dcf",
        "d1dfad86a0fb55ab52c45d7853d7dc5df94d62d3a535ebc7c82dafb698088752"),
    "crates/faro_engine/src/candidate/routes.rs": (
        "b19431e2d0b6247d771c4b9687750c02bb8dee283a10584126eaace787467cd3",
        "3a8ab9526859037ea23205187b137fe0386b2b654235123112662424113e4c0f"),
}


def checked_delta(source, historical, current):
    require((historical, current) == STAGED_DELTAS[source], f"unreviewed staged change: {source}")


def current_sources(repo, mirror):
    sources = mirror.sources()
    if repo == ROOT:
        require(len(STAGED_DELTAS) == 54 and STAGED_DELTAS.keys() <= sources.keys(),
                "staged delta inventory")
    for source, content in sources.items():
        current = regular_bytes(repo / source)
        if source in STAGED_DELTAS:
            checked_delta(source, digest(content), digest(current))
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

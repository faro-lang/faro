"""Local sibling verification. Offline workers never need a Studio checkout."""
import json
import os
import stat

from materialize import ROOT, STUDIO, digest, git, git_blobs, regular_bytes, require, unique

# Git traversal order, NUL-terminated ls-tree records. Disk pins additionally
# interleave each record with the NUL-terminated hex digest of its raw bytes.
AGENT_TREE = "2d01c0b559fb93299a9c5b300496c45a484c21fc46748853cad3a13280def2a8"
AGENT_DISK = "e446749db67c8dccada99d69f551814a5046402d218062d534924704351aa7e5"
STUDIO_TREE = "e754216e690bb21dae11200e53cae9e4d5f9204af5cfa3acdb47081d4786522e"
STUDIO_DISK = "03a6396312a661e213d3f02af27a08cb7b6461e17e5134d0b326dce2f63643c1"
# Sorted JSON maps. The Faro source inventory is checked separately by portable.
FARO_OTHER = "63df520f0e4ad4e1e5e449db2411d3024dd03e00d9aaff613276416547120231"
MODES = {"faro": "56c94de892c99591fbd374bcff92c21066213f9f92436c37a704f863155601de",
         "studio": "2150b81bf5ea5edcd39145b1bdf5b3ca5c9b9e089f0a98ae7b77ee4d6a68367a"}
SETTINGS = ".claude/settings.local.json"
HELPER = "tools/ci/m10/studio_guard.py"
REPORT = "studio-guard.json"


def encoded(value):
    return json.dumps(value, sort_keys=True, allow_nan=False).encode()


def sibling(ok, detail):
    require(ok, "unreviewed delta in sibling: " + detail)


def directory(path):
    for parent in (*reversed(path.parents), path):
        sibling(stat.S_ISDIR(parent.lstat().st_mode), "linked directory")


def _settings(repo):
    """Metadata first, even before Git might read a worktree file."""
    directory(repo / ".claude")
    for folder, name in ((repo, ".claude"), (repo / ".claude", "settings.local.json")):
        matches = [p.name for p in folder.iterdir() if p.name.casefold() == name]
        sibling(matches in ([], [name]), "ambiguous agent path")
    try:
        info = (repo / SETTINGS).lstat()
    except FileNotFoundError:
        return False
    sibling(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "linked settings")
    return True


def candidate():
    try:
        sibling(not _settings(STUDIO), "candidate contains settings")
    except OSError as error:
        raise ValueError("unreviewed delta in sibling: inaccessible settings parent") from error


def _inspection(repo):
    if not _settings(repo):
        return False
    sibling(not git(repo, "ls-files", "--stage", "-z", "--", SETTINGS)
            and not git(repo, "ls-tree", "-rz", "HEAD", "--", SETTINGS), "tracked settings")
    try:
        rule = git(repo, "check-ignore", "-v", "-z", "--stdin", data=SETTINGS.encode() + b"\0")
    except ValueError as error:
        raise ValueError("unreviewed delta in sibling: settings ignore rule") from error
    sibling(rule.split(b"\0") == [b".gitignore", b"74", b"/.claude/settings.local.json",
                                 SETTINGS.encode(), b""], "settings ignore rule")
    return True


def records(repo, agents=False):
    rows = git(repo, "ls-tree", "-rz", "HEAD").split(b"\0")[:-1]
    if agents:
        rows = [r for r in rows if r.split(b"\t", 1)[1].split(b"/", 1)[0] == b".claude"]
    sibling(digest(b"".join(r + b"\0" for r in rows)) == (AGENT_TREE if agents else STUDIO_TREE),
            "agent HEAD" if agents else "Studio HEAD")
    index, names, tree = [], [], {}
    for row in rows:
        meta, name = row.split(b"\t", 1)
        mode, _, oid = meta.split()
        index.append(mode + b" " + oid + b" 0\t" + name + b"\0")
        names.append(b"H " + name + b"\0")
        tree[name.decode()] = (mode.decode(), oid, row)
    scope = ("--", ".claude") if agents else ()
    index.sort(key=lambda row: row.split(b"\t", 1)[1])
    sibling(git(repo, "ls-files", "--stage", "-z", *scope) == b"".join(index),
            "Studio index")
    for flag in ("-v", "-f"):
        sibling(git(repo, "ls-files", flag, "-z", *scope) == b"".join(sorted(names)), "Studio index flags")
    return tree


def disk_pin(tree, hashes):
    return digest(b"".join(row + b"\0" + hashes[path].encode() + b"\0"
                           for path, (_, _, row) in tree.items()))


def populated(repo, target):
    """Require a stage-zero regular file under real parents, without opening it."""
    prefix = str(target.relative_to(repo)) + "/"
    rows = git(repo, "ls-files", "--stage", "-z", "--", prefix)
    for row in rows.split(b"\0")[:-1]:
        meta, name = row.split(b"\t", 1)
        mode, _, stage = meta.split()
        if stage != b"0" or mode not in (b"100644", b"100755"):
            continue
        path = repo / os.fsdecode(name)
        try:
            directory(path.parent)
            if stat.S_ISREG(path.lstat().st_mode):
                return True
        except FileNotFoundError:
            continue
    return False


def read_entry(repo, rel, mode):
    path = repo / rel
    directory(path.parent)
    info = path.lstat()
    if mode == "120000":
        sibling(stat.S_ISLNK(info.st_mode), "expected agent link")
        target = repo / ".agents" / path.relative_to(repo / ".claude")
        raw = os.readlink(bytes(path))
        sibling(raw == os.fsencode(os.path.relpath(target, path.parent)), "agent link text")
        directory(target)
        sibling(populated(repo, target), "empty agent target")
        return raw
    sibling(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "expected single-link regular file")
    sibling(bool(info.st_mode & 0o111) == (mode == "100755"), "executable mode")
    return regular_bytes(path)


def inspect():
    """Only direct baseline inspection permits ignored local settings."""
    try:
        local = _inspection(STUDIO)
        tree = records(STUDIO, agents=True)
        sibling(len(tree) == 17 and sum(mode == "120000" for mode, _, _ in tree.values()) == 13,
                "agent count")
        folders = {".claude/agents", ".claude/skills"}
        entries = set()
        for folder in (".claude", *sorted(folders)):
            directory(STUDIO / folder)
            entries.update(str(p.relative_to(STUDIO)) for p in (STUDIO / folder).iterdir())
        sibling(entries == set(tree) | folders | ({SETTINGS} if local else set()), "agent directory")
        data = {rel: read_entry(STUDIO, rel, mode) for rel, (mode, _, _) in tree.items()}
        requests = [(oid, len(data[rel])) for rel, (_, oid, _) in tree.items()]
        sibling(disk_pin(tree, {p: digest(raw) for p, raw in data.items()}) == AGENT_DISK
                and git_blobs(STUDIO, git(STUDIO, "rev-parse", "HEAD").decode().strip(), requests)
                == list(data.values()), "agent bytes")
        return set(tree)
    except OSError as error:
        raise ValueError("unreviewed delta in sibling: missing or inaccessible agent entry") from error


def maps():
    """Rebuild from the approved path/mode sets, never from an output manifest."""
    candidate()
    try:
        return _maps()
    except OSError as error:
        raise ValueError("missing or inaccessible pair entry") from error


def _maps():
    from portable import sources
    inspect()
    tree = records(STUDIO)
    approved = sources()
    result = {}
    for name, repo in (("faro", ROOT), ("studio", STUDIO)):
        paths = git(repo, "ls-files", "-co", "--exclude-standard", "-z").decode().split("\0")[:-1]
        modes = {}
        for rel in paths:
            path = repo / rel
            directory(path.parent)
            info = path.lstat()
            if stat.S_ISLNK(info.st_mode):
                modes[rel] = "120000"
            else:
                require(stat.S_ISREG(info.st_mode), "pair file type")
                modes[rel] = "100755" if info.st_mode & 0o111 else "100644"
        require(len(paths) == len(modes) and digest(encoded(modes)) == MODES[name], name + " path/mode inventory")
        hashes = {p: digest(read_entry(repo, p, mode)) for p, mode in sorted(modes.items())}
        if repo == ROOT:
            other = {p: sha for p, sha in hashes.items() if p not in approved}
            require(len(other) == 145 and digest(encoded(other)) == FARO_OTHER
                    and hashes == {**other, **approved}, "Faro pair bytes")
        else:
            sibling(disk_pin(tree, hashes) == STUDIO_DISK, "Studio pair bytes")
        result[name + ".json"] = hashes
    return result


def report(ticket, source, inventory):
    return {"ticket": ticket, "source": source, "modes": MODES, "tree": STUDIO_TREE,
            "maps": {key: digest(encoded(value)) for key, value in inventory.items()},
            "controls": {key: "rejected" for key in
                         ("helper missing", "helper replaced", "file missing", "link null",
                          "link replaced", "extra path", "wrong kind", "wrong run", "partial report")}}


def check_outputs(actual, expected):
    for name in expected:
        require(name in actual and encoded(actual[name]) == encoded(expected[name]), "invalid " + name)


def controls(folder, ticket):
    from portable import SOURCE_PIN, checked_inventory, sources
    inventory = maps()
    result = report(ticket, SOURCE_PIN, inventory)
    expected = {**inventory, REPORT: result}
    emitted = {name: json.loads(regular_bytes(folder / name), object_pairs_hook=unique)
               for name in inventory}
    check_outputs(emitted, inventory)
    passed = {}

    def refuse(label, reason, fn, *args):
        try:
            fn(*args)
        except ValueError as exc:
            require(str(exc) == reason, "unexpected rejection: " + label)
            passed[label] = "rejected"
        else:
            raise ValueError("accepted " + label)

    hashes = sources()
    del hashes[HELPER]
    refuse("helper missing", "source pin", checked_inventory, hashes)
    hashes[HELPER] = digest(b"")
    refuse("helper replaced", "source pin", checked_inventory, hashes)
    studio = inventory["studio.json"]
    missing = studio.copy()
    del missing["AGENTS.md"]
    for label, bad in (("file missing", missing),
                       ("link null", {**studio, ".claude/roles": None}),
                       ("link replaced", {**studio, ".claude/roles": studio[".claude/references"]}),
                       ("extra path", {**studio, "extra": digest(b"")})):
        refuse(label, "invalid studio.json", check_outputs, {**expected, "studio.json": bad}, expected)
    for label, bad in (("wrong kind", dict(result, modes={})),
                       ("wrong run", dict(result, ticket=dict(ticket, audit=""))),
                       ("partial report", dict(result, controls={}))):
        refuse(label, "invalid " + REPORT, check_outputs, {**expected, REPORT: bad}, expected)
    require(passed == result["controls"], "guard control inventory")
    with (folder / REPORT).open("xb") as stream:
        stream.write(encoded(dict(result, controls=passed)))


def validate(folder, ticket, inputs, outputs):
    """Called for both sealing and coordinator reconstruction, local slots only."""
    from portable import SOURCE_PIN
    candidate()
    require(ticket["slot"] == "local" and inputs["source"] == SOURCE_PIN, "guard source")
    inventory = maps()
    expected = {**inventory, REPORT: report(ticket, SOURCE_PIN, inventory)}
    actual = {}
    for name in expected:
        require(name in outputs, "missing " + name)
        data = regular_bytes(folder / name)
        require(digest(data) == outputs[name], "changed " + name)
        actual[name] = json.loads(data, object_pairs_hook=unique)
    check_outputs(actual, expected)

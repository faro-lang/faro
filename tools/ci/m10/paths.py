"""Only path-valued argument and protocol slots may vary in the finite census."""
import json
import re

from materialize import require, unique

DISK = {"engine/src/catalog/mod.rs:load", "engine/src/catalog/snapshot.rs:load",
        "engine/src/catalog/snapshot.rs:standalone"}
ARGV = {"lib.rs", "script:argv"}
RPC = {"lsp/mod.rs", "cli/src/lsp/mod.rs:handle_message", "cli/src/mcp/mod.rs:handle_line"}
PATH_SITES = sorted(DISK | RPC | ARGV)
SLOTS = {
    "params.arguments." + field for field in ("catalog", "catalog_a", "catalog_b", "repo_root")
} | {"params.event.added[].uri", "params.event.removed[].uri", "params.rootUri",
     "params.rootPath", "params.workspaceFolders[].uri", "params.textDocument.uri",
     "params.uri", "result.uri", "result.roots[].uri"}
STRING = re.compile(rb'"(?:[^"\\]|\\.)*"')


def path_value(value, out):
    prefix = b"file://" if value.startswith(b"file://") else b""
    path = value[len(prefix):]
    if path.startswith(bytes(out) + b"/"):
        path = b"<run>" + path[len(bytes(out)):]
        # Keep the complete test-case suffix, including embedded digits.
        path = re.sub(rb"^(<run>/temp/faro_(?:z3_probe|det)_)[a-zA-Z0-9_-]+(?=/|$)",
                      rb"\1<temp>", path)
        path = re.sub(rb"^(<run>/temp/faro-m9(?:[cfgi]|h-(?:proof|context))?-)[0-9]+-",
                      rb"\1<pid>-", path)
        path = re.sub(rb"^(<run>/temp/faro-m9c?-<pid>-)[0-9]+(?=/|$)", rb"\1<seq>", path)
        return prefix + re.sub(rb"^(<run>/temp/faro_[^/]+?)_[0-9]+(?:_[0-9]+)?(?=/|$)",
                               rb"\1_<pid>", path)
    return prefix + re.sub(rb"^/(?:[^/]+/)*faro-census-[a-zA-Z0-9_-]+/", b"<source>/", path)


def argv_paths(args, script):
    if script:
        if args[:2] == [b"python3", b"-B"] and args[3:4] == [b"--files"]:
            yield 2
            yield from range(4, len(args))
            return
        yield 0
        args = args[1:]
    if not args:
        return
    offset = int(script)
    command = args[0]
    if command == b"proposal":
        yield offset + (2 if args[1:2] == [b"list"] else 3)
    elif command == b"diff":
        yield offset + 1
        yield offset + 2
    elif command == b"fmt":
        yield offset + (2 if args[1:2] == [b"--check"] else 1)
    elif command in (b"bench", b"check", b"conformance", b"expand", b"mcp", b"packet",
                     b"parse", b"propose", b"prove", b"render", b"slice", b"what-if"):
        yield offset + 1
        if command == b"prove" and args[1:2] == [b"--unknown-flag"]:
            yield offset + 2
        if command == b"prove" and len(args) == 3 and args[1].startswith(b"/"):
            yield offset + 2
        for i, arg in enumerate(args[1:], 1):
            if arg in (b"--repo-root", b"--facts", b"--out"):
                yield offset + i + 1
            if command in (b"prove", b"what-if") and (
                arg.startswith((b"--format=", b"--check-repairs="))
                or arg in (b"--vacuity", b"--assumption-sensitivity")
            ):
                yield offset + i + 1
            if command in (b"prove", b"what-if") and arg in (b"--format", b"--check-repairs"):
                yield offset + i + 2


def rpc_paths(obj, path=""):
    # Traverse keys and values in wire order, aligning one slot with each
    # quoted token. Preserve original bytes for every other token.
    if isinstance(obj, dict):
        for key, value in obj.items():
            yield False
            yield from rpc_paths(value, path + "." + key if path else key)
    elif isinstance(obj, list):
        for value in obj:
            yield from rpc_paths(value, path + "[]")
    elif isinstance(obj, str):
        yield path in SLOTS


def projected(data, site, out):
    if site in DISK:
        return path_value(data, out)
    if site not in PATH_SITES or not (bytes(out) in data or b"/faro-census-" in data):
        return data
    strings = list(STRING.finditer(data))
    if site in ARGV:
        positions = set(argv_paths([m[0][1:-1] for m in strings], site == "script:argv"))
    else:
        try:
            flags = list(rpc_paths(json.loads(data, object_pairs_hook=unique)))
        except json.JSONDecodeError:
            return data
        require(len(strings) == len(flags), "protocol slot count")
        positions = {i for i, flag in enumerate(flags) if flag}
    for i, token in reversed(list(enumerate(strings))):
        if i in positions:
            data = (data[:token.start()+1] + path_value(token[0][1:-1], out)
                    + data[token.end()-1:])
    return data

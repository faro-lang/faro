"""Reviewed historical signature ledger, independent of staged visibility checks."""
import re
from inventory import strict
from materialize import require


class Signatures(strict.Parser):
    def __init__(self, src, path):
        super().__init__(strict.lex(src))
        self.src, self.path = src, path
        self.ns = re.search(r"(?m)^namespace ([\w:]+)", src)[1]
        self.depth = 0
        self.declarations = {}
        self.current = self.parent = None
        self.aliases = {}

    def bytes_at(self, p):
        return len(self.src[:p].encode())

    def Vis_opt(self):
        start = self.pk().start
        super().Vis_opt()
        keyword = self.pk().val
        visibility = self.src[start:self.pk().start].strip()
        audience = ("*" if visibility == "pub" else
                    visibility[7:-1] if visibility.startswith("pub(in ") else self.ns)
        name = self.t[self.p + 1].val
        if keyword == "extern":
            name = self.t[self.p + 2].val
        elif keyword == "import":
            name += "@" + str(start)
        elif name == ":":
            name = keyword
        nested = keyword in ("port", "schema", "machine") and self.parent is not None
        if nested:
            name = self.parent["identity"] + "." + name
            container = self.parent["effective"]
            if container != "*" and (audience == "*" or len(container) > len(audience)):
                audience = container
        else:
            name = self.ns + "::" + name
        self.current = dict(identity=name, declared=visibility or "private", effective=audience,
                            types=[], dependencies=[], generated=[])
        if keyword in ("component", "datastore"):
            self.parent = self.current
        self.declarations[self.bytes_at(start)] = self.current

    def ImportSpec(self):
        start = self.pk().start
        super().ImportSpec()
        text = self.src[start:self.t[self.p - 1].end]
        if "::{" in text:
            prefix, names = text[:-1].split("::{")
            for name in names.split(","):
                self.current["dependencies"].append(prefix + "::" + name.strip())
        else:
            namespace, _, alias = text.partition(" as ")
            self.aliases[alias or namespace.split("::")[-1]] = namespace

    def TypeExpr(self):
        start = self.pk().start
        self.depth += 1
        super().TypeExpr()
        self.depth -= 1
        end = self.t[self.p - 1].end
        self.current["types"].append(dict(text=self.src[start:end], depth=self.depth,
                                          span=[self.bytes_at(start), self.bytes_at(end)]))

    def FieldPath(self):
        before = self.pk().start
        parts = super().FieldPath()
        if self.depth:
            self.current["dependencies"].append(self.src[before:self.t[self.p - 1].end])
        return parts


def complete(records, parsers):
    targets, forwards = {}, {}
    for case, parser in parsers:
        parser.File()
        for start, decl in parser.declarations.items():
            name = decl["identity"]
            key = (case, name)
            if "::" in name:
                targets[key] = (decl["effective"], parser.path, start)
            if decl["declared"] == "pub" and "@" in name:
                for target in decl["dependencies"]:
                    forwards[case, parser.ns + "::" + target.split("::")[-1]] = target
    for row_id, record in records.items():
        case = record["case"]
        parser, = [p for _, p in parsers if p.path == record["path"]]
        start = int(row_id.split("@")[-1])
        decl = parser.declarations[start]
        signature = dict(decl)
        line = record["declaration"]
        if line.startswith("pub @"):
            webhook = "@webhook" in line
            terminal = any(s in line for s in ("TelemetryDlq", "BackpressureSignal"))
            members = ["Payload", "Lifecycle", "Lifecycle.delivery_attempts"] + (["receive", "ack", "reject", "verify_signature"] if webhook else
                       ["publish", "consume", "ack"])
            if not terminal:
                members.extend(["Pending", "NoSilentDrop"])
                if not webhook:
                    members.extend(["nack", "dead_letter"])
            for member in members:
                key = decl["identity"] + "::" + member
                signature["generated"].append(dict(identity=key, effective=decl["effective"]))
        links = []
        for raw in decl["dependencies"]:
            prefix, sep, rest = raw.partition("::")
            path = (parser.aliases[prefix] + sep + rest if prefix in parser.aliases else
                    raw if prefix in ("App", "Faro") and sep else parser.ns + "::" + raw)
            route = [path]
            if (case, path) in forwards:
                path = forwards[case, path]
                route.append(path)
            base = path.removesuffix("::Payload")
            if base.count(".") == 2:
                base = base.rsplit(".", 1)[0]
            require((case, base) in targets, (row_id, raw, path))
            audience, file, offset = targets[case, base]
            exposed = audience != "*" and not (decl["effective"] + "::").startswith(audience + "::")
            opaque = any(t["text"] == f"Id<{raw}>" for t in decl["types"])
            if exposed and opaque:
                record["disposition"] = "preserve opaque Id; compare direct-column rejection"
            links.append(dict(authored=raw, route=route, audience=audience, file=file, offset=offset,
                              exposure=("opaque Id" if opaque else "narrower") if exposed else "compatible"))
        signature["dependencies"] = links
        record["signature"] = signature
    require(sorted(v["signature"]["identity"].split(".")[-1] for v in records.values()
                   for dep in v["signature"]["dependencies"] if dep["exposure"] == "narrower")
            == ["drain_notice", "orders", "rotate_password"], "new audience conflict")
    return records

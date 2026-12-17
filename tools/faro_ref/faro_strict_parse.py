#!/usr/bin/env python3
"""Strict EBNF reference parser oracle for `.faro` v0.2 (docs/lang/03-faro-v0.2-syntax-spec.md §5–§6).

Implements the locked v0.2 LL(2) + Pratt EBNF literally:
  - Exact 41 reserved keywords (crates/faro_syntax/src/syntax/token.rs)
  - First-class `///` DocComment (`DOC`) vs. `//`, `////+`, `/* ... */` trivia
  - Prefix `[...]` BracketAttrs and LL(2) `@Path` MacroAttr vs. MacroDecl disambiguation
  - Keyword-free `Word` positions (after `.` and before `:`)
  - Nested `datastore { schema { ... } }`, `relaxations`, `struct`, `extern fn`,
    3-way `port { requires, returns { ok, logic_err, env_err }, ensures }`,
    `machine` (`counter`, `on`, `.logic_err`/`.env_err`, `uncertain`, `timer`),
    scoped `transaction(db) { ... }` & `lock(l) { ... }` flow blocks, `catch`/`if`/`else`
  - Single-line v0.2 MCP `faro_what_if` op-lines (`add`/`set`/`del`, `add transaction`, `add lock_scope`)

Only the M9 test driver opts into the 04 grammar with authored=True.

Usage:
  python3 tools/faro_ref/faro_strict_parse.py [repo_root]
  python3 tools/faro_ref/faro_strict_parse.py --files examples/**/*.faro
"""

from __future__ import annotations

import functools
import os
import re
import sys

RESERVED = frozenset(
    """namespace import use pub internal relaxations datastore schema struct type extern
    lock obligation invariant component machine port returns flow source steps compensate
    concurrency transaction let catch rethrow return goto if else when on for
    true false implies Some None void macro""".split()
)
assert len(RESERVED) == 41

PUNCTS = (
    "...",
    "..",
    "::",
    "->",
    "=>",
    "==",
    "!=",
    "<=",
    ">=",
    "&&",
    "||",
    "+=",
    "-=",
    ".",
    "@",
    "!",
    "?",
    ":",
    ",",
    ";",
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    "<",
    ">",
    "+",
    "-",
    "*",
    "=",
    "|",
)

CMP_OPS = frozenset(("==", "!=", "<", "<=", ">", ">="))

TOP_DECL_KW = frozenset(
    (
        "import",
        "use",
        "relaxations",
        "datastore",
        "struct",
        "type",
        "extern",
        "lock",
        "obligation",
        "source",
        "invariant",
        "machine",
        "component",
        "flow",
        "pub",
        "internal",
    )
)

OP_KINDS = frozenset(
    (
        "datastore",
        "relaxation",
        "schema",
        "column",
        "struct",
        "field",
        "type",
        "extern_fn",
        "lock",
        "obligation",
        "source",
        "invariant",
        "component",
        "machine",
        "counter",
        "transition",
        "port",
        "flow",
        "step",
        "transaction",
        "lock_scope",
    )
)

RE_TAG = re.compile(r"'[A-Za-z_][A-Za-z0-9_-]*'")
RE_AT_IDENT = re.compile(r"@[A-Za-z_][A-Za-z0-9_]*")
RE_DEC = re.compile(r"[0-9]+(_[0-9]+)*\.[0-9]+(_[0-9]+)*")
RE_INT = re.compile(r"[0-9]+(_[0-9]+)*")
RE_IDENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")


class Tok:
    __slots__ = ("kind", "val", "line", "col", "bol", "start", "end")

    def __init__(self, kind: str, val: str, line: int, col: int, bol: bool, start: int, end: int):
        self.kind = kind
        self.val = val
        self.line = line
        self.col = col
        self.bol = bol
        self.start = start
        self.end = end

    def __repr__(self) -> str:
        if self.kind == "EOF":
            return "EOF"
        if self.kind == "DOC":
            return f"DOC({self.val!r})"
        return f"{self.val!r}"


def lex(src: str, errors: list[tuple[int, str]] | None = None) -> list[Tok]:
    toks: list[Tok] = []
    i, line, col, n = 0, 1, 1, len(src)
    bol = True

    def adv(k: int) -> None:
        nonlocal i, line, col
        for ch in src[i : i + k]:
            if ch == "\n":
                line += 1
                col = 1
            else:
                col += 1
        i += k

    def emit(kind: str, val: str, start: int, sl: int, sc: int) -> None:
        nonlocal bol
        end = start + len(val)
        toks.append(Tok(kind, val, sl, sc, bol, start, end))
        adv(len(val))
        bol = False

    while i < n:
        c = src[i]
        if c == "\n":
            adv(1)
            bol = True
            continue
        if c in " \t\r":
            adv(1)
            continue
        if src.startswith("//", i):
            j = src.find("\n", i)
            j = n if j < 0 else j
            # Exact 3 slashes (`///` not followed by `/`) lexes as DocComment; `//` and `////+` are trivia.
            if src.startswith("///", i) and not src.startswith("////", i):
                sl, sc = line, col
                raw = src[i:j]
                toks.append(Tok("DOC", raw, sl, sc, bol, i, j))
                adv(j - i)
                bol = False
            else:
                adv(j - i)
            continue
        if src.startswith("/*", i):
            depth, j = 0, i
            sl = line
            while j < n:
                if src.startswith("/*", j):
                    depth += 1
                    j += 2
                elif src.startswith("*/", j):
                    depth -= 1
                    j += 2
                    if depth == 0:
                        break
                else:
                    j += 1
            if depth != 0 and errors is not None:
                errors.append((sl, "unterminated block comment"))
            adv(j - i)
            continue

        sl, sc = line, col
        if src.startswith('"""', i):
            j = src.find('"""', i + 3)
            if j < 0:
                if errors is not None:
                    errors.append((sl, "unterminated triple-quoted string"))
                adv(n - i)
                continue
            emit("STR", src[i : j + 3], i, sl, sc)
            continue
        if c == '"':
            j = i + 1
            while j < n and src[j] != '"':
                if src[j] == "\\":
                    j += 1
                j += 1
            if j >= n:
                if errors is not None:
                    errors.append((sl, "unterminated string literal"))
                adv(n - i)
                continue
            emit("STR", src[i : j + 1], i, sl, sc)
            continue
        if c == "'":
            m = RE_TAG.match(src, i)
            if not m:
                if errors is not None:
                    errors.append((sl, f"bad TAG_LIT {src[i : i + 20]!r}"))
                adv(1)
                continue
            emit("TAG", m.group(), i, sl, sc)
            continue
        if c == "@":
            m = RE_AT_IDENT.match(src, i)
            if m:
                emit("AT", m.group(), i, sl, sc)
                continue
        if c.isdigit():
            m = RE_DEC.match(src, i)
            if m and not src.startswith("..", m.start() + len(m.group().split(".")[0])):
                emit("DEC", m.group(), i, sl, sc)
                continue
            m = RE_INT.match(src, i)
            assert m is not None
            emit("INT", m.group(), i, sl, sc)
            continue
        if c.isalpha() or c == "_":
            m = RE_IDENT.match(src, i)
            assert m is not None
            w = m.group()
            emit("KW" if w in RESERVED else "IDENT", w, i, sl, sc)
            continue
        for p in PUNCTS:
            if src.startswith(p, i):
                emit("P", p, i, sl, sc)
                break
        else:
            if errors is not None:
                errors.append((sl, f"unexpected char {c!r}"))
            adv(1)

    toks.append(Tok("EOF", "<EOF>", line, col, True, n, n))
    return toks


class ParseError(Exception):
    def __init__(self, tok: Tok, msg: str, stack: list[str]):
        super().__init__(msg)
        self.tok = tok
        self.msg = msg
        self.stack = stack


def prod(fn):
    name = fn.__name__.lstrip("_")

    @functools.wraps(fn)
    def wrapper(self, *a, **k):
        self.stack.append(name)
        try:
            return fn(self, *a, **k)
        finally:
            self.stack.pop()

    return wrapper


class Parser:
    def __init__(self, toks: list[Tok], *, authored=False):
        self.authored = authored
        self.step_count = 0
        self.t = toks
        self.p = 0
        self.stack: list[str] = []
        self.errors: list[ParseError] = []
        self.items_ok = 0
        self.items_total = 0

    def pk(self, k: int = 0) -> Tok:
        return self.t[min(self.p + k, len(self.t) - 1)]

    def isv(self, v: str, k: int = 0) -> bool:
        t = self.pk(k)
        return t.kind in ("P", "KW", "IDENT") and t.val == v

    def isk(self, kind: str, k: int = 0) -> bool:
        return self.pk(k).kind == kind

    def fail(self, msg: str) -> None:
        raise ParseError(self.pk(), msg, list(self.stack))

    def nxt(self) -> Tok:
        t = self.pk()
        if self.p < len(self.t) - 1:
            self.p += 1
        return t

    def ex(self, v: str) -> Tok:
        if not self.isv(v):
            self.fail(f"expected {v!r}")
        return self.nxt()

    def acc(self, v: str) -> bool:
        if self.isv(v):
            self.nxt()
            return True
        return False

    def ctxv(self, v: str, k: int = 0) -> bool:
        return self.isk("IDENT", k) and self.pk(k).val == v

    def ctx(self, v: str) -> Tok:
        if self.ctxv(v):
            return self.nxt()
        self.fail(f"expected contextual {v!r}")
        raise AssertionError

    def ident(self) -> str:
        if self.isk("IDENT"):
            return self.nxt().val
        self.fail("expected IDENT" + (" (got reserved keyword)" if self.isk("KW") else ""))
        raise AssertionError

    def Word(self) -> str:
        if self.isk("IDENT") or self.isk("KW"):
            return self.nxt().val
        self.fail("expected Word")
        raise AssertionError

    def tag(self) -> str:
        if not self.isk("TAG"):
            self.fail("expected TAG_LIT")
        return self.nxt().val

    def str_lit(self) -> str:
        if not self.isk("STR"):
            self.fail("expected STR_LIT")
        return self.nxt().val

    def _int(self) -> str:
        if not self.isk("INT"):
            self.fail("expected INT_LIT")
        return self.nxt().val

    def SignedInt(self) -> None:
        self.acc("-")
        self._int()

    def eat_docs(self) -> bool:
        saw = False
        while self.isk("DOC"):
            self.nxt()
            saw = True
        return saw

    def eof(self) -> None:
        if not self.isk("EOF"):
            self.fail("trailing tokens")

    # -- LL(2) disambiguation helpers (03-faro-v0.2-syntax-spec.md §5) --

    def is_macro_decl_ahead(self) -> bool:
        """Return True iff `@Path` starting at current token is immediately followed by IDENT."""
        if not self.isk("AT"):
            return False
        k = 1
        while self.isv("::", k) and self.pk(k + 1).kind in ("IDENT", "KW"):
            k += 2
        return self.isk("IDENT", k)

    def looks_like_file_header(self) -> bool:
        """Peek past optional `faro DEC` and leading `DOC*` to see if `namespace` begins the file."""
        k = 0
        if self.ctxv("faro", k):
            return True
        while self.isk("DOC", k):
            k += 1
        return self.isv("namespace", k)

    # -- Top-level File & Entries --

    @prod
    def File(self) -> None:
        if self.ctxv("faro"):
            self.nxt()
            if not self.isk("DEC"):
                self.fail("expected DEC_LIT")
            version = self.nxt()
            if self.authored:
                if version.val != "0.3":
                    self.fail("expected version 0.3")
            elif self.acc("."):
                self._int()
        self.eat_docs()
        self.ex("namespace")
        self.Path()
        while not self.isk("EOF"):
            self.parse_top_entry_counted()

    def Excerpt(self) -> None:
        while not self.isk("EOF"):
            self.parse_top_entry_counted()

    def parse_top_entry_counted(self) -> None:
        start, nerr = self.p, len(self.errors)
        try:
            self.TopEntry()
        except ParseError as e:
            self.errors.append(e)
            self.skip_to_top(start)
        self.items_total += 1
        if len(self.errors) == nerr:
            self.items_ok += 1
        if self.p == start:
            self.nxt()

    def skip_to_top(self, start: int) -> None:
        i, depth = start + 1, 0
        while i < len(self.t):
            t = self.t[i]
            if t.kind == "EOF":
                break
            if t.kind == "P" and t.val in ("(", "[", "{"):
                depth += 1
            elif t.kind == "P" and t.val in (")", "]", "}"):
                if depth == 0:
                    break
                depth -= 1
            elif depth == 0 and t.bol and (
                t.kind in ("DOC", "AT")
                or (t.kind == "P" and t.val == "[")
                or (t.kind == "KW" and t.val in TOP_DECL_KW)
            ):
                break
            i += 1
        self.p = i

    @prod
    def TopEntry(self) -> None:
        self.eat_docs()
        if self.authored:
            if self.acc("use"):
                self.ImportSpec()
                return
            start = self.p
            self.Vis_opt()
            if self.acc("attrs"):
                self.AttrsTail()
                return
            if self.acc("import"):
                self.ImportSpec()
                return
            if self.p != start and self.isv("relaxations"):
                self.fail("unexpected visibility")
            self.p = start
        while self.isk("AT") and not self.is_macro_decl_ahead():
            self.MacroAttr()
        self.BracketAttrs_opt()
        self.Vis_opt()
        if self.authored and (self.isv("use") or self.isv("import")):
            self.fail("unexpected prefix")
        self.TopEntryTail()

    @prod
    def BracketAttrs_opt(self) -> None:
        if self.acc("["):
            if self.authored:
                self.Settings("]")
            elif not self.isv("]"):
                self.AttrList()
            self.ex("]")

    def comma_list(self, item, close):
        item()
        while self.acc(",") and not self.isv(close):
            item()

    def PolicyLiteral(self):
        if not (self.acc("true") or self.acc("false")):
            self.SignedInt()

    def Formal(self):
        self.ident()
        self.ex(":")
        if not self.acc("Bool"):
            self.ex("Int")
            if self.acc("("):
                self.SignedInt()
                self.ex("..")
                self.SignedInt()
                self.ex(")")
        if self.acc("="):
            self.PolicyLiteral()

    def Actual(self):
        self.ident()
        self.ex(":")
        if self.isk("IDENT"):
            self.ident()
        else:
            self.PolicyLiteral()

    def AttrsTail(self):
        self.ident()
        if self.acc("("):
            self.comma_list(self.Formal, ")")
            self.ex(")")
        self.ex("=")
        self.Definition()

    def Definition(self):
        self.ex("[")
        self.Settings("]")
        self.ex("]")

    def Settings(self, close):
        self.comma_list(self.Setting, close)

    def Setting(self):
        if self.acc("..."):
            self.Path()
            if self.acc("("):
                if not self.isv(")"):
                    self.comma_list(self.Actual, ")")
                self.ex(")")
        elif self.isv(":", 1):
            key = self.Word()
            self.ex(":")
            self.SettingValue(key)
        else:
            self.ident()

    def SettingValue(self, key):
        if key == "atomic" and self.acc("lock"):
            self.ex("(")
            self.Path()
            self.acc(",")
            self.ex(")")
        elif key != "scope" or not self.acc("flow"):
            self.AttrVal()

    @prod
    def MacroAttr(self) -> None:
        self.AtPath()
        if self.acc("("):
            if not self.isv(")"):
                self.AttrList()
            self.ex(")")

    @prod
    def AtPath(self) -> None:
        if not self.isk("AT"):
            self.fail("expected AT_IDENT")
        self.nxt()
        while self.isv("::") and self.pk(1).kind in ("IDENT", "KW"):
            self.nxt()
            self.nxt()

    @prod
    def Vis_opt(self) -> None:
        if self.acc("internal"):
            return
        if self.acc("pub"):
            if self.acc("("):
                if self.ctxv("parent"):
                    self.nxt()
                elif self.ctxv("in"):
                    self.nxt()
                    self.Path()
                else:
                    self.fail("expected 'parent' or 'in Path'")
                self.ex(")")

    @prod
    def TopEntryTail(self) -> None:
        if self.isv("import"):
            self.nxt()
            self.ImportSpec()
            return
        if self.isv("use"):
            self.nxt()
            self.ImportSpec()
            return
        if self.isv("relaxations"):
            self.RelaxationsDecl()
            return
        if self.isv("datastore"):
            self.DatastoreDecl()
            return
        if self.isv("struct"):
            self.StructDecl()
            return
        if self.isv("type"):
            self.TypeDecl()
            return
        if self.isv("extern"):
            self.ExternFnDecl()
            return
        if self.isv("lock") or self.isv("obligation") or self.isv("source"):
            self.nxt()
            self.ident()
            return
        if self.isv("invariant"):
            self.InvariantDecl()
            return
        if self.isv("machine"):
            self.MachineDecl()
            return
        if self.isv("component"):
            self.ComponentDecl()
            return
        if self.isv("flow"):
            self.FlowDecl()
            return
        if self.isk("AT"):
            self.MacroDecl()
            return
        self.fail("expected TopEntryTail")

    @prod
    def ImportSpec(self) -> None:
        self.Path()
        if self.ctxv("as"):
            self.nxt()
            self.ident()
        elif self.isv("::") and self.isv("{", 1):
            self.nxt()
            self.nxt()
            self.ImportItem()
            while self.acc(","):
                if self.isv("}"):
                    break
                self.ImportItem()
            self.ex("}")

    def ImportItem(self) -> None:
        self.ident()
        if self.ctxv("as"):
            self.nxt()
            self.ident()

    def GeneratorArgs(self):
        if not self.authored or self.isv("("):
            self.ex("(")
            if not self.isv(")"):
                self.AttrList()
            self.ex(")")

    @prod
    def MacroDecl(self) -> None:
        self.AtPath()
        self.ident()
        self.GeneratorArgs()
        if self.acc("{"):
            while not self.isv("}") and not self.isk("EOF"):
                self.MacroBodyItem()
            self.ex("}")

    @prod
    def MacroBodyItem(self) -> None:
        self.eat_docs()
        self.Word()
        if self.acc(":"):
            self.TypeExpr()
        elif self.acc("="):
            self.AttrVal()
        else:
            self.fail("expected ':' or '=' in MacroBodyItem")
        if self.isv(",") or self.isv(";"):
            self.nxt()

    @prod
    def RelaxationsDecl(self) -> None:
        self.ex("relaxations")
        self.ex("{")
        while not self.isv("}") and not self.isk("EOF"):
            self.eat_docs()
            self.Vis_opt()
            self.ident()
            self.ex(":")
            self.str_lit()
            if self.isv(",") or self.isv(";"):
                self.nxt()
        self.ex("}")

    @prod
    def DatastoreDecl(self) -> None:
        self.ex("datastore")
        self.ident()
        self.ex(":")
        self.ident()
        if self.acc("{"):
            while not self.isv("}") and not self.isk("EOF"):
                self.SchemaDecl()
            self.ex("}")

    @prod
    def SchemaDecl(self) -> None:
        self.eat_docs()
        self.BracketAttrs_opt()
        self.Vis_opt()
        self.ex("schema")
        self.ident()
        self.ex("{")
        while not self.isv("}") and not self.isk("EOF"):
            self.SchemaMember()
        self.ex("}")

    @prod
    def SchemaMember(self) -> None:
        self.eat_docs()
        self.BracketAttrs_opt()
        if self.ctxv("pk") and self.isv("(", 1):
            self.nxt()
            self.ex("(")
            self.IdentList()
            self.ex(")")
        elif self.ctxv("unique") and self.isv("(", 1):
            self.nxt()
            self.ex("(")
            self.IdentList()
            self.ex(")")
        elif self.ctxv("fk") and self.isv("(", 1):
            self.nxt()
            self.ex("(")
            self.IdentList()
            self.ex(")")
            self.ex("->")
            self.FieldPath()
            self.ex("(")
            self.IdentList()
            self.ex(")")
        else:
            self.Word()
            self.ex(":")
            self.TypeExpr()
            if self.acc("="):
                self.Literal()
        if self.isv(",") or self.isv(";"):
            self.nxt()

    @prod
    def StructDecl(self) -> None:
        self.ex("struct")
        self.ident()
        self.ex("{")
        while not self.isv("}") and not self.isk("EOF"):
            self.FieldDecl()
        self.ex("}")

    @prod
    def FieldDecl(self) -> None:
        self.eat_docs()
        self.Word()
        self.ex(":")
        self.TypeExpr()
        if self.isv(",") or self.isv(";"):
            self.nxt()

    @prod
    def TypeDecl(self) -> None:
        self.ex("type")
        self.ident()
        self.ex("=")
        self.TypeRhs()

    @prod
    def TypeRhs(self) -> None:
        if self.ctxv("opaque") and not self.isv("::", 1) and not self.isv(".", 1):
            self.nxt()
            return
        if self.ctxv("distinct") and not self.isv("::", 1) and not self.isv(".", 1):
            self.nxt()
            self.TypeExpr()
            return
        self.TypeExpr()

    @prod
    def ExternFnDecl(self) -> None:
        self.ex("extern")
        self.ctx("fn")
        self.ident()
        self.ex("(")
        if not self.isv(")"):
            self.ParamList()
        self.ex(")")
        self.ex("->")
        self.TypeExpr()

    @prod
    def ParamList(self) -> None:
        self.Param()
        while self.acc(","):
            if self.isv(")"):
                break
            self.Param()

    @prod
    def Param(self) -> None:
        self.Word()
        if self.acc(":"):
            self.TypeExpr()

    # -- Type Expressions --

    @prod
    def TypeExpr(self) -> None:
        self.BaseType()
        self.acc("?")

    @prod
    def BaseType(self) -> None:
        if self.acc("void"):
            return
        v = self.pk().val if self.isk("IDENT") and not self.isv("::", 1) and not self.isv(".", 1) else None
        if v in ("Bool", "Uuid"):
            self.nxt()
            return
        if v == "Int":
            self.nxt()
            if self.acc("("):
                self.RangeSpec()
                self.ex(")")
            return
        if v == "Decimal":
            self.nxt()
            self.ex("(")
            self._int()
            self.ex(",")
            self._int()
            self.ex(",")
            self.ctx("rounding")
            self.ex(":")
            self.ident()
            self.ex(")")
            return
        if v == "Text":
            self.nxt()
            self.ex("(")
            self.RangeSpec()
            self.ex(",")
            if self.ctxv("bytes") or self.ctxv("codepoints"):
                self.nxt()
            else:
                self.fail("expected 'bytes' or 'codepoints'")
            self.ex(")")
            return
        if v == "Bytes":
            self.nxt()
            self.ex("(")
            self.RangeSpec()
            self.ex(")")
            return
        if v == "Instant":
            self.nxt()
            self.ex("(")
            if self.ctxv("ms") or self.ctxv("us"):
                self.nxt()
            else:
                self.fail("expected 'ms' or 'us'")
            self.ex(")")
            return
        if v == "Enum":
            self.nxt()
            self.ex("[")
            self.TagList()
            self.ex("]")
            return
        if v in ("Id", "Row"):
            self.nxt()
            self.ex("<")
            self.FieldPath()
            self.ex(">")
            return
        if v == "Pick":
            self.nxt()
            self.ex("<")
            self.FieldPath()
            self.ex(",")
            self.ex("[")
            self.IdentList()
            self.ex("]")
            self.ex(">")
            return
        if v == "Fk":
            self.nxt()
            self.ex("<")
            self.FieldPath()
            self.ex("(")
            self.ident()
            self.ex(")")
            self.ex(">")
            return
        if v == "List":
            self.nxt()
            self.ex("<")
            self.TypeExpr()
            self.ex(">")
            if self.acc("("):
                self.RangeSpec()
                self.ex(")")
            return
        if v == "Map":
            self.nxt()
            self.ex("<")
            self.TypeExpr()
            self.ex(",")
            self.TypeExpr()
            self.ex(">")
            if self.acc("("):
                self.RangeSpec()
                self.ex(")")
            return
        if v == "Option":
            self.nxt()
            self.ex("<")
            self.TypeExpr()
            self.ex(">")
            return
        if self.acc("{"):
            while not self.isv("}") and not self.isk("EOF"):
                self.FieldDecl()
            self.ex("}")
            return
        if self.isk("IDENT"):
            self.FieldPath()
            return
        self.fail("expected TypeExpr")

    @prod
    def RangeSpec(self) -> None:
        if self.acc(".."):
            self.SignedInt()
            return
        self.SignedInt()
        self.ex("..")
        if self.isk("INT") or self.isv("-"):
            self.SignedInt()

    # -- Invariants, Machines, Components, Ports --

    @prod
    def InvariantDecl(self) -> None:
        self.ex("invariant")
        self.ident()
        self.InvariantBodyBlock()

    @prod
    def InvariantBodyBlock(self) -> None:
        self.ex("{")
        # Left-factoring rule §5 note 2: commit to PatternCall only when `)` is immediately followed by `}`.
        saved = self.p
        is_pattern = False
        if self.isk("IDENT"):
            try:
                self.PatternCall()
                if self.isv("}"):
                    is_pattern = True
            except ParseError:
                pass
        if not is_pattern:
            self.p = saved
            self.FaroExpr()
        self.ex("}")

    @prod
    def ComponentDecl(self) -> None:
        self.ex("component")
        self.ident()
        self.ex("{")
        while not self.isv("}") and not self.isk("EOF"):
            self.CompMember()
        self.ex("}")

    @prod
    def CompMember(self) -> None:
        self.eat_docs()
        while self.isk("AT") and not self.is_macro_decl_ahead():
            self.MacroAttr()
        self.BracketAttrs_opt()
        self.Vis_opt()
        if self.isv("machine"):
            self.MachineDecl()
            return
        if self.isv("port"):
            self.PortDecl()
            return
        if self.isk("AT"):
            self.MacroDecl()
            return
        self.fail("expected CompMemberTail ('machine', 'port', or '@Macro')")

    @prod
    def PortDecl(self) -> None:
        self.ex("port")
        self.ident()
        self.ex("(")
        if not self.isv(")"):
            self.ParamList()
        self.ex(")")
        if self.isv("{"):
            self.PortBody()

    @prod
    def PortBody(self) -> None:
        self.ex("{")
        if self.ctxv("requires"):
            self.nxt()
            self.ex(":")
            self.FaroExpr()
            self.acc(";")
        if self.isv("returns"):
            self.ReturnsBlock()
        if self.ctxv("ensures"):
            self.nxt()
            self.ex(":")
            self.FaroExpr()
            self.acc(";")
        self.ex("}")

    @prod
    def ReturnsBlock(self) -> None:
        self.ex("returns")
        self.ex("{")
        while not self.isv("}") and not self.isk("EOF"):
            if self.ctxv("ok"):
                self.nxt()
                self.ex(":")
                self.TypeExpr()
                if self.acc("when"):
                    self.FaroExpr()
                self.OblMods()
            elif self.ctxv("logic_err") or self.ctxv("env_err"):
                self.nxt()
                self.ex(":")
                self.ex("[")
                if not self.isv("]"):
                    self.OutcomeSpecList()
                self.ex("]")
            else:
                self.fail("expected 'ok', 'logic_err', or 'env_err'")
            if self.isv(",") or self.isv(";"):
                self.nxt()
        self.ex("}")

    @prod
    def OutcomeSpecList(self) -> None:
        self.OutcomeSpec()
        while self.acc(","):
            if self.isv("]"):
                break
            self.OutcomeSpec()

    @prod
    def OutcomeSpec(self) -> None:
        self.tag()
        if self.acc("when"):
            self.FaroExpr()
        self.OblMods()

    def OblMods(self) -> None:
        while True:
            if self.ctxv("creates") or self.ctxv("discharges") or self.ctxv("discharges_if_active"):
                self.nxt()
                self.ex("[")
                if not self.isv("]"):
                    self.PathList()
                self.ex("]")
            elif self.ctxv("transforms"):
                self.nxt()
                self.ex("[")
                if not self.isv("]"):
                    self.PathList()
                self.ex("]")
                self.ex("=>")
                self.Path()
            else:
                break

    @prod
    def MachineDecl(self) -> None:
        self.ex("machine")
        self.ident()
        if self.acc("="):
            self.PatternCall()
            return
        self.ex("{")
        while not self.isv("}") and not self.isk("EOF"):
            self.MachineMember()
        self.ex("}")

    @prod
    def MachineMember(self) -> None:
        self.eat_docs()
        if self.ctxv("counter") and self.isk("IDENT", 1) and self.isv(":", 2):
            self.nxt()
            self.ident()
            self.ex(":")
            self.TypeExpr()
            self.ex("=")
            self.SignedInt()
            return
        if not (self.authored and self.isv("[") and self.isk("TAG", 1)):
            self.BracketAttrs_opt()
        self.TransitionRule()

    @prod
    def TransitionRule(self) -> None:
        if self.isk("IDENT") and self.isv(":", 1):
            self.nxt()
            self.nxt()
        if self.isk("TAG"):
            self.nxt()
        elif self.acc("["):
            self.TagList()
            self.ex("]")
        else:
            self.fail("expected StateSet (TAG_LIT or '[TagList]')")
        self.ex("->")
        if self.ctxv("uncertain"):
            self.nxt()
            self.ex("[")
            self.IdentList()
            self.ex("]")
            self.ex("on")
            segs = self.FieldPath()
            if not segs or segs[-1] != "env_err":
                self.fail("expected '.env_err(TAG)' on uncertain transition")
            self.ex("(")
            self.tag()
            self.ex(")")
            return
        if self.isk("TAG") or self.ctxv("self"):
            self.nxt()
        else:
            self.fail("expected TAG_LIT or 'self'")
        self.ex("on")
        if self.ctxv("timer") and self.isv("(", 1):
            self.nxt()
            self.ex("(")
            self.ident()
            self.ex(")")
        else:
            segs = self.FieldPath()
            if self.acc("("):
                if not segs or segs[-1] not in ("logic_err", "env_err"):
                    self.fail("expected '.logic_err(TAG)' or '.env_err(TAG)'")
                self.tag()
                self.ex(")")
        if self.acc("when"):
            self.FaroExpr()
        if self.acc("{"):
            self.CounterUpdate()
            while self.acc(","):
                if self.isv("}"):
                    break
                self.CounterUpdate()
            self.ex("}")

    def CounterUpdate(self) -> None:
        self.ident()
        if self.isv("+=") or self.isv("-="):
            self.nxt()
        else:
            self.fail("expected '+=' or '-='")
        self._int()

    # -- Flows, Scoped `transaction`/`lock` Blocks & Steps --

    @prod
    def FlowDecl(self) -> None:
        self.ex("flow")
        self.ident()
        self.ex("for")
        self.FieldPath()
        self.ex("{")
        sections = set()
        normal = False
        while not self.isv("}") and not self.isk("EOF"):
            section = self.pk().val
            if self.authored and section in sections:
                self.fail("duplicate flow section")
            sections.add(section)
            before = self.step_count
            self.FlowItem()
            if section == "steps":
                normal = self.step_count > before
        if self.authored and not normal:
            self.fail("missing normal step")
        self.ex("}")

    @prod
    def FlowItem(self) -> None:
        if self.acc("concurrency"):
            self.ex("{")
            if not self.isv("}"):
                if self.authored:
                    self.Settings("}")
                else:
                    self.AttrList()
            self.ex("}")
            return
        if self.acc("steps"):
            self.ex("{")
            while not self.isv("}") and not self.isk("EOF"):
                self.FlowStepItem()
            self.ex("}")
            return
        if self.acc("compensate"):
            if self.acc("="):
                self.PatternCall()
            else:
                self.ex("{")
                while not self.isv("}") and not self.isk("EOF"):
                    self.FlowStepItem()
                self.ex("}")
            return
        self.fail("expected 'concurrency', 'steps', or 'compensate'")

    @prod
    def FlowStepItem(self) -> None:
        self.eat_docs()
        # Scoped block: `(IDENT ":")? ("transaction" | "lock") "(" FieldPath ")" "{" FlowStepItem* "}"`
        if self.isv("transaction") or self.isv("lock"):
            self._scoped_block()
            return
        if self.isk("IDENT") and self.isv(":", 1) and (self.isv("transaction", 2) or self.isv("lock", 2)):
            self.nxt()
            self.nxt()
            self._scoped_block()
            return
        self.StepDecl()

    def _scoped_block(self) -> None:
        self.nxt()  # transaction | lock
        self.ex("(")
        self.FieldPath()
        self.ex(")")
        self.ex("{")
        while not self.isv("}") and not self.isk("EOF"):
            self.FlowStepItem()
        self.ex("}")
        self._step_suffix()

    @prod
    def StepDecl(self) -> None:
        self.step_count += 1
        self.ident()
        self.ex(":")
        self._step_after_colon()

    def _step_after_colon(self) -> None:
        if self.acc("let"):
            self.ident()
            self.ex("=")
        self.FieldPath()
        self.ex("(")
        if not self.isv(")"):
            self.CallArgs()
        self.ex(")")
        self._step_suffix()

    def _step_suffix(self) -> None:
        if self.ctxv("retry") and self.isv("(", 1):
            self.nxt()
            self.ex("(")
            if self.authored:
                self.Settings(")")
            else:
                self.AttrList()
            self.ex(")")
        if self.acc("catch"):
            self.CatchBlock()
        if self.isv("goto") or self.isv("return") or self.isv("if"):
            self.StepTransfer()

    @prod
    def CatchBlock(self) -> None:
        self.ex("{")
        while not self.isv("}") and not self.isk("EOF"):
            self.CatchArm()
        self.ex("}")

    @prod
    def CatchArm(self) -> None:
        self.tag()
        while self.acc("|"):
            self.tag()
        self.ex("=>")
        if self.acc("rethrow"):
            pass
        else:
            self.TerminalTransfer()
        if self.isv(",") or self.isv(";"):
            self.nxt()

    @prod
    def StepTransfer(self) -> None:
        if self.acc("if"):
            self.FaroExpr()
            self.ex("{")
            self.TerminalTransfer()
            self.ex("}")
            while self.isv("else") and self.isv("if", 1):
                self.nxt()
                self.nxt()
                self.FaroExpr()
                self.ex("{")
                self.TerminalTransfer()
                self.ex("}")
            self.ex("else")
            self.ex("{")
            self.TerminalTransfer()
            self.ex("}")
            return
        self.TerminalTransfer()

    @prod
    def TerminalTransfer(self) -> None:
        if self.acc("goto"):
            self.ident()
            return
        if self.acc("return"):
            if self.ctxv("ok"):
                self.nxt()
                self.ex("(")
                if not self.isv(")"):
                    self.FaroExpr()
                self.ex(")")
                return
            if self.ctxv("logic_err") or self.ctxv("env_err"):
                self.nxt()
                self.ex("(")
                self.tag()
                self.ex(")")
                return
            self.fail("expected 'ok(...)', 'logic_err(TAG)', or 'env_err(TAG)'")
        self.fail("expected 'goto' or 'return'")

    # -- Paths, Attributes & Pratt Expressions --

    @prod
    def Path(self) -> list[str]:
        segs = [self.ident()]
        while self.isv("::") and self.isk("IDENT", 1):
            self.nxt()
            segs.append(self.ident())
        return segs

    @prod
    def FieldPath(self) -> list[str]:
        segs = self.Path()
        while self.acc("."):
            segs.append(self.Word())
        return segs

    @prod
    def PatternCall(self) -> None:
        self.Path()
        self.ex("(")
        if not self.isv(")"):
            self.AttrList()
        self.ex(")")

    @prod
    def CallArgs(self) -> None:
        self.CallArg()
        while self.acc(","):
            if self.isv(")"):
                break
            self.CallArg()

    def CallArg(self) -> None:
        if self.pk().kind in ("IDENT", "KW") and self.isv(":", 1):
            self.nxt()
            self.nxt()
            self.FaroExpr()
        else:
            self.FaroExpr()

    @prod
    def AttrList(self) -> None:
        self.AttrItem()
        while self.acc(","):
            if self.isv(")") or self.isv("]") or self.isv("}"):
                break
            self.AttrItem()

    @prod
    def AttrItem(self) -> None:
        # Left-factoring rule §5 note 3: save/restore to disambiguate `FieldPath: AttrVal` / `Word: AttrVal` from positional `AttrVal`.
        saved = self.p
        if self.pk().kind in ("IDENT", "KW") and self.isv(":", 1):
            self.nxt()
            self.nxt()
            self.AttrVal()
            return
        if self.isk("IDENT"):
            try:
                self.FieldPath()
                if self.acc(":"):
                    self.AttrVal()
                    return
            except ParseError:
                pass
            self.p = saved
        self.AttrVal()

    def ListElement(self):
        if self.authored and self.acc("..."):
            self.ctx("local")
        else:
            self.AttrVal()

    @prod
    def AttrVal(self) -> None:
        if self.acc("["):
            if not self.isv("]"):
                self.comma_list(self.ListElement, "]")
            self.ex("]")
            if self.acc("=>"):
                self.Path()
            return
        if not self.authored and self.acc("..."):
            self.FieldPath()
            return
        if self.acc("*"):
            return
        if self.acc("{"):
            while not self.isv("}") and not self.isk("EOF"):
                self.Word()
                self.ex(":")
                self.AttrVal()
                if not self.acc(","):
                    break
            self.ex("}")
            return
        # Try RangeSpec first when starting with `..` or `SignedInt ..`
        if self.isv(".."):
            self.RangeSpec()
            return
        saved = self.p
        if (self.isk("INT") and self.isv("..", 1)) or (
            self.isv("-") and self.isk("INT", 1) and self.isv("..", 2)
        ):
            self.RangeSpec()
            return
        self.p = saved
        self.FaroExpr()

    @prod
    def FaroExpr(self) -> None:
        self._implies()

    def _implies(self) -> None:
        self._or()
        if self.acc("implies"):
            self._implies()

    def _or(self) -> None:
        self._and()
        while self.acc("||"):
            self._and()

    def _and(self) -> None:
        self._cmp()
        while self.acc("&&"):
            self._cmp()

    def _cmp(self) -> None:
        self._add()
        if self.isk("P") and self.pk().val in CMP_OPS:
            self.nxt()
            self._add()
        elif self.ctxv("in"):
            self.nxt()
            if self.acc("["):
                self._lit_or_tag()
                while self.acc(","):
                    if self.isv("]"):
                        break
                    self._lit_or_tag()
                self.ex("]")
            else:
                self.RangeSpec()

    def _lit_or_tag(self) -> None:
        if self.isk("TAG") or self.isk("STR"):
            self.nxt()
        else:
            self.SignedInt()

    def _add(self) -> None:
        self._mul()
        while self.isv("+") or self.isv("-"):
            self.nxt()
            self._mul()

    def _mul(self) -> None:
        self._unary()
        while self.acc("*"):
            self._unary()

    def _unary(self) -> None:
        if self.acc("!") or self.acc("-"):
            self._unary()
            return
        self.PrimaryExpr()

    @prod
    def PrimaryExpr(self) -> None:
        if (
            self.pk().kind in ("INT", "DEC", "STR", "TAG")
            or self.isv("true")
            or self.isv("false")
            or self.isv("None")
        ):
            self.nxt()
            return
        if self.acc("Some"):
            self.ex("(")
            self.FaroExpr()
            self.ex(")")
            return
        if self.acc("obligation"):
            self.ex(".")
            if self.ctxv("active") or self.ctxv("any_active"):
                self.nxt()
            else:
                self.fail("expected 'active' or 'any_active'")
            self.ex("(")
            self.Path()
            self.ex(")")
            return
        if self.acc("{"):
            while not self.isv("}") and not self.isk("EOF"):
                self.Word()
                self.ex(":")
                self.FaroExpr()
                if not self.acc(","):
                    break
            self.ex("}")
            return
        if self.acc("("):
            self.FaroExpr()
            self.ex(")")
            return
        if self.isk("IDENT"):
            self.FieldPath()
            if self.acc("("):
                if not self.isv(")"):
                    self.AttrList()
                self.ex(")")
            return
        self.fail(
            "expected PrimaryExpr"
            + (" (reserved keyword cannot start FieldPath)" if self.isk("KW") else "")
        )

    @prod
    def Literal(self) -> None:
        if (
            self.pk().kind in ("INT", "DEC", "STR", "TAG")
            or self.isv("true")
            or self.isv("false")
            or self.isv("None")
        ):
            self.nxt()
            return
        if self.isv("-") and self.isk("INT", 1):
            self.nxt()
            self.nxt()
            return
        self.fail("expected Literal")

    @prod
    def IdentList(self) -> None:
        self.ident()
        while self.acc(","):
            if not self.isk("IDENT"):
                break
            self.ident()

    @prod
    def PathList(self) -> None:
        self.Path()
        while self.acc(","):
            if not self.isk("IDENT"):
                break
            self.Path()

    @prod
    def TagList(self) -> None:
        self.tag()
        while self.acc(","):
            if not self.isk("TAG"):
                break
            self.tag()

    # -- Single-line v0.2 Op-Line Parser (crates/faro_syntax/src/syntax/opline.rs) --

    @prod
    def OpLine(self) -> None:
        if self.ctxv("del"):
            self.nxt()
            if self.authored and self.ctxv("attrs") and self.isk("IDENT", 1):
                self.nxt()
                self.Path()
            else:
                self.FieldPath()
            self.eof()
            return
        if self.ctxv("set"):
            self._set_op()
            return
        if self.ctxv("add"):
            self._add_op()
            return
        self.fail("expected op-line verb 'add', 'set', or 'del'")

    def _add_op(self) -> None:
        self.nxt()  # add
        if self.authored:
            start = self.p
            self.Vis_opt()
            if self.acc("attrs"):
                self.AttrsTail()
                self.eof()
                return
            self.p = start
        while self.isk("AT") and not self.is_macro_decl_ahead():
            self.MacroAttr()
        self.BracketAttrs_opt()
        self.Vis_opt()
        if self.isk("AT"):
            self.AtPath()
            self.FieldPath()
            self.GeneratorArgs()
            if self.acc("{"):
                while not self.isv("}") and not self.isk("EOF"):
                    self.MacroBodyItem()
                self.ex("}")
            self.eof()
            return

        if self.isv("extern") and self.ctxv("fn", 1):
            self.nxt()
            self.nxt()
            kind = "extern_fn"
        elif self.pk().kind in ("IDENT", "KW") and self.pk().val in OP_KINDS:
            kind = self.nxt().val
        else:
            self.fail(f"expected declaration kind after 'add', found {self.pk()!r}")
            raise AssertionError

        self.FieldPath()
        if self.ctxv("like"):
            self.nxt()
            self.FieldPath()
        if self.isk("EOF"):
            return
        self._add_inline_body(kind)
        self.eof()

    def _add_inline_body(self, kind: str) -> None:
        if kind == "datastore":
            self.ex(":")
            self.ident()
        elif kind == "relaxation":
            self.ex(":")
            self.str_lit()
        elif kind == "column":
            self.acc(":")
            self.TypeExpr()
            if self.acc("="):
                self.Literal()
        elif kind == "field":
            self.ex(":")
            self.TypeExpr()
        elif kind == "type":
            self.ex("=")
            self.TypeRhs()
        elif kind == "extern_fn":
            self.ex("(")
            if not self.isv(")"):
                self.ParamList()
            self.ex(")")
            self.ex("->")
            self.TypeExpr()
        elif kind == "invariant":
            self.InvariantBodyBlock()
        elif kind == "machine":
            self.ex("=")
            self.PatternCall()
        elif kind == "counter":
            self.ex(":")
            self.TypeExpr()
            self.ex("=")
            self.SignedInt()
        elif kind == "transition":
            self.TransitionRule()
        elif kind == "port":
            self.ex("(")
            if not self.isv(")"):
                self.ParamList()
            self.ex(")")
            if self.isv("{"):
                self.PortBody()
        elif kind == "flow":
            self.ex("for")
            self.FieldPath()
        elif kind == "step":
            self.ex(":")
            self._step_after_colon()
        elif kind in ("transaction", "lock_scope"):
            self.ex("(")
            self.FieldPath()
            self.ex(")")
            self.ex("{")
            self.IdentList()
            self.ex("}")
        else:
            self.fail(f"inline body is not valid for 'add {kind}'")

    def _set_op(self) -> None:
        self.nxt()  # set
        if self.authored and (self.isk("IDENT", 1) or self.isv("concurrency", 1)):
            if self.acc("definition"):
                self.Path()
                self.ex("=")
                self.Definition()
                self.eof()
                return
            if self.acc("argument"):
                if self.acc("concurrency"):
                    self.Path()
                else:
                    if self.ctxv("retry") and self.isk("IDENT", 1):
                        self.nxt()
                    self.FieldPath()
                self.ex("[")
                self.Path()
                self.ex("]")
            else:
                self.ctx("default")
                self.Path()
            self.ex(".")
            self.ident()
            self.ex("=")
            self.PolicyLiteral()
            self.eof()
            return
        if self.authored:
            # Namespace segments do not count as dotted fields, even in ok.when.
            self.Path()
            segs = []
            while self.acc("."):
                segs.append(self.Word())
        else:
            segs = self.FieldPath()
        if len(segs) < (1 if self.authored else 2):
            self.fail("'set' target must end with '.<field>'")
        field = segs[-1]
        if len(segs) >= (2 if self.authored else 3) and segs[-2] == "ok" and field in (
            "when",
            "creates",
            "discharges",
            "discharges_if_active",
            "transforms",
        ):
            field = f"ok.{field}"
        op = self.pk().val
        if op not in ("=", "+=", "-="):
            self.fail("expected '=', '+=', or '-=' in 'set' op-line")
        self.nxt()

        if field == "description":
            if op != "=":
                self.fail("'.description' only supports '='")
            # Raw prose extends to end-of-line (mirrors opline.rs:420-432).
            self.p = len(self.t) - 1
            return

        if self.authored and field in ("atomic", "scope") and (self.isv("lock") or self.isv("flow")):
            self.SettingValue(field)
        elif field in ("params", "in"):
            if op == "+=":
                self.Param()
            elif op == "-=":
                self.Word()
            else:
                self.fail(f"'.{field}' only supports '+=' or '-='")
        elif field == "ok":
            if op != "=":
                self.fail("'.ok' only supports '='")
            self.TypeExpr()
        elif field in ("ok.when", "requires", "ensures"):
            if op != "=":
                self.fail(f"'.{field}' only supports '='")
            self.FaroExpr()
        elif field in ("ok.creates", "ok.discharges", "ok.discharges_if_active"):
            if self.acc("["):
                if not self.isv("]"):
                    self.PathList()
                self.ex("]")
            else:
                self.PathList()
        elif field == "ok.transforms":
            if op != "=":
                self.fail("'.ok.transforms' only supports '='")
            self.ex("[")
            if not self.isv("]"):
                self.PathList()
            self.ex("]")
            self.ex("=>")
            self.Path()
        elif field in ("logic_err", "env_err"):
            if op == "=":
                self.ex("[")
                if not self.isv("]"):
                    self.OutcomeSpecList()
                self.ex("]")
            else:
                self.OutcomeSpec()
        elif field == "catch":
            self.CatchBlock()
        elif field == "retry":
            if op != "=":
                self.fail("'.retry' only supports '='")
            if self.authored:
                self.ex("(")
                self.Settings(")")
                self.ex(")")
            elif self.acc("("):
                self.AttrList()
                self.ex(")")
            else:
                self.AttrList()
        elif field == "next":
            if op != "=":
                self.fail("'.next' only supports '='")
            self.StepTransfer()
        else:
            saved = self.p
            ok = False
            try:
                self.AttrVal()
                self.eof()
                ok = True
            except ParseError:
                pass
            if not ok and op == "=":
                self.p = saved
                self.TypeExpr()
                self.eof()
            elif not ok:
                self.p = saved
                self.AttrVal()
        self.eof()


def parse_file_src(
    body: str, *, require_namespace: bool, authored=False
) -> tuple[int, int, list[tuple[int, str]], list[ParseError]]:
    lexerrs: list[tuple[int, str]] = []
    toks = lex(body, lexerrs)
    p = Parser(toks, authored=authored)
    try:
        if require_namespace or p.looks_like_file_header():
            p.File()
        else:
            p.Excerpt()
    except ParseError as e:
        p.errors.append(e)
    return p.items_ok, p.items_total, lexerrs, p.errors


def parse_opline(line: str, *, authored=False, failures=None) -> list[str]:
    lexerrs: list[tuple[int, str]] = []
    if authored and ("\r" in line or "\n" in line):
        return ["expected a single line"]
    # Raw prose after `set <FieldPath>.description =` may contain characters outside token grammar (e.g. quotes/punctuation).
    desc_cut = re.match(r"^\s*set\s+[A-Za-z_][A-Za-z0-9_.:]*\.description\s*=\s*", line)
    if desc_cut:
        prefix_toks = lex(line[: desc_cut.end()], lexerrs)
        # Validate prefix via parser (`set <FieldPath>.description =`)
        p = Parser(prefix_toks, authored=authored)
        try:
            p.OpLine()
            if authored:
                p.eof()
        except ParseError as e:
            if failures is not None:
                failures.append(e.tok)
            return [f"{e.msg} at {e.tok!r}"]
        return [f"lex:{ln}: {m}" for ln, m in lexerrs]

    toks = lex(line, lexerrs)
    if lexerrs:
        return [f"lex:{ln}: {m}" for ln, m in lexerrs]
    p = Parser(toks, authored=authored)
    try:
        p.OpLine()
        if authored:
            p.eof()
    except ParseError as e:
        if failures is not None:
            failures.append(e.tok)
        return [f"{e.msg} at {e.tok!r}"]
    return []


def faro_blocks(path: str) -> list[tuple[str, int, str]]:
    lines = open(path, encoding="utf-8").read().split("\n")
    out: list[tuple[str, int, str]] = []
    heading, i = "", 0
    while i < len(lines):
        line = lines[i]
        if line.startswith("#"):
            heading = line.strip("# ").strip()
        if line.strip() == "```faro":
            ind = len(line) - len(line.lstrip())
            j = i + 1
            while j < len(lines) and lines[j].strip() != "```":
                j += 1
            body = "\n".join(x[ind:] if x[:ind].strip() == "" else x for x in lines[i + 1 : j])
            out.append((heading, i + 2, body))
            i = j
        i += 1
    return out


def main() -> None:
    args = sys.argv[1:]
    if "--files" in args:
        idx = args.index("--files")
        files = args[idx + 1 :]
        if not files:
            sys.exit("error: --files requires at least one .faro path")
        tot_ok = tot = tot_err = 0
        for path in files:
            body = open(path, encoding="utf-8").read()
            ok, total, lexerrs, perrs = parse_file_src(body, require_namespace=True)
            errs = len(lexerrs) + len(perrs)
            tot_ok += ok
            tot += total
            tot_err += errs
            print(f"{path}: {ok}/{total} items ok, {errs} errors")
            for ln, msg in lexerrs:
                print(f"  lex:{ln}: {msg}")
            for e in perrs:
                print(f"  parse:{e.tok.line}:{e.tok.col}: {e.msg} at {e.tok!r}")
        print(f"TOTAL: {tot_ok}/{tot} items ok, {tot_err} errors")
        sys.exit(1 if tot_err else 0)

    repo = args[0] if args else os.getcwd()
    spec_path = os.path.join(repo, "docs/lang/03-faro-v0.2-syntax-spec.md")
    blocks = faro_blocks(spec_path)
    tot_ok = tot = tot_err = 0
    op_ok = op_total = 0

    for head, off, body in blocks:
        if head.startswith("6."):
            for lno, raw in enumerate(body.splitlines(), start=off):
                stripped = raw.strip()
                if not stripped or stripped.startswith("//"):
                    continue
                op_total += 1
                errs = parse_opline(stripped)
                if not errs:
                    op_ok += 1
                else:
                    tot_err += len(errs)
                    print(f"FAIL 03:{lno}: {stripped} -> {errs}")
            continue

        ok, total, lexerrs, perrs = parse_file_src(body, require_namespace=False)
        errs = len(lexerrs) + len(perrs)
        tot_ok += ok
        tot += total
        tot_err += errs
        print(f"03:{off:<5} {head[:52]:<52} items {ok}/{total} ok, errors {errs}")
        for ln, msg in lexerrs:
            print(f"  lex:{off + ln - 1}: {msg}")
        for e in perrs:
            print(f"  parse:{off + e.tok.line - 1}:{e.tok.col}: {e.msg} at {e.tok!r}")

    print(f"DOCS TOTAL: {tot_ok}/{tot} items ok, {op_ok}/{op_total} op-lines ok, {tot_err} errors")
    sys.exit(1 if tot_err else 0)


if __name__ == "__main__":
    main()

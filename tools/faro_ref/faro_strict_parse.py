#!/usr/bin/env python3
"""Strict EBNF reference parser oracle for `.faro` (docs/lang/01-faro-language-spec.md §2).

Implements the frozen v0.1 EBNF literally (26 reserved keywords, keyword-free Word positions,
single-token AT_IDENT, unified Ref, TAG-only outcomes, and contextual OpLine dispatch).

Usage:
  python3 tools/faro_ref/faro_strict_parse.py [repo_root]
  python3 tools/faro_ref/faro_strict_parse.py --files examples/acme-platform/.faro/**/*.faro
"""

import collections
import functools
import json
import os
import re
import sys

RESERVED = set(
    """namespace import use pub internal datastore assumptions assumption schema type spec lock
    obligation invariant component machine port flow source when else true false implies Some None""".split()
)
assert len(RESERVED) == 26

PUNCTS = [
    "...", "..", "::", "->", "~>", "=>", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=",
    ".", "#", "@", "!", "?", ":", ",", ";", "(", ")", "[", "]", "{", "}", "<", ">",
    "+", "-", "*", "=", "|",
]


class Tok:
    __slots__ = ("kind", "val", "line", "col", "bol")

    def __init__(self, kind, val, line, col, bol):
        self.kind, self.val, self.line, self.col, self.bol = kind, val, line, col, bol

    def __repr__(self):
        return f"{self.val!r}" if self.kind != "EOF" else "EOF"


def lex(src, errors=None):
    toks, i, line, col, n = [], 0, 1, 1, len(src)
    bol = True

    def adv(k):
        nonlocal i, line, col
        for ch in src[i : i + k]:
            if ch == "\n":
                line += 1
                col = 1
            else:
                col += 1
        i += k

    def emit(kind, val):
        nonlocal bol
        toks.append(Tok(kind, val, sl, sc, bol))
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
            adv(j - i)
            continue
        if src.startswith("/*", i):
            depth, j = 0, i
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
                errors.append((line, "unterminated block comment"))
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
            emit("STR", src[i : j + 3])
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
            emit("STR", src[i : j + 1])
            continue
        if c == "'":
            m = re.compile(r"'[A-Za-z_][A-Za-z0-9_-]*'").match(src, i)
            if not m:
                if errors is not None:
                    errors.append((sl, f"bad TAG_LIT {src[i:i+20]!r}"))
                adv(1)
                continue
            emit("TAG", m.group())
            continue
        if c == "@":
            m = re.compile(r"@[A-Za-z_][A-Za-z0-9_]*").match(src, i)
            if m:
                emit("AT", m.group())
                continue
        if c.isdigit():
            m = re.compile(r"[0-9]+(_[0-9]+)*\.[0-9]+").match(src, i)
            if m:
                emit("DEC", m.group())
                continue
            m = re.compile(r"[0-9]+(_[0-9]+)*").match(src, i)
            emit("INT", m.group())
            continue
        if c.isalpha() or c == "_":
            w = re.compile(r"[A-Za-z_][A-Za-z0-9_]*").match(src, i).group()
            emit("KW" if w in RESERVED else "IDENT", w)
            continue
        for p in PUNCTS:
            if src.startswith(p, i):
                emit("P", p)
                break
        else:
            if errors is not None:
                errors.append((sl, f"unexpected char {c!r}"))
            adv(1)
    toks.append(Tok("EOF", "<EOF>", line, col, True))
    return toks


class ParseError(Exception):
    def __init__(self, tok, msg, stack):
        super().__init__(msg)
        self.tok, self.msg, self.stack = tok, msg, stack


def prod(fn):
    name = fn.__name__.lstrip("_")

    @functools.wraps(fn)
    def w(self, *a, **k):
        self.stack.append(name)
        try:
            return fn(self, *a, **k)
        finally:
            self.stack.pop()

    return w


ITEM_KW = {
    "datastore", "assumptions", "assumption", "schema", "type", "spec", "lock", "obligation",
    "invariant", "component", "flow", "source", "pub", "internal", "use", "import",
}
PORT_BODY_KW = {
    "requires", "ok_when", "ensures_ok", "assumes", "creates_on_ok", "creates_on_fail",
    "creates_on_env", "discharges_on_ok", "discharges_on_fail", "discharges_if_active_on_ok",
    "transforms_on_ok",
}
PORT_CLAUSE_KW = {"fails", "env", "effects", "atomic", "idempotent"}
CMP = {"==", "!=", "<", "<=", ">", ">="}


class Parser:
    def __init__(self, toks):
        self.t, self.p, self.stack, self.errors = toks, 0, [], []
        self.items_ok = self.items_total = 0

    def pk(self, k=0):
        return self.t[min(self.p + k, len(self.t) - 1)]

    def isv(self, v, k=0):
        t = self.pk(k)
        return t.kind in ("P", "KW", "IDENT") and t.val == v

    def isk(self, kind, k=0):
        return self.pk(k).kind == kind

    def fail(self, msg):
        raise ParseError(self.pk(), msg, list(self.stack))

    def nxt(self):
        t = self.pk()
        self.p += 1
        return t

    def ex(self, v):
        if not self.isv(v):
            self.fail(f"expected {v!r}")
        return self.nxt()

    def acc(self, v):
        if self.isv(v):
            self.p += 1
            return True
        return False

    def ctxv(self, v, k=0):
        return self.isk("IDENT", k) and self.pk(k).val == v

    def ctx(self, v):
        if self.ctxv(v):
            return self.nxt()
        self.fail(f"expected contextual {v!r}")

    def ident(self):
        if self.isk("IDENT"):
            return self.nxt().val
        self.fail("expected IDENT" + (" (got reserved keyword)" if self.isk("KW") else ""))

    def Word(self):
        if self.isk("IDENT") or self.isk("KW"):
            return self.nxt().val
        self.fail("expected Word")

    def tag(self):
        if not self.isk("TAG"):
            self.fail("expected TAG_LIT")
        self.nxt()

    def at_word(self, k=0):
        return self.pk(k).kind in ("IDENT", "KW")

    def eof(self):
        if not self.isk("EOF"):
            self.fail("trailing tokens")

    def skip_from(self, start, first_pred):
        i, depth = start + 1, 0
        while True:
            t = self.t[i]
            if t.kind == "EOF":
                break
            if t.kind == "P" and t.val in ("(", "[", "{"):
                depth += 1
            elif t.kind == "P" and t.val in (")", "]", "}"):
                if depth == 0:
                    break
                depth -= 1
            elif depth == 0 and t.bol and first_pred(i):
                break
            i += 1
        self.p = i

    def rec_list(self, elem, first_pred, until, count_items=False):
        while not self.isk("EOF") and not until():
            start, nerr = self.p, len(self.errors)
            try:
                elem()
            except ParseError as e:
                self.errors.append(e)
                self.skip_from(start, first_pred)
            if count_items:
                self.items_total += 1
                if len(self.errors) == nerr:
                    self.items_ok += 1
            if self.p == start:
                self.p += 1

    def fp_item(self, i):
        t = self.t[i]
        return (
            (t.kind == "KW" and t.val in ITEM_KW)
            or t.kind == "AT"
            or (t.kind == "IDENT" and self.t[i + 1].val in ("::", "!"))
        )

    def fp_comp(self, i):
        t = self.t[i]
        return (
            t.kind == "AT"
            or t.val in ("pub", "internal", "machine", "port", "compensation")
            or (t.kind == "IDENT" and self.t[i + 1].val in ("::", "!"))
        )

    def fp_portbody(self, i):
        t = self.t[i]
        return t.kind == "IDENT" and (t.val == "description" or t.val in PORT_BODY_KW)

    def fp_machine(self, i):
        t = self.t[i]
        return (
            t.kind in ("TAG", "AT")
            or t.val in ("description", "ghost", "[")
            or (t.kind == "IDENT" and self.t[i + 1].val == ":")
        )

    def fp_keyed(self, i):
        t = self.t[i]
        return t.kind in ("IDENT", "KW") and self.t[i + 1].val in (":", "=")

    def fp_schema(self, i):
        return self.fp_keyed(i) or self.t[i].kind == "AT"

    def fp_step(self, i):
        t = self.t[i]
        return (t.kind == "IDENT" and self.t[i + 1].val == ":") or t.val in ("step", "compensate")

    @prod
    def File(self):
        if self.ctxv("faro"):
            self.nxt()
            if not self.isk("DEC"):
                self.fail("expected DEC_LIT")
            self.nxt()
            if self.acc("."):
                self._int()
        self.ex("namespace")
        self.Path()
        if self.ctxv("description") and self.isk("STR", 1):
            self.Description()
        self.rec_list(self.TopEntry, self.fp_item, lambda: False, count_items=True)

    @prod
    def TopEntry(self):
        if self.isv("use"):
            return self.UseDecl()
        if self.isv("assumptions"):
            return self.AssumptionsBlock()
        while self.isk("AT"):
            self.Attr()
        self.Vis_opt()
        if self.isv("import"):
            return self.ImportTail()
        return self.ItemTail()

    @prod
    def Description(self):
        self.ctx("description")
        if not self.isk("STR"):
            self.fail("expected STR_LIT")
        self.nxt()

    @prod
    def ImportTail(self):
        self.ex("import")
        self.Path()
        self._imp_tail()

    @prod
    def UseDecl(self):
        self.ex("use")
        self.Path()
        self._imp_tail()

    def _imp_tail(self):
        if self.ctxv("as"):
            self.nxt()
            self.ident()
        elif self.isv("::") and self.isv("{", 1):
            self.nxt()
            self.nxt()
            self.ident()
            if self.ctxv("as"):
                self.nxt()
                self.ident()
            while self.acc(","):
                if self.isv("}"):
                    break
                self.ident()
                if self.ctxv("as"):
                    self.nxt()
                    self.ident()
            self.ex("}")

    def Vis_opt(self):
        if self.isv("internal"):
            self.nxt()
            return True
        if self.isv("pub"):
            self.nxt()
            if self.acc("("):
                if self.ctxv("parent"):
                    self.nxt()
                elif self.ctxv("in"):
                    self.nxt()
                    self.Path()
                else:
                    self.fail("expected parent | in Path")
                self.ex(")")
            return True
        return False

    @prod
    def Path(self):
        n = [self.ident()]
        while self.isv("::") and self.isk("IDENT", 1):
            self.nxt()
            n.append(self.ident())
        return n

    @prod
    def Ref(self):
        segs = self.Path()
        while self.acc("."):
            segs.append(self.Word())
        hashed = False
        if self.acc("#"):
            self.tag()
            hashed = True
        return segs, hashed

    @prod
    def ItemTail(self):
        v = self.pk().val if self.isk("KW") else None
        tbl = {
            "datastore": self.DatastoreTail,
            "assumption": self.AssumptionTail,
            "schema": self.SchemaTail,
            "type": self.TypeTail,
            "spec": self.SpecFnTail,
            "lock": self.LockTail,
            "obligation": self.LockTail,
            "source": self.LockTail,
            "invariant": self.InvariantTail,
            "component": self.ComponentTail,
            "flow": self.FlowTail,
        }
        if v in tbl:
            return tbl[v]()
        if self.isk("IDENT"):
            return self.MacroTail()
        self.fail("expected ItemTail")

    def _opt_desc(self):
        if self.isv("{"):
            self.nxt()
            self.Description()
            self.ex("}")

    @prod
    def DatastoreTail(self):
        self.ex("datastore")
        self.ident()
        self.ex(":")
        self.ident()
        self.ex("(")
        if not self.isv(")"):
            self.AttrList()
        self.ex(")")
        self._opt_desc()

    @prod
    def AssumptionsBlock(self):
        self.ex("assumptions")
        self.ex("{")

        def entry():
            self.Vis_opt()
            self.ident()
            self.ex(":")
            if not self.isk("STR"):
                self.fail("expected STR_LIT")
            self.nxt()
            self.acc(";")

        self.rec_list(
            entry,
            lambda i: self.t[i].kind == "IDENT" or self.t[i].val in ("pub", "internal"),
            lambda: self.isv("}"),
        )
        self.ex("}")

    @prod
    def AssumptionTail(self):
        self.ex("assumption")
        self.ident()
        self.ex(":")
        if not self.isk("STR"):
            self.fail("expected STR_LIT")
        self.nxt()

    @prod
    def SchemaTail(self):
        self.ex("schema")
        self.ident()
        if self.isk("AT"):
            self.nxt()
            while self.isv("::") and self.isk("IDENT", 1):
                self.nxt()
                self.nxt()
        elif self.acc("@"):
            self.Path()
        if self.acc("("):
            self.AttrList()
            self.ex(")")
        self.ex("{")
        if self.ctxv("description") and self.isk("STR", 1):
            self.Description()
        self.rec_list(self.SchemaMember, self.fp_schema, lambda: self.isv("}"))
        self.ex("}")

    @prod
    def SchemaMember(self):
        if self.isk("AT"):
            if self.pk().val not in ("@pk", "@uk"):
                self.fail("expected '@pk' | '@uk' (table-level)")
            self.nxt()
            self.ex("(")
            self.IdentList()
            self.ex(")")
        else:
            self.Word()
            self.ex(":")
            self.TypeExpr()
            if self.acc("="):
                self.Literal()
            self.ColAttrs()
        if self.isv(",") or self.isv(";"):
            self.nxt()

    def ColAttrs(self):
        while self.isk("AT") and self.pk().val in ("@pk", "@uk", "@fk"):
            if self.pk().val in ("@pk", "@uk"):
                if self.isv("(", 1):
                    break
                self.nxt()
                continue
            self.nxt()
            self.ex("(")
            self.FieldPath()
            if self.acc(","):
                self.ctx("deferrable")
            self.ex(")")

    @prod
    def FieldPath(self):
        segs = self.Path()
        while self.acc("."):
            segs.append(self.Word())
        return segs

    @prod
    def TypeTail(self):
        self.ex("type")
        self.ident()
        self.ex("=")
        if self.ctxv("opaque") and not self.isv("::", 1):
            self.nxt()
        elif (
            self.ctxv("distinct")
            and not self.isv("::", 1)
            and not self.isv("[", 1)
            and not self.isv(".", 1)
            and not self.isv("{", 1)
            and not self.isk("EOF", 1)
            and not self.pk(1).bol
        ):
            self.nxt()
            self.TypeExpr()
        else:
            self.TypeExpr()
        self._opt_desc()

    @prod
    def TypeExpr(self):
        self.BaseType()
        self.acc("?")

    @prod
    def BaseType(self):
        v = self.pk().val if self.isk("IDENT") and not self.isv("::", 1) else None
        if v in ("Unit", "Bool"):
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
                self.fail("expected bytes|codepoints")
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
                self.fail("expected ms|us")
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
            self.Path()
            self.ex(">")
            return
        if v == "Pick":
            self.nxt()
            self.ex("<")
            self.Path()
            self.ex(",")
            self.ex("[")
            self.IdentList()
            self.ex("]")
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
            self.Word()
            self.ex(":")
            self.TypeExpr()
            while self.acc(","):
                if self.isv("}"):
                    break
                self.Word()
                self.ex(":")
                self.TypeExpr()
            self.ex("}")
            return
        if self.isk("IDENT"):
            self.Path()
            if self.acc("["):
                self.IdentList()
                self.ex("]")
            elif self.acc("."):
                self.Word()
            return
        self.fail("expected TypeExpr")

    def _int(self):
        if not self.isk("INT"):
            self.fail("expected INT_LIT")
        self.nxt()

    def SignedInt(self):
        self.acc("-")
        self._int()

    @prod
    def RangeSpec(self):
        if self.acc(".."):
            self.SignedInt()
            return
        self.SignedInt()
        self.ex("..")
        if self.isk("INT") or self.isv("-"):
            self.SignedInt()

    @prod
    def SpecFnTail(self):
        self.ex("spec")
        self.ctx("fn")
        self.ident()
        self.ex("(")
        if not self.isv(")"):
            self.ParamList()
        self.ex(")")
        self.ex("->")
        self.TypeExpr()
        self._opt_desc()

    @prod
    def LockTail(self):
        self.nxt()
        self.ident()
        self.ex("(")
        self.AttrList()
        self.ex(")")
        self._opt_desc()

    @prod
    def InvariantTail(self):
        self.ex("invariant")
        self.ident()
        self._inv_rest(allow_block=True)

    def _inv_rest(self, allow_block):
        self.ctx("by")
        self.ex("[")
        self.PathList()
        self.ex("]")
        self.InvScope()
        if self.acc(":"):
            self.FaroExpr()
        elif self.acc("="):
            self.PatternCall()
        elif allow_block and self.acc("{"):
            if self.ctxv("description") and self.isk("STR", 1):
                self.Description()
            if self.ctxv("assert"):
                self.nxt()
                self.ex(":")
                self.FaroExpr()
            elif self.acc("="):
                self.PatternCall()
            else:
                self.fail("expected assert: | = PatternCall")
            self.ex("}")
        else:
            self.fail("expected ':' | '=' | '{'")

    @prod
    def InvScope(self):
        if self.ctxv("always"):
            self.nxt()
            return
        self.ctx("on")
        if self.ctxv("invoke"):
            self.nxt()
            self.Ref()
        elif self.ctxv("terminal_exit") or self.ctxv("quiescence"):
            self.nxt()
        else:
            self.fail("expected invoke|terminal_exit|quiescence")

    @prod
    def ComponentTail(self):
        self.ex("component")
        self.ident()
        while self.pk().val in ("deps", "async_deps", "modifies") and self.isk("IDENT") and self.isv("[", 1):
            self.nxt()
            self.ex("[")
            self.PathList()
            self.ex("]")
        self.ex("{")
        if self.ctxv("description") and self.isk("STR", 1):
            self.Description()
        self.rec_list(self.CompMember, self.fp_comp, lambda: self.isv("}"))
        self.ex("}")

    @prod
    def CompMember(self):
        while self.isk("AT"):
            self.Attr()
        self.Vis_opt()
        if self.isv("machine"):
            return self.MachineTail()
        if self.ctxv("compensation") and self.isv("port", 1):
            self.nxt()
        if self.isv("port"):
            self.nxt()
            self.ident()
            return self.PortDeclTail()
        if self.isk("IDENT"):
            return self.MacroTail()
        self.fail("expected CompMemberTail")

    @prod
    def PortDeclTail(self):
        self.ex("(")
        if not self.isv(")"):
            self.ParamList()
        self.ex(")")
        if self.acc("->"):
            self.TypeExpr()
        while self.isk("IDENT") and self.pk().val in PORT_CLAUSE_KW:
            self.PortClause()
        if self.isv("{"):
            self.PortBody()

    @prod
    def ParamList(self):
        self.Param()
        while self.acc(","):
            if self.isv(")"):
                break
            self.Param()

    @prod
    def Param(self):
        if self.acc("..."):
            self.Path()
            self.ex("[")
            self.IdentList()
            self.ex("]")
            return
        self.Word()
        if self.acc(":"):
            self.TypeExpr()

    @prod
    def PortClause(self):
        v = self.nxt().val
        if v == "fails":
            self.ex("[")
            if not self.isv("]"):
                self.OutcomeSpecList()
            self.ex("]")
        elif v == "env":
            self.ex("[")
            if not self.isv("]"):
                self.TagList()
            self.ex("]")
        elif v == "effects":
            self.EffectList()
        elif v == "atomic":
            self.AtomicSpec()
        else:
            self.ex("(")
            self.AttrList()
            self.ex(")")

    @prod
    def OutcomeSpecList(self):
        self.OutcomeSpec()
        while self.acc(","):
            if self.isv("]"):
                break
            self.OutcomeSpec()

    @prod
    def OutcomeSpec(self):
        self.tag()
        if self.acc("when"):
            self.FaroExpr()

    @prod
    def EffectList(self):
        br = self.acc("[")
        self.Effect()
        while self.acc(","):
            if self.isv("]"):
                break
            self.Effect()
        if br:
            self.ex("]")

    @prod
    def Effect(self):
        if self.ctxv("pure") or self.ctxv("nondet"):
            self.nxt()
            return
        if self.isk("IDENT") and self.pk().val in ("reads", "writes", "external", "acquires", "releases"):
            self.nxt()
            self.ex("(")
            self.Path()
            self.ex(")")
            return
        self.fail("expected Effect")

    @prod
    def AtomicSpec(self):
        if self.ctxv("none"):
            self.nxt()
            return
        if self.ctxv("db_txn") or self.isv("lock") or self.ctxv("single_writer"):
            self.nxt()
            self.ex("(")
            self.Path()
            self.ex(")")
            return
        self.fail("expected AtomicSpec")

    @prod
    def PortBody(self):
        self.ex("{")
        self.rec_list(self.PortBodyItem, self.fp_portbody, lambda: self.isv("}"))
        self.ex("}")

    @prod
    def PortBodyItem(self):
        if self.ctxv("description"):
            self.Description()
        elif not (self.isk("IDENT") and self.pk().val in PORT_BODY_KW):
            self.fail("expected PortBodyItem keyword")
        else:
            v = self.nxt().val
            self.ex(":")
            if v in ("requires", "ok_when", "ensures_ok"):
                self.FaroExpr()
            elif v == "assumes":
                if self.acc("["):
                    self.PathList()
                    self.ex("]")
                else:
                    self.WildcardSet()
            elif v in ("creates_on_fail", "creates_on_env", "discharges_on_fail"):
                self.VariantOblBlock()
            else:
                self.ex("[")
                self.PathList()
                self.ex("]")
                if v == "transforms_on_ok":
                    self.ex("=>")
                    self.Path()
        self.acc(";")

    @prod
    def VariantOblBlock(self):
        self.ex("{")
        if not self.isv("}"):
            self.VariantOblArm()
            while self.acc(","):
                if self.isv("}"):
                    break
                self.VariantOblArm()
        self.ex("}")

    @prod
    def VariantOblArm(self):
        self.tag()
        self.ex("=>")
        self.ex("[")
        self.PathList()
        self.ex("]")

    @prod
    def MachineTail(self):
        self.ex("machine")
        self.ident()
        if self.acc("="):
            self.PatternCall()
            return
        self.ex("(")
        self.AttrList()
        self.ex(")")
        self.ex("{")
        self.rec_list(self.MachineMember, self.fp_machine, lambda: self.isv("}"))
        self.ex("}")

    @prod
    def MachineMember(self):
        if self.ctxv("description") and self.isk("STR", 1):
            self.Description()
        elif self.ctxv("ghost") and self.ctxv("counter", 1):
            self.nxt()
            self.nxt()
            self.ident()
            self.ex(":")
            self.TypeExpr()
            self.ex("=")
            self.SignedInt()
        elif self.isk("AT"):
            self.Attr()
        else:
            self.TransitionRule()

    @prod
    def TransitionRule(self):
        if self.isk("IDENT") and self.isv(":", 1):
            self.nxt()
            self.nxt()
        if self.isk("TAG"):
            self.nxt()
        elif self.acc("["):
            self.TagList()
            self.ex("]")
        else:
            self.fail("expected StateSet")
        if self.acc("~>"):
            self.ex("[")
            self.EnvBranch()
            while self.acc(","):
                if self.isv("]"):
                    break
                self.EnvBranch()
            self.ex("]")
            self.ctx("via")
            self.ctx("env")
            self.Ref()
            return
        self.ex("->")
        if self.isk("TAG") or self.ctxv("self"):
            self.nxt()
        else:
            self.fail("expected TAG_LIT | self")
        self.ctx("via")
        if (self.ctxv("err") or self.ctxv("auto_env")) and self.isk("IDENT", 1):
            self.nxt()
        self.Ref()
        if self.acc("when"):
            self.FaroExpr()
        if self.ctxv("delta") and self.isv("(", 1):
            self.nxt()
            self.ex("(")
            self.DeltaItem()
            while self.acc(","):
                if self.isv(")"):
                    break
                self.DeltaItem()
            self.ex(")")
        if self.ctxv("inhibited_under") and self.isv("[", 1):
            self.nxt()
            self.ex("[")
            self.PathList()
            self.ex("]")

    @prod
    def DeltaItem(self):
        self.ident()
        self.ex(":")
        if not (self.acc("+") or self.acc("-")):
            self.fail("expected + | -")
        self._int()

    @prod
    def EnvBranch(self):
        self.ident()
        if self.acc("("):
            self.ctx("observable")
            self.ex(":")
            if not (self.acc("true") or self.acc("false")):
                self.fail("expected BoolLit")
            self.ex(")")

    @prod
    def FlowTail(self):
        self.ex("flow")
        self.ident()
        self.ex(":")
        if self.ctxv("exemplary") or self.ctxv("normative"):
            self.nxt()
        else:
            self.fail("expected FlowMode")
        self.ctx("for")
        self.Ref()
        if self.acc("("):
            self.AttrList()
            self.ex(")")
        self.ex("{")
        if self.ctxv("description") and self.isk("STR", 1):
            self.Description()
        if self.ctxv("concurrency") and self.isv("(", 1):
            self.nxt()
            self.ex("(")
            self.AttrList()
            self.ex(")")
        if self.ctxv("hold_locks"):
            self.nxt()
            self.LockSpan()
            while self.acc(","):
                self.LockSpan()
        if self.ctxv("enforces") and self.isv("[", 1):
            self.nxt()
            self.ex("[")
            if not self.isv("]"):
                self.PathList()
            self.ex("]")
        if self.ctxv("steps") and self.isv("{", 1):
            self.nxt()
            self.ex("{")
            self.rec_list(self.StepDecl, self.fp_step, lambda: self.isv("}"))
            self.ex("}")
            if self.ctxv("compensate"):
                self.nxt()
                if self.acc("="):
                    self.PatternCall()
                else:
                    self.ex("{")
                    self.rec_list(self.StepDecl, self.fp_step, lambda: self.isv("}"))
                    self.ex("}")
        else:
            def efi():
                if self.ctxv("step") or self.ctxv("compensate"):
                    self.nxt()
                    self.StepDecl()
                else:
                    self.fail("expected step | compensate")

            self.rec_list(efi, lambda i: self.t[i].val in ("step", "compensate"), lambda: self.isv("}"))
        self.ex("}")

    @prod
    def LockSpan(self):
        self.Path()
        self.ctx("from")
        self.ident()
        self.ctx("to")
        self.ident()

    @prod
    def StepDecl(self):
        self.ident()
        self.ex(":")
        self.StepDeclTail()

    @prod
    def StepDeclTail(self):
        if self.isk("IDENT") and self.isv("=", 1):
            self.nxt()
            self.nxt()
        self.Ref()
        self.ex("(")
        if not self.isv(")"):
            self.CallArg()
            while self.acc(","):
                if self.isv(")"):
                    break
                self.CallArg()
        self.ex(")")
        if self.ctxv("retry") and self.isv("(", 1):
            self.nxt()
            self.ex("(")
            self.AttrList()
            self.ex(")")
        if self.acc("->"):
            self.StepTarget()
        while True:
            if self.acc("?"):
                if self.ctxv("fail") or self.ctxv("env"):
                    self.nxt()
                else:
                    self.fail("expected fail | env")
                self.ex("[")
                self.TagList()
                self.ex("]")
            elif (self.ctxv("on_fail") or self.ctxv("on_env")) and self.isv("{", 1):
                self.nxt()
                self.OutcomeArmBlock()
            else:
                break

    @prod
    def CallArg(self):
        if self.at_word() and self.isv(":", 1):
            self.nxt()
            self.nxt()
        self.FaroExpr()

    @prod
    def StepTarget(self):
        if self.acc("when"):
            self.FaroExpr()
            self.ex("=>")
            self.SimpleTarget()
            while True:
                self.ex("|")
                if self.acc("else"):
                    self.ex("=>")
                    self.SimpleTarget()
                    return
                self.ex("when")
                self.FaroExpr()
                self.ex("=>")
                self.SimpleTarget()
        self.SimpleTarget()

    @prod
    def SimpleTarget(self):
        if self.isv("(", 1) and (self.ctxv("ok") or self.ctxv("err") or self.ctxv("env")):
            v = self.nxt().val
            self.ex("(")
            if v == "ok":
                if not self.isv(")"):
                    self.FaroExpr()
            else:
                self.tag()
            self.ex(")")
            return
        self.ident()

    @prod
    def OutcomeArmBlock(self):
        self.ex("{")
        while not self.isv("}"):
            self.OutcomeArm()
        self.ex("}")

    @prod
    def OutcomeArm(self):
        self.tag()
        self.ex("=>")
        self.SimpleTarget()
        self.acc(",")

    @prod
    def MacroTail(self):
        self.Path()
        self.ex("!")
        self.ident()
        self.ex("(")
        if not self.isv(")"):
            self.AttrList()
        self.ex(")")
        if self.acc("{"):
            self.rec_list(
                self.MacroBodyItem,
                lambda i: self.t[i].val == "description" or self.fp_keyed(i),
                lambda: self.isv("}"),
            )
            self.ex("}")

    @prod
    def MacroBodyItem(self):
        if self.ctxv("description") and self.isk("STR", 1):
            self.Description()
            return
        self.Word()
        if self.acc(":"):
            self.TypeExpr()
        elif self.acc("="):
            self.AttrVal()
        else:
            self.fail("expected ':' | '='")
        if self.isv(",") or self.isv(";"):
            self.nxt()

    @prod
    def Attr(self):
        if not self.isk("AT"):
            self.fail("expected AT_IDENT")
        self.nxt()
        while self.acc("::"):
            self.Word()
        if self.acc("("):
            if not self.isv(")"):
                self.AttrList()
            self.ex(")")

    @prod
    def PatternCall(self):
        self.Path()
        self.ex("(")
        if not self.isv(")"):
            self.AttrList()
        self.ex(")")

    @prod
    def AttrList(self):
        self.AttrItem()
        while self.acc(","):
            if self.isv(")") or self.isv("]") or self.isv("}"):
                break
            self.AttrItem()

    @prod
    def AttrItem(self):
        if self.at_word() and self.isv(":", 1):
            self.nxt()
            self.nxt()
            self.AttrVal()
            return
        if self.isk("IDENT") and not self.isv(":", 1):
            save = self.p
            try:
                self.FieldPath()
                if self.acc("#"):
                    self.tag()
                    if self.acc(":"):
                        self.AttrVal()
                        return
            except ParseError:
                pass
            self.p = save
        self.AttrVal()

    @prod
    def AttrVal(self):
        if self.acc("["):
            if not self.isv("]"):
                self.AttrVal()
                while self.acc(","):
                    if self.isv("]"):
                        break
                    self.AttrVal()
            self.ex("]")
            if self.acc("->"):
                if self.isk("TAG") or self.ctxv("self"):
                    self.nxt()
                else:
                    self.fail("expected TAG_LIT | self")
            elif self.acc("=>"):
                self.Path()
            return
        if self.isk("TAG") and self.isv("->", 1):
            self.nxt()
            self.nxt()
            if self.isk("TAG") or self.ctxv("self"):
                self.nxt()
            else:
                self.fail("expected TAG_LIT | self")
            return
        if self.isv("*"):
            self.WildcardSet()
            return
        if self.isv("{"):
            self.nxt()
            if not self.isv("}"):
                self.Word()
                self.ex(":")
                self.AttrVal()
                while self.acc(","):
                    if self.isv("}"):
                        break
                    self.Word()
                    self.ex(":")
                    self.AttrVal()
            self.ex("}")
            return
        if self.isk("INT") and self.isv("..", 1):
            self.nxt()
            self.nxt()
            if self.isk("INT") or self.isv("-"):
                self.SignedInt()
            return
        if self.isv("-") and self.isk("INT", 1) and self.isv("..", 2):
            self.nxt()
            self.nxt()
            self.nxt()
            if self.isk("INT") or self.isv("-"):
                self.SignedInt()
            return
        if self.acc(".."):
            self.SignedInt()
            return
        self.FaroExpr()

    @prod
    def WildcardSet(self):
        self.ex("*")
        while self.isv("-") or self.isv("+"):
            self.nxt()
            self.ex("[")
            self.PathList()
            self.ex("]")

    @prod
    def FaroExpr(self):
        self._or()
        if self.acc("implies"):
            self.FaroExpr()

    def _or(self):
        self._and()
        while self.acc("||"):
            self._and()

    def _and(self):
        self._cmp()
        while self.acc("&&"):
            self._cmp()

    def _cmp(self):
        self._add()
        if self.isk("P") and self.pk().val in CMP:
            self.nxt()
            self._add()
        elif self.ctxv("in"):
            self.nxt()
            if self.acc("["):
                self._lit()
                while self.acc(","):
                    if self.isv("]"):
                        break
                    self._lit()
                self.ex("]")
            else:
                self.RangeSpec()

    def _lit(self):
        if self.isk("TAG") or self.isk("STR"):
            self.nxt()
        else:
            self.SignedInt()

    def _add(self):
        self._mul()
        while self.isv("+") or self.isv("-"):
            self.nxt()
            self._mul()

    def _mul(self):
        self._unary()
        while self.acc("*"):
            self._unary()

    def _unary(self):
        if self.acc("!") or self.acc("-"):
            return self._unary()
        self.PrimaryExpr()

    @prod
    def PrimaryExpr(self):
        if self.pk().kind in ("INT", "DEC", "STR", "TAG") or self.isv("true") or self.isv("false") or self.isv("None"):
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
                self.fail("expected active | any_active")
            self.ex("(")
            self.Path()
            self.ex(")")
            return
        if self.acc("{"):
            self.Word()
            self.ex(":")
            self.FaroExpr()
            while self.acc(","):
                if self.isv("}"):
                    break
                self.Word()
                self.ex(":")
                self.FaroExpr()
            self.ex("}")
            return
        if self.acc("("):
            self.FaroExpr()
            self.ex(")")
            return
        if self.isk("IDENT"):
            self.Ref()
            if self.acc("("):
                if not self.isv(")"):
                    self.AttrList()
                self.ex(")")
            return
        self.fail("expected PrimaryExpr" + (" (reserved keyword cannot start Ref)" if self.isk("KW") else ""))

    @prod
    def Literal(self):
        if self.pk().kind in ("INT", "DEC", "STR", "TAG") or self.isv("true") or self.isv("false") or self.isv("None"):
            self.nxt()
            return
        self.fail("expected Literal")

    @prod
    def IdentList(self):
        self.ident()
        while self.acc(","):
            if not self.isk("IDENT"):
                break
            self.ident()

    @prod
    def PathList(self):
        self.Path()
        while self.acc(","):
            if not self.isk("IDENT"):
                break
            self.Path()

    @prod
    def TagList(self):
        self.tag()
        while self.acc(","):
            if not self.isk("TAG"):
                break
            self.tag()

    def OV_OutcomeSpecListBr(self):
        self.ex("[")
        if not self.isv("]"):
            self.OutcomeSpecList()
        self.ex("]")

    def OV_TagListBr(self):
        self.ex("[")
        if not self.isv("]"):
            self.TagList()
        self.ex("]")

    def OV_Tag(self):
        self.tag()

    def OV_Int(self):
        self._int()

    def OV_LockSpans(self):
        self.LockSpan()
        while self.acc(","):
            self.LockSpan()

    def OV_InvBody(self):
        self._inv_rest(allow_block=False)

    def OV_ColBody(self):
        self.acc(":")
        self.TypeExpr()
        if self.acc("="):
            self.Literal()
        self.ColAttrs()

    def OV_StrBody(self):
        self.ex(":")
        if not self.isk("STR"):
            self.fail("expected STR_LIT")
        self.nxt()

    def OV_TypeBody(self):
        self.ex("=")
        self.TypeExpr()

    def OV_SpecFnBody(self):
        self.ex("(")
        if not self.isv(")"):
            self.ParamList()
        self.ex(")")
        self.ex("->")
        self.TypeExpr()

    def OV_AttrBody(self):
        self.ex("(")
        self.AttrList()
        self.ex(")")

    def OV_CounterBody(self):
        self.ex(":")
        self.TypeExpr()
        self.ex("=")
        self.SignedInt()


def try_full(toks, fn):
    p = Parser(toks)
    try:
        getattr(p, fn)()
        p.eof()
        return p.errors[0] if p.errors else None
    except ParseError as e:
        return e


OPVALUE_UNION = [
    "Param", "TypeExpr", "OV_OutcomeSpecListBr", "OutcomeSpec", "OV_TagListBr", "OV_Tag",
    "OutcomeArmBlock", "VariantOblBlock", "OV_LockSpans", "StepTarget", "EffectList",
    "AtomicSpec", "AttrList", "PathList", "AttrVal",
]
INLINE_BY_KIND = {
    "column": "OV_ColBody", "assumption": "OV_StrBody", "type": "OV_TypeBody",
    "spec_fn": "OV_SpecFnBody", "datastore": "OV_AttrBody", "lock": "OV_AttrBody",
    "obligation": "OV_AttrBody", "source": "OV_AttrBody", "invariant": "OV_InvBody",
    "counter": "OV_CounterBody", "transition": "TransitionRule", "port": "PortDeclTail",
    "step": "StepDeclTail",
}
OPKINDS = set(INLINE_BY_KIND) | {"schema", "component", "machine", "flow"}


def dispatch(segs, op):
    f = segs[-1]
    if len(segs) >= 2 and segs[-2] == "in_map":
        return ["FaroExpr"]
    tbl = {
        "description": {"=": "raw"},
        "in": {"+=": ["Param"], "-=": ["Word"]},
        "out": {"=": ["TypeExpr"]},
        "fails": {"=": ["OV_OutcomeSpecListBr"], "+=": ["OutcomeSpec"], "-=": ["OutcomeSpec"]},
        "env": {"=": ["OV_TagListBr"], "+=": ["OV_Tag"], "-=": ["OV_Tag"]},
        "effects": {o: ["EffectList"] for o in ("=", "+=", "-=")},
        "atomic": {o: ["AtomicSpec"] for o in ("=", "+=", "-=")},
        "requires": {"=": ["FaroExpr"]},
        "ok_when": {"=": ["FaroExpr"]},
        "ensures_ok": {"=": ["FaroExpr"]},
        "creates_on_ok": {o: ["PathList", "WildcardSet", "Path"] for o in ("=", "+=", "-=")},
        "discharges_on_ok": {o: ["PathList", "WildcardSet", "Path"] for o in ("=", "+=", "-=")},
        "discharges_if_active_on_ok": {o: ["PathList", "WildcardSet", "Path"] for o in ("=", "+=", "-=")},
        "assumes": {o: ["PathList", "WildcardSet", "Path"] for o in ("=", "+=", "-=")},
        "creates_on_fail": {o: ["VariantOblBlock"] for o in ("=", "+=", "-=")},
        "creates_on_env": {o: ["VariantOblBlock"] for o in ("=", "+=", "-=")},
        "discharges_on_fail": {o: ["VariantOblBlock"] for o in ("=", "+=", "-=")},
        "invokes": {"=": ["Ref"]},
        "next": {"=": ["StepTarget"]},
        "retry": {"=": ["AttrList"]},
        "on_fail": {o: ["OutcomeArmBlock"] for o in ("=", "+=", "-=")},
        "on_env": {o: ["OutcomeArmBlock"] for o in ("=", "+=", "-=")},
        "hold_locks": {o: ["OV_LockSpans"] for o in ("=", "+=", "-=")},
        "enforces": {o: ["PathList", "WildcardSet"] for o in ("=", "+=", "-=")},
        "max_actors": {o: ["OV_Int"] for o in ("=", "+=", "-=")},
        "instances": {"=": ["OV_Int"]},
        "initial": {"=": ["OV_Tag"]},
        "absent": {"=": ["OV_Tag"]},
    }
    if f not in tbl:
        return None
    return tbl[f].get(op, "badop")


def parse_opline(line):
    fails, notes = [], []
    toks = lex(line)
    v = toks[0].val
    body = toks[1:]
    if v == "del":
        e = try_full(body, "Ref")
        return ([] if e is None else [("del Ref", f"{e.msg} at {e.tok!r}")]), notes
    if v == "set":
        p = Parser(body)
        try:
            segs, _ = p.Ref()
        except ParseError as e:
            return [("set Ref", f"{e.msg} at {e.tok!r}")], notes
        if len(segs) < 2:
            return [("set Ref has no .OpField", "")], notes
        op = p.pk().val
        if op not in ("=", "+=", "-="):
            return [("set: expected = | += | -=", f"at {p.pk()!r}")], notes
        p.nxt()
        val = p.t[p.p:]
        prods = dispatch(segs, op)
        if prods == "raw":
            return fails, notes
        if prods == "badop":
            fails.append(("op not allowed for OpField", f".{segs[-1]} {op}"))
            prods = None
        union_ok = [n for n in OPVALUE_UNION if try_full(val, n) is None]
        if prods is None:
            if union_ok:
                notes.append(("OpField accepted by OpValue union", f".{segs[-1]} via {union_ok[0]}"))
            else:
                e = try_full(val, "AttrVal")
                fails.append(("OpField/OpValue rejected", f".{segs[-1]} {op}: {e.msg} at {e.tok!r}"))
            return fails, notes
        tbl_ok = [n for n in prods if try_full(val, n) is None]
        if not tbl_ok:
            e = try_full(val, prods[0])
            fails.append(("OpValue rejected", f".{segs[-1]} {op} wants {prods[0]}: {e.msg} at {e.tok!r}"))
        return fails, notes
    if v == "add":
        if body[0].kind in ("IDENT", "KW") and body[0].val in OPKINDS and body[1].val not in ("::", "!"):
            kind = body[0].val
            p = Parser(body[1:])
            try:
                p.Ref()
                if p.ctxv("like"):
                    p.nxt()
                    p.Ref()
            except ParseError as e:
                return [("add Ref", f"{e.msg} at {e.tok!r}")], notes
            if p.isk("EOF"):
                return fails, notes
            fn = INLINE_BY_KIND.get(kind)
            if fn is None:
                return [("OpInlineBody: no alternative for kind", kind)], notes
            e = try_full(p.t[p.p:], fn)
            if e:
                fails.append(("OpInlineBody rejected", f"{kind} wants {fn}: {e.msg} at {e.tok!r}"))
            return fails, notes
        p = Parser(body)
        try:
            p.Path()
            p.ex("!")
            p.Ref()
            p.ex("(")
            if not p.isv(")"):
                p.AttrList()
            p.ex(")")
            p.eof()
            return fails, notes
        except ParseError as e:
            return [("add macro / OpKind", f"{e.msg} at {e.tok!r}")], notes
    return [("unknown op verb", v)], notes


def parse_file_src(body):
    lexerrs = []
    toks = lex(body, lexerrs)
    p = Parser(toks)
    try:
        if toks[0].val in ("namespace", "faro"):
            p.File()
        else:
            p.rec_list(p.TopEntry, p.fp_item, lambda: False, count_items=True)
    except ParseError as e:
        p.errors.append(e)
    return p.items_ok, p.items_total, lexerrs, p.errors


def faro_blocks(path):
    lines = open(path, encoding="utf-8").read().split("\n")
    out, heading, i = [], "", 0
    while i < len(lines):
        line = lines[i]
        if line.startswith("#"):
            heading = line.strip("# ").strip()[:60]
        if line.strip() == "```faro":
            ind = len(line) - len(line.lstrip())
            j = i + 1
            while lines[j].strip() != "```":
                j += 1
            body = "\n".join(x[ind:] if x[:ind].strip() == "" else x for x in lines[i + 1 : j])
            out.append((heading, i + 2, body))
            i = j
        i += 1
    return out


def json_blocks(path, heading_rx=None):
    lines = open(path, encoding="utf-8").read().split("\n")
    res, i, active = [], 0, heading_rx is None
    while i < len(lines):
        if heading_rx and lines[i].startswith("#"):
            active = bool(re.search(heading_rx, lines[i])) or (active and lines[i].startswith("####"))
        if lines[i].strip() == "```json" and active:
            j = i + 1
            while lines[j].strip() != "```":
                j += 1
            res.append((i + 2, "\n".join(lines[i + 1 : j])))
            i = j
        i += 1
    return res


def main():
    args = sys.argv[1:]
    if "--files" in args:
        idx = args.index("--files")
        files = args[idx + 1 :]
        tot_ok = tot = tot_err = 0
        for path in files:
            body = open(path, encoding="utf-8").read()
            ok, total, lexerrs, perrs = parse_file_src(body)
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
    d01 = os.path.join(repo, "docs/lang/01-faro-language-spec.md")
    d02 = os.path.join(repo, "docs/lang/02-multi-domain-validation.md")
    blocks = [("01", *b) for b in faro_blocks(d01)] + [("02", *b) for b in faro_blocks(d02)]
    tot_ok = tot = tot_err = 0
    for doc, head, off, body in blocks:
        ok, total, lexerrs, perrs = parse_file_src(body)
        errs = len(lexerrs) + len(perrs)
        tot_ok += ok
        tot += total
        tot_err += errs
        print(f"{doc}:{off:<5} {head[:46]:<46} items {ok}/{total} ok, errors {errs}")
    ops = []
    for off, txt in json_blocks(d02, heading_rx=r"6\.2"):
        j = json.loads(txt)
        for o in j.get("shared", []):
            ops.append((f"02:{off}:shared", o))
        for vn, lst in j.get("variants", {}).items():
            for o in lst:
                ops.append((f"02:{off}:{vn}", o))
    op_ok = 0
    for where, o in ops:
        f, _ = parse_opline(o)
        if not f:
            op_ok += 1
        else:
            tot_err += len(f)
            print(f"FAIL {where}: {o} -> {f}")
    print(f"DOCS TOTAL: {tot_ok}/{tot} items ok, {op_ok}/{len(ops)} op-lines ok, {tot_err} errors")
    sys.exit(1 if tot_err else 0)


if __name__ == "__main__":
    main()

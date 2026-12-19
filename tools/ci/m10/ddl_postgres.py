"""Supplemental shipping DDL evidence. Only reviewed catalogs and SQL run here."""
import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from materialize import ROOT, digest, regular_bytes, require
from portable import DOCKER, checked_executable, environment, sources
from postgres import SERVER

MANIFEST = b'[catalog]\nname = "fixture"\nfaro = "0.2"\nroot = ".faro"\n\n[libs]\nstd = "0.2"\n'
PATH = ".faro/out/target-a-559aead0.sql"
P = "a" * 63
X, Y = P + "x", P + "y"
LEFT, RIGHT = "l" * 63, "r" * 63
A, B = "$" + "a" * 53 + "_2e41c418", "$" + "a" * 53 + "_d296f001"
L, R = "$" + "l" * 53 + "_", "$" + "r" * 53 + "_"
I, SELF, L1, L2 = L + "2b63ebf2", L + "741f6f29", L + "67b16d01", L + "70bac2bc"
J, R1, R2, F = R + "5f46c144", R + "3c762880", R + "50ad765a", R + "1d75787a"
FK = "fk_" + "a" * 51 + "_ac74c7fc"
ID = '  "id" BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY'
TXT = "UNKNOWN(unsupported_ddl_default): A::db.t.txt omitted string default containing NUL"
ZZZ = TXT.replace(".txt ", ".zzz ")
CYCLE = ("VIOLATED(E_SCHEMA_FK_CYCLE): a.faro non-null non-deferrable "
         "foreign-key cycle detected: A::db.t -> A::db.t")
DISPLAY = {TXT: "UNKNOWN(unsupported_ddl_default): A::db.t.txt...",
           ZZZ: "UNKNOWN(unsupported_ddl_default): A::db.t.zzz...",
           CYCLE: "VIOLATED(E_SCHEMA_FK_CYCLE): a.faro non-null..."}
# Exact semantic digests of the pre-correction catalogs.
BASE = {
    "example": "436cea57bcf55bb748645a9c066714c077f12e13d711ff18e3a6fe7c57e57d89",
    "columns": "05d18acf88e10efae2c38f8589d366695fa670dd1b9d19759b386d17e151c554",
    "tables": "2aa268cc9318e8a96cc2e0892634603610f466f0ce87c846d377f67d6c926e2e",
    "column": "a6ec73baa2f5321c57bcb600d7701068ceaf0a82c109f6ee17d1816550d7f270",
    "table": "987b67b50f48187b4ed460243ebcc3b21da5cb7061b9f62c1d4732251db82ec1",
    "aggregate": "fabb8a48f4de10f6fbb17209ace62a4e2289899ae218f3b0bca4205d44ce1fd5",
}


@dataclass(frozen=True)
class Case:
    schemas: str
    body: str
    reasons: tuple = ()
    count: int = 1

    def inputs(self):
        source = "faro 0.2\nnamespace A\npub datastore db: relational {\n" + self.schemas + "}\n"
        return {"faro.toml": MANIFEST, ".faro/a.faro": source.encode()}

    def expected(self, semantic):
        header = ("-- FARO PostgreSQL DDL v0.2\n-- catalog: fixture\n-- subject: A\n-- approved: true\n"
                  f"-- digest: {semantic}\n-- complete: {str(not self.reasons).lower()}\n")
        return (header + "".join(f"-- UNKNOWN: {r}\n" for r in sorted(self.reasons)) + self.body).encode()


def schema(fields, name="t"):
    return ('  pub schema ' + name + ' {\n    [pk, auto_increment] id: Int(1..)\n'
            + "".join("    " + field + "\n" for field in fields) + "  }\n")


def block(fields, logical="t", physical="t"):
    return (f'\n-- schema: A::db.{logical} (datastore: A::db)\nCREATE TABLE "{physical}" (\n'
            + ",\n".join([ID, *fields]) + "\n);\n")


def text_column(name, default=""):
    return (f'  "{name}" TEXT NOT NULL{default} CHECK (char_length("{name}") >= 1 '
            f'AND char_length("{name}") <= 12)')


def fixtures():
    def text(name):
        return f'{name}: Text(1..12, codepoints) = "O\'Brien"'

    def sql(name):
        return text_column(name, " DEFAULT 'O''Brien'")

    one = [text("txt")]
    rows = [sql("txt")]
    nul = ['txt: Text(1..12, codepoints) = "a\0b"']
    pair = nul + ['zzz: Text(1..12, codepoints) = "a\0b"']
    columns = [text_column("txt"), text_column("zzz")]
    return {
        "example": Case(schema(one), block(rows)),
        "column": Case(schema([text(X)]), block([sql(A)])),
        "table": Case(schema(one, X), block(rows, X, A)),
        "columns": Case(schema([text(X), text(Y)]), block([sql(A), sql(B)])),
        "tables": Case(schema(one, X) + schema(one, Y), block(rows, X, A) + block(rows, Y, B), count=2),
        "aggregate": Case(schema(['items: List<Bool> = "[]"']),
                          "-- CAVEAT: A::db.t.items: JSONB column does not enforce nested/length constraints in SQL\n"
                          + block(['  "items" JSONB NOT NULL DEFAULT \'[]\''])),
        "nul": Case(schema(nul), block(columns[:1]), (TXT,)),
        "mixed": Case(schema(nul + ["flag: Bool = true"]),
                      block(columns[:1] + ['  "flag" BOOLEAN NOT NULL DEFAULT TRUE']), (TXT,)),
        "pair": Case(schema(pair), block(columns), (TXT, ZZZ)),
        "cycle": Case(schema(pair + ["parent: Fk<db.t(id)>"]),
                      block(columns + ['  "parent" BIGINT NOT NULL REFERENCES "t" ("id")']), (CYCLE, TXT, ZZZ)),
        "literals": literals(),
        "joined": joined(),
    }


# Authored initializer, expected SQL literal and stored bytes are independent.
VALUES = [
    ('""', "''", b""),
    ('"O\'Brien"', "'O''Brien'", b"O'Brien"),
    (r'"a\"b"', """'a"b'""", b'a"b'),
    ('"\\\\\'"', r"E'\\'''", b"\\'"),
    (r'"\n\r\t"', r"E'\n\r\t'", b"\n\r\t"),
    ('"""  first\nsecond  """', r"E'  first\nsecond  '", b"  first\nsecond  "),
    (r'"""\n"""', r"E'\\n'", b"\\n"),
    (r'"\q"', r"E'\\q'", b"\\q"),
    ('"\x017\x7f"', r"E'\0017\177'", b"\x017\x7f"),
    ('"naïve"', "'naïve'", b"na\xc3\xafve"),
    ('"\'); DROP TABLE t; --"', "'''); DROP TABLE t; --'", b"'); DROP TABLE t; --"),
    (r'"\0"', r"E'\\0'", b"\\0"),
]


def literals():
    fields = [f"v{i}: Text(0.., codepoints) = {v}" for i, (v, _, _) in enumerate(VALUES)]
    rows = [f'  "v{i}" TEXT NOT NULL DEFAULT {v} CHECK (char_length("v{i}") >= 0)'
            for i, (_, v, _) in enumerate(VALUES)]
    return Case(schema(fields), block(rows))


def joined():
    return Case(f"""  pub schema {X} {{
    [pk, auto_increment] {LEFT}i: Int(1..)
    {LEFT}s: Fk<db.{X}({LEFT}i)>?
    {LEFT}a: Int(1..99)
    {LEFT}b: Int(1..99)
    {LEFT}: Bool = true
    [deferrable] fk({LEFT}b,{LEFT}a) -> db.{Y}({RIGHT}b,{RIGHT}a)
  }}
  pub schema {Y} {{
    [pk, auto_increment] {RIGHT}i: Int(1..)
    {RIGHT}a: Int(1..99)
    {RIGHT}b: Int(1..99)
    unique({RIGHT}b,{RIGHT}a)
    {RIGHT}f: Fk<db.{X}({LEFT}i)>
  }}
""", f"""
-- schema: A::db.{X} (datastore: A::db)
CREATE TABLE "{A}" (
  "{I}" BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  "{SELF}" BIGINT REFERENCES "{A}" ("{I}"),
  "{L1}" BIGINT NOT NULL CHECK ("{L1}" >= 1 AND "{L1}" <= 99),
  "{L2}" BIGINT NOT NULL CHECK ("{L2}" >= 1 AND "{L2}" <= 99),
  "{LEFT}" BOOLEAN NOT NULL DEFAULT TRUE
);

-- schema: A::db.{Y} (datastore: A::db)
CREATE TABLE "{B}" (
  "{J}" BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  "{R1}" BIGINT NOT NULL CHECK ("{R1}" >= 1 AND "{R1}" <= 99),
  "{R2}" BIGINT NOT NULL CHECK ("{R2}" >= 1 AND "{R2}" <= 99),
  "{F}" BIGINT NOT NULL REFERENCES "{A}" ("{I}"),
  UNIQUE ("{R2}", "{R1}")
);

-- Deferred cyclic foreign keys
ALTER TABLE "{A}" ADD CONSTRAINT "{FK}" FOREIGN KEY ("{L2}", "{L1}") REFERENCES "{B}" ("{R2}", "{R1}") DEFERRABLE INITIALLY DEFERRED;
""", count=2)


def compact(value):
    return json.dumps(value, separators=(",", ":")).encode()


@dataclass(frozen=True)
class Tool:
    executable: Path
    sha: str
    feature: str
    solver: str

    def capture(self, argv, *, cwd, stdin, expected_exit, evidence):
        """Keep even an unexpected nonzero exit and its untrimmed streams."""
        evidence.mkdir(parents=True)
        args = [self.executable, *argv]

        def authenticate():
            require(self.executable.resolve(strict=True) == self.executable and
                    digest(regular_bytes(self.executable)) == self.sha, str(self.executable))

        authenticate()
        result = subprocess.run(args, cwd=cwd, input=stdin, capture_output=True)
        meta = dict(argv=list(map(str, args)), cwd=str(cwd), feature=self.feature, solver=self.solver,
                    executable_sha256=self.sha, status=result.returncode, expected=expected_exit)
        for key, value in dict(stdin=stdin, stdout=result.stdout, stderr=result.stderr, meta=compact(meta)).items():
            (evidence / key).write_bytes(value)
            require(regular_bytes(evidence / key) == value, f"capture {evidence}/{key}")
        authenticate()
        require(result.returncode == expected_exit, f"unexpected status {result.returncode} in {evidence}")
        return result


def expected_summary(case, semantic, sql, render, minimum):
    """The reviewed packet caps fit exactly these previously clipped reasons."""
    reasons = case.reasons
    visible = reasons[:1] if minimum or render == "line" else reasons
    dropped = len(reasons) - len(visible)
    shown = [DISPLAY[r] for r in visible]
    sha = digest(sql)[:7]
    if render == "line":
        tokens = 66 if CYCLE in visible else 68 if visible else 48
        flag = " complete=false" if reasons else ""
        note = f"unk {shown[0]}\n" if shown else ""
        return (f"FARO packet dom=fixture A approved digest={semantic[:7]} tok={tokens}/100 "
                f"bind=0/0 code_sync=unverified{flag} truncated={dropped}\n"
                f"artifact ddl path={PATH} digest={sha} count={case.count}\n{note}").encode()
    tokens = (131, 149, 168, 185)[len(shown)] if not minimum or CYCLE not in visible else 147
    hdr = dict(dom="fixture", subject="A", approved=True, digest=semantic[:7],
               tok=[tokens, 160 if minimum else 200], bind=[0, 0], code_sync="unverified",
               complete=not reasons, truncated=dropped)
    artifact = dict(format="ddl", path=PATH, digest=sha, count=case.count)
    return compact(dict(hdr=hdr, artifact=artifact, unknowns=shown))


def packet(tool, folder, key, case):
    """Create a fresh disk catalog for each individual transport invocation."""
    def run(tag, cmd, args, expected_exit, stdin=b"", expected_sql=None):
        base = folder / tag
        root = base / "catalog"
        (root / ".faro").mkdir(parents=True)
        files = case.inputs()
        for name, value in files.items():
            (root / name).write_bytes(value)
        result = tool.capture([cmd, root, *args], cwd=ROOT, stdin=stdin, expected_exit=expected_exit,
                              evidence=base / "capture")
        if expected_sql is not None:
            files[PATH] = expected_sql
        actual = {str(f.relative_to(root)): regular_bytes(f) for f in root.rglob("*")
                  if not f.is_dir() or f.is_symlink()}
        inventory = {name: digest(value) for name, value in sorted(actual.items())}
        (base / "inventory.json").write_bytes(compact(inventory))
        expected_error = (b"a.faro:1:1: error[E_SCHEMA_FK_CYCLE]: non-null non-deferrable "
                          b"foreign-key cycle detected: A::db.t -> A::db.t\n") if cycle and cmd == "prove" else b""
        require(actual == files and result.stderr == expected_error, f"script, inventory or stderr {base}")
        return result.stdout, actual.get(PATH)

    cycle = CYCLE in case.reasons
    proof = json.loads(run("prove", "prove", ["--format", "json"], int(cycle))[0])
    errors = [dict(code="E_SCHEMA_FK_CYCLE", file="a.faro", severity="error",
                   message=CYCLE.split("a.faro ")[1])] if cycle else []
    require(proof["ok"] == (not cycle) and proof["diagnostics"] == errors, f"static checks {folder}")
    semantic = proof["semantic_digest"]
    require(re.fullmatch("[0-9a-f]{64}", semantic) and
            (key not in BASE or BASE[key] == semantic), f"semantic digest {folder}")
    sql = case.expected(semantic)
    require(b"\0" not in sql, f"NUL in SQL {folder}")
    variants = [("line", False), ("json", False)]
    if case.reasons:
        variants.append(("json", True))
    for render, minimum in variants:
        tag = render + ("-160" if minimum else "")
        args = ["--target", "A", "--kind", "ddl", "--format", render]
        params = dict(target="A", format="ddl", render=render)
        if minimum:
            args += ["--max-tokens", "160"]
            params["max_tokens"] = 160
        request = dict(jsonrpc="2.0", id=1, method="tools/call",
                       params=dict(name="faro_packet", arguments=params))
        cli, artifact = run(tag + "-cli", "packet", args, int(bool(case.reasons)), expected_sql=sql)
        mcp, _ = run(tag + "-mcp", "mcp", [], 0, compact(request) + b"\n", sql)
        expected = expected_summary(case, semantic, sql, render, minimum)
        envelope = dict(id=1, jsonrpc="2.0", result=dict(content=[dict(text=expected.decode(), type="text")]))
        require(mcp == compact(envelope) + b"\n" and cli == expected + (b"\n" if render == "json" else b""),
                f"summary {folder}/{tag}")
    return artifact


def packets(out, cases):
    result = {}
    for feature in ["default", "unified"]:
        target = out / feature
        with environment():
            cargo = Path(shutil.which("cargo")).resolve(strict=True)
            args = ["build", "--locked", "--offline", "--bin", "faro", "--target-dir", target]
            if feature == "unified":
                args += ["--features", "faro_engine/m9-stage"]
            Tool(cargo, digest(regular_bytes(cargo)), feature, "live").capture(
                args, cwd=ROOT, stdin=b"", expected_exit=0, evidence=target / "build")
        binary = target / "debug/faro"
        sha = digest(regular_bytes(binary))
        for absent in (False, True):
            solver = "absent" if absent else "live"
            tool = Tool(binary, sha, feature, solver)
            with environment(absent=absent):
                version = tool.capture(["--version"], cwd=ROOT, stdin=b"", expected_exit=0,
                                       evidence=target / solver / "version")
                require(not version.stderr and version.stdout == b"faro 0.2.0 (faro language 0.2)\n",
                        f"binary version {feature}/{solver}")
                for key, case in cases.items():
                    sql = packet(tool, target / solver / key, key, case)
                    require(result.setdefault(key, sql) == sql, f"artifact drift {key}")
            print(feature, solver, "verified", len(cases), "catalogs", flush=True)
    return result


def joined_checks():
    """Compare catalog identities and actual exception targets, including key order."""
    tables = {A: [I, SELF, L1, L2, LEFT], B: [J, R1, R2, F]}
    expected = []
    for table, names in tables.items():
        for pos, name in enumerate(names, 1):
            kind = "boolean" if name == LEFT else "bigint"
            expected.append(f"{table}|{pos}|{name}|{kind}")
    expected.extend([
        f"{A}|c|3|||f|f", f"{A}|c|4|||f|f",
        f"{A}|f|2|{A}|1|f|f", f"{A}|f|4,3|{B}|3,2|t|t", f"{A}|p|1|||f|f",
        f"{B}|c|2|||f|f", f"{B}|c|3|||f|f", f"{B}|f|4|{A}|1|f|f",
        f"{B}|p|1|||f|f", f"{B}|u|3,2|||f|f",
        "2|2|3|7|7", "1||11|12|t", "1|11|12|1",
    ])
    sql = f"""
SELECT t.relname, a.attnum, a.attname, a.atttypid::regtype
FROM pg_class t JOIN pg_attribute a ON a.attrelid=t.oid
WHERE t.relnamespace='public'::regnamespace AND t.relkind='r' AND a.attnum>0 AND NOT a.attisdropped
ORDER BY t.relname, a.attnum;
SELECT t.relname, c.contype, array_to_string(c.conkey, ','), r.relname,
       array_to_string(c.confkey, ','), c.condeferrable, c.condeferred
FROM pg_constraint c JOIN pg_class t ON t.oid=c.conrelid AND t.relnamespace=c.connamespace
LEFT JOIN pg_class r ON r.oid=c.confrelid AND r.relnamespace=t.relnamespace
WHERE c.connamespace='public'::regnamespace ORDER BY t.relname, c.contype, c.conkey;
WITH objects AS (
  SELECT oid, relkind FROM pg_class WHERE relnamespace='public'::regnamespace AND relkind='r'
  UNION ALL
  SELECT oid, relkind FROM pg_class WHERE relnamespace='public'::regnamespace AND oid IN (
    pg_get_serial_sequence('public."{A}"','{I}')::regclass,
    pg_get_serial_sequence('public."{B}"','{J}')::regclass)
  UNION ALL
  SELECT i.oid,i.relkind FROM pg_constraint c JOIN pg_class i ON i.oid=c.conindid
    WHERE c.connamespace='public'::regnamespace AND i.relnamespace=c.connamespace AND c.contype IN ('p','u')
)
SELECT count(*) FILTER (WHERE relkind='r'),count(*) FILTER (WHERE relkind='S'),
       count(*) FILTER (WHERE relkind='i'),count(DISTINCT oid),
       (SELECT count(*) FROM pg_class WHERE relnamespace='public'::regnamespace) FROM objects;
INSERT INTO "{A}" ("{L1}","{L2}") VALUES (11,12) RETURNING "{I}","{SELF}","{L1}","{L2}","{LEFT}";
INSERT INTO "{B}" ("{R1}","{R2}","{F}") SELECT 11,12,"{I}" FROM "{A}"
    RETURNING "{J}","{R1}","{R2}","{F}";
SET CONSTRAINTS ALL IMMEDIATE;
"""
    # Successful inserts stay visible. A rejected tuple gets its own subtransaction.
    y = f'INSERT INTO "{B}" ("{R1}","{R2}","{F}") VALUES '
    x = f'INSERT INTO "{A}" ("{L1}","{L2}") VALUES '
    for kind, table, keys, bad, good, state in [
        ("u", B, "3,2", y + "(11,12,1)", y + "(13,14,1)", "23505"),
        ("c", B, "2", y + "(0,16,1)", y + "(15,16,1)", "23514"),
        ("f", A, "4,3", x + "(17,18)", x + "(13,14)", "23503"),
    ]:
        deferred = "SET CONSTRAINTS ALL DEFERRED;" if kind == "f" else ""
        label = f"AND c.conname='{FK}'" if kind == "f" else ""
        sql += f"""
DO $probe$
DECLARE wanted text; hit text; rel text; ns text; code text;
BEGIN
  SELECT c.conname INTO STRICT wanted FROM pg_constraint c
    JOIN pg_class t ON c.conrelid=t.oid AND t.relnamespace=c.connamespace
    WHERE t.relname='{table}' AND c.connamespace='public'::regnamespace
      AND c.contype='{kind}' AND c.conkey=ARRAY[{keys}]::smallint[] {label};
  {deferred}
  BEGIN
    {bad};
    SET CONSTRAINTS ALL IMMEDIATE;
    RAISE EXCEPTION 'missing {state}';
  EXCEPTION WHEN SQLSTATE '{state}' THEN
    GET STACKED DIAGNOSTICS hit=CONSTRAINT_NAME, rel=TABLE_NAME, ns=SCHEMA_NAME, code=RETURNED_SQLSTATE;
    IF (hit,rel,ns,code) IS DISTINCT FROM (wanted,'{table}','public','{state}') THEN
      RAISE EXCEPTION 'unexpected constraint % % % %',hit,rel,ns,code;
    END IF;
  END;
  {deferred}
  BEGIN
    {good};
    SET CONSTRAINTS ALL IMMEDIATE;
    code := '00000';
  EXCEPTION WHEN OTHERS THEN
    GET STACKED DIAGNOSTICS code=RETURNED_SQLSTATE;
  END;
  IF code <> '00000' THEN RAISE EXCEPTION 'valid control failed: %',code; END IF;
END $probe$;
SELECT '{state}|00000';
"""
        expected.append(state + "|00000")
    sql += f"""
SELECT "{L1}","{L2}","{SELF}" IS NULL,"{LEFT}" FROM "{A}" ORDER BY "{I}";
SELECT "{R1}","{R2}","{F}" FROM "{B}" ORDER BY "{J}";
"""
    return sql, expected + ["11|12|t|t", "13|14|t|t", "11|12|1", "13|14|1", "15|16|1"]


def checks():
    values = ",".join(f"encode(convert_to(v{i},'UTF8'),'hex')" for i in range(len(VALUES)))
    hexes = "|".join(value.hex() for _, _, value in VALUES)
    read = "INSERT INTO t DEFAULT VALUES RETURNING txt,char_length(txt),encode(convert_to(txt,'UTF8'),'hex');"
    result = {
        "example": (read, ["O'Brien|7|4f27427269656e"]),
        "table": ("SELECT relname FROM pg_class WHERE relnamespace='public'::regnamespace AND relkind='r';", [A]),
        "column": ("SELECT attname FROM pg_attribute WHERE attrelid='public.t'::regclass AND attnum=2;", [A]),
        "columns": (f'INSERT INTO t ("{A}","{B}") VALUES (\'one\',\'two\') RETURNING "{A}","{B}";', ["one|two"]),
        "tables": (f"""INSERT INTO "{A}" (txt) VALUES ('one');
INSERT INTO "{B}" (txt) VALUES ('two');
SELECT a.txt,b.txt FROM "{A}" a CROSS JOIN "{B}" b;""", ["one|two"]),
        "aggregate": ("INSERT INTO t DEFAULT VALUES RETURNING jsonb_typeof(items),items::text;", ["array|[]"]),
        "literals": (f"INSERT INTO t DEFAULT VALUES RETURNING {values};", [hexes]),
        "mixed": ("""SELECT attname FROM pg_attribute a JOIN pg_attrdef d
    ON d.adrelid=a.attrelid AND d.adnum=a.attnum WHERE a.attrelid='public.t'::regclass;
INSERT INTO t (txt) VALUES ('ok') RETURNING id,txt,flag;""", ["flag", "1|ok|t"]),
        "joined": joined_checks(),
    }
    for key in ["nul", "pair", "cycle"]:
        # IDENTITY is backed by a sequence, not a pg_attrdef entry.
        query = """SELECT a.attname,a.attidentity,d.oid IS NOT NULL FROM pg_attribute a
LEFT JOIN pg_attrdef d ON d.adrelid=a.attrelid AND d.adnum=a.attnum
WHERE a.attrelid='public.t'::regclass AND a.attnum>0 ORDER BY a.attnum;"""
        rows = ["id|a|f", "txt||f"]
        if key != "nul":
            rows.append("zzz||f")
        if key == "cycle":
            rows.append("parent||f")
        result[key] = (query, rows)
    return result


def database(tool, pins, out, artifacts):
    image = pins["postgres"]
    require(re.fullmatch("postgres@sha256:[0-9a-f]{64}", image), "image digest")
    args = ["run", "--platform", "linux/amd64", "--rm", "-i", "--network", "none", "--pull", "never",
            "--tmpfs", "/var/lib/postgresql/data:rw,mode=1777", "--user", "postgres",
            "--entrypoint", "/bin/bash", image, "-ceu", SERVER, "m10", pins["postgres_version"]]
    probes = checks()
    require(artifacts.keys() == probes.keys() and len(set(artifacts.values())) == len(probes), "SQL cases")
    for setting in ["on", "off"]:
        script = bytearray()
        expected = []
        for key, (sql, rows) in probes.items():
            script.extend(f"""BEGIN;
SET LOCAL standard_conforming_strings={setting};
SET LOCAL client_min_messages=notice;
SELECT '{key}',current_setting('server_version_num'),current_user,inet_server_addr() IS NULL,
       current_setting('server_encoding'),current_setting('max_identifier_length'),
       current_setting('standard_conforming_strings');
""".encode())
            script.extend(artifacts[key])
            script.extend((sql + "\nROLLBACK;\n").encode())
            expected.extend([f"{key}|160016|postgres|t|UTF8|63|{setting}", *rows])
        evidence = out / "server" / setting
        result = tool.capture(args, cwd=ROOT, stdin=bytes(script), expected_exit=0, evidence=evidence)
        want = ("\n".join(expected) + "\n").encode()
        (evidence / "expected").write_bytes(want)
        require(not result.stderr and result.stdout == want, f"server results {evidence}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--require-pinned", action="store_true", required=True)
    parser.parse_args()
    temp = Path(tempfile.gettempdir()).resolve()
    require(not temp.is_relative_to(ROOT.parent) and ".m9" not in temp.parts, "temp location")
    out = Path(tempfile.mkdtemp(prefix="m10-ddl-postgres-", dir=temp))
    print("M10 shipping PostgreSQL evidence", out, flush=True)
    docker = checked_executable("docker", DOCKER)
    with environment() as pins:
        sources()
    artifacts = packets(out, fixtures())
    database(Tool(docker, DOCKER, "both", "both"), pins, out, artifacts)
    require(checked_executable("docker", DOCKER) == docker, "Docker drift")
    with environment():
        sources()
    print("Verified", 2 * len(artifacts), "shipping DDL transactions")


if __name__ == "__main__":
    main()

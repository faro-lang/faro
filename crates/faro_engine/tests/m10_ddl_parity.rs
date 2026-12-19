//! Whole-script shipping characterizations frozen before renderer extraction.
use faro_engine::{catalog::Catalog, query::packet::build_postgres_ddl_for_catalog};

fn check(inputs: &[(&str, &str)], ns: Option<&str>, count: usize, unknowns: &[&str], body: &str) {
    let catalog = Catalog::from_sources("fixture", inputs);
    let result = build_postgres_ddl_for_catalog(&catalog, ns);
    assert_eq!(result.table_count, count);
    assert_eq!(result.extra_unknowns, unknowns);
    let header = if count == 0 {
        String::new()
    } else {
        format!(
            "-- FARO PostgreSQL DDL v0.2\n-- catalog: fixture\n-- subject: {}\n-- approved: true\n-- digest: {}\n-- complete: {}\n",
            ns.unwrap_or("fixture"),
            catalog.semantic_digest(),
            unknowns.is_empty()
        )
    };
    assert_eq!(result.sql, header + body);
}

#[test]
fn scalar_defaults_and_checks() {
    check(
        &[(
            "a.faro",
            r#"faro 0.2
namespace A
type Code = distinct Text(1..1_2, codepoints)
datastore db: relational {
 schema t {
 [pk, auto_increment] id: Int(1..12)
 n: Int(-1_0..9223372036854775808) = 1_0
 txt: Code = "O'Brien"
 flag: Bool = false
 b: Bytes(1..2)
 t: Text(0..3, bytes)
 amount: Decimal(1_2, 2, rounding: half_even) = 1.25
 state: Enum['Ready','Done'] = 'Ready'
 created: Instant(us)?
 optional: Option<Int> = None
 required: Bool = None
 }
}
"#,
        )],
        None,
        1,
        &[],
        r#"-- CAVEAT: A::db.t.required: omitted DEFAULT NULL on NOT NULL column

-- schema: A::db.t (datastore: A::db)
CREATE TABLE "t" (
  "id" BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY CHECK ("id" <= 12),
  "n" NUMERIC NOT NULL DEFAULT 10 CHECK ("n" >= -10 AND "n" <= 9223372036854775808),
  "txt" TEXT NOT NULL DEFAULT 'O''Brien' CHECK (char_length("txt") >= 1 AND char_length("txt") <= 12),
  "flag" BOOLEAN NOT NULL DEFAULT FALSE,
  "b" BYTEA NOT NULL CHECK (octet_length("b") >= 1 AND octet_length("b") <= 2),
  "t" TEXT NOT NULL CHECK (octet_length("t") >= 0 AND octet_length("t") <= 3),
  "amount" NUMERIC(12, 2) NOT NULL DEFAULT 1.25, -- rounding: half_even
  "state" TEXT NOT NULL DEFAULT 'Ready' CHECK ("state" IN ('Ready', 'Done')),
  "created" TIMESTAMPTZ, -- Instant(us)
  "optional" BIGINT DEFAULT NULL,
  "required" BOOLEAN NOT NULL
);
"#,
    );
}

#[test]
fn limitations_and_reference_projection() {
    check(
        &[(
            "a.faro",
            r"faro 0.2
namespace A
type Deep = Deep
struct S { flag: Bool }
datastore db: relational {
 schema t {
 [pk] id: Id<db.t>
 other: Fk<db.t(bad)>
 bad: Int(1..99999999999999999999999999999999999999999999999)
 decimal: Decimal(1, 2, rounding: half_even)
 deep: Deep
 items: List<Bool>
 named: S
 }
}
",
        )],
        None,
        1,
        &[
            "UNKNOWN(int_bound_overflow): A::db.t.bad integer range exceeds i128",
            "UNKNOWN(unsupported_ddl_type): A::db.t.decimal invalid Decimal(1, 2)",
            "UNKNOWN(unsupported_ddl_type): A::db.t.deep type alias depth exceeded",
        ],
        r#"-- CAVEAT: A::db.t.items: JSONB column does not enforce nested/length constraints in SQL
-- CAVEAT: A::db.t.named: JSONB column does not enforce nested constraints in SQL
-- UNKNOWN: UNKNOWN(int_bound_overflow): A::db.t.bad integer range exceeds i128
-- UNKNOWN: UNKNOWN(unsupported_ddl_type): A::db.t.decimal invalid Decimal(1, 2)
-- UNKNOWN: UNKNOWN(unsupported_ddl_type): A::db.t.deep type alias depth exceeded

-- schema: A::db.t (datastore: A::db)
CREATE TABLE "t" (
  "id" TEXT PRIMARY KEY,
  "other" NUMERIC NOT NULL REFERENCES "t" ("bad"),
  "bad" NUMERIC NOT NULL,
  "decimal" NUMERIC NOT NULL,
  "deep" TEXT NOT NULL,
  "items" JSONB NOT NULL,
  "named" JSONB NOT NULL
);
"#,
    );
}

#[test]
fn collisions_topology_and_cycles() {
    check(
        &[(
            "a.faro",
            r"faro 0.2
namespace A
datastore z: relational { schema t { a:Uuid b:Uuid pk(b,a) unique(b) unique(a,b) } }
datastore db: relational {
 schema t { [pk] id:Uuid [deferrable] next_id:Fk<db.u(id)> }
 schema u { [pk] id:Uuid parent:Fk<db.t(id)> }
}
",
        )],
        None,
        3,
        &[],
        r#"
-- schema: A::z.t (datastore: A::z)
CREATE TABLE "a__t_48095f" (
  "a" UUID NOT NULL,
  "b" UUID NOT NULL,
  PRIMARY KEY ("b", "a"),
  UNIQUE ("a", "b"),
  UNIQUE ("b")
);

-- schema: A::db.t (datastore: A::db)
CREATE TABLE "a__t" (
  "id" UUID PRIMARY KEY,
  "next_id" UUID NOT NULL
);

-- schema: A::db.u (datastore: A::db)
CREATE TABLE "u" (
  "id" UUID PRIMARY KEY,
  "parent" UUID NOT NULL REFERENCES "a__t" ("id")
);

-- Deferred cyclic foreign keys
ALTER TABLE "a__t" ADD CONSTRAINT "fk_a__t_next_id" FOREIGN KEY ("next_id") REFERENCES "u" ("id") DEFERRABLE INITIALLY DEFERRED;
"#,
    );
}

#[test]
fn filtered_references_and_empty_target() {
    let inputs = [
        (
            "a.faro",
            "faro 0.2\nnamespace A\ndatastore db: relational { schema t { other:Fk<B::db.u(id)> fk(other) -> B::db.u(id) } }",
        ),
        (
            "b.faro",
            "faro 0.2\nnamespace B\npub datastore db: relational { pub schema u { [pk] id:Uuid } }",
        ),
    ];
    check(
        &inputs,
        Some("A"),
        1,
        &[],
        r#"-- CAVEAT: A::db.t.other: FK omitted (target outside exported relational scope)

-- schema: A::db.t (datastore: A::db)
CREATE TABLE "t" (
  "other" UUID NOT NULL -- FK omitted: target outside exported relational scope
);
"#,
    );
    check(&inputs, Some("C"), 0, &[], "");
}

#[test]
fn lexical_defaults() {
    let source = r#"faro 0.2
namespace A
type Name = distinct Text(0.., codepoints)
pub datastore db: relational {
  pub schema t {
    empty: Text(0.., codepoints) = ""
    alias: Name = "O'Brien"
    optional: Text(0.., codepoints)? = "a\"b"
    slashes: Text(0.., codepoints) = "\\'\n\r\t\q\0"
    block: Text(0.., codepoints) = """  naïve
\n  """
    raw: Text(0.., codepoints) = "CTRL7DEL"
    payload: Text(0.., codepoints) = "'); DROP TABLE t; --"
    items: List<Bool> = "word"
    other: List<Bool> = "[]"
    omitted: Text(0.., codepoints)?
    explicit: Text(0.., codepoints)? = None
    required: Text(0.., codepoints) = None
  }
}
"#
    .replace("CTRL", "\u{1}")
    .replace("DEL", "\u{7f}");
    check(
        &[("a.faro", &source)],
        Some("A"),
        1,
        &[],
        r#"-- CAVEAT: A::db.t.items: JSONB column does not enforce nested/length constraints in SQL
-- CAVEAT: A::db.t.other: JSONB column does not enforce nested/length constraints in SQL
-- CAVEAT: A::db.t.required: omitted DEFAULT NULL on NOT NULL column

-- schema: A::db.t (datastore: A::db)
CREATE TABLE "t" (
  "empty" TEXT NOT NULL DEFAULT '' CHECK (char_length("empty") >= 0),
  "alias" TEXT NOT NULL DEFAULT 'O''Brien' CHECK (char_length("alias") >= 0),
  "optional" TEXT DEFAULT 'a"b' CHECK (char_length("optional") >= 0),
  "slashes" TEXT NOT NULL DEFAULT E'\\''\n\r\t\\q\\0' CHECK (char_length("slashes") >= 0),
  "block" TEXT NOT NULL DEFAULT E'  naïve\n\\n  ' CHECK (char_length("block") >= 0),
  "raw" TEXT NOT NULL DEFAULT E'\0017\177' CHECK (char_length("raw") >= 0),
  "payload" TEXT NOT NULL DEFAULT '''); DROP TABLE t; --' CHECK (char_length("payload") >= 0),
  "items" JSONB NOT NULL DEFAULT 'word',
  "other" JSONB NOT NULL DEFAULT '[]',
  "omitted" TEXT CHECK (char_length("omitted") >= 0),
  "explicit" TEXT DEFAULT NULL CHECK (char_length("explicit") >= 0),
  "required" TEXT NOT NULL CHECK (char_length("required") >= 0)
);
"#,
    );
}

#[test]
fn filtered_long_claims() {
    let x = format!("{}x", "a".repeat(63));
    let source = format!(
        "faro 0.2\nnamespace A\npub datastore db: relational {{ pub schema {x} {{ [pk, auto_increment] id: Int(1..) txt: Text(1..12, codepoints) = \"O'Brien\" }} }}\n"
    );
    let b = source.replace("namespace A", "namespace B");
    let inputs = [("a.faro", source.as_str()), ("b.faro", b.as_str())];
    let body = |ns: &str, name: &str| {
        format!(
            r#"
-- schema: {ns}::db.{x} (datastore: {ns}::db)
CREATE TABLE "{name}" (
  "id" BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  "txt" TEXT NOT NULL DEFAULT 'O''Brien' CHECK (char_length("txt") >= 1 AND char_length("txt") <= 12)
);
"#
        )
    };
    let single = body("A", &format!("${}_2e41c418", "a".repeat(53)));
    for cases in [&inputs[..1], &inputs[..]] {
        check(cases, Some("A"), 1, &[], &single);
    }
    let a = body("A", &format!("$a__{}_d3d589c5", "a".repeat(50)));
    let b = body("B", &format!("$b__{}_572d009d", "a".repeat(50)));
    check(&inputs, None, 2, &[], &(a + &b));
}

#[test]
fn long_column_checks_and_keys() {
    let p = "a".repeat(63);
    let q = "a".repeat(53);
    let source = format!(
        "faro 0.2\nnamespace A\ndatastore db: relational {{ schema t {{ {p}x:Int(1..99) {p}y:Text(1..2, codepoints) {p}i:Bytes(1..2) {p}s:Enum['Ready','Done'] pk({p}y,{p}x) unique({p}s,{p}i) }} }}"
    );
    check(
        &[("a.faro", &source)],
        None,
        1,
        &[],
        &format!(
            r#"
-- schema: A::db.t (datastore: A::db)
CREATE TABLE "t" (
  "${q}_2e41c418" BIGINT NOT NULL CHECK ("${q}_2e41c418" >= 1 AND "${q}_2e41c418" <= 99),
  "${q}_d296f001" TEXT NOT NULL CHECK (char_length("${q}_d296f001") >= 1 AND char_length("${q}_d296f001") <= 2),
  "${q}_9eae8931" BYTEA NOT NULL CHECK (octet_length("${q}_9eae8931") >= 1 AND octet_length("${q}_9eae8931") <= 2),
  "${q}_0824eff5" TEXT NOT NULL CHECK ("${q}_0824eff5" IN ('Ready', 'Done')),
  PRIMARY KEY ("${q}_d296f001", "${q}_2e41c418"),
  UNIQUE ("${q}_0824eff5", "${q}_9eae8931")
);
"#
        ),
    );
}

#[test]
fn nul_with_other_limitations() {
    let field = format!("{}x", "a".repeat(63));
    let source = format!(
        "faro 0.2\nnamespace A\ndatastore db: relational {{ schema t {{ {field}:Text(0.., codepoints) = \"hidden\0payload\" huge:Int(1..999999999999999999999999999999999999999999999999) }} }}"
    );
    let reason = format!(
        "UNKNOWN(unsupported_ddl_default): A::db.t.{field} omitted string default containing NUL"
    );
    let overflow = "UNKNOWN(int_bound_overflow): A::db.t.huge integer range exceeds i128";
    let name = format!("${}_2e41c418", "a".repeat(53));
    check(
        &[("a.faro", &source)],
        Some("A"),
        1,
        &[overflow, &reason],
        &format!(
            r#"-- UNKNOWN: {overflow}
-- UNKNOWN: {reason}

-- schema: A::db.t (datastore: A::db)
CREATE TABLE "t" (
  "{name}" TEXT NOT NULL CHECK (char_length("{name}") >= 0),
  "huge" NUMERIC NOT NULL
);
"#
        ),
    );
}

#[test]
fn nul_packet_ranking() {
    use faro_engine::query::{
        OutputFormat, WorkbenchSession,
        packet::{PacketFormat, PacketRequest},
    };
    use std::fs;
    const TXT: &str =
        "UNKNOWN(unsupported_ddl_default): A::db.t.txt omitted string default containing NUL";
    const ZZZ: &str =
        "UNKNOWN(unsupported_ddl_default): A::db.t.zzz omitted string default containing NUL";
    const CYCLE: &str = "VIOLATED(E_SCHEMA_FK_CYCLE): a.faro non-null non-deferrable foreign-key cycle detected: A::db.t -> A::db.t";
    for count in 1..=3 {
        let dir = std::env::temp_dir().join(format!("faro-nul-{}-{count}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join(".faro")).unwrap();
        fs::write(dir.join("faro.toml"),"[catalog]\nname = \"fixture\"\nfaro = \"0.2\"\nroot = \".faro\"\n\n[libs]\nstd = \"0.2\"\n").unwrap();
        let mut fields = String::from("txt: Text(1..12, codepoints) = \"a\0b\"");
        if count > 1 {
            fields.push_str("\n    zzz: Text(1..12, codepoints) = \"a\0b\"");
        }
        if count == 3 {
            fields.push_str("\n    parent: Fk<db.t(id)>");
        }
        let source = format!(
            "faro 0.2\nnamespace A\npub datastore db: relational {{\n  pub schema t {{\n    [pk, auto_increment] id: Int(1..)\n    {fields}\n  }}\n}}\n"
        );
        fs::write(dir.join(".faro/a.faro"), source).unwrap();
        let cat = Catalog::load(&dir).unwrap();
        let helper = build_postgres_ddl_for_catalog(&cat, Some("A"));
        assert_eq!(helper.extra_unknowns, [TXT, ZZZ][..count.min(2)]);
        assert!(!helper.sql.contains('\0'));
        assert!(helper.sql.contains("-- complete: false\n"));
        let mut expected = helper.sql;
        for reason in &helper.extra_unknowns {
            assert!(expected.contains(&format!("-- UNKNOWN: {reason}\n")));
        }
        if count == 3 {
            expected = expected.replace(
                &format!("{ZZZ}\n"),
                &format!("{ZZZ}\n-- UNKNOWN: {CYCLE}\n"),
            );
        }
        let mut session = WorkbenchSession::new(cat);
        for (output_format, max_tokens, dropped) in [
            (OutputFormat::Line, 1200, count - 1),
            (OutputFormat::Json, 1200, 0),
            (OutputFormat::Json, 160, count - 1),
        ] {
            let result = session.packet(&PacketRequest {
                target: Some("A".into()),
                packet_format: PacketFormat::Ddl,
                output_format,
                max_tokens,
                ..PacketRequest::default()
            });
            assert!(result.is_ok(), "{:?}", result.error);
            assert_eq!(
                result.unknown_reason.as_deref(),
                Some(if count == 3 { CYCLE } else { TXT })
            );
            assert_eq!(result.truncated_count, dropped);
            assert_eq!(
                fs::read_to_string(dir.join(".faro/out/target-a-559aead0.sql")).unwrap(),
                expected
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }
}

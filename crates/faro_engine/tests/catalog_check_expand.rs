//! Curated `v0.2` behavioral tests for `catalog`, `expand`, `E0`, `E1`, `E2a` (`port.requires`),
//! SHA-256 semantic digest invariance, and legacy `faro = "0.1"` version rejection (Must-Fail Row 8).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use faro_engine::catalog::{Catalog, sha256_hex};
use faro_engine::diag::{Diagnostic, Severity};
use faro_engine::{check_catalog, expand_catalog};

fn example_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

fn error_codes(diags: &[(String, Diagnostic)]) -> BTreeSet<&'static str> {
    diags
        .iter()
        .filter(|(_, d)| d.severity == Severity::Error)
        .map(|(_, d)| d.code)
        .collect()
}

#[test]
fn sha256_matches_standard_test_vector() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn all_three_disk_catalogs_pass_expand_e0_e1_e2a_with_zero_diagnostics() {
    for name in ["webhook-showcase", "acme-platform", "faro-self"] {
        let cat = Catalog::load(&example_dir(name)).expect("load disk catalog");
        assert!(
            cat.diagnostics.is_empty(),
            "{name} load diagnostics: {:?}",
            cat.diagnostics
        );
        let report = check_catalog(&cat);
        assert!(
            report.is_ok(),
            "{name} check errors: {:?}",
            report.diagnostics
        );
        assert_eq!(
            report.count(Severity::Warning),
            0,
            "{name} unexpected warnings: {:?}",
            report.diagnostics
        );
        assert_eq!(report.semantic_digest.len(), 64);
    }
}

#[test]
fn semantic_digest_ignores_doc_comments_code_comments_and_relaxation_prose() {
    let base = r#"faro 0.2
/// Original namespace doc.
namespace App::Digest

relaxations {
  r_ok: "Original relaxation prose."
}

/// Original component doc.
pub component svc {
  /// Original port doc.
  [relaxed_by: [r_ok]]
  pub port ping(x: Int(1..10)) {
    returns { ok: Int(1..10) }
  }
}
"#;
    let prose_changed = r#"faro 0.2
// Leading comment added
/// Completely rewritten namespace doc.
namespace App::Digest

relaxations {
  r_ok: "Rewritten relaxation explanation with different length."
}

// Inline code comment
/// Updated component doc.
pub component svc {
  /// Updated port doc.
  [relaxed_by: [r_ok]]
  pub port ping(x: Int(1..10)) {
    returns { ok: Int(1..10) }
  }
}
// Trailing comment
"#;
    let semantic_changed = base.replace("Int(1..10)", "Int(1..20)");

    let c_base = Catalog::from_sources("d", &[("app/digest.faro", base)]);
    let c_prose = Catalog::from_sources("d", &[("app/digest.faro", prose_changed)]);
    let c_sem = Catalog::from_sources("d", &[("app/digest.faro", &semantic_changed)]);

    assert_eq!(c_base.semantic_digest(), c_prose.semantic_digest());
    assert_ne!(c_base.semantic_digest(), c_sem.semantic_digest());
}

#[test]
fn must_fail_row8_rejects_legacy_v01_manifest_and_file_header() {
    let dir = std::env::temp_dir().join(format!("faro_legacy_v01_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(".faro/app")).expect("mkdir");
    fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"legacy\"\nfaro = \"0.1\"\nroot = \".faro\"\n\n[libs]\nstd = \"0.1\"\n",
    )
    .expect("write manifest");
    fs::write(
        dir.join(".faro/app/legacy.faro"),
        "faro 0.1\nnamespace App::Legacy\npub component c {\n  pub port p()\n}\n",
    )
    .expect("write file");

    let cat = Catalog::load(&dir).expect("load legacy catalog with version diag");
    let codes = error_codes(&cat.diagnostics);
    assert!(
        codes.contains("E_UNSUPPORTED_FARO_VERSION"),
        "expected E_UNSUPPORTED_FARO_VERSION, got: {:?}",
        cat.diagnostics
    );

    let report = check_catalog(&cat);
    assert!(!report.is_ok());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn catches_core_e0_e1_and_library_expansion_mutants() {
    // 1. E_SCHEMA_WRITE_DENIED, E_CROSS_DATASTORE_FK, E_LIB_HIDDEN_ASSUMPTION, E_UNHANDLED_PORT_OUTCOME.
    let bad_src = r"faro 0.2
namespace App::BadMutants

use std::http::webhook

datastore db1: relational {
  [writable_by_components: [owner]]
  schema t1 {
    [pk] id: Uuid
  }
}

datastore db2: relational {
  schema t2 {
    [pk] id: Uuid
    t1_id: Fk<db1.t1(id)>
  }
}

pub @webhook BadHook(signature: hmac_sha256) {
  payload: { id: Text(1..16, bytes) }
}

component owner {
  [writes: [db1.t1]]
  pub port ok_write()
}

pub component rogue {
  [writes: [db1.t1]]
  pub port bad_write() {
    returns {
      ok: void,
      logic_err: ['Denied'],
    }
  }
}

flow f for rogue.bad_write {
  steps {
    s1: rogue.bad_write()
      return ok()
  }
}
";
    let cat = Catalog::from_sources("bad", &[("app/badmutants.faro", bad_src)]);
    let exp = expand_catalog(&cat);
    assert!(
        error_codes(&exp.diagnostics).contains("E_LIB_HIDDEN_ASSUMPTION"),
        "expected E_LIB_HIDDEN_ASSUMPTION: {:?}",
        exp.diagnostics
    );

    let rep = check_catalog(&cat);
    let codes = error_codes(&rep.diagnostics);
    assert!(codes.contains("E_SCHEMA_WRITE_DENIED"), "got: {codes:?}");
    assert!(codes.contains("E_CROSS_DATASTORE_FK"), "got: {codes:?}");
    assert!(codes.contains("E_UNHANDLED_PORT_OUTCOME"), "got: {codes:?}");
}

#[test]
fn e2a_unified_port_requires_catches_data_violation_and_accepts_refined_call() {
    let src_bad = r"faro 0.2
namespace App::ReqCheck

pub component svc {
  pub port vip_only(amount: Int(1..1000), mfa_verified: Bool) {
    requires: input.amount >= 100 && input.mfa_verified == true
    returns { ok: void }
  }

  pub port entry() {
    returns { ok: void }
  }
}

flow bad_flow for svc.entry {
  steps {
    s1: svc.vip_only(amount: 500, mfa_verified: false)
      return ok()
  }
}
";
    let cat_bad = Catalog::from_sources("rb", &[("app/reqcheck.faro", src_bad)]);
    let rep_bad = check_catalog(&cat_bad);
    assert!(
        error_codes(&rep_bad.diagnostics).contains("E_REQUIRES_VIOLATED"),
        "expected E_REQUIRES_VIOLATED on violated data requires: {:?}",
        rep_bad.diagnostics
    );

    let src_ok = src_bad.replace("mfa_verified: false", "mfa_verified: true");
    let cat_ok = Catalog::from_sources("ro", &[("app/reqcheck.faro", &src_ok)]);
    let rep_ok = check_catalog(&cat_ok);
    assert!(
        rep_ok.is_ok(),
        "satisfied data requires must pass cleanly: {:?}",
        rep_ok.diagnostics
    );

    // `implies` with interval/bool operands is also refuted statically (`E_REQUIRES_VIOLATED`).
    let src_imp = src_bad.replace(
        "input.amount >= 100 && input.mfa_verified == true",
        "input.amount >= 100 implies input.mfa_verified == true",
    );
    let cat_imp = Catalog::from_sources("ri", &[("app/reqcheck.faro", &src_imp)]);
    let rep_imp = check_catalog(&cat_imp);
    assert!(
        error_codes(&rep_imp.diagnostics).contains("E_REQUIRES_VIOLATED"),
        "expected E_REQUIRES_VIOLATED on refuted implies requires: {:?}",
        rep_imp.diagnostics
    );

    // Unsupported opaque `extern fn` predicate in `requires` emits honest `W_UNKNOWN_VERDICT` (`R8`).
    let src_unk = r"faro 0.2
namespace App::ReqUnk

extern fn opaque_check(x: Int(1..1000)) -> Bool

pub component svc {
  pub port checked(amount: Int(1..1000)) {
    requires: opaque_check(x: input.amount)
    returns { ok: void }
  }
  pub port entry() { returns { ok: void } }
}

flow f for svc.entry {
  steps {
    s1: svc.checked(amount: 500)
      return ok()
  }
}
";
    let cat_unk = Catalog::from_sources("ru", &[("app/requnk.faro", src_unk)]);
    let rep_unk = check_catalog(&cat_unk);
    assert!(
        rep_unk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"
                && d.message.contains("unsupported_requires_expr")),
        "expected honest W_UNKNOWN_VERDICT on opaque extern fn requires: {:?}",
        rep_unk.diagnostics
    );
}

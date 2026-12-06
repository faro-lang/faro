//! Comprehensive `M7a` tests for `.faro/bindings/*.yaml`, strict zero-dep YAML subset parsing,
//! `FullProofReport.bindings`, `faro_packet` `bind > 0` + `@boundary` anchor redaction,
//! language-neutral `ConformanceFacts` (`schema_version: 1`), all 6 drift checks, `UNKNOWN`
//! honesty, `G6` multi-impl aggregation, and bounded subprocess execution.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_engine::bindings::{
    is_clean_relative_path, is_valid_lang_id, load_catalog_bindings, parse_yaml_subset,
    validate_bindings,
};
use faro_engine::catalog::Catalog;
use faro_engine::check::e0_resolve::resolve_catalog;
use faro_engine::check::e3::ProofOptions;
use faro_engine::conformance::{
    CodeSyncStatus, ConformanceRequest, ExtractedSymbolFacts, ExtractedTestFacts, ExtractedTxScope,
    ExtractedWrite, ExtractorError, ExtractorMeta, FACTS_SCHEMA_VERSION, FactsBundle,
    ObligationVerdict, facts_bundle_to_json, parse_facts_bundle, resolve_confined_file,
    run_conformance, run_extractor_subprocess, split_cmd_argv,
};
use faro_engine::expand::expand_catalog;
use faro_engine::json::parse_json;
use faro_engine::prove_catalog;
use faro_engine::query::packet::{PacketFormat, PacketRequest};
use faro_engine::query::what_if::{WhatIfDepth, WhatIfRequest};
use faro_engine::query::{OutputFormat, WorkbenchSession};

static SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempCatalog {
    dir: PathBuf,
}

impl TempCatalog {
    fn copy_example(name: &str) -> Self {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("faro_m7a_{name}_{}_{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(name);
        copy_dir(&src, &dir).expect("copy example");
        Self { dir }
    }

    fn write_binding(&self, name: &str, yaml: &str) {
        let bdir = self.dir.join(".faro").join("bindings");
        fs::create_dir_all(&bdir).expect("mkdir bindings");
        fs::write(bdir.join(name), yaml).expect("write binding");
    }
}

impl Drop for TempCatalog {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &dst.join(entry.file_name()))?;
        } else {
            fs::copy(entry.path(), dst.join(entry.file_name()))?;
        }
    }
    Ok(())
}

#[test]
fn strict_yaml_subset_parses_valid_and_rejects_unsupported_constructs() {
    let ok_yaml = r#"
# Header comment
schema_version: 1
bindings:
  - ir: App::Security::Iam::iam_service.rotate_password
    kind: port
    impls:
      - lang: rust
        file: "src/iam_service.rs"
        symbol: 'iam::rotate_password'
        error_style: result
        granularity: one_to_one
        guard_columns: [security_stamp, status]
        error_map: { StaleSecurityStamp: StaleStamp }
        repr:
          expected_stamp: i64
    tests: []
"#;
    let val = parse_yaml_subset(ok_yaml).expect("valid strict yaml");
    assert_eq!(
        val.get("schema_version")
            .and_then(faro_engine::json::JsonValue::as_usize),
        Some(1)
    );
    let arr = val
        .get("bindings")
        .and_then(faro_engine::json::JsonValue::as_array)
        .expect("bindings array");
    assert_eq!(arr.len(), 1);

    // Fail-closed rejections: anchor, alias, merge key, tag, multi-doc, tab indent, duplicate key.
    for bad in [
        "a: &anchor 1\n",
        "a: *alias\n",
        "<<: { a: 1 }\n",
        "a: !tag foo\n",
        "---\na: 1\n",
        "...\n",
        "a:\n\tb: 1\n",
        "a: 1\na: 2\n",
        "a: { x: 1, x: 2 }\n",
        "a: |\n  block\n",
        "a: \"unterminated\n",
    ] {
        assert!(
            parse_yaml_subset(bad).is_err(),
            "expected YAML parser to reject `{bad}`"
        );
    }

    assert!(is_valid_lang_id("rust"));
    assert!(is_valid_lang_id("csharp_11"));
    assert!(!is_valid_lang_id("Rust"));
    assert!(!is_valid_lang_id("rust;rm"));
    assert!(is_clean_relative_path("src/iam_service.rs"));
    assert!(!is_clean_relative_path("../secret.rs"));
    assert!(!is_clean_relative_path("/etc/passwd"));
    assert!(!is_clean_relative_path("src\\win.rs"));
}

#[test]
fn bindings_validation_catches_bad_paths_langs_unknown_targets_and_preserves_semantic_digest() {
    let ws = TempCatalog::copy_example("iam-showcase");
    let before_cat = Catalog::load(&ws.dir).expect("load unbound iam");
    let before_digest = before_cat.semantic_digest();
    let before_proof = prove_catalog(&before_cat, ProofOptions::default());
    assert!(before_proof.bindings.is_none());

    // Add invalid bindings -> fails prove_catalog with E_BINDING_* while semantic_digest stays identical (G7).
    ws.write_binding(
        "bad.yaml",
        r#"
schema_version: 1
unknown_top: true
bindings:
  - ir: App::Security::Iam::does_not_exist
    impls:
      - lang: rust
        file: src/a.rs
        symbol: a::f
  - ir: App::Security::Iam::iam_service.rotate_password
    kind: flow
    impls:
      - lang: "rust;bad"
        file: ../escape.rs
        symbol: a::b
"#,
    );
    let after_cat = Catalog::load(&ws.dir).expect("load iam with bad bindings");
    assert_eq!(after_cat.semantic_digest(), before_digest);
    let rep = prove_catalog(&after_cat, ProofOptions::default());
    assert!(!rep.is_ok());
    let codes: Vec<&str> = rep.diagnostics.iter().map(|(_, d)| d.code).collect();
    assert!(codes.contains(&"E_BINDING_SCHEMA_INVALID"), "{codes:?}");
    assert!(codes.contains(&"E_BINDING_UNKNOWN_TARGET"), "{codes:?}");
    assert!(codes.contains(&"E_BINDING_INVALID_LANG"), "{codes:?}");
    assert!(codes.contains(&"E_BINDING_INVALID_PATH"), "{codes:?}");

    // Speculative `what_if` with `validate_bindings: false` is NOT broken by stale disk bindings.
    let mut sess = WorkbenchSession::new(after_cat);
    let wi = sess.what_if(&WhatIfRequest {
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    assert!(!wi.variants.is_empty());
    assert!(
        wi.variants[0].verdict.starts_with("BOUNDED_OK"),
        "{:?}",
        wi.variants[0]
    );
}

#[test]
fn faro_packet_surfaces_bind_gt_zero_conditional_anchors_boundary_redaction_and_invalid_unknown() {
    let ws = TempCatalog::copy_example("iam-showcase");
    // Unbound catalog keeps exact `bind=0/10`, `anchors=unbound`, no `[anchor:...]`.
    let unbound_cat = Catalog::load(&ws.dir).expect("load unbound");
    let mut unbound_sess = WorkbenchSession::new(unbound_cat);
    let unbound_pkt = unbound_sess.packet(&PacketRequest {
        target: Some("App::Security::Iam::rotate_password_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(unbound_pkt.rendered.contains("bind=0/"));
    assert!(unbound_pkt.rendered.contains("anchors=unbound"));
    assert!(!unbound_pkt.rendered.contains("[anchor:"));

    // Bind port + flow -> checklist/blueprint/scenarios all show `bind > 0` and Line `[anchor:...]`.
    ws.write_binding(
        "rust.yaml",
        r"
schema_version: 1
bindings:
  - ir: App::Security::Iam::user_accounts.update_password_guarded
    impls:
      - lang: rust
        file: src/stores.rs
        symbol: stores::UserAccounts::update_password_guarded
  - ir: App::Security::Iam::rotate_password_flow
    impls:
      - lang: rust
        file: src/iam_service.rs
        symbol: iam_service::rotate_password
",
    );
    let bound_cat = Catalog::load(&ws.dir).expect("load bound");
    let mut bound_sess = WorkbenchSession::new(bound_cat);
    let chk = bound_sess.packet(&PacketRequest {
        target: Some("App::Security::Iam::rotate_password_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(chk.rendered.contains("bind=1/"), "{}", chk.rendered);
    assert!(
        chk.rendered
            .contains("[anchor:rust:iam_service::rotate_password]"),
        "{}",
        chk.rendered
    );
    assert!(
        chk.rendered.contains("anchors=partial") || chk.rendered.contains("anchors=bound"),
        "{}",
        chk.rendered
    );

    let bp = bound_sess.packet(&PacketRequest {
        target: Some("App::Security::Iam::rotate_password_flow".to_owned()),
        packet_format: PacketFormat::Blueprint,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    let bp_js = parse_json(&bp.rendered).expect("blueprint json");
    let bind_arr = bp_js
        .get("hdr")
        .and_then(|h| h.get("bind"))
        .and_then(faro_engine::json::JsonValue::as_array)
        .expect("bind array");
    assert_eq!(bind_arr[0].as_usize(), Some(1));

    // Corrupt bindings YAML -> packet honestly surfaces UNKNOWN(invalid_bindings).
    ws.write_binding("broken.yaml", "a: &bad 1\n");
    let bad_cat = Catalog::load(&ws.dir).expect("load broken bindings");
    let mut bad_sess = WorkbenchSession::new(bad_cat);
    let bad_chk = bad_sess.packet(&PacketRequest {
        target: Some("App::Security::Iam::rotate_password_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(
        bad_chk.rendered.contains("UNKNOWN(invalid_bindings)"),
        "{}",
        bad_chk.rendered
    );

    // @boundary redacts internal FQNs inside `invalid_unknown`.
    ws.write_binding(
        "broken.yaml",
        "schema_version: 1\nbindings:\n  - ir: App::Security::Iam::secret_internal_thing\n    impls: [{ lang: rust, file: src/a.rs, symbol: a }]\n",
    );
    let boundary_cat = Catalog::load(&ws.dir).expect("load boundary invalid");
    let mut boundary_sess = WorkbenchSession::new(boundary_cat);
    let boundary_pkt = boundary_sess.packet(&PacketRequest {
        target: Some("App::Security::Iam@boundary".to_owned()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(
        boundary_pkt.rendered.contains("UNKNOWN(invalid_bindings)"),
        "{}",
        boundary_pkt.rendered
    );
    assert!(
        !boundary_pkt.rendered.contains("secret_internal_thing"),
        "private FQN leaked across @boundary: {}",
        boundary_pkt.rendered
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn conformance_evaluates_all_six_checks_honest_unknowns_and_full_verified_status() {
    let ws = TempCatalog::copy_example("iam-showcase");
    ws.write_binding(
        "rust.yaml",
        r"
schema_version: 1
bindings:
  - ir: App::Security::Iam::iam_db.users
    impls: [{ lang: rust, file: src/stores.rs, symbol: users }]
  - ir: App::Security::Iam::iam_db.sessions
    impls: [{ lang: rust, file: src/stores.rs, symbol: sessions }]
  - ir: App::Security::Iam::iam_db.mail_outbox
    impls: [{ lang: rust, file: src/stores.rs, symbol: mail_outbox }]
  - ir: App::Security::Iam::user_accounts
    impls: [{ lang: rust, file: src/stores.rs, symbol: UserAccounts }]
  - ir: App::Security::Iam::session_store
    impls: [{ lang: rust, file: src/stores.rs, symbol: SessionStore }]
  - ir: App::Security::Iam::user_accounts.read_security_stamp
    impls: [{ lang: rust, file: src/stores.rs, symbol: UserAccounts::read_security_stamp, error_style: result }]
  - ir: App::Security::Iam::user_accounts.update_password_guarded
    impls: [{ lang: rust, file: src/stores.rs, symbol: UserAccounts::update_password_guarded, error_style: result }]
  - ir: App::Security::Iam::password_hasher.argon2_hash
    impls: [{ lang: rust, file: src/stores.rs, symbol: PasswordHasher::argon2_hash }]
  - ir: App::Security::Iam::session_store.revoke_user_sessions
    impls: [{ lang: rust, file: src/stores.rs, symbol: SessionStore::revoke_user_sessions }]
  - ir: App::Security::Iam::mail_outbox_store.enqueue_notice
    impls: [{ lang: rust, file: src/stores.rs, symbol: MailOutboxStore::enqueue_notice }]
  - ir: App::Security::Iam::mail_outbox_store.load_queued_notice
    impls: [{ lang: rust, file: src/stores.rs, symbol: MailOutboxStore::load_queued_notice, error_style: result }]
  - ir: App::Security::Iam::mail_outbox_store.mark_sent
    impls: [{ lang: rust, file: src/stores.rs, symbol: MailOutboxStore::mark_sent, error_style: result }]
  - ir: App::Security::Iam::mailer.send_password_changed_email
    impls: [{ lang: rust, file: src/stores.rs, symbol: Mailer::send_password_changed_email }]
  - ir: App::Security::Iam::iam_service.rotate_password
    impls: [{ lang: rust, file: src/iam_service.rs, symbol: IamService::rotate_password, error_style: result }]
  - ir: App::Security::Iam::mail_outbox_worker.drain_notice
    impls: [{ lang: rust, file: src/iam_service.rs, symbol: MailOutboxWorker::drain_notice, error_style: result }]
  - ir: App::Security::Iam::rotate_password_flow
    impls: [{ lang: rust, file: src/iam_service.rs, symbol: IamService::rotate_password }]
  - ir: App::Security::Iam::drain_mail_outbox_flow
    impls: [{ lang: rust, file: src/iam_service.rs, symbol: MailOutboxWorker::drain_notice }]
  - ir: App::Security::Iam::rotation_atomically_revokes_and_queues
    tests: [{ lang: rust, file: src/tests.rs, symbol: rotation_is_atomic }]
  - ir: App::Security::Iam::at_most_one_rotation_per_stamp
    tests: [{ lang: rust, file: src/tests.rs, symbol: concurrent_rotation_rejects_stale_stamp }]
  - ir: App::Security::Iam::no_leaked_notification
    tests: [{ lang: rust, file: src/tests.rs, symbol: crash_does_not_leak_notification }]
",
    );

    let cat = Catalog::load(&ws.dir).expect("load iam");
    let clean_bundle = make_clean_iam_bundle();
    // Round-trip FactsBundle JSON serialization & parsing.
    let roundtrip =
        parse_facts_bundle(&facts_bundle_to_json(&clean_bundle).to_json_string()).expect("rt");
    assert_eq!(roundtrip, clean_bundle);

    let mut preloaded = BTreeMap::new();
    preloaded.insert("rust".to_owned(), clean_bundle.clone());
    let rep = run_conformance(
        &cat,
        &ConformanceRequest {
            repo_root: ws.dir.clone(),
            preloaded_bundles: preloaded,
            output_format: OutputFormat::Json,
            ..ConformanceRequest::default()
        },
    );
    assert_eq!(
        rep.code_sync,
        CodeSyncStatus::Verified,
        "{:?}",
        rep.findings
    );
    assert_eq!(rep.coverage.bound_ports, 10);
    assert_eq!(rep.coverage.total_ports, 10);
    assert_eq!(rep.coverage.bound_invariants, 3);
    assert_eq!(rep.coverage.total_invariants, 3);
    assert_eq!(rep.summary.violated, 0);
    assert_eq!(rep.summary.unknown, 0);
    let parsed_json = parse_json(&rep.rendered).expect("conformance json");
    assert_eq!(
        parsed_json
            .get("hdr")
            .and_then(|h| h.get("code_sync"))
            .and_then(faro_engine::json::JsonValue::as_str),
        Some("verified")
    );

    // Mutate: PK-only WHERE, dropped tx scope, unauthorized table write, undeclared dep, missing error, deleted test.
    let mut drifted = clean_bundle.clone();
    drifted
        .symbols
        .get_mut(&(
            "src/stores.rs".to_owned(),
            "UserAccounts::update_password_guarded".to_owned(),
        ))
        .expect("upd")
        .writes[0]
        .guard_columns = vec!["user_id".to_owned()];
    drifted
        .symbols
        .get_mut(&(
            "src/stores.rs".to_owned(),
            "UserAccounts::update_password_guarded".to_owned(),
        ))
        .expect("upd")
        .error_outcomes
        .clear();
    drifted
        .symbols
        .get_mut(&(
            "src/stores.rs".to_owned(),
            "SessionStore::revoke_user_sessions".to_owned(),
        ))
        .expect("rev")
        .writes
        .push(ExtractedWrite {
            table: "users".to_owned(),
            in_tx: true,
            guarded: Some(true),
            guard_columns: vec!["user_id".to_owned()],
        });
    drifted
        .symbols
        .get_mut(&("src/stores.rs".to_owned(), "SessionStore".to_owned()))
        .expect("ss")
        .deps
        .push("UserAccounts".to_owned());
    let rot = drifted
        .symbols
        .get_mut(&(
            "src/iam_service.rs".to_owned(),
            "IamService::rotate_password".to_owned(),
        ))
        .expect("rot");
    rot.tx_scopes.clear();
    rot.outside_tx_writes.push("users".to_owned());
    drifted.tests.remove(&(
        "src/tests.rs".to_owned(),
        "concurrent_rotation_rejects_stale_stamp".to_owned(),
    ));

    let mut bad_preloaded = BTreeMap::new();
    bad_preloaded.insert("rust".to_owned(), drifted);
    let drift_rep = run_conformance(
        &cat,
        &ConformanceRequest {
            repo_root: ws.dir.clone(),
            preloaded_bundles: bad_preloaded,
            output_format: OutputFormat::Line,
            ..ConformanceRequest::default()
        },
    );
    assert_eq!(drift_rep.code_sync, CodeSyncStatus::Drifted);
    let fcodes: Vec<&str> = drift_rep.findings.iter().map(|f| f.code.as_str()).collect();
    assert!(
        fcodes.contains(&"E_DRIFT_MISSING_WRITE_GUARD"),
        "{fcodes:?}"
    );
    assert!(
        fcodes.contains(&"E_DRIFT_MISSING_ERROR_OUTCOME"),
        "{fcodes:?}"
    );
    assert!(fcodes.contains(&"E_DRIFT_UNAUTHORIZED_WRITE"), "{fcodes:?}");
    assert!(fcodes.contains(&"E_DRIFT_UNDECLARED_DEP"), "{fcodes:?}");
    assert!(fcodes.contains(&"E_DRIFT_MISSING_TX_SCOPE"), "{fcodes:?}");
    assert!(fcodes.contains(&"E_DRIFT_MISSING_TEST"), "{fcodes:?}");

    // Dynamic SQL -> honest UNKNOWN(dynamic_sql), code_sync=partial (never verified!).
    let mut dyn_bundle = clean_bundle;
    dyn_bundle
        .symbols
        .get_mut(&(
            "src/stores.rs".to_owned(),
            "SessionStore::revoke_user_sessions".to_owned(),
        ))
        .expect("rev")
        .dynamic_writes = true;
    let mut dyn_preloaded = BTreeMap::new();
    dyn_preloaded.insert("rust".to_owned(), dyn_bundle.clone());
    let dyn_rep = run_conformance(
        &cat,
        &ConformanceRequest {
            repo_root: ws.dir.clone(),
            preloaded_bundles: dyn_preloaded,
            ..ConformanceRequest::default()
        },
    );
    assert_eq!(dyn_rep.code_sync, CodeSyncStatus::Partial);

    // Dynamic SQL MUST NOT suppress proven static E_DRIFT_UNAUTHORIZED_WRITE (`Drifted`!).
    dyn_bundle
        .symbols
        .get_mut(&(
            "src/stores.rs".to_owned(),
            "SessionStore::revoke_user_sessions".to_owned(),
        ))
        .expect("rev")
        .writes
        .push(ExtractedWrite {
            table: "users".to_owned(),
            in_tx: true,
            guarded: Some(true),
            guard_columns: vec!["user_id".to_owned()],
        });
    let mut mixed_preloaded = BTreeMap::new();
    mixed_preloaded.insert("rust".to_owned(), dyn_bundle);
    let mixed_rep = run_conformance(
        &cat,
        &ConformanceRequest {
            repo_root: ws.dir.clone(),
            preloaded_bundles: mixed_preloaded,
            ..ConformanceRequest::default()
        },
    );
    assert_eq!(mixed_rep.code_sync, CodeSyncStatus::Drifted);
    assert!(
        mixed_rep
            .findings
            .iter()
            .any(|f| f.code == "E_DRIFT_UNAUTHORIZED_WRITE")
    );
    assert!(
        dyn_rep
            .findings
            .iter()
            .any(|f| { matches!(&f.verdict, ObligationVerdict::Unknown(r) if r == "dynamic_sql") })
    );
}

#[test]
fn cmd_argv_splitter_subprocess_missing_binary_and_confined_file_checks() {
    assert_eq!(
        split_cmd_argv("dotnet \"/path with spaces/Tool.dll\" --flag 'val'").expect("split"),
        vec!["dotnet", "/path with spaces/Tool.dll", "--flag", "val"]
    );
    assert!(split_cmd_argv("").is_err());
    assert!(split_cmd_argv("dotnet \"unterminated").is_err());

    let missing = run_extractor_subprocess(
        "faro-definitely-missing-extractor-binary-xyz",
        Path::new("."),
        "{}",
        2,
    );
    assert!(matches!(missing, Err(ExtractorError::Unavailable(_))));

    let ws = TempCatalog::copy_example("iam-showcase");
    let canon = fs::canonicalize(&ws.dir).expect("canon");
    assert!(resolve_confined_file(&canon, "../etc/passwd").is_err());
    assert!(resolve_confined_file(&canon, "faro.toml").is_ok());

    // Validate `examples/faro-self` bindings load cleanly and report 8/8 enforced invariants.
    let self_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/faro-self");
    let self_cat = Catalog::load(&self_dir).expect("load faro-self");
    let exp = expand_catalog(&self_cat);
    let res = resolve_catalog(&exp.catalog);
    let mut bset = load_catalog_bindings(&self_cat);
    let cov = validate_bindings(&exp.catalog, &res, &mut bset);
    assert!(bset.is_ok(), "{:?}", bset.diagnostics);
    assert_eq!(cov.bound_invariants, 8);
    assert_eq!(cov.total_invariants, 8);
    assert_eq!(cov.total_ports, 37);
}

fn sym(name: &str, file: &str, kind: &str) -> ExtractedSymbolFacts {
    ExtractedSymbolFacts {
        symbol: name.to_owned(),
        file: file.to_owned(),
        kind: kind.to_owned(),
        deps: Vec::new(),
        tx_scopes: Vec::new(),
        outside_tx_calls: Vec::new(),
        outside_tx_writes: Vec::new(),
        writes: Vec::new(),
        dynamic_writes: false,
        error_outcomes: Vec::new(),
        outcomes_complete: true,
        unknowns: Vec::new(),
    }
}

#[allow(clippy::too_many_lines)]
fn make_clean_iam_bundle() -> FactsBundle {
    let mut symbols = BTreeMap::new();
    let mut insert_sym = |sf: ExtractedSymbolFacts| {
        symbols.insert((sf.file.clone(), sf.symbol.clone()), sf);
    };
    for s in ["users", "sessions", "mail_outbox"] {
        insert_sym(sym(s, "src/stores.rs", "struct"));
    }
    insert_sym(sym("UserAccounts", "src/stores.rs", "struct"));
    insert_sym(sym("SessionStore", "src/stores.rs", "struct"));

    let mut read_stamp = sym(
        "UserAccounts::read_security_stamp",
        "src/stores.rs",
        "method",
    );
    read_stamp.error_outcomes = vec!["AccountRotated".to_owned()];
    insert_sym(read_stamp);

    let mut upd = sym(
        "UserAccounts::update_password_guarded",
        "src/stores.rs",
        "method",
    );
    upd.writes.push(ExtractedWrite {
        table: "users".to_owned(),
        in_tx: true,
        guarded: Some(true),
        guard_columns: vec!["user_id".to_owned(), "security_stamp".to_owned()],
    });
    upd.error_outcomes = vec!["StaleSecurityStamp".to_owned()];
    insert_sym(upd);

    insert_sym(sym(
        "PasswordHasher::argon2_hash",
        "src/stores.rs",
        "method",
    ));

    let mut rev = sym(
        "SessionStore::revoke_user_sessions",
        "src/stores.rs",
        "method",
    );
    rev.writes.push(ExtractedWrite {
        table: "sessions".to_owned(),
        in_tx: true,
        guarded: Some(true),
        guard_columns: vec!["user_id".to_owned()],
    });
    insert_sym(rev);

    let mut enq = sym("MailOutboxStore::enqueue_notice", "src/stores.rs", "method");
    enq.writes.push(ExtractedWrite {
        table: "mail_outbox".to_owned(),
        in_tx: true,
        guarded: None,
        guard_columns: Vec::new(),
    });
    insert_sym(enq);

    let mut load_q = sym(
        "MailOutboxStore::load_queued_notice",
        "src/stores.rs",
        "method",
    );
    load_q.error_outcomes = vec!["NoPendingNotice".to_owned()];
    insert_sym(load_q);

    let mut mark_s = sym("MailOutboxStore::mark_sent", "src/stores.rs", "method");
    mark_s.writes.push(ExtractedWrite {
        table: "mail_outbox".to_owned(),
        in_tx: true,
        guarded: Some(true),
        guard_columns: vec!["user_id".to_owned(), "status".to_owned()],
    });
    mark_s.error_outcomes = vec!["AlreadySent".to_owned(), "NoPendingNotice".to_owned()];
    insert_sym(mark_s);

    insert_sym(sym(
        "Mailer::send_password_changed_email",
        "src/stores.rs",
        "method",
    ));

    let mut rot = sym(
        "IamService::rotate_password",
        "src/iam_service.rs",
        "method",
    );
    rot.deps = vec!["UserAccounts".to_owned(), "SessionStore".to_owned()];
    rot.outside_tx_calls = vec![
        "UserAccounts::read_security_stamp".to_owned(),
        "PasswordHasher::argon2_hash".to_owned(),
    ];
    rot.tx_scopes.push(ExtractedTxScope {
        kind: "db_txn".to_owned(),
        calls: vec![
            "UserAccounts::update_password_guarded".to_owned(),
            "SessionStore::revoke_user_sessions".to_owned(),
            "MailOutboxStore::enqueue_notice".to_owned(),
        ],
        writes: vec![
            "users".to_owned(),
            "sessions".to_owned(),
            "mail_outbox".to_owned(),
        ],
        external_calls: Vec::new(),
        unresolved_callees: Vec::new(),
    });
    rot.error_outcomes = vec!["AccountRotated".to_owned(), "StaleSecurityStamp".to_owned()];
    insert_sym(rot);

    let mut drain = sym(
        "MailOutboxWorker::drain_notice",
        "src/iam_service.rs",
        "method",
    );
    drain.outside_tx_calls = vec![
        "MailOutboxStore::load_queued_notice".to_owned(),
        "Mailer::send_password_changed_email".to_owned(),
        "MailOutboxStore::mark_sent".to_owned(),
    ];
    drain.error_outcomes = vec!["NoPendingNotice".to_owned(), "AlreadySent".to_owned()];
    insert_sym(drain);

    let mut tests = BTreeMap::new();
    for t in [
        "rotation_is_atomic",
        "concurrent_rotation_rejects_stale_stamp",
        "crash_does_not_leak_notification",
    ] {
        tests.insert(
            ("src/tests.rs".to_owned(), t.to_owned()),
            ExtractedTestFacts {
                symbol: t.to_owned(),
                file: "src/tests.rs".to_owned(),
                kind: "test".to_owned(),
            },
        );
    }

    FactsBundle {
        schema_version: FACTS_SCHEMA_VERSION,
        extractor: ExtractorMeta {
            lang: "rust".to_owned(),
            tool: "test-fixture".to_owned(),
            version: "0.2.0".to_owned(),
        },
        file_unknowns: BTreeMap::new(),
        symbols,
        tests,
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn round1_review_regressions_symlinks_yaml_depth_split_tx_external_in_tx_and_stored_in() {
    // 1. Deep nested YAML sequence-mapping (`>64` levels) fails closed with depth error.
    let mut deep_yaml = String::new();
    for i in 0..70 {
        if i == 0 {
            deep_yaml.push_str("k0:\n");
        } else {
            use std::fmt::Write as _;
            let pad = "  ".repeat(i - 1);
            let _ = writeln!(deep_yaml, "{pad}- k{i}:");
        }
    }
    let _ = std::fmt::Write::write_str(&mut deep_yaml, &"  ".repeat(70));
    deep_yaml.push_str("leaf\n");
    let err = parse_yaml_subset(&deep_yaml).expect_err("must reject >64 nested seq-map");
    assert!(err.message.contains("depth"), "{err}");

    // 2. Windows drive prefix rejected by `is_clean_relative_path`.
    assert!(!faro_engine::bindings::is_clean_relative_path(
        "C:/Windows/System32"
    ));

    // 3. Cyclic symlink & sibling escape inside `.faro/bindings` rejected cleanly without recursion.
    #[cfg(unix)]
    {
        let ws = TempCatalog::copy_example("iam-showcase");
        let bdir = ws.dir.join(".faro/bindings");
        fs::create_dir_all(&bdir).expect("mkdir bindings");
        std::os::unix::fs::symlink(".", bdir.join("loop")).expect("symlink loop");
        std::os::unix::fs::symlink("..", bdir.join("escape")).expect("symlink escape");
        let bset = faro_engine::bindings::load_bindings_from_dir(&ws.dir);
        assert!(
            bset.diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_BINDING_INVALID_PATH" && d.message.contains("cyclic")),
            "{:?}",
            bset.diagnostics
        );
        assert!(
            bset.diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_BINDING_INVALID_PATH" && d.message.contains("escapes")),
            "{:?}",
            bset.diagnostics
        );
    }

    // 4. Split non-atomic transactions, unreferenced external port in tx, stored_in state guard,
    //    and ambiguous_symbol zero-OK fail-closed check.
    let ws = TempCatalog::copy_example("iam-showcase");
    ws.write_binding(
        "rust.yaml",
        r"
schema_version: 1
bindings:
  - ir: App::Security::Iam::user_accounts.update_password_guarded
    impls: [{ lang: rust, file: src/stores.rs, symbol: UserAccounts::update_password_guarded, error_style: result }]
  - ir: App::Security::Iam::session_store.revoke_user_sessions
    impls: [{ lang: rust, file: src/stores.rs, symbol: SessionStore::revoke_user_sessions }]
  - ir: App::Security::Iam::mail_outbox_store.enqueue_notice
    impls: [{ lang: rust, file: src/stores.rs, symbol: MailOutboxStore::enqueue_notice }]
  - ir: App::Security::Iam::mail_outbox_store.mark_sent
    impls: [{ lang: rust, file: src/stores.rs, symbol: MailOutboxStore::mark_sent, error_style: result }]
  - ir: App::Security::Iam::mailer.send_password_changed_email
    impls: [{ lang: rust, file: src/stores.rs, symbol: Mailer::send_password_changed_email }]
  - ir: App::Security::Iam::rotate_password_flow
    impls: [{ lang: rust, file: src/iam_service.rs, symbol: IamService::rotate_password }]
",
    );
    let cat = Catalog::load(&ws.dir).expect("load iam");

    // 4a. Split tx scopes + unreferenced external mailer inside tx + missing `status` stored_in col on mark_sent.
    let mut bundle = make_clean_iam_bundle();
    bundle
        .symbols
        .get_mut(&(
            "src/iam_service.rs".to_owned(),
            "IamService::rotate_password".to_owned(),
        ))
        .expect("rot")
        .tx_scopes = vec![
        ExtractedTxScope {
            kind: "db_txn".to_owned(),
            calls: vec![
                "UserAccounts::update_password_guarded".to_owned(),
                "Mailer::send_password_changed_email".to_owned(),
            ],
            writes: vec!["users".to_owned()],
            external_calls: Vec::new(),
            unresolved_callees: Vec::new(),
        },
        ExtractedTxScope {
            kind: "db_txn".to_owned(),
            calls: vec![
                "SessionStore::revoke_user_sessions".to_owned(),
                "MailOutboxStore::enqueue_notice".to_owned(),
            ],
            writes: vec!["sessions".to_owned(), "mail_outbox".to_owned()],
            external_calls: Vec::new(),
            unresolved_callees: Vec::new(),
        },
    ];
    // `mark_sent` guards only on FK `user_id` (drops `stored_in` column `status`).
    bundle
        .symbols
        .get_mut(&(
            "src/stores.rs".to_owned(),
            "MailOutboxStore::mark_sent".to_owned(),
        ))
        .expect("mark_sent")
        .writes[0]
        .guard_columns = vec!["user_id".to_owned()];

    let mut pre = BTreeMap::new();
    pre.insert("rust".to_owned(), bundle);
    let rep = run_conformance(
        &cat,
        &ConformanceRequest {
            repo_root: ws.dir.clone(),
            preloaded_bundles: pre,
            output_format: OutputFormat::Json,
            ..ConformanceRequest::default()
        },
    );
    assert_eq!(rep.code_sync, CodeSyncStatus::Drifted);
    let codes: Vec<&str> = rep.findings.iter().map(|f| f.code.as_str()).collect();
    assert!(codes.contains(&"E_DRIFT_MISSING_TX_SCOPE"), "{codes:?}");
    assert!(codes.contains(&"E_DRIFT_EXTERNAL_IO_IN_TX"), "{codes:?}");
    assert!(codes.contains(&"E_DRIFT_MISSING_WRITE_GUARD"), "{codes:?}");

    // 4b. Ambiguous symbol only -> summary.ok == 0 and CodeSyncStatus::Unverified.
    let ws2 = TempCatalog::copy_example("iam-showcase");
    ws2.write_binding(
        "rust.yaml",
        "schema_version: 1\nbindings:\n  - ir: App::Security::Iam::password_hasher.argon2_hash\n    impls: [{ lang: rust, file: src/stores.rs, symbol: argon2_hash }]\n",
    );
    let cat2 = Catalog::load(&ws2.dir).expect("load iam2");
    let mut ambig_syms = BTreeMap::new();
    ambig_syms.insert(
        ("src/stores.rs".to_owned(), "argon2_hash".to_owned()),
        ExtractedSymbolFacts {
            symbol: "argon2_hash".to_owned(),
            file: "src/stores.rs".to_owned(),
            kind: "fn".to_owned(),
            deps: Vec::new(),
            tx_scopes: Vec::new(),
            outside_tx_calls: Vec::new(),
            outside_tx_writes: Vec::new(),
            writes: Vec::new(),
            dynamic_writes: false,
            error_outcomes: Vec::new(),
            outcomes_complete: false,
            unknowns: vec!["ambiguous_symbol".to_owned()],
        },
    );
    let mut pre2 = BTreeMap::new();
    pre2.insert(
        "rust".to_owned(),
        FactsBundle {
            schema_version: FACTS_SCHEMA_VERSION,
            extractor: ExtractorMeta {
                lang: "rust".to_owned(),
                tool: "test".to_owned(),
                version: "0.2.0".to_owned(),
            },
            file_unknowns: BTreeMap::new(),
            symbols: ambig_syms,
            tests: BTreeMap::new(),
        },
    );
    let rep2 = run_conformance(
        &cat2,
        &ConformanceRequest {
            repo_root: ws2.dir.clone(),
            preloaded_bundles: pre2,
            output_format: OutputFormat::Json,
            ..ConformanceRequest::default()
        },
    );
    assert_eq!(rep2.summary.ok, 0, "{:?}", rep2.findings);
    assert_eq!(rep2.code_sync, CodeSyncStatus::Unverified);
}

#[test]
fn review_fixes_windows_argv_duplicate_facts_max_timeout_and_oversized_stdout() {
    // 1. Windows executable & DLL paths preserve backslashes while POSIX escapes stay intact.
    assert_eq!(
        split_cmd_argv(r#"dotnet "C:\Tools\faro.dll""#).expect("win quoted"),
        vec!["dotnet", r"C:\Tools\faro.dll"]
    );
    assert_eq!(
        split_cmd_argv(r"dotnet C:\Tools\faro.dll").expect("win unquoted"),
        vec!["dotnet", r"C:\Tools\faro.dll"]
    );
    assert_eq!(
        split_cmd_argv(r#"dotnet "C:\\Tools\\faro.dll""#).expect("win double-escaped"),
        vec!["dotnet", r"C:\Tools\faro.dll"]
    );
    assert_eq!(
        split_cmd_argv(r"dotnet \\server\share\Tool.dll").expect("win unc"),
        vec!["dotnet", r"\\server\share\Tool.dll"]
    );
    assert_eq!(
        split_cmd_argv(r"dotnet /path/with\ spaces/Tool.dll").expect("posix space escape"),
        vec!["dotnet", "/path/with spaces/Tool.dll"]
    );

    // 2. Duplicate `(file, symbol)` entries in `symbols` or `tests` are rejected fail-closed.
    let dup_sym_json = r#"{"schema_version":1,"extractor":{"lang":"rust","tool":"t","version":"0.2.0"},"file_unknowns":{},"symbols":[{"symbol":"a","file":"src/a.rs","kind":"fn","deps":[],"tx_scopes":[],"outside_tx_calls":[],"outside_tx_writes":[],"writes":[],"dynamic_writes":false,"error_outcomes":[],"outcomes_complete":true,"unknowns":[]},{"symbol":"a","file":"src/a.rs","kind":"fn","deps":[],"tx_scopes":[],"outside_tx_calls":[],"outside_tx_writes":[],"writes":[],"dynamic_writes":false,"error_outcomes":[],"outcomes_complete":true,"unknowns":[]}],"tests":[]}"#;
    let err_sym = parse_facts_bundle(dup_sym_json).expect_err("duplicate symbol must fail");
    assert!(err_sym.contains("duplicate symbol"), "{err_sym}");

    let dup_test_json = r#"{"schema_version":1,"extractor":{"lang":"rust","tool":"t","version":"0.2.0"},"file_unknowns":{},"symbols":[],"tests":[{"symbol":"t1","file":"tests/t.rs","kind":"test"},{"symbol":"t1","file":"tests/t.rs","kind":"test"}]}"#;
    let err_test = parse_facts_bundle(dup_test_json).expect_err("duplicate test must fail");
    assert!(err_test.contains("duplicate test"), "{err_test}");

    // Duplicate across two `--facts` files is also rejected via `E_FACTS_INVALID`.
    let ws = TempCatalog::copy_example("iam-showcase");
    ws.write_binding(
        "rust.yaml",
        "schema_version: 1\nbindings:\n  - ir: App::Security::Iam::password_hasher.argon2_hash\n    impls: [{ lang: rust, file: src/stores.rs, symbol: argon2_hash }]\n",
    );
    let one_sym = r#"{"schema_version":1,"extractor":{"lang":"rust","tool":"t","version":"0.2.0"},"file_unknowns":{},"symbols":[{"symbol":"argon2_hash","file":"src/stores.rs","kind":"fn","deps":[],"tx_scopes":[],"outside_tx_calls":[],"outside_tx_writes":[],"writes":[],"dynamic_writes":false,"error_outcomes":[],"outcomes_complete":true,"unknowns":[]}],"tests":[]}"#;
    let f1 = ws.dir.join("facts1.json");
    let f2 = ws.dir.join("facts2.json");
    fs::write(&f1, one_sym).expect("write f1");
    fs::write(&f2, one_sym).expect("write f2");
    let cat = Catalog::load(&ws.dir).expect("load iam");
    let merge_rep = run_conformance(
        &cat,
        &ConformanceRequest {
            repo_root: ws.dir.clone(),
            facts_files: vec![f1, f2],
            ..ConformanceRequest::default()
        },
    );
    assert_eq!(merge_rep.error_code.as_deref(), Some("E_FACTS_INVALID"));

    // 3. Extreme `u64::MAX` timeout does not overflow `Instant::now() + Duration`.
    let max_timeout_res = run_extractor_subprocess(
        "faro-definitely-missing-extractor-binary-xyz",
        Path::new("."),
        "{}",
        u64::MAX,
    );
    assert!(matches!(
        max_timeout_res,
        Err(ExtractorError::Unavailable(_))
    ));

    // 4. Oversized stdout (>16 MiB) deterministically returns `OutputTooLarge` even when the child
    // ignores SIGPIPE/BrokenPipeError and would otherwise keep running until timeout.
    #[cfg(unix)]
    {
        let py_script = "import signal, sys, time\nsignal.signal(signal.SIGPIPE, signal.SIG_IGN)\nchunk = 'a' * (1024 * 1024)\ntry:\n    for _ in range(18):\n        sys.stdout.write(chunk)\n        sys.stdout.flush()\nexcept OSError:\n    pass\ntime.sleep(5)\n";
        let script_path = ws.dir.join("big_stdout.py");
        fs::write(&script_path, py_script).expect("write big_stdout.py");
        let cmd = format!("python3 \"{}\"", script_path.display());
        let res = run_extractor_subprocess(&cmd, &ws.dir, "{}", 2);
        assert_eq!(res, Err(ExtractorError::OutputTooLarge));
    }
}

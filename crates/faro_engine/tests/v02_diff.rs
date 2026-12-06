//! Integration tests for M6:
//! - `M6a`: `faro_engine::query::diff` (structural, verdict, relaxation, trust-anchor, parse-broken files,
//!   `Impact` static `design_only_invariants`, unified diffs, token budgeting, and `WorkbenchPool::resolve_catalog_pair_with_cwd`).
//! - `M6b`: trace-driven `faro_packet` `scenarios` on `examples/iam-showcase`, `examples/acme-platform`,
//!   live counterexamples, and `@boundary` redaction, plus `save_what_if_proposal` (implicit `"base"`,
//!   `--ns`, promoted `<V>+R1` repair, and fail-closed rejections).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use faro_engine::catalog::Catalog;
use faro_engine::json::{JsonValue, parse_json};
use faro_engine::query::diff::{DiffRequest, diff_catalogs};
use faro_engine::query::packet::{PacketFormat, PacketRequest};
use faro_engine::query::pool::{PoolConfig, WorkbenchPool};
use faro_engine::query::propose::{
    ApproveOptions, SaveWhatIfRequest, approve_proposal, list_proposals, save_what_if_proposal,
};
use faro_engine::query::what_if::{
    CheckRepairsMode, WhatIfDepth, WhatIfRequest, append_saved_proposal_json,
};
use faro_engine::query::{OutputFormat, WorkbenchSession};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "faro_m6_test_{label}_{}_{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("mkdir");
    for entry in fs::read_dir(src).expect("read_dir") {
        let entry = entry.expect("entry");
        let name = entry.file_name();
        if name == "out" || name == "proposals" {
            continue;
        }
        let s = entry.path();
        let d = dst.join(&name);
        if s.is_dir() {
            copy_dir_recursive(&s, &d);
        } else {
            fs::copy(&s, &d).expect("copy file");
        }
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn diff_detects_structural_verdict_relaxation_and_trust_anchor_deltas() {
    let iam_dir = repo_root().join("examples/iam-showcase");
    let cat_a = Catalog::load(&iam_dir).expect("load iam-showcase");

    // Identical catalog fast path: zero normative changes, no regression.
    let same = diff_catalogs(&cat_a, &cat_a, &DiffRequest::default());
    assert!(same.is_ok());
    let same_rep = same.report.expect("report");
    assert_eq!(same_rep.structural.normative_changes, 0);
    assert!(!same_rep.has_regression);
    assert!(same_rep.regression_reasons.is_empty());

    // Regressed copy: unwrap `transaction(iam_db)` into bare steps, wire a new relaxation,
    // and add a new `extern fn` trust anchor.
    let tmp = temp_dir("iam_regressed");
    copy_dir_recursive(&iam_dir, &tmp);
    let iam_file = tmp.join(".faro/app/security/iam.faro");
    let orig = fs::read_to_string(&iam_file).expect("read iam.faro");
    let mutated = orig
        .replace(
            "use std::props::{bounded_counter, no_active_obligations}",
            "use std::props::{bounded_counter, no_active_obligations}\n\nrelaxations {\n  skip_crash: \"Assumes no crash.\"\n}\n\nextern fn verify_hash(a: Bytes(32..64)) -> Bool",
        )
        .replace(
            "max_actors: 2,",
            "max_actors: 2,\n    crash_model: none(relaxed_by: skip_crash),",
        )
        .replace(
            "tx_commit_rotation: transaction(iam_db) {",
            "// unwrapped transaction",
        )
        .replace(
            "      s5_enqueue_outbox: mail_outbox_store.enqueue_notice(user_id: input.user_id)\n    }\n      retry(on: ['DbUnavailable'], max_attempts: 2)\n      catch {\n        'StaleSecurityStamp' | 'DbUnavailable' => rethrow\n      }",
            "    s5_enqueue_outbox: mail_outbox_store.enqueue_notice(user_id: input.user_id)\n      catch {\n        'DbUnavailable' => rethrow\n      }",
        )
        .replace(
            "s3_update_pwd: user_accounts.update_password_guarded(\n        user_id: input.user_id,\n        new_hash: new_hash,\n        expected_stamp: seen_stamp,\n      )",
            "s3_update_pwd: user_accounts.update_password_guarded(\n        user_id: input.user_id,\n        new_hash: new_hash,\n        expected_stamp: seen_stamp,\n      )\n      catch {\n        'StaleSecurityStamp' | 'DbUnavailable' => rethrow\n      }",
        )
        .replace(
            "s4_revoke_sessions: session_store.revoke_user_sessions(user_id: input.user_id)",
            "s4_revoke_sessions: session_store.revoke_user_sessions(user_id: input.user_id)\n      catch {\n        'DbUnavailable' => rethrow\n      }",
        );
    fs::write(&iam_file, mutated).expect("write mutated iam.faro");
    let cat_b = Catalog::load(&tmp).expect("load mutated iam-showcase");

    let prove_res = diff_catalogs(
        &cat_a,
        &cat_b,
        &DiffRequest {
            depth: WhatIfDepth::Prove,
            include_unified_diffs: true,
            format: OutputFormat::Line,
            ..DiffRequest::default()
        },
    );
    assert!(prove_res.is_ok());
    let rep = prove_res.report.expect("prove report");
    assert!(rep.structural.normative_changes > 0);
    assert!(rep.has_regression, "expected regression: {rep:?}");
    assert!(rep.verdicts.verdict_before.starts_with("BOUNDED_OK"));
    assert_eq!(rep.verdicts.verdict_after, "VIOLATED");
    assert!(
        rep.verdicts
            .added_findings
            .iter()
            .any(|f| f.code == "E_INVARIANT_VIOLATED"),
        "expected E_INVARIANT_VIOLATED, got: {:?}",
        rep.verdicts.added_findings
    );
    assert!(
        rep.relaxations
            .added_declared
            .iter()
            .any(|r| r.ends_with("::skip_crash"))
    );
    assert!(
        rep.relaxations
            .added_wired_sites
            .iter()
            .any(|s| s.contains("skip_crash@")),
        "expected added wired relaxation site, got: {:?}",
        rep.relaxations.added_wired_sites
    );
    assert!(
        rep.trust_anchors
            .added_extern_fns
            .iter()
            .any(|e| e.ends_with("::verify_hash")),
        "expected added extern_fn, got: {:?}",
        rep.trust_anchors.added_extern_fns
    );
    assert!(
        rep.structural
            .unified_diffs
            .contains_key(".faro/app/security/iam.faro")
            || rep
                .structural
                .unified_diffs
                .contains_key("app/security/iam.faro")
    );
    assert!(prove_res.rendered.contains("REGRESSION "));
    assert!(prove_res.rendered.contains("TRUST_ANCHOR +extern_fn"));

    // Impact depth must still statically populate `design_only_invariants`.
    let webhook = Catalog::load(&repo_root().join("examples/webhook-showcase")).expect("webhook");
    let impact_out = diff_catalogs(
        &cat_a,
        &webhook,
        &DiffRequest {
            depth: WhatIfDepth::Impact,
            format: OutputFormat::Json,
            ..DiffRequest::default()
        },
    );
    assert!(impact_out.is_ok());
    let impact_rep = impact_out.report.expect("impact report");
    assert!(
        !impact_rep
            .trust_anchors
            .removed_design_only_invariants
            .is_empty()
            || !impact_rep
                .trust_anchors
                .added_design_only_invariants
                .is_empty(),
        "expected static design_only_invariants delta under depth=Impact"
    );
    let parsed_json = parse_json(&impact_out.rendered).expect("valid diff json");
    assert_eq!(
        parsed_json
            .get("hdr")
            .and_then(|h| h.get("depth"))
            .and_then(|d| d.as_str()),
        Some("impact")
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn diff_handles_added_deleted_parse_broken_files_and_unified_diffs() {
    let dir_a = temp_dir("diff_files_a");
    let dir_b = temp_dir("diff_files_b");
    fs::create_dir_all(dir_a.join(".faro/app")).expect("mkdir a");
    fs::create_dir_all(dir_b.join(".faro/app")).expect("mkdir b");
    let manifest = "[catalog]\nname = \"multi\"\nfaro = \"0.2\"\nroot = \".faro\"\n";
    fs::write(dir_a.join("faro.toml"), manifest).expect("manifest a");
    fs::write(dir_b.join("faro.toml"), manifest).expect("manifest b");

    fs::write(
        dir_a.join(".faro/app/shared.faro"),
        "faro 0.2\nnamespace App::Shared\npub component s { pub port ok_p() }\n",
    )
    .expect("shared a");
    fs::write(
        dir_a.join(".faro/app/only_a.faro"),
        "faro 0.2\nnamespace App::OnlyA\npub component a { pub port pa() }\n",
    )
    .expect("only_a");

    // In B: `shared.faro` has a parse error (lands in `diagnostic_sources`, NOT `files`),
    // `only_a.faro` is genuinely deleted, and `only_b.faro` is newly added.
    fs::write(
        dir_b.join(".faro/app/shared.faro"),
        "faro 0.2\nnamespace App::Shared\npub component s { pub port broken( }\n",
    )
    .expect("broken shared b");
    fs::write(
        dir_b.join(".faro/app/only_b.faro"),
        "faro 0.2\nnamespace App::OnlyB\npub component b { pub port pb() }\n",
    )
    .expect("only_b");

    let cat_a = Catalog::load(&dir_a).expect("load a");
    let cat_b = Catalog::load(&dir_b).expect("load b");

    let req = DiffRequest {
        depth: WhatIfDepth::Prove,
        include_unified_diffs: true,
        format: OutputFormat::Json,
        max_tokens: 4000,
        ..DiffRequest::default()
    };
    let r1 = diff_catalogs(&cat_a, &cat_b, &req);
    let r2 = diff_catalogs(&cat_a, &cat_b, &req);
    assert!(r1.is_ok());
    assert_eq!(r1.rendered, r2.rendered, "diff JSON must be byte-identical");

    let rep = r1.report.expect("report");
    assert_eq!(rep.structural.added_files, vec!["app/only_b.faro"]);
    assert_eq!(rep.structural.removed_files, vec!["app/only_a.faro"]);
    assert_eq!(
        rep.structural.modified_files,
        vec!["app/shared.faro"],
        "parse-broken file must appear in modified_files, never removed_files"
    );
    assert!(rep.structural.unified_diffs.contains_key("app/shared.faro"));
    assert!(rep.structural.unified_diffs.contains_key("app/only_a.faro"));
    assert!(rep.structural.unified_diffs.contains_key("app/only_b.faro"));
    assert!(rep.has_regression);
    assert!(
        rep.verdicts
            .added_findings
            .iter()
            .any(|f| f.code == "E_PARSE" && f.location.contains("app/shared.faro:"))
    );

    // Budget error check (`E_BUDGET`) and tight truncation check.
    let bud = diff_catalogs(
        &cat_a,
        &cat_b,
        &DiffRequest {
            max_tokens: 10,
            format: OutputFormat::Json,
            ..DiffRequest::default()
        },
    );
    assert!(bud.budget_error);
    assert!(bud.rendered.contains("E_BUDGET"));

    let tight_line = diff_catalogs(
        &cat_a,
        &cat_b,
        &DiffRequest {
            max_tokens: 90,
            include_unified_diffs: true,
            format: OutputFormat::Line,
            ..DiffRequest::default()
        },
    );
    assert!(tight_line.is_ok());
    assert!(tight_line.truncated_count > 0);

    // Pool pair resolution under workspace roots.
    let mut pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![dir_a.clone(), dir_b.clone()],
        ..PoolConfig::default()
    });
    let pair = pool
        .resolve_catalog_pair_with_cwd(&dir_a.to_string_lossy(), &dir_b.to_string_lossy(), &dir_a)
        .expect("resolve pair");
    assert_eq!(pair.0.manifest.name, "multi");
    assert_eq!(pair.1.manifest.name, "multi");

    let _ = fs::remove_dir_all(&dir_a);
    let _ = fs::remove_dir_all(&dir_b);
}

#[test]
fn packet_scenarios_iam_showcase_emits_stale_stamp_and_crash_window_traces() {
    let tmp = temp_dir("iam_scenarios");
    copy_dir_recursive(&repo_root().join("examples/iam-showcase"), &tmp);
    let cat = Catalog::load(&tmp).expect("load iam");
    let mut session = WorkbenchSession::new(cat);

    let res = session.packet(&PacketRequest {
        target: Some("App::Security::Iam::rotate_password_flow".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(res.is_ok(), "packet failed: {:?}", res.error);
    assert_eq!(res.artifacts.len(), 1);
    let art_path = tmp.join(&res.artifacts[0].path);
    let raw = fs::read_to_string(&art_path).expect("read scenarios json");
    let parsed = parse_json(&raw).expect("valid scenarios json");
    assert_eq!(
        parsed.get("schema_version").and_then(JsonValue::as_usize),
        Some(1)
    );
    let scenarios = parsed
        .get("scenarios")
        .and_then(|v| v.as_array())
        .expect("scenarios array");

    let has_stale_stamp = scenarios.iter().any(|s| {
        s.get("category").and_then(|v| v.as_str()) == Some("stale_stamp")
            && s.get("origin").and_then(|v| v.as_str()) == Some("vacuity_mutant")
            && s.get("mutant")
                .and_then(|v| v.as_str())
                .is_some_and(|m| m.contains("drop_version_check"))
            && s.get("violated_invariant")
                .and_then(|v| v.as_str())
                .is_some_and(|i| i.ends_with("at_most_one_rotation_per_stamp"))
            && s.get("defense").and_then(|v| v.as_str()).is_some()
            && s.get("steps")
                .and_then(|v| v.as_array())
                .is_some_and(|st| !st.is_empty())
    });
    assert!(
        has_stale_stamp,
        "expected stale_stamp vacuity_mutant scenario on iam-showcase: {raw}"
    );

    let has_crash_window = scenarios.iter().any(|s| {
        s.get("category").and_then(|v| v.as_str()) == Some("crash_window")
            && s.get("origin").and_then(|v| v.as_str()) == Some("vacuity_mutant")
            && s.get("mutant")
                .and_then(|v| v.as_str())
                .is_some_and(|m| m.contains("drop_tx_scope(tx_commit_rotation)"))
            && s.get("steps")
                .and_then(|v| v.as_array())
                .is_some_and(|st| !st.is_empty())
    });
    assert!(
        has_crash_window,
        "expected crash_window vacuity_mutant scenario on iam-showcase: {raw}"
    );

    // Checklist linking shares identical scenario IDs and links Txn items cleanly.
    let chk = session.packet(&PacketRequest {
        target: Some("App::Security::Iam::rotate_password_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(chk.is_ok());
    assert_eq!(chk.scenarios.len(), scenarios.len());

    // Ddl skips mutant BFS and still emits valid SQL.
    let ddl = session.packet(&PacketRequest {
        target: Some("App::Security::Iam".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(ddl.is_ok(), "ddl failed: {:?}", ddl.error);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
#[allow(clippy::too_many_lines)]
fn packet_scenarios_acme_platform_and_boundary_redaction() {
    let tmp = temp_dir("acme_scenarios");
    copy_dir_recursive(&repo_root().join("examples/acme-platform"), &tmp);
    let cat = Catalog::load(&tmp).expect("load acme");
    let mut session = WorkbenchSession::new(cat);

    let res = session.packet(&PacketRequest {
        target: Some("App::Security::Authentication::OAuth::refresh_session_flow".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(res.is_ok(), "acme packet failed: {:?}", res.error);
    let raw = fs::read_to_string(tmp.join(&res.artifacts[0].path)).expect("read acme scenarios");
    let parsed = parse_json(&raw).expect("parse acme scenarios");
    let scenarios = parsed
        .get("scenarios")
        .and_then(|v| v.as_array())
        .expect("scenarios");
    let has_lock_race = scenarios.iter().any(|s| {
        s.get("category").and_then(|v| v.as_str()) == Some("concurrency_race")
            && s.get("origin").and_then(|v| v.as_str()) == Some("vacuity_mutant")
            && s.get("mutant").and_then(|v| v.as_str()) == Some("drop_lock_scope")
            && s.get("steps")
                .and_then(|v| v.as_array())
                .is_some_and(|st| !st.is_empty())
    });
    assert!(
        has_lock_race,
        "expected drop_lock_scope concurrency_race on refresh_session_flow: {raw}"
    );

    // `@boundary` redaction test: internal callee ports/machines/invariants must NOT leak.
    let bdir = temp_dir("boundary_redact");
    fs::create_dir_all(bdir.join(".faro/app")).expect("mkdir");
    fs::write(
        bdir.join("faro.toml"),
        "[catalog]\nname = \"redaction\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .expect("manifest");
    fs::write(
        bdir.join(".faro/app/secret.faro"),
        r"faro 0.2

namespace App::Secret

use std::props::bounded_counter

datastore secret_db: relational {
  schema rows {
    [pk] id: Uuid
    status: Enum['Open', 'Done']
  }
}

[per: secret_db.rows.id]
lock internal_secret_lock

invariant secret_internal_inv {
  bounded_counter(hidden_worker.SecretState.writes, 0..1)
}

component hidden_worker {
  [per: secret_db.rows.id, stored_in: secret_db.rows.status, absent: 'Open']
  machine SecretState {
    counter writes: Int(0..2) = 0
    t_go: 'Open' -> 'Done' on secret_mutate { writes += 1 }
    t_dup: 'Done' -> 'Done' on secret_mutate.logic_err('AlreadyDone')
  }

  [writes: [secret_db.rows]]
  port secret_mutate(id: secret_db.rows.id) {
    returns {
      ok: void
        when SecretState.state == 'Open',
      logic_err: [
        'AlreadyDone'
          when SecretState.state == 'Done',
      ],
      env_err: ['DbUnavailable'],
    }
  }
}

[deps: [hidden_worker]]
pub component public_api {
  pub port run_op(id: Uuid) {
    returns {
      ok: void,
      logic_err: ['AlreadyDone'],
      env_err: ['DbUnavailable'],
    }
  }
}

[enforces: [secret_internal_inv]]
pub flow public_flow for public_api.run_op {
  concurrency {
    per: input.id,
    max_actors: 2,
  }

  steps {
    lk_sec: lock(internal_secret_lock) {
      s1_call: hidden_worker.secret_mutate(id: input.id)
        catch {
          'AlreadyDone' | 'DbUnavailable' => rethrow
        }
    }
      return ok()
  }
}
",
    )
    .expect("write secret.faro");

    let bcat = Catalog::load(&bdir).expect("load secret");
    let mut bsess = WorkbenchSession::new(bcat);
    let bres = bsess.packet(&PacketRequest {
        target: Some("App::Secret@boundary".to_owned()),
        default_ns: Some("App::Caller".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(bres.is_ok(), "boundary packet failed: {:?}", bres.error);
    let braw = fs::read_to_string(bdir.join(&bres.artifacts[0].path)).expect("read boundary json");
    for secret in [
        "hidden_worker",
        "secret_mutate",
        "SecretState",
        "secret_internal_inv",
        "internal_secret_lock",
    ] {
        assert!(
            !braw.contains(secret),
            "internal symbol `{secret}` leaked into @boundary scenarios JSON: {braw}"
        );
    }

    // Live Counterexample trace emission on a buggy catalog (`learn/snippets/iam-race-buggy`).
    let buggy_tmp = temp_dir("iam_buggy_cex");
    copy_dir_recursive(
        &repo_root().join("learn/snippets/iam-race-buggy"),
        &buggy_tmp,
    );
    let buggy_cat = Catalog::load(&buggy_tmp).expect("load iam-race-buggy");
    let mut buggy_sess = WorkbenchSession::new(buggy_cat);
    let buggy_res = buggy_sess.packet(&PacketRequest {
        target: Some("App::Iam::rotate_password_flow".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(
        buggy_res.is_ok(),
        "buggy packet failed: {:?}",
        buggy_res.error
    );
    let buggy_raw =
        fs::read_to_string(buggy_tmp.join(&buggy_res.artifacts[0].path)).expect("read buggy json");
    let buggy_json = parse_json(&buggy_raw).expect("parse buggy json");
    let buggy_scenarios = buggy_json
        .get("scenarios")
        .and_then(|v| v.as_array())
        .expect("buggy scenarios");
    assert!(
        buggy_scenarios.iter().any(|s| {
            s.get("origin").and_then(|v| v.as_str()) == Some("counterexample")
                && s.get("steps")
                    .and_then(|v| v.as_array())
                    .is_some_and(|st| !st.is_empty())
        }),
        "expected live counterexample scenario on iam-race-buggy: {buggy_raw}"
    );

    let _ = fs::remove_dir_all(&tmp);
    let _ = fs::remove_dir_all(&bdir);
    let _ = fs::remove_dir_all(&buggy_tmp);
}

#[test]
#[allow(clippy::too_many_lines)]
fn what_if_save_proposal_persists_clean_promoted_ns_and_rejects_unproved() {
    let tmp = temp_dir("save_proposal");
    copy_dir_recursive(&repo_root().join("examples/iam-showcase"), &tmp);
    let cat = Catalog::load(&tmp).expect("load iam");
    let mut session = WorkbenchSession::new(cat);

    // 1. Implicit `"base"` variant with `--ns` saves cleanly and approves cleanly.
    let base_req = WhatIfRequest {
        default_ns: Some("App::Security::Iam".to_owned()),
        shared: vec![
            "set iam_service.rotate_password.description = Rotates user password safely."
                .to_owned(),
        ],
        depth: WhatIfDepth::Prove,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    };
    let base_out = session.what_if(&base_req);
    let saved = save_what_if_proposal(
        &mut session,
        &base_req,
        &base_out,
        &SaveWhatIfRequest {
            title: "Clarify rotate_password doc".to_owned(),
            rationale: "Improve handoff readability".to_owned(),
            open_questions: vec!["Check copy with IAM team?".to_owned()],
            variant_name: None,
        },
    )
    .expect("save base proposal");
    assert_eq!(saved.id, "P-0001");
    assert_eq!(saved.status, "pending");
    assert_eq!(saved.variant, "base");
    assert!(tmp.join(&saved.html_rel_path).is_file());

    // Merged JSON remains a single valid JSON object with updated `hdr.tok_used`.
    let merged = append_saved_proposal_json(&base_out.rendered, Ok(&saved), None);
    let merged_val = parse_json(&merged).expect("valid single merged JSON");
    assert_eq!(
        merged_val
            .get("saved_proposal")
            .and_then(|s| s.get("id"))
            .and_then(|v| v.as_str()),
        Some("P-0001")
    );
    let tok_used = merged_val
        .get("hdr")
        .and_then(|h| h.get("tok_used"))
        .and_then(JsonValue::as_usize)
        .expect("hdr.tok_used");
    assert!(tok_used > 0);

    // Approving the saved proposal succeeds under CAS lockfile.
    let approved = approve_proposal(&tmp, "P-0001", &ApproveOptions::default())
        .expect("approve saved proposal");
    assert_eq!(approved.record.status.as_str(), "approved");

    // 2. Rejections: depth=Impact, --lift active, VIOLATED variant, unknown variant, empty ops.
    let impact_req = WhatIfRequest {
        depth: WhatIfDepth::Impact,
        ..base_req.clone()
    };
    let impact_out = session.what_if(&impact_req);
    let err_impact = save_what_if_proposal(
        &mut session,
        &impact_req,
        &impact_out,
        &SaveWhatIfRequest {
            title: "Should fail".to_owned(),
            ..SaveWhatIfRequest::default()
        },
    )
    .expect_err("impact must fail");
    assert_eq!(err_impact.code, "E_SAVE_REQUIRES_PROVE");
    let merged_err = append_saved_proposal_json(&impact_out.rendered, Err(&err_impact), None);
    let merged_err_val = parse_json(&merged_err).expect("valid error JSON");
    assert_eq!(
        merged_err_val
            .get("save_error")
            .and_then(|s| s.get("code"))
            .and_then(|v| v.as_str()),
        Some("E_SAVE_REQUIRES_PROVE")
    );

    let lift_req = WhatIfRequest {
        assume_lift: vec!["App::Security::Iam::missing".to_owned()],
        ..base_req.clone()
    };
    let lift_out = session.what_if(&lift_req);
    let err_lift = save_what_if_proposal(
        &mut session,
        &lift_req,
        &lift_out,
        &SaveWhatIfRequest {
            title: "Should fail".to_owned(),
            ..SaveWhatIfRequest::default()
        },
    )
    .expect_err("lift must fail");
    assert_eq!(err_lift.code, "E_SAVE_UNSUPPORTED_ASSUME_OVERRIDE");

    let empty_req = WhatIfRequest::default();
    let empty_out = session.what_if(&empty_req);
    let err_empty = save_what_if_proposal(
        &mut session,
        &empty_req,
        &empty_out,
        &SaveWhatIfRequest {
            title: "Empty".to_owned(),
            ..SaveWhatIfRequest::default()
        },
    )
    .expect_err("empty ops must fail");
    assert_eq!(err_empty.code, "E_NO_CHANGES");

    let err_unk = save_what_if_proposal(
        &mut session,
        &base_req,
        &base_out,
        &SaveWhatIfRequest {
            title: "Bad variant".to_owned(),
            variant_name: Some("nonexistent".to_owned()),
            ..SaveWhatIfRequest::default()
        },
    )
    .expect_err("unknown variant must fail");
    assert_eq!(err_unk.code, "E_UNKNOWN_VARIANT");

    // 3. Promoted `--check-repairs` variant saves cleanly!
    let tmp_rep = temp_dir("save_promoted");
    copy_dir_recursive(&repo_root().join("examples/acme-platform"), &tmp_rep);
    let acme_cat = Catalog::load(&tmp_rep).expect("load acme");
    let mut acme_sess = WorkbenchSession::new(acme_cat);
    let mut variants = BTreeMap::new();
    variants.insert(
        "add_err".to_owned(),
        vec!["set payment.charge.logic_err += 'CardBlocked'".to_owned()],
    );
    let repair_req = WhatIfRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        variants,
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::First,
        ..WhatIfRequest::default()
    };
    let repair_out = acme_sess.what_if(&repair_req);
    let promoted_name = repair_out
        .variants
        .iter()
        .find(|v| v.name.contains("+R") && v.verdict.starts_with("BOUNDED_OK"))
        .map(|v| v.name.clone())
        .expect("expected promoted repair variant");
    let saved_promoted = save_what_if_proposal(
        &mut acme_sess,
        &repair_req,
        &repair_out,
        &SaveWhatIfRequest {
            title: "Add CardBlocked with synthesized catch repair".to_owned(),
            variant_name: Some(promoted_name.clone()),
            ..SaveWhatIfRequest::default()
        },
    )
    .expect("save promoted repair");
    assert_eq!(saved_promoted.variant, promoted_name);
    let listed = list_proposals(&tmp_rep, None).expect("list");
    assert_eq!(listed.proposals.len(), 1);
    assert!(listed.proposals[0].ops.len() >= 2);

    let _ = fs::remove_dir_all(&tmp);
    let _ = fs::remove_dir_all(&tmp_rep);
}

#[test]
#[allow(clippy::too_many_lines)]
fn diff_regression_fixes_unknown_diag_only_design_only_and_json_budget() {
    // 1. New `W_UNKNOWN_VERDICT` on top of an already-`VIOLATED` baseline MUST trigger regression,
    //    AND adding/editing diagnostic-only broken files MUST report `normative_changes >= 1`,
    //    AND `design_only_invariants` MUST NOT falsely disappear when catalog B has static errors.
    let dir_a = temp_dir("diff_reg_a");
    let dir_b = temp_dir("diff_reg_b");
    let dir_c = temp_dir("diff_reg_c");
    for d in [&dir_a, &dir_b, &dir_c] {
        fs::create_dir_all(d.join(".faro/app")).expect("mkdir");
        fs::write(
            d.join("faro.toml"),
            "[catalog]\nname = \"reg\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
        )
        .expect("manifest");
    }

    let base_with_design_only = r#"faro 0.2
namespace App::Core

pub component svc {
  pub port step_a()
  pub port entry()
}

pub invariant always_ok_design {
  description: "Design-only placeholder."
  when: always
  assert: true
  design_only: true
}

[enforces: [always_ok_design]]
pub flow main_flow for svc.entry {
  steps {
    s1: svc.step_a()
    return ok()
  }
}
"#;
    let violated_base = r"faro 0.2
namespace App::Core

pub component svc {
  pub port step_a() -> () | logic_err 'Boom'
  pub port entry()
}

pub flow main_flow for svc.entry {
  steps {
    s1: svc.step_a()
    return ok()
  }
}
";
    // A: violated base (unhandled 'Boom')
    fs::write(dir_a.join(".faro/app/core.faro"), violated_base).expect("write a");
    // B: same violated base + new `W_UNKNOWN_VERDICT` (i128 bound overflow)
    let violated_plus_unknown = format!(
        "{violated_base}\npub component extra {{\n  pub port big(x: Int(0..9999999999999999999999999999999999999999))\n}}\n"
    );
    fs::write(dir_b.join(".faro/app/core.faro"), violated_plus_unknown).expect("write b");

    let cat_a = Catalog::load(&dir_a).expect("load a");
    let cat_b = Catalog::load(&dir_b).expect("load b");
    let unk_diff = diff_catalogs(
        &cat_a,
        &cat_b,
        &DiffRequest {
            depth: WhatIfDepth::Impact,
            format: OutputFormat::Json,
            ..DiffRequest::default()
        },
    );
    assert!(unk_diff.is_ok());
    let unk_rep = unk_diff.report.expect("unk report");
    assert_eq!(unk_rep.verdicts.verdict_before, "VIOLATED");
    assert_eq!(unk_rep.verdicts.verdict_after, "VIOLATED");
    assert!(
        unk_rep.has_regression,
        "new W_UNKNOWN_VERDICT on already-VIOLATED baseline must trigger regression: {unk_rep:?}"
    );
    assert!(
        unk_rep
            .regression_reasons
            .iter()
            .any(|r| r.starts_with("new_unknown:W_UNKNOWN_VERDICT:")),
        "expected new_unknown:W_UNKNOWN_VERDICT reason, got: {:?}",
        unk_rep.regression_reasons
    );

    // 2. Design-only invariant preserved across static error in B + diagnostic-only file normative_changes >= 1.
    fs::write(dir_a.join(".faro/app/core.faro"), base_with_design_only).expect("write a2");
    fs::write(dir_c.join(".faro/app/core.faro"), base_with_design_only).expect("write c");
    fs::write(
        dir_c.join(".faro/app/broken.faro"),
        "faro 0.2\nnamespace App::Broken\npub component b { pub port x( }\n",
    )
    .expect("write broken c");
    let cat_a2 = Catalog::load(&dir_a).expect("load a2");
    let cat_c = Catalog::load(&dir_c).expect("load c");
    let broken_diff = diff_catalogs(
        &cat_a2,
        &cat_c,
        &DiffRequest {
            depth: WhatIfDepth::Prove,
            format: OutputFormat::Json,
            ..DiffRequest::default()
        },
    );
    assert!(broken_diff.is_ok());
    let broken_rep = broken_diff.report.expect("broken report");
    assert!(
        broken_rep.structural.normative_changes >= 1,
        "adding parse-broken file must yield normative_changes >= 1"
    );
    assert!(
        broken_rep
            .trust_anchors
            .removed_design_only_invariants
            .is_empty(),
        "static error in B must not falsely report design-only invariants as removed: {:?}",
        broken_rep.trust_anchors.removed_design_only_invariants
    );

    // 3. JSON budget compliance: generous budget has zero phantom truncation; tight budget stays <= cap;
    //    sub-skeleton budget returns `budget_error == true` (`E_BUDGET`).
    let iam = Catalog::load(&repo_root().join("examples/iam-showcase")).expect("iam");
    let acme = Catalog::load(&repo_root().join("examples/acme-platform")).expect("acme");
    let full_json = diff_catalogs(
        &iam,
        &acme,
        &DiffRequest {
            depth: WhatIfDepth::Impact,
            max_tokens: 16_000,
            format: OutputFormat::Json,
            ..DiffRequest::default()
        },
    );
    assert!(full_json.is_ok());
    assert_eq!(full_json.truncated_count, 0);
    assert!(full_json.tok_used <= 16_000);

    let tight_json = diff_catalogs(
        &iam,
        &acme,
        &DiffRequest {
            depth: WhatIfDepth::Impact,
            max_tokens: 420,
            include_unified_diffs: true,
            format: OutputFormat::Json,
            ..DiffRequest::default()
        },
    );
    assert!(tight_json.is_ok(), "rendered: {}", tight_json.rendered);
    assert!(
        tight_json.tok_used <= 420,
        "JSON diff must honor max_tokens: tok_used={} > 420",
        tight_json.tok_used
    );
    assert!(tight_json.truncated_count > 0);
    let parsed_tight = parse_json(&tight_json.rendered).expect("valid tight json");
    assert!(
        parsed_tight
            .get("hdr")
            .and_then(|h| h.get("truncated"))
            .and_then(JsonValue::as_i64)
            .is_some_and(|n| n > 0)
    );

    // Sub-skeleton budgets (both below `MIN_DIFF_JSON_TOKENS` and between `MIN_DIFF_JSON_TOKENS`
    // and the minimal serialized skeleton) must fail honestly with `E_BUDGET`.
    for too_tight in [160usize, 300] {
        let too_small = diff_catalogs(
            &iam,
            &acme,
            &DiffRequest {
                depth: WhatIfDepth::Impact,
                max_tokens: too_tight,
                format: OutputFormat::Json,
                ..DiffRequest::default()
            },
        );
        assert!(
            too_small.budget_error,
            "expected budget_error for {too_tight}"
        );
        assert!(too_small.rendered.contains("E_BUDGET"));
    }

    let _ = fs::remove_dir_all(&dir_a);
    let _ = fs::remove_dir_all(&dir_b);
    let _ = fs::remove_dir_all(&dir_c);
}

#[test]
#[allow(clippy::too_many_lines)]
fn boundary_scenarios_redact_timers_crashes_counters_sources_and_peer_flows() {
    // 1. Timer on internal machine + crash step on internal callee port + counter overflow on internal machine
    //    must NEVER leak internal identifiers under `@boundary`, and crash steps must retain crash prose.
    let tmp = temp_dir("boundary_redaction_deep");
    fs::create_dir_all(tmp.join(".faro/app")).expect("mkdir");
    fs::write(
        tmp.join("faro.toml"),
        "[catalog]\nname = \"bnd\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .expect("manifest");
    fs::write(
        tmp.join(".faro/app/caller.faro"),
        "faro 0.2\nnamespace App::Caller\npub component client { pub port ping() }\n",
    )
    .expect("write caller");

    fs::write(
        tmp.join(".faro/app/vault.faro"),
        r"faro 0.2
namespace App::Vault @boundary

obligation secret_obl

component secret_worker {
  [per: global, states: ['Idle', 'Armed', 'Expired']]
  machine SecretVault {
    counter secret_writes: Int(0..1) = 0
    t_arm: 'Idle' -> 'Armed' on do_secret
    t_ovf: 'Idle' -> 'Idle' on bump_secret { secret_writes += 2 }
    t_ttl: 'Armed' -> 'Expired' on timer(secret_ttl_tick)
  }

  port do_secret() {
    returns {
      ok: void discharges [secret_obl],
    }
  }

  port bump_secret() {
    returns {
      ok: void,
    }
  }
}

[deps: [secret_worker]]
pub component public_api {
  pub port kickoff() {
    returns {
      ok: void creates [secret_obl],
    }
  }
  pub port run_crash()
  pub port run_timer()
  pub port noop()
  pub port run_overflow()
}

invariant no_expired_vault {
  secret_worker.SecretVault.state != 'Expired'
}

pub flow public_crash_flow for public_api.run_crash {
  concurrency {
    per: global,
    max_actors: 1,
  }
  steps {
    s1_kick: public_api.kickoff()
    s2_secret: secret_worker.do_secret()
    return ok()
  }
}

[enforces: [no_expired_vault]]
pub flow public_timer_flow for public_api.run_timer {
  concurrency {
    per: global,
    max_actors: 1,
  }
  steps {
    s1_arm: secret_worker.do_secret()
    s2_noop: public_api.noop()
    return ok()
  }
}

pub flow public_overflow_flow for public_api.run_overflow {
  concurrency {
    per: global,
    max_actors: 1,
  }
  steps {
    s1_bump: secret_worker.bump_secret()
    return ok()
  }
}
",
    )
    .expect("write vault");

    let cat = Catalog::load(&tmp).expect("load vault");
    assert!(
        cat.diagnostics.is_empty(),
        "vault diags: {:?}",
        cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(cat);

    let pkt1 = sess.packet(&PacketRequest {
        target: Some("App::Vault@boundary".to_owned()),
        default_ns: Some("App::Caller".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(pkt1.is_ok(), "pkt1 err: {:?}", pkt1.error);
    let raw1 = fs::read_to_string(tmp.join(&pkt1.artifacts[0].path)).expect("read pkt1 json");
    for forbidden in [
        "secret_ttl_tick",
        "SecretVault",
        "secret_writes",
        "secret_worker",
        "do_secret",
        "bump_secret",
        "secret_obl",
        "no_expired_vault",
    ] {
        assert!(
            !raw1.contains(forbidden),
            "@boundary scenario leaked `{forbidden}`:\n{raw1}"
        );
    }
    assert!(
        raw1.contains("actor crashed"),
        "expected crash step to preserve `actor crashed` wording:\n{raw1}"
    );
    assert!(
        raw1.contains("timer <internal>"),
        "expected internal timer step to be redacted as `timer <internal>`:\n{raw1}"
    );

    // Also test internal machine counter overflow triggered via a `pub port` (where `port_vis == true`
    // so `sanitize_action_backticks` must catch the internal machine counter name).
    let tmp_ovf = temp_dir("boundary_counter_overflow");
    fs::create_dir_all(tmp_ovf.join(".faro/app")).expect("mkdir");
    fs::write(
        tmp_ovf.join("faro.toml"),
        "[catalog]\nname = \"ovfbnd\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .expect("manifest");
    fs::write(
        tmp_ovf.join(".faro/app/caller.faro"),
        "faro 0.2\nnamespace App::Caller\npub component client { pub port ping() }\n",
    )
    .expect("write caller");
    fs::write(
        tmp_ovf.join(".faro/app/ovf.faro"),
        r"faro 0.2
namespace App::Ovf @boundary

pub component pub_api {
  [per: global, states: ['Idle']]
  machine SecretCounterMach {
    counter secret_writes: Int(0..1) = 0
    t_ovf: 'Idle' -> 'Idle' on push_overflow { secret_writes += 2 }
  }

  pub port push_overflow()
  pub port run_overflow()
}

pub flow public_overflow_flow for pub_api.run_overflow {
  concurrency {
    per: global,
    max_actors: 1,
  }
  steps {
    s1_bump: pub_api.push_overflow()
    return ok()
  }
}
",
    )
    .expect("write ovf");
    let cat_ovf = Catalog::load(&tmp_ovf).expect("load ovf");
    assert!(
        cat_ovf.diagnostics.is_empty(),
        "ovf diags: {:?}",
        cat_ovf.diagnostics
    );
    let mut sess_ovf = WorkbenchSession::new(cat_ovf);
    let pkt_ovf = sess_ovf.packet(&PacketRequest {
        target: Some("App::Ovf@boundary".to_owned()),
        default_ns: Some("App::Caller".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(pkt_ovf.is_ok(), "pkt_ovf err: {:?}", pkt_ovf.error);
    let raw_ovf =
        fs::read_to_string(tmp_ovf.join(&pkt_ovf.artifacts[0].path)).expect("read pkt_ovf json");
    assert!(
        raw_ovf.contains("counter `<internal>` overflowed"),
        "expected internal counter overflow to redact machine.counter:\n{raw_ovf}"
    );
    for forbidden in ["SecretCounterMach", "secret_writes"] {
        assert!(
            !raw_ovf.contains(forbidden),
            "@boundary overflow scenario leaked `{forbidden}`:\n{raw_ovf}"
        );
    }

    // 2. `pub source` dispatching into an internal port violating `requires` must redact target port.
    let tmp_src = temp_dir("boundary_src_requires");
    fs::create_dir_all(tmp_src.join(".faro/app")).expect("mkdir");
    fs::write(
        tmp_src.join("faro.toml"),
        "[catalog]\nname = \"srcbnd\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .expect("manifest");
    fs::write(
        tmp_src.join(".faro/app/caller.faro"),
        "faro 0.2\nnamespace App::Caller\npub component client { pub port ping() }\n",
    )
    .expect("write caller");
    fs::write(
        tmp_src.join(".faro/app/hook.faro"),
        r#"faro 0.2
namespace App::Hook @boundary

relaxations {
  no_crash: "No crash."
}

component hidden_sink {
  [per: global, states: ['Ready', 'InFlight', 'Done']]
  machine JobSlot {
    t_disp: 'Ready' -> 'InFlight' on hidden_consume
    t_ack: 'InFlight' -> 'Done' on hidden_ack
  }

  port hidden_consume() {
    requires: JobSlot.state == 'Done'
    returns { ok: void }
  }

  port hidden_ack()
}

[deps: [hidden_sink]]
pub component pub_entry_api {
  pub port handle()
}

[
  invokes: pub_entry_api.handle,
  slots: hidden_sink.JobSlot,
  dispatch: hidden_sink.hidden_consume,
  per: global,
  max_events: 1,
  max_duplicates: 0,
  recurring: true,
]
pub source pub_queue

pub flow hook_flow for pub_entry_api.handle {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    s1: hidden_sink.hidden_ack()
    return ok()
  }
}
"#,
    )
    .expect("write src");
    let cat_src = Catalog::load(&tmp_src).expect("load src");
    assert!(
        cat_src.diagnostics.is_empty(),
        "src diags: {:?}",
        cat_src.diagnostics
    );
    let mut sess_src = WorkbenchSession::new(cat_src);
    let pkt_src = sess_src.packet(&PacketRequest {
        target: Some("App::Hook@boundary".to_owned()),
        default_ns: Some("App::Caller".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(pkt_src.is_ok(), "pkt_src err: {:?}", pkt_src.error);
    let raw_src =
        fs::read_to_string(tmp_src.join(&pkt_src.artifacts[0].path)).expect("read pkt_src json");
    assert!(
        raw_src.contains("dispatch <internal> violated port.requires"),
        "expected redacted source dispatch requires step:\n{raw_src}"
    );
    for forbidden in ["hidden_sink", "hidden_consume", "hidden_ack", "JobSlot"] {
        assert!(
            !raw_src.contains(forbidden),
            "@boundary source dispatch leaked `{forbidden}`:\n{raw_src}"
        );
    }

    // 3. `pub flow` conflicting with an internal peer flow holding a transaction block:
    //    mutant labels (`drop_tx_scope`, `skip_step`) for the internal peer must NOT leak under `@boundary`.
    let tmp_peer = temp_dir("boundary_peer_tx");
    fs::create_dir_all(tmp_peer.join(".faro/app")).expect("mkdir");
    fs::write(
        tmp_peer.join("faro.toml"),
        "[catalog]\nname = \"peerbnd\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .expect("manifest");
    fs::write(
        tmp_peer.join(".faro/app/caller.faro"),
        "faro 0.2\nnamespace App::Caller\npub component client { pub port ping() }\n",
    )
    .expect("write caller");
    fs::write(
        tmp_peer.join(".faro/app/peer.faro"),
        r"faro 0.2
namespace App::Peer @boundary

pub datastore app_db: relational {
  [writable_by_components: [peer_svc]]
  schema s1 {
    [pk] id: Uuid
    status: Enum['A', 'B']
  }

  [writable_by_components: [peer_svc]]
  schema s2 {
    [pk] id: Uuid
    status: Enum['A', 'B']
  }
}

pub component pub_svc {
  pub port read_only()
  pub port entry_port(id: Uuid)
}

component peer_svc {
  [per: app_db.s1.id, stored_in: app_db.s1.status, absent: 'A']
  machine M1 {
    t_go: 'A' -> 'B' on step_one
  }

  [per: app_db.s2.id, stored_in: app_db.s2.status, absent: 'A']
  machine M2 {
    t_go: 'A' -> 'B' on step_two
  }

  port peer_entry(id: Uuid) {
    returns {
      ok: void,
      env_err: ['DbUnavailable'],
    }
  }

  [writes: [app_db.s1]]
  port step_one(id: Uuid) {
    returns {
      ok: void,
      env_err: ['DbUnavailable'],
    }
  }

  [writes: [app_db.s2]]
  port step_two(id: Uuid) {
    returns {
      ok: void,
      env_err: ['DbUnavailable'],
    }
  }
}

pub invariant m1_matches_m2 {
  (peer_svc.M1.state == 'B' implies peer_svc.M2.state == 'B') && (peer_svc.M2.state == 'B' implies peer_svc.M1.state == 'B')
}

[enforces: [m1_matches_m2]]
pub flow pub_entry for pub_svc.entry_port {
  concurrency {
    per: input.id,
    max_actors: 2,
    conflicts: [internal_peer_flow],
  }
  steps {
    s_pub: pub_svc.read_only()
    return ok()
  }
}

[enforces: [m1_matches_m2]]
flow internal_peer_flow for peer_svc.peer_entry {
  concurrency {
    per: input.id,
    max_actors: 2,
    conflicts: [pub_entry],
  }
  steps {
    secret_peer_tx: transaction(app_db) {
      secret_step_1: peer_svc.step_one(id: input.id)
      secret_step_2: peer_svc.step_two(id: input.id)
    }
      catch {
        'DbUnavailable' => rethrow
      }
    return ok()
  }
}
",
    )
    .expect("write peer");
    let cat_peer = Catalog::load(&tmp_peer).expect("load peer");
    assert!(
        cat_peer.diagnostics.is_empty(),
        "peer diags: {:?}",
        cat_peer.diagnostics
    );
    let mut sess_peer = WorkbenchSession::new(cat_peer);
    let pkt_peer = sess_peer.packet(&PacketRequest {
        target: Some("App::Peer@boundary".to_owned()),
        default_ns: Some("App::Caller".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(pkt_peer.is_ok(), "pkt_peer err: {:?}", pkt_peer.error);
    let raw_peer =
        fs::read_to_string(tmp_peer.join(&pkt_peer.artifacts[0].path)).expect("read pkt_peer json");
    assert!(
        raw_peer.contains("drop_tx_scope(<internal>)"),
        "expected redacted peer-flow drop_tx_scope mutant:\n{raw_peer}"
    );
    for forbidden in [
        "secret_peer_tx",
        "secret_step_1",
        "secret_step_2",
        "internal_peer_flow",
        "peer_svc",
    ] {
        assert!(
            !raw_peer.contains(forbidden),
            "@boundary peer-flow mutant leaked `{forbidden}`:\n{raw_peer}"
        );
    }

    let _ = fs::remove_dir_all(&tmp);
    let _ = fs::remove_dir_all(&tmp_ovf);
    let _ = fs::remove_dir_all(&tmp_src);
    let _ = fs::remove_dir_all(&tmp_peer);
}

#[test]
#[allow(clippy::too_many_lines)]
fn checklist_idem_prefers_concurrency_race_over_guard_boundary() {
    let tmp = temp_dir("checklist_idem_cat");
    fs::create_dir_all(tmp.join(".faro/app")).expect("mkdir");
    fs::write(
        tmp.join("faro.toml"),
        "[catalog]\nname = \"idemchk\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .expect("manifest");
    fs::write(
        tmp.join(".faro/app/pay.faro"),
        r"faro 0.2
namespace App::Pay

use std::props::bounded_counter

pub component billing {
  [per: global, states: ['Init', 'Charged']]
  machine Ledger {
    counter charges: Int(0..2) = 0
    t_apply: ['Init', 'Charged'] -> 'Charged' on charge { charges += 1 }
  }

  [idempotent_by: [charge_id]]
  pub port charge(charge_id: Uuid, amount: Int(1..1000)) {
    returns {
      ok: void,
      env_err: ['Timeout'],
    }
  }

  pub port checkout(charge_id: Uuid, amount: Int(1..1000)) {
    returns {
      ok: void,
      env_err: ['Timeout'],
    }
  }
}

pub invariant single_charge {
  bounded_counter(billing.Ledger.charges, 0..1)
}

[enforces: [single_charge]]
pub flow pay_flow for billing.checkout {
  concurrency {
    per: input.charge_id,
    max_actors: 2,
  }
  steps {
    s1: billing.charge(charge_id: input.charge_id, amount: input.amount)
      retry(on: ['Timeout'], max_attempts: 2)
      catch {
        'Timeout' => rethrow
      }
    return ok()
  }
}
",
    )
    .expect("write pay");

    let cat = Catalog::load(&tmp).expect("load pay");
    assert!(
        cat.diagnostics.is_empty(),
        "pay diags: {:?}",
        cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(cat);
    let scen_pkt = sess.packet(&PacketRequest {
        target: Some("App::Pay::pay_flow".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(scen_pkt.is_ok(), "scen err: {:?}", scen_pkt.error);
    let scen_raw =
        fs::read_to_string(tmp.join(&scen_pkt.artifacts[0].path)).expect("read scen json");
    let scen_parsed = parse_json(&scen_raw).expect("valid scen json");
    let scenarios = scen_parsed
        .get("scenarios")
        .and_then(JsonValue::as_array)
        .expect("scenarios array");
    let race_ids: Vec<&str> = scenarios
        .iter()
        .filter(|s| s.get("category").and_then(JsonValue::as_str) == Some("concurrency_race"))
        .filter_map(|s| s.get("id").and_then(JsonValue::as_str))
        .collect();
    assert!(
        !race_ids.is_empty(),
        "expected concurrency_race scenario for idempotent port: {scen_raw}"
    );
    let has_guard = scenarios
        .iter()
        .any(|s| s.get("category").and_then(JsonValue::as_str) == Some("guard_boundary"));
    assert!(
        has_guard,
        "expected guard_boundary scenario on billing.charge to exercise priority over fallback: {scen_raw}"
    );

    let pkt = sess.packet(&PacketRequest {
        target: Some("App::Pay::pay_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Json,
        max_tokens: 16_000,
        ..PacketRequest::default()
    });
    assert!(pkt.is_ok(), "pkt err: {:?}", pkt.error);
    let parsed = parse_json(&pkt.rendered).expect("valid checklist json");
    let items = parsed
        .get("items")
        .and_then(JsonValue::as_array)
        .expect("items array");
    let idem_item = items
        .iter()
        .find(|it| it.get("kind").and_then(JsonValue::as_str) == Some("idem"))
        .expect("expected idem checklist item");
    let linked_test = idem_item
        .get("test")
        .and_then(JsonValue::as_str)
        .expect("idem item must link a test");
    assert!(
        race_ids.contains(&linked_test),
        "Idem checklist item must link concurrency_race ({race_ids:?}), got `{linked_test}`"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
#[allow(clippy::too_many_lines)]
fn boundary_redacts_internal_ports_even_when_steps_named_crash_deadlock_or_dispatch() {
    let tmp = temp_dir("boundary_step_name_spoof");
    fs::create_dir_all(tmp.join(".faro/app")).expect("mkdir");
    fs::write(
        tmp.join("faro.toml"),
        "[catalog]\nname = \"spoof\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .expect("manifest");
    fs::write(
        tmp.join(".faro/app/caller.faro"),
        "faro 0.2\nnamespace App::Caller\npub component client { pub port ping() }\n",
    )
    .expect("write caller");
    fs::write(
        tmp.join(".faro/app/spoof.faro"),
        r"faro 0.2
namespace App::Spoof @boundary

component hidden_worker {
  [per: global, states: ['Ready', 'InFlight', 'Done']]
  machine HiddenSlot {
    t_disp: 'Ready' -> 'InFlight' on hidden_dispatch
    t_s1: 'InFlight' -> 'Done' on hidden_step
  }

  port hidden_dispatch()
  port hidden_step() {
    requires: HiddenSlot.state == 'Done'
    returns { ok: void }
  }
}

[deps: [hidden_worker]]
pub component pub_api {
  pub port entry()
  pub port direct()
}

[
  invokes: pub_api.entry,
  slots: hidden_worker.HiddenSlot,
  dispatch: hidden_worker.hidden_dispatch,
  per: global,
  max_events: 1,
  max_duplicates: 0,
  recurring: true,
]
pub source pub_src

pub flow spoof_source_flow for pub_api.entry {
  concurrency {
    per: global,
    max_actors: 1,
  }
  steps {
    dispatch: hidden_worker.hidden_step()
    return ok()
  }
}

pub flow spoof_crash_deadlock_flow for pub_api.direct {
  concurrency {
    per: global,
    max_actors: 1,
  }
  steps {
    crash: hidden_worker.hidden_step()
    deadlock: hidden_worker.hidden_step()
    return ok()
  }
}
",
    )
    .expect("write spoof");

    let cat = Catalog::load(&tmp).expect("load spoof");
    assert!(cat.diagnostics.is_empty(), "diags: {:?}", cat.diagnostics);
    let mut sess = WorkbenchSession::new(cat);
    let pkt = sess.packet(&PacketRequest {
        target: Some("App::Spoof@boundary".to_owned()),
        default_ns: Some("App::Caller".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(pkt.is_ok(), "pkt err: {:?}", pkt.error);
    let raw = fs::read_to_string(tmp.join(&pkt.artifacts[0].path)).expect("read json");
    for forbidden in [
        "hidden_worker",
        "hidden_step",
        "hidden_dispatch",
        "HiddenSlot",
    ] {
        assert!(
            !raw.contains(forbidden),
            "step named crash/deadlock/dispatch bypassed @boundary redaction and leaked `{forbidden}`:\n{raw}"
        );
    }
    assert!(
        raw.contains("A0 crash <internal>") && raw.contains("A0 dispatch <internal>"),
        "expected exact FlowPort redaction on steps named crash/dispatch:\n{raw}"
    );

    // Hidden internal port `logic_err` / `env_err` tags caught inside `@boundary` must not leak.
    let tmp_err = temp_dir("boundary_hidden_err_tags");
    fs::create_dir_all(tmp_err.join(".faro/app")).expect("mkdir");
    fs::write(
        tmp_err.join("faro.toml"),
        "[catalog]\nname = \"errtag\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .expect("manifest");
    fs::write(
        tmp_err.join(".faro/app/caller.faro"),
        "faro 0.2\nnamespace App::Caller\npub component client { pub port ping() }\n",
    )
    .expect("write caller");
    fs::write(
        tmp_err.join(".faro/app/errtag.faro"),
        r"faro 0.2
namespace App::Errtag @boundary

component secret_hsm {
  port check_key() {
    returns {
      ok: void,
      logic_err: ['SecretKeyExpired'],
      env_err: ['InternalHsmDown'],
    }
  }
}

[deps: [secret_hsm]]
pub component pub_api {
  pub port verify() {
    returns {
      ok: void,
      logic_err: ['AccessDenied'],
      env_err: ['ServiceUnavailable'],
    }
  }
}

pub flow verify_flow for pub_api.verify {
  concurrency {
    per: global,
    max_actors: 1,
  }
  steps {
    s1: secret_hsm.check_key()
      catch {
        'SecretKeyExpired' => return logic_err('AccessDenied')
        'InternalHsmDown' => return env_err('ServiceUnavailable')
      }
    return ok()
  }
}
",
    )
    .expect("write vault");
    let cat_err = Catalog::load(&tmp_err).expect("load errtag");
    assert!(
        cat_err.diagnostics.is_empty(),
        "diags: {:?}",
        cat_err.diagnostics
    );
    let mut sess_err = WorkbenchSession::new(cat_err);
    let pkt_err = sess_err.packet(&PacketRequest {
        target: Some("App::Errtag@boundary".to_owned()),
        default_ns: Some("App::Caller".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(pkt_err.is_ok(), "pkt_err: {:?}", pkt_err.error);
    let raw_err =
        fs::read_to_string(tmp_err.join(&pkt_err.artifacts[0].path)).expect("read err json");
    for forbidden in [
        "SecretKeyExpired",
        "InternalHsmDown",
        "secret_hsm",
        "check_key",
    ] {
        assert!(
            !raw_err.contains(forbidden),
            "hidden port error tag `{forbidden}` leaked across @boundary:\n{raw_err}"
        );
    }
    assert!(
        raw_err.contains("A0 s1 <internal> -> logic_err <internal>")
            && raw_err.contains("A0 s1 <internal> -> env_err <internal>"),
        "expected redacted hidden-port logic_err/env_err outcomes:\n{raw_err}"
    );
    assert!(
        raw_err.contains("logic_err('AccessDenied')")
            && raw_err.contains("env_err('ServiceUnavailable')"),
        "expected public mapped outcomes to remain visible:\n{raw_err}"
    );

    let _ = fs::remove_dir_all(&tmp);
    let _ = fs::remove_dir_all(&tmp_err);
}

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use faro_engine::catalog::Catalog;
use faro_engine::query::slice::{SliceInclude, SliceRequest, SliceView};
use faro_engine::query::what_if::{WhatIfDepth, WhatIfRequest};
use faro_engine::query::{OutputFormat, WorkbenchSession};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn load_acme() -> Catalog {
    Catalog::load(&repo_root().join("examples/acme-platform")).expect("load acme-platform")
}

fn load_self() -> Catalog {
    Catalog::load(&repo_root().join("examples/faro-self")).expect("load faro-self")
}

#[test]
#[allow(clippy::too_many_lines)]
fn faro_slice_supports_radius_boundary_budget_errors_and_determinism() {
    let mut session = WorkbenchSession::new(load_acme());

    // 1. Targeted slice radius=1 on payment.refundPayment + refund_flow
    let req = SliceRequest {
        targets: vec![
            "App::Commerce::Checkout::payment.refundPayment".to_owned(),
            "refund_flow".to_owned(),
        ],
        radius: 1,
        max_tokens: 1500,
        format: OutputFormat::Line,
        ..SliceRequest::default()
    };
    let r1 = session.slice(&req);
    let r2 = session.slice(&req);
    assert!(r1.is_ok());
    assert_eq!(
        r1.rendered, r2.rendered,
        "slice output must be byte-deterministic"
    );
    assert!(r1.tok_used <= 1500);
    assert!(r1.rendered.starts_with("FARO slice dom=acme-platform"));
    assert!(
        r1.rendered
            .lines()
            .next()
            .is_some_and(|hdr| hdr.contains(&format!("tok={}", r1.tok_used))),
        "header tok should match SliceResult.tok_used ({}): {}",
        r1.tok_used,
        r1.rendered.lines().next().unwrap_or("")
    );
    assert!(
        r1.nodes
            .iter()
            .any(|n| n.id.ends_with("payment.refundPayment"))
    );
    assert!(r1.nodes.iter().any(|n| n.id.ends_with("refund_flow")));

    // 1b. Cross-namespace aliased import edge (`Auth::oauth_service.verifyAccessToken`) is resolved
    // at radius=1 from `checkout_flow`!
    let cross_ns = session.slice(&SliceRequest {
        targets: vec!["App::Commerce::Checkout::checkout_flow".to_owned()],
        radius: 1,
        max_tokens: 2000,
        format: OutputFormat::Line,
        ..SliceRequest::default()
    });
    assert!(cross_ns.is_ok());
    assert!(
        cross_ns.nodes.iter().any(
            |n| n.id == "App::Security::Authentication::OAuth::oauth_service.verifyAccessToken"
        ),
        "expected cross-namespace aliased import edge to oauth_service.verifyAccessToken, got {:?}",
        cross_ns.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    // 2. Hard token budget truncation (never aborts, emits more cursor)
    let tight = SliceRequest {
        targets: Vec::new(),
        radius: 1,
        max_tokens: 120,
        format: OutputFormat::Line,
        ..SliceRequest::default()
    };
    let rt = session.slice(&tight);
    assert!(rt.is_ok());
    assert!(rt.tok_used <= 120, "tok_used={} exceeded 120", rt.tok_used);
    assert!(rt.truncated_count > 0);
    assert!(rt.more_cursor.is_some());

    // 3. Budget below minimum (80) emits E_BUDGET
    let too_small = SliceRequest {
        max_tokens: 40,
        ..SliceRequest::default()
    };
    let rs = session.slice(&too_small);
    assert!(!rs.is_ok());
    assert_eq!(rs.errors[0].code, "E_BUDGET");

    // 4. Unknown target emits E_UNKNOWN_ID with nearest suggestions
    let bad_target = SliceRequest {
        targets: vec!["refund_flw".to_owned()],
        format: OutputFormat::Json,
        ..SliceRequest::default()
    };
    let rb = session.slice(&bad_target);
    assert!(!rb.is_ok());
    assert_eq!(rb.errors[0].code, "E_UNKNOWN_ID");
    assert!(
        rb.errors[0]
            .nearest
            .iter()
            .any(|n| n.contains("refund_flow")),
        "expected nearest to suggest refund_flow, got {:?}",
        rb.errors[0].nearest
    );
    assert!(rb.rendered.contains("\"code\":\"E_UNKNOWN_ID\""));

    // 5. Boundary view filters to public declarations only AND excludes internal machines/ports
    // inside `pub component`!
    let mut only_contracts = BTreeSet::new();
    only_contracts.insert(SliceInclude::Contracts);
    let boundary = SliceRequest {
        targets: vec!["App::Commerce::Checkout".to_owned()],
        radius: 0,
        include: only_contracts,
        view: SliceView::Boundary,
        format: OutputFormat::Json,
        ..SliceRequest::default()
    };
    let rbound = session.slice(&boundary);
    assert!(rbound.is_ok());
    assert!(rbound.nodes.iter().all(|n| n.public));
    assert!(
        !rbound
            .nodes
            .iter()
            .any(|n| n.id.contains("HoldLifecycle") || n.id.contains("ChargeLifecycle")),
        "view: boundary must not leak internal machines inside pub components: {:?}",
        rbound.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );
    assert!(rbound.rendered.contains("\"nodes\":["));

    // 6. `@boundary` target suffix also enforces boundary filtering even when `view == Full`.
    let at_boundary = session.slice(&SliceRequest {
        targets: vec!["App::Commerce::Checkout@boundary".to_owned()],
        radius: 0,
        view: SliceView::Full,
        format: OutputFormat::Line,
        ..SliceRequest::default()
    });
    assert!(at_boundary.is_ok());
    assert!(at_boundary.nodes.iter().all(|n| n.public));
    assert!(
        !at_boundary
            .nodes
            .iter()
            .any(|n| n.id.contains("HoldLifecycle"))
    );
}

#[test]
fn faro_slice_enforces_token_cap_with_cycles_and_default_ns_scoping() {
    // Catalog with component cycle + two namespaces sharing a local component name `svc`.
    let cat = Catalog::from_sources(
        "cycle_scope_lab",
        &[
            (
                "app/a.faro",
                r"namespace App::A
pub component svc deps [other] {
  internal port secret() -> Unit effects [pure] atomic none
  pub port ping() -> Unit effects [pure] atomic none
}
pub component other deps [svc] {
  pub port pong() -> Unit effects [pure] atomic none
}
",
            ),
            (
                "app/b.faro",
                r"namespace App::B
pub component svc {
  pub port b_ping() -> Unit effects [pure] atomic none
}
",
            ),
        ],
    );
    let mut session = WorkbenchSession::new(cat);

    // 1. `default_ns: App::B` with target `svc` resolves to `App::B::svc.*`, never leaking `App::A::svc.*`.
    let scoped = session.slice(&SliceRequest {
        targets: vec!["svc".to_owned()],
        default_ns: Some("App::B".to_owned()),
        radius: 0,
        max_tokens: 500,
        ..SliceRequest::default()
    });
    assert!(scoped.is_ok());
    assert!(
        scoped.nodes.iter().any(|n| n.id == "App::B::svc.b_ping"),
        "expected App::B::svc.b_ping, got {:?}",
        scoped.nodes
    );
    assert!(
        !scoped.nodes.iter().any(|n| n.id.starts_with("App::A::")),
        "default_ns leaked App::A nodes: {:?}",
        scoped.nodes
    );

    // 2. Tight budget (`max_tokens: 80`) with cycles still strictly obeys `tok_used <= 80` (or emits E_BUDGET).
    let tight_line = session.slice(&SliceRequest {
        max_tokens: 80,
        format: OutputFormat::Line,
        ..SliceRequest::default()
    });
    if tight_line.is_ok() {
        assert!(
            tight_line.tok_used <= 80,
            "line tok_used={} exceeded 80",
            tight_line.tok_used
        );
    } else {
        assert_eq!(tight_line.errors[0].code, "E_BUDGET");
    }

    let tight_json = session.slice(&SliceRequest {
        max_tokens: 80,
        format: OutputFormat::Json,
        ..SliceRequest::default()
    });
    if tight_json.is_ok() {
        assert!(
            tight_json.tok_used <= 80,
            "json tok_used={} exceeded 80",
            tight_json.tok_used
        );
    } else {
        assert_eq!(tight_json.errors[0].code, "E_BUDGET");
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn faro_what_if_applies_opline_mutants_compares_variants_and_protects_base() {
    let base_cat = load_acme();
    let orig_digest = base_cat.semantic_digest();
    let mut session = WorkbenchSession::new(base_cat);

    // 1. Stale base detection (E_STALE_BASE) rejects mismatched, empty, and short (<7) prefixes.
    for bad_base in ["deadbeef", "", "a", &orig_digest[..6]] {
        let stale = session.what_if(&WhatIfRequest {
            base: Some(bad_base.to_owned()),
            ..WhatIfRequest::default()
        });
        assert!(
            stale.stale_base.is_some(),
            "expected E_STALE_BASE for base `{bad_base}`"
        );
        assert!(stale.rendered.contains("E_STALE_BASE"));
    }

    // 1b. Budget below minimum (80) emits E_BUDGET cleanly.
    let small_budget = session.what_if(&WhatIfRequest {
        max_tokens: 40,
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(small_budget.budget_error);
    assert!(small_budget.rendered.contains("E_BUDGET"));

    // 2. Multi-variant comparison: safe vs S2 (drop hold_locks) vs C4 (lock across external I/O)
    let mut variants = BTreeMap::new();
    variants.insert("safe".to_owned(), Vec::new());
    variants.insert(
        "drop_lock".to_owned(),
        vec![
            "del App::Security::Authentication::OAuth::refresh_session_flow.hold_locks".to_owned(),
        ],
    );
    variants.insert(
        "lock_io".to_owned(),
        vec![
            "set App::Commerce::Checkout::refund_flow.hold_locks = order_row from r2_begin_refund to r5_complete_refund".to_owned(),
        ],
    );
    let compare_query = WhatIfRequest {
        base: Some(orig_digest[..7].to_owned()),
        variants,
        depth: WhatIfDepth::Prove,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    };
    let compare_out = session.what_if(&compare_query);
    let compare_out2 = session.what_if(&compare_query);
    assert_eq!(
        compare_out.rendered, compare_out2.rendered,
        "what_if must be byte-deterministic"
    );
    assert_eq!(
        session.base_digest(),
        orig_digest,
        "base catalog must never be mutated"
    );
    let cmp = compare_out.compare.as_ref().expect("comparison matrix");
    assert_eq!(cmp.pick, "safe");
    let drop_v = compare_out
        .variants
        .iter()
        .find(|v| v.name == "drop_lock")
        .expect("drop_lock");
    assert_eq!(drop_v.verdict, "VIOLATED");
    assert!(
        drop_v
            .findings
            .iter()
            .any(|f| f.code == "E_INVARIANT_VIOLATED"
                && f.message.contains("single_commit_per_epoch"))
    );
    let lock_io_v = compare_out
        .variants
        .iter()
        .find(|v| v.name == "lock_io")
        .expect("lock_io");
    assert_eq!(lock_io_v.locks_over_io, 1);
    assert!(
        lock_io_v
            .findings
            .iter()
            .any(|f| f.code == "E_LOCK_HELD_ACROSS_EXTERNAL_IO")
    );

    // 3. Hard token cap (R2) holds in BOTH Line and JSON formats even under tight budgets.
    let tight_line = session.what_if(&WhatIfRequest {
        base: Some(orig_digest[..7].to_owned()),
        variants: compare_query.variants.clone(),
        depth: WhatIfDepth::Prove,
        max_tokens: 120,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(
        tight_line.tok_used <= 120,
        "what_if line tok_used={} exceeded 120",
        tight_line.tok_used
    );
    assert!(
        tight_line.rendered.contains("pick=safe"),
        "priority truncation should retain compare/pick summary: {}",
        tight_line.rendered
    );

    let tight_json = session.what_if(&WhatIfRequest {
        base: Some(orig_digest[..7].to_owned()),
        variants: compare_query.variants,
        depth: WhatIfDepth::Prove,
        max_tokens: 220,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(
        tight_json.tok_used <= 220,
        "what_if json tok_used={} exceeded 220",
        tight_json.tok_used
    );
    assert!(tight_json.rendered.starts_with('{') && tight_json.rendered.ends_with('}'));
    assert!(tight_json.rendered.contains("\"tok_used\":"));
    assert!(tight_json.rendered.contains("\"truncated\":"));
}

#[test]
fn faro_what_if_enforces_impact_pattern_owned_dangling_and_parse_guards() {
    let mut session = WorkbenchSession::new(load_acme());

    // 1. Cross-namespace impact (X1: verifyAccessToken.env += 'IdpUnavailable') in fast impact mode
    let x1_res = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        shared: vec!["set oauth_service.verifyAccessToken.env += 'IdpUnavailable'".to_owned()],
        depth: WhatIfDepth::Impact,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert_eq!(x1_res.variants[0].verdict, "VIOLATED");
    let unhandled_count = x1_res.variants[0]
        .findings
        .iter()
        .filter(|f| f.code == "E_UNHANDLED_PORT_OUTCOME")
        .count();
    assert!(
        unhandled_count >= 2,
        "expected cross-ns blast radius across checkout + refund, got {:?}",
        x1_res.variants[0].findings
    );

    // 2. `E_PATTERN_OWNED` protection on synthesized macro/pattern items (direct, comp-qualified,
    // enclosing component delete, and `add` into pattern-owned machine).
    for op in [
        "del App::Commerce::Checkout::HoldLifecycle",
        "del App::Commerce::Checkout::inventory.HoldLifecycle",
        "del App::Commerce::Checkout::inventory",
        "add counter App::Commerce::Checkout::HoldLifecycle.extra : Int(0..5) = 0",
        "set App::Pipeline::Events::RawTelemetry.publish.env += 'Timeout'",
    ] {
        let owned_res = session.what_if(&WhatIfRequest {
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            owned_res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_PATTERN_OWNED"),
            "expected E_PATTERN_OWNED for `{op}`, got {:?}",
            owned_res.variants[0].patch_errors
        );
    }

    // 2b. Spec §2.4: editing a `Macro` callsite itself (`RawTelemetry.max_attempts = 5`) SUCCEEDS!
    let macro_edit = session.what_if(&WhatIfRequest {
        shared: vec!["set App::Pipeline::Events::RawTelemetry.max_attempts = 5".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        macro_edit.variants[0].patch_errors.is_empty(),
        "editing Macro callsite must succeed, got {:?}",
        macro_edit.variants[0].patch_errors
    );
    assert_eq!(macro_edit.variants[0].verdict, "IMPACT_OK");

    // 3. `E_DANGLING` protection when deleting a step still targeted by another step
    let dangling_res = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        shared: vec!["del refund_flow.rc2_escalate_reconciliation".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        dangling_res.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING"),
        "expected E_DANGLING, got {:?}",
        dangling_res.variants[0].patch_errors
    );

    // 4. `E_OP_PARSE` collects syntax errors cleanly
    let bad_op = session.what_if(&WhatIfRequest {
        shared: vec!["frobnicate foo.bar".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        bad_op.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_OP_PARSE")
    );
}

#[test]
fn faro_what_if_lifts_wildcard_fqn_liveness_and_datastore_assumptions() {
    // 1. WildcardSet assumption lifting on `acme-platform` (`checkout_flow` uses `assumes: *`).
    let mut acme = WorkbenchSession::new(load_acme());
    let lifted_psp = acme.what_if(&WhatIfRequest {
        assume_lift: vec!["A_idempotent_psp".to_owned()],
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    assert_eq!(
        lifted_psp.variants[0].verdict, "VIOLATED",
        "lifting A_idempotent_psp from WildcardSet `assumes: *` must break acme-platform proof: {:?}",
        lifted_psp.variants[0].findings
    );

    // 1b. Cross-namespace aliased assumption lifting by FQN (`App::Defs::A_no_fault`, referenced via
    // import alias `Defs::A_no_fault` in `App::User` — including `assume_rank`!).
    let alias_cat = Catalog::from_sources(
        "alias_lift_lab",
        &[
            (
                "app/defs.faro",
                r#"namespace App::Defs
assumptions {
  pub A_no_fault: "No external fault occurs."
}
"#,
            ),
            (
                "app/user.faro",
                r"namespace App::User
import App::Defs as Defs
internal invariant stay_safe by [svc] always: M.state != 'Broken'
pub component svc {
  internal machine M (partition: id, states: ['Ok', 'Broken'], initial: 'Ok') {
    t_fault: 'Ok' -> 'Broken' via auto_env env_fault inhibited_under [Defs::A_no_fault]
  }
  pub port run() -> Unit effects [pure] atomic none
}
flow run_flow : exemplary for svc.run {
  concurrency(partition_key: id, max_actors: 1, crash_model: any_step, assumes: [Defs::A_no_fault])
  enforces [stay_safe]
  steps {
    s1: svc.run() -> ok()
  }
}
",
            ),
        ],
    );
    let mut alias_sess = WorkbenchSession::new(alias_cat);
    let lifted_aliased = alias_sess.what_if(&WhatIfRequest {
        assume_lift: vec!["App::Defs::A_no_fault".to_owned()],
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    assert_eq!(
        lifted_aliased.variants[0].verdict, "VIOLATED",
        "lifting aliased cross-ns assumption by FQN must inhibit/break proof: {:?}",
        lifted_aliased.variants[0].findings
    );
    let ranked_aliased = alias_sess.what_if(&WhatIfRequest {
        assume_rank: true,
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    assert!(
        ranked_aliased.variants[0]
            .asm_rank
            .iter()
            .any(|r| r.assumption == "App::Defs::A_no_fault"),
        "assume_rank must discover aliased cross-ns assumption App::Defs::A_no_fault: {:?}",
        ranked_aliased.variants[0].asm_rank
    );

    // 2. FQN lifting (`Faro::Host::A_host_no_crash`) on `faro-self` + JSON `asm_rank` serialization.
    let mut self_sess = WorkbenchSession::new(load_self());
    let lifted_fqn = self_sess.what_if(&WhatIfRequest {
        assume_lift: vec!["Faro::Host::A_host_no_crash".to_owned()],
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    assert_eq!(
        lifted_fqn.variants[0].verdict, "VIOLATED",
        "lifting by FQN must match local unqualified A_host_no_crash"
    );

    let ranked = self_sess.what_if(&WhatIfRequest {
        assume_rank: true,
        depth: WhatIfDepth::Prove,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(
        ranked.variants[0]
            .asm_rank
            .iter()
            .any(|r| r.assumption == "Faro::Host::A_host_no_crash"),
        "expected FQN Faro::Host::A_host_no_crash in assumption rank: {:?}",
        ranked.variants[0].asm_rank
    );
    assert!(
        ranked.rendered.contains("\"asm_rank\":["),
        "JSON rendering must include asm_rank: {}",
        ranked.rendered
    );
}

#[test]
fn faro_what_if_supports_like_cloning_and_non_semantic_description_invariance() {
    let mut session = WorkbenchSession::new(load_self());

    // 1. Description-only edit preserves semantic digest.
    let desc_only = session.what_if(&WhatIfRequest {
        default_ns: Some("Faro::Host".to_owned()),
        shared: vec![
            "set mcp_slice_flow.description = Updated human prose without semantic change"
                .to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert_eq!(desc_only.variants[0].verdict, "IMPACT_OK");
    assert_eq!(desc_only.variants[0].digest_after, session.base_digest());

    // 2. Clone flow & port with `like` and verify it compiles cleanly.
    let like_res = session.what_if(&WhatIfRequest {
        default_ns: Some("Faro::Host".to_owned()),
        shared: vec![
            "add flow mcp_slice_v2 like mcp_slice_flow".to_owned(),
            "add port mcp_server.handleSliceV2 like mcp_server.handleSlice".to_owned(),
            "set mcp_slice_v2.max_actors = 1".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert_eq!(
        like_res.variants[0].verdict, "IMPACT_OK",
        "like patch failed: {:?}",
        like_res.variants[0].findings
    );
}

fn patch_lab_catalog() -> Catalog {
    Catalog::from_sources(
        "patch_lab",
        &[(
            "app/lab.faro",
            r#"namespace App::Lab
assumptions {
  pub A_ok: "No crash."
  pub A_extra: "Extra."
}
internal datastore main_db: relational(
  isolation: serializable(assumes: A_ok),
  commit_outcome: known_rollback(assumes: A_ok)
)
internal schema orders @ main_db (owner: svc, partition: id) {
  id: Id<orders> @pk
  amount: Int(1..1000)
}
internal lock row_lock (partition: id, reentrant: false, rank: 1)
internal obligation Pending (scope: actor_local)
internal invariant inv_a by [svc] always: 1 == 1
pub component svc modifies [orders] {
  internal machine OrderM (partition: id, states: ['Init', 'Done'], initial: 'Init') {
    ghost counter ops: Int(0..5) = 0
    t_go: 'Init' -> 'Done' via work
  }
  pub port work(x: Int(1..10)) -> Int(1..10)
    fails ['Bad']
    env ['NetErr']
    effects [reads(orders), writes(orders)]
    atomic db_txn(main_db)
    idempotent(key: [x])
  {
    requires: in.x >= 1
    ok_when: in.x >= 1
    ensures_ok: out >= 1
  }
  pub port aux() -> Unit effects [pure] atomic none
}
flow main_flow : exemplary for svc.work {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: *)
  hold_locks row_lock from s1 to s1
  enforces [inv_a]
  steps {
    s1: r = svc.work(x: req.x) -> s2 on_fail { 'Bad' => c1 } ?env['NetErr']
    s2: svc.aux() -> ok(r)
  }
  compensate {
    c1: svc.aux() -> err('Bad')
  }
}
"#,
        )],
    )
}

#[test]
#[allow(clippy::too_many_lines)]
fn patch_engine_verifies_ast_mutations_deletions_and_wildcard_assumes() {
    let base = patch_lab_catalog();
    let expanded = faro_engine::expand_catalog(&base);
    let add_and_set_lines = [
        "add column App::Lab::orders.refunded Int(0..1000) = 0",
        "add assumption A_added: \"Added assumption.\"",
        "add type ExtraId = opaque",
        "add spec_fn double(v: Int(0..100)) -> Int(0..200)",
        "add datastore extra_db (isolation: read_committed)",
        "add lock extra_lock (partition: id, reentrant: false, rank: 2)",
        "add obligation ExtraObl (scope: actor_local)",
        "add source extra_src (invokes: svc.work, partition: id, max_events: 1, assumes: [A_ok])",
        "add invariant inv_b by [svc] always: OrderM.ops >= 0",
        "add counter OrderM.retries : Int(0..5) = 0",
        "add transition OrderM t_done: 'Done' -> 'Done' via aux",
        "add port svc.extra_port() -> Unit effects [pure] atomic none",
        "add step main_flow.s3 svc.aux() -> ok()",
        "add std::bus::message! AddedBus (partition: id, max_attempts: 2, assumes: [A_ok])",
        "set svc.work.description = Updated port description",
        "set svc.work.in += y: Int(0..10)",
        "set svc.work.in -= y",
        "set svc.work.out = Int(1..100)",
        "set svc.work.fails += 'TooBig'",
        "set svc.work.fails -= 'TooBig'",
        "set svc.work.fails = ['Bad']",
        "set svc.work.env += 'Timeout'",
        "set svc.work.env -= 'Timeout'",
        "set svc.work.env = ['NetErr']",
        "set svc.work.effects += [external(orders)]",
        "set svc.work.effects -= [external(orders)]",
        "set svc.work.atomic = db_txn(main_db)",
        "set svc.work.requires = in.x >= 2",
        "set svc.work.ok_when = in.x >= 2",
        "set svc.work.ensures_ok = out >= 2",
        "set main_flow.s1.in_map.x = req.x",
        "set main_flow.s1.in_map.extra = 1",
        "set main_flow.s1.invokes = svc.work",
        "set main_flow.s1.next = s2",
        "set main_flow.s1.retry = env: ['NetErr'], max_attempts: 2",
        "set main_flow.s1.fails += 'Transient'",
        "set main_flow.s1.fails -= 'Transient'",
        "set main_flow.s1.on_fail += { 'Bad' => c1 }",
        "set main_flow.s1.on_fail -= { 'Bad' => c1 }",
        "set main_flow.s1.on_fail = { 'Bad' => c1 }",
        "set main_flow.s1.on_env += { 'NetErr' => c1 }",
        "set main_flow.s1.on_env -= { 'NetErr' => c1 }",
        "set main_flow.s1.on_env = { 'NetErr' => c1 }",
        "set main_flow.hold_locks += row_lock from s1 to s2",
        "set main_flow.hold_locks -= row_lock from s1 to s2",
        "set main_flow.enforces += inv_b",
        "set main_flow.enforces -= inv_b",
        "set main_flow.enforces = [inv_a]",
        "set main_flow.assumes -= A_extra",
        "set main_flow.assumes += A_extra",
        "set OrderM.instances = 1",
        "set row_lock.description = Row lock desc",
        "set main_db.description = Main DB desc",
        "set orders.description = Orders desc",
        "set orders.amount = Int(1..2000)",
        "set inv_a.description = Invariant desc",
        "set AddedBus.max_attempts = 3",
    ];
    let parsed: Vec<_> = add_and_set_lines
        .iter()
        .map(|l| {
            let r = faro_engine::parse_opline(l);
            assert!(
                r.diagnostics.is_empty(),
                "failed to parse op `{l}`: {:?}",
                r.diagnostics
            );
            r.value.expect("op value")
        })
        .collect();
    let (patched, summary) =
        faro_engine::query::patch::apply_ops(&base, &expanded.origins, Some("App::Lab"), &parsed)
            .expect("apply all add/set ops");

    // Verify canonical touched_targets (no doubled `App::Lab::App::Lab::`).
    assert!(
        summary
            .touched_targets
            .iter()
            .any(|t| t == "App::Lab::orders.refunded"),
        "expected normalized target App::Lab::orders.refunded, got {:?}",
        summary.touched_targets
    );
    assert!(
        !summary
            .touched_targets
            .iter()
            .any(|t| t.contains("App::Lab::App::Lab::")),
        "touched_targets must not double namespace prefix: {:?}",
        summary.touched_targets
    );

    // Format patched AST and verify real mutations actually persisted!
    let formatted = faro_engine::fmt::format_file(&patched.files["App::Lab"].file);
    assert!(formatted.contains("refunded: Int(0..1000) = 0"));
    assert!(formatted.contains("A_added: \"Added assumption.\""));
    assert!(formatted.contains("type ExtraId = opaque"));
    assert!(formatted.contains("spec fn double"));
    assert!(formatted.contains("datastore extra_db"));
    assert!(formatted.contains("lock extra_lock"));
    assert!(formatted.contains("obligation ExtraObl"));
    assert!(formatted.contains("source extra_src"));
    assert!(formatted.contains("invariant inv_b"));
    assert!(formatted.contains("ghost counter retries: Int(0..5) = 0"));
    assert!(formatted.contains("t_done: 'Done' -> 'Done'"));
    assert!(formatted.contains("port extra_port()"));
    assert!(formatted.contains("s3: svc.aux()"));
    assert!(formatted.contains("max_attempts: 3"));
    assert!(formatted.contains("Updated port description"));
    assert!(formatted.contains("-> Int(1..100)"));
    assert!(formatted.contains("requires: in.x >= 2"));
    assert!(formatted.contains("ok_when: in.x >= 2"));
    assert!(formatted.contains("ensures_ok: out >= 2"));
    assert!(formatted.contains("amount: Int(1..2000)"));
    assert!(
        !formatted.contains("external(orders)"),
        "`effects -=` must remove external(orders): {formatted}"
    );
    assert!(
        !formatted.contains("'Transient'"),
        "`step.fails -=` must remove 'Transient': {formatted}"
    );

    // Exercise `del` operations (unwiring `inv_a` first so `del inv_a` is not dangling,
    // and deleting block assumption `A_extra`!).
    let del_lines = [
        "del svc.work.idempotent",
        "del svc.work.env",
        "del svc.work.ok_when",
        "del svc.work.requires",
        "del main_flow.s3",
        "del svc.extra_port",
        "set main_flow.enforces -= inv_a",
        "del inv_a",
        "del extra_lock",
        "del extra_db",
        "del AddedBus",
        "set main_flow.assumes = [A_ok]",
        "del A_extra",
    ];
    let del_ops: Vec<_> = del_lines
        .iter()
        .map(|l| faro_engine::parse_opline(l).value.expect("del op"))
        .collect();
    let (after_del, _) = faro_engine::query::patch::apply_ops(
        &patched,
        &expanded.origins,
        Some("App::Lab"),
        &del_ops,
    )
    .expect("apply del ops");
    let after_fmt = faro_engine::fmt::format_file(&after_del.files["App::Lab"].file);
    assert!(!after_fmt.contains("idempotent("));
    assert!(!after_fmt.contains("s3:"));
    assert!(!after_fmt.contains("extra_port"));
    assert!(!after_fmt.contains("invariant inv_a"));
    assert!(!after_fmt.contains("extra_lock"));
    assert!(!after_fmt.contains("extra_db"));
    assert!(!after_fmt.contains("AddedBus"));
    assert!(
        !after_fmt.contains("A_extra"),
        "`del A_extra` must remove entry from `assumptions {{ ... }}` block: {after_fmt}"
    );
    assert!(after_fmt.contains("A_ok"));
}

#[test]
#[allow(clippy::too_many_lines)]
fn patch_engine_enforces_duplicate_dangling_invalid_ops_and_behavioral_assumes() {
    let base = patch_lab_catalog();
    let expanded = faro_engine::expand_catalog(&base);

    // 1. E_UNKNOWN_ID & E_OP_APPLY (`+=` on `atomic`/`max_actors` is rejected at parse time as E_PARSE).
    let err_lines = [
        "del nonexistent_item",
        "set nonexistent.x = 1",
        "add column orders Int(0..1)",
        "add schema s2 like orders",
    ];
    let err_ops: Vec<_> = err_lines
        .iter()
        .map(|l| faro_engine::parse_opline(l).value.expect("parse err op"))
        .collect();
    let errs =
        faro_engine::query::patch::apply_ops(&base, &expanded.origins, Some("App::Lab"), &err_ops)
            .expect_err("expected patch errors");
    assert_eq!(errs.len(), err_lines.len());
    assert_eq!(errs[0].code, "E_UNKNOWN_ID");
    assert_eq!(errs[1].code, "E_UNKNOWN_ID");
    assert_eq!(errs[2].code, "E_OP_APPLY");
    assert_eq!(errs[3].code, "E_OP_APPLY");
    for bad_assign_op in [
        "set svc.work.atomic += none",
        "set main_flow.max_actors += 2",
    ] {
        assert!(
            faro_engine::parse_opline(bad_assign_op).value.is_none(),
            "`{bad_assign_op}` must be rejected at parse time"
        );
    }

    // 2. E_DUPLICATE_TARGET across columns, ports, steps, counters, flows, and top-level items.
    for dup_line in [
        "add column orders.amount Int(0..10) = 0",
        "add port svc.work() -> Unit effects [pure] atomic none",
        "add port svc.aux like svc.aux",
        "add flow main_flow like main_flow",
        "add step main_flow.s1 svc.aux() -> ok()",
        "add counter OrderM.ops : Int(0..5) = 0",
        "add lock row_lock (partition: id, reentrant: false, rank: 1)",
        "add std::bus::message! main_flow (partition: id, max_attempts: 1, assumes: [A_ok])",
    ] {
        let op = faro_engine::parse_opline(dup_line).value.expect("dup op");
        let e =
            faro_engine::query::patch::apply_ops(&base, &expanded.origins, Some("App::Lab"), &[op])
                .expect_err(&format!("expected E_DUPLICATE_TARGET for `{dup_line}`"));
        assert_eq!(
            e[0].code, "E_DUPLICATE_TARGET",
            "wrong error for `{dup_line}`: {e:?}"
        );
    }

    // 3. E_DANGLING for referenced port, lock, schema, datastore, invariant, component, assumption,
    // and step whose bind variable `r` is used in `s2 -> ok(r)`!
    for dangling_line in [
        "del svc.work",
        "del row_lock",
        "del orders",
        "del main_db",
        "del inv_a",
        "del svc",
        "del A_ok",
        "del main_flow.s1",
    ] {
        let op = faro_engine::parse_opline(dangling_line)
            .value
            .expect("dangling op");
        let e =
            faro_engine::query::patch::apply_ops(&base, &expanded.origins, Some("App::Lab"), &[op])
                .expect_err(&format!("expected E_DANGLING for `{dangling_line}`"));
        assert_eq!(
            e[0].code, "E_DANGLING",
            "wrong error for `{dangling_line}`: {e:?}"
        );
    }

    // 4. Behavioral test for `assume_add` & `include_preexisting`:
    // `App::A::svc` has a machine transition `inhibited_under [A_ok]`; `bad_flow` has `assumes: []`,
    // so `t_bad` fires and violates `stay_ok`. Adding `A_ok` via `assume_add` inhibits `t_bad` and
    // proves `App::A::bad_flow` WITHOUT injecting `A_ok` into `App::B::clean_flow`!
    let broken_cat = Catalog::from_sources(
        "assume_lab",
        &[
            (
                "app/a.faro",
                r#"namespace App::A
assumptions {
  pub A_ok: "No spurious fault."
}
internal invariant stay_ok by [svc] always: M.state != 'Bad'
pub component svc {
  internal machine M (partition: id, states: ['Ok', 'Bad'], initial: 'Ok') {
    t_bad: 'Ok' -> 'Bad' via auto_env fault_evt inhibited_under [A_ok]
  }
  pub port step_a() -> Unit effects [pure] atomic none
}
flow bad_flow : exemplary for svc.step_a {
  concurrency(partition_key: id, max_actors: 1, crash_model: any_step, assumes: [])
  enforces [stay_ok]
  steps {
    s1: svc.step_a() -> ok()
  }
}
"#,
            ),
            (
                "app/b.faro",
                r"namespace App::B
pub component other {
  pub port ping() -> Unit effects [pure] atomic none
}
flow clean_flow : exemplary for other.ping {
  concurrency(partition_key: id, max_actors: 1, crash_model: any_step, assumes: [])
  steps {
    s1: other.ping() -> ok()
  }
}
",
            ),
        ],
    );
    let mut session = WorkbenchSession::new(broken_cat);
    let default_wi = session.what_if(&WhatIfRequest {
        depth: WhatIfDepth::Prove,
        include_preexisting: false,
        ..WhatIfRequest::default()
    });
    let with_pre = session.what_if(&WhatIfRequest {
        depth: WhatIfDepth::Prove,
        include_preexisting: true,
        ..WhatIfRequest::default()
    });
    assert_eq!(default_wi.variants[0].verdict, "VIOLATED");
    assert!(
        default_wi.variants[0].findings.is_empty(),
        "delta mode should hide unchanged pre-existing findings: {:?}",
        default_wi.variants[0].findings
    );
    assert!(
        with_pre.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "E_INVARIANT_VIOLATED"),
        "include_preexisting=true must report pre-existing E_INVARIANT_VIOLATED: {:?}",
        with_pre.variants[0].findings
    );

    // Adding `A_ok` via `assume_add` fixes `App::A::bad_flow` WITHOUT breaking `App::B::clean_flow`!
    let fixed_wi = session.what_if(&WhatIfRequest {
        assume_add: vec!["A_ok".to_owned()],
        depth: WhatIfDepth::Prove,
        include_preexisting: true,
        ..WhatIfRequest::default()
    });
    assert!(
        fixed_wi.variants[0].verdict.starts_with("BOUNDED_OK"),
        "scoped assume_add should prove App::A without injecting E_UNKNOWN_SYMBOL into App::B (got {}): {:?}",
        fixed_wi.variants[0].verdict,
        fixed_wi.variants[0].findings
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_pass_b_regressions_pattern_owned_assumes_port_ops_and_slice_facades() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. Flagship `05` §7 partial-refund ops on `@idempotent_external` port & `std::props` invariant
    // must NOT fail with false-positive `E_PATTERN_OWNED`, and `MachineKind::Pattern` arg updates work!
    let partial_refund = acme.what_if(&WhatIfRequest {
        shared: vec![
            "set App::Commerce::Checkout::payment.refundPayment.in += amount_cents: Int(1..10000000)".to_owned(),
            "set App::Commerce::Checkout::no_double_refund.description = Replaced by partial refund conservation".to_owned(),
            "set App::Commerce::Checkout::refund_flow.enforces -= no_double_refund".to_owned(),
            "set App::Commerce::Checkout::checkout_flow.enforces -= no_double_refund".to_owned(),
            "del App::Commerce::Checkout::no_double_refund".to_owned(),
            "set App::Commerce::Checkout::HoldLifecycle.absent = 'Empty'".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        partial_refund.variants[0].patch_errors.is_empty(),
        "user-authored decorated port / std::props invariant / pattern callsite edits must succeed: {:?}",
        partial_refund.variants[0].patch_errors
    );

    // 1b. Deleting an existing `Macro` callsite (`del App::Pipeline::Events::RawTelemetry`) must emit
    // `E_DANGLING` (since workers/ingestion reference it), NOT false-positive `E_PATTERN_OWNED`!
    let del_macro = acme.what_if(&WhatIfRequest {
        shared: vec!["del App::Pipeline::Events::RawTelemetry".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_macro.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING"),
        "expected E_DANGLING when deleting referenced macro RawTelemetry, got {:?}",
        del_macro.variants[0].patch_errors
    );

    // 2. Unknown `assume_lift` / `assume_add` emits `E_UNKNOWN_ID` with nearest suggestions (no silent pass).
    let bad_lift = acme.what_if(&WhatIfRequest {
        assume_lift: vec!["A_idempotent_pspp".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        bad_lift.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"
                && e.nearest.iter().any(|n| n.contains("A_idempotent_psp"))),
        "expected E_UNKNOWN_ID with nearest A_idempotent_psp, got {:?}",
        bad_lift.variants[0].patch_errors
    );

    // 2b. Lifting the sole item in `* + [Auth::A_auth_clock_skew_bounded]` must NOT emit invalid `* + []`
    // AST or spurious `W_ASSUMPTION_UNWIRED`!
    let lift_sole_plus = acme.what_if(&WhatIfRequest {
        assume_lift: vec![
            "App::Security::Authentication::OAuth::A_auth_clock_skew_bounded".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        lift_sole_plus.variants[0].patch_errors.is_empty(),
        "lifting sole +[] item must succeed: {:?}",
        lift_sole_plus.variants[0].patch_errors
    );
    assert!(
        !lift_sole_plus.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "E_PARSE" || f.code == "W_ASSUMPTION_UNWIRED"),
        "must not emit E_PARSE (* + []) or spurious W_ASSUMPTION_UNWIRED: {:?}",
        lift_sole_plus.variants[0].findings
    );

    // 2c. Lifting an assumption wired solely to flow/datastore (`Faro::Host::A_host_no_crash` on
    // `faro-self`) must NOT emit spurious `W_ASSUMPTION_UNWIRED`!
    let mut self_sess = WorkbenchSession::new(load_self());
    let lift_host_no_crash = self_sess.what_if(&WhatIfRequest {
        assume_lift: vec!["Faro::Host::A_host_no_crash".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        !lift_host_no_crash.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "W_ASSUMPTION_UNWIRED"),
        "explicitly lifted assumption must not emit W_ASSUMPTION_UNWIRED: {:?}",
        lift_host_no_crash.variants[0].findings
    );

    // 3. `assume_rank` must NOT blame unrelated unused assumptions when another pre-existing error exists,
    // and `assume_add` with an `internal` FQN assumption must NOT leak across namespaces!
    let rank_cat = Catalog::from_sources(
        "rank_isolation",
        &[
            (
                "app/a.faro",
                r#"namespace App::A
assumptions {
  internal A_unused: "Completely unused assumption."
}
internal invariant always_false by [svc] always: 1 == 2
pub component svc {
  pub port p() -> Unit effects [pure] atomic none
}
flow f : exemplary for svc.p {
  concurrency(partition_key: id, max_actors: 1, crash_model: any_step, assumes: [])
  enforces [always_false]
  steps {
    s1: svc.p() -> ok()
  }
}
"#,
            ),
            (
                "app/b.faro",
                r"namespace App::B
pub component b_svc {
  pub port q() -> Unit effects [pure] atomic none
}
flow g : exemplary for b_svc.q {
  concurrency(partition_key: id, max_actors: 1, crash_model: any_step, assumes: [])
  steps {
    s1: b_svc.q() -> ok()
  }
}
",
            ),
        ],
    );
    let mut rank_sess = WorkbenchSession::new(rank_cat);
    let ranked = rank_sess.what_if(&WhatIfRequest {
        assume_rank: true,
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    assert!(
        ranked.variants[0].asm_rank.is_empty(),
        "unused assumption must not be blamed for pre-existing invariant error: {:?}",
        ranked.variants[0].asm_rank
    );
    let add_internal = rank_sess.what_if(&WhatIfRequest {
        assume_add: vec!["App::A::A_unused".to_owned()],
        depth: WhatIfDepth::Impact,
        include_preexisting: true,
        ..WhatIfRequest::default()
    });
    assert!(
        !add_internal.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "E_UNKNOWN_SYMBOL" || f.code == "E_VISIBILITY"),
        "internal assumption must not be injected into App::B: {:?}",
        add_internal.variants[0].findings
    );

    // 4. Spec §2.4 port obligation/assumes `set`, `schema.<col> = <TypeExpr>`, `.description`,
    // `del type`/`del spec_fn`/`del machine`, and bogus `TypoNs::Foo` rejection.
    let lab = patch_lab_catalog();
    let lab_exp = faro_engine::expand_catalog(&lab);
    let ops: Vec<_> = [
        "set svc.work.assumes = [A_ok]",
        "set svc.work.assumes += A_extra",
        "set svc.work.creates_on_ok += Pending",
        "set svc.work.discharges_on_ok += Pending",
        "set svc.work.creates_on_fail += { 'Bad' => [Pending] }",
        "set svc.work.discharges_on_fail += { 'Bad' => [Pending] }",
        "set orders.amount = Int(1..5000)?",
        "set orders.amount = Text(1..64, bytes)",
        "set orders.amount = Bool",
        "set svc.description = Service desc",
        "set OrderM.description = Machine desc",
        "add type TempTy = opaque",
        "set TempTy.description = Temp type desc",
        "add spec_fn temp_fn(a: Int(0..5)) -> Bool",
        "set temp_fn.description = Temp fn desc",
        "del TempTy",
        "del temp_fn",
    ]
    .iter()
    .map(|l| {
        let r = faro_engine::parse_opline(l);
        assert!(r.diagnostics.is_empty(), "parse `{l}`: {:?}", r.diagnostics);
        r.value.expect("op")
    })
    .collect();
    let (mutated, _) =
        faro_engine::query::patch::apply_ops(&lab, &lab_exp.origins, Some("App::Lab"), &ops)
            .expect("apply §2.4 port/schema/description/del ops");
    let fmt_lab = faro_engine::fmt::format_file(&mutated.files["App::Lab"].file);
    assert!(fmt_lab.contains("creates_on_ok: [Pending]"));
    assert!(fmt_lab.contains("discharges_on_ok: [Pending]"));
    assert!(fmt_lab.contains("creates_on_fail: { 'Bad' => [Pending] }"));
    assert!(fmt_lab.contains("amount: Bool"));
    assert!(fmt_lab.contains("Service desc"));
    assert!(fmt_lab.contains("Machine desc"));
    assert!(!fmt_lab.contains("TempTy"));
    assert!(!fmt_lab.contains("temp_fn"));

    let bogus_ns = faro_engine::parse_opline("add type TypoNs::Foo = opaque")
        .value
        .expect("op");
    let bogus_err =
        faro_engine::query::patch::apply_ops(&lab, &lab_exp.origins, Some("App::Lab"), &[bogus_ns])
            .expect_err("bogus namespace prefix must fail with E_UNKNOWN_ID");
    assert_eq!(bogus_err[0].code, "E_UNKNOWN_ID");

    // 5. `faro_slice` facade namespace (`App::Security::Authentication`), mixed `@boundary` isolation,
    // JSON `hdr.tok_used`, and budget-capped multi-target error lists.
    let facade = acme.slice(&SliceRequest {
        targets: vec!["App::Security::Authentication@boundary".to_owned()],
        radius: 0,
        format: OutputFormat::Json,
        ..SliceRequest::default()
    });
    assert!(
        facade.is_ok(),
        "slicing pub import facade namespace must succeed: {:?}",
        facade.errors
    );
    assert!(facade.nodes.iter().all(|n| n.public));
    assert!(
        facade
            .nodes
            .iter()
            .any(|n| n.id.contains("oauth_service.verifyAccessToken")),
        "expected re-exported OAuth public port: {:?}",
        facade.nodes
    );
    assert!(
        facade.rendered.contains("\"tok_used\":"),
        "slice JSON header must include tok_used: {}",
        facade.rendered
    );

    let mixed_boundary = acme.slice(&SliceRequest {
        targets: vec![
            "App::Commerce::Checkout::checkout_flow".to_owned(),
            "App::Security::Authentication::OAuth@boundary".to_owned(),
        ],
        radius: 1,
        view: SliceView::Full,
        max_tokens: 2000,
        ..SliceRequest::default()
    });
    assert!(mixed_boundary.is_ok());
    assert!(
        !mixed_boundary
            .nodes
            .iter()
            .any(|n| { n.id.starts_with("App::Security::Authentication::OAuth::") && !n.public }),
        "mixed @boundary target must never leak internal OAuth nodes: {:?}",
        mixed_boundary
            .nodes
            .iter()
            .filter(|n| n.id.starts_with("App::Security::Authentication::OAuth::"))
            .collect::<Vec<_>>()
    );

    let many_bad = acme.slice(&SliceRequest {
        targets: vec![
            "missing_one".to_owned(),
            "missing_two".to_owned(),
            "missing_three".to_owned(),
            "missing_four".to_owned(),
            "missing_five".to_owned(),
        ],
        max_tokens: 80,
        format: OutputFormat::Line,
        ..SliceRequest::default()
    });
    assert!(!many_bad.is_ok());
    assert!(
        many_bad.tok_used <= 80,
        "error slice tok_used={} must respect max_tokens=80:\n{}",
        many_bad.tok_used,
        many_bad.rendered
    );
    assert!(
        many_bad.truncated_count > 0,
        "truncated_count must match error truncation"
    );

    // 6. Round 2 Pass A regressions (neon-r2):
    // 6a. MemberRef (`a.b`), `invokes`, and `assumes` attribute edits work on machines/sources/macros,
    //     and `set orders.col = schema.field` member projection type still works.
    let member_attr_ops = acme.what_if(&WhatIfRequest {
        shared: vec![
            "set App::Commerce::Checkout::HoldLifecycle.stored_in = inventory_holds.status".to_owned(),
            "set App::Commerce::Checkout::HoldLifecycle.release = inventory.releaseStock".to_owned(),
            "set App::Pipeline::Events::RawTelemetry.assumes = [A_broker_durable, A_dlq_durable, A_broker_fairness]".to_owned(),
            "set App::Pipeline::Workers::telemetry_dispatch.invokes = enrichment_worker.processFrame".to_owned(),
            "set App::Pipeline::Workers::telemetry_dispatch.assumes = [Events::A_broker_durable, Events::A_broker_fairness]".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        member_attr_ops.variants[0].patch_errors.is_empty(),
        "MemberRef / invokes / assumes attr edits must succeed: {:?}",
        member_attr_ops.variants[0].patch_errors
    );

    // 6b. Raw-AST `E_DANGLING` catches `@tx_rw(..., lock: inventory_hold)` and
    //     `conservation_table(..., or_escalated: ReconciliationPending)` / `@reconcile_outbox`.
    for raw_dangling in [
        "del App::Commerce::Checkout::inventory_hold",
        "del App::Commerce::Checkout::ReconciliationPending",
    ] {
        let r = acme.what_if(&WhatIfRequest {
            shared: vec![raw_dangling.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            r.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING"),
            "expected raw-AST E_DANGLING for `{raw_dangling}`, got {:?}",
            r.variants[0].patch_errors
        );
    }

    // 6c. `del` then re-`add` of a `std::props` invariant in the same op list must NOT hit
    //     false-positive `E_PATTERN_OWNED`, and unqualified `del RawTelemetry::Lifecycle` under
    //     `default_ns` MUST emit `E_PATTERN_OWNED` (not `E_UNKNOWN_ID`).
    let del_readd = acme.what_if(&WhatIfRequest {
        shared: vec![
            "set App::Commerce::Checkout::refund_flow.enforces -= no_double_refund".to_owned(),
            "set App::Commerce::Checkout::checkout_flow.enforces -= no_double_refund".to_owned(),
            "del App::Commerce::Checkout::no_double_refund".to_owned(),
            "add invariant App::Commerce::Checkout::no_double_refund by [payment] always: ChargeLifecycle.refund_count <= 2".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_readd.variants[0].patch_errors.is_empty(),
        "del + re-add of std::props invariant must succeed: {:?}",
        del_readd.variants[0].patch_errors
    );

    let rel_macro_child = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::Pipeline::Events".to_owned()),
        shared: vec!["del RawTelemetry::Lifecycle".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        rel_macro_child.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_PATTERN_OWNED"),
        "unqualified RawTelemetry::Lifecycle under default_ns must emit E_PATTERN_OWNED, got {:?}",
        rel_macro_child.variants[0].patch_errors
    );

    // 6d. Single JSON error at max_tokens=80 AND long stale `base` at max_tokens=80 both obey R2!
    let tight_json_err = acme.slice(&SliceRequest {
        targets: vec!["refund_flw".to_owned()],
        max_tokens: 80,
        format: OutputFormat::Json,
        ..SliceRequest::default()
    });
    assert!(!tight_json_err.is_ok());
    assert!(
        tight_json_err.tok_used <= 80,
        "tight JSON error tok_used={} exceeded 80: {}",
        tight_json_err.tok_used,
        tight_json_err.rendered
    );
    let long_stale = acme.what_if(&WhatIfRequest {
        base: Some("deadbeef".repeat(20)),
        max_tokens: 80,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(long_stale.stale_base.is_some());
    assert!(
        long_stale.tok_used <= 80,
        "long stale_base tok_used={} exceeded 80: {}",
        long_stale.tok_used,
        long_stale.rendered
    );

    // Regression: heavily escaped `base` at tight `max_tokens=80` must terminate and obey R2.
    let quoted_stale = acme.what_if(&WhatIfRequest {
        base: Some("\"".repeat(10)),
        max_tokens: 80,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(quoted_stale.stale_base.is_some());
    assert!(
        quoted_stale.tok_used <= 80,
        "quoted stale_base tok_used={} exceeded 80: {}",
        quoted_stale.tok_used,
        quoted_stale.rendered
    );

    // 7. Round 2 Pass B regressions (carbon-r2):
    // 7a. Lifting port-, macro-, and source-wired assumptions breaks verification & appears in `assume_rank`!
    let mut self_sess2 = WorkbenchSession::new(load_self());
    let lift_z3_port = self_sess2.what_if(&WhatIfRequest {
        assume_lift: vec!["Faro::Engine::A_z3_process_terminates".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert_eq!(
        lift_z3_port.variants[0].verdict, "VIOLATED",
        "lifting port-wired A_z3_process_terminates must trigger E_EXTERNAL_WITHOUT_ENV: {:?}",
        lift_z3_port.variants[0].findings
    );
    let lift_dlq_macro = acme.what_if(&WhatIfRequest {
        assume_lift: vec!["App::Pipeline::Events::A_dlq_durable".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert_eq!(
        lift_dlq_macro.variants[0].verdict, "VIOLATED",
        "lifting macro-wired A_dlq_durable must fail M1 / E_LIB_HIDDEN_ASSUMPTION: {:?}",
        lift_dlq_macro.variants[0].findings
    );

    // 7b. `.description` op-line accepts apostrophes, UTF-8 punctuation, and quotes, AND formats
    //     to valid re-parseable `.faro`!
    let prose_op = faro_engine::parse_opline(
        "set svc.work.description = Customer's order — 100% safe / \"quoted\" <= limit",
    );
    assert!(
        prose_op.diagnostics.is_empty(),
        "prose description must parse cleanly: {:?}",
        prose_op.diagnostics
    );
    let (prose_patched, _) = faro_engine::query::patch::apply_ops(
        &lab,
        &lab_exp.origins,
        Some("App::Lab"),
        &[prose_op.value.expect("prose op")],
    )
    .expect("apply prose description");
    let prose_fmt = faro_engine::fmt::format_file(&prose_patched.files["App::Lab"].file);
    let reparsed = faro_engine::parse_file(&prose_fmt);
    assert!(
        reparsed.diagnostics.is_empty(),
        "formatted patched file with .description must re-parse cleanly: {:?}\n{prose_fmt}",
        reparsed.diagnostics
    );

    // 7c. Facade & alias resolution across `faro_slice` and `patch.rs`:
    let facade_port = acme.slice(&SliceRequest {
        targets: vec!["App::Security::Authentication::oauth_service.verifyAccessToken".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        facade_port.is_ok()
            && facade_port
                .nodes
                .iter()
                .any(|n| n.id.ends_with("oauth_service.verifyAccessToken")),
        "facade port slice failed: {:?}",
        facade_port.errors
    );
    let alias_port = acme.slice(&SliceRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        targets: vec!["Auth::oauth_service.verifyAccessToken".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        alias_port.is_ok()
            && alias_port
                .nodes
                .iter()
                .any(|n| n.id.ends_with("oauth_service.verifyAccessToken")),
        "aliased port slice failed: {:?}",
        alias_port.errors
    );
    let facade_patch = acme.what_if(&WhatIfRequest {
        shared: vec![
            "set App::Security::Authentication::oauth_service.verifyAccessToken.env += 'IdpUnavailable'".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        facade_patch.variants[0].patch_errors.is_empty(),
        "facade-addressed patch must follow pub import re-export: {:?}",
        facade_patch.variants[0].patch_errors
    );

    // 7d. Rerouting `?env['NetErr']` via `on_env += { 'NetErr' => c1 }` prunes empty `?env[]` so
    //     formatted `.faro` re-parses cleanly!
    let reroute_op = faro_engine::parse_opline("set main_flow.s1.on_env += { 'NetErr' => c1 }")
        .value
        .expect("reroute op");
    let (rerouted, _) = faro_engine::query::patch::apply_ops(
        &lab,
        &lab_exp.origins,
        Some("App::Lab"),
        &[reroute_op],
    )
    .expect("apply reroute");
    let rerouted_fmt = faro_engine::fmt::format_file(&rerouted.files["App::Lab"].file);
    assert!(
        !rerouted_fmt.contains("?env[]"),
        "empty ?env[] must be pruned: {rerouted_fmt}"
    );
    assert!(
        faro_engine::parse_file(&rerouted_fmt)
            .diagnostics
            .is_empty(),
        "rerouted file must re-parse cleanly:\n{rerouted_fmt}"
    );

    // 7e. `del DeadLetterRecord` (referenced in `TelemetryDlq` macro payload) emits `E_DANGLING`,
    //     shadowing imported `PricedCart` emits `E_DUPLICATE_TARGET`, and extra `.field` on `add transition` emits `E_OP_APPLY`.
    let del_macro_type = acme.what_if(&WhatIfRequest {
        shared: vec!["del App::Pipeline::Events::DeadLetterRecord".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_macro_type.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING"),
        "deleting type used in Macro payload must emit E_DANGLING: {:?}",
        del_macro_type.variants[0].patch_errors
    );
    let shadow_imp = acme.what_if(&WhatIfRequest {
        shared: vec!["add type App::Commerce::Checkout::PricedCart = opaque".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        shadow_imp.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DUPLICATE_TARGET"),
        "shadowing imported binding must emit E_DUPLICATE_TARGET: {:?}",
        shadow_imp.variants[0].patch_errors
    );
    // Regression: colliding `add` on imported namespace alias `Auth` must fail E_DUPLICATE_TARGET
    // (NOT redirect into `App::Security::Authentication`), and private `internal` imports must NOT
    // redirect `del`/`slice` into foreign namespaces!
    let shadow_alias = acme.what_if(&WhatIfRequest {
        shared: vec!["add type App::Commerce::Checkout::Auth = opaque".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        shadow_alias.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DUPLICATE_TARGET"),
        "shadowing imported alias Auth must emit E_DUPLICATE_TARGET: {:?}",
        shadow_alias.variants[0].patch_errors
    );
    let del_private_imp = acme.what_if(&WhatIfRequest {
        shared: vec!["del App::Commerce::Checkout::PricedCart".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_private_imp.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "deleting private internal import via Checkout must fail E_UNKNOWN_ID: {:?}",
        del_private_imp.variants[0].patch_errors
    );
    let slice_private_imp = acme.slice(&SliceRequest {
        targets: vec!["App::Commerce::Checkout::pricing_engine.quoteCart".to_owned()],
        view: SliceView::Boundary,
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        !slice_private_imp.is_ok()
            && slice_private_imp
                .errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
        "slicing private internal import via Checkout must fail E_UNKNOWN_ID: {:?}",
        slice_private_imp.nodes
    );
    let bad_tr =
        faro_engine::parse_opline("add transition OrderM.extra t_x: 'Done' -> 'Done' via aux")
            .value
            .expect("bad tr op");
    let bad_tr_err =
        faro_engine::query::patch::apply_ops(&lab, &lab_exp.origins, Some("App::Lab"), &[bad_tr])
            .expect_err("extra field on add transition must fail");
    assert_eq!(bad_tr_err[0].code, "E_OP_APPLY");
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r3_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());
    let mut faro_self = WorkbenchSession::new(load_self());

    // 1. High #1: Decorator-synthesized port clauses must emit E_PATTERN_OWNED rather than silently
    //    being overwritten during expansion, while non-overlapping edits stay allowed.
    for op in [
        "del App::Commerce::Checkout::payment.charge.idempotent",
        "set App::Commerce::Checkout::inventory.reserveStock.atomic = none",
        "del App::Commerce::Checkout::payment.charge.env",
        "set App::Commerce::Checkout::payment.charge.env = []",
        "set App::Commerce::Checkout::payment.charge.env -= 'GatewayTimeout'",
        "set App::Commerce::Checkout::inventory.reserveStock.effects -= [acquires(inventory_hold)]",
        "set App::Commerce::Checkout::order_ledger.enqueueReconciliation.assumes = []",
    ] {
        let res = acme.what_if(&WhatIfRequest {
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_PATTERN_OWNED"),
            "op `{op}` must fail E_PATTERN_OWNED, got: {:?}",
            res.variants[0].patch_errors
        );
    }
    let non_overlap = acme.what_if(&WhatIfRequest {
        shared: vec![
            "set App::Commerce::Checkout::payment.charge.description = Charges PSP".to_owned(),
            "set App::Commerce::Checkout::payment.charge.env += 'RateLimited'".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        non_overlap.variants[0].patch_errors.is_empty(),
        "non-overlapping edits on decorated port must succeed: {:?}",
        non_overlap.variants[0].patch_errors
    );

    // 2. High #2: Emptying port assumes via `-=` or `=` must remove PortBodyItem::Assumes so
    //    E_EXTERNAL_WITHOUT_ENV fires and formatted output re-parses cleanly.
    for op in [
        "set Faro::Engine::smt_adapter.recycleProcess.assumes -= A_z3_process_terminates",
        "set Faro::Engine::smt_adapter.recycleProcess.assumes = []",
    ] {
        let res = faro_self.what_if(&WhatIfRequest {
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert_eq!(
            res.variants[0].verdict, "VIOLATED",
            "op `{op}` must violate E_EXTERNAL_WITHOUT_ENV"
        );
        assert!(
            res.variants[0]
                .findings
                .iter()
                .any(|f| f.code == "E_EXTERNAL_WITHOUT_ENV"),
            "expected E_EXTERNAL_WITHOUT_ENV for `{op}`, got: {:?}",
            res.variants[0].findings
        );
        let parsed = faro_engine::parse_opline(op).value.expect("op");
        let exp = faro_engine::expand_catalog(faro_self.catalog());
        let patched = faro_engine::query::patch::apply_ops(
            faro_self.catalog(),
            &exp.origins,
            None,
            &[parsed],
        )
        .expect("patch apply");
        let formatted = faro_engine::fmt::format_file(&patched.0.files["Faro::Engine"].file);
        let reparse = faro_engine::parse_file(&formatted);
        assert!(
            reparse.diagnostics.is_empty(),
            "formatted output after `{op}` must re-parse cleanly: {:?}",
            reparse.diagnostics
        );
    }

    // 3. Medium #3: Unqualified lookup with default_ns: None must ignore imported bindings and
    //    resolve uniquely to the defining namespace.
    for op in [
        "set pricing_engine.vipPromo.description = Updated",
        "set oauth_service.verifyAccessToken.env += 'IdpUnavailable'",
    ] {
        let res = acme.what_if(&WhatIfRequest {
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0].patch_errors.is_empty(),
            "unqualified `{op}` with default_ns: None must resolve to defining ns: {:?}",
            res.variants[0].patch_errors
        );
    }

    // 4. Medium #4: `faro_what_if` must surface `nearest` suggestions in Line and JSON formats.
    let line_unknown = acme.what_if(&WhatIfRequest {
        shared: vec!["del refund_flw".to_owned()],
        depth: WhatIfDepth::Impact,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(
        line_unknown.rendered.contains("nearest=[")
            && line_unknown.rendered.contains("refund_flow"),
        "Line output must render nearest candidates:\n{}",
        line_unknown.rendered
    );
    let json_unknown = acme.what_if(&WhatIfRequest {
        assume_lift: vec!["A_idempotent_pspp".to_owned()],
        depth: WhatIfDepth::Impact,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(
        json_unknown.rendered.contains("\"nearest\":[")
            && json_unknown.rendered.contains("A_idempotent_psp"),
        "JSON output must render nearest candidates:\n{}",
        json_unknown.rendered
    );

    // 5, 6, 7, 8: Multi-namespace synthetic catalog testing pub(in)/pub(parent) assume_add,
    // ImportTail::Group E_DANGLING, single-ref concurrency assumes, and NamespaceAlias exact ns.
    let dir = std::env::temp_dir().join(format!("faro_neon_r3_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/sec")).expect("mkdir");
    std::fs::create_dir_all(dir.join("app/parent")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r3-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/sec/defs.faro"),
        r#"faro 0.1
namespace App::Sec::Defs
pub(in App::Sec) assumption A_scoped: "scoped assumption"
pub(parent) assumption A_parent: "parent assumption"
internal assumption A_priv: "private assumption"
pub type ExtraType = opaque
"#,
    )
    .expect("defs");
    std::fs::write(
        dir.join("app/sec/sub.faro"),
        r"faro 0.1
namespace App::Sec::Sub
import App::Sec::Defs::{A_scoped, A_parent, ExtraType}
datastore ext_api: external()
component svc {
  pub port call() -> Unit
    effects [external(ext_api)]
    env ['Timeout']
    atomic none
}
pub flow run : exemplary for svc.call {
  concurrency(max_actors: 2, assumes: A_parent)
  steps {
    s1: _ = svc.call() ?env['Timeout'] -> ok
  }
}
",
    )
    .expect("worker");
    std::fs::write(
        dir.join("app/parent.faro"),
        r"faro 0.1
namespace App::Parent
datastore db: relational()
pub schema ParentRow @ db { id: Id<ParentRow> @pk }
",
    )
    .expect("parent");
    std::fs::write(
        dir.join("app/parent/child.faro"),
        r"faro 0.1
namespace App::Parent::Child
datastore cdb: relational()
pub schema ChildRow @ cdb { id: Id<ChildRow> @pk }
",
    )
    .expect("child");
    std::fs::write(
        dir.join("app/facade.faro"),
        r"faro 0.1
namespace App::Facade
pub import App::Parent as Parent
",
    )
    .expect("facade");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("open lab"));

    // 5. Medium #5 + Low #7: `assume_add` injects `pub(in App::Sec)` `A_scoped` into single-ref
    //    `concurrency(k: 2, assumes: A_parent)` preserving `A_parent` (so A_scoped is no longer unwired!),
    //    and `assume_lift` lifts single-ref `A_parent`.
    let added = lab.what_if(&WhatIfRequest {
        assume_add: vec!["App::Sec::Defs::A_scoped".to_owned()],
        depth: WhatIfDepth::Prove,
        include_preexisting: true,
        ..WhatIfRequest::default()
    });
    assert!(
        added.variants[0].patch_errors.is_empty(),
        "assume_add pub(in) failed: {:?}",
        added.variants[0].patch_errors
    );
    assert!(
        !added.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "W_ASSUMPTION_UNWIRED" && f.message.contains("A_scoped")),
        "assume_add must actually inject pub(in App::Sec) A_scoped into App::Sec::Sub::run: {:?}",
        added.variants[0].findings
    );
    assert!(
        !added.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "W_ASSUMPTION_UNWIRED" && f.message.contains("A_parent")),
        "assume_add on single-ref assumes must preserve A_parent: {:?}",
        added.variants[0].findings
    );
    let lifted_single = lab.what_if(&WhatIfRequest {
        assume_lift: vec!["App::Sec::Defs::A_parent".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        lifted_single.variants[0].patch_errors.is_empty(),
        "lift single-ref assumes failed: {:?}",
        lifted_single.variants[0].patch_errors
    );
    // Single-ref `set run.assumes += A_scoped` must preserve `A_parent` and add `A_scoped`.
    let add_op = faro_engine::parse_opline("set App::Sec::Sub::run.assumes += A_scoped")
        .value
        .expect("op");
    let lab_exp = faro_engine::expand_catalog(lab.catalog());
    let patched_single =
        faro_engine::query::patch::apply_ops(lab.catalog(), &lab_exp.origins, None, &[add_op])
            .expect("single-ref += must succeed");
    let formatted_worker =
        faro_engine::fmt::format_file(&patched_single.0.files["App::Sec::Sub"].file);
    assert!(
        formatted_worker.contains("A_parent") && formatted_worker.contains("A_scoped"),
        "single-ref += must keep A_parent and add A_scoped:\n{formatted_worker}"
    );

    // Verify `assume_add` injects A_scoped into App::Sec::Sub (wiring it, eliminating W_ASSUMPTION_UNWIRED if any)
    // and never injects A_priv across namespaces.
    let add_priv = lab.what_if(&WhatIfRequest {
        assume_add: vec!["App::Sec::Defs::A_priv".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        add_priv.variants[0]
            .findings
            .iter()
            .all(|f| f.code != "E_VISIBILITY"),
        "internal assumption must not be injected across namespaces: {:?}",
        add_priv.variants[0].findings
    );

    // 6. Low #6: Deleting `ExtraType` referenced only by `ImportTail::Group` must fail E_DANGLING.
    let del_imp = lab.what_if(&WhatIfRequest {
        shared: vec!["del App::Sec::Defs::ExtraType".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_imp.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING"),
        "deleting item referenced by ImportTail::Group must emit E_DANGLING: {:?}",
        del_imp.variants[0].patch_errors
    );

    // 8. Low #8: Facade `pub import App::Parent as Parent` must include `ParentRow` but NOT `ChildRow`.
    let facade_slice = lab.slice(&SliceRequest {
        targets: vec!["App::Facade".to_owned()],
        view: SliceView::Boundary,
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        facade_slice.is_ok(),
        "facade slice failed: {:?}",
        facade_slice.errors
    );
    let node_ids: Vec<&str> = facade_slice.nodes.iter().map(|n| n.id.as_str()).collect();
    assert!(
        node_ids.contains(&"App::Parent::ParentRow"),
        "facade must include ParentRow: {node_ids:?}"
    );
    assert!(
        !node_ids.contains(&"App::Parent::Child::ChildRow"),
        "facade NamespaceAlias must NOT include nested child namespace ChildRow: {node_ids:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r3_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. High #1: Encapsulation via `ns_aliases` and `default_ns` in both `slice` and `patch`.
    let leak_alias = acme.slice(&SliceRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        targets: vec!["Tokens::signing_keys".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        !leak_alias.is_ok() && leak_alias.errors.iter().any(|e| e.code == "E_UNKNOWN_ID"),
        "Tokens::signing_keys (internal) must not leak via alias: {:?}",
        leak_alias.nodes
    );

    let leak_fallback = acme.slice(&SliceRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        targets: vec!["signing_keys".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        !leak_fallback.is_ok()
            && leak_fallback
                .errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
        "default_ns slice must not fall back to global short_to_fqns: {:?}",
        leak_fallback.nodes
    );

    for bad_op in [
        "del Tokens::signing_keys",
        "add type Tokens::Injected = opaque",
    ] {
        let res = acme.what_if(&WhatIfRequest {
            default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
            shared: vec![bad_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
            "encapsulation bypass op `{bad_op}` must fail E_UNKNOWN_ID: {:?}",
            res.variants[0].patch_errors
        );
    }

    // 2. High #2: `faro_slice` connects assumption edges, non-ok port obligations, and `Source`.
    let refund_slice = acme.slice(&SliceRequest {
        targets: vec![
            "App::Commerce::Checkout::payment.refundPayment".to_owned(),
            "refund_flow".to_owned(),
        ],
        radius: 1,
        max_tokens: 4000,
        include: BTreeSet::from([
            SliceInclude::Contracts,
            SliceInclude::Flows,
            SliceInclude::Assumptions,
        ]),
        ..SliceRequest::default()
    });
    assert!(refund_slice.is_ok());
    assert!(
        refund_slice
            .nodes
            .iter()
            .any(|n| n.section == SliceInclude::Assumptions),
        "radius=1 slice of refundPayment+refund_flow must include wired assumptions: {:?}",
        refund_slice.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    let verify_slot_slice = acme.slice(&SliceRequest {
        targets: vec!["App::Security::Tokens::token_store.verifyRefreshSlot".to_owned()],
        radius: 1,
        max_tokens: 4000,
        include: BTreeSet::from([SliceInclude::Contracts, SliceInclude::Obligations]),
        ..SliceRequest::default()
    });
    assert!(verify_slot_slice.is_ok());
    let obl_ids: Vec<&str> = verify_slot_slice
        .nodes
        .iter()
        .map(|n| n.id.as_str())
        .collect();
    assert!(
        obl_ids
            .iter()
            .any(|id| id.ends_with("RevokeFamilyObligation"))
            && obl_ids
                .iter()
                .any(|id| id.ends_with("SecurityAuditObligation")),
        "radius=1 slice must include CreatesOnFail obligations: {obl_ids:?}"
    );

    // 3. High #3: `.in -=` edits Param::Spread, `.in +=` rejects duplicates, `del s256_challenge` -> E_DANGLING.
    let spread_op = faro_engine::parse_opline(
        "set App::Commerce::Checkout::payment.refundPayment.in -= idem_key",
    )
    .value
    .expect("op");
    let acme_exp = faro_engine::expand_catalog(acme.catalog());
    let (spread_cat, _) =
        faro_engine::query::patch::apply_ops(acme.catalog(), &acme_exp.origins, None, &[spread_op])
            .expect("spread -= must succeed");
    let checkout_fmt =
        faro_engine::fmt::format_file(&spread_cat.files["App::Commerce::Checkout"].file);
    assert!(
        !checkout_fmt.contains("...payments[order_id, idem_key]"),
        "idem_key must be removed from spread param:\n{checkout_fmt}"
    );

    let dup_in = acme.what_if(&WhatIfRequest {
        shared: vec![
            "set App::Commerce::Checkout::payment.refundPayment.in += order_id: Int(1..10)"
                .to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        dup_in.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DUPLICATE_TARGET"),
        "duplicate `.in +=` must emit E_DUPLICATE_TARGET: {:?}",
        dup_in.variants[0].patch_errors
    );

    let del_spec_fn = acme.what_if(&WhatIfRequest {
        shared: vec!["del App::Security::Authentication::OAuth::s256_challenge".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_spec_fn.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING"),
        "deleting spec_fn used in fails guard must emit E_DANGLING: {:?}",
        del_spec_fn.variants[0].patch_errors
    );

    // 4. Medium #4: Wildcard `assumes` on `external` `env []` port that empties via `assume_lift`
    //    must trigger `E_EXTERNAL_WITHOUT_ENV`.
    let dir = std::env::temp_dir().join(format!("faro_carbon_r3_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"c3-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/defs.faro"),
        r#"faro 0.1
namespace App::Defs
pub assumption A_ext: "external guarantee"
"#,
    )
    .expect("defs");
    std::fs::write(
        dir.join("app/empty_local.faro"),
        r"faro 0.1
namespace App::EmptyLocal
import App::Defs::{A_ext}
datastore ext: external()
component c {
  pub port p() -> Unit
    env []
    effects [external(ext)]
    atomic none
  {
    assumes: * + [A_ext]
  }
}
",
    )
    .expect("empty_local");
    std::fs::write(
        dir.join("app/two_local.faro"),
        r#"faro 0.1
namespace App::TwoLocal
assumption A_1: "first"
assumption A_2: "second"
datastore ext: external()
component c {
  pub port p() -> Unit
    env []
    effects [external(ext)]
    atomic none
  {
    assumes: * - [A_1]
  }
}
"#,
    )
    .expect("two_local");
    let mut wc_lab = WorkbenchSession::new(Catalog::load(&dir).expect("load wc_lab"));
    let lift_ext = wc_lab.what_if(&WhatIfRequest {
        assume_lift: vec!["App::Defs::A_ext".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        lift_ext.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "E_EXTERNAL_WITHOUT_ENV"),
        "emptying `* + [A_ext]` in 0-local-asm ns must trigger E_EXTERNAL_WITHOUT_ENV: {:?}",
        lift_ext.variants[0].findings
    );
    let lift_a2 = wc_lab.what_if(&WhatIfRequest {
        assume_lift: vec!["App::TwoLocal::A_2".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        lift_a2.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "E_EXTERNAL_WITHOUT_ENV"),
        "emptying `* - [A_1]` by lifting A_2 must trigger E_EXTERNAL_WITHOUT_ENV: {:?}",
        lift_a2.variants[0].findings
    );
    let _ = std::fs::remove_dir_all(&dir);

    // 5. Medium #5: `.description` on bodyless port & assumption keeps semantic digest invariant (R9).
    let desc_port = acme.what_if(&WhatIfRequest {
        shared: vec![
            "set App::Commerce::Pricing::pricing_engine.vipPromo.description = Updated".to_owned(),
            "set App::Commerce::Checkout::A_no_process_crash.description = Updated".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(desc_port.variants[0].patch_errors.is_empty());
    assert_eq!(
        desc_port.variants[0].digest_after, desc_port.base_digest,
        "bodyless port and assumption .description edits must preserve semantic_digest (R9)"
    );

    // 6. Medium #6: §2.4 `del` clauses, `Macro.payload`, `E_OP_APPLY` on invalid field,
    //    component slice including machines, and `<Facade>@boundary` seed isolation.
    let del_clauses = acme.what_if(&WhatIfRequest {
        shared: vec![
            "del App::Commerce::Checkout::checkout_flow.enforces".to_owned(),
            "del App::Commerce::Checkout::checkout_flow.s4_charge_payment.retry".to_owned(),
            "del App::Commerce::Checkout::checkout_flow.s4_charge_payment.in_map.hold_id"
                .to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_clauses.variants[0].patch_errors.is_empty(),
        "§2.4 del clauses must succeed: {:?}",
        del_clauses.variants[0].patch_errors
    );

    let bad_field = acme.what_if(&WhatIfRequest {
        shared: vec!["set App::Commerce::Checkout::orders.nonexistent_col = Bool".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        bad_field.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_OP_APPLY"),
        "invalid field on existing schema must emit E_OP_APPLY: {:?}",
        bad_field.variants[0].patch_errors
    );

    let payload_op =
        faro_engine::parse_opline("set App::Pipeline::Events::RawTelemetry.payload = Int(1..10)")
            .value
            .expect("op");
    let (payload_cat, _) = faro_engine::query::patch::apply_ops(
        acme.catalog(),
        &acme_exp.origins,
        None,
        &[payload_op],
    )
    .expect("set Macro.payload");
    let events_fmt =
        faro_engine::fmt::format_file(&payload_cat.files["App::Pipeline::Events"].file);
    assert!(
        events_fmt.contains("payload: Int(1..10)"),
        "Macro.payload must update MacroBodyItem::Field:\n{events_fmt}"
    );

    let comp_slice = acme.slice(&SliceRequest {
        targets: vec!["App::Commerce::Checkout::inventory".to_owned()],
        radius: 0,
        include: BTreeSet::from([SliceInclude::Contracts, SliceInclude::Machines]),
        ..SliceRequest::default()
    });
    assert!(comp_slice.is_ok());
    assert!(
        comp_slice
            .nodes
            .iter()
            .any(|n| n.id == "App::Commerce::Checkout::HoldLifecycle"),
        "component target must include component-owned machines at radius=0: {:?}",
        comp_slice.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    let mixed_boundary = acme.slice(&SliceRequest {
        targets: vec![
            "App::Security::Authentication::OAuth::refresh_session_flow".to_owned(),
            "App::Security::Authentication@boundary".to_owned(),
        ],
        view: SliceView::Full,
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(mixed_boundary.is_ok());
    assert!(
        mixed_boundary
            .nodes
            .iter()
            .any(|n| n.id == "App::Security::Authentication::OAuth::refresh_session_flow"),
        "explicit full seed must not be poisoned by <Facade>@boundary: {:?}",
        mixed_boundary
            .nodes
            .iter()
            .map(|n| &n.id)
            .collect::<Vec<_>>()
    );

    // 7 & 8. Low #8: `add flow partial_refund_flow like refund_flow` with default_ns: None,
    //        and dynamic macro child `E_PATTERN_OWNED` in same ops slice.
    let like_no_ns = acme.what_if(&WhatIfRequest {
        shared: vec!["add flow partial_refund_flow like refund_flow".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        like_no_ns.variants[0].patch_errors.is_empty(),
        "add flow like without default_ns must infer ns from like target: {:?}",
        like_no_ns.variants[0].patch_errors
    );

    let dyn_macro = acme.what_if(&WhatIfRequest {
        shared: vec![
            "add std::bus::message! App::Pipeline::Events::NewBus (channel: kafka)".to_owned(),
            "del App::Pipeline::Events::NewBus::Lifecycle".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        dyn_macro.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_PATTERN_OWNED"),
        "deleting synthesized child of freshly-added macro must emit E_PATTERN_OWNED: {:?}",
        dyn_macro.variants[0].patch_errors
    );

    // 9. Delta #1 regressions: counter/column `E_DANGLING`, `pub(in)` Machine via alias, and
    //    facade encapsulation on `App::Facade::Parent` / `App::Facade::svc.secret`.
    for dangling_op in [
        "del App::Commerce::Checkout::ChargeLifecycle.net_captures",
        "del App::Commerce::Checkout::payments.status",
        "del App::Commerce::Checkout::reconciliation_outbox.ticket_id",
    ] {
        let res = acme.what_if(&WhatIfRequest {
            shared: vec![dangling_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING"),
            "`{dangling_op}` must emit E_DANGLING, got: {:?}",
            res.variants[0].patch_errors
        );
    }

    let alias_machine_slice = acme.slice(&SliceRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        targets: vec!["Tokens::TokenFamilyLifecycle".to_owned()],
        radius: 0,
        include: BTreeSet::from([SliceInclude::Machines]),
        ..SliceRequest::default()
    });
    assert!(
        alias_machine_slice.is_ok()
            && alias_machine_slice
                .nodes
                .iter()
                .any(|n| n.id == "App::Security::Tokens::TokenFamilyLifecycle"),
        "pub(in App::Security) machine via Tokens alias must slice cleanly: {:?}",
        alias_machine_slice.errors
    );

    let alias_comp_slice = acme.slice(&SliceRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        targets: vec!["Tokens::token_store".to_owned()],
        radius: 0,
        include: BTreeSet::from([SliceInclude::Contracts, SliceInclude::Machines]),
        ..SliceRequest::default()
    });
    assert!(
        alias_comp_slice.is_ok()
            && alias_comp_slice
                .nodes
                .iter()
                .any(|n| n.id == "App::Security::Tokens::TokenFamilyLifecycle"),
        "Tokens::token_store under OAuth must include pub(in App::Security) TokenFamilyLifecycle: {:?}",
        alias_comp_slice
            .nodes
            .iter()
            .map(|n| &n.id)
            .collect::<Vec<_>>()
    );

    let alias_machine_patch = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        shared: vec!["set Tokens::TokenFamilyLifecycle.description = Updated".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        alias_machine_patch.variants[0].patch_errors.is_empty(),
        "pub(in App::Security) machine patch via alias must succeed: {:?}",
        alias_machine_patch.variants[0].patch_errors
    );

    // Facade visibility test: `App::Facade::Parent` and `App::Facade::svc` must NOT leak `internal` items!
    let fdir = std::env::temp_dir().join(format!("faro_facade_vis_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&fdir);
    std::fs::create_dir_all(fdir.join("app")).expect("mkdir");
    std::fs::write(
        fdir.join("faro.toml"),
        "[catalog]\nname = \"facade-vis\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        fdir.join("app/parent.faro"),
        r"faro 0.1
namespace App::Parent
datastore db: relational()
internal schema priv_tbl @ db { id: Id<priv_tbl> @pk }
pub schema pub_tbl @ db { id: Id<pub_tbl> @pk }
pub component svc {
  internal port secret() -> Unit effects [pure] atomic none
  pub port open() -> Unit effects [pure] atomic none
}
",
    )
    .expect("parent");
    std::fs::write(
        fdir.join("app/facade.faro"),
        r"faro 0.1
namespace App::Facade
pub import App::Parent as Parent
pub import App::Parent::{svc}
",
    )
    .expect("facade");
    let mut flab = WorkbenchSession::new(Catalog::load(&fdir).expect("load flab"));
    let f_alias = flab.slice(&SliceRequest {
        targets: vec!["App::Facade::Parent".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(f_alias.is_ok());
    assert!(
        f_alias.nodes.iter().any(|n| n.id == "App::Parent::pub_tbl")
            && !f_alias
                .nodes
                .iter()
                .any(|n| n.id == "App::Parent::priv_tbl")
            && !f_alias
                .nodes
                .iter()
                .any(|n| n.id == "App::Parent::svc.secret"),
        "App::Facade::Parent must not leak internal items: {:?}",
        f_alias.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );
    let f_comp = flab.slice(&SliceRequest {
        targets: vec!["App::Facade::svc".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(f_comp.is_ok());
    assert!(
        f_comp.nodes.iter().any(|n| n.id == "App::Parent::svc.open")
            && !f_comp
                .nodes
                .iter()
                .any(|n| n.id == "App::Parent::svc.secret"),
        "App::Facade::svc must not leak internal port secret: {:?}",
        f_comp.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );
    let f_patch_secret = flab.what_if(&WhatIfRequest {
        shared: vec!["del App::Facade::svc.secret".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        f_patch_secret.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "del App::Facade::svc.secret must fail E_UNKNOWN_ID: {:?}",
        f_patch_secret.variants[0].patch_errors
    );
    let _ = std::fs::remove_dir_all(&fdir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r4_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. Medium #1: `set <flow>.<step>.in_map.description = <expr>` must parse as Expr (not RawText).
    let in_map_desc = faro_engine::parse_opline("set my_flow.s1.in_map.description = req.desc")
        .value
        .expect("in_map.description must parse");
    assert!(
        matches!(
            in_map_desc,
            faro_engine::syntax::ast::OpLine::Set {
                value: faro_engine::syntax::ast::OpValue::Expr(_),
                ..
            }
        ),
        "in_map.description must produce OpValue::Expr, got: {in_map_desc:?}"
    );

    // 2. Medium #2: `del <schema>.<col>` referenced in expressions / Distinct types -> E_DANGLING.
    let dir = std::env::temp_dir().join(format!("faro_neon_r4_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r4-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/mod.faro"),
        r"faro 0.1
namespace App::Mod
use std::patterns::{idempotent_external}
datastore db: relational()
datastore ext_ds: external()
datastore dec_ds: external()
schema tbl @ db {
  id: Id<tbl> @pk
  expr_col: Int(0..100)
  dist_col: Int(0..100)
}
type DistinctCol = distinct tbl.dist_col
component c1 {
  machine M1 (states: ['Idle', 'Busy'], initial: 'Idle') {
    t_go: 'Idle' -> 'Busy' via p1
  }
  pub port p1() -> Unit
    effects [external(ext_ds)]
    env ['Err']
    atomic none
  {
    requires: tbl.expr_col >= 0
  }
  @idempotent_external(psp: dec_ds, env: 'Err')
  pub port p2() -> Unit
}
component c2 {
  machine M2 (states: ['A', 'B'], initial: 'A') {
    t_ext: 'A' -> 'B' via c1.p1
  }
}
invariant inv_m1 always: M1 == 'Idle' || M1 == 'Busy'
",
    )
    .expect("mod");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r4 lab"));
    for op in [
        "del App::Mod::tbl.expr_col",
        "del App::Mod::tbl.dist_col",
        "del App::Mod::c1",
        "del App::Mod::ext_ds",
        "del App::Mod::dec_ds",
    ] {
        let res = lab.what_if(&WhatIfRequest {
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING"),
            "`{op}` must emit E_DANGLING, got: {:?}",
            res.variants[0].patch_errors
        );
    }

    // 5. Low #5: `add ... like` with extra inline body or bogus source field -> E_OP_APPLY.
    let like_bogus_src = acme.what_if(&WhatIfRequest {
        shared: vec![
            "add flow App::Commerce::Checkout::f2 like App::Commerce::Checkout::refund_flow.bogus"
                .to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        like_bogus_src.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_OP_APPLY"),
        "add flow like with extra source field must emit E_OP_APPLY: {:?}",
        like_bogus_src.variants[0].patch_errors
    );

    // 6. Low #6: Record-valued attr `{ k: c1.p1 }` parses as AttrVal::Record (not BaseType::Record).
    let rec_attr = faro_engine::parse_opline("set App::Mod::c1.custom_rec = { k: c1.p1 }")
        .value
        .expect("record attr must parse");
    assert!(
        matches!(
            rec_attr,
            faro_engine::syntax::ast::OpLine::Set {
                value: faro_engine::syntax::ast::OpValue::AttrVal(
                    faro_engine::syntax::ast::AttrVal::Record(_)
                ),
                ..
            }
        ),
        "record-valued attribute must parse as AttrVal::Record, got: {rec_attr:?}"
    );
    let empty_rec_attr = faro_engine::parse_opline("set App::Mod::c1.custom_rec = {}")
        .value
        .expect("empty record attr must parse");
    assert!(
        matches!(
            empty_rec_attr,
            faro_engine::syntax::ast::OpLine::Set {
                value: faro_engine::syntax::ast::OpValue::AttrVal(
                    faro_engine::syntax::ast::AttrVal::Record(_)
                ),
                ..
            }
        ),
        "empty record attribute must parse as AttrVal::Record, got: {empty_rec_attr:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r4_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. High #1: `faro_slice` must NOT emit `# cycles none` when `Cycles` is excluded from
    //    `include` or when cycles are truncated under tight budgets, and must count dropped
    //    cycles/unknowns in `truncated_count`.
    let no_cycles_inc = acme.slice(&SliceRequest {
        targets: vec!["App::Commerce::Checkout::payment.refundPayment".to_owned()],
        radius: 0,
        include: BTreeSet::from([SliceInclude::Contracts]),
        ..SliceRequest::default()
    });
    assert!(no_cycles_inc.is_ok());
    assert!(
        !no_cycles_inc.rendered.contains("# cycles none"),
        "omitting Cycles from include must not emit `# cycles none`:\n{}",
        no_cycles_inc.rendered
    );

    let cdir = std::env::temp_dir().join(format!("faro_carbon_r4_cyc_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cdir);
    std::fs::create_dir_all(cdir.join("app")).expect("mkdir");
    std::fs::write(
        cdir.join("faro.toml"),
        "[catalog]\nname = \"cyc-r4\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        cdir.join("app/cyc.faro"),
        r"faro 0.1
namespace App::Cyc
component alpha deps [beta] {
  pub port a() -> Unit effects [pure] atomic none
}
component beta deps [alpha] {
  pub port b() -> Unit effects [pure] atomic none
}
",
    )
    .expect("cyc");
    let mut cyc_sess = WorkbenchSession::new(Catalog::load(&cdir).expect("load cyc"));
    let cyc_excl = cyc_sess.slice(&SliceRequest {
        targets: vec!["App::Cyc::alpha.a".to_owned()],
        radius: 0,
        include: BTreeSet::from([SliceInclude::Contracts]),
        ..SliceRequest::default()
    });
    assert!(
        !cyc_excl.rendered.contains("# cycles none"),
        "cyclic catalog with Cycles omitted must not emit `# cycles none`:\n{}",
        cyc_excl.rendered
    );
    let cyc_tight = cyc_sess.slice(&SliceRequest {
        targets: vec!["App::Cyc::alpha.a".to_owned()],
        radius: 0,
        max_tokens: 80,
        include: BTreeSet::from([SliceInclude::Cycles]),
        ..SliceRequest::default()
    });
    assert!(cyc_tight.is_ok());
    assert!(
        !cyc_tight.rendered.contains("# cycles none"),
        "budget-truncated cyclic catalog must never emit `# cycles none`:\n{}",
        cyc_tight.rendered
    );
    if cyc_tight.cycles.is_empty() {
        assert!(
            cyc_tight.truncated_count > 0,
            "dropped cycle must increment truncated_count: {}",
            cyc_tight.rendered
        );
    }
    let _ = std::fs::remove_dir_all(&cdir);

    // 2. Medium #1: Aliased `Macro` targets (`Events::RawTelemetry`, `Events::RawTelemetry::Lifecycle`).
    let alias_macro_set = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::Pipeline::Workers".to_owned()),
        shared: vec!["set Events::RawTelemetry.max_attempts = 5".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        alias_macro_set.variants[0].patch_errors.is_empty(),
        "aliased Macro set must succeed: {:?}",
        alias_macro_set.variants[0].patch_errors
    );
    let alias_macro_del = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::Pipeline::Workers".to_owned()),
        shared: vec!["del Events::RawTelemetry".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        alias_macro_del.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING"),
        "aliased Macro del must emit E_DANGLING: {:?}",
        alias_macro_del.variants[0].patch_errors
    );
    let alias_macro_child = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::Pipeline::Workers".to_owned()),
        shared: vec!["del Events::RawTelemetry::Lifecycle".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        alias_macro_child.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_PATTERN_OWNED"),
        "aliased Macro child del must emit E_PATTERN_OWNED: {:?}",
        alias_macro_child.variants[0].patch_errors
    );

    // 3. Medium #2: Record TypeExpr with named fields works on `Macro.payload`, and invalid
    //    payload on bodyless macro returns `E_OP_APPLY` instead of writing `m.attrs`.
    let rec_payload = acme.what_if(&WhatIfRequest {
        shared: vec![
            "set App::Pipeline::Events::TelemetryDlq.payload = { event_id: EventId, device_id: DeviceId }"
                .to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        rec_payload.variants[0].patch_errors.is_empty(),
        "record TypeExpr with named fields on Macro.payload must succeed: {:?}",
        rec_payload.variants[0].patch_errors
    );
    let bad_bodyless_payload = acme.what_if(&WhatIfRequest {
        shared: vec![
            "add std::bus::message! App::Pipeline::Events::NewBus (channel: kafka)".to_owned(),
            "set App::Pipeline::Events::NewBus.payload = 123".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        bad_bodyless_payload.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_OP_APPLY"),
        "non-type payload on bodyless macro must emit E_OP_APPLY: {:?}",
        bad_bodyless_payload.variants[0].patch_errors
    );

    // 4. Medium #3: `assume_lift` respects `default_ns` isolation & `internal` visibility.
    let lift_foreign = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        assume_lift: vec!["A_worker_no_crash".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        lift_foreign.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "unqualified foreign assumption under default_ns must fail E_UNKNOWN_ID: {:?}",
        lift_foreign.variants[0].patch_errors
    );

    // 5. Medium #4 + Low #1: `del <schema>` referenced in port `requires`, `del <flow>` referenced
    //    in `source invokes`, `del port.atomic` decorator guard, `del RawTelemetry.description`,
    //    and `del <datastore>.description`.
    let del_dec_atomic = acme.what_if(&WhatIfRequest {
        shared: vec!["del App::Commerce::Checkout::inventory.reserveStock.atomic".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_dec_atomic.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_PATTERN_OWNED"),
        "del decorated port.atomic must emit E_PATTERN_OWNED: {:?}",
        del_dec_atomic.variants[0].patch_errors
    );
    let del_descs = acme.what_if(&WhatIfRequest {
        shared: vec![
            "del App::Pipeline::Events::RawTelemetry.description".to_owned(),
            "del App::Commerce::Checkout::commerce_db.description".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_descs.variants[0].patch_errors.is_empty(),
        "del .description on Macro and Datastore must succeed: {:?}",
        del_descs.variants[0].patch_errors
    );

    let sdir = std::env::temp_dir().join(format!("faro_carbon_r4_dang_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&sdir);
    std::fs::create_dir_all(sdir.join("app")).expect("mkdir");
    std::fs::write(
        sdir.join("faro.toml"),
        "[catalog]\nname = \"dang-r4\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        sdir.join("app/mod.faro"),
        r"faro 0.1
namespace App::Mod
datastore db: relational()
schema tbl @ db {
  id: Id<tbl> @pk
  x: Int(0..10)
}
component svc {
  pub port work() -> Unit
    effects [pure]
    atomic none
  {
    requires: tbl.x >= 0
  }
}
flow my_flow : exemplary for svc.work {
  steps {
    s1: _ = svc.work() -> ok
  }
}
source src_a (invokes: my_flow)
",
    )
    .expect("mod");
    let mut dlab = WorkbenchSession::new(Catalog::load(&sdir).expect("load dlab"));
    for op in ["del App::Mod::tbl", "del App::Mod::my_flow"] {
        let res = dlab.what_if(&WhatIfRequest {
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING"),
            "`{op}` must emit E_DANGLING: {:?}",
            res.variants[0].patch_errors
        );
    }
    let del_plain_port = dlab.what_if(&WhatIfRequest {
        shared: vec![
            "del App::Mod::svc.work.atomic".to_owned(),
            "del App::Mod::svc.work.out".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_plain_port.variants[0].patch_errors.is_empty(),
        "del plain port.atomic and port.out must succeed: {:?}",
        del_plain_port.variants[0].patch_errors
    );
    let _ = std::fs::remove_dir_all(&sdir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r5_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. Medium #1: Unqualified group-imported targets under `default_ns` resolve cleanly in `patch.rs`.
    for op in [
        "set pricing_engine.priceCart.fails += 'Err'",
        "add port checkout_service.myPrice like pricing_engine.priceCart",
        "set PricedCart.description = Updated",
    ] {
        let res = acme.what_if(&WhatIfRequest {
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0].patch_errors.is_empty(),
            "group-imported op `{op}` under Checkout default_ns must succeed: {:?}",
            res.variants[0].patch_errors
        );
    }
    let del_grp = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        shared: vec!["del pricing_engine.priceCart".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_grp.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING"),
        "del group-imported pricing_engine.priceCart must emit E_DANGLING: {:?}",
        del_grp.variants[0].patch_errors
    );

    // 2. Medium #2: `assume_add` injects assumptions into flows that omit an explicit `concurrency(...)`.
    // 3. Low #1 & #2: `del <Macro>` catches `TypeRhs::Distinct` / port `creates_on_ok`, and aliased
    //    `pub import` of `NamespaceAlias` resolves in `slice.rs`.
    let dir = std::env::temp_dir().join(format!("faro_neon_r5_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r5-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/leaf.faro"),
        r"faro 0.1
namespace App::Leaf
datastore db: relational()
pub schema LeafRow @ db { id: Id<LeafRow> @pk }
",
    )
    .expect("leaf");
    std::fs::write(
        dir.join("app/mid.faro"),
        r"faro 0.1
namespace App::Mid
pub import App::Leaf as Leaf
",
    )
    .expect("mid");
    std::fs::write(
        dir.join("app/top.faro"),
        r#"faro 0.1
namespace App::Top
import App::Mid as Mid
use std::bus::{message}
pub assumption A_opt: "optional assumption"
datastore ext: external()
message! Evt (channel: kafka) { payload: Int(1..10) }
type DistinctEvt = distinct Evt::Payload
component svc {
  pub port call() -> Unit
    effects [external(ext)]
    env ['Timeout']
    atomic none
}
flow no_conc_flow : exemplary for svc.call {
  steps {
    s1: _ = svc.call() ?env['Timeout'] -> ok
  }
}
"#,
    )
    .expect("top");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r5 lab"));
    // Medium #2: `assume_add: ["App::Top::A_opt"]` wires A_opt into `no_conc_flow` (eliminating W_ASSUMPTION_UNWIRED).
    let added = lab.what_if(&WhatIfRequest {
        assume_add: vec!["App::Top::A_opt".to_owned()],
        depth: WhatIfDepth::Impact,
        include_preexisting: true,
        ..WhatIfRequest::default()
    });
    assert!(added.variants[0].patch_errors.is_empty());
    assert!(
        !added.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "W_ASSUMPTION_UNWIRED" && f.message.contains("A_opt")),
        "assume_add must wire A_opt into flow without explicit concurrency(...): {:?}",
        added.variants[0].findings
    );

    // Low #1: `del App::Top::Evt` must emit `E_DANGLING` because of `type DistinctEvt = distinct Evt::Payload`.
    let del_evt = lab.what_if(&WhatIfRequest {
        shared: vec!["del App::Top::Evt".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_evt.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING"),
        "del Macro referenced by TypeRhs::Distinct must emit E_DANGLING: {:?}",
        del_evt.variants[0].patch_errors
    );

    // Low #2: `slice` on `Mid::Leaf` under `default_ns: Some("App::Top")` resolves aliased `pub import` NamespaceAlias!
    let aliased_ns_slice = lab.slice(&SliceRequest {
        default_ns: Some("App::Top".to_owned()),
        targets: vec!["Mid::Leaf".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        aliased_ns_slice.is_ok()
            && aliased_ns_slice
                .nodes
                .iter()
                .any(|n| n.id == "App::Leaf::LeafRow"),
        "aliased pub import NamespaceAlias Mid::Leaf must resolve: {:?}",
        aliased_ns_slice.errors
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r5_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. High #1: Multi-segment `add` under an existing ancestor namespace must fail E_UNKNOWN_ID
    //    rather than injecting `::` into AST item names.
    for op in [
        "add type App::Security::Authentication::Oauth::Foo = opaque",
        "add flow App::Security::Authentication::Oauth::f2 like App::Security::Authentication::OAuth::exchange_code_flow",
        "add std::bus::message! App::Pipeline::Events::Sub::Bus (channel: kafka)",
    ] {
        let res = acme.what_if(&WhatIfRequest {
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
            "typo/nested add `{op}` must emit E_UNKNOWN_ID: {:?}",
            res.variants[0].patch_errors
        );
    }

    // 2. High #2: `#TAG_LIT` suffixes on op-line target / like / invokes refs must fail E_OP_PARSE.
    for bad_tagged in [
        "del App::Commerce::Checkout::payment.refundPayment#'Bad'",
        "set App::Commerce::Checkout::checkout_flow.s4_charge_payment.on_fail#'Bad' = { 'Other' => c1_release_stock }",
        "add port App::Commerce::Checkout::payment.p2#'Bad' like App::Commerce::Checkout::payment.refundPayment",
        "add port App::Commerce::Checkout::payment.p2 like App::Commerce::Checkout::payment.refundPayment#'Bad'",
        "set App::Commerce::Checkout::checkout_flow.s4_charge_payment.invokes = payment.charge#'Bad'",
    ] {
        let parsed = faro_engine::parse_opline(bad_tagged);
        assert!(
            parsed.value.is_none() && !parsed.diagnostics.is_empty(),
            "tagged op-line `{bad_tagged}` must be rejected at parse time"
        );
    }

    // 3. Medium #3: `faro_slice` `E_UNKNOWN_ID` `nearest` must filter by `view: Boundary` and `default_ns`.
    let bnd_err = acme.slice(&SliceRequest {
        targets: vec!["HoldLifecycl".to_owned()],
        view: SliceView::Boundary,
        ..SliceRequest::default()
    });
    assert!(!bnd_err.is_ok());
    assert!(
        bnd_err.errors[0]
            .nearest
            .iter()
            .all(|c| c != "App::Commerce::Checkout::HoldLifecycle"),
        "Boundary view nearest must not leak internal HoldLifecycle: {:?}",
        bnd_err.errors[0].nearest
    );
    let scoped_err = acme.slice(&SliceRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        targets: vec!["TokenFamilyLifecycl".to_owned()],
        ..SliceRequest::default()
    });
    assert!(!scoped_err.is_ok());
    assert!(
        scoped_err.errors[0]
            .nearest
            .iter()
            .all(|c| !c.contains("TokenFamilyLifecycle")),
        "default_ns nearest must not leak foreign internal/scoped symbols: {:?}",
        scoped_err.errors[0].nearest
    );

    // 4. Medium #4 + Low #6: Port name must not shadow group-imported schema in `file_declares_item_locally`,
    //    and `set <port>.fails += '<Tag>' when <guard>` must overwrite existing tag's guard.
    let dir = std::env::temp_dir().join(format!("faro_carbon_r5_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r5c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/shared.faro"),
        r"faro 0.1
namespace App::Shared
datastore db: relational()
pub schema orders @ db { id: Id<orders> @pk }
",
    )
    .expect("shared");
    std::fs::write(
        dir.join("app/consumer.faro"),
        r"faro 0.1
namespace App::Consumer
import App::Shared::{orders}
component svc {
  pub port orders(x: Int(0..10)) -> Unit
    fails ['Bad']
    effects [pure]
    atomic none
}
",
    )
    .expect("consumer");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r5c"));
    let col_add = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Consumer".to_owned()),
        shared: vec!["add column orders.note Bool = false".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        col_add.variants[0].patch_errors.is_empty(),
        "port named `orders` must not shadow imported schema `orders`: {:?}",
        col_add.variants[0].patch_errors
    );

    let guard_op =
        faro_engine::parse_opline("set App::Consumer::svc.orders.fails += 'Bad' when in.x == 0")
            .value
            .expect("guard op");
    let lab_exp = faro_engine::expand_catalog(lab.catalog());
    let (guarded_cat, _) =
        faro_engine::query::patch::apply_ops(lab.catalog(), &lab_exp.origins, None, &[guard_op])
            .expect("fails += with guard");
    let consumer_fmt = faro_engine::fmt::format_file(&guarded_cat.files["App::Consumer"].file);
    assert!(
        consumer_fmt.contains("'Bad' when in.x == 0"),
        "fails += must overwrite existing tag with new guard:\n{consumer_fmt}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn query_coverage_patch_and_what_if_edge_cases() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. Exercise all remaining `del` port clauses, step clauses, and top-level `.description` ops.
    let dir = std::env::temp_dir().join(format!("faro_cov_edge_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"cov-edge\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/defs.faro"),
        r#"faro 0.1
namespace App::Defs
use std::bus::{message}
pub assumption A_pub: "public assumption"
internal assumption A_int: "internal assumption"
pub message! PubBus (channel: kafka) {
  description "pub bus"
  payload: Int(1..10)
}
"#,
    )
    .expect("defs");
    std::fs::write(
        dir.join("app/facade.faro"),
        r"faro 0.1
namespace App::Facade
pub import App::Defs::{PubBus, A_pub}
",
    )
    .expect("facade");
    std::fs::write(
        dir.join("app/main.faro"),
        r#"faro 0.1
namespace App::Main
import App::Facade as Fac
import App::Defs as Defs
datastore db: relational() {
  description "db desc"
}
lock l1 (rank: 1)
obligation ob1 (scope: actor_local)
obligation ob2 (scope: actor_local)
type T1 = Int(1..10)
spec fn sf1(x: Int(1..10)) -> Bool
schema S1 @ db {
  description "schema desc"
  id: Id<S1> @pk
  unused_col: Int(0..10)
  used_col: Int(0..10)
}
assumption A_main: "main asm"
component comp1 {
  description "comp desc"
  machine M1 (states: ['Idle', 'Run'], initial: 'Idle') {
    description "m desc"
    ghost counter c1: Int(0..10) = 0
    t_run: 'Idle' -> 'Run' via p1
    t_noop: 'Run' -> 'Idle' via p2
  }
  pub port p1(x: Int(0..10)) -> Int(0..10)
    fails ['F1', 'F2']
    env ['E1']
    effects [reads(S1), writes(S1)]
    atomic lock(l1)
  {
    description "port desc"
    requires: in.x >= 0
    ok_when: in.x <= 10
    ensures_ok: out >= 0
    assumes: * + [Fac::A_pub]
    creates_on_ok: [ob1]
    creates_on_fail: { 'F1' => [ob1] }
    creates_on_env: { 'E1' => [ob1] }
    discharges_on_ok: [ob1]
    discharges_if_active_on_ok: [ob1]
    discharges_on_fail: { 'F2' => [ob1] }
  }
  pub port p2() -> Unit
    effects [pure]
    atomic none
}
invariant inv1 by [comp1] always: M1.state == 'Idle' || M1.state == 'Run'
flow f1 : exemplary for comp1.p1 {
  description "flow desc"
  concurrency(max_actors: 1, assumes: A_main)
  steps {
    s1: _ = comp1.p1(x: 1)
      retry(env: ['E1'], max_attempts: 2)
      ?fail['F1'] ?env['E1']
      on_fail { 'F2' => c_end }
      on_env { 'E1' => c_end }
      -> ok
  }
  compensate {
    c_end: _ = comp1.p2() -> err('Failed')
  }
}
source src1 (invokes: f1, assumes: [A_main])
"#,
    )
    .expect("main");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load cov lab"));

    // Delete all port clauses, step clauses, machine members, unused schema column, and descriptions.
    let del_ops = vec![
        "del App::Main::comp1.p1.fails",
        "del App::Main::comp1.p1.env",
        "del App::Main::comp1.p1.effects",
        "del App::Main::comp1.p1.assumes",
        "del App::Main::comp1.p1.ok_when",
        "del App::Main::comp1.p1.requires",
        "del App::Main::comp1.p1.ensures_ok",
        "del App::Main::comp1.p1.creates_on_ok",
        "del App::Main::comp1.p1.creates_on_fail",
        "del App::Main::comp1.p1.creates_on_env",
        "del App::Main::comp1.p1.discharges_on_ok",
        "del App::Main::comp1.p1.discharges_if_active_on_ok",
        "del App::Main::comp1.p1.discharges_on_fail",
        "del App::Main::comp1.p1.description",
        "del App::Main::f1.s1.next",
        "del App::Main::f1.s1.on_fail",
        "del App::Main::f1.s1.on_env",
        "del App::Main::f1.s1.fails",
        "del App::Main::f1.s1.env",
        "del App::Main::f1.description",
        "del App::Main::S1.description",
        "del App::Main::S1.unused_col",
        "del App::Main::M1.description",
        "del App::Main::M1.c1",
        "del App::Main::M1.t_noop",
        "del App::Main::comp1.description",
        "del App::Main::db.description",
        "del App::Main::l1.description",
        "del App::Main::ob1.description",
        "del App::Main::src1.description",
        "del App::Main::T1.description",
        "del App::Main::sf1.description",
        "del App::Main::inv1.description",
        "del App::Main::ob2",
        "del App::Main::T1",
        "del App::Main::sf1",
        "del App::Main::src1",
    ];
    let del_res = lab.what_if(&WhatIfRequest {
        shared: del_ops.into_iter().map(str::to_owned).collect(),
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_res.variants[0].patch_errors.is_empty(),
        "valid del ops must succeed: {:?}",
        del_res.variants[0].patch_errors
    );

    // Exercise set mutations: wildcard port.assumes `+=`/`-=`, single-ref flow.assumes `-=`/`=`,
    // port obligation `+=`/`-=`, step `fails`/`env` `=`/`+=`/`-=`, facade macro set, and `set` error paths.
    let set_ops = vec![
        "set App::Main::comp1.p1.assumes += A_main",
        "set App::Main::comp1.p1.assumes -= Fac::A_pub",
        "set App::Main::comp1.p1.creates_on_ok += ob2",
        "set App::Main::comp1.p1.creates_on_ok -= ob1",
        "set App::Main::comp1.p1.creates_on_fail += { 'F2' => [ob2] }",
        "set App::Main::comp1.p1.creates_on_fail -= { 'F1' => [ob1] }",
        "set App::Main::comp1.p1.effects += [pure]",
        "set App::Main::comp1.p1.effects -= [reads(S1)]",
        "set App::Main::comp1.p1.fails -= 'F2'",
        "set App::Main::comp1.p1.env -= 'E1'",
        "set App::Main::f1.assumes -= A_main",
        "set App::Main::f1.assumes = [A_main]",
        "set App::Main::f1.s1.fails += 'F2'",
        "set App::Main::f1.s1.fails -= 'F1'",
        "set App::Main::f1.s1.env += 'E2'",
        "set App::Main::f1.s1.env -= 'E1'",
        "set App::Main::f1.s1.on_fail -= { 'F2' => c_end }",
        "set App::Main::f1.s1.on_env -= { 'E1' => c_end }",
        "set App::Facade::PubBus.max_attempts = 3",
    ];
    let set_res = lab.what_if(&WhatIfRequest {
        shared: set_ops.into_iter().map(str::to_owned).collect(),
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        set_res.variants[0].patch_errors.is_empty(),
        "valid set ops must succeed: {:?}",
        set_res.variants[0].patch_errors
    );

    // Unsupported `set` fields on existing items must emit `E_OP_APPLY`.
    for bad_set in [
        "set App::Main::A_main.bogus = 1",
        "set App::Main::comp1.bogus = 1",
        "set App::Main::T1.bogus = 1",
        "set App::Main::sf1.bogus = 1",
        "set App::Main::inv1.bogus = 1",
        "set App::Main::comp1.p1.bogus = 1",
        "set App::Main::f1.s1.bogus = 1",
        "set App::Main::S1.used_col += Bool",
        "set App::Main::M1.initial += 'Idle'",
        "add port App::Main::comp1.p3 like App::Main::comp1.p1 () -> Unit effects [pure] atomic none",
        "add port App::Main::comp1.p3.extra like App::Main::comp1.p1",
        "add port App::Main::comp1.p3 like App::Main::comp1.p1.extra",
        "add flow App::Main::f1.extra like App::Main::f1",
        "add std::bus::message! App::Main::comp1.bad_mac (channel: kafka)",
    ] {
        let res = lab.what_if(&WhatIfRequest {
            shared: vec![bad_set.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_OP_APPLY" || e.code == "E_OP_PARSE"),
            "invalid op `{bad_set}` must emit E_OP_APPLY/E_OP_PARSE: {:?}",
            res.variants[0].patch_errors
        );
    }

    // Exercise `resolve_assumption_from_ns` / `resolve_assumption_targets` across alias, facade, and `default_ns`.
    let alias_lift = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Main".to_owned()),
        assume_lift: vec!["Fac::A_pub".to_owned(), "A_main".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(alias_lift.variants[0].patch_errors.is_empty());

    let facade_fqn_lift = lab.what_if(&WhatIfRequest {
        assume_lift: vec!["App::Facade::A_pub".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(facade_fqn_lift.variants[0].patch_errors.is_empty());

    let priv_alias_lift = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Main".to_owned()),
        assume_lift: vec!["Defs::A_int".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        priv_alias_lift.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "lifting internal assumption via alias must fail E_UNKNOWN_ID"
    );

    // Exercise `render_budget_error` (both < 80 and >= 80 overflow with long catalog name, Line + JSON)
    // and `render_what_if_json_budgeted` tight trimming across variants + nearest + compare.
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let low_bud = acme.what_if(&WhatIfRequest {
            max_tokens: 40,
            format: fmt,
            ..WhatIfRequest::default()
        });
        assert!(low_bud.budget_error && low_bud.rendered.contains("E_BUDGET"));
    }

    let mut variants = BTreeMap::new();
    variants.insert("v1".to_owned(), vec!["del refund_flw".to_owned()]);
    variants.insert("v2".to_owned(), vec!["del checkout_flw".to_owned()]);
    let tight_json = acme.what_if(&WhatIfRequest {
        variants,
        depth: WhatIfDepth::Impact,
        max_tokens: 120,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(
        tight_json.tok_used <= 120,
        "tight JSON what_if must obey max_tokens=120, got {}: {}",
        tight_json.tok_used,
        tight_json.rendered
    );

    // Long catalog name overflow at max_tokens=80 (Line + JSON) must trigger compact E_BUDGET <= 80.
    let mut long_cat = Catalog::load(&dir).expect("load for long name");
    long_cat.manifest.name = "very_long_catalog_domain_identifier_".repeat(12);
    let mut long_sess = WorkbenchSession::new(long_cat);
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let ov = long_sess.what_if(&WhatIfRequest {
            max_tokens: 80,
            depth: WhatIfDepth::Impact,
            format: fmt,
            ..WhatIfRequest::default()
        });
        assert!(ov.budget_error && ov.tok_used <= 80);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn neon_r6_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. Medium #1: Deleting a top-level macro and re-adding or replacing it in the same op list
    //    must not hit a stale pre-patch `origins` entry (`E_PATTERN_OWNED`), while newly re-added
    //    macro children remain protected.
    let dir = std::env::temp_dir().join(format!("faro_neon_r6_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r6-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/topic.faro"),
        r#"faro 0.1
namespace App::Topic
use std::bus::{message}
pub assumption A_ok: "durable broker"
message! Topic (partition: id, terminal: true, assumes: [A_ok]) {
  payload: Int(1..10)
}
"#,
    )
    .expect("topic");
    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r6 lab"));
    let readd_macro = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Topic".to_owned()),
        shared: vec![
            "del Topic".to_owned(),
            "add std::bus::message! Topic (partition: id, terminal: true, assumes: [A_ok])"
                .to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        readd_macro.variants[0].patch_errors.is_empty(),
        "del + re-add of top-level macro in same op list must succeed: {:?}",
        readd_macro.variants[0].patch_errors
    );
    let replace_with_lock = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Topic".to_owned()),
        shared: vec![
            "del Topic".to_owned(),
            "add lock Topic (partition: id, rank: 1)".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        replace_with_lock.variants[0].patch_errors.is_empty(),
        "del macro + add lock with same name must succeed: {:?}",
        replace_with_lock.variants[0].patch_errors
    );

    // 2. Medium #2: Nonexistent `default_ns` must reject unqualified targets with `E_UNKNOWN_ID`
    //    rather than falling through to global lookup or single-file fallback.
    let bad_ns_acme = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::DoesNotExist".to_owned()),
        shared: vec!["set checkout_flow.max_actors = 1".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        bad_ns_acme.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "nonexistent default_ns must fail E_UNKNOWN_ID on multi-file catalog: {:?}",
        bad_ns_acme.variants[0].patch_errors
    );
    let bad_ns_single = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::DoesNotExist".to_owned()),
        shared: vec!["add lock extra (partition: id, rank: 1)".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        bad_ns_single.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "nonexistent default_ns must fail E_UNKNOWN_ID on 1-file catalog: {:?}",
        bad_ns_single.variants[0].patch_errors
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn carbon_r6_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. High #1: Multi-line op strings (including `\n` / `\r` inside `.description`) must fail E_OP_PARSE.
    for multiline in [
        "set App::Commerce::Checkout::payment.charge.description = Charge card\nset App::Commerce::Checkout::payment.charge.env += 'Timeout'",
        "set App::Commerce::Checkout::payment.charge.description = Charge card\r\nsecond",
        "add port App::Commerce::Checkout::payment.p2(x: Int(0..10))\n -> Unit effects [pure] atomic none",
    ] {
        let parsed = faro_engine::parse_opline(multiline);
        assert!(
            parsed.value.is_none() && !parsed.diagnostics.is_empty(),
            "multiline op-line must fail E_PARSE: {multiline:?}"
        );
        let res = acme.what_if(&WhatIfRequest {
            shared: vec![multiline.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_OP_PARSE"),
            "multiline op-line must emit E_OP_PARSE in what_if: {:?}",
            res.variants[0].patch_errors
        );
    }

    // 2. Medium #1: Top-level `add` colliding with a component-owned `Machine` name must emit `E_DUPLICATE_TARGET`.
    for dup_op in [
        "add lock App::Commerce::Checkout::ChargeLifecycle (partition: order_id, rank: 9)",
        "add flow App::Commerce::Checkout::ChargeLifecycle like App::Commerce::Checkout::refund_flow",
        "add type App::Commerce::Checkout::ChargeLifecycle = opaque",
    ] {
        let res = acme.what_if(&WhatIfRequest {
            shared: vec![dup_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DUPLICATE_TARGET"),
            "colliding top-level add `{dup_op}` must emit E_DUPLICATE_TARGET: {:?}",
            res.variants[0].patch_errors
        );
    }

    // 3. Medium #2: `collect_expr_paths` must traverse `Expr::Call` and `Expr::Record` so
    //    invariants referencing schemas inside calls/records connect in `faro_slice`.
    let dir = std::env::temp_dir().join(format!("faro_carbon_r6_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r6c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/mod.faro"),
        r"faro 0.1
namespace App::Mod
datastore db: relational()
schema discounts @ db {
  id: Id<discounts> @pk
  pct: Int(0..50)?
}
component svc {
  pub port p() -> Unit effects [pure] atomic none
}
invariant non_neg by [svc] always: unwrap_or(discounts.pct, 0) >= 0
",
    )
    .expect("mod");
    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r6c lab"));
    let from_schema = lab.slice(&SliceRequest {
        targets: vec!["App::Mod::discounts".to_owned()],
        radius: 1,
        include: BTreeSet::from([SliceInclude::Schemas, SliceInclude::Invariants]),
        ..SliceRequest::default()
    });
    assert!(
        from_schema.is_ok()
            && from_schema
                .nodes
                .iter()
                .any(|n| n.id == "App::Mod::non_neg"),
        "radius=1 slice of `discounts` must include invariant `non_neg` using `unwrap_or(...)`: {:?}",
        from_schema.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );
    let from_inv = lab.slice(&SliceRequest {
        targets: vec!["App::Mod::non_neg".to_owned()],
        radius: 1,
        include: BTreeSet::from([SliceInclude::Schemas, SliceInclude::Invariants]),
        ..SliceRequest::default()
    });
    assert!(
        from_inv.is_ok() && from_inv.nodes.iter().any(|n| n.id == "App::Mod::discounts"),
        "radius=1 slice of `non_neg` must include `discounts`: {:?}",
        from_inv.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r7_regressions() {
    let dir = std::env::temp_dir().join(format!("faro_neon_r7_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r7-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/main.faro"),
        r#"faro 0.1
namespace App::Lab
use std::bus::{message}
use std::patterns::{lifecycle}

pub assumption A_ok: "durable broker"
pub obligation OblOkWhen (partition: id)
pub obligation OblFailGuard (partition: id)
pub obligation OblMachGuard (partition: id)

message! EvtBy (partition: id, terminal: true, assumes: [A_ok]) {
  payload: { id: Int(1..10) }
}
message! EvtInvoke (partition: id, terminal: true, assumes: [A_ok]) {
  payload: { id: Int(1..10) }
}
message! EvtVia (partition: id, terminal: true, assumes: [A_ok]) {
  payload: { id: Int(1..10) }
}
message! EvtGuard (partition: id, terminal: true, assumes: [A_ok]) {
  payload: { id: Int(1..10) }
}
message! EvtObl (partition: id, terminal: true, assumes: [A_ok]) {
  payload: { id: Int(1..10) }
}
message! EvtPayload (partition: id, terminal: true, assumes: [A_ok]) {
  payload: { id: Int(1..10) }
}
message! EvtOther (partition: id, terminal: true, assumes: [A_ok]) {
  payload: EvtPayload::Payload
}
pub obligation EvtCleanup (partition: id, cleanup_via: EvtObl.dead_letter)

component svc {
  pub port p_ok() -> Unit
    effects [pure]
    atomic none
    {
      ok_when: !active(OblOkWhen)
    }
  pub port p_fail() -> Unit
    effects [pure]
    atomic none
    fails ['Err' when active(OblFailGuard)]
  pub port p_trig() -> Unit
    effects [pure]
    atomic none

  machine M1 (states: ['A', 'B'], init: 'A') {
    @stutter_on_err([EvtVia.publish])
    'A' -> 'B' via EvtVia.publish
    'B' -> 'A' via p_trig when !active(OblMachGuard) && EvtGuard::Lifecycle.state == 'Pending'
  }
  machine M2 = lifecycle!(
    states: ['Init', 'Done'],
    init: 'Init',
    transitions: {
      EvtVia.publish.ok: ['Init' -> 'Done'],
    },
  )
}

invariant inv_by by [EvtBy] always: true
invariant inv_invoke by [svc] on invoke EvtInvoke.publish: true
"#,
    )
    .expect("main.faro");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r7 lab"));

    // 1. Medium #1: `del` on top-level macros referenced by invariant `by`/`on invoke`,
    //    machine `via`/guard/attr/pattern, obligation attrs, and another macro's body must
    //    emit `E_DANGLING`.
    for (mac, expected_ref) in [
        ("EvtBy", "App::Lab::inv_by"),
        ("EvtInvoke", "App::Lab::inv_invoke"),
        ("EvtVia", "App::Lab::M1"),
        ("EvtGuard", "App::Lab::M1"),
        ("EvtObl", "App::Lab::EvtCleanup"),
        ("EvtPayload", "App::Lab::EvtOther"),
    ] {
        let res = lab.what_if(&WhatIfRequest {
            default_ns: Some("App::Lab".to_owned()),
            shared: vec![format!("del {mac}")],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING" && e.message.contains(expected_ref)),
            "del {mac} must emit E_DANGLING citing `{expected_ref}`, got: {:?}",
            res.variants[0].patch_errors
        );
    }

    // 2. Medium #2: `del` on obligations referenced only in port `ok_when`, port `fails` guard,
    //    or machine transition `guard` must emit `E_DANGLING`.
    for (obl, expected_ref) in [
        ("OblOkWhen", "App::Lab::svc.p_ok"),
        ("OblFailGuard", "App::Lab::svc.p_fail"),
        ("OblMachGuard", "App::Lab::M1"),
    ] {
        let res = lab.what_if(&WhatIfRequest {
            default_ns: Some("App::Lab".to_owned()),
            shared: vec![format!("del {obl}")],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING" && e.message.contains(expected_ref)),
            "del {obl} must emit E_DANGLING citing `{expected_ref}`, got: {:?}",
            res.variants[0].patch_errors
        );
    }

    // 3. Low #1: `add std::bus::message!` defaults to `Visibility::Internal` (like all other `add` ops),
    //    so a cross-namespace caller cannot import it without explicit `pub`.
    let raw = Catalog::load(&dir).expect("load raw");
    let add_op = faro_engine::parse_opline(
        "add std::bus::message! EvtNew (partition: id, terminal: true, assumes: [A_ok])",
    )
    .value
    .expect("parse add macro");
    let patched =
        faro_engine::query::patch::apply_ops(&raw, &BTreeMap::new(), Some("App::Lab"), &[add_op])
            .expect("add macro succeeds");
    let file = patched.0.files.get("App::Lab").expect("file");
    let new_entry = file
        .file
        .entries
        .iter()
        .find(|e| matches!(&e.kind, faro_engine::syntax::ast::TopEntryKind::Macro(m) if m.name == "EvtNew"))
        .expect("EvtNew inserted");
    assert_eq!(
        new_entry.vis,
        Some(faro_engine::syntax::ast::Visibility::Internal),
        "add macro must default to Visibility::Internal"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r7_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. High #1: `E_NAMESPACE_IMPORT_CYCLE` must surface in both `slice` cycles and `what_if` cycle deltas.
    let dir = std::env::temp_dir().join(format!("faro_carbon_r7_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r7c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/a.faro"),
        r"faro 0.1
namespace App::A
import App::B
pub type TA = Int(1..10)
",
    )
    .expect("a.faro");
    std::fs::write(
        dir.join("app/b.faro"),
        r"faro 0.1
namespace App::B
import App::A
pub type TB = Int(1..10)
",
    )
    .expect("b.faro");
    let mut cyc_lab = WorkbenchSession::new(Catalog::load(&dir).expect("load cyc lab"));
    let cyc_slice = cyc_lab.slice(&SliceRequest {
        targets: vec!["App::A".to_owned()],
        radius: 0,
        include: BTreeSet::from([SliceInclude::Contracts, SliceInclude::Cycles]),
        ..SliceRequest::default()
    });
    assert!(
        cyc_slice
            .cycles
            .iter()
            .any(|c| c.starts_with("E_NAMESPACE_IMPORT_CYCLE:")),
        "slice must report E_NAMESPACE_IMPORT_CYCLE, got: {:?}",
        cyc_slice.cycles
    );

    // 2. High #2: `resolve_target` must enforce `default_ns` visibility on direct FQN/namespace/component
    //    hits AND resolve local scope before a colliding 1-segment namespace.
    let hidden_ds = acme.slice(&SliceRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        targets: vec!["App::Security::Tokens::signing_keys".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        hidden_ds.errors.iter().any(|e| e.code == "E_UNKNOWN_ID"),
        "internal datastore must not leak across namespaces via direct FQN: {:?}",
        hidden_ds.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );
    let hidden_mach = acme.slice(&SliceRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        targets: vec!["App::Security::Tokens::TokenFamilyLifecycle".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        hidden_mach.errors.iter().any(|e| e.code == "E_UNKNOWN_ID"),
        "pub(in App::Security) machine must not leak to Checkout: {:?}",
        hidden_mach.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );
    let ns_blocked_checkout = acme.slice(&SliceRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        targets: vec!["App::Security::Tokens".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        ns_blocked_checkout
            .errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID")
            && ns_blocked_checkout.nodes.is_empty(),
        "namespace with no nodes visible to Checkout must return E_UNKNOWN_ID: {:?}",
        ns_blocked_checkout
            .nodes
            .iter()
            .map(|n| &n.id)
            .collect::<Vec<_>>()
    );
    let ns_filtered_oauth = acme.slice(&SliceRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        targets: vec!["App::Security::Tokens".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        ns_filtered_oauth.is_ok()
            && ns_filtered_oauth
                .nodes
                .iter()
                .any(|n| n.id.ends_with("TokenFamilyLifecycle"))
            && !ns_filtered_oauth
                .nodes
                .iter()
                .any(|n| n.id.ends_with("signing_keys")),
        "namespace target with default_ns=OAuth must include pub(in App::Security) nodes while filtering internal signing_keys: {:?}",
        ns_filtered_oauth
            .nodes
            .iter()
            .map(|n| &n.id)
            .collect::<Vec<_>>()
    );
    let comp_filtered = acme.slice(&SliceRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        targets: vec!["App::Security::Tokens::token_store".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        !comp_filtered
            .nodes
            .iter()
            .any(|n| n.id.ends_with("TokenFamilyLifecycle")),
        "component target with default_ns must filter non-visible members: {:?}",
        comp_filtered
            .nodes
            .iter()
            .map(|n| &n.id)
            .collect::<Vec<_>>()
    );

    // 3. High #2b + High #3 + Medium #4 + Medium #5: synthetic multi-file lab.
    let dir2 = std::env::temp_dir().join(format!("faro_carbon_r7_2_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir2);
    std::fs::create_dir_all(dir2.join("app")).expect("mkdir2");
    std::fs::write(
        dir2.join("faro.toml"),
        "[catalog]\nname = \"r7c-lab2\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml2");
    std::fs::write(
        dir2.join("app/tokens_top.faro"),
        r#"faro 0.1
namespace Tokens
pub assumption A_safe: "top-level Tokens assumption"
pub type TopTok = Int(1..10)
"#,
    )
    .expect("tokens_top");
    std::fs::write(
        dir2.join("app/sec_sub.faro"),
        r#"faro 0.1
namespace App::Security::Sub
use std::bus::{message}
pub assumption A_safe: "security sub assumption"
pub(parent) message! SecretMsg (partition: id, terminal: true, assumes: [A_safe]) {
  payload: { id: Int(1..10) }
}
"#,
    )
    .expect("sec_sub");
    std::fs::write(
        dir2.join("app/sec_facade.faro"),
        r"faro 0.1
namespace App::Security
pub import App::Security::Sub::{SecretMsg}
pub type SecId = Int(1..10)
",
    )
    .expect("sec_facade");
    std::fs::write(
        dir2.join("app/main.faro"),
        r"faro 0.1
namespace App::Main
import App::Security::Sub as Tokens
pub lock Tokens (partition: id, rank: 1)
pub obligation FlowObl (partition: id)
spec fn check_tok(x: Int(1..10)) -> Bool
spec fn guard_tok(x: Int(1..10)) -> Bool
datastore db: relational(isolation: serializable(assumes: Tokens::A_safe))
component svc {
  pub port step_a(flag: Bool) -> Unit effects [pure] atomic none
  pub port step_b(x: Int(1..10)) -> Unit effects [pure] atomic none
  pub port entry(v: Int(1..10)) -> Unit effects [pure] atomic none
}
flow f1 : exemplary for svc.entry {
  concurrency(
    partition_key: v,
    max_actors: 1,
    crash_model: none(assumes: Tokens::A_safe),
    assumes: [Tokens::A_safe]
  )
  steps {
    s1: svc.step_a(flag: check_tok(v)) -> when guard_tok(v) => s2 | else => ok(active(FlowObl))
    s2: svc.step_b(x: v) -> ok()
  }
}
",
    )
    .expect("main");

    let mut lab2 = WorkbenchSession::new(Catalog::load(&dir2).expect("load lab2"));

    // High #2b: local `App::Main::Tokens` must not be shadowed by 1-segment `namespace Tokens`.
    let local_shadow = lab2.slice(&SliceRequest {
        default_ns: Some("App::Main".to_owned()),
        targets: vec!["Tokens".to_owned()],
        radius: 0,
        include: BTreeSet::from([SliceInclude::Locks]),
        ..SliceRequest::default()
    });
    assert!(
        local_shadow.is_ok()
            && local_shadow
                .nodes
                .iter()
                .all(|n| n.id == "App::Main::Tokens"),
        "local `Tokens` in App::Main must win over 1-segment namespace `Tokens`: {:?}",
        local_shadow.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    // High #3: `assume_lift: ["Tokens::A_safe"]` must NOT lift `App::Main`'s `db` which aliases
    // `App::Security::Sub::A_safe` as `Tokens::A_safe`.
    let lifted = lab2.what_if(&WhatIfRequest {
        assume_lift: vec!["Tokens::A_safe".to_owned()],
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    assert!(
        lifted.variants[0].patch_errors.is_empty(),
        "assume_lift should run cleanly: {:?}",
        lifted.variants[0].patch_errors
    );
    // Verify directly via `assume_rank`: `Tokens::A_safe` has 0 breaks while `App::Security::Sub::A_safe`
    // is not cross-attributed to `Tokens::A_safe`.
    let ranked = lab2.what_if(&WhatIfRequest {
        assume_rank: true,
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    let top_tok_entry = ranked.variants[0]
        .asm_rank
        .iter()
        .find(|r| r.assumption == "Tokens::A_safe");
    assert!(
        top_tok_entry.is_none_or(|e| e.breaks.is_empty()),
        "Tokens::A_safe must not cross-lift App::Security::Sub::A_safe: {:?}",
        ranked.variants[0].asm_rank
    );

    // Medium #4: `del` on `spec_fn` and `obligation` referenced in flow step args/when/ok must emit `E_DANGLING`.
    for (target, expected_ref) in [
        ("check_tok", "App::Main::f1.s1"),
        ("guard_tok", "App::Main::f1.s1"),
        ("FlowObl", "App::Main::f1.s1"),
    ] {
        let res = lab2.what_if(&WhatIfRequest {
            default_ns: Some("App::Main".to_owned()),
            shared: vec![format!("del {target}")],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING" && e.message.contains(expected_ref)),
            "del {target} must emit E_DANGLING citing `{expected_ref}`, got: {:?}",
            res.variants[0].patch_errors
        );
    }

    // Medium #5: `pub(parent)` macro widened by `pub import` in parent must NOT be patchable from outside.
    let widen = lab2.what_if(&WhatIfRequest {
        default_ns: Some("App::Main".to_owned()),
        shared: vec!["del App::Security::SecretMsg".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        widen.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "widened pub(parent) macro re-export must be rejected: {:?}",
        widen.variants[0].patch_errors
    );

    // Medium #6: `E_PATTERN_OWNED` must preserve `callsite` in `WhatIfFinding`, JSON, and Line output.
    for fmt in [OutputFormat::Json, OutputFormat::Line] {
        let po = acme.what_if(&WhatIfRequest {
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            shared: vec!["set payment.charge.atomic = none".to_owned()],
            depth: WhatIfDepth::Impact,
            format: fmt,
            ..WhatIfRequest::default()
        });
        let f = &po.variants[0].findings[0];
        assert_eq!(f.code, "E_PATTERN_OWNED");
        assert_eq!(
            f.callsite.as_deref(),
            Some("App::Commerce::Checkout::payment.charge")
        );
        assert!(
            po.rendered
                .contains("App::Commerce::Checkout::payment.charge"),
            "rendered {fmt:?} must include qualified callsite: {}",
            po.rendered
        );
        if fmt == OutputFormat::Json {
            assert!(
                po.rendered
                    .contains("\"callsite\":\"App::Commerce::Checkout::payment.charge\""),
                "JSON finding must include `callsite` field: {}",
                po.rendered
            );
        }
    }

    // Medium #7: Component-qualified `Machine` paths (`payment.ChargeLifecycle`) must work in
    // `set`, `add counter`, and member `del` (and enforce cross-namespace visibility).
    let comp_mach_ok = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        shared: vec![
            "set payment.ChargeLifecycle.initial = 'Captured'".to_owned(),
            "add counter payment.ChargeLifecycle.retries : Int(0..3) = 0".to_owned(),
            "del payment.ChargeLifecycle.retries".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        comp_mach_ok.variants[0].patch_errors.is_empty(),
        "component-qualified machine set/add/del must succeed: {:?}",
        comp_mach_ok.variants[0].patch_errors
    );
    let comp_mach_hidden = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        shared: vec![
            "set App::Security::Tokens::token_store.TokenFamilyLifecycle.initial = 'Revoked'"
                .to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        comp_mach_hidden.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "cross-namespace hidden component-qualified machine must return E_UNKNOWN_ID: {:?}",
        comp_mach_hidden.variants[0].patch_errors
    );

    // Low #8: `+=` / `-=` on `=`-only fields (`in_map.<param>`, `atomic`, `max_actors`) must fail E_PARSE.
    for bad_op in [
        "set checkout_flow.s1.in_map.x += 1",
        "set payment.charge.atomic -= db",
        "set checkout_flow.max_actors += 1",
    ] {
        let p = faro_engine::parse_opline(bad_op);
        assert!(
            p.value.is_none() && !p.diagnostics.is_empty(),
            "`{bad_op}` must fail E_PARSE"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r8_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. High #1 + Low #6: Direct cross-namespace FQN patch targets must enforce `default_ns`
    //    visibility (including `like` cloning) AND never leak hidden IDs in `nearest`.
    for hidden_op in [
        "set App::Security::Tokens::TokenFamilyLifecycle.initial = 'Revoked'",
        "del App::Security::Tokens::token_store.TokenFamilyLifecycle",
        "set App::Security::Tokens::signing_keys.description = x",
        "add column App::Security::Tokens::signing_keys.x Int(0..10)",
        "set App::Security::Tokens::token_store.verifyRefreshSlot.env += 'Oops'",
        "del App::Security::Tokens::key_ring.mintSignedPair",
        "add port payment.stolen like App::Security::Tokens::key_ring.mintSignedPair",
    ] {
        let res = acme.what_if(&WhatIfRequest {
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            shared: vec![hidden_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        let err = res.variants[0]
            .patch_errors
            .iter()
            .find(|e| e.code == "E_UNKNOWN_ID")
            .unwrap_or_else(|| {
                panic!(
                    "hidden cross-ns op `{hidden_op}` must fail E_UNKNOWN_ID, got: {:?}",
                    res.variants[0].patch_errors
                )
            });
        assert!(
            !err.nearest.iter().any(|n| n.contains("signing_keys")
                || n.contains("TokenFamilyLifecycle")
                || n.contains("mintSignedPair")
                || n.contains("verifyRefreshSlot")),
            "E_UNKNOWN_ID nearest must not leak hidden Security IDs for `{hidden_op}`: {:?}",
            err.nearest
        );
    }

    // 2. High #2: `faro_slice` with `default_ns` must not leak hidden cross-namespace nodes via
    //    empty `targets` OR `radius >= 1` BFS traversal.
    let empty_targets = acme.slice(&SliceRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        targets: Vec::new(),
        radius: 0,
        view: SliceView::Full,
        ..SliceRequest::default()
    });
    assert!(
        empty_targets.is_ok()
            && !empty_targets.nodes.iter().any(|n| {
                n.id.ends_with("signing_keys")
                    || n.id.ends_with("mintSignedPair")
                    || n.id.ends_with("TokenFamilyLifecycle")
            }),
        "empty-targets slice with default_ns must filter hidden foreign nodes"
    );
    let bfs_leak = acme.slice(&SliceRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        targets: vec!["Auth::oauth_service.refreshSession".to_owned()],
        radius: 2,
        view: SliceView::Full,
        ..SliceRequest::default()
    });
    assert!(
        bfs_leak.is_ok()
            && !bfs_leak.nodes.iter().any(|n| {
                n.id.ends_with("refresh_session_flow")
                    || n.id.ends_with("A_oauth_actor_no_crash")
                    || n.id.ends_with("verifyRefreshSlot")
                    || n.id.ends_with("family_row_lock")
            }),
        "radius=2 BFS with default_ns=Checkout must not walk into internal/Security-scoped nodes: {:?}",
        bfs_leak.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    // 3. High #3 + Low #6: `assume_lift` with direct cross-namespace FQN must enforce `default_ns`
    //    visibility and filter hidden assumptions from `nearest`.
    for hidden_asm in [
        "App::Security::Authentication::OAuth::A_oauth_actor_no_crash",
        "App::Security::Tokens::A_auth_txn_serializable",
    ] {
        let res = acme.what_if(&WhatIfRequest {
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            assume_lift: vec![hidden_asm.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        let err = res.variants[0]
            .patch_errors
            .iter()
            .find(|e| e.code == "E_UNKNOWN_ID")
            .unwrap_or_else(|| {
                panic!(
                    "hidden assumption `{hidden_asm}` must fail E_UNKNOWN_ID, got: {:?}",
                    res.variants[0].patch_errors
                )
            });
        assert!(
            !err.nearest.iter().any(|n| {
                n.contains("A_oauth_actor_no_crash") || n.contains("A_auth_txn_serializable")
            }),
            "assumption nearest must not leak hidden Security assumptions: {:?}",
            err.nearest
        );
    }

    // 4. Medium #4 + Medium #5 + Low #7: synthetic multi-file lab.
    let dir = std::env::temp_dir().join(format!("faro_neon_r8_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r8-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/sec_inner.faro"),
        r"faro 0.1
namespace App::Sec::Inner
pub component c {
  pub(in App::Sec) port p() -> Unit effects [pure] atomic none
}
",
    )
    .expect("sec_inner");
    std::fs::write(
        dir.join("app/sec_facade.faro"),
        r"faro 0.1
namespace App::Sec::Facade
pub import App::Sec::Inner::{c}
pub type F = Int(1..5)
",
    )
    .expect("sec_facade");
    std::fs::write(
        dir.join("app/lab.faro"),
        r#"faro 0.1
namespace App::Lab
use std::bus::{message}

pub assumption A_ok: "durable broker"
pub type CounterT = Int(0..10)
datastore db: relational()
datastore ext: external()
lock lk (partition: id, reentrant: false, rank: 1)

schema orders @ db {
  id: Id<orders> @pk
  amount: Int(0..100)
}

message! Evt (partition: id, terminal: true, assumes: [A_ok]) {
  payload: { id: Int(1..10) }
}

component svc {
  pub port step_a(x: Int(0..100)) -> Unit effects [pure] atomic none
  pub port io_port() -> Unit effects [acquires(lk), external(ext), releases(lk)] atomic none
  pub port entry() -> Unit effects [pure] atomic none

  machine M (states: ['A', 'B'], init: 'A') {
    ghost counter cnt: CounterT = 0
    'A' -> 'B' via entry
  }
}

flow f1 : exemplary for svc.entry {
  steps {
    s1: svc.step_a(x: orders.amount) -> when M.cnt >= 1 => ok(active(Evt::Pending)) | else => ok()
  }
}

flow lock_io_flow : exemplary for svc.io_port {
  hold_locks lk from s1 to s1
  steps {
    s1: svc.io_port() -> ok()
  }
}
"#,
    )
    .expect("lab");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r8 lab"));

    // Medium #4: `del` on machine, counter, schema, column, macro (referenced in flow step exprs)
    // and `type` (referenced only in `GhostCounter`) must emit `E_DANGLING`.
    for (del_target, expected_ref) in [
        ("M", "App::Lab::f1.s1"),
        ("M.cnt", "App::Lab::f1.s1"),
        ("orders", "App::Lab::f1.s1"),
        ("orders.amount", "App::Lab::f1.s1"),
        ("Evt", "App::Lab::f1.s1"),
        ("CounterT", "App::Lab::M"),
    ] {
        let res = lab.what_if(&WhatIfRequest {
            default_ns: Some("App::Lab".to_owned()),
            shared: vec![format!("del {del_target}")],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING" && e.message.contains(expected_ref)),
            "del {del_target} must emit E_DANGLING citing `{expected_ref}`, got: {:?}",
            res.variants[0].patch_errors
        );
    }

    // Medium #5: `pub import` facade target where `default_ns` hides all resolved nodes must emit
    // `E_UNKNOWN_ID` (not empty Ok slice).
    let facade_hidden = lab.slice(&SliceRequest {
        default_ns: Some("App::Lab".to_owned()),
        targets: vec!["App::Sec::Facade::c".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        facade_hidden
            .errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID")
            && facade_hidden.nodes.is_empty(),
        "pub import facade whose members are all hidden from default_ns must return E_UNKNOWN_ID: {:?}",
        facade_hidden.errors
    );

    // Low #7: Pre-existing `E_LOCK_HELD_ACROSS_EXTERNAL_IO` must still be counted in `locks_over_io`
    // even when `include_preexisting == false`.
    let lock_cmp = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Lab".to_owned()),
        include_preexisting: false,
        depth: WhatIfDepth::Impact,
        variants: BTreeMap::from([
            ("a_keep".to_owned(), Vec::new()),
            (
                "b_fix".to_owned(),
                vec!["del lock_io_flow.hold_locks".to_owned()],
            ),
        ]),
        ..WhatIfRequest::default()
    });
    assert!(
        lock_cmp.variants[0].locks_over_io > lock_cmp.variants[1].locks_over_io,
        "pre-existing locks_over_io must be tallied even when include_preexisting=false: keep={}, fix={}",
        lock_cmp.variants[0].locks_over_io,
        lock_cmp.variants[1].locks_over_io
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r8_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. High #1: `<target>@boundary` with `view: Full` and `radius >= 1` must NOT leak non-`pub`
    //    items across namespace edges (neither standalone nor mixed with a full target).
    for targets in [
        vec!["App::Security::Authentication::OAuth@boundary".to_owned()],
        vec![
            "App::Commerce::Checkout::checkout_flow".to_owned(),
            "App::Security::Authentication::OAuth@boundary".to_owned(),
        ],
    ] {
        let res = acme.slice(&SliceRequest {
            targets: targets.clone(),
            radius: 2,
            view: SliceView::Full,
            max_tokens: 4000,
            ..SliceRequest::default()
        });
        assert!(
            res.is_ok()
                && !res
                    .nodes
                    .iter()
                    .any(|n| { n.id.starts_with("App::Security::Tokens::") && !n.public }),
            "@boundary target `{targets:?}` at radius=2 must not leak non-pub Tokens nodes: {:?}",
            res.nodes
                .iter()
                .filter(|n| n.id.starts_with("App::Security::Tokens::"))
                .map(|n| (&n.id, n.public))
                .collect::<Vec<_>>()
        );
    }

    // 2. High #2: `assume_rank: true` must respect `req.default_ns` visibility and never leak
    //    foreign private/scoped assumptions.
    let ranked = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        assume_rank: true,
        depth: WhatIfDepth::Prove,
        max_tokens: 4000,
        ..WhatIfRequest::default()
    });
    assert!(
        !ranked.variants[0].asm_rank.iter().any(|r| {
            r.assumption.contains("A_oauth_actor_no_crash")
                || r.assumption.contains("A_auth_rollback_known")
                || r.assumption.contains("A_auth_txn_serializable")
        }),
        "assume_rank with default_ns=Checkout must not leak hidden Security assumptions: {:?}",
        ranked.variants[0]
            .asm_rank
            .iter()
            .map(|r| &r.assumption)
            .collect::<Vec<_>>()
    );

    // 3. Medium #1 + Low #1 + Low #2: synthetic lab covering `require_states`, no-op
    //    `set flow.assumes -= ...` without concurrency block, and block-level `pub assumptions`.
    let dir = std::env::temp_dir().join(format!("faro_carbon_r8_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r8c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/pub_asm.faro"),
        r#"faro 0.1
namespace App::PubAsm
assumptions {
  A_pub_block: "block-level public assumption"
}
"#,
    )
    .expect("pub_asm");
    std::fs::write(
        dir.join("app/lab.faro"),
        r"faro 0.1
namespace App::Lab
use std::props::{require_states}

component svc {
  pub port p() -> Unit effects [pure] atomic none
  machine M (states: ['Init', 'Ready'], init: 'Init') {
    'Init' -> 'Ready' via p
  }
}

invariant gate by [svc] on invoke svc.p = require_states(M: 'Ready')

flow plain_flow : exemplary for svc.p {
  steps {
    s1: svc.p() -> ok()
  }
}
",
    )
    .expect("lab");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r8c lab"));

    // Medium #1: `del M` must fail E_DANGLING citing `App::Lab::gate` (`require_states(M: 'Ready')`).
    let del_m = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Lab".to_owned()),
        shared: vec!["del M".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_m.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING" && e.message.contains("App::Lab::gate")),
        "del M referenced in require_states(M: 'Ready') must emit E_DANGLING: {:?}",
        del_m.variants[0].patch_errors
    );

    // Low #1: `set plain_flow.assumes -= A_missing` on a flow without `concurrency(...)` must
    // NOT leave an empty `concurrency()` block (formatted file must stay parseable and clean).
    let raw = Catalog::load(&dir).expect("load raw");
    let sub_op = faro_engine::parse_opline("set plain_flow.assumes -= A_missing")
        .value
        .expect("parse sub op");
    let (patched_cat, _) =
        faro_engine::query::patch::apply_ops(&raw, &BTreeMap::new(), Some("App::Lab"), &[sub_op])
            .expect("apply sub op");
    let formatted = faro_engine::fmt::format_file(&patched_cat.files["App::Lab"].file);
    assert!(
        !formatted.contains("concurrency()"),
        "no-op assumes -= must not emit empty concurrency():\n{formatted}"
    );
    let reparsed = faro_engine::parse_file(&formatted);
    assert!(
        reparsed.diagnostics.is_empty(),
        "formatted file after assumes -= must parse cleanly: {:?}",
        reparsed.diagnostics
    );

    // Low #2: block-level `vis = Some(Visibility::Pub)` on `TopEntryKind::Assumptions` must be
    // visible in cross-ns `E_UNKNOWN_ID` nearest (consistent with `slice.rs` & `what_if.rs`).
    let mut cat_pub_blk = Catalog::load(&dir).expect("load pub_blk");
    for e in &mut cat_pub_blk
        .files
        .get_mut("App::PubAsm")
        .expect("ns")
        .file
        .entries
    {
        if matches!(
            e.kind,
            faro_engine::syntax::ast::TopEntryKind::Assumptions(_)
        ) {
            e.vis = Some(faro_engine::syntax::ast::Visibility::Pub);
        }
    }
    let mut lab_pub_blk = WorkbenchSession::new(cat_pub_blk);
    let typo = lab_pub_blk.what_if(&WhatIfRequest {
        default_ns: Some("App::Lab".to_owned()),
        shared: vec!["del App::PubAsm::A_pub_bloc".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    let err = typo.variants[0]
        .patch_errors
        .iter()
        .find(|e| e.code == "E_UNKNOWN_ID")
        .expect("E_UNKNOWN_ID");
    assert!(
        err.nearest.iter().any(|n| n == "App::PubAsm::A_pub_block"),
        "block-level pub assumption must appear in cross-ns nearest: {:?}",
        err.nearest
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r9_regressions() {
    let dir = std::env::temp_dir().join(format!("faro_neon_r9_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r9-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/events.faro"),
        r#"faro 0.1
namespace App::Events
use std::bus::{message}
pub assumption A_ok: "durable broker"
pub message! RawTelemetry (partition: id, terminal: true, assumes: [A_ok]) {
  payload: { id: Int(1..10) }
}
"#,
    )
    .expect("events");
    std::fs::write(
        dir.join("app/facade.faro"),
        r"faro 0.1
namespace App::Facade
pub import App::Events::{RawTelemetry}
pub type F = Int(1..5)
",
    )
    .expect("facade");
    std::fs::write(
        dir.join("app/dest.faro"),
        r"faro 0.1
namespace App::Dest
pub component api {
  pub port Status() -> Unit effects [pure] atomic none
}
internal component bg {
  internal port ping() -> Unit effects [pure] atomic none
  internal machine Status (states: ['Idle', 'Busy'], init: 'Idle') {
    'Idle' -> 'Busy' via ping
  }
}
",
    )
    .expect("dest");
    std::fs::write(
        dir.join("app/secret.faro"),
        r"faro 0.1
namespace App::Secret
internal lock priv_lk (partition: id, reentrant: false, rank: 1)
",
    )
    .expect("secret");
    std::fs::write(
        dir.join("app/defs.faro"),
        r#"faro 0.1
namespace App::Defs
pub assumption Defs: "assumption sharing namespace tail name"
"#,
    )
    .expect("defs");
    std::fs::write(
        dir.join("app/caller.faro"),
        r"faro 0.1
namespace App::Caller
import App::Facade::{RawTelemetry as RT}
import App::Secret as Sec
import App::Defs

component worker {
  pub port run() -> Unit effects [pure] atomic none
}
flow run_flow : exemplary for worker.run {
  concurrency(partition_key: id, max_actors: 1, assumes: [])
  steps {
    s1: worker.run() -> ok()
  }
}
",
    )
    .expect("caller");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r9 lab"));

    // 1. Medium #1a: group-imported macro child path under `default_ns` must resolve to
    //    `App::Events::RawTelemetry` and emit `E_PATTERN_OWNED` (not `E_UNKNOWN_ID`).
    let child_po = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Caller".to_owned()),
        shared: vec!["set RT::Lifecycle.instances = 3".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        child_po.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_PATTERN_OWNED"
                && e.callsite.as_deref() == Some("App::Events::RawTelemetry")),
        "group-imported macro child must emit E_PATTERN_OWNED pointing at App::Events::RawTelemetry: {:?}",
        child_po.variants[0].patch_errors
    );

    // 2. Medium #1b: single-segment group-imported re-exported macro callsite must resolve cleanly.
    let reexp_ok = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Caller".to_owned()),
        shared: vec!["set RT.max_attempts = 5".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        reexp_ok.variants[0].patch_errors.is_empty(),
        "re-exported group-imported macro callsite edit must succeed: {:?}",
        reexp_ok.variants[0].patch_errors
    );

    // 3. Low #1: `check_foreign_member_visible` must not reject `api.Status` (pub port) due to an
    //    unrelated component `bg`'s internal machine also named `Status`.
    let pub_port = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Caller".to_owned()),
        shared: vec!["set App::Dest::api.Status.env += 'Timeout'".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        pub_port.variants[0].patch_errors.is_empty(),
        "editing pub port App::Dest::api.Status must not be blocked by bg's internal machine Status: {:?}",
        pub_port.variants[0].patch_errors
    );

    // 4. Low #2: All-private `NamespaceAlias` target `Sec` must emit `E_UNKNOWN_ID` (not empty Ok slice).
    let alias_hidden = lab.slice(&SliceRequest {
        default_ns: Some("App::Caller".to_owned()),
        targets: vec!["Sec".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        alias_hidden.errors.iter().any(|e| e.code == "E_UNKNOWN_ID")
            && alias_hidden.nodes.is_empty(),
        "all-private NamespaceAlias target must return E_UNKNOWN_ID: {:?}",
        alias_hidden.errors
    );

    // 5. Low #3: `assume_add: ["App::Defs::Defs"]` must inject `Defs::Defs` (not bare `Defs`
    //    colliding with `NamespaceAlias` `import App::Defs`).
    let added = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Caller".to_owned()),
        assume_add: vec!["App::Defs::Defs".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        added.variants[0].patch_errors.is_empty()
            && !added.variants[0]
                .findings
                .iter()
                .any(|f| f.code == "E_UNKNOWN_ASSUMPTION" || f.code == "E_UNRESOLVED"),
        "assume_add for App::Defs::Defs must qualify Defs::Defs rather than colliding with NamespaceAlias: {:?}",
        added.variants[0].findings
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r9_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. Medium #2: `build_graph_index` must connect `Machine` `stored_in` and `Obligation` `cleanup_via`
    //    at `radius = 1` (e.g., `inventory_holds` <-> `HoldLifecycle` on acme-platform).
    let from_schema = acme.slice(&SliceRequest {
        targets: vec!["App::Commerce::Checkout::inventory_holds".to_owned()],
        radius: 1,
        ..SliceRequest::default()
    });
    assert!(
        from_schema.is_ok()
            && from_schema
                .nodes
                .iter()
                .any(|n| n.id == "App::Commerce::Checkout::HoldLifecycle"),
        "radius=1 slice of inventory_holds must include HoldLifecycle via stored_in: {:?}",
        from_schema.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );
    let from_mach = acme.slice(&SliceRequest {
        targets: vec!["App::Commerce::Checkout::HoldLifecycle".to_owned()],
        radius: 1,
        ..SliceRequest::default()
    });
    assert!(
        from_mach.is_ok()
            && from_mach
                .nodes
                .iter()
                .any(|n| n.id == "App::Commerce::Checkout::inventory_holds"),
        "radius=1 slice of HoldLifecycle must include inventory_holds via stored_in: {:?}",
        from_mach.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    // 2. Critical #1 + High #1 + Medium #1 + Medium #2 (cleanup_via) + Low #1: synthetic lab.
    let dir = std::env::temp_dir().join(format!("faro_carbon_r9_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r9c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/lab.faro"),
        r"faro 0.1
namespace App::Lab
datastore db: relational()
pub type CustomTier = Int(1..5)
pub type EventId = Int(1..100)
pub obligation CleanupObl (partition: id, cleanup_via: svc.cleanup)
schema jobs @ db {
  id: Id<jobs> @pk
  env: Text(1..16, bytes)
  retry: Int(0..5)
  next: Text(1..64, bytes)?
  initial: Instant(ms)
  requires: Bool
}
component svc {
  pub port p() -> Unit effects [pure] atomic none fails ['OkFail']
  pub port cleanup() -> Unit effects [pure] atomic none
}
invariant inv1 by [svc] always: true
flow f_one : exemplary for svc.p {
  enforces [inv1]
  steps {
    s1: svc.p() -> ok()
  }
}
flow f_explicit : exemplary for svc.p {
  step s1: svc.p() -> ok()
  compensate c1: svc.cleanup() -> err('OkFail')
}
flow f_bad : exemplary for svc.p {
  steps {
    s1: svc.p() -> err('NotDeclared')
  }
}
",
    )
    .expect("lab");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r9c lab"));

    // Critical #1: Deleting the last normal step of a flow (both sectioned and explicit-with-compensate)
    // must fail E_OP_APPLY instead of leaving 0 normal steps.
    for del_op in ["del f_one.s1", "del f_explicit.s1"] {
        let del_last = lab.what_if(&WhatIfRequest {
            default_ns: Some("App::Lab".to_owned()),
            shared: vec![del_op.to_owned()],
            depth: WhatIfDepth::Prove,
            ..WhatIfRequest::default()
        });
        assert!(
            del_last.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_OP_APPLY"),
            "`{del_op}` must return E_OP_APPLY, got: {:?}",
            del_last.variants[0].patch_errors
        );
    }

    // High #1: Cloning a flow with a pre-existing identical error (`f_bad`) must report the
    // newly introduced duplicate error as `is_new: true` (`block_count >= 1`) via multiset diff.
    let dup_err = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Lab".to_owned()),
        shared: vec!["add flow f_bad2 like f_bad".to_owned()],
        depth: WhatIfDepth::Impact,
        include_preexisting: false,
        ..WhatIfRequest::default()
    });
    assert!(
        dup_err.variants[0].block_count >= 1
            && dup_err.variants[0].findings.iter().any(|f| f.is_new),
        "cloning broken flow with identical error message must surface new block finding: {:?}",
        dup_err.variants[0]
    );

    // Medium #1: Updating schema columns named `env`, `retry`, `next`, `initial`, `requires` with
    // primitive, user-defined named, qualified, and record `TypeExpr`s must parse and apply cleanly.
    let ctx_cols = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Lab".to_owned()),
        shared: vec![
            "set jobs.env = Text(1..32, bytes)".to_owned(),
            "set jobs.env = App::Lab::CustomTier".to_owned(),
            "set jobs.next = Text(1..128, bytes)?".to_owned(),
            "set jobs.next = App::Lab::CustomTier".to_owned(),
            "set jobs.initial = Instant(us)".to_owned(),
            "set jobs.initial = CustomTier".to_owned(),
            "set jobs.retry = Int(0..10)".to_owned(),
            "set jobs.requires = { id: EventId }".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        ctx_cols.variants[0].patch_errors.is_empty(),
        "contextual schema column type updates must succeed: {:?}",
        ctx_cols.variants[0].patch_errors
    );

    // Medium #2 (cleanup_via): `CleanupObl` <-> `svc.cleanup` must be connected at `radius = 1`.
    let obl_slice = lab.slice(&SliceRequest {
        default_ns: Some("App::Lab".to_owned()),
        targets: vec!["CleanupObl".to_owned()],
        radius: 1,
        ..SliceRequest::default()
    });
    assert!(
        obl_slice.is_ok()
            && obl_slice
                .nodes
                .iter()
                .any(|n| n.id == "App::Lab::svc.cleanup"),
        "radius=1 slice of CleanupObl must include svc.cleanup via cleanup_via: {:?}",
        obl_slice.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    // Low #1: `set f_one.enforces = []` and `set f_one.enforces -= inv1` must match `del f_one.enforces`
    // digest, and `set svc.p.fails = []` / `set svc.p.fails -= 'OkFail'` must match `del svc.p.fails`.
    let eq_cmp = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Lab".to_owned()),
        depth: WhatIfDepth::Impact,
        variants: BTreeMap::from([
            (
                "v1_del".to_owned(),
                vec![
                    "del f_one.enforces".to_owned(),
                    "del svc.p.fails".to_owned(),
                ],
            ),
            (
                "v2_assign_empty".to_owned(),
                vec![
                    "set f_one.enforces = []".to_owned(),
                    "set svc.p.fails = []".to_owned(),
                ],
            ),
            (
                "v3_sub".to_owned(),
                vec![
                    "set f_one.enforces -= inv1".to_owned(),
                    "set svc.p.fails -= 'OkFail'".to_owned(),
                ],
            ),
        ]),
        ..WhatIfRequest::default()
    });
    assert_eq!(
        eq_cmp.variants[0].digest_after, eq_cmp.variants[1].digest_after,
        "set enforces/fails = [] must match del digest"
    );
    assert_eq!(
        eq_cmp.variants[0].digest_after, eq_cmp.variants[2].digest_after,
        "set enforces/fails -= last item must match del digest"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r10_regressions() {
    let dir = std::env::temp_dir().join(format!("faro_neon_r10_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r10-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/nested.faro"),
        r"faro 0.1
namespace App::A::B
pub(in App) component svc {
  pub(parent) port secret() -> Unit effects [pure] atomic none
  pub(in App::A::B) machine SecretM (states: ['S'], init: 'S') {
    'S' -> 'S' via secret
  }
}
pub(in App::X) component disj {
  pub(in App::Y) port never_cross() -> Unit effects [pure] atomic none
}
internal component hidden_empty {}
",
    )
    .expect("nested");
    std::fs::write(
        dir.join("app/other.faro"),
        r"faro 0.1
namespace App::Other
pub component mapper {
  pub port in_map() -> Unit effects [pure] atomic none
}
",
    )
    .expect("other");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r10 lab"));

    // 1. Medium #1: `narrower_vis` must pick the stricter scoped visibility (`pub(parent)` /
    //    `pub(in App::A::B)` over `pub(in App)`, and `Internal` for disjoint scopes).
    for hidden in [
        "App::A::B::svc.secret",
        "App::A::B::SecretM",
        "App::A::B::disj.never_cross",
    ] {
        let s = lab.slice(&SliceRequest {
            default_ns: Some("App::Other".to_owned()),
            targets: vec![hidden.to_owned()],
            radius: 0,
            ..SliceRequest::default()
        });
        assert!(
            s.errors.iter().any(|e| e.code == "E_UNKNOWN_ID") && s.nodes.is_empty(),
            "narrower scoped member `{hidden}` must be hidden from App::Other in slice: {:?}",
            s.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );
    }
    for hidden_op in [
        "set App::A::B::svc.secret.env += 'Timeout'",
        "set App::A::B::SecretM.initial = 'S'",
        "del App::A::B::svc.SecretM",
        "set App::A::B::disj.never_cross.env += 'Timeout'",
    ] {
        let w = lab.what_if(&WhatIfRequest {
            default_ns: Some("App::Other".to_owned()),
            shared: vec![hidden_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
            "narrower scoped member op `{hidden_op}` must fail E_UNKNOWN_ID from App::Other: {:?}",
            w.variants[0].patch_errors
        );
    }

    // 2. Low #1: Empty `internal` component must return `E_UNKNOWN_ID` from a foreign `default_ns`.
    let hidden_empty = lab.slice(&SliceRequest {
        default_ns: Some("App::Other".to_owned()),
        targets: vec!["App::A::B::hidden_empty".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        hidden_empty.errors.iter().any(|e| e.code == "E_UNKNOWN_ID")
            && hidden_empty.nodes.is_empty(),
        "empty internal component must return E_UNKNOWN_ID from foreign default_ns: {:?}",
        hidden_empty.errors
    );

    // 3. Low #2: Component port named `in_map` must work with `set svc.in_map.<field>` without
    //    triggering flow-step `in_map.<param>` parsing.
    let port_in_map = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Other".to_owned()),
        shared: vec![
            "set mapper.in_map.fails = ['Bad']".to_owned(),
            "set mapper.in_map.description = maps incoming records".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        port_in_map.variants[0].patch_errors.is_empty(),
        "port named `in_map` must accept `.fails` and `.description` sets: {:?}",
        port_in_map.variants[0].patch_errors
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r10_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. Medium #1: Component-qualified machine targets (`<comp>.<Machine>`) must resolve in
    //    `faro_slice` across FQN, unqualified (`default_ns: None` and `Some`), and alias forms
    //    while enforcing visibility.
    for (default_ns, target, expected_id) in [
        (
            None,
            "App::Commerce::Checkout::inventory.HoldLifecycle",
            "App::Commerce::Checkout::HoldLifecycle",
        ),
        (
            None,
            "inventory.HoldLifecycle",
            "App::Commerce::Checkout::HoldLifecycle",
        ),
        (
            Some("App::Commerce::Checkout"),
            "inventory.HoldLifecycle",
            "App::Commerce::Checkout::HoldLifecycle",
        ),
        (
            Some("App::Security::Authentication::OAuth"),
            "Tokens::token_store.TokenFamilyLifecycle",
            "App::Security::Tokens::TokenFamilyLifecycle",
        ),
    ] {
        let res = acme.slice(&SliceRequest {
            default_ns: default_ns.map(str::to_owned),
            targets: vec![target.to_owned()],
            radius: 0,
            ..SliceRequest::default()
        });
        assert!(
            res.is_ok() && res.nodes.iter().any(|n| n.id == expected_id),
            "slice({default_ns:?}, `{target}`) must resolve `{expected_id}`, got errors={:?}, nodes={:?}",
            res.errors,
            res.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );
    }
    let hidden_comp_mach = acme.slice(&SliceRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        targets: vec!["App::Security::Tokens::token_store.TokenFamilyLifecycle".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        hidden_comp_mach
            .errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "foreign hidden <comp>.<Machine> must fail E_UNKNOWN_ID: {:?}",
        hidden_comp_mach
            .nodes
            .iter()
            .map(|n| &n.id)
            .collect::<Vec<_>>()
    );

    // 2. Medium #2a + #2b + Low #1 + Low #2: synthetic multi-file lab.
    let dir = std::env::temp_dir().join(format!("faro_carbon_r10_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r10c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/parent.faro"),
        r"faro 0.1
namespace App::Parent
datastore db: relational()
internal schema priv_tbl @ db {
  id: Id<priv_tbl> @pk
}
pub component svc {
  pub(in App::Parent) port secret() -> Unit effects [pure] atomic none
  pub port open() -> Unit effects [pure] atomic none
}
",
    )
    .expect("parent");
    std::fs::write(
        dir.join("app/facade.faro"),
        r"faro 0.1
namespace App::Facade
pub import App::Parent as Parent
pub import App::Parent::{svc}
pub type F = Int(1..5)
",
    )
    .expect("facade");
    std::fs::write(
        dir.join("app/other_app.faro"),
        r"faro 0.1
namespace Other::App
pub type Placeholder = Int(1..5)
",
    )
    .expect("other_app");
    std::fs::write(
        dir.join("app/secret_types.faro"),
        r"faro 0.1
namespace App::SecretTypes
internal type Key = Bytes(32..32)
",
    )
    .expect("secret_types");
    std::fs::write(
        dir.join("app/child.faro"),
        r"faro 0.1
namespace App::Parent::Child
import App::Facade
import Other::App
import App::SecretTypes as SecT
datastore db: relational()
pub type NodeId = Int(1..100)
pub type OtherNodeId = Int(1..200)
schema edges @ db {
  id: Id<edges> @pk
  in: NodeId
  out: NodeId
}
",
    )
    .expect("child");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r10c lab"));

    // Medium #2a: Alias `Facade::svc.secret` and `Facade::Parent` must enforce intermediary
    // `App::Facade` visibility (not bypass it because `from_ns = App::Parent::Child`).
    let slice_secret_port = lab.slice(&SliceRequest {
        default_ns: Some("App::Parent::Child".to_owned()),
        targets: vec!["Facade::svc.secret".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        slice_secret_port
            .errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "Facade::svc.secret must be blocked by intermediary App::Facade visibility: {:?}",
        slice_secret_port
            .nodes
            .iter()
            .map(|n| &n.id)
            .collect::<Vec<_>>()
    );
    let slice_facade_parent = lab.slice(&SliceRequest {
        default_ns: Some("App::Parent::Child".to_owned()),
        targets: vec!["Facade::Parent".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        slice_facade_parent.is_ok()
            && !slice_facade_parent
                .nodes
                .iter()
                .any(|n| n.id.ends_with("priv_tbl") || n.id.ends_with("secret")),
        "Facade::Parent must not leak priv_tbl or svc.secret past App::Facade: {:?}",
        slice_facade_parent
            .nodes
            .iter()
            .map(|n| &n.id)
            .collect::<Vec<_>>()
    );
    let patch_secret_port = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Parent::Child".to_owned()),
        shared: vec!["set Facade::svc.secret.env += 'Timeout'".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        patch_secret_port.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "patching Facade::svc.secret must fail E_UNKNOWN_ID past intermediary App::Facade: {:?}",
        patch_secret_port.variants[0].patch_errors
    );

    // Medium #2b: `import Other::App` alias must NOT shadow catalog FQN `App::Facade::svc`.
    let fqn_not_shadowed = lab.slice(&SliceRequest {
        default_ns: Some("App::Parent::Child".to_owned()),
        targets: vec!["App::Facade::svc".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        fqn_not_shadowed.is_ok()
            && fqn_not_shadowed
                .nodes
                .iter()
                .any(|n| n.id == "App::Parent::svc.open"),
        "catalog FQN App::Facade::svc must not be shadowed by `import Other::App`: {:?}",
        fqn_not_shadowed.errors
    );

    // Low #1: `set edges.in = OtherNodeId` (contextual column named `in` with named/record type)
    // must parse and apply cleanly, while invalid port op `set svc.open.in = x: Int(1..5)` still fails E_PARSE.
    let col_in = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Parent::Child".to_owned()),
        shared: vec!["set edges.in = OtherNodeId".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        col_in.variants[0].patch_errors.is_empty(),
        "set edges.in = OtherNodeId must succeed: {:?}",
        col_in.variants[0].patch_errors
    );
    assert!(
        faro_engine::parse_opline("set svc.open.in = x: Int(1..5)")
            .value
            .is_none(),
        "invalid port `set ...in = param` must still fail E_PARSE"
    );

    // Low #2: Foreign namespace with zero graph nodes whose declarations are all `internal`
    // must return `E_UNKNOWN_ID` (not empty Ok slice).
    for target in ["App::SecretTypes", "SecT"] {
        let hidden_ns = lab.slice(&SliceRequest {
            default_ns: Some("App::Parent::Child".to_owned()),
            targets: vec![target.to_owned()],
            radius: 0,
            ..SliceRequest::default()
        });
        assert!(
            hidden_ns.errors.iter().any(|e| e.code == "E_UNKNOWN_ID") && hidden_ns.nodes.is_empty(),
            "all-internal zero-graph-node namespace `{target}` must return E_UNKNOWN_ID: {:?}",
            hidden_ns.errors
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r11_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. High #1a: `faro_slice` must preserve graph edges to `std::bus::message!`-synthesized
    //    `::`-qualified obligation `RawTelemetry::Pending` from both `RawTelemetry.consume`
    //    and `RawTelemetry::NoSilentDrop`.
    for seed in [
        "App::Pipeline::Events::RawTelemetry.consume",
        "App::Pipeline::Events::RawTelemetry::NoSilentDrop",
    ] {
        let s = acme.slice(&SliceRequest {
            targets: vec![seed.to_owned()],
            radius: 1,
            max_tokens: 4000,
            ..SliceRequest::default()
        });
        assert!(
            s.is_ok()
                && s.nodes
                    .iter()
                    .any(|n| n.id == "App::Pipeline::Events::RawTelemetry::Pending"),
            "radius=1 slice from `{seed}` must include `RawTelemetry::Pending`, got errors={:?}, nodes={:?}",
            s.errors,
            s.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );
    }

    // 2. High #1b: `faro_slice` must resolve `::`-qualified macro-synthesized local targets both
    //    with `default_ns: Some("App::Pipeline::Events")` and globally with `default_ns: None`,
    //    while still rejecting invalid partial FQNs.
    for (default_ns, target, expected_id) in [
        (
            Some("App::Pipeline::Events"),
            "RawTelemetry::Pending",
            "App::Pipeline::Events::RawTelemetry::Pending",
        ),
        (
            Some("App::Pipeline::Events"),
            "RawTelemetry::Lifecycle",
            "App::Pipeline::Events::RawTelemetry::Lifecycle",
        ),
        (
            Some("App::Pipeline::Events"),
            "RawTelemetry::NoSilentDrop",
            "App::Pipeline::Events::RawTelemetry::NoSilentDrop",
        ),
        (
            None,
            "RawTelemetry::Pending",
            "App::Pipeline::Events::RawTelemetry::Pending",
        ),
        (
            None,
            "RawTelemetry::Lifecycle",
            "App::Pipeline::Events::RawTelemetry::Lifecycle",
        ),
    ] {
        let s = acme.slice(&SliceRequest {
            default_ns: default_ns.map(str::to_owned),
            targets: vec![target.to_owned()],
            radius: 0,
            ..SliceRequest::default()
        });
        assert!(
            s.is_ok() && s.nodes.iter().any(|n| n.id == expected_id),
            "slice({default_ns:?}, `{target}`) must resolve `{expected_id}`, got errors={:?}, nodes={:?}",
            s.errors,
            s.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );
    }
    let bad_partial = acme.slice(&SliceRequest {
        default_ns: None,
        targets: vec!["Events::RawTelemetry".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        bad_partial.errors.iter().any(|e| e.code == "E_UNKNOWN_ID"),
        "partial namespace suffix `Events::RawTelemetry` must still fail E_UNKNOWN_ID: {:?}",
        bad_partial.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    // 3. Medium #1: `resolve_assumption_from_ns` must prioritize catalog facade FQNs over a
    //    shadowing namespace alias (`import Other::App`) and enforce intermediary `alias_ns`
    //    visibility for `pub(in ...)` assumptions re-exported via a facade.
    let dir = std::env::temp_dir().join(format!("faro_neon_r11_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r11-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/parent.faro"),
        r#"faro 0.1
namespace App::Parent
assumptions {
  pub A_pub: "Public assumption"
  pub(in App::Parent) A_parent_only: "Parent-scoped assumption"
}
"#,
    )
    .expect("parent");
    std::fs::write(
        dir.join("app/facade.faro"),
        r"faro 0.1
namespace App::Facade
pub import App::Parent::{A_pub, A_parent_only}
pub type T = Int(1..5)
",
    )
    .expect("facade");
    std::fs::write(
        dir.join("app/other_app.faro"),
        r#"faro 0.1
namespace Other::App
assumptions {
  pub A_other: "Other assumption"
}
"#,
    )
    .expect("other_app");
    std::fs::write(
        dir.join("app/child.faro"),
        r"faro 0.1
namespace App::Parent::Child
import App::Facade
import Other::App
pub component svc {
  pub port p() -> Unit effects [pure] atomic none {
    assumes: [App::Parent::A_pub]
  }
}
flow f: exemplary for svc.p {
  step s1: svc.p() -> ok()
}
",
    )
    .expect("child");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r11 lab"));
    // Explicit facade FQN `App::Facade::A_pub` must NOT be shadowed by `import Other::App`,
    // and lifting it must actually mutate `svc.p`'s `assumes: [App::Parent::A_pub]` (changing digest).
    let lift_facade = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Parent::Child".to_owned()),
        assume_lift: vec!["App::Facade::A_pub".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        lift_facade.variants[0].patch_errors.is_empty()
            && lift_facade.variants[0].digest_after != lift_facade.base_digest,
        "App::Facade::A_pub must resolve and actually lift App::Parent::A_pub despite `import Other::App`: errors={:?}, base={}, after={}",
        lift_facade.variants[0].patch_errors,
        lift_facade.base_digest,
        lift_facade.variants[0].digest_after
    );
    // Deleting `App::Parent::A_pub` must emit `E_DANGLING` despite `import Other::App` in Child.
    let del_parent_asm = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Parent::Child".to_owned()),
        shared: vec!["del App::Parent::A_pub".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_parent_asm.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING"),
        "del App::Parent::A_pub must detect dangling FQN ref in App::Parent::Child despite `import Other::App`: {:?}",
        del_parent_asm.variants[0].patch_errors
    );
    // Alias `App::A_other` still resolves through `Other::App`.
    let add_alias = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Parent::Child".to_owned()),
        assume_add: vec!["App::A_other".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        add_alias.variants[0].patch_errors.is_empty(),
        "App::A_other must still resolve via `import Other::App`: {:?}",
        add_alias.variants[0].patch_errors
    );
    // Intermediary visibility: `Facade::A_parent_only` must fail E_UNKNOWN_ID because
    // `App::Facade` cannot see `pub(in App::Parent) A_parent_only`.
    let hidden_via_alias = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Parent::Child".to_owned()),
        assume_add: vec!["Facade::A_parent_only".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        hidden_via_alias.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "Facade::A_parent_only must fail E_UNKNOWN_ID past intermediary App::Facade: {:?}",
        hidden_via_alias.variants[0].patch_errors
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r11_regressions() {
    let mut acme = WorkbenchSession::new(load_acme());

    // 1. Low #1: Unqualified `Macro::Child` targets with `default_ns: None` must emit
    //    `E_PATTERN_OWNED` (not `E_UNKNOWN_ID`) on `examples/acme-platform`.
    for op in [
        "del RawTelemetry::Pending",
        "del RawTelemetry::Lifecycle",
        "del RawTelemetry::NoSilentDrop",
    ] {
        let w = acme.what_if(&WhatIfRequest {
            default_ns: None,
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_PATTERN_OWNED"),
            "op `{op}` with default_ns=None must emit E_PATTERN_OWNED, got {:?}",
            w.variants[0].patch_errors
        );
    }

    // 2. Medium #1, Medium #2, and Low #2: synthetic multi-file lab.
    let dir = std::env::temp_dir().join(format!("faro_carbon_r11_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::create_dir_all(dir.join("other")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r11c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    // Root `namespace App` (parent `mod.faro`) + 1-segment `namespace Events`.
    std::fs::write(
        dir.join("app/mod.faro"),
        r"faro 0.1
namespace App
pub type RootVersion = Int(1..10)
",
    )
    .expect("app/mod.faro");
    std::fs::write(
        dir.join("events.faro"),
        r"faro 0.1
namespace Events
pub type EventMarker = Int(1..10)
",
    )
    .expect("events.faro");
    // `Other::App` with a public component and assumption (aliased as `App` in `App::Caller`).
    std::fs::write(
        dir.join("other/app.faro"),
        r#"faro 0.1
namespace Other::App
assumptions {
  pub A_other: "Other app assumption"
}
pub component ext_svc {
  pub port ping() -> Unit effects [pure] atomic none
}
"#,
    )
    .expect("other/app.faro");
    // `App::Bus` declaring a `pub std::bus::message!` topic, re-exported by `App::Facade`.
    std::fs::write(
        dir.join("app/bus.faro"),
        r#"faro 0.1
namespace App::Bus
use std::bus::message
assumptions {
  pub A_bus: "Bus delivery assumption"
}
pub type Payload = Int(1..10)
pub message! Topic(delivery: at_least_once, assumes: [A_bus]) {
  payload: Payload
}
"#,
    )
    .expect("app/bus.faro");
    std::fs::write(
        dir.join("app/facade.faro"),
        r"faro 0.1
namespace App::Facade
pub import App::Bus::{Topic}
pub type FacadeTag = Int(1..5)
",
    )
    .expect("app/facade.faro");
    // `App::Caller`: imports `Other::App` (alias `App` collides with root `namespace App`) and
    // `App::Facade`, and defines a local `std::bus::message! Events` (collides with `namespace Events`).
    std::fs::write(
        dir.join("app/caller.faro"),
        r#"faro 0.1
namespace App::Caller
import Other::App
import App::Facade
use std::bus::message
assumptions {
  pub A_ev: "Local event bus assumption"
}
pub type EvPayload = Int(1..10)
pub message! Events(delivery: at_least_once, assumes: [A_ev]) {
  payload: EvPayload
}
pub component local_svc {
  pub port call_ext() -> Unit effects [pure] atomic none {
    assumes: [Other::App::A_other]
  }
}
flow f: exemplary for local_svc.call_ext {
  step s1: local_svc.call_ext() -> ok()
}
"#,
    )
    .expect("app/caller.faro");
    // `App::Direct`: zero `import` statements; references `Other::App::A_other` by full FQN
    // on an idempotent retried port over a pessimistic `unknown_on_err` datastore.
    std::fs::write(
        dir.join("app/direct.faro"),
        r"faro 0.1
namespace App::Direct
use std::props::bounded_counter
datastore db: relational()
pub schema reqs @ db {
  id: Id<reqs> @pk
  status: Enum['Init', 'Done']
}
pub invariant at_most_once by [direct_svc] always =
  bounded_counter(WorkM.calls, 0..1)
pub component direct_svc modifies [reqs] {
  pub machine WorkM (partition: id, stored_in: reqs.status, absent: 'Init', initial: 'Init') {
    ghost counter calls: Int(0..3) = 0
    t_work: ['Init', 'Done'] -> 'Done' via work delta(calls: +1)
  }
  pub port work(id: Id<reqs>) -> Unit
    env ['DbErr']
    effects [writes(reqs)]
    atomic db_txn(db)
    idempotent(key: [id], assumes: [Other::App::A_other])
}
flow direct_flow: exemplary for direct_svc.work {
  enforces [at_most_once]
  steps {
    s1: _ = direct_svc.work(id: req.id)
      retry(env: ['DbErr'], max_attempts: 2) ?env['DbErr']
  }
}
",
    )
    .expect("app/direct.faro");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r11c lab"));

    // Medium #1: `assume.add` must inject visible FQN assumptions into `App::Direct` even
    // though `App::Direct` has no `import` header (clearing `direct_flow`'s assumption violation).
    let baseline_no_add = lab.what_if(&WhatIfRequest {
        default_ns: None,
        depth: WhatIfDepth::Prove,
        include_preexisting: true,
        ..WhatIfRequest::default()
    });
    assert!(
        baseline_no_add.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "E_INVARIANT_VIOLATED" && f.message.contains("direct_flow")),
        "baseline App::Direct::direct_flow should violate at_most_once without Other::App::A_other: {:?}",
        baseline_no_add.variants[0].findings
    );
    let fqn_add = lab.what_if(&WhatIfRequest {
        default_ns: None,
        assume_add: vec!["Other::App::A_other".to_owned()],
        depth: WhatIfDepth::Prove,
        include_preexisting: true,
        ..WhatIfRequest::default()
    });
    assert!(
        fqn_add.variants[0].patch_errors.is_empty(),
        "assume.add Other::App::A_other must apply cleanly: {:?}",
        fqn_add.variants[0].patch_errors
    );
    assert!(
        !fqn_add.variants[0]
            .findings
            .iter()
            .any(|f| f.message.contains("direct_flow")),
        "assume.add must inject FQN assumption into unimported App::Direct::direct_flow, remaining findings={:?}",
        fqn_add.variants[0].findings
    );

    // Medium #2: Parent/root `namespace App` and 1-segment `namespace Events` must NOT abort
    // resolution before `ns_aliases` (`import Other::App`) or local `::` macros (`Events::Pending`).
    let slice_alias = lab.slice(&SliceRequest {
        default_ns: Some("App::Caller".to_owned()),
        targets: vec!["App::ext_svc".to_owned(), "Events::Pending".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        slice_alias.is_ok()
            && slice_alias
                .nodes
                .iter()
                .any(|n| n.id == "Other::App::ext_svc.ping")
            && slice_alias
                .nodes
                .iter()
                .any(|n| n.id == "App::Caller::Events::Pending"),
        "slice must resolve alias App::ext_svc and local Events::Pending despite root namespaces: errors={:?}, nodes={:?}",
        slice_alias.errors,
        slice_alias.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    let whatif_alias_asm = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Caller".to_owned()),
        assume_add: vec!["App::A_other".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        whatif_alias_asm.variants[0].patch_errors.is_empty(),
        "assume.add App::A_other must resolve via `import Other::App` despite root `namespace App`: {:?}",
        whatif_alias_asm.variants[0].patch_errors
    );

    let patch_alias_port = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Caller".to_owned()),
        shared: vec!["set App::ext_svc.ping.env += 'Timeout'".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        patch_alias_port.variants[0].patch_errors.is_empty(),
        "set App::ext_svc.ping.env must resolve via `import Other::App` despite root `namespace App`: {:?}",
        patch_alias_port.variants[0].patch_errors
    );

    let patch_local_macro = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Caller".to_owned()),
        shared: vec!["del Events::Lifecycle".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        patch_local_macro.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_PATTERN_OWNED"),
        "del Events::Lifecycle must hit local macro E_PATTERN_OWNED despite `namespace Events`: {:?}",
        patch_local_macro.variants[0].patch_errors
    );

    // Low #2: `faro_slice` must include `::Pending` / `::NoSilentDrop` in `pub import` facade
    // namespaces and resolve `App::Facade::Topic::Lifecycle` and `Facade::Topic::Pending`.
    let facade_ns = lab.slice(&SliceRequest {
        default_ns: Some("App::Caller".to_owned()),
        targets: vec!["App::Facade".to_owned()],
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(
        facade_ns.is_ok()
            && facade_ns
                .nodes
                .iter()
                .any(|n| n.id == "App::Bus::Topic::Pending")
            && facade_ns
                .nodes
                .iter()
                .any(|n| n.id == "App::Bus::Topic::NoSilentDrop"),
        "slicing pub-import facade App::Facade must include Topic::Pending and Topic::NoSilentDrop: errors={:?}, nodes={:?}",
        facade_ns.errors,
        facade_ns.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );
    for (target, expected) in [
        (
            "App::Facade::Topic::Lifecycle",
            "App::Bus::Topic::Lifecycle",
        ),
        ("Facade::Topic::Pending", "App::Bus::Topic::Pending"),
    ] {
        let s = lab.slice(&SliceRequest {
            default_ns: Some("App::Caller".to_owned()),
            targets: vec![target.to_owned()],
            radius: 0,
            ..SliceRequest::default()
        });
        assert!(
            s.is_ok() && s.nodes.iter().any(|n| n.id == expected),
            "slice(`{target}`) must resolve `{expected}`: errors={:?}, nodes={:?}",
            s.errors,
            s.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r12_regressions() {
    let dir = std::env::temp_dir().join(format!("faro_neon_r12_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r12n-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/secret.faro"),
        r#"faro 0.1
namespace App::Secret
assumptions {
  pub A_sec: "Secret-owned public assumption"
}
pub component oauth_svc {
  pub port verify() -> Unit effects [pure] atomic none
}
"#,
    )
    .expect("secret");
    // Private import (NOT `pub import`) of `A_sec`, plus a schema with bounded `Int` column.
    std::fs::write(
        dir.join("app/consumer.faro"),
        r"faro 0.1
namespace App::Consumer
import App::Secret::{A_sec}
datastore db: relational()
pub schema orders @ db {
  id: Id<orders> @pk
  amount: Int(1..1000)
}
pub component api {
  pub port run() -> Unit effects [pure] atomic none {
    assumes: [A_sec]
  }
}
flow f: exemplary for api.run {
  step s1: api.run() -> ok()
}
",
    )
    .expect("consumer");
    // Chained `pub import` facades: `App::Top` -> `pub import App::Mid` -> `pub import App::Secret::{oauth_svc}`.
    std::fs::write(
        dir.join("app/mid.faro"),
        r"faro 0.1
namespace App::Mid
pub import App::Secret::{oauth_svc}
pub type MidTag = Int(1..5)
",
    )
    .expect("mid");
    std::fs::write(
        dir.join("app/top.faro"),
        r"faro 0.1
namespace App::Top
pub import App::Mid
pub type TopTag = Int(1..5)
",
    )
    .expect("top");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r12n lab"));

    // 1. Medium #1: `default_ns: None` must NOT resolve a private (non-`pub`) import
    //    `App::Consumer::A_sec` as a public facade assumption.
    let priv_lift = lab.what_if(&WhatIfRequest {
        default_ns: None,
        assume_lift: vec!["App::Consumer::A_sec".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        priv_lift.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "private import App::Consumer::A_sec must fail E_UNKNOWN_ID under default_ns=None: {:?}",
        priv_lift.variants[0].patch_errors
    );

    // 2. Medium #2: Malformed `Int(...)` column type updates must fail `E_OP_APPLY` instead of
    //    silently coercing to unbounded `Int`.
    for bad_op in [
        "set orders.amount = Int(not_a_range)",
        "set orders.amount = Int(1..10, extra)",
        "set orders.amount = Foo::Int(1..10)",
    ] {
        let res = lab.what_if(&WhatIfRequest {
            default_ns: Some("App::Consumer".to_owned()),
            shared: vec![bad_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_OP_APPLY" || e.code == "E_PARSE"),
            "malformed Int type op `{bad_op}` must be rejected, got {:?}",
            res.variants[0].patch_errors
        );
    }

    // 3. Medium #3: Chained `pub import` `NamespaceAlias` facade (`App::Top` -> `App::Mid` ->
    //    `App::Secret::{oauth_svc}`) must include `oauth_svc.verify` when slicing `App::Top`.
    let chained = lab.slice(&SliceRequest {
        targets: vec!["App::Top".to_owned()],
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(
        chained.is_ok()
            && chained
                .nodes
                .iter()
                .any(|n| n.id == "App::Secret::oauth_svc.verify"),
        "chained pub-import NamespaceAlias facade App::Top must include oauth_svc.verify: errors={:?}, nodes={:?}",
        chained.errors,
        chained.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    // 4. Low #1: Under tight JSON `max_tokens` across 2 variants, `warn` findings from variant A
    //    must be dropped before `block` findings from variant B (Rule R7: `block > warn`).
    let mut variants = BTreeMap::new();
    variants.insert(
        "A".to_owned(),
        vec!["add assumption App::Consumer::A_unused_warn: \"Unwired test warning\"".to_owned()],
    );
    variants.insert(
        "B".to_owned(),
        vec!["set App::Consumer::api.run.env += 'UnhandledErr'".to_owned()],
    );
    let full = lab.what_if(&WhatIfRequest {
        variants: variants.clone(),
        depth: WhatIfDepth::Prove,
        max_tokens: 4000,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(
        full.variants[0]
            .findings
            .iter()
            .any(|f| f.severity == "warn"),
        "variant A must produce a warn finding: {:?}",
        full.variants[0].findings
    );
    assert!(
        full.variants[1]
            .findings
            .iter()
            .any(|f| f.severity == "block"),
        "variant B must produce a block finding: {:?}",
        full.variants[1].findings
    );
    let mut saw_warn_dropped_while_block_kept = false;
    for cap in (80..=full.tok_used).step_by(5) {
        let tight = lab.what_if(&WhatIfRequest {
            variants: variants.clone(),
            depth: WhatIfDepth::Prove,
            max_tokens: cap,
            format: OutputFormat::Json,
            ..WhatIfRequest::default()
        });
        let json = &tight.rendered;
        let has_warn = json.contains("\"sev\":\"warn\"");
        let has_block = json.contains("\"sev\":\"block\"");
        assert!(
            !has_warn || has_block,
            "JSON budget cap {cap} dropped variant B block before variant A warn: {json}"
        );
        if !has_warn && has_block {
            saw_warn_dropped_while_block_kept = true;
        }
    }
    assert!(
        saw_warn_dropped_while_block_kept,
        "expected a tight JSON budget cap where variant A's warn is dropped while variant B's block is kept"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r12_regressions() {
    let dir = std::env::temp_dir().join(format!("faro_carbon_r12_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/parent")).expect("mkdir");
    std::fs::create_dir_all(dir.join("other")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r12c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");

    // 1. High #1a + #1b + #1c: `std::bus::message!` synthesized `::` symbols (`Topic::Payload`,
    //    `Topic::Pending`, `Topic::NoSilentDrop`) must resolve in `resolve_item` locally, via
    //    full catalog FQN, and via `pub import` facade — catching E2a range violations, E3
    //    obligation leaks under `enforces`, and E0 `E_PRIVATE_IN_PUBLIC_SIGNATURE`.
    std::fs::write(
        dir.join("app/bus.faro"),
        r#"faro 0.1
namespace App::Bus
use std::bus::message
assumptions {
  pub A_bus: "Bus delivery"
}
pub type Msg = Int(0..63)
pub message! Topic(delivery: at_least_once, assumes: [A_bus]) {
  payload: Msg
}
internal message! SecretTopic(delivery: at_least_once, assumes: [A_bus]) {
  payload: Msg
}
pub component bus_driver {
  pub port leak_entry() -> Unit fails ['NoQueuedMessage'] effects [pure] atomic none
  pub port bad_publish() -> Unit env ['BrokerUnavailable'] effects [pure] atomic none
}
flow local_leak: exemplary for bus_driver.leak_entry {
  enforces [Topic::NoSilentDrop]
  steps {
    s1: _ = Topic.consume() ?fail['NoQueuedMessage']
  }
}
flow local_bad_range: exemplary for bus_driver.bad_publish {
  steps {
    s1: _ = Topic.publish(msg: 5) ?env['BrokerUnavailable']
  }
}
"#,
    )
    .expect("bus");
    std::fs::write(
        dir.join("app/facade.faro"),
        r"faro 0.1
namespace App::Facade
pub import App::Bus::{Topic}
pub type FTag = Int(1..5)
",
    )
    .expect("facade");
    std::fs::write(
        dir.join("app/consumer.faro"),
        r"faro 0.1
namespace App::Consumer
import App::Facade
pub component worker {
  pub port handle() -> Unit fails ['NoQueuedMessage'] effects [pure] atomic none
}
flow unguarded_leak: exemplary for worker.handle {
  steps {
    s1: _ = Facade::Topic.consume() ?fail['NoQueuedMessage']
  }
}
",
    )
    .expect("consumer");
    // 2. High #2: Shadowing `import Other::App` in `App::Parent::Child` with FQN references to
    //    `App::Parent::svc.op` and `App::Parent::A_pub`.
    std::fs::write(
        dir.join("other/app.faro"),
        r#"faro 0.1
namespace Other::App
assumptions {
  pub A_other: "Other assumption"
}
"#,
    )
    .expect("other");
    std::fs::write(
        dir.join("app/parent/mod.faro"),
        r#"faro 0.1
namespace App::Parent
assumptions {
  pub A_pub: "Parent public assumption"
}
pub component svc {
  pub port op() -> Unit effects [pure] atomic none
}
"#,
    )
    .expect("parent");
    std::fs::write(
        dir.join("app/parent/child.faro"),
        r"faro 0.1
namespace App::Parent::Child
import Other::App
pub component caller {
  pub port run() -> Unit effects [pure] atomic none {
    assumes: [App::Parent::A_pub]
  }
}
flow call_parent: exemplary for caller.run {
  steps {
    s1: _ = App::Parent::svc.op()
  }
}
",
    )
    .expect("child");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r12c lab"));

    // High #1a: Patching `local_bad_range` to pass `msg: 999` must trigger E2a
    // `E_CONTRACT_MISMATCH` (`Topic::Payload` resolved locally to `Int(0..63)`).
    let bad_range = lab.what_if(&WhatIfRequest {
        shared: vec!["set App::Bus::local_bad_range.s1.in_map.msg = 999".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        bad_range.variants[0].patch_errors.is_empty()
            && bad_range.variants[0]
                .findings
                .iter()
                .any(|f| f.code == "E_CONTRACT_MISMATCH" && f.message.contains("local_bad_range")),
        "local Topic.publish(msg: 999) must trigger E2a E_CONTRACT_MISMATCH, errors={:?}, findings={:?}",
        bad_range.variants[0].patch_errors,
        bad_range.variants[0].findings
    );

    // High #1b: Baseline prove must catch E3 invariant violation on `local_leak`
    // (`Topic::NoSilentDrop` resolved locally).
    let base = lab.what_if(&WhatIfRequest {
        depth: WhatIfDepth::Prove,
        include_preexisting: true,
        ..WhatIfRequest::default()
    });
    assert!(
        base.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "E_INVARIANT_VIOLATED" && f.message.contains("local_leak")),
        "local enforces [Topic::NoSilentDrop] must catch Topic::Pending leak in E3, got {:?}",
        base.variants[0].findings
    );

    // High #1b (FQN & facade): Adding `enforces += [App::Bus::Topic::NoSilentDrop]` or
    // `[App::Facade::Topic::NoSilentDrop]` to `App::Consumer::unguarded_leak` must catch the leak.
    for inv_path in [
        "App::Bus::Topic::NoSilentDrop",
        "App::Facade::Topic::NoSilentDrop",
    ] {
        let enforced = lab.what_if(&WhatIfRequest {
            shared: vec![format!(
                "set App::Consumer::unguarded_leak.enforces += [{inv_path}]"
            )],
            depth: WhatIfDepth::Prove,
            ..WhatIfRequest::default()
        });
        assert!(
            enforced.variants[0].patch_errors.is_empty()
                && enforced.variants[0].findings.iter().any(|f| {
                    f.code == "E_INVARIANT_VIOLATED" && f.message.contains("unguarded_leak")
                }),
            "set enforces += [{inv_path}] must resolve and catch Topic::Pending leak: errors={:?}, findings={:?}",
            enforced.variants[0].patch_errors,
            enforced.variants[0].findings
        );
    }

    // High #1c: `pub port expose(m: SecretTopic::Payload)` must trigger `E_PRIVATE_IN_PUBLIC_SIGNATURE`.
    let pub_leak_dir = std::env::temp_dir().join(format!("faro_r12c_vis_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pub_leak_dir);
    std::fs::create_dir_all(pub_leak_dir.join("app")).expect("mkdir");
    std::fs::write(
        pub_leak_dir.join("faro.toml"),
        "[catalog]\nname = \"r12c-vis\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        pub_leak_dir.join("app/bus.faro"),
        r#"faro 0.1
namespace App::Bus
use std::bus::message
assumptions {
  pub A_bus: "Bus delivery"
}
pub type Msg = Int(0..63)
internal message! SecretTopic(delivery: at_least_once, assumes: [A_bus]) {
  payload: Msg
}
pub component bus_driver {
  pub port expose(m: SecretTopic::Payload) -> Unit effects [pure] atomic none
}
"#,
    )
    .expect("vis bus");
    let mut vis_lab = WorkbenchSession::new(Catalog::load(&pub_leak_dir).expect("load vis lab"));
    let expose_secret = vis_lab.what_if(&WhatIfRequest {
        depth: WhatIfDepth::Impact,
        include_preexisting: true,
        ..WhatIfRequest::default()
    });
    assert!(
        expose_secret.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "E_PRIVATE_IN_PUBLIC_SIGNATURE"),
        "exposing internal SecretTopic::Payload in pub port must emit E_PRIVATE_IN_PUBLIC_SIGNATURE: {:?}",
        expose_secret.variants[0].findings
    );
    let _ = std::fs::remove_dir_all(&pub_leak_dir);

    // High #2: `del App::Parent::svc` and `del App::Parent::A_pub` must both emit `E_DANGLING`
    // because `App::Parent::Child` references them via full FQN despite `import Other::App`.
    for del_op in ["del App::Parent::svc", "del App::Parent::A_pub"] {
        let res = lab.what_if(&WhatIfRequest {
            shared: vec![del_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING"),
            "`{del_op}` must emit E_DANGLING despite `import Other::App` in App::Parent::Child: {:?}",
            res.variants[0].patch_errors
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r13_regressions() {
    // 1. High #1: `set ... -=` on `hold_locks`, `enforces`, `assumes`, `effects`, and port
    //    obligations must match by canonical resolved identity (FQN vs local/alias spelling),
    //    and `+=` must deduplicate canonical aliases instead of inserting duplicates.
    let faro_self_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/faro-self");
    let mut self_sess =
        WorkbenchSession::new(Catalog::load(&faro_self_dir).expect("load faro-self"));

    for op in [
        "set Faro::Host::mcp_what_if_flow.hold_locks -= Faro::Host::cache_write_lock from w4_lookup_cache to w5c_store_cache",
        "set Faro::Host::mcp_what_if_flow.enforces -= [Faro::Host::single_cache_commit_per_digest]",
        "set Faro::Host::mcp_what_if_flow.assumes -= [Faro::Catalog::A_fs_read_consistent]",
        "set Faro::Host::workbench_cache.storeCache.effects -= [writes(Faro::Host::cached_verdicts)]",
        "set Faro::Query::query_engine.applyOpPatch.creates_on_ok -= [Faro::Query::ScratchPatchObligation]",
    ] {
        let w = self_sess.what_if(&WhatIfRequest {
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty() && w.variants[0].digest_after != w.base_digest,
            "canonical FQN `set ... -=` op `{op}` must mutate AST (digest must change): errors={:?}, base={}, after={}",
            w.variants[0].patch_errors,
            w.base_digest,
            w.variants[0].digest_after
        );
    }
    // Canonical FQN `+=` on an already-present local/aliased entry must be a dedup no-op.
    for dup_op in [
        "set Faro::Host::mcp_what_if_flow.enforces += [Faro::Host::single_cache_commit_per_digest]",
        "set Faro::Host::mcp_what_if_flow.assumes += [Faro::Catalog::A_fs_read_consistent]",
        "set Faro::Host::workbench_cache.storeCache.effects += [writes(Faro::Host::cached_verdicts)]",
        "set Faro::Query::query_engine.applyOpPatch.creates_on_ok += [Faro::Query::ScratchPatchObligation]",
    ] {
        let w = self_sess.what_if(&WhatIfRequest {
            shared: vec![dup_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty() && w.variants[0].digest_after == w.base_digest,
            "canonical FQN `set ... +=` dedup op `{dup_op}` must not duplicate existing entry: errors={:?}",
            w.variants[0].patch_errors
        );
    }

    // Canonical FQN `set ... -=` on a `std::bus::message!`-synthesized `::` invariant written
    // via namespace alias (`Events::RawTelemetry::NoSilentDrop`) in `examples/acme-platform`.
    let mut acme = WorkbenchSession::new(load_acme());
    let drop_bus_inv = acme.what_if(&WhatIfRequest {
        shared: vec![
            "set App::Pipeline::Workers::process_telemetry_flow.enforces -= [App::Pipeline::Events::RawTelemetry::NoSilentDrop]".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        drop_bus_inv.variants[0].patch_errors.is_empty()
            && drop_bus_inv.variants[0].digest_after != drop_bus_inv.base_digest,
        "FQN `-=` on macro-synthesized `RawTelemetry::NoSilentDrop` must mutate AST: errors={:?}, base={}, after={}",
        drop_bus_inv.variants[0].patch_errors,
        drop_bus_inv.base_digest,
        drop_bus_inv.variants[0].digest_after
    );

    // 2. Medium #1 & Medium #2: Scoped re-export facades (`pub(parent) import`) across
    //    `slice`, `patch`, and `what_if`, plus 2-hop chained `pub import` facades for
    //    `std::bus::message!` macros in `patch.rs`.
    let dir = std::env::temp_dir().join(format!("faro_neon_r13_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/parent")).expect("mkdir");
    std::fs::create_dir_all(dir.join("other")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r13n-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/parent/child.faro"),
        r#"faro 0.1
namespace App::Parent::Child
assumptions {
  pub(parent) A_scoped: "Parent-scoped assumption"
}
pub(parent) component inner_svc {
  pub(parent) port op() -> Unit effects [pure] atomic none
}
"#,
    )
    .expect("child");
    std::fs::write(
        dir.join("app/parent/facade.faro"),
        r"faro 0.1
namespace App::Parent::Facade
pub(parent) import App::Parent::Child::{inner_svc, A_scoped}
pub type Tag = Int(1..5)
",
    )
    .expect("facade");
    std::fs::write(
        dir.join("app/parent/sibling.faro"),
        r"faro 0.1
namespace App::Parent::Sibling
import App::Parent::Facade
pub component sib {
  pub port run() -> Unit effects [pure] atomic none {
    assumes: [Facade::A_scoped]
  }
}
flow f: exemplary for sib.run {
  steps {
    s1: _ = Facade::inner_svc.op()
  }
}
",
    )
    .expect("sibling");
    std::fs::write(
        dir.join("other/outside.faro"),
        r"faro 0.1
namespace Other::Outside
import App::Parent::Facade
pub type OutTag = Int(1..5)
",
    )
    .expect("outside");
    // 2-hop `pub import` macro facade chain: `App::Top` -> `App::Mid` -> `App::Bus::{Topic}`.
    std::fs::write(
        dir.join("app/bus.faro"),
        r#"faro 0.1
namespace App::Bus
use std::bus::message
assumptions {
  pub A_bus: "Bus delivery"
}
pub type Msg = Int(0..10)
pub message! Topic(delivery: at_least_once, max_attempts: 2, assumes: [A_bus]) {
  payload: Msg
}
"#,
    )
    .expect("bus");
    std::fs::write(
        dir.join("app/mid.faro"),
        r"faro 0.1
namespace App::Mid
pub import App::Bus::{Topic}
pub type MidTag = Int(1..5)
",
    )
    .expect("mid");
    std::fs::write(
        dir.join("app/top.faro"),
        r"faro 0.1
namespace App::Top
pub import App::Mid::{Topic}
pub type TopTag = Int(1..5)
",
    )
    .expect("top");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r13n lab"));

    // Medium #1: `App::Parent::Sibling` (inside `App::Parent`) can slice, patch, and lift
    // through `pub(parent) import` facade `App::Parent::Facade`; `Other::Outside` cannot.
    for target in ["Facade::inner_svc.op", "App::Parent::Facade::inner_svc.op"] {
        let s = lab.slice(&SliceRequest {
            default_ns: Some("App::Parent::Sibling".to_owned()),
            targets: vec![target.to_owned()],
            radius: 0,
            ..SliceRequest::default()
        });
        assert!(
            s.is_ok()
                && s.nodes
                    .iter()
                    .any(|n| n.id == "App::Parent::Child::inner_svc.op"),
            "sibling slice(`{target}`) must resolve through pub(parent) facade: errors={:?}, nodes={:?}",
            s.errors,
            s.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );
    }
    let outside_slice = lab.slice(&SliceRequest {
        default_ns: Some("Other::Outside".to_owned()),
        targets: vec!["App::Parent::Facade::inner_svc.op".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        outside_slice
            .errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "outside namespace must NOT see pub(parent) facade target: {:?}",
        outside_slice
            .nodes
            .iter()
            .map(|n| &n.id)
            .collect::<Vec<_>>()
    );
    let sib_patch = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Parent::Sibling".to_owned()),
        shared: vec!["set Facade::inner_svc.op.env += 'Timeout'".to_owned()],
        assume_lift: vec!["App::Parent::Facade::A_scoped".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        sib_patch.variants[0].patch_errors.is_empty()
            && sib_patch.variants[0].digest_after != sib_patch.base_digest,
        "sibling patch + assume_lift through pub(parent) facade must succeed: {:?}",
        sib_patch.variants[0].patch_errors
    );
    let out_patch = lab.what_if(&WhatIfRequest {
        default_ns: Some("Other::Outside".to_owned()),
        shared: vec!["set App::Parent::Facade::inner_svc.op.env += 'Timeout'".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        out_patch.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "outside namespace must NOT patch through pub(parent) facade: {:?}",
        out_patch.variants[0].patch_errors
    );

    // Medium #2: 2-hop `pub import` macro facade (`App::Top` -> `App::Mid` -> `App::Bus::{Topic}`)
    // must support both `set` on the macro callsite and `E_PATTERN_OWNED` on synthesized children.
    let set_2hop = lab.what_if(&WhatIfRequest {
        shared: vec!["set App::Top::Topic.max_attempts = 5".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        set_2hop.variants[0].patch_errors.is_empty()
            && set_2hop.variants[0].digest_after != set_2hop.base_digest,
        "2-hop macro facade set must mutate App::Bus::Topic: errors={:?}",
        set_2hop.variants[0].patch_errors
    );
    let del_2hop_child = lab.what_if(&WhatIfRequest {
        shared: vec!["del App::Top::Topic::Lifecycle".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_2hop_child.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_PATTERN_OWNED"),
        "2-hop macro facade del child must emit E_PATTERN_OWNED: {:?}",
        del_2hop_child.variants[0].patch_errors
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r13_regressions() {
    let dir = std::env::temp_dir().join(format!("faro_carbon_r13_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/parent")).expect("mkdir");
    std::fs::create_dir_all(dir.join("app/secret")).expect("mkdir");
    std::fs::create_dir_all(dir.join("other")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r13c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");

    // 1. High #1 + Low #1: Schema for malformed type tests + flow with FQN assumes & alias.
    std::fs::write(
        dir.join("other/lib.faro"),
        r#"faro 0.1
namespace Other::Lib
assumptions {
  pub A_ext: "External lib assumption"
}
pub component pub_svc {
  pub port ping() -> Unit effects [pure] atomic none
}
"#,
    )
    .expect("other/lib");
    std::fs::write(
        dir.join("app/parent/child.faro"),
        r"faro 0.1
namespace App::Parent::Child
pub(parent) component inner_svc {
  pub(parent) port op() -> Unit effects [pure] atomic none
}
",
    )
    .expect("child");
    std::fs::write(
        dir.join("app/parent/facade.faro"),
        r"faro 0.1
namespace App::Parent::Facade
pub(parent) import Other::Lib::{pub_svc}
pub(parent) import App::Parent::Child::{inner_svc}
",
    )
    .expect("facade");
    std::fs::write(
        dir.join("app/parent/sibling.faro"),
        r"faro 0.1
namespace App::Parent::Sibling
import App::Parent::Facade
import App::Parent::Facade::{pub_svc}
import Other::Lib as Lib
datastore db: relational()
pub schema orders @ db {
  id: Id<orders> @pk
  amount: Int(1..1000)
}
pub component sib {
  pub port run() -> Unit effects [pure] atomic none
}
flow fqn_flow: exemplary for sib.run {
  concurrency(max_actors: 1, assumes: [Other::Lib::A_ext])
  steps {
    s1: _ = pub_svc.ping()
  }
}
flow wildcard_flow: exemplary for sib.run {
  concurrency(max_actors: 1, assumes: * - [Other::Lib::A_ext])
  steps {
    s1: _ = pub_svc.ping()
  }
}
",
    )
    .expect("sibling");
    // 3-hop alphabetically-ordered `pub import` chain: Alpha -> Beta -> Gamma -> Delta.
    std::fs::write(
        dir.join("app/delta.faro"),
        r"faro 0.1
namespace App::Delta
pub type Token = Int(1..5)
",
    )
    .expect("delta");
    std::fs::write(
        dir.join("app/gamma.faro"),
        r"faro 0.1
namespace App::Gamma
pub import App::Delta::{Token}
",
    )
    .expect("gamma");
    std::fs::write(
        dir.join("app/beta.faro"),
        r"faro 0.1
namespace App::Beta
pub import App::Gamma::{Token}
",
    )
    .expect("beta");
    std::fs::write(
        dir.join("app/alpha.faro"),
        r"faro 0.1
namespace App::Alpha
import App::Beta::{Token}
pub component alpha_svc {
  pub port use_tok(t: Token) -> Unit effects [pure] atomic none
}
",
    )
    .expect("alpha");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r13c lab"));

    // Medium #1 + High #2a (authorized sibling): baseline check must have ZERO static errors
    // (3-hop alphabetical facade Alpha->Beta->Gamma->Delta resolves, and Sibling can import
    // `pub_svc` from `pub(parent)` facade `App::Parent::Facade`).
    let base_check = lab.what_if(&WhatIfRequest {
        depth: WhatIfDepth::Impact,
        include_preexisting: true,
        ..WhatIfRequest::default()
    });
    assert!(
        base_check.variants[0]
            .findings
            .iter()
            .all(|f| f.severity != "block"),
        "clean r13c lab (3-hop alphabetical facade + authorized pub(parent) sibling) must have 0 block errors: {:?}",
        base_check.variants[0].findings
    );

    // High #1: Bare parameterized built-ins and `#`-tagged refs must be rejected on `set` type ops.
    for bad_op in [
        "set orders.amount = Text",
        "set orders.amount = Decimal",
        "set orders.amount = Bytes",
        "set orders.amount = List",
        "set orders.amount = Option",
        "set orders.amount = Instant",
        "set orders.amount = Int.foo",
        "set orders.amount = { x: List }",
        "set orders.amount = Bool.foo",
        "set orders.amount = orders#'Held'",
    ] {
        let res = lab.what_if(&WhatIfRequest {
            default_ns: Some("App::Parent::Sibling".to_owned()),
            shared: vec![bad_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_OP_APPLY" || e.code == "E_PARSE"),
            "malformed type op `{bad_op}` must fail E_OP_APPLY/E_PARSE, got {:?}",
            res.variants[0].patch_errors
        );
    }

    // Medium #2: Slicing `App::Parent::Facade`, `App::Parent::Facade::*`, and `Facade` directly
    // from authorized `App::Parent::Sibling` must return re-exported `inner_svc.op` & `pub_svc.ping`.
    for target in ["App::Parent::Facade", "App::Parent::Facade::*", "Facade"] {
        let s = lab.slice(&SliceRequest {
            default_ns: Some("App::Parent::Sibling".to_owned()),
            targets: vec![target.to_owned()],
            radius: 0,
            max_tokens: 4000,
            ..SliceRequest::default()
        });
        assert!(
            s.is_ok()
                && s.nodes
                    .iter()
                    .any(|n| n.id == "App::Parent::Child::inner_svc.op")
                && s.nodes.iter().any(|n| n.id == "Other::Lib::pub_svc.ping"),
            "sibling slice(`{target}`) must include scoped facade re-exports: errors={:?}, nodes={:?}",
            s.errors,
            s.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );
    }

    // Low #1: `assume.add: ["Other::Lib::A_ext"]` must NOT duplicate `Other::Lib::A_ext` in
    // `fqn_flow` (canonical dedup), and MUST prune `Other::Lib::A_ext` from `WildcardOp::Sub`
    // in `wildcard_flow`.
    let add_ext = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Parent::Sibling".to_owned()),
        assume_add: vec!["Other::Lib::A_ext".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        add_ext.variants[0].patch_errors.is_empty(),
        "assume_add Other::Lib::A_ext must succeed: {:?}",
        add_ext.variants[0].patch_errors
    );
    // Test canonical dedup no-op on a catalog containing ONLY `fqn_flow` (digest must NOT change).
    let dedup_dir = std::env::temp_dir().join(format!("faro_r13c_dedup_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dedup_dir);
    std::fs::create_dir_all(dedup_dir.join("other")).expect("mkdir");
    std::fs::create_dir_all(dedup_dir.join("app")).expect("mkdir");
    std::fs::write(
        dedup_dir.join("faro.toml"),
        "[catalog]\nname = \"r13c-dedup\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dedup_dir.join("other/lib.faro"),
        "faro 0.1\nnamespace Other::Lib\nassumptions {\n  pub A_ext: \"Ext\"\n}\n",
    )
    .expect("lib");
    std::fs::write(
        dedup_dir.join("app/caller.faro"),
        "faro 0.1\nnamespace App::Caller\nimport Other::Lib as Lib\npub component c {\n  pub port p() -> Unit effects [pure] atomic none\n}\nflow f: exemplary for c.p {\n  concurrency(max_actors: 1, assumes: [Other::Lib::A_ext])\n  steps { s1: _ = c.p() }\n}\n",
    )
    .expect("caller");
    let mut dedup_sess = WorkbenchSession::new(Catalog::load(&dedup_dir).expect("load dedup"));
    let dedup_res = dedup_sess.what_if(&WhatIfRequest {
        assume_add: vec!["Other::Lib::A_ext".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        dedup_res.variants[0].patch_errors.is_empty()
            && dedup_res.variants[0].digest_after == dedup_res.base_digest,
        "assume_add of already-present FQN assumption must be a canonical dedup no-op (digest unchanged)"
    );
    let _ = std::fs::remove_dir_all(&dedup_dir);

    // High #2a (unauthorized attacker) + High #2b (disjoint 2-segment subtree `pub(in ...)` widen):
    std::fs::write(
        dir.join("other/attacker.faro"),
        r"faro 0.1
namespace Other::Attacker
import App::Parent::Facade::{pub_svc}
pub type AttTag = Int(1..5)
",
    )
    .expect("attacker");
    std::fs::write(
        dir.join("app/secret/vault.faro"),
        r"faro 0.1
namespace App::Secret::Vault
pub(in App::Secret) type VaultKey = Int(1..10)
",
    )
    .expect("vault");
    std::fs::write(
        dir.join("app/secret/sub.faro"),
        r"faro 0.1
namespace App::Secret::Sub
pub(in Other::Public) import App::Secret::Vault::{VaultKey}
",
    )
    .expect("sub");

    let mut encap_lab = WorkbenchSession::new(Catalog::load(&dir).expect("load encap lab"));
    let encap_check = encap_lab.what_if(&WhatIfRequest {
        depth: WhatIfDepth::Impact,
        include_preexisting: true,
        ..WhatIfRequest::default()
    });
    assert!(
        encap_check.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "E_VISIBILITY_VIOLATION" && f.location.contains("attacker")),
        "Other::Attacker importing pub(parent) re-export from App::Parent::Facade must fail E_VISIBILITY_VIOLATION: {:?}",
        encap_check.variants[0].findings
    );
    assert!(
        encap_check.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "E_VISIBILITY_WIDEN" && f.location.contains("sub")),
        "disjoint 2-segment pub(in Other::Public) re-export of pub(in App::Secret) must fail E_VISIBILITY_WIDEN: {:?}",
        encap_check.variants[0].findings
    );
    // Unauthorized attacker slicing `App::Parent::Facade` must NOT see scoped re-exports.
    let attacker_slice = encap_lab.slice(&SliceRequest {
        default_ns: Some("Other::Attacker".to_owned()),
        targets: vec!["App::Parent::Facade".to_owned()],
        radius: 0,
        ..SliceRequest::default()
    });
    assert!(
        attacker_slice
            .errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID")
            && attacker_slice.nodes.is_empty(),
        "Other::Attacker slicing App::Parent::Facade must get E_UNKNOWN_ID: errors={:?}, nodes={:?}",
        attacker_slice.errors,
        attacker_slice
            .nodes
            .iter()
            .map(|n| &n.id)
            .collect::<Vec<_>>()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn neon_r14_low_regression() {
    let dir = std::env::temp_dir().join(format!("faro_neon_r14_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r14n-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/bus.faro"),
        r#"faro 0.1
namespace App::Bus
use std::bus::message
assumptions {
  pub A_bus: "Bus delivery"
}
pub type Msg = Int(0..10)
pub message! Topic(delivery: at_least_once, assumes: [A_bus]) {
  payload: Msg
}
"#,
    )
    .expect("bus");
    std::fs::write(
        dir.join("app/facade.faro"),
        r"faro 0.1
namespace App::Facade
pub import App::Bus::{Topic}
",
    )
    .expect("facade");
    std::fs::write(
        dir.join("app/consumer.faro"),
        r"faro 0.1
namespace App::Consumer
import App::Facade
pub component worker {
  pub port handle(m: Facade::Topic::Payload) -> Unit fails ['NoQueuedMessage'] effects [pure] atomic none
}
flow consume_flow: exemplary for worker.handle {
  steps {
    s1: _ = Facade::Topic.consume() ?fail['NoQueuedMessage']
  }
}
",
    )
    .expect("consumer");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r14n lab"));
    let res = lab.what_if(&WhatIfRequest {
        shared: vec!["del App::Bus::Topic".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    let err = res.variants[0]
        .patch_errors
        .iter()
        .find(|e| e.code == "E_DANGLING")
        .expect("del App::Bus::Topic must emit E_DANGLING");
    assert!(
        err.message.contains("App::Consumer::consume_flow")
            && err.message.contains("App::Consumer::worker.handle"),
        "E_DANGLING refs must include downstream facade usages in App::Consumer: {}",
        err.message
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r14_regressions() {
    // 1. High #1: Cross-namespace encapsulation enforcement in E0 and `faro_what_if` on
    //    `examples/acme-platform` (hidden port calls, internal port signatures, schema column
    //    types, flow hold_locks/assumes/enforces, and port effects).
    let mut acme = WorkbenchSession::new(load_acme());
    for op in [
        "set App::Commerce::Checkout::checkout_flow.s1_verify_auth.invokes = App::Security::Tokens::key_ring.mintSignedPair",
        "add port App::Commerce::Checkout::order_ledger.leak(k: Id<App::Security::Tokens::signing_keys>) -> Unit",
        "set App::Commerce::Checkout::orders.user_id = Id<App::Security::Tokens::signing_keys>",
        "set App::Commerce::Checkout::checkout_flow.hold_locks += App::Security::Tokens::family_row_lock from s1_verify_auth to s1_verify_auth",
        "set App::Commerce::Checkout::checkout_flow.assumes += [App::Security::Tokens::A_auth_txn_serializable]",
        "set App::Commerce::Checkout::checkout_flow.enforces += [App::Security::Tokens::single_commit_per_epoch]",
        "set App::Commerce::Checkout::checkout_flow.enforces += [App::Security::Authentication::OAuth::no_leaked_breach_obligations]",
        "set App::Commerce::Checkout::payment.charge.effects += [reads(App::Security::Tokens::signing_keys)]",
    ] {
        let w = acme.what_if(&WhatIfRequest {
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty()
                && w.variants[0]
                    .findings
                    .iter()
                    .any(|f| f.code == "E_VISIBILITY_VIOLATION"),
            "cross-ns hidden reference op `{op}` must emit E_VISIBILITY_VIOLATION: patch_errors={:?}, findings={:?}",
            w.variants[0].patch_errors,
            w.variants[0].findings
        );
    }

    // 2. Medium #1: Group-importing a re-exported `NamespaceAlias` (`import App::Facade::{Leaf}`
    //    and `import App::Facade::{Leaf as L}`), even when `App::Leaf` has an unrelated `internal`
    //    declaration also named `Leaf`, must register `ns_aliases` and resolve cleanly across E0,
    //    `faro_slice`, `patch`, and `faro_what_if`.
    let dir = std::env::temp_dir().join(format!("faro_carbon_r14_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r14c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/leaf.faro"),
        r#"faro 0.1
namespace App::Leaf
assumptions {
  pub A_leaf: "Leaf public assumption"
}
internal lock Leaf (partition: id, reentrant: false, rank: 1)
pub component leaf_svc {
  pub port ping() -> Unit effects [pure] atomic none
}
"#,
    )
    .expect("leaf");
    std::fs::write(
        dir.join("app/facade.faro"),
        r"faro 0.1
namespace App::Facade
pub import App::Leaf as Leaf
",
    )
    .expect("facade");
    std::fs::write(
        dir.join("app/consumer.faro"),
        r"faro 0.1
namespace App::Consumer
import App::Facade::{Leaf}
pub component driver {
  pub port go() -> Unit effects [pure] atomic none {
    assumes: [Leaf::A_leaf]
  }
}
flow run_leaf: exemplary for driver.go {
  steps {
    s1: _ = Leaf::leaf_svc.ping()
  }
}
",
    )
    .expect("consumer");
    std::fs::write(
        dir.join("app/renamed.faro"),
        r"faro 0.1
namespace App::Renamed
import App::Facade::{Leaf as L}
pub component rdriver {
  pub port go() -> Unit effects [pure] atomic none {
    assumes: [L::A_leaf]
  }
}
flow run_renamed: exemplary for rdriver.go {
  steps {
    s1: _ = L::leaf_svc.ping()
  }
}
",
    )
    .expect("renamed");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r14c lab"));
    let check = lab.what_if(&WhatIfRequest {
        depth: WhatIfDepth::Impact,
        include_preexisting: true,
        ..WhatIfRequest::default()
    });
    assert!(
        check.variants[0]
            .findings
            .iter()
            .all(|f| f.severity != "block"),
        "group-imported NamespaceAlias `Leaf` and `L` must pass E0 with 0 block errors: {:?}",
        check.variants[0].findings
    );
    for (ns, target) in [
        ("App::Consumer", "Leaf::leaf_svc.ping"),
        ("App::Renamed", "L::leaf_svc.ping"),
    ] {
        let s = lab.slice(&SliceRequest {
            default_ns: Some(ns.to_owned()),
            targets: vec![target.to_owned()],
            radius: 0,
            ..SliceRequest::default()
        });
        assert!(
            s.is_ok() && s.nodes.iter().any(|n| n.id == "App::Leaf::leaf_svc.ping"),
            "slice({ns}, `{target}`) must resolve group-imported NamespaceAlias: errors={:?}, nodes={:?}",
            s.errors,
            s.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );
    }
    let patch_via_alias = lab.what_if(&WhatIfRequest {
        default_ns: Some("App::Renamed".to_owned()),
        shared: vec!["set L::leaf_svc.ping.env += 'Timeout'".to_owned()],
        assume_lift: vec!["L::A_leaf".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        patch_via_alias.variants[0].patch_errors.is_empty()
            && patch_via_alias.variants[0].digest_after != patch_via_alias.base_digest,
        "patch + assume_lift via group-imported NamespaceAlias `L` must succeed: {:?}",
        patch_via_alias.variants[0].patch_errors
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r15_regressions() {
    // 1. High #1: Cross-namespace references to inaccessible re-exports / private imports
    //    (e.g. `pub(in App::Sec) import` or private `import`) must emit `E_VISIBILITY_VIOLATION`
    //    instead of silently passing E0 and silently dropping `enforces` invariants in E3.
    let dir = std::env::temp_dir().join(format!("faro_neon_r15_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/sec")).expect("mkdir");
    std::fs::create_dir_all(dir.join("app/ext")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r15n-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/sec/inner.faro"),
        r#"faro 0.1
namespace App::Sec::Inner
assumptions {
  pub(in App::Sec) A_sec: "Sec-only assumption"
}
pub(in App::Sec) lock sec_lock (partition: id, reentrant: false, rank: 1)
pub(in App::Sec) datastore sec_db: relational()
pub(in App::Sec) obligation SecObl (scope: actor_local)
pub(in App::Sec) component sec_svc {
  pub(in App::Sec) port secret_op() -> Unit effects [pure] atomic none
}
pub(in App::Sec) invariant sec_inv by [sec_svc] always: true
"#,
    )
    .expect("inner");
    std::fs::write(
        dir.join("app/sec/facade.faro"),
        r"faro 0.1
namespace App::Sec::Facade
pub(in App::Sec) import App::Sec::Inner::{A_sec, sec_lock, sec_inv, sec_svc}
",
    )
    .expect("facade");
    std::fs::write(
        dir.join("app/ext/caller.faro"),
        r"faro 0.1
namespace App::Ext::Caller
datastore local_db: relational()
pub component ext_svc {
  pub port go() -> Unit effects [pure] atomic none
}
flow ext_flow: exemplary for ext_svc.go {
  steps {
    s1: _ = ext_svc.go()
  }
}
",
    )
    .expect("caller");

    let mut lab = WorkbenchSession::new(Catalog::load(&dir).expect("load r15n lab"));

    // High #1: Inaccessible scoped re-exports via `App::Sec::Facade` must emit `E_VISIBILITY_VIOLATION`.
    for op in [
        "set App::Ext::Caller::ext_flow.enforces += [App::Sec::Facade::sec_inv]",
        "set App::Ext::Caller::ext_flow.hold_locks += App::Sec::Facade::sec_lock from s1 to s1",
        "set App::Ext::Caller::ext_flow.assumes += [App::Sec::Facade::A_sec]",
        "set App::Ext::Caller::ext_flow.s1.invokes = App::Sec::Facade::sec_svc.secret_op",
    ] {
        let w = lab.what_if(&WhatIfRequest {
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty()
                && w.variants[0]
                    .findings
                    .iter()
                    .any(|f| f.code == "E_VISIBILITY_VIOLATION"),
            "inaccessible facade ref `{op}` must emit E_VISIBILITY_VIOLATION: patch_errors={:?}, findings={:?}",
            w.variants[0].patch_errors,
            w.variants[0].findings
        );
    }

    // High #2: Remaining normative AST slots (`DbTxn`, `Datastore` assumes, `Obligation.cleanup_via`,
    // `Schema` datastore, `Invariant` body) must also emit `E_VISIBILITY_VIOLATION` on hidden cross-ns refs.
    for op in [
        "set App::Ext::Caller::ext_svc.go.atomic = db_txn(App::Sec::Inner::sec_db)",
        "add datastore App::Ext::Caller::leak_db (isolation: serializable(assumes: App::Sec::Inner::A_sec))",
        "add obligation App::Ext::Caller::LeakObl (scope: actor_local, cleanup_via: App::Sec::Inner::sec_svc.secret_op)",
    ] {
        let w = lab.what_if(&WhatIfRequest {
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty()
                && w.variants[0]
                    .findings
                    .iter()
                    .any(|f| f.code == "E_VISIBILITY_VIOLATION"),
            "hidden cross-ns op `{op}` must emit E_VISIBILITY_VIOLATION: patch_errors={:?}, findings={:?}",
            w.variants[0].patch_errors,
            w.variants[0].findings
        );
    }

    // Also verify `Schema` datastore/owner and `Invariant` body visibility checks directly.
    std::fs::write(
        dir.join("app/ext/leak_decl.faro"),
        r"faro 0.1
namespace App::Ext::LeakDecl
schema bad_tbl @ App::Sec::Inner::sec_db (owner: App::Sec::Inner::sec_svc) {
  id: Id<bad_tbl> @pk
}
invariant bad_inv by [App::Ext::Caller::ext_svc] on terminal_exit: !active(App::Sec::Inner::SecObl)
",
    )
    .expect("leak_decl");
    // Rename file to match namespace `App::Ext::LeakDecl` -> `app/ext/leakdecl.faro`.
    std::fs::rename(
        dir.join("app/ext/leak_decl.faro"),
        dir.join("app/ext/leakdecl.faro"),
    )
    .expect("rename");
    let mut leak_lab = WorkbenchSession::new(Catalog::load(&dir).expect("load leak lab"));
    let leak_check = leak_lab.what_if(&WhatIfRequest {
        depth: WhatIfDepth::Impact,
        include_preexisting: true,
        ..WhatIfRequest::default()
    });
    let vis_msgs: Vec<&str> = leak_check.variants[0]
        .findings
        .iter()
        .filter(|f| f.code == "E_VISIBILITY_VIOLATION")
        .map(|f| f.message.as_str())
        .collect();
    assert!(
        vis_msgs.iter().any(|m| m.contains("sec_db"))
            && vis_msgs.iter().any(|m| m.contains("sec_svc"))
            && vis_msgs.iter().any(|m| m.contains("SecObl")),
        "Schema datastore/owner and Invariant body must emit E_VISIBILITY_VIOLATION: {vis_msgs:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r15_regressions() {
    // 1. High #1: Zero-port unresolved flow must NOT panic (`ports[0]` OOB), and empty /
    //    compensate-only flows must NOT silently return `Proved` (must be `Unknown("unresolved_port")`
    //    or `Unknown("empty_flow")`).
    let dir = std::env::temp_dir().join(format!("faro_carbon_r15_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r15c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/broken.faro"),
        r"faro 0.1
namespace App::Broken
flow zero_port_flow: exemplary for missing.p {
  steps {
    s1: _ = missing.p()
  }
}
",
    )
    .expect("broken");
    let broken_cat = Catalog::load(&dir).expect("load broken");
    let broken_exp = faro_engine::expand::expand_catalog(&broken_cat);
    let broken_res = faro_engine::check::e0_resolve::resolve_catalog(&broken_exp.catalog);
    let broken_e3 = faro_engine::check::e3::prove_catalog(
        &broken_exp.catalog,
        &broken_res,
        faro_engine::check::e3::ProofOptions::default(),
    );
    assert_eq!(broken_e3.flow_verdicts.len(), 1);
    let broken_v = broken_e3.flow_verdicts.values().next().expect("verdict");
    assert!(
        matches!(
            &broken_v.status,
            faro_engine::check::e3::VerdictStatus::Unknown(r) if r == "unresolved_port"
        ),
        "zero-port unresolved flow must yield Unknown(unresolved_port), not panic or Proved: {:?}",
        broken_v.status
    );

    std::fs::write(
        dir.join("app/broken.faro"),
        r"faro 0.1
namespace App::Broken
pub component svc {
  pub port p() -> Unit effects [pure] atomic none
  pub compensation port c() -> Unit effects [pure] atomic none
}
flow empty_flow: exemplary for svc.p {
  steps {}
}
flow comp_only_flow: exemplary for svc.p {
  compensate c1: _ = svc.c() -> ok()
}
",
    )
    .expect("empty");
    let empty_cat = Catalog::load(&dir).expect("load empty");
    let empty_exp = faro_engine::expand::expand_catalog(&empty_cat);
    let empty_res = faro_engine::check::e0_resolve::resolve_catalog(&empty_exp.catalog);
    let empty_e3 = faro_engine::check::e3::prove_catalog(
        &empty_exp.catalog,
        &empty_res,
        faro_engine::check::e3::ProofOptions::default(),
    );
    assert_eq!(empty_e3.flow_verdicts.len(), 2);
    for v in empty_e3.flow_verdicts.values() {
        assert!(
            matches!(
                &v.status,
                faro_engine::check::e3::VerdictStatus::Unknown(r) if r == "empty_flow"
            ),
            "empty/compensate-only flow `{}` must yield Unknown(empty_flow), got {:?}",
            v.flow_fqn,
            v.status
        );
    }

    // 2. High #2: An earlier incomplete/non-queue `source` in `App::A` must NOT disable
    //    `SourceDef` fault injection on a later queue consumer flow in `App::Pipeline::Workers`.
    let mut acme = WorkbenchSession::new(load_acme());
    let with_early_src = acme.what_if(&WhatIfRequest {
        shared: vec![
            "add source App::Commerce::Checkout::cron_tick (recurring: true)".to_owned(),
            "del App::Pipeline::Workers::process_telemetry_flow.s5_ack_bus".to_owned(),
        ],
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    assert!(
        with_early_src.variants[0].patch_errors.is_empty()
            && with_early_src.variants[0]
                .findings
                .iter()
                .any(|f| f.code == "E_INVARIANT_VIOLATED" || f.code == "E_OBLIGATION_LEAK"),
        "earlier incomplete source must not suppress SourceDef verification on process_telemetry_flow: errors={:?}, findings={:?}",
        with_early_src.variants[0].patch_errors,
        with_early_src.variants[0].findings
    );

    // 3. High #3 + Medium #1 + Medium #2: Component-owned machine visibility (E0 + E3),
    //    port guards/contracts/flow step exprs/source slots+dispatch, and cross-ns `add ... like`.
    for op in [
        "set App::Commerce::Checkout::payment.charge.ok_when = !active(App::Security::Tokens::RevokeFamilyObligation)",
        "set App::Commerce::Checkout::checkout_flow.s1_verify_auth.in_map.auth_token = App::Security::Tokens::sha256_token_hash(req.auth_token)",
        "set App::Commerce::Checkout::payment.charge.ok_when = App::Security::Tokens::TokenFamilyLifecycle.state == 'Active'",
    ] {
        let w = acme.what_if(&WhatIfRequest {
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty()
                && w.variants[0]
                    .findings
                    .iter()
                    .any(|f| f.code == "E_VISIBILITY_VIOLATION"),
            "hidden cross-ns contract/step/machine op `{op}` must emit E_VISIBILITY_VIOLATION: errors={:?}, findings={:?}",
            w.variants[0].patch_errors,
            w.variants[0].findings
        );
    }

    // Medium #2: Cross-namespace `add ... like` must check destination-namespace (`ns`) visibility.
    for (default_ns, op) in [
        (
            Some("App::Security::Tokens"),
            "add port App::Commerce::Checkout::checkout_service.stolen like key_ring.mintSignedPair",
        ),
        (
            Some("App::Security::Authentication::OAuth"),
            "add flow App::Commerce::Checkout::stolen_flow like refresh_session_flow",
        ),
        (
            None,
            "add port App::Commerce::Checkout::checkout_service.stolen2 like App::Security::Tokens::key_ring.mintSignedPair",
        ),
    ] {
        let w = acme.what_if(&WhatIfRequest {
            default_ns: default_ns.map(str::to_owned),
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
            "cross-ns `add ... like` (`{op}`) must reject inaccessible source from destination ns: {:?}",
            w.variants[0].patch_errors
        );
    }

    // High #3 (group-importing visible machine + component-qualified hidden machine + E3 bare-name rejection):
    let mdir = std::env::temp_dir().join(format!("faro_carbon_r15m_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&mdir);
    std::fs::create_dir_all(mdir.join("app/sec")).expect("mkdir");
    std::fs::create_dir_all(mdir.join("app/ext")).expect("mkdir");
    std::fs::write(
        mdir.join("faro.toml"),
        "[catalog]\nname = \"r15cm-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        mdir.join("app/sec/owner.faro"),
        r"faro 0.1
namespace App::Sec::Owner
pub component pub_comp {
  pub(in App::Sec) machine ScopedM (states: ['A', 'B'], init: 'A') {
    'A' -> 'B' via go
  }
  internal machine HiddenM (states: ['A', 'B'], init: 'A') {
    'A' -> 'B' via go
  }
  pub port go() -> Unit effects [pure] atomic none
}
",
    )
    .expect("owner");
    // Authorized peer in `App::Sec` group-importing `ScopedM` must pass E0 cleanly.
    std::fs::write(
        mdir.join("app/sec/peer.faro"),
        r"faro 0.1
namespace App::Sec::Peer
import App::Sec::Owner::{ScopedM}
pub component peer_c {
  pub port check() -> Unit effects [pure] atomic none {
    ok_when: ScopedM.state == 'A'
  }
}
",
    )
    .expect("peer");
    // Unauthorized foreign namespace referencing `App::Sec::Owner::pub_comp.HiddenM.state`
    // must get `E_VISIBILITY_VIOLATION` in E0.
    std::fs::write(
        mdir.join("app/ext/bad.faro"),
        r"faro 0.1
namespace App::Ext::Bad
pub component bad_c {
  pub port check() -> Unit effects [pure] atomic none {
    ok_when: App::Sec::Owner::pub_comp.HiddenM.state == 'A'
  }
}
",
    )
    .expect("bad");
    let mcat = Catalog::load(&mdir).expect("load mdir");
    let mexp = faro_engine::expand::expand_catalog(&mcat);
    let mres = faro_engine::check::e0_resolve::resolve_catalog(&mexp.catalog);
    assert!(
        !mres
            .diagnostics
            .iter()
            .any(|(p, d)| p.contains("peer") && d.severity == faro_engine::diag::Severity::Error),
        "authorized group import of ScopedM in App::Sec::Peer must pass E0 cleanly: {:?}",
        mres.diagnostics
    );
    assert!(
        mres.diagnostics
            .iter()
            .any(|(p, d)| p.contains("bad") && d.code == "E_VISIBILITY_VIOLATION"),
        "component-qualified HiddenM in App::Ext::Bad must emit E_VISIBILITY_VIOLATION: {:?}",
        mres.diagnostics
    );

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&mdir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r16_regressions() {
    let dir = std::env::temp_dir().join(format!("faro_neon_r16_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/sec")).expect("mkdir");
    std::fs::create_dir_all(dir.join("app/caller")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r16n-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/sec/origin.faro"),
        r"faro 0.1
namespace App::Sec::Origin
pub component svc {
  pub machine PubM (states: ['A', 'B'], init: 'A') {
    'A' -> 'B' via go
  }
  pub(parent) machine ScopedM (states: ['A', 'B'], init: 'A') {
    'A' -> 'B' via go
  }
  internal machine HiddenM (states: ['A', 'B'], init: 'A') {
    'A' -> 'B' via go
  }
  pub port go() -> Unit effects [pure] atomic none
}
internal spec fn secret_fn(x: Int(0..10)) -> Bool
",
    )
    .expect("origin");
    std::fs::write(
        dir.join("app/sec/facade.faro"),
        r"faro 0.1
namespace App::Sec::Facade
pub import App::Sec::Origin::{PubM}
pub(parent) import App::Sec::Origin::{ScopedM}
",
    )
    .expect("facade");
    std::fs::write(
        dir.join("app/caller/client.faro"),
        r"faro 0.1
namespace App::Caller::Client
import App::Sec::Facade as Fac
import App::Sec::Origin::{PubM as LocalM}
pub component c {
  pub port run() -> Unit effects [pure] atomic none
}
",
    )
    .expect("client");

    // 1. High #1: Group-imported (`LocalM`) and facade-re-exported (`Fac::PubM`, `App::Sec::Facade::PubM`)
    //    `Machine` targets must resolve cleanly in both `slice` and `patch`, while out-of-scope
    //    `pub(parent)` `ScopedM` stays hidden from `App::Caller::Client`.
    let cat = Catalog::load(&dir).expect("load");
    assert!(
        cat.diagnostics.is_empty(),
        "r16 fixture must load cleanly: {:?}",
        cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(cat);
    for target in ["LocalM", "Fac::PubM", "App::Sec::Facade::PubM"] {
        let s = sess.slice(&SliceRequest {
            targets: vec![target.to_owned()],
            default_ns: Some("App::Caller::Client".to_owned()),
            ..SliceRequest::default()
        });
        assert!(
            s.errors.is_empty() && s.nodes.iter().any(|n| n.id == "App::Sec::Origin::PubM"),
            "slice for re-exported/group-imported machine `{target}` must resolve to App::Sec::Origin::PubM: errors={:?}, nodes={:?}",
            s.errors,
            s.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );
    }
    for denied in ["Fac::ScopedM", "App::Sec::Facade::ScopedM"] {
        let s = sess.slice(&SliceRequest {
            targets: vec![denied.to_owned()],
            default_ns: Some("App::Caller::Client".to_owned()),
            ..SliceRequest::default()
        });
        assert!(
            s.errors.iter().any(|e| e.code == "E_UNKNOWN_ID"),
            "out-of-scope pub(parent) machine `{denied}` must be rejected from App::Caller::Client: {:?}",
            s.errors
        );
    }
    for op in [
        "set LocalM.init = 'B'",
        "set Fac::PubM.init = 'B'",
        "set App::Sec::Facade::PubM.init = 'B'",
    ] {
        let w = sess.what_if(&WhatIfRequest {
            default_ns: Some("App::Caller::Client".to_owned()),
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty(),
            "patch `{op}` on group-imported/facade machine must succeed: {:?}",
            w.variants[0].patch_errors
        );
    }
    for denied_op in [
        "set Fac::ScopedM.init = 'B'",
        "set App::Sec::Facade::ScopedM.init = 'B'",
    ] {
        let w = sess.what_if(&WhatIfRequest {
            default_ns: Some("App::Caller::Client".to_owned()),
            shared: vec![denied_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
            "patch `{denied_op}` on out-of-scope pub(parent) machine must fail E_UNKNOWN_ID: {:?}",
            w.variants[0].patch_errors
        );
    }

    // 2. High #2 & Medium #1: Conditional step arm guards (`when <cond> => ...`) and machine
    //    transition guards referencing private items or component-qualified hidden members
    //    must emit `E_VISIBILITY_VIOLATION` in E0.
    std::fs::write(
        dir.join("app/caller/guards.faro"),
        r"faro 0.1
namespace App::Caller::Guards
pub component bad_c {
  pub port ping() -> Unit effects [pure] atomic none
  pub machine LocalM (states: ['A', 'B'], init: 'A') {
    'A' -> 'B' via ping when App::Sec::Origin::svc.HiddenM.state == 'A'
  }
}
flow bad_cond_flow: exemplary for bad_c.ping {
  steps {
    s1: _ = bad_c.ping() -> when App::Sec::Origin::secret_fn(1) => ok() | when App::Sec::Facade::ScopedM.state == 'A' => ok() | else => ok()
  }
}
",
    )
    .expect("guards");
    let bad_cat = Catalog::load(&dir).expect("load bad");
    assert!(
        bad_cat.diagnostics.is_empty(),
        "guards fixture must parse cleanly: {:?}",
        bad_cat.diagnostics
    );
    let bad_exp = faro_engine::expand::expand_catalog(&bad_cat);
    let bad_res = faro_engine::check::e0_resolve::resolve_catalog(&bad_exp.catalog);
    let vis_count = bad_res
        .diagnostics
        .iter()
        .filter(|(p, d)| p.contains("guards") && d.code == "E_VISIBILITY_VIOLATION")
        .count();
    assert!(
        vis_count >= 3,
        "expected E_VISIBILITY_VIOLATION for transition guard component-qualified HiddenM, conditional step arm secret_fn, and inaccessible re-export ScopedM, got: {:?}",
        bad_res.diagnostics
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r16_regressions() {
    // 1. Low #1: 2-dot `.in = ...` must fail E_PARSE instead of falling back to TypeExpr.
    for bad_op in ["set svc.port.in = Int(0..10)", "set svc.port.in = foo"] {
        let parsed = faro_engine::syntax::opline::parse_line(bad_op);
        assert!(
            parsed.value.is_none() && parsed.diagnostics.iter().any(|d| d.code == "E_PARSE"),
            "2-dot `.in = ...` (`{bad_op}`) must fail E_PARSE, got {parsed:?}"
        );
    }

    // 2. High #1 (E0 + E3): Unresolved step jumps, enforces invariants, hold_locks lock/step,
    //    unsupported conditional `when` guards, and `> i8::MAX` counter deltas must NOT silently
    //    pass E0 or compile to Ok/no-op PROVED in E3.
    let dir = std::env::temp_dir().join(format!("faro_carbon_r16_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r16c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/sound.faro"),
        r#"faro 0.1
namespace App::Sound
assumptions {
  pub A_ok: "No crash."
}
internal lock real_lock (partition: id, reentrant: false, rank: 1)
pub component svc {
  pub machine BigDeltaM (partition: id, states: ['A', 'B'], init: 'A') {
    ghost counter cnt: Int(0..10) = 0
    t_big: 'A' -> 'B' via go delta(cnt: +200)
  }
  pub port go() -> Unit effects [pure] atomic none
  pub port bad_ext() -> Unit env [] effects [external(api)] atomic none {
    assumes: * - [A_ok]
  }
  internal port secret_p() -> Unit effects [pure] atomic none
}
flow bad_step_flow: exemplary for svc.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: _ = svc.go() -> s99_missing
  }
}
flow bad_enforces_flow: exemplary for svc.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [missing_inv, real_lock]
  steps {
    s1: _ = svc.go() -> ok()
  }
}
flow bad_lock_flow: exemplary for svc.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  hold_locks missing_lock from s1 to s99_missing
  steps {
    s1: _ = svc.go() -> ok()
  }
}
flow bad_when_flow: exemplary for svc.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: _ = svc.go() -> when BigDeltaM.cnt >= 1 => ok() | else => ok()
  }
}
"#,
    )
    .expect("sound");
    let sound_cat = Catalog::load(&dir).expect("load sound");
    assert!(
        sound_cat.diagnostics.is_empty(),
        "sound fixture must parse cleanly: {:?}",
        sound_cat.diagnostics
    );
    let sound_exp = faro_engine::expand::expand_catalog(&sound_cat);
    let sound_res = faro_engine::check::e0_resolve::resolve_catalog(&sound_exp.catalog);
    // Medium #1: `bad_ext` has `env []` with `assumes: []` -> must emit E_EXTERNAL_WITHOUT_ENV.
    assert!(
        sound_res
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_EXTERNAL_WITHOUT_ENV" && d.message.contains("bad_ext")),
        "external env [] with empty assumes must emit E_EXTERNAL_WITHOUT_ENV: {:?}",
        sound_res.diagnostics
    );
    // High #1 E0 checks: unresolved step, unresolved/non-invariant enforces, unresolved lock & step.
    for needle in [
        "unknown step `s99_missing`",
        "unknown invariant `missing_inv`",
        "not an invariant",
        "unknown lock `missing_lock`",
    ] {
        assert!(
            sound_res
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_UNRESOLVED_SYMBOL" && d.message.contains(needle)),
            "expected E_UNRESOLVED_SYMBOL containing `{needle}`, got: {:?}",
            sound_res.diagnostics
        );
    }
    // Medium #1: `resolve_port` must reject multi-dot `svc.bogus.secret_p`.
    let multi_dot_ref = faro_engine::syntax::ast::Ref {
        field_path: faro_engine::syntax::ast::FieldPath {
            path: faro_engine::syntax::ast::Path {
                segments: vec!["svc".to_owned()],
            },
            fields: vec!["bogus".to_owned(), "secret_p".to_owned()],
        },
        tag: None,
    };
    assert!(
        sound_res
            .resolve_port("App::Sound", &multi_dot_ref)
            .is_none(),
        "resolve_port must reject multi-dot refs like svc.bogus.secret_p"
    );

    // High #1 E3 defense-in-depth: each malformed flow must yield Unknown(...), never Proved.
    let sound_e3 = faro_engine::check::e3::prove_catalog(
        &sound_exp.catalog,
        &sound_res,
        faro_engine::check::e3::ProofOptions::default(),
    );
    for (fqn, expected_reason) in [
        ("App::Sound::bad_step_flow", "unresolved_step"),
        ("App::Sound::bad_enforces_flow", "unresolved_invariant"),
        ("App::Sound::bad_lock_flow", "unresolved_lock_span"),
        ("App::Sound::bad_when_flow", "unsupported_step_guard"),
    ] {
        let v = sound_e3
            .flow_verdicts
            .get(fqn)
            .unwrap_or_else(|| panic!("missing verdict for {fqn}"));
        assert!(
            matches!(&v.status, faro_engine::check::e3::VerdictStatus::Unknown(r) if r == expected_reason),
            "expected {fqn} -> Unknown({expected_reason}), got {:?}",
            v.status
        );
    }
    // Counter delta > i8::MAX (+200) must flag counter_range_cap when machine is driven.
    std::fs::write(
        dir.join("app/sound.faro"),
        r#"faro 0.1
namespace App::Sound
assumptions {
  pub A_ok: "No crash."
}
pub component svc {
  pub machine BigDeltaM (partition: id, states: ['A', 'B'], init: 'A') {
    ghost counter cnt: Int(0..10) = 0
    t_big: 'A' -> 'B' via go delta(cnt: +200)
  }
  pub port go() -> Unit effects [pure] atomic none
}
flow big_delta_flow: exemplary for svc.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: _ = svc.go() -> ok()
  }
}
"#,
    )
    .expect("big delta");
    let bd_cat = Catalog::load(&dir).expect("load bd");
    let bd_exp = faro_engine::expand::expand_catalog(&bd_cat);
    let bd_res = faro_engine::check::e0_resolve::resolve_catalog(&bd_exp.catalog);
    let bd_e3 = faro_engine::check::e3::prove_catalog(
        &bd_exp.catalog,
        &bd_res,
        faro_engine::check::e3::ProofOptions::default(),
    );
    let bd_v = bd_e3
        .flow_verdicts
        .get("App::Sound::big_delta_flow")
        .expect("bd verdict");
    assert!(
        matches!(&bd_v.status, faro_engine::check::e3::VerdictStatus::Unknown(r) if r == "counter_range_cap"),
        "counter delta +200 must yield Unknown(counter_range_cap), got {:?}",
        bd_v.status
    );

    // 3. High #2: Pessimistic defaults `unknown_on_err` and `crash_between_steps` in E3.
    let pdir = std::env::temp_dir().join(format!("faro_carbon_r16p_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pdir);
    std::fs::create_dir_all(pdir.join("app")).expect("mkdir");
    std::fs::write(
        pdir.join("faro.toml"),
        "[catalog]\nname = \"r16p-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        pdir.join("app/defs.faro"),
        r#"faro 0.1
namespace App::Defs
assumptions {
  pub A_db_rollback: "Cross-ns rollback assumption."
  pub A_other: "Unrelated assumption."
}
"#,
    )
    .expect("defs");
    std::fs::write(
        pdir.join("app/main.faro"),
        r#"faro 0.1
namespace App::Main
import App::Defs as Defs
assumptions {
  pub A_no_crash: "No crash."
}
internal invariant clean_at_quiescence by [svc] on quiescence: M.state == 'Clean'
pub component svc {
  internal machine M (partition: id, states: ['Clean', 'Dirty'], initial: 'Clean') {
    t_dirty: 'Clean' -> 'Dirty' via acquire
    t_clean: 'Dirty' -> 'Clean' via release
  }
  pub port acquire() -> Unit effects [pure] atomic none
  pub port release() -> Unit effects [pure] atomic none
}
flow crash_bypass_flow: exemplary for svc.acquire {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_no_crash), assumes: [Defs::A_other])
  enforces [clean_at_quiescence]
  steps {
    s1: _ = svc.acquire()
    s2: _ = svc.release() -> ok()
  }
}
"#,
    )
    .expect("main");
    let pcat = Catalog::load(&pdir).expect("load pcat");
    let pexp = faro_engine::expand::expand_catalog(&pcat);
    let pres = faro_engine::check::e0_resolve::resolve_catalog(&pexp.catalog);
    let pmodels = faro_engine::check::e3::model::compile_catalog_models(&pexp.catalog, &pres);
    assert!(
        pmodels[0].crash_between_steps,
        "omitting A_no_crash from flow assumes must keep crash_between_steps=true"
    );
    let pe3 = faro_engine::check::e3::prove_catalog(
        &pexp.catalog,
        &pres,
        faro_engine::check::e3::ProofOptions::default(),
    );
    let pv = pe3
        .flow_verdicts
        .get("App::Main::crash_bypass_flow")
        .expect("pv");
    assert_eq!(
        pv.status,
        faro_engine::check::e3::VerdictStatus::Violated,
        "omitting A_no_crash from flow assumes must enable crash_between_steps and violate clean_at_quiescence: {pv:?}"
    );
    // Also verify `known_rollback(assumes: [])` stays unknown_on_err (violates conservation on DbErr),
    // while cross-ns `known_rollback(assumes: Defs::A_db_rollback)` is honored when wired.
    std::fs::write(
        pdir.join("app/main.faro"),
        r#"faro 0.1
namespace App::Main
import App::Defs as Defs
assumptions {
  pub A_no_crash: "No crash."
}
internal datastore empty_db: relational(commit_outcome: known_rollback(assumes: []))
internal datastore xns_db: relational(commit_outcome: known_rollback(assumes: Defs::A_db_rollback))
internal invariant stayed_clean by [svc] always: M.state == 'Clean'
pub component svc {
  internal machine M (partition: id, states: ['Clean', 'Dirty'], initial: 'Clean') {
    t_empty: 'Clean' -> 'Dirty' via write_empty
    t_xns: 'Clean' -> 'Dirty' via write_xns
  }
  pub port write_empty() -> Unit env ['DbErr'] effects [pure] atomic db_txn(empty_db)
  pub port write_xns() -> Unit env ['DbErr'] effects [pure] atomic db_txn(xns_db)
}
flow empty_db_flow: exemplary for svc.write_empty {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_no_crash), assumes: [A_no_crash, Defs::A_db_rollback])
  enforces [stayed_clean]
  steps {
    s1: _ = svc.write_empty() ?env['DbErr'] -> ok()
  }
}
flow xns_db_flow: exemplary for svc.write_xns {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_no_crash), assumes: [A_no_crash, Defs::A_db_rollback])
  enforces [stayed_clean]
  steps {
    s1: _ = svc.write_xns() ?env['DbErr'] -> ok()
  }
}
"#,
    )
    .expect("db test");
    let db_cat = Catalog::load(&pdir).expect("load db");
    let db_exp = faro_engine::expand::expand_catalog(&db_cat);
    let db_res = faro_engine::check::e0_resolve::resolve_catalog(&db_exp.catalog);
    let db_models = faro_engine::check::e3::model::compile_catalog_models(&db_exp.catalog, &db_res);
    let empty_m = db_models
        .iter()
        .find(|m| m.flow_fqn == "App::Main::empty_db_flow")
        .expect("empty_m");
    let xns_m = db_models
        .iter()
        .find(|m| m.flow_fqn == "App::Main::xns_db_flow")
        .expect("xns_m");
    let empty_port = empty_m
        .ports
        .iter()
        .find(|p| p.name == "write_empty")
        .expect("write_empty");
    let xns_port = xns_m
        .ports
        .iter()
        .find(|p| p.name == "write_xns")
        .expect("write_xns");
    assert_eq!(
        empty_port.commit_outcome,
        faro_engine::check::e3::model::CommitOutcome::UnknownOnErr,
        "known_rollback(assumes: []) must stay pessimistic UnknownOnErr"
    );
    assert_eq!(
        xns_port.commit_outcome,
        faro_engine::check::e3::model::CommitOutcome::KnownRollback,
        "cross-ns known_rollback(assumes: Defs::A_db_rollback) must honor KnownRollback when wired"
    );

    // 4. High #3 + Medium #2: Qualified paths traversing `NamespaceAlias` re-exports across
    //    E0 / slice / patch / what_if, private-alias E_VISIBILITY_VIOLATION, and `del` E_DANGLING
    //    for component/port referenced in TopEntryKind::Macro.
    let ndir = std::env::temp_dir().join(format!("faro_carbon_r16n_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&ndir);
    std::fs::create_dir_all(ndir.join("app/sec")).expect("mkdir");
    std::fs::create_dir_all(ndir.join("app/ext")).expect("mkdir");
    std::fs::write(
        ndir.join("faro.toml"),
        "[catalog]\nname = \"r16n-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        ndir.join("app/sec/leaf.faro"),
        r#"faro 0.1
namespace App::Sec::Leaf
assumptions {
  pub A_leaf: "Leaf assumption."
}
pub component leaf_svc {
  pub machine PubM (states: ['A', 'B'], init: 'A') {
    'A' -> 'B' via ping
  }
  pub port ping() -> Unit effects [pure] atomic none
}
"#,
    )
    .expect("leaf");
    std::fs::write(
        ndir.join("app/sec/secret.faro"),
        r"faro 0.1
namespace App::Sec::Secret
pub type SecretT = Int(1..10)
",
    )
    .expect("secret");
    std::fs::write(
        ndir.join("app/sec/facade.faro"),
        r"faro 0.1
namespace App::Sec::Facade
pub import App::Sec::Leaf as Leaf
import App::Sec::Secret as PrivSecret
use std::bus::message
pub type EvPayload = { id: Int(1..10) }
pub message! Evt (payload: EvPayload, dlq: Leaf::leaf_svc.ping, delivery: at_least_once, assumes: [Leaf::A_leaf])
",
    )
    .expect("facade");
    std::fs::write(
        ndir.join("app/ext/caller.faro"),
        r"faro 0.1
namespace App::Ext::Caller
import App::Sec::Facade as Fac
pub type LeakViaPrivAlias = App::Sec::Facade::PrivSecret::SecretT
pub component caller_c {
  pub port go() -> Unit effects [pure] atomic none {
    assumes: [App::Sec::Facade::Leaf::A_leaf]
  }
}
flow call_through_alias: exemplary for caller_c.go {
  concurrency(partition_key: id, max_actors: 1, assumes: [Fac::Leaf::A_leaf])
  steps {
    s1: _ = App::Sec::Facade::Leaf::leaf_svc.ping() -> ok()
  }
}
",
    )
    .expect("caller");
    let ncat = Catalog::load(&ndir).expect("load ndir");
    assert!(
        ncat.diagnostics.is_empty(),
        "r16n fixture must parse cleanly: {:?}",
        ncat.diagnostics
    );
    let nexp = faro_engine::expand::expand_catalog(&ncat);
    let nres = faro_engine::check::e0_resolve::resolve_catalog(&nexp.catalog);
    // Private NamespaceAlias traversal emits E_VISIBILITY_VIOLATION, while public alias traversal passes E0!
    assert!(
        nres.diagnostics
            .iter()
            .any(|(p, d)| p.contains("caller") && d.code == "E_VISIBILITY_VIOLATION"),
        "traversing private NamespaceAlias `App::Sec::Facade::PrivSecret::SecretT` must emit E_VISIBILITY_VIOLATION: {:?}",
        nres.diagnostics
    );
    assert!(
        !nres
            .diagnostics
            .iter()
            .any(|(p, d)| p.contains("caller") && d.code == "E_UNRESOLVED_SYMBOL"),
        "public NamespaceAlias traversal `App::Sec::Facade::Leaf::leaf_svc.ping` must resolve cleanly: {:?}",
        nres.diagnostics
    );

    let mut nsess = WorkbenchSession::new(ncat);
    for target in [
        "App::Sec::Facade::Leaf::leaf_svc.ping",
        "Fac::Leaf::leaf_svc.ping",
        "App::Sec::Facade::Leaf::PubM",
    ] {
        let s = nsess.slice(&SliceRequest {
            targets: vec![target.to_owned()],
            default_ns: Some("App::Ext::Caller".to_owned()),
            ..SliceRequest::default()
        });
        assert!(
            s.errors.is_empty() && !s.nodes.is_empty(),
            "slice through NamespaceAlias `{target}` must resolve: errors={:?}",
            s.errors
        );
    }
    let priv_slice = nsess.slice(&SliceRequest {
        targets: vec!["App::Sec::Facade::PrivSecret::SecretT".to_owned()],
        default_ns: Some("App::Ext::Caller".to_owned()),
        ..SliceRequest::default()
    });
    assert!(
        priv_slice.errors.iter().any(|e| e.code == "E_UNKNOWN_ID"),
        "private NamespaceAlias slice must fail E_UNKNOWN_ID: {:?}",
        priv_slice.errors
    );
    for op in [
        "set App::Sec::Facade::Leaf::PubM.init = 'B'",
        "set Fac::Leaf::PubM.init = 'B'",
    ] {
        let w = nsess.what_if(&WhatIfRequest {
            default_ns: Some("App::Ext::Caller".to_owned()),
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty(),
            "patch through NamespaceAlias `{op}` must succeed: {:?}",
            w.variants[0].patch_errors
        );
    }
    for asm_target in ["App::Sec::Facade::Leaf::A_leaf", "Fac::Leaf::A_leaf"] {
        let w = nsess.what_if(&WhatIfRequest {
            default_ns: Some("App::Ext::Caller".to_owned()),
            assume_lift: vec![asm_target.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty(),
            "what_if assume_lift through NamespaceAlias `{asm_target}` must resolve: {:?}",
            w.variants[0].patch_errors
        );
    }
    // Medium #2: Deleting `leaf_svc` or `leaf_svc.ping` referenced in `TopEntryKind::Macro`
    // (`Evt (dlq: Leaf::leaf_svc.ping)`) must report `E_DANGLING` citing `App::Sec::Facade::Evt`.
    for del_op in [
        "del App::Sec::Leaf::leaf_svc.ping",
        "del App::Sec::Leaf::leaf_svc",
    ] {
        let w = nsess.what_if(&WhatIfRequest {
            shared: vec![del_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING" && e.message.contains("App::Sec::Facade::Evt")),
            "`{del_op}` must report E_DANGLING referencing App::Sec::Facade::Evt: {:?}",
            w.variants[0].patch_errors
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&pdir);
    let _ = std::fs::remove_dir_all(&ndir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r17_regressions() {
    // 1. High #1 + High #3: Phantom alias assumption (`Defs::A_nonexistent`), non-Assumption
    //    symbol (`Defs::not_an_asm`), and malformed `source` (`slots:`/`dispatch:` unresolved).
    let dir = std::env::temp_dir().join(format!("faro_neon_r17_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r17n-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/defs.faro"),
        r"faro 0.1
namespace App::Defs
pub component not_an_asm {
  pub port noop() -> Unit effects [pure] atomic none
}
",
    )
    .expect("defs");
    std::fs::write(
        dir.join("app/main.faro"),
        r"faro 0.1
namespace App::Main
import App::Defs as Defs
internal datastore ghost_db: relational(commit_outcome: known_rollback(assumes: Defs::A_nonexistent))
internal datastore badkind_db: relational(commit_outcome: known_rollback(assumes: Defs::not_an_asm))
pub component worker {
  pub port handle() -> Unit env ['DbErr'] effects [pure] atomic db_txn(ghost_db)
  pub port handle2() -> Unit env ['DbErr'] effects [pure] atomic db_txn(badkind_db)
}
pub source broken_src (
  invokes: worker.handle,
  slots: MissingMachine,
  dispatch: MissingComp.consume,
  max_events: 1
)
flow ghost_flow: exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: Defs::A_nonexistent), assumes: [Defs::A_nonexistent, Defs::not_an_asm])
  steps {
    s1: _ = worker.handle() -> ok() ?env['DbErr']
  }
}
flow badkind_flow: exemplary for worker.handle2 {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: Defs::not_an_asm), assumes: [Defs::not_an_asm])
  steps {
    s1: _ = worker.handle2() -> ok() ?env['DbErr']
  }
}
",
    )
    .expect("main");
    let cat = Catalog::load(&dir).expect("load");
    assert!(cat.diagnostics.is_empty(), "parse: {:?}", cat.diagnostics);
    let exp = faro_engine::expand::expand_catalog(&cat);
    let res = faro_engine::check::e0_resolve::resolve_catalog(&exp.catalog);
    // High #1: `lookup_item` must NOT fabricate Found for `Defs::A_nonexistent`.
    let phantom_path = faro_engine::syntax::ast::Path {
        segments: vec!["Defs".to_owned(), "A_nonexistent".to_owned()],
    };
    assert!(
        res.resolve_item("App::Main", &phantom_path).is_none(),
        "nonexistent alias-qualified symbol Defs::A_nonexistent must not resolve"
    );
    // High #3: E0 must report E_UNRESOLVED_SYMBOL for `slots: MissingMachine` and `dispatch: MissingComp.consume`.
    for needle in ["MissingMachine", "MissingComp.consume"] {
        assert!(
            res.diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_UNRESOLVED_SYMBOL" && d.message.contains(needle)),
            "expected E_UNRESOLVED_SYMBOL for `{needle}`, got {:?}",
            res.diagnostics
        );
    }
    // High #1 + #3 in E3: pessimistic defaults stay enabled (`crash_between_steps=true`, `UnknownOnErr`),
    // and `ghost_flow` bound to `broken_src` yields `Unknown("unresolved_source")`.
    let models = faro_engine::check::e3::model::compile_catalog_models(&exp.catalog, &res);
    let gm = models
        .iter()
        .find(|m| m.flow_fqn == "App::Main::ghost_flow")
        .expect("gm");
    let bm = models
        .iter()
        .find(|m| m.flow_fqn == "App::Main::badkind_flow")
        .expect("bm");
    assert!(
        gm.crash_between_steps && bm.crash_between_steps,
        "phantom or non-Assumption symbol must NOT disable crash_between_steps"
    );
    assert_eq!(
        gm.ports
            .iter()
            .find(|p| p.name == "handle")
            .expect("h")
            .commit_outcome,
        faro_engine::check::e3::model::CommitOutcome::UnknownOnErr,
        "phantom assumption must keep datastore UnknownOnErr"
    );
    assert_eq!(
        bm.ports
            .iter()
            .find(|p| p.name == "handle2")
            .expect("h2")
            .commit_outcome,
        faro_engine::check::e3::model::CommitOutcome::UnknownOnErr,
        "non-Assumption symbol must keep datastore UnknownOnErr"
    );
    assert_eq!(
        gm.unsupported_reason.as_deref(),
        Some("unresolved_source"),
        "malformed source bound to ghost_flow must yield Unknown(unresolved_source)"
    );

    // 2. High #2 + Medium #1 + Medium #2: Chained NamespaceAlias hop visibility in E0,
    //    `TopEntryKind::Macro` attr `E_DANGLING` across kinds, and self-ns private import in slice/patch.
    let cdir = std::env::temp_dir().join(format!("faro_neon_r17c_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cdir);
    std::fs::create_dir_all(cdir.join("app")).expect("mkdir");
    std::fs::create_dir_all(cdir.join("other")).expect("mkdir");
    std::fs::write(
        cdir.join("faro.toml"),
        "[catalog]\nname = \"r17c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        cdir.join("app/target.faro"),
        r"faro 0.1
namespace App::Target
pub type EvPayload = { id: Int(1..10) }
pub lock ev_lock (partition: id, reentrant: false, rank: 1)
pub component svc {
  pub port p() -> Unit effects [pure] atomic none
}
",
    )
    .expect("target");
    std::fs::write(
        cdir.join("app/mid.faro"),
        r"faro 0.1
namespace App::Mid
pub(parent) import App::Target as T
",
    )
    .expect("mid");
    std::fs::write(
        cdir.join("other/facade.faro"),
        r"faro 0.1
namespace Other::Facade
pub import App::Mid as M
",
    )
    .expect("facade");
    std::fs::write(
        cdir.join("app/facade.faro"),
        r"faro 0.1
namespace App::Facade
pub import App::Caller as C
",
    )
    .expect("app facade");
    std::fs::write(
        cdir.join("app/caller.faro"),
        r#"faro 0.1
namespace App::Caller
import App::Target as T
import App::Target::{svc, EvPayload, ev_lock}
use std::bus::message
assumptions {
  pub A_ok: "ok"
}
pub message! Evt (payload: EvPayload, lock_ref: ev_lock, delivery: at_least_once, assumes: [A_ok])
pub component c {
  pub port go() -> Unit effects [pure] atomic none
}
flow bad_hop_1: exemplary for c.go {
  concurrency(partition_key: id, max_actors: 1, assumes: [A_ok])
  steps {
    s1: _ = Other::Facade::M::T::svc.p() -> ok()
  }
}
flow bad_hop_2: exemplary for c.go {
  concurrency(partition_key: id, max_actors: 1, assumes: [A_ok])
  steps {
    s1: _ = App::Facade::C::T::svc.p() -> ok()
  }
}
"#,
    )
    .expect("caller");
    let chain_cat = Catalog::load(&cdir).expect("load cdir");
    assert!(
        chain_cat.diagnostics.is_empty(),
        "parse c: {:?}",
        chain_cat.diagnostics
    );
    let cexp = faro_engine::expand::expand_catalog(&chain_cat);
    let cres = faro_engine::check::e0_resolve::resolve_catalog(&cexp.catalog);
    let hop_vis_count = cres
        .diagnostics
        .iter()
        .filter(|(p, d)| p.contains("caller") && d.code == "E_VISIBILITY_VIOLATION")
        .count();
    assert!(
        hop_vis_count >= 2,
        "both chained NamespaceAlias bypasses (Other::Facade::M::T and App::Facade::C::T) must emit E_VISIBILITY_VIOLATION: {:?}",
        cres.diagnostics
    );

    let mut csess = WorkbenchSession::new(chain_cat);
    // Medium #2: Self-namespace qualified paths to local private imports under `default_ns = Some("App::Caller")`.
    for target in ["App::Caller::svc", "App::Caller::svc.p", "App::Caller::T"] {
        let s = csess.slice(&SliceRequest {
            targets: vec![target.to_owned()],
            default_ns: Some("App::Caller".to_owned()),
            ..SliceRequest::default()
        });
        assert!(
            s.errors.is_empty() && !s.nodes.is_empty(),
            "self-namespace private import slice `{target}` must succeed: errors={:?}",
            s.errors
        );
    }
    let w_self = csess.what_if(&WhatIfRequest {
        default_ns: Some("App::Caller".to_owned()),
        shared: vec!["set App::Caller::svc.p.description = \"updated\"".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        w_self.variants[0].patch_errors.is_empty(),
        "self-namespace private import patch `App::Caller::svc.p` must succeed: {:?}",
        w_self.variants[0].patch_errors
    );

    // Medium #1: `del` on type/lock referenced in `TopEntryKind::Macro` `attrs` must emit `E_DANGLING`.
    for del_op in ["del App::Target::EvPayload", "del App::Target::ev_lock"] {
        let w = csess.what_if(&WhatIfRequest {
            shared: vec![del_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING" && e.message.contains("App::Caller::Evt")),
            "`{del_op}` must report E_DANGLING citing App::Caller::Evt: {:?}",
            w.variants[0].patch_errors
        );
    }

    // 3. Low #1: Compact `E_BUDGET` line fallback must emit exact `tok == estimate_tokens(rendered)`.
    let bdir = std::env::temp_dir().join(format!("faro_neon_r17b_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bdir);
    std::fs::create_dir_all(bdir.join("app")).expect("mkdir");
    let long_dom = "x".repeat(400);
    std::fs::write(
        bdir.join("faro.toml"),
        format!("[catalog]\nname = \"{long_dom}\"\nversion = \"0.1\"\nroot = \".\"\n"),
    )
    .expect("toml");
    std::fs::write(
        bdir.join("app/main.faro"),
        "faro 0.1\nnamespace App::Main\npub component c { pub port p() -> Unit effects [pure] atomic none }\n",
    )
    .expect("main");
    let mut bsess = WorkbenchSession::new(Catalog::load(&bdir).expect("load bdir"));
    let budget_resp = bsess.what_if(&WhatIfRequest {
        max_tokens: 80,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    let est = faro_engine::query::estimate_tokens(&budget_resp.rendered);
    assert!(
        budget_resp.rendered.contains(&format!("tok={est}/80")),
        "compact E_BUDGET fallback must report accurate tok={est}/80, got: {:?}",
        budget_resp.rendered
    );

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&cdir);
    let _ = std::fs::remove_dir_all(&bdir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r17_regressions() {
    let dir = std::env::temp_dir().join(format!("faro_carbon_r17_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r17c-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");

    // 1. High #1: `discharges_on_fail` clears linear obligation on fail, and `atomic lock(L)`
    //    without redundant `effects [acquires(L), releases(L)]` triggers `E_SELF_DEADLOCK` inside `hold_locks L`.
    std::fs::write(
        dir.join("app/h1.faro"),
        r#"faro 0.1
namespace App::H1
use std::props::no_active_obligations
assumptions {
  pub A_ok: "ok"
}
internal lock row_lock (partition: id, reentrant: false, rank: 1)
internal obligation HoldObl (scope: actor_local)
internal invariant no_leaks by [svc] on terminal_exit = no_active_obligations([HoldObl])
pub component svc {
  pub port acquire() -> Unit effects [pure] atomic none {
    creates_on_ok: [HoldObl]
  }
  pub port step_fail_clears() -> Unit fails ['Abort'] effects [pure] atomic none {
    discharges_on_ok: [HoldObl]
    discharges_on_fail: { 'Abort' => [HoldObl] }
  }
  pub port locked_atomic() -> Unit effects [pure] atomic lock(row_lock)
  pub port entry() -> Unit fails ['Abort'] effects [pure] atomic none
}
flow discharge_fail_flow: exemplary for svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [no_leaks]
  steps {
    s1: _ = svc.acquire()
    s2: _ = svc.step_fail_clears() -> ok() ?fail['Abort']
  }
}
flow atomic_lock_deadlock_flow: exemplary for svc.locked_atomic {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  hold_locks row_lock from s1 to s1
  steps {
    s1: _ = svc.locked_atomic() -> ok()
  }
}
"#,
    )
    .expect("h1");
    let h1_cat = Catalog::load(&dir).expect("load h1");
    assert!(
        h1_cat.diagnostics.is_empty(),
        "parse h1: {:?}",
        h1_cat.diagnostics
    );
    let h1_exp = faro_engine::expand::expand_catalog(&h1_cat);
    let h1_res = faro_engine::check::e0_resolve::resolve_catalog(&h1_exp.catalog);
    let h1_e3 = faro_engine::check::e3::prove_catalog(
        &h1_exp.catalog,
        &h1_res,
        faro_engine::check::e3::ProofOptions::default(),
    );
    assert_eq!(
        h1_e3
            .flow_verdicts
            .get("App::H1::discharge_fail_flow")
            .expect("df")
            .status,
        faro_engine::check::e3::VerdictStatus::Proved,
        "discharges_on_fail must clear HoldObl on 'Abort' so flow proves cleanly: {:?}",
        h1_e3.flow_verdicts.get("App::H1::discharge_fail_flow")
    );
    let dl = h1_e3
        .flow_verdicts
        .get("App::H1::atomic_lock_deadlock_flow")
        .expect("dl");
    assert!(
        dl.status == faro_engine::check::e3::VerdictStatus::Violated
            && dl
                .counterexamples
                .iter()
                .any(|c| c.code == "E_SELF_DEADLOCK"),
        "atomic lock(row_lock) inside hold_locks row_lock must catch E_SELF_DEADLOCK: {dl:?}"
    );

    // 2. High #2 + Low #1: Unresolved obligation, lock, transition state tag, qualified `via`
    //    (must NOT hijack enclosing component port!), and pure constant-false predicates (`1 == 2`, `'A' in ['B']`).
    let _ = std::fs::remove_file(dir.join("app/h1.faro"));
    std::fs::write(
        dir.join("app/h2.faro"),
        r#"faro 0.1
namespace App::H2
assumptions {
  pub A_ok: "ok"
}
internal invariant const_false by [svc] always: 1 == 2
internal invariant const_list_false by [svc] always: 'A' in ['B']
internal invariant const_true by [svc] always: 1 == 1
pub component svc {
  pub port bad_obl() -> Unit effects [pure] atomic none {
    creates_on_ok: [MissingObl]
  }
  pub port bad_lock() -> Unit effects [pure] atomic lock(MissingLock)
  pub port ok_p() -> Unit effects [pure] atomic none
}
pub component bad_state_c {
  pub machine BadStateM (partition: id, states: ['A', 'B'], initial: 'A') {
    t_bad: 'A' -> 'TypoState' via go
  }
  pub port go() -> Unit effects [pure] atomic none
}
pub component bad_via_c {
  pub machine BadViaM (partition: id, states: ['A', 'B'], initial: 'A') {
    t_hijack: 'A' -> 'B' via MissingComp.go
  }
  pub port go() -> Unit effects [pure] atomic none
}
flow f_obl: exemplary for svc.bad_obl {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: _ = svc.bad_obl() -> ok() }
}
flow f_lock: exemplary for svc.bad_lock {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: _ = svc.bad_lock() -> ok() }
}
flow f_state: exemplary for bad_state_c.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: _ = bad_state_c.go() -> ok() }
}
flow f_via: exemplary for bad_via_c.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: _ = bad_via_c.go() -> ok() }
}
flow f_const_false: exemplary for svc.ok_p {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [const_false]
  steps { s1: _ = svc.ok_p() -> ok() }
}
flow f_const_list_false: exemplary for svc.ok_p {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [const_list_false]
  steps { s1: _ = svc.ok_p() -> ok() }
}
flow f_const_true: exemplary for svc.ok_p {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [const_true]
  steps { s1: _ = svc.ok_p() -> ok() }
}
"#,
    )
    .expect("h2");
    let h2_cat = Catalog::load(&dir).expect("load h2");
    assert!(
        h2_cat.diagnostics.is_empty(),
        "parse h2: {:?}",
        h2_cat.diagnostics
    );
    let h2_exp = faro_engine::expand::expand_catalog(&h2_cat);
    let h2_res = faro_engine::check::e0_resolve::resolve_catalog(&h2_exp.catalog);
    for needle in ["MissingObl", "MissingLock", "'TypoState'", "MissingComp.go"] {
        assert!(
            h2_res
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_UNRESOLVED_SYMBOL" && d.message.contains(needle)),
            "expected E_UNRESOLVED_SYMBOL mentioning `{needle}`, got: {:?}",
            h2_res.diagnostics
        );
    }
    let h2_e3 = faro_engine::check::e3::prove_catalog(
        &h2_exp.catalog,
        &h2_res,
        faro_engine::check::e3::ProofOptions::default(),
    );
    for (fqn, reason) in [
        ("App::H2::f_obl", "unresolved_obligation"),
        ("App::H2::f_lock", "unresolved_lock"),
        ("App::H2::f_state", "unresolved_state_tag"),
        ("App::H2::f_via", "unresolved_port"),
    ] {
        let v = h2_e3.flow_verdicts.get(fqn).expect("v");
        assert!(
            matches!(&v.status, faro_engine::check::e3::VerdictStatus::Unknown(r) if r == reason),
            "expected {fqn} -> Unknown({reason}), got {:?}",
            v.status
        );
    }
    assert_eq!(
        h2_e3
            .flow_verdicts
            .get("App::H2::f_const_false")
            .expect("cf")
            .status,
        faro_engine::check::e3::VerdictStatus::Violated,
        "1 == 2 must compile to SigmaPred::False (Violated)"
    );
    assert_eq!(
        h2_e3
            .flow_verdicts
            .get("App::H2::f_const_list_false")
            .expect("clf")
            .status,
        faro_engine::check::e3::VerdictStatus::Violated,
        "'A' in ['B'] must compile to SigmaPred::False (Violated)"
    );
    assert_eq!(
        h2_e3
            .flow_verdicts
            .get("App::H2::f_const_true")
            .expect("ct")
            .status,
        faro_engine::check::e3::VerdictStatus::Proved,
        "1 == 1 must stay SigmaPred::True (Proved)"
    );

    // 3. High #3 + Medium #1: Component-qualified machine refs (`svc.M.state`, `svc.M.cnt`),
    //    bogus middle field rejection (`M.bogus.state`), E3/E0 visibility enforcement on foreign
    //    internal assumptions & spec_fns, and `patch` `E_DANGLING` on TopEntryKind::Macro for
    //    machine / invariant / flow / assumption.
    let _ = std::fs::remove_file(dir.join("app/h2.faro"));
    std::fs::write(
        dir.join("app/priv.faro"),
        r#"faro 0.1
namespace App::Priv
assumptions {
  internal A_secret: "private assumption"
}
internal spec fn secret_pred(x: Int(0..10)) -> Bool
"#,
    )
    .expect("priv");
    std::fs::write(
        dir.join("app/h3.faro"),
        r#"faro 0.1
namespace App::H3
use std::bus::message
assumptions {
  pub A_ok: "ok"
}
internal datastore bad_vis_db: relational(commit_outcome: known_rollback(assumes: App::Priv::A_secret))
internal invariant comp_qual_ok by [svc] always: svc.M.state == 'A' || svc.M.cnt >= 1
internal invariant bogus_mid by [svc] always: M.bogus.state == 'A'
internal invariant priv_spec_inv by [svc] always: App::Priv::secret_pred(1)
pub type EvPayload = { id: Int(1..10) }
pub component svc {
  pub machine M (partition: id, states: ['A', 'B'], initial: 'A') {
    ghost counter cnt: Int(0..5) = 0
    t_go: 'A' -> 'B' via go delta(cnt: +1)
  }
  pub port go() -> Unit env ['DbErr'] effects [pure] atomic db_txn(bad_vis_db)
  pub port bad_ext() -> Unit env [] effects [external(api)] atomic none {
    assumes: [App::Priv::A_secret]
  }
}
flow comp_qual_flow: exemplary for svc.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [comp_qual_ok]
  steps { s1: _ = svc.go() -> ok() ?env['DbErr'] }
}
flow priv_asm_flow: exemplary for svc.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: App::Priv::A_secret), assumes: [App::Priv::A_secret])
  steps { s1: _ = svc.go() -> ok() ?env['DbErr'] }
}
flow bogus_mid_flow: exemplary for svc.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [bogus_mid]
  steps { s1: _ = svc.go() -> ok() ?env['DbErr'] }
}
flow priv_spec_flow: exemplary for svc.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [priv_spec_inv]
  steps { s1: _ = svc.go() -> ok() ?env['DbErr'] }
}
pub message! Evt (
  payload: EvPayload,
  delivery: at_least_once,
  assumes: [A_ok],
  mach_ref: M,
  inv_ref: comp_qual_ok,
  flow_ref: comp_qual_flow
) {
  extra_asm = A_ok
}
"#,
    )
    .expect("h3");
    let h3_cat = Catalog::load(&dir).expect("load h3");
    assert!(
        h3_cat.diagnostics.is_empty(),
        "parse h3: {:?}",
        h3_cat.diagnostics
    );
    let h3_exp = faro_engine::expand::expand_catalog(&h3_cat);
    let h3_res = faro_engine::check::e0_resolve::resolve_catalog(&h3_exp.catalog);
    // E0: foreign private assumption must NOT suppress E_EXTERNAL_WITHOUT_ENV on `bad_ext`.
    assert!(
        h3_res
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_EXTERNAL_WITHOUT_ENV" && d.message.contains("bad_ext")),
        "inaccessible foreign assumption must not satisfy E_EXTERNAL_WITHOUT_ENV: {:?}",
        h3_res.diagnostics
    );
    let h3_models = faro_engine::check::e3::model::compile_catalog_models(&h3_exp.catalog, &h3_res);
    let pm = h3_models
        .iter()
        .find(|m| m.flow_fqn == "App::H3::priv_asm_flow")
        .expect("pm");
    assert!(
        pm.crash_between_steps,
        "foreign internal assumption must NOT disable crash_between_steps"
    );
    assert_eq!(
        pm.ports
            .iter()
            .find(|p| p.name == "go")
            .expect("go")
            .commit_outcome,
        faro_engine::check::e3::model::CommitOutcome::UnknownOnErr,
        "foreign internal assumption must NOT disable datastore UnknownOnErr"
    );
    let h3_e3 = faro_engine::check::e3::prove_catalog(
        &h3_exp.catalog,
        &h3_res,
        faro_engine::check::e3::ProofOptions::default(),
    );
    assert_eq!(
        h3_e3
            .flow_verdicts
            .get("App::H3::comp_qual_flow")
            .expect("cq")
            .status,
        faro_engine::check::e3::VerdictStatus::Proved,
        "component-qualified svc.M.state and svc.M.cnt must prove cleanly: {:?}",
        h3_e3.flow_verdicts.get("App::H3::comp_qual_flow")
    );
    for fqn in ["App::H3::bogus_mid_flow", "App::H3::priv_spec_flow"] {
        let v = h3_e3.flow_verdicts.get(fqn).expect("v");
        assert!(
            matches!(&v.status, faro_engine::check::e3::VerdictStatus::Unknown(r) if r == "unsupported_predicate"),
            "{fqn} must yield Unknown(unsupported_predicate), got {:?}",
            v.status
        );
    }

    // Medium #1: `del` on machine, invariant, flow, or assumption referenced in `TopEntryKind::Macro`
    // must report `E_DANGLING` citing `App::H3::Evt`.
    let mut h3_sess = WorkbenchSession::new(h3_cat);
    for del_op in [
        "del App::H3::M",
        "del App::H3::comp_qual_ok",
        "del App::H3::comp_qual_flow",
        "del App::H3::A_ok",
    ] {
        let w = h3_sess.what_if(&WhatIfRequest {
            shared: vec![del_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING" && e.message.contains("App::H3::Evt")),
            "`{del_op}` must emit E_DANGLING referencing App::H3::Evt: {:?}",
            w.variants[0].patch_errors
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r18_regressions() {
    // 1. High #1: E3 `resolve_machine` and `resolve_obligation` must NOT resolve a child
    //    namespace's internal machine/obligation via raw `{ns}::{joined}` from parent `App`.
    let dir = std::env::temp_dir().join(format!("faro_neon_r18_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("mkdir");
    std::fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"r18n-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        dir.join("app/secret.faro"),
        r"faro 0.1
namespace App::Secret
internal obligation HiddenObl (scope: actor_local)
internal component secret_c {
  internal machine HiddenM (partition: id, states: ['Init', 'Done'], initial: 'Init') {
    t_go: 'Init' -> 'Done' via noop
  }
  internal port noop() -> Unit effects [pure] atomic none
}
",
    )
    .expect("secret");
    std::fs::write(
        dir.join("app/mod.faro"),
        r#"faro 0.1
namespace App
assumptions {
  pub A_ok: "ok"
}
internal invariant sneak_m by [parent_c] always: Secret::HiddenM.state == 'Init'
pub component parent_c {
  pub port p() -> Unit effects [pure] atomic none
  pub port sneak_obl() -> Unit effects [pure] atomic none {
    creates_on_ok: [Secret::HiddenObl]
  }
}
flow f_mach: exemplary for parent_c.p {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [sneak_m]
  steps { s1: _ = parent_c.p() -> ok() }
}
flow f_obl: exemplary for parent_c.sneak_obl {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: _ = parent_c.sneak_obl() -> ok() }
}
"#,
    )
    .expect("mod");
    let cat = Catalog::load(&dir).expect("load");
    assert!(cat.diagnostics.is_empty(), "parse: {:?}", cat.diagnostics);
    let exp = faro_engine::expand::expand_catalog(&cat);
    let res = faro_engine::check::e0_resolve::resolve_catalog(&exp.catalog);
    let e3 = faro_engine::check::e3::prove_catalog(
        &exp.catalog,
        &res,
        faro_engine::check::e3::ProofOptions::default(),
    );
    assert!(
        matches!(
            &e3.flow_verdicts.get("App::f_mach").expect("fm").status,
            faro_engine::check::e3::VerdictStatus::Unknown(r) if r == "unsupported_predicate"
        ),
        "parent ns referencing Secret::HiddenM without visibility must yield Unknown(unsupported_predicate), got {:?}",
        e3.flow_verdicts.get("App::f_mach")
    );
    assert!(
        matches!(
            &e3.flow_verdicts.get("App::f_obl").expect("fo").status,
            faro_engine::check::e3::VerdictStatus::Unknown(r) if r == "unresolved_obligation"
        ),
        "parent ns referencing Secret::HiddenObl without visibility must yield Unknown(unresolved_obligation), got {:?}",
        e3.flow_verdicts.get("App::f_obl")
    );

    // 2. High #2: `patch` `E_DANGLING` for component-qualified `svc.M`, `svc.M.state`, `svc.M.cnt`.
    let qdir = std::env::temp_dir().join(format!("faro_neon_r18q_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&qdir);
    std::fs::create_dir_all(qdir.join("app")).expect("mkdir");
    std::fs::write(
        qdir.join("faro.toml"),
        "[catalog]\nname = \"r18q-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        qdir.join("app/qual.faro"),
        r"faro 0.1
namespace App::Qual
pub component svc {
  pub machine M (partition: id, states: ['A', 'B'], initial: 'A') {
    ghost counter cnt: Int(0..5) = 0
    t_go: 'A' -> 'B' via go delta(cnt: +1)
  }
  pub port go() -> Unit effects [pure] atomic none
}
pub component other {
  pub port run() -> Unit effects [pure] atomic none
}
internal invariant inv_qual by [other] always: svc.M.state == 'A' || svc.M.cnt >= 0
pub source src_qual (invokes: other.run, slots: svc.M, max_events: 1)
",
    )
    .expect("qual");
    let qual_cat = Catalog::load(&qdir).expect("load qdir");
    assert!(
        qual_cat.diagnostics.is_empty(),
        "parse q: {:?}",
        qual_cat.diagnostics
    );
    let mut qsess = WorkbenchSession::new(qual_cat);
    for (op, expected_ref) in [
        ("del App::Qual::M", "App::Qual::inv_qual"),
        ("del App::Qual::M", "App::Qual::src_qual"),
        ("del App::Qual::M.cnt", "App::Qual::inv_qual"),
        ("del App::Qual::svc", "App::Qual::inv_qual"),
        ("del App::Qual::svc", "App::Qual::src_qual"),
    ] {
        let w = qsess.what_if(&WhatIfRequest {
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING" && e.message.contains(expected_ref)),
            "`{op}` must report E_DANGLING citing `{expected_ref}`: {:?}",
            w.variants[0].patch_errors
        );
    }

    // 3. Medium #1 + Medium #2: Scoped `ns_reexports` leak via `NamespaceAlias` in `slice`,
    //    and 3-hop macro re-export chain visibility in `follow_pub_macro_reexport`.
    let sdir = std::env::temp_dir().join(format!("faro_neon_r18s_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&sdir);
    std::fs::create_dir_all(sdir.join("app")).expect("mkdir");
    std::fs::create_dir_all(sdir.join("other")).expect("mkdir");
    std::fs::write(
        sdir.join("faro.toml"),
        "[catalog]\nname = \"r18s-lab\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        sdir.join("app/deep.faro"),
        r#"faro 0.1
namespace App::Deep
use std::bus::message
assumptions {
  pub A_ok: "ok"
}
pub datastore db: relational()
pub schema deep_tbl @ db (owner: deep_c, partition: id) {
  id: Id<deep_tbl> @pk
}
pub component deep_c modifies [deep_tbl] {
  pub port ping() -> Unit effects [pure] atomic none
}
pub type EvPayload = { id: Int(1..10) }
pub message! Evt (payload: EvPayload, delivery: at_least_once, assumes: [A_ok])
"#,
    )
    .expect("deep");
    std::fs::write(
        sdir.join("app/mid.faro"),
        r"faro 0.1
namespace App::Mid
pub(in App::Facade) import App::Deep::{deep_tbl, Evt}
pub component mid_c {
  pub port p() -> Unit effects [pure] atomic none
}
",
    )
    .expect("mid");
    std::fs::write(
        sdir.join("app/facade.faro"),
        r"faro 0.1
namespace App::Facade
pub import App::Mid as M
pub import App::Mid::{Evt}
",
    )
    .expect("facade");
    std::fs::write(
        sdir.join("app/top.faro"),
        r"faro 0.1
namespace App::Top
pub import App::Facade::{Evt}
",
    )
    .expect("top");
    std::fs::write(
        sdir.join("other/caller.faro"),
        r"faro 0.1
namespace Other::Caller
pub component c {
  pub port p() -> Unit effects [pure] atomic none
}
",
    )
    .expect("caller");
    let scope_cat = Catalog::load(&sdir).expect("load sdir");
    assert!(
        scope_cat.diagnostics.is_empty(),
        "parse s: {:?}",
        scope_cat.diagnostics
    );
    let mut ssess = WorkbenchSession::new(scope_cat);
    // Medium #1: `Other::Caller` slicing `App::Facade::M` must NOT receive `App::Deep::deep_tbl`
    // (re-exported in `App::Mid` as `pub(in App::Facade)`), nor should unscoped `default_ns: None`.
    for default_ns in [Some("Other::Caller".to_owned()), None] {
        let s = ssess.slice(&SliceRequest {
            targets: vec!["App::Facade::M".to_owned()],
            default_ns: default_ns.clone(),
            ..SliceRequest::default()
        });
        assert!(
            !s.nodes.iter().any(|n| n.id == "App::Deep::deep_tbl"),
            "slice App::Facade::M (default_ns={default_ns:?}) must NOT leak scoped re-export App::Deep::deep_tbl: {:?}",
            s.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );
    }
    // Medium #2: 3-hop macro re-export `App::Top::Evt` -> `App::Facade::Evt` -> `App::Mid::Evt`
    // (`pub(in App::Facade)` in `App::Mid` is invisible to `App::Top`!) must be rejected even from
    // `default_ns: Some("App::Facade")` or `None`.
    for default_ns in [Some("App::Facade".to_owned()), None] {
        let w = ssess.what_if(&WhatIfRequest {
            default_ns: default_ns.clone(),
            shared: vec!["set App::Top::Evt.delivery = at_most_once".to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
            "3-hop macro re-export App::Top::Evt must fail E_UNKNOWN_ID when intermediate hop App::Mid is pub(in App::Facade) (default_ns={default_ns:?}): {:?}",
            w.variants[0].patch_errors
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&qdir);
    let _ = std::fs::remove_dir_all(&sdir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r18_regressions() {
    use faro_engine::check::e3::{ProofOptions, VerdictStatus, prove_catalog};

    let pid = std::process::id();

    // 1. High #1: Cross-namespace `schema @ datastore` + unresolved/wrong-kind/inaccessible
    //    `db_txn` / `single_writer` / `stored_in` must never bypass `unknown_on_err` to `Proved`.
    let d1 = std::env::temp_dir().join(format!("faro_carbon_r18_ds_{pid}"));
    let _ = std::fs::remove_dir_all(&d1);
    std::fs::create_dir_all(d1.join("app")).expect("mkdir d1");
    std::fs::write(
        d1.join("faro.toml"),
        "[catalog]\nname = \"r18c-ds\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d1.join("app/infra.faro"),
        r"faro 0.1
namespace App::Infra
pub datastore main_db: relational(on_error: unknown)
",
    )
    .expect("infra");
    std::fs::write(
        d1.join("app/priv.faro"),
        r"faro 0.1
namespace App::Priv
internal datastore priv_rb: relational(on_error: known_rollback)
",
    )
    .expect("priv");
    std::fs::write(
        d1.join("app/domain.faro"),
        r#"faro 0.1
namespace App::Domain
import App::Infra as Infra
pub assumption A_no_crash: "actor never crashes"
pub schema orders @ Infra::main_db {
  id: Id<orders> @pk
}
pub component svc {
  pub port write_ord() -> Unit
    env ['Timeout']
    effects [pure]
    atomic single_writer(orders)
  pub machine OrdM (states: ['Init', 'Done'], init: 'Init', stored_in: orders.id) {
    'Init' -> 'Done' via write_ord
  }
}
invariant inv_no_secret_commit by [svc] on terminal_exit { assert: OrdM.state == 'Init' }
flow f_cross_ds : exemplary for svc.write_ord {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_no_crash), assumes: [A_no_crash])
  enforces [inv_no_secret_commit]
  steps {
    s1: svc.write_ord() ?env['Timeout']
  }
}
"#,
    )
    .expect("domain");
    let cat1 = Catalog::load(&d1).expect("load d1");
    assert!(
        cat1.diagnostics.is_empty(),
        "parse d1: {:?}",
        cat1.diagnostics
    );
    let rep1 = faro_engine::check::check_catalog(&cat1);
    assert!(
        rep1.diagnostics.is_empty(),
        "valid cross-ns schema @ datastore must have 0 E0 diagnostics: {:?}",
        rep1.diagnostics
    );
    let e0_1 = faro_engine::check::e0_resolve::resolve_catalog(&cat1);
    let r1 = prove_catalog(&cat1, &e0_1, ProofOptions::default());
    let f1 = r1
        .flow_verdicts
        .get("App::Domain::f_cross_ds")
        .expect("f_cross_ds");
    assert!(
        matches!(f1.status, VerdictStatus::Violated),
        "cross-ns schema @ unknown-on-err datastore must trigger secret-commit Violated (not Proved): {:?}",
        f1.status
    );

    // 1b. Unresolved/wrong-kind/inaccessible `db_txn`, `single_writer`, `stored_in`, `schema @ ds`.
    let d1b = std::env::temp_dir().join(format!("faro_carbon_r18_bad_ds_{pid}"));
    let _ = std::fs::remove_dir_all(&d1b);
    std::fs::create_dir_all(d1b.join("app")).expect("mkdir d1b");
    std::fs::write(
        d1b.join("faro.toml"),
        "[catalog]\nname = \"r18c-badds\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d1b.join("app/priv.faro"),
        r"faro 0.1
namespace App::Priv
internal datastore priv_rb: relational(on_error: known_rollback)
",
    )
    .expect("priv");
    std::fs::write(
        d1b.join("app/bad.faro"),
        r#"faro 0.1
namespace App::Bad
pub assumption A_ok: "no crash"
pub datastore real_db: relational(on_error: known_rollback)
pub schema orders @ real_db {
  id: Id<orders> @pk
}
pub schema bad_schema @ typo_db {
  id: Id<bad_schema> @pk
}
pub component svc {
  pub port p_wrong_txn() -> Unit env ['Timeout'] effects [pure] atomic db_txn(orders)
  pub port p_priv_txn() -> Unit env ['Timeout'] effects [pure] atomic db_txn(App::Priv::priv_rb)
  pub port p_bad_sw() -> Unit env ['Timeout'] effects [pure] atomic single_writer(typo_schema)
  pub port p_bad_stored() -> Unit env ['Timeout'] effects [pure] atomic none
  pub machine BadStoredM (states: ['A', 'B'], init: 'A', stored_in: typo_schema.col) {
    'A' -> 'B' via p_bad_stored
  }
}
invariant inv_ok by [svc] on terminal_exit { assert: BadStoredM.state == 'A' }
flow f_wrong_txn : exemplary for svc.p_wrong_txn {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.p_wrong_txn() ?env['Timeout'] }
}
flow f_priv_txn : exemplary for svc.p_priv_txn {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.p_priv_txn() ?env['Timeout'] }
}
flow f_bad_sw : exemplary for svc.p_bad_sw {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.p_bad_sw() ?env['Timeout'] }
}
flow f_bad_stored : exemplary for svc.p_bad_stored {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_ok]
  steps { s1: svc.p_bad_stored() ?env['Timeout'] }
}
"#,
    )
    .expect("bad");
    let cat1b = Catalog::load(&d1b).expect("load d1b");
    assert!(
        cat1b.diagnostics.is_empty(),
        "parse d1b: {:?}",
        cat1b.diagnostics
    );
    let e0_1b = faro_engine::check::e0_resolve::resolve_catalog(&cat1b);
    let e0_msgs: Vec<String> = e0_1b
        .diagnostics
        .iter()
        .map(|(_, d)| format!("{}: {}", d.code, d.message))
        .collect();
    assert!(
        e0_msgs.iter().any(|m| m.contains("typo_db"))
            && e0_msgs
                .iter()
                .any(|m| m.contains("orders") && m.contains("datastore"))
            && e0_msgs.iter().any(|m| m.contains("E_VISIBILITY_VIOLATION"))
            && e0_msgs.iter().any(|m| m.contains("typo_schema")),
        "E0 must report unresolved/wrong-kind/invisible datastore & schema paths: {e0_msgs:?}"
    );
    let r1b = prove_catalog(&cat1b, &e0_1b, ProofOptions::default());
    for (fname, expected_reason) in [
        ("App::Bad::f_wrong_txn", "unresolved_datastore"),
        ("App::Bad::f_priv_txn", "unresolved_datastore"),
        ("App::Bad::f_bad_sw", "unresolved_schema"),
        ("App::Bad::f_bad_stored", "unresolved_schema"),
    ] {
        let fv = r1b.flow_verdicts.get(fname).expect("flow");
        assert!(
            matches!(&fv.status, VerdictStatus::Unknown(reason) if reason == expected_reason),
            "standalone E3 for {fname} must emit Unknown({expected_reason}), got: {:?}",
            fv.status
        );
    }

    // 2. High #2: `find_first_pure_actor` POR soundness:
    //    (a) pre-exit `on terminal_exit` with `auto_env`,
    //    (b) `discharges_on_fail` observed before failure discharge,
    //    (c) `releases(lk)` observed while lock is held.
    let d2 = std::env::temp_dir().join(format!("faro_carbon_r18_por_{pid}"));
    let _ = std::fs::remove_dir_all(&d2);
    std::fs::create_dir_all(d2.join("app")).expect("mkdir d2");
    std::fs::write(
        d2.join("faro.toml"),
        "[catalog]\nname = \"r18c-por\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d2.join("app/por.faro"),
        r#"faro 0.1
namespace App::Por
pub assumption A_ok: "no crash"
pub lock lk (partition: id, reentrant: false, rank: 1)
pub obligation Obl (owner: svc, cleanup_via: svc.cleanup)
pub component svc {
  pub port mk_ready() -> Unit effects [pure] atomic none
  pub port pure_log() -> Unit effects [pure] atomic none
  pub port cleanup() -> Unit effects [pure] atomic none {
    discharges_on_ok: [Obl]
  }
  pub port take_obl() -> Unit effects [pure] atomic none {
    creates_on_ok: [Obl]
  }
  pub port fail_drop() -> Unit
    fails ['Abort']
    effects [pure]
    atomic none {
      discharges_on_fail: { 'Abort' => [Obl] }
    }
  pub port acq_lk() -> Unit effects [acquires(lk)] atomic none
  pub port rel_lk() -> Unit effects [releases(lk)] atomic none

  pub machine OrderM (states: ['Init', 'Ready', 'Expired'], init: 'Init') {
    'Init' -> 'Ready' via mk_ready
    'Ready' -> 'Expired' via auto_env Expire
  }
  pub machine FlagM (states: ['Off', 'On'], init: 'Off') {
    'Off' -> 'On' via auto_env Flip
  }
}
invariant inv_ready_at_exit by [svc] on terminal_exit { assert: OrderM.state == 'Ready' }
invariant inv_no_pending_flag by [svc] always { assert: !(obligation.active(Obl) && FlagM.state == 'On') }
invariant inv_no_lock_flag by [svc] always { assert: !(FlagM.state == 'On') }

flow f_term_exit : exemplary for svc.mk_ready {
  concurrency(partition_key: id, max_actors: 2, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_ready_at_exit]
  steps {
    s1: svc.mk_ready() -> s2
    s2: svc.pure_log() -> ok()
  }
}
flow f_fail_discharge : exemplary for svc.take_obl {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_no_pending_flag]
  steps {
    s1: svc.take_obl() -> s2
    s2: svc.fail_drop() ?fail['Abort']
  }
}
flow f_release_lock : exemplary for svc.acq_lk {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_no_lock_flag]
  steps {
    s1: svc.acq_lk() -> s2
    s2: svc.rel_lk() -> ok()
  }
}
"#,
    )
    .expect("por");
    let cat2 = Catalog::load(&d2).expect("load d2");
    assert!(
        cat2.diagnostics.is_empty(),
        "parse d2: {:?}",
        cat2.diagnostics
    );
    let e0_2 = faro_engine::check::e0_resolve::resolve_catalog(&cat2);
    let r2 = prove_catalog(&cat2, &e0_2, ProofOptions::default());
    for fname in [
        "App::Por::f_term_exit",
        "App::Por::f_fail_discharge",
        "App::Por::f_release_lock",
    ] {
        let fv = r2.flow_verdicts.get(fname).expect("por flow");
        assert!(
            matches!(fv.status, VerdictStatus::Violated),
            "POR must NOT prune interleaving before {fname} exits/discharges/releases, expected Violated, got: {:?}",
            fv.status
        );
    }

    // 3. High #3: Unresolved / wrong-kind `concurrency(conflicts: [...])` and `assumes: * - [missing]`.
    let d3 = std::env::temp_dir().join(format!("faro_carbon_r18_conf_{pid}"));
    let _ = std::fs::remove_dir_all(&d3);
    std::fs::create_dir_all(d3.join("app")).expect("mkdir d3");
    std::fs::write(
        d3.join("faro.toml"),
        "[catalog]\nname = \"r18c-conf\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d3.join("app/conf.faro"),
        r#"faro 0.1
namespace App::Conf
pub assumption A_ok: "no crash"
pub component svc {
  pub port p() -> Unit effects [pure] atomic none
}
flow f_bad_conflict : exemplary for svc.p {
  concurrency(partition_key: id, max_actors: 1, conflicts: [missing_flow], assumes: [A_ok])
  steps { s1: svc.p() -> ok() }
}
flow f_wrong_conflict : exemplary for svc.p {
  concurrency(partition_key: id, max_actors: 1, conflicts: [svc], assumes: [A_ok])
  steps { s1: svc.p() -> ok() }
}
flow f_bad_sub : exemplary for svc.p {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * - [A_typo])
  steps { s1: svc.p() -> ok() }
}
"#,
    )
    .expect("conf");
    let cat3 = Catalog::load(&d3).expect("load d3");
    assert!(
        cat3.diagnostics.is_empty(),
        "parse d3: {:?}",
        cat3.diagnostics
    );
    let e0_conf = faro_engine::check::e0_resolve::resolve_catalog(&cat3);
    let e0_3: Vec<String> = e0_conf
        .diagnostics
        .iter()
        .map(|(_, d)| format!("{}: {}", d.code, d.message))
        .collect();
    assert!(
        e0_3.iter().any(|m| m.contains("missing_flow"))
            && e0_3.iter().any(|m| m.contains("svc") && m.contains("flow"))
            && e0_3.iter().any(|m| m.contains("A_typo")),
        "E0 must report unresolved/wrong-kind conflicts and wildcard assumes subtraction: {e0_3:?}"
    );
    let r3 = prove_catalog(&cat3, &e0_conf, ProofOptions::default());
    for (fname, expected_reason) in [
        ("App::Conf::f_bad_conflict", "unresolved_conflict_flow"),
        ("App::Conf::f_wrong_conflict", "unresolved_conflict_flow"),
        ("App::Conf::f_bad_sub", "unresolved_assumption"),
    ] {
        let fv = r3.flow_verdicts.get(fname).expect("conf flow");
        assert!(
            matches!(&fv.status, VerdictStatus::Unknown(reason) if reason == expected_reason),
            "standalone E3 for {fname} must emit Unknown({expected_reason}), got: {:?}",
            fv.status
        );
    }

    // 4. Medium #1: Unscoped (`default_ns: None`) `slice`, `patch`, and `what_if` must reject
    //    non-`pub` (`pub(in ...)` / `pub(parent)`) re-exports and `NamespaceAlias` hops while
    //    still allowing canonical defining-namespace FQNs.
    let d4 = std::env::temp_dir().join(format!("faro_carbon_r18_unscoped_{pid}"));
    let _ = std::fs::remove_dir_all(&d4);
    std::fs::create_dir_all(d4.join("app")).expect("mkdir d4");
    std::fs::write(
        d4.join("faro.toml"),
        "[catalog]\nname = \"r18c-unscoped\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d4.join("app/deep.faro"),
        r#"faro 0.1
namespace App::Deep
use std::bus::{message}
pub assumption A_deep: "deep durable broker"
pub datastore db: relational()
pub schema deep_tbl @ db {
  id: Id<deep_tbl> @pk
}
pub message! Evt (partition: id, terminal: true, assumes: [A_deep]) {
  id: Int(1..10)
}
"#,
    )
    .expect("deep");
    std::fs::write(
        d4.join("app/mid.faro"),
        r"faro 0.1
namespace App::Mid
pub(in App::Facade) import App::Deep::{deep_tbl, Evt, A_deep}
pub(in App::Facade) import App::Deep as D
pub type MidMarker = Int(1..5)
",
    )
    .expect("mid");
    std::fs::write(
        d4.join("app/facade.faro"),
        r"faro 0.1
namespace App::Facade
pub import App::Mid as M
pub type FacMarker = Int(1..5)
",
    )
    .expect("facade");
    let cat4 = Catalog::load(&d4).expect("load d4");
    assert!(
        cat4.diagnostics.is_empty(),
        "parse d4: {:?}",
        cat4.diagnostics
    );
    let mut sess4 = WorkbenchSession::new(cat4);

    for target in [
        "App::Facade::M::deep_tbl",
        "App::Mid::deep_tbl",
        "App::Mid::Evt::Payload",
        "App::Mid::D::deep_tbl",
    ] {
        let s = sess4.slice(&SliceRequest {
            targets: vec![target.to_owned()],
            default_ns: None,
            ..SliceRequest::default()
        });
        assert!(
            s.errors.iter().any(|e| e.code == "E_UNKNOWN_ID") && s.nodes.is_empty(),
            "unscoped slice `{target}` through pub(in ...) facade must return E_UNKNOWN_ID, got nodes={:?} errors={:?}",
            s.nodes.iter().map(|n| &n.id).collect::<Vec<_>>(),
            s.errors
        );
    }
    for op in [
        "set App::Mid::Evt.delivery = at_most_once",
        "set App::Facade::M::deep_tbl.description = \"nope\"",
        "set App::Mid::D::deep_tbl.description = \"nope\"",
    ] {
        let w = sess4.what_if(&WhatIfRequest {
            default_ns: None,
            shared: vec![op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
            "unscoped patch `{op}` through pub(in ...) facade must return E_UNKNOWN_ID: {:?}",
            w.variants[0].patch_errors
        );
    }
    for asm in [
        "App::Mid::A_deep",
        "App::Facade::M::A_deep",
        "App::Mid::D::A_deep",
    ] {
        let w = sess4.what_if(&WhatIfRequest {
            default_ns: None,
            assume_lift: vec![asm.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
            "unscoped assume_lift `{asm}` through pub(in ...) facade must return E_UNKNOWN_ID: {:?}",
            w.variants[0].patch_errors
        );
    }
    // Direct canonical defining-namespace FQNs remain accessible with `default_ns: None`.
    let direct_s = sess4.slice(&SliceRequest {
        targets: vec!["App::Deep::deep_tbl".to_owned()],
        default_ns: None,
        ..SliceRequest::default()
    });
    assert!(
        direct_s.is_ok() && direct_s.nodes.iter().any(|n| n.id == "App::Deep::deep_tbl"),
        "canonical defining-ns slice must succeed under default_ns: None: {:?}",
        direct_s.errors
    );
    let direct_w = sess4.what_if(&WhatIfRequest {
        default_ns: None,
        assume_lift: vec!["App::Deep::A_deep".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        direct_w.variants[0].patch_errors.is_empty(),
        "canonical defining-ns assume_lift must succeed under default_ns: None: {:?}",
        direct_w.variants[0].patch_errors
    );

    let _ = std::fs::remove_dir_all(&d1);
    let _ = std::fs::remove_dir_all(&d1b);
    let _ = std::fs::remove_dir_all(&d2);
    let _ = std::fs::remove_dir_all(&d3);
    let _ = std::fs::remove_dir_all(&d4);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r19_regressions() {
    use faro_engine::check::e3::{ProofOptions, VerdictStatus, prove_catalog};

    let pid = std::process::id();

    // 1. High #1 + High #2: POR must respect `ok_when` / `fails` guards (both concurrent actor and
    //    `auto_env`), and ordering comparisons (`<`, `<=`, `>`, `>=`) on machine state refs must
    //    return `Unknown("unsupported_predicate")` instead of miscompiling as `==`.
    let d1 = std::env::temp_dir().join(format!("faro_neon_r19_e3_{pid}"));
    let _ = std::fs::remove_dir_all(&d1);
    std::fs::create_dir_all(d1.join("app")).expect("mkdir d1");
    std::fs::write(
        d1.join("faro.toml"),
        "[catalog]\nname = \"r19n-e3\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d1.join("app/por.faro"),
        r#"faro 0.1
namespace App::Por
pub assumption A_ok: "no crash"
pub component svc {
  pub port wait_ready() -> Unit effects [pure] atomic none {
    ok_when: GateM.state == 'Ready'
  }
  pub port trip_bad() -> Unit effects [pure] atomic none
  pub port make_ready() -> Unit effects [pure] atomic none
  pub port wait_lt() -> Unit effects [pure] atomic none {
    ok_when: GateM.state < 'Ready'
  }
  pub port guarded_fail() -> Unit
    fails ['Trip' when GateM.state == 'Ready']
    effects [pure]
    atomic none
  pub port noop() -> Unit effects [pure] atomic none

  pub machine GateM (states: ['Init', 'Ready'], init: 'Init') {
    'Init' -> 'Ready' via make_ready
  }
  pub machine AutoGateM (states: ['Init', 'Ready'], init: 'Init') {
    'Init' -> 'Ready' via auto_env Arrive
  }
  pub port wait_auto_ready() -> Unit effects [pure] atomic none {
    ok_when: AutoGateM.state == 'Ready'
  }
  pub machine BadM (states: ['Good', 'Bad'], init: 'Good') {
    'Good' -> 'Bad' via trip_bad
  }
}
invariant inv_good by [svc] always { assert: BadM.state == 'Good' }
invariant inv_lt_state by [svc] always { assert: GateM.state < 'Init' }

flow f_peer_ready : exemplary for svc.make_ready {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.make_ready() -> ok() }
}
flow f_por_peer_ok_when : exemplary for svc.wait_ready {
  concurrency(partition_key: id, max_actors: 2, conflicts: [f_peer_ready], crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_good]
  steps {
    s1: svc.wait_ready() -> s2
    s2: svc.trip_bad() -> ok()
  }
}
flow f_por_auto_ok_when : exemplary for svc.wait_auto_ready {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_good]
  steps {
    s1: svc.wait_auto_ready() -> s2
    s2: svc.trip_bad() -> ok()
  }
}
flow f_por_guarded_fail : exemplary for svc.guarded_fail {
  concurrency(partition_key: id, max_actors: 2, conflicts: [f_peer_ready], crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_good]
  steps {
    s1: svc.guarded_fail() -> ok() on_fail { 'Trip' => s2 }
    s2: svc.trip_bad() -> ok()
  }
}
flow f_state_lt_inv : exemplary for svc.noop {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_lt_state]
  steps { s1: svc.noop() -> ok() }
}
flow f_state_lt_ok_when : exemplary for svc.wait_lt {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_good]
  steps {
    s1: svc.wait_lt() -> s2
    s2: svc.trip_bad() -> ok()
  }
}
"#,
    )
    .expect("por");
    let cat1 = Catalog::load(&d1).expect("load d1");
    assert!(
        cat1.diagnostics.is_empty(),
        "parse d1: {:?}",
        cat1.diagnostics
    );
    let e0_1 = faro_engine::check::e0_resolve::resolve_catalog(&cat1);
    let r1 = prove_catalog(&cat1, &e0_1, ProofOptions::default());
    for fname in [
        "App::Por::f_por_peer_ok_when",
        "App::Por::f_por_auto_ok_when",
        "App::Por::f_por_guarded_fail",
    ] {
        let fv = r1.flow_verdicts.get(fname).expect("por flow");
        assert!(
            matches!(fv.status, VerdictStatus::Violated),
            "POR must not prune guarded step in {fname}, expected Violated, got: {:?}",
            fv.status
        );
    }
    for fname in ["App::Por::f_state_lt_inv", "App::Por::f_state_lt_ok_when"] {
        let fv = r1.flow_verdicts.get(fname).expect("lt flow");
        assert!(
            matches!(&fv.status, VerdictStatus::Unknown(r) if r == "unsupported_predicate"),
            "{fname} using `<` on machine state must return Unknown(unsupported_predicate), got: {:?}",
            fv.status
        );
    }

    // 2. Medium #1: E0 `lookup_item` / `lookup_in_ns` must NOT resolve `NamespaceAlias` as a leaf.
    let d2 = std::env::temp_dir().join(format!("faro_neon_r19_nsalias_{pid}"));
    let _ = std::fs::remove_dir_all(&d2);
    std::fs::create_dir_all(d2.join("app/sub")).expect("mkdir d2 app/sub");
    std::fs::create_dir_all(d2.join("other")).expect("mkdir d2 other");
    std::fs::write(
        d2.join("faro.toml"),
        "[catalog]\nname = \"r19n-nsalias\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d2.join("app/billing.faro"),
        r"faro 0.1
namespace App::Billing
pub lock Billing (partition: id, reentrant: false, rank: 1)
",
    )
    .expect("billing");
    std::fs::write(
        d2.join("app/sub/secret.faro"),
        r"faro 0.1
namespace App::Sub::Secret
pub(parent) lock Vault (partition: id, reentrant: false, rank: 1)
",
    )
    .expect("secret");
    std::fs::write(
        d2.join("other/facade.faro"),
        r"faro 0.1
namespace Other::Facade
pub import App::Sub::Secret as Vault
pub type Marker = Int(1..5)
",
    )
    .expect("facade");
    std::fs::write(
        d2.join("app/caller.faro"),
        r"faro 0.1
namespace App::Caller
import App::Billing
pub component c {
  pub port p() -> Unit effects [pure] atomic none
}
flow f_leaf_alias : exemplary for c.p {
  hold_locks Billing from s1 to s1
  steps { s1: c.p() -> ok() }
}
flow f_facade_alias : exemplary for c.p {
  hold_locks Other::Facade::Vault from s1 to s1
  steps { s1: c.p() -> ok() }
}
",
    )
    .expect("caller");
    let cat2 = Catalog::load(&d2).expect("load d2");
    assert!(
        cat2.diagnostics.is_empty(),
        "parse d2: {:?}",
        cat2.diagnostics
    );
    let e0_2 = faro_engine::check::e0_resolve::resolve_catalog(&cat2);
    let e0_2_msgs: Vec<String> = e0_2
        .diagnostics
        .iter()
        .map(|(_, d)| format!("{}: {}", d.code, d.message))
        .collect();
    assert!(
        e0_2_msgs
            .iter()
            .any(|m| m.contains("E_UNRESOLVED_SYMBOL") && m.contains("Billing"))
            && e0_2_msgs
                .iter()
                .any(|m| m.contains("E_UNRESOLVED_SYMBOL") && m.contains("Other::Facade::Vault")),
        "NamespaceAlias must never resolve as a leaf lock item in E0: {e0_2_msgs:?}"
    );

    // 3. Medium #2 + Medium #3: unscoped `what_if` rejects file-local `D::A_deep` alias, and
    //    `set ... assumes -= <foreign>` on `* + [Auth::A_pub]` strips `Add` without appending
    //    foreign paths to `WildcardOp::Sub`.
    let d3 = std::env::temp_dir().join(format!("faro_neon_r19_query_{pid}"));
    let _ = std::fs::remove_dir_all(&d3);
    std::fs::create_dir_all(d3.join("app")).expect("mkdir d3");
    std::fs::write(
        d3.join("faro.toml"),
        "[catalog]\nname = \"r19n-query\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d3.join("app/auth.faro"),
        r#"faro 0.1
namespace App::Auth
pub assumption A_pub: "public auth assumption"
pub(in App) assumption A_scoped: "app-scoped assumption"
"#,
    )
    .expect("auth");
    std::fs::write(
        d3.join("app/checkout.faro"),
        r#"faro 0.1
namespace App::Checkout
import App::Auth as Auth
pub assumption A_local: "local assumption"
pub component svc {
  pub port p() -> Unit effects [pure] atomic none
}
pub flow f : exemplary for svc.p {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_local), assumes: * + [Auth::A_pub])
  steps { s1: svc.p() -> ok() }
}
"#,
    )
    .expect("checkout");
    let cat3 = Catalog::load(&d3).expect("load d3");
    assert!(
        cat3.diagnostics.is_empty(),
        "parse d3: {:?}",
        cat3.diagnostics
    );
    let mut sess3 = WorkbenchSession::new(cat3);

    // Medium #2: unscoped `default_ns: None` must NOT resolve file-local alias `Auth::A_scoped`
    // or `Auth::A_pub`.
    for raw_asm in ["Auth::A_scoped", "Auth::A_pub"] {
        let w = sess3.what_if(&WhatIfRequest {
            default_ns: None,
            assume_lift: vec![raw_asm.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
            "unscoped assume_lift `{raw_asm}` via file-local alias must fail E_UNKNOWN_ID: {:?}",
            w.variants[0].patch_errors
        );
    }

    // Medium #3a: `set App::Checkout::f.assumes -= Auth::A_pub` followed by `del App::Auth::A_pub`
    // must succeed cleanly with zero `E_DANGLING`.
    let w3a = sess3.what_if(&WhatIfRequest {
        default_ns: Some("App::Checkout".to_owned()),
        shared: vec![
            "set App::Checkout::f.assumes -= Auth::A_pub".to_owned(),
            "del App::Auth::A_pub".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        w3a.variants[0].patch_errors.is_empty(),
        "subtracting foreign Auth::A_pub from `* + [Auth::A_pub]` then deleting it must not cause E_DANGLING: {:?}",
        w3a.variants[0].patch_errors
    );

    // Medium #3b: `default_ns: Some("App::Auth")` running `set App::Checkout::f.assumes -= A_pub`
    // must remove `Auth::A_pub` without injecting bare `A_pub` into `App::Checkout`'s `Sub` list
    // (0 E0 errors and `f` stays Proved).
    let w3b = sess3.what_if(&WhatIfRequest {
        default_ns: Some("App::Auth".to_owned()),
        shared: vec!["set App::Checkout::f.assumes -= A_pub".to_owned()],
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    assert!(
        w3b.variants[0].patch_errors.is_empty()
            && !w3b.variants[0]
                .findings
                .iter()
                .any(|f| f.code == "E_UNRESOLVED_SYMBOL" || f.code == "E_UNKNOWN"),
        "cross-ns `assumes -= A_pub` on wildcard must not inject unresolved Sub entry: errors={:?} findings={:?}",
        w3b.variants[0].patch_errors,
        w3b.variants[0].findings
    );

    // 4. Low #1: `apply_port_fail` discharging `source.pending_obligation_idx` via
    //    `discharges_on_fail` clears `slot_pending` so no spurious redelivery fires.
    let d4 = std::env::temp_dir().join(format!("faro_neon_r19_src_{pid}"));
    let _ = std::fs::remove_dir_all(&d4);
    std::fs::create_dir_all(d4.join("app")).expect("mkdir d4");
    std::fs::write(
        d4.join("faro.toml"),
        "[catalog]\nname = \"r19n-src\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d4.join("app/src.faro"),
        r#"faro 0.1
namespace App::Src
use std::bus::{message}
pub assumption A_ok: "no crash"
pub message! Topic (partition: id, terminal: false, max_attempts: 2, assumes: [A_ok]) {
  id: Int(1..10)
}
pub component worker {
  pub port abort_drop() -> Unit
    fails ['Bad']
    effects [pure]
    atomic none {
      discharges_on_ok: [Topic::Pending]
      discharges_on_fail: { 'Bad' => [Topic::Pending] }
    }
}
source msg_src (
  invokes: worker.abort_drop,
  slots: Topic::Lifecycle,
  dispatch: Topic.consume,
  max_events: 1,
  max_duplicates: 0,
  recurring: true,
  assumes: [A_ok]
)
invariant inv_single_attempt by [worker] always { assert: Topic::Lifecycle.delivery_attempts <= 1 }
flow handle_msg : exemplary for worker.abort_drop {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_single_attempt]
  steps {
    s1: worker.abort_drop() ?fail['Bad']
  }
}
"#,
    )
    .expect("src");
    let cat4_raw = Catalog::load(&d4).expect("load d4");
    assert!(
        cat4_raw.diagnostics.is_empty(),
        "parse d4: {:?}",
        cat4_raw.diagnostics
    );
    let exp4 = faro_engine::expand::expand_catalog(&cat4_raw);
    let e0_4 = faro_engine::check::e0_resolve::resolve_catalog(&exp4.catalog);
    let r4 = prove_catalog(&exp4.catalog, &e0_4, ProofOptions::default());
    let fv4 = r4
        .flow_verdicts
        .get("App::Src::handle_msg")
        .expect("handle_msg");
    assert_eq!(
        fv4.status,
        VerdictStatus::Proved,
        "discharges_on_fail clearing Pending must clear slot_pending so redelivery does not fire: {fv4:?}",
    );

    let _ = std::fs::remove_dir_all(&d1);
    let _ = std::fs::remove_dir_all(&d2);
    let _ = std::fs::remove_dir_all(&d3);
    let _ = std::fs::remove_dir_all(&d4);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r19_regressions() {
    use faro_engine::check::e3::{ProofOptions, VerdictStatus, prove_catalog};

    let pid = std::process::id();

    // 1. High #1: Unified CFG `hold_locks` spans across E0, E1, E3 (`on_fail` intra-span edges,
    //    exit branches not reaching `to_step`, `FlowBody::Explicit` fallthrough, out-of-order
    //    steps in E3, and unreachable `to_step`).
    let d1 = std::env::temp_dir().join(format!("faro_carbon_r19_span_{pid}"));
    let _ = std::fs::remove_dir_all(&d1);
    std::fs::create_dir_all(d1.join("app")).expect("mkdir d1");
    std::fs::write(
        d1.join("faro.toml"),
        "[catalog]\nname = \"r19c-span\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d1.join("app/span.faro"),
        r#"faro 0.1
namespace App::Span
pub assumption A_ok: "no crash"
pub datastore ext_api: external()
pub lock lk (partition: id, reentrant: false, rank: 1)
pub component svc {
  pub port check_cache() -> Unit fails ['Miss'] effects [pure] atomic none
  pub port fill_io() -> Unit effects [external(ext_api)] atomic none
  pub port store_ok() -> Unit effects [pure] atomic none
  pub port exit_io() -> Unit effects [external(ext_api)] atomic none
  pub port locked_op() -> Unit effects [pure] atomic lock(lk)
}
flow f_on_fail_io : exemplary for svc.check_cache {
  hold_locks lk from w1 to w3
  steps {
    w1: svc.check_cache() -> w_exit on_fail { 'Miss' => w2 }
    w2: svc.fill_io() -> w3
    w3: svc.store_ok() -> ok()
    w_exit: svc.exit_io() -> ok()
  }
}
flow f_on_fail_clean_exit : exemplary for svc.check_cache {
  hold_locks lk from w1 to w3
  steps {
    w1: svc.check_cache() -> w_exit on_fail { 'Miss' => w2 }
    w2: svc.store_ok() -> w3
    w3: svc.store_ok() -> ok()
    w_exit: svc.exit_io() -> ok()
  }
}
flow f_explicit_fallthrough : exemplary for svc.store_ok {
  hold_locks lk from s1 to s3
  step s1: svc.store_ok()
  step s2: svc.fill_io()
  step s3: svc.store_ok() -> ok()
}
flow f_out_of_order_deadlock : exemplary for svc.store_ok {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  hold_locks lk from s1 to s2
  steps {
    s1: svc.store_ok() -> s_mid
    s2: svc.store_ok() -> ok()
    s_mid: svc.locked_op() -> s2
  }
}
flow f_unreachable_span : exemplary for svc.store_ok {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  hold_locks lk from s1 to s_dead
  steps {
    s1: svc.store_ok() -> ok()
    s_dead: svc.store_ok() -> ok()
  }
}
flow f_loop_back_to_from : exemplary for svc.check_cache {
  hold_locks lk from s1 to s3
  steps {
    s1: svc.check_cache() -> s3 on_fail { 'Miss' => s2 }
    s2: svc.fill_io() -> s1
    s3: svc.store_ok() -> ok()
  }
}
"#,
    )
    .expect("span");
    let cat1 = Catalog::load(&d1).expect("load d1");
    assert!(
        cat1.diagnostics.is_empty(),
        "parse d1: {:?}",
        cat1.diagnostics
    );
    let e0_1 = faro_engine::check::e0_resolve::resolve_catalog(&cat1);
    let e0_1_msgs: Vec<String> = e0_1
        .diagnostics
        .iter()
        .map(|(_, d)| format!("{}: {}", d.code, d.message))
        .collect();
    assert!(
        e0_1_msgs.iter().any(|m| {
            m.contains("E_LOCK_HELD_ACROSS_EXTERNAL_IO")
                && m.contains("f_on_fail_io")
                && m.contains("w2")
        }),
        "on_fail intra-span external IO must emit E_LOCK_HELD_ACROSS_EXTERNAL_IO: {e0_1_msgs:?}"
    );
    assert!(
        !e0_1_msgs.iter().any(|m| {
            m.contains("E_LOCK_HELD_ACROSS_EXTERNAL_IO")
                && (m.contains("f_on_fail_clean_exit") || m.contains("w_exit"))
        }),
        "exit branch outside hold_locks span must NOT trigger E_LOCK_HELD_ACROSS_EXTERNAL_IO: {e0_1_msgs:?}"
    );
    assert!(
        e0_1_msgs.iter().any(|m| {
            m.contains("E_LOCK_HELD_ACROSS_EXTERNAL_IO")
                && m.contains("f_explicit_fallthrough")
                && m.contains("s2")
        }),
        "FlowBody::Explicit fallthrough step inside hold_locks must emit E_LOCK_HELD_ACROSS_EXTERNAL_IO: {e0_1_msgs:?}"
    );
    assert!(
        e0_1_msgs
            .iter()
            .any(|m| m.contains("E_INVALID_LOCK_SPAN") && m.contains("f_unreachable_span")),
        "unreachable hold_locks to_step must emit E_INVALID_LOCK_SPAN: {e0_1_msgs:?}"
    );
    assert!(
        e0_1_msgs.iter().any(|m| {
            m.contains("E_LOCK_HELD_ACROSS_EXTERNAL_IO")
                && m.contains("f_loop_back_to_from")
                && m.contains("s2")
        }),
        "intra-span loop back through from_step must remain in hold_locks span: {e0_1_msgs:?}"
    );
    let r1 = prove_catalog(&cat1, &e0_1, ProofOptions::default());
    let fv_ooo = r1
        .flow_verdicts
        .get("App::Span::f_out_of_order_deadlock")
        .expect("f_out_of_order_deadlock");
    assert!(
        fv_ooo.status == VerdictStatus::Violated
            && fv_ooo
                .counterexamples
                .iter()
                .any(|c| c.code == "E_SELF_DEADLOCK"),
        "out-of-order step s_mid inside CFG hold_locks span must catch E_SELF_DEADLOCK: {fv_ooo:?}"
    );
    let fv_unreach = r1
        .flow_verdicts
        .get("App::Span::f_unreachable_span")
        .expect("f_unreachable_span");
    assert!(
        matches!(&fv_unreach.status, VerdictStatus::Unknown(r) if r == "unresolved_lock_span"),
        "unreachable hold_locks span in E3 must emit Unknown(unresolved_lock_span): {fv_unreach:?}"
    );

    // 2. High #2: Port-level `acquires`/`releases` persistence, `E1` `atomic lock` + overlapping
    //    `hold_locks` order cycles, and `E3` 2-actor mutual lock deadlock.
    let d2 = std::env::temp_dir().join(format!("faro_carbon_r19_locks_{pid}"));
    let _ = std::fs::remove_dir_all(&d2);
    std::fs::create_dir_all(d2.join("app")).expect("mkdir d2");
    std::fs::write(
        d2.join("faro.toml"),
        "[catalog]\nname = \"r19c-locks\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d2.join("app/locks.faro"),
        r#"faro 0.1
namespace App::Locks
pub assumption A_ok: "no crash"
pub lock l1 (partition: id, reentrant: false, rank: 1)
pub lock l2 (partition: id, reentrant: false, rank: 2)
pub component svc {
  pub port acq1() -> Unit effects [acquires(l1)] atomic none
  pub port rel1() -> Unit effects [releases(l1)] atomic none
  pub port acq2() -> Unit effects [acquires(l2)] atomic none
  pub port rel2() -> Unit effects [releases(l2)] atomic none
  pub port atomic_l1() -> Unit effects [pure] atomic lock(l1)
  pub port noop() -> Unit effects [pure] atomic none
}
flow f_port_self_deadlock : exemplary for svc.acq1 {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: svc.acq1() -> s2
    s2: svc.acq1() -> ok()
  }
}
flow f_port_acq_rel_acq : exemplary for svc.acq1 {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: svc.acq1() -> s2
    s2: svc.rel1() -> s3
    s3: svc.acq1() -> ok()
  }
}
flow f_atomic_rank_inv : exemplary for svc.noop {
  hold_locks l2 from s1 to s2
  steps {
    s1: svc.noop() -> s2
    s2: svc.atomic_l1() -> ok()
  }
}
flow f_overlap_rank_inv : exemplary for svc.noop {
  hold_locks l2 from s1 to s2, l1 from s2 to s2
  steps {
    s1: svc.noop() -> s2
    s2: svc.noop() -> ok()
  }
}
flow f_ab : exemplary for svc.acq1 {
  concurrency(partition_key: id, max_actors: 2, conflicts: [f_ba], crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: svc.acq1() -> s2
    s2: svc.acq2() -> s3
    s3: svc.rel2() -> s4
    s4: svc.rel1() -> ok()
  }
}
flow f_ba : exemplary for svc.acq2 {
  concurrency(partition_key: id, max_actors: 2, conflicts: [f_ab], crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: svc.acq2() -> s2
    s2: svc.acq1() -> s3
    s3: svc.rel1() -> s4
    s4: svc.rel2() -> ok()
  }
}
"#,
    )
    .expect("locks");
    let cat2 = Catalog::load(&d2).expect("load d2");
    assert!(
        cat2.diagnostics.is_empty(),
        "parse d2: {:?}",
        cat2.diagnostics
    );
    let rep2 = faro_engine::check::check_catalog(&cat2);
    let e1_msgs: Vec<String> = rep2
        .diagnostics
        .iter()
        .map(|(_, d)| format!("{}: {}", d.code, d.message))
        .collect();
    assert!(
        e1_msgs
            .iter()
            .any(|m| m.contains("E_LOCK_ORDER_CYCLE") && m.contains("f_atomic_rank_inv"))
            && e1_msgs
                .iter()
                .any(|m| m.contains("E_LOCK_ORDER_CYCLE") && m.contains("f_overlap_rank_inv")),
        "E1 must detect atomic lock(...) and overlapping hold_locks rank inversions: {e1_msgs:?}"
    );
    let e0_2 = faro_engine::check::e0_resolve::resolve_catalog(&cat2);
    let r2 = prove_catalog(&cat2, &e0_2, ProofOptions::default());
    let fv_sd = r2
        .flow_verdicts
        .get("App::Locks::f_port_self_deadlock")
        .expect("f_port_self_deadlock");
    assert!(
        fv_sd.status == VerdictStatus::Violated
            && fv_sd
                .counterexamples
                .iter()
                .any(|c| c.code == "E_SELF_DEADLOCK"),
        "port acquires(l1) must persist across steps and catch E_SELF_DEADLOCK: {fv_sd:?}"
    );
    let fv_rel = r2
        .flow_verdicts
        .get("App::Locks::f_port_acq_rel_acq")
        .expect("f_port_acq_rel_acq");
    assert_eq!(
        fv_rel.status,
        VerdictStatus::Proved,
        "port releases(l1) must clear lock so subsequent acquires(l1) proves cleanly: {fv_rel:?}"
    );
    let fv_ab = r2.flow_verdicts.get("App::Locks::f_ab").expect("f_ab");
    assert!(
        fv_ab.status == VerdictStatus::Violated
            && fv_ab
                .counterexamples
                .iter()
                .any(|c| c.code == "E_LOCK_ORDER_CYCLE"),
        "2-actor mutual lock deadlock (f_ab <-> f_ba) must emit Violated(E_LOCK_ORDER_CYCLE): {fv_ab:?}"
    );

    // 3. Medium #1: E0 emits `E_DUPLICATE_NAME` on import/machine collisions and keeps
    //    `symbols` and `ns_aliases` in sync.
    let d3 = std::env::temp_dir().join(format!("faro_carbon_r19_dup_{pid}"));
    let _ = std::fs::remove_dir_all(&d3);
    std::fs::create_dir_all(d3.join("app/a")).expect("mkdir d3 a");
    std::fs::create_dir_all(d3.join("app/b")).expect("mkdir d3 b");
    std::fs::write(
        d3.join("faro.toml"),
        "[catalog]\nname = \"r19c-dup\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d3.join("app/a/auth.faro"),
        "faro 0.1\nnamespace App::A::Auth\npub type X = Int(1..5)\n",
    )
    .expect("a_auth");
    std::fs::write(
        d3.join("app/b/auth.faro"),
        "faro 0.1\nnamespace App::B::Auth\npub type X = Int(1..5)\n",
    )
    .expect("b_auth");
    std::fs::write(
        d3.join("app/caller.faro"),
        r"faro 0.1
namespace App::Caller
import App::A::Auth
import App::B::Auth
import App::A::Auth::{X}
import App::B::Auth::{X}
pub component c1 {
  pub port p() -> Unit effects [pure] atomic none
  pub machine DupM (states: ['A', 'B'], init: 'A') {
    'A' -> 'B' via p
  }
}
pub component c2 {
  pub port q() -> Unit effects [pure] atomic none
  pub machine DupM (states: ['A', 'B'], init: 'A') {
    'A' -> 'B' via q
  }
}
",
    )
    .expect("caller");
    let cat3 = Catalog::load(&d3).expect("load d3");
    assert!(
        cat3.diagnostics.is_empty(),
        "parse d3: {:?}",
        cat3.diagnostics
    );
    let e0_3 = faro_engine::check::e0_resolve::resolve_catalog(&cat3);
    let dup_msgs: Vec<String> = e0_3
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_DUPLICATE_NAME")
        .map(|(_, d)| d.message.clone())
        .collect();
    assert!(
        dup_msgs.iter().any(|m| m.contains("Auth"))
            && dup_msgs.iter().any(|m| m.contains('X'))
            && dup_msgs.iter().any(|m| m.contains("DupM")),
        "E0 must emit E_DUPLICATE_NAME for duplicate alias, group import, and machine: {dup_msgs:?}"
    );
    assert_eq!(
        e0_3.ns_aliases
            .get("App::Caller")
            .and_then(|m| m.get("Auth"))
            .map(String::as_str),
        Some("App::A::Auth"),
        "ns_aliases must keep first import matching symbols (not overwrite with last)"
    );

    let _ = std::fs::remove_dir_all(&d1);
    let _ = std::fs::remove_dir_all(&d2);
    let _ = std::fs::remove_dir_all(&d3);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r20_regressions() {
    use faro_engine::check::e3::{ProofOptions, VerdictStatus, prove_catalog};

    let pid = std::process::id();

    // 1. High #1 + High #2 + High #3 + Medium #2: E3 POR auto_env & cycle-closing,
    //    constant predicate evaluation, FlowBody::Explicit step/compensate partitioning,
    //    and reentrant lock nesting depth.
    let d1 = std::env::temp_dir().join(format!("faro_neon_r20_e3_{pid}"));
    let _ = std::fs::remove_dir_all(&d1);
    std::fs::create_dir_all(d1.join("app")).expect("mkdir d1");
    std::fs::write(
        d1.join("faro.toml"),
        "[catalog]\nname = \"r20n-e3\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d1.join("app/e3.faro"),
        r#"faro 0.1
namespace App::E3
pub assumption A_ok: "no crash"
pub lock lk_re (partition: id, reentrant: true, rank: 1)
pub lock lk_m (partition: id, reentrant: false, rank: 2)
pub component svc {
  pub port hold() -> Unit effects [pure] atomic none
  pub port pure_ok() -> Unit effects [pure] atomic none
  pub port trip_bad() -> Unit effects [pure] atomic none
  pub port acq_re() -> Unit effects [acquires(lk_re)] atomic none
  pub port inner_re() -> Unit effects [pure] atomic lock(lk_re)
  pub port rel_re() -> Unit effects [releases(lk_re)] atomic none
  pub port acq_m() -> Unit effects [acquires(lk_m)] atomic none
  pub port rel_m() -> Unit effects [releases(lk_m)] atomic none

  pub machine HoldM (states: ['Init', 'Held', 'Expired'], init: 'Init') {
    'Init' -> 'Held' via hold
    'Held' -> 'Expired' via auto_env Expire
  }
  pub machine BadM (states: ['Good', 'Bad'], init: 'Good') {
    'Good' -> 'Bad' via trip_bad
  }
}
invariant inv_no_expire by [svc] always { assert: HoldM.state != 'Expired' }
invariant inv_good by [svc] always { assert: BadM.state == 'Good' }
invariant inv_neg_eq by [svc] always { assert: -1 == 1 }
invariant inv_neg_range by [svc] always { assert: -5 in 0..3 }
invariant inv_arith by [svc] always { assert: 1 + 1 == 3 }
invariant inv_dec by [svc] always { assert: 1.0 == 2.0 }

flow f_por_auto_quiesce : exemplary for svc.hold {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_no_expire]
  steps {
    s1: svc.hold() -> s2
    s2: svc.pure_ok() -> ok()
  }
}
flow f_peer_trip : exemplary for svc.trip_bad {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.trip_bad() -> ok() }
}
flow f_por_cycle : exemplary for svc.pure_ok {
  concurrency(partition_key: id, max_actors: 2, conflicts: [f_peer_trip], crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_good]
  steps {
    s1: svc.pure_ok() -> s1
  }
}
flow f_neg_eq : exemplary for svc.pure_ok {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_neg_eq]
  steps { s1: svc.pure_ok() -> ok() }
}
flow f_neg_range : exemplary for svc.pure_ok {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_neg_range]
  steps { s1: svc.pure_ok() -> ok() }
}
flow f_arith : exemplary for svc.pure_ok {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_arith]
  steps { s1: svc.pure_ok() -> ok() }
}
flow f_dec : exemplary for svc.pure_ok {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_dec]
  steps { s1: svc.pure_ok() -> ok() }
}
flow f_explicit_interleaved : exemplary for svc.pure_ok {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_good]
  step s1: svc.pure_ok()
  compensate c1: svc.pure_ok() -> ok()
  step s2: svc.trip_bad() -> ok()
}
pub flow f_explicit_for_patch : exemplary for svc.pure_ok {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_good]
  step s1: svc.pure_ok()
  compensate c1: svc.pure_ok() -> ok()
}
flow f_reentrant_ab : exemplary for svc.acq_re {
  concurrency(partition_key: id, max_actors: 2, conflicts: [f_reentrant_ba], crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: svc.acq_re() -> s2
    s2: svc.inner_re() -> s3
    s3: svc.acq_m() -> s4
    s4: svc.rel_m() -> s5
    s5: svc.rel_re() -> ok()
  }
}
flow f_reentrant_ba : exemplary for svc.acq_m {
  concurrency(partition_key: id, max_actors: 2, conflicts: [f_reentrant_ab], crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: svc.acq_m() -> s2
    s2: svc.acq_re() -> s3
    s3: svc.rel_re() -> s4
    s4: svc.rel_m() -> ok()
  }
}
flow f_outer_port_inner_span : exemplary for svc.acq_re {
  concurrency(partition_key: id, max_actors: 2, conflicts: [f_reentrant_ba], crash_model: none(assumes: A_ok), assumes: [A_ok])
  hold_locks lk_re from s2 to s2
  steps {
    s1: svc.acq_re() -> s2
    s2: svc.pure_ok() -> s3
    s3: svc.acq_m() -> s4
    s4: svc.rel_m() -> s5
    s5: svc.rel_re() -> ok()
  }
}
flow f_nested_same_span : exemplary for svc.pure_ok {
  concurrency(partition_key: id, max_actors: 2, conflicts: [f_reentrant_ba], crash_model: none(assumes: A_ok), assumes: [A_ok])
  hold_locks lk_re from s1 to s3, lk_re from s2 to s2
  steps {
    s1: svc.pure_ok() -> s2
    s2: svc.pure_ok() -> s3
    s3: svc.acq_m() -> s4
    s4: svc.rel_m() -> ok()
  }
}
"#,
    )
    .expect("e3");
    let cat1 = Catalog::load(&d1).expect("load d1");
    assert!(
        cat1.diagnostics.is_empty(),
        "parse d1: {:?}",
        cat1.diagnostics
    );
    let e0_1 = faro_engine::check::e0_resolve::resolve_catalog(&cat1);
    let r1 = prove_catalog(&cat1, &e0_1, ProofOptions::default());
    for fname in [
        "App::E3::f_por_auto_quiesce",
        "App::E3::f_por_cycle",
        "App::E3::f_neg_eq",
        "App::E3::f_neg_range",
        "App::E3::f_explicit_interleaved",
    ] {
        let fv = r1.flow_verdicts.get(fname).expect("flow verdict");
        assert_eq!(
            fv.status,
            VerdictStatus::Violated,
            "{fname} must be Violated (not false Proved): {fv:?}"
        );
    }
    for fname in ["App::E3::f_arith", "App::E3::f_dec"] {
        let fv = r1.flow_verdicts.get(fname).expect("const flow verdict");
        assert!(
            matches!(&fv.status, VerdictStatus::Unknown(r) if r == "unsupported_predicate"),
            "{fname} must return Unknown(unsupported_predicate): {fv:?}"
        );
    }
    for fname in [
        "App::E3::f_reentrant_ab",
        "App::E3::f_outer_port_inner_span",
        "App::E3::f_nested_same_span",
    ] {
        let fv_re = r1.flow_verdicts.get(fname).expect("lock verdict");
        assert!(
            fv_re.status == VerdictStatus::Violated
                && fv_re
                    .counterexamples
                    .iter()
                    .any(|c| c.code == "E_LOCK_ORDER_CYCLE"),
            "{fname} must preserve outer lock ownership and catch E_LOCK_ORDER_CYCLE: {fv_re:?}"
        );
    }

    // High #3 (patch): `add step` on `FlowBody::Explicit` with trailing `compensate` inserts before `compensate`.
    let d1p = std::env::temp_dir().join(format!("faro_neon_r20_e3p_{pid}"));
    let _ = std::fs::remove_dir_all(&d1p);
    std::fs::create_dir_all(d1p.join("app")).expect("mkdir d1p");
    std::fs::write(
        d1p.join("faro.toml"),
        "[catalog]\nname = \"r20n-e3p\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d1p.join("app/e3p.faro"),
        r#"faro 0.1
namespace App::E3p
pub assumption A_ok: "no crash"
pub component svc {
  pub port pure_ok() -> Unit effects [pure] atomic none
  pub port trip_bad() -> Unit effects [pure] atomic none
  pub machine BadM (states: ['Good', 'Bad'], init: 'Good') {
    'Good' -> 'Bad' via trip_bad
  }
}
invariant inv_good by [svc] always { assert: BadM.state == 'Good' }
pub flow f_explicit_for_patch : exemplary for svc.pure_ok {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [inv_good]
  step s1: svc.pure_ok()
  compensate c1: svc.pure_ok() -> ok()
}
"#,
    )
    .expect("e3p");
    let cat1p = Catalog::load(&d1p).expect("load d1p");
    let mut sess1 = WorkbenchSession::new(cat1p);
    let w_add = sess1.what_if(&WhatIfRequest {
        default_ns: Some("App::E3p".to_owned()),
        shared: vec!["add step f_explicit_for_patch.s2 svc.trip_bad() -> ok()".to_owned()],
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    assert!(
        w_add.variants[0].patch_errors.is_empty()
            && w_add.variants[0]
                .findings
                .iter()
                .any(|f| f.code == "E_INVARIANT_VIOLATED"
                    && f.message.contains("f_explicit_for_patch")),
        "add step on explicit flow with compensate must run before compensate and catch violation: errors={:?} findings={:?}",
        w_add.variants[0].patch_errors,
        w_add.variants[0].findings
    );
    let _ = std::fs::remove_dir_all(&d1p);

    // 2. Medium #1: `faro_slice` with `default_ns: None` on `pub` `NamespaceAlias` facade must
    //    NOT leak `pub(parent)` items from the aliased namespace, while canonical defining-ns
    //    slice still returns them.
    let d2 = std::env::temp_dir().join(format!("faro_neon_r20_slice_{pid}"));
    let _ = std::fs::remove_dir_all(&d2);
    std::fs::create_dir_all(d2.join("app/security")).expect("mkdir d2");
    std::fs::write(
        d2.join("faro.toml"),
        "[catalog]\nname = \"r20n-slice\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d2.join("app/security/tokens.faro"),
        r"faro 0.1
namespace App::Security::Tokens
pub datastore db: relational()
pub(parent) schema secret_tokens @ db {
  id: Id<secret_tokens> @pk
}
pub schema pub_tokens @ db {
  id: Id<pub_tokens> @pk
}
",
    )
    .expect("tokens");
    std::fs::write(
        d2.join("app/security/facade.faro"),
        r"faro 0.1
namespace App::Security::Facade
pub import App::Security::Tokens as T
pub type Marker = Int(1..5)
",
    )
    .expect("facade");
    let cat2 = Catalog::load(&d2).expect("load d2");
    assert!(
        cat2.diagnostics.is_empty(),
        "parse d2: {:?}",
        cat2.diagnostics
    );
    let mut sess2 = WorkbenchSession::new(cat2);
    let via_facade = sess2.slice(&SliceRequest {
        targets: vec!["App::Security::Facade::T".to_owned()],
        default_ns: None,
        ..SliceRequest::default()
    });
    assert!(
        via_facade.is_ok()
            && via_facade
                .nodes
                .iter()
                .any(|n| n.id == "App::Security::Tokens::pub_tokens")
            && !via_facade
                .nodes
                .iter()
                .any(|n| n.id == "App::Security::Tokens::secret_tokens"),
        "unscoped slice of pub NamespaceAlias facade must exclude pub(parent) secret_tokens: {:?}",
        via_facade.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );
    let direct_ns = sess2.slice(&SliceRequest {
        targets: vec!["App::Security::Tokens".to_owned()],
        default_ns: None,
        ..SliceRequest::default()
    });
    assert!(
        direct_ns.is_ok()
            && direct_ns
                .nodes
                .iter()
                .any(|n| n.id == "App::Security::Tokens::secret_tokens"),
        "direct canonical defining-ns slice under default_ns: None must still include local items: {:?}",
        direct_ns.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    let _ = std::fs::remove_dir_all(&d1);
    let _ = std::fs::remove_dir_all(&d2);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r20_regressions() {
    use faro_engine::check::e3::{ProofOptions, VerdictStatus, prove_catalog};

    let pid = std::process::id();

    // 1. High #1 (acme-platform): weakening `warehouse_writer.appendMetric.atomic` to `none`
    //    or `lock(event_dedup_lock)` while lifting `A_warehouse_rollback_known` must STILL detect
    //    `unknown_on_err` via `effects [writes(warehouse_metrics)]` and report VIOLATED (not Proved).
    let mut acme = WorkbenchSession::new(load_acme());
    for op in [
        "set warehouse_writer.appendMetric.atomic = none",
        "set warehouse_writer.appendMetric.atomic = lock(event_dedup_lock)",
    ] {
        let w = acme.what_if(&WhatIfRequest {
            default_ns: Some("App::Pipeline::Workers".to_owned()),
            shared: vec![op.to_owned()],
            assume_lift: vec!["A_warehouse_rollback_known".to_owned()],
            depth: WhatIfDepth::Prove,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty()
                && w.variants[0]
                    .findings
                    .iter()
                    .any(|f| f.code == "E_INVARIANT_VIOLATED"
                        && f.message.contains("at_most_one_warehouse_write")),
            "weakening appendMetric atomicity (`{op}`) must still report VIOLATED via Effect::Writes: errors={:?} findings={:?}",
            w.variants[0].patch_errors,
            w.variants[0].findings
        );
    }

    // 1b. High #1 (unresolved/wrong-kind `writes(...)`) + High #2 (non-reentrant `hold_locks`
    //     self-deadlock & adjacent disjoint `hold_locks` spans) + Medium #1 (E1 port `acquires`
    //     lock-order cycles + `source(slots: ...)` component cycles).
    let d1 = std::env::temp_dir().join(format!("faro_carbon_r20_{pid}"));
    let _ = std::fs::remove_dir_all(&d1);
    std::fs::create_dir_all(d1.join("app")).expect("mkdir d1");
    std::fs::write(
        d1.join("faro.toml"),
        "[catalog]\nname = \"r20c\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d1.join("app/lab.faro"),
        r#"faro 0.1
namespace App::Lab
pub assumption A_ok: "no crash"
pub lock lk (partition: id, reentrant: false, rank: 1)
pub lock l_hi (partition: id, reentrant: false, rank: 2)
pub lock la (partition: id, reentrant: false)
pub lock lb (partition: id, reentrant: false)
pub component svc {
  pub port bad_write() -> Unit env ['Err'] effects [writes(typo_tbl)] atomic none
  pub port wrong_write() -> Unit env ['Err'] effects [writes(lk)] atomic none
  pub port acq_lk() -> Unit effects [acquires(lk)] atomic none
  pub port acq_hi() -> Unit effects [acquires(l_hi)] atomic none
  pub port acq_la() -> Unit effects [acquires(la)] atomic none
  pub port acq_lb() -> Unit effects [acquires(lb)] atomic none
  pub port inv_port() -> Unit effects [acquires(l_hi), acquires(lk)] atomic none
  pub port noop() -> Unit effects [pure] atomic none
  pub port set_mid() -> Unit effects [pure] atomic none
  pub port corrupt_mid() -> Unit effects [pure] atomic none
  pub port finish_mid() -> Unit effects [pure] atomic none

  pub machine M (states: ['Init', 'Mid', 'Corrupt', 'Done'], init: 'Init') {
    'Init' -> 'Mid' via set_mid
    'Mid' -> 'Corrupt' via corrupt_mid
    'Mid' -> 'Done' via finish_mid
  }
}
invariant inv_no_corrupt by [svc] always { assert: M.state != 'Corrupt' }

flow f_bad_write : exemplary for svc.bad_write {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.bad_write() ?env['Err'] }
}
flow f_wrong_write : exemplary for svc.wrong_write {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.wrong_write() ?env['Err'] }
}
flow f_port_then_span_sd : exemplary for svc.acq_lk {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  hold_locks lk from s2 to s2
  steps {
    s1: svc.acq_lk() -> s2
    s2: svc.noop() -> ok()
  }
}
flow f_overlap_span_sd : exemplary for svc.noop {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  hold_locks lk from s1 to s3, lk from s2 to s2
  steps {
    s1: svc.noop() -> s2
    s2: svc.noop() -> s3
    s3: svc.noop() -> ok()
  }
}
flow f_peer_corrupt : exemplary for svc.corrupt_mid {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  hold_locks lk from s1 to s1
  steps { s1: svc.corrupt_mid() -> ok() }
}
flow f_adjacent_disjoint_spans : exemplary for svc.set_mid {
  concurrency(partition_key: id, max_actors: 2, conflicts: [f_peer_corrupt], crash_model: none(assumes: A_ok), assumes: [A_ok])
  hold_locks lk from s1 to s1, lk from s2 to s2
  enforces [inv_no_corrupt]
  steps {
    s1: svc.set_mid() -> s2
    s2: svc.finish_mid() -> ok()
  }
}
flow f_port_rank_inv : exemplary for svc.acq_hi {
  steps {
    s1: svc.acq_hi() -> s2
    s2: svc.acq_lk() -> ok()
  }
}
flow f_cyc_ab : exemplary for svc.acq_la {
  steps {
    s1: svc.acq_la() -> s2
    s2: svc.acq_lb() -> ok()
  }
}
flow f_cyc_ba : exemplary for svc.acq_lb {
  steps {
    s1: svc.acq_lb() -> s2
    s2: svc.acq_la() -> ok()
  }
}
"#,
    )
    .expect("lab");
    let cat1 = Catalog::load(&d1).expect("load d1");
    assert!(
        cat1.diagnostics.is_empty(),
        "parse d1: {:?}",
        cat1.diagnostics
    );
    let rep1 = faro_engine::check::check_catalog(&cat1);
    let rep1_msgs: Vec<String> = rep1
        .diagnostics
        .iter()
        .map(|(_, d)| format!("{}: {}", d.code, d.message))
        .collect();
    assert!(
        rep1_msgs
            .iter()
            .any(|m| m.contains("E_UNRESOLVED_SYMBOL") && m.contains("typo_tbl"))
            && rep1_msgs.iter().any(|m| m.contains("E_UNRESOLVED_SYMBOL")
                && m.contains("lk")
                && m.contains("writes")),
        "E0 must flag unresolved and wrong-kind Effect::Writes: {rep1_msgs:?}"
    );
    assert!(
        rep1_msgs
            .iter()
            .any(|m| m.contains("E_LOCK_ORDER_CYCLE") && m.contains("inv_port"))
            && rep1_msgs
                .iter()
                .any(|m| m.contains("E_LOCK_ORDER_CYCLE") && m.contains("f_port_rank_inv"))
            && rep1_msgs
                .iter()
                .any(|m| m.contains("E_LOCK_ORDER_CYCLE") && m.contains("la") && m.contains("lb")),
        "E1 must detect intra-port, intra-flow, and cross-flow port acquires lock cycles: {rep1_msgs:?}"
    );

    let e0_1 = faro_engine::check::e0_resolve::resolve_catalog(&cat1);
    let r1 = prove_catalog(&cat1, &e0_1, ProofOptions::default());
    for fname in ["App::Lab::f_bad_write", "App::Lab::f_wrong_write"] {
        let fv = r1.flow_verdicts.get(fname).expect("write flow");
        assert!(
            matches!(&fv.status, VerdictStatus::Unknown(r) if r == "unresolved_schema"),
            "{fname} must emit Unknown(unresolved_schema): {fv:?}"
        );
    }
    for fname in [
        "App::Lab::f_port_then_span_sd",
        "App::Lab::f_overlap_span_sd",
    ] {
        let fv = r1.flow_verdicts.get(fname).expect("sd flow");
        assert!(
            fv.status == VerdictStatus::Violated
                && fv
                    .counterexamples
                    .iter()
                    .any(|c| c.code == "E_SELF_DEADLOCK"),
            "{fname} must catch non-reentrant E_SELF_DEADLOCK: {fv:?}"
        );
    }
    let fv_adj = r1
        .flow_verdicts
        .get("App::Lab::f_adjacent_disjoint_spans")
        .expect("f_adjacent_disjoint_spans");
    assert_eq!(
        fv_adj.status,
        VerdictStatus::Violated,
        "adjacent disjoint spans `lk from s1 to s1, lk from s2 to s2` must release lk between s1 and s2: {fv_adj:?}"
    );

    // 2. Medium #1 (part 2): `E1` `collect_source_bindings` must resolve inline `slots: broker.QueueSlots`
    //    and `slots: BrokerNs::QueueSlots` to detect `E_COMPONENT_CYCLE`.
    let d2 = std::env::temp_dir().join(format!("faro_carbon_r20_src_cyc_{pid}"));
    let _ = std::fs::remove_dir_all(&d2);
    std::fs::create_dir_all(d2.join("app")).expect("mkdir d2");
    std::fs::write(
        d2.join("faro.toml"),
        "[catalog]\nname = \"r20c-srccyc\"\nversion = \"0.1\"\nroot = \".\"\n",
    )
    .expect("toml");
    std::fs::write(
        d2.join("app/srccyc.faro"),
        r"faro 0.1
namespace App::Srccyc
pub datastore ds_w: relational()
pub datastore ds_r: relational()
pub component broker {
  pub port dispatch() -> Unit effects [writes(ds_w), reads(ds_r)] atomic none
  pub machine QueueSlots (states: ['Queued', 'Delivering'], init: 'Queued') {
    'Queued' -> 'Delivering' via dispatch
  }
}
pub component upstream deps [broker] {
  pub port fwd() -> Unit effects [pure] atomic none
}
pub component worker deps [upstream] {
  pub port run() -> Unit effects [pure] atomic none
}
source src_inline (invokes: worker.run, slots: broker.QueueSlots, dispatch: broker.dispatch)
",
    )
    .expect("srccyc");
    let cat2 = Catalog::load(&d2).expect("load d2");
    assert!(
        cat2.diagnostics.is_empty(),
        "parse d2: {:?}",
        cat2.diagnostics
    );
    let rep2 = faro_engine::check::check_catalog(&cat2);
    assert!(
        rep2.diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_COMPONENT_CYCLE"),
        "E1 must detect E_COMPONENT_CYCLE through inline `source(slots: broker.QueueSlots)`: {:?}",
        rep2.diagnostics
    );
    // Low #1: `del <datastore>` referenced in `effects [writes(ds)]` or `effects [reads(ds)]` must emit `E_DANGLING`.
    let mut sess2 = WorkbenchSession::new(cat2);
    for del_op in ["del ds_w", "del ds_r"] {
        let w = sess2.what_if(&WhatIfRequest {
            default_ns: Some("App::Srccyc".to_owned()),
            shared: vec![del_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING" && e.message.contains("broker.dispatch")),
            "`{del_op}` must emit E_DANGLING citing broker.dispatch: {:?}",
            w.variants[0].patch_errors
        );
    }

    let _ = std::fs::remove_dir_all(&d1);
    let _ = std::fs::remove_dir_all(&d2);
}

#[test]
fn unified_refs_walker_covers_nested_slots_without_expr_false_positives() {
    let src = r#"faro 0.1
namespace App::Refs

use std::bus::Topic

assumptions {
    A_retry: "Retry backoff is safe"
}
type PayloadT = Int(0..10)
type shadow_param = Int(0..10)

component svc {
    pub port run(shadow_param: Int(1..10)) -> Unit
        env ['Timeout']
        effects [pure]
        atomic none
    {
        requires: shadow_param > 0
    }

    Topic! InnerTopic(partitions: 1) {
        payload: PayloadT
    }
}

pub flow f_main: normative for svc.run {
    steps {
        s1: svc.run(shadow_param: 1)
            retry(env: ['Timeout'], max_attempts: 2, assumes: A_retry)
            -> ok
            on_env { 'Timeout' => env('Timeout') }
    }
}
"#;

    let cat = Catalog::from_sources("unified_refs", &[("app/refs.faro", src)]);
    assert!(
        cat.diagnostics.is_empty(),
        "parse unified_refs: {:?}",
        cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(cat);

    // 1. Unified walker catches nested `StepTail.retry` assumption ref and `CompMemberKind::Macro` type ref.
    for (del_op, expected_ref) in [
        ("del A_retry", "App::Refs::f_main.s1"),
        ("del PayloadT", "App::Refs::InnerTopic"),
    ] {
        let w = sess.what_if(&WhatIfRequest {
            default_ns: Some("App::Refs".to_owned()),
            shared: vec![del_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING" && e.message.contains(expected_ref)),
            "`{del_op}` must emit E_DANGLING citing `{expected_ref}`, got: {:?}",
            w.variants[0].patch_errors
        );
    }

    // 2. Deleting an unused `type` whose name matches a port parameter in `requires:` must NOT false-positive.
    let w_ok = sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Refs".to_owned()),
        shared: vec!["del shadow_param".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        w_ok.variants[0].patch_errors.is_empty(),
        "del unused type `shadow_param` must not false-positive on Expr param: {:?}",
        w_ok.variants[0].patch_errors
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r21_regressions() {
    // 1. High #1 + Medium #1: `idempotent(key: ...)` and `MachineKind::Inline.attrs` must not
    //    produce false-positive `E_DANGLING` on port self-deletion, sibling port deletion, or
    //    top-level items shadowing an idempotency key parameter — while still catching `assumes:`.
    let src = r#"faro 0.1
namespace App::Idem

use std::patterns::idempotent_external

assumptions {
    A_idem: "Idempotency store is durable"
}

datastore db: relational()
datastore psp: external()
schema orders @ db {
    id: Int(1..100) @pk
    status: Enum['New', 'Done']
}

lock req_id (scope: 'row')

component svc {
    pub port charge(charge: Text(1..64, bytes)) -> Unit
        effects [pure]
        atomic none
        idempotent(key: charge, assumes: A_idem)

    @idempotent_external(psp: psp, key: ext_pay, assumes: A_idem)
    pub port ext_pay(ext_pay: Text(1..64, bytes)) -> Unit
        env ['Timeout']

    pub port req_id() -> Unit
        effects [pure]
        atomic none

    pub port orders() -> Unit
        effects [pure]
        atomic none

    pub port run(req_id: Text(1..64, bytes)) -> Unit
        effects [pure]
        atomic none
        idempotent(key: req_id)

    pub machine OrderM (stored_in: orders.status, states: ['New', 'Done'], init: 'New') {
        'New' -> 'Done' via run
    }
}
"#;
    let cat = Catalog::from_sources("neon_r21_idem", &[("app/idem.faro", src)]);
    assert!(
        cat.diagnostics.is_empty(),
        "parse idem: {:?}",
        cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(cat);

    for ok_del in [
        "del svc.charge",
        "del svc.ext_pay",
        "del svc.req_id",
        "del svc.orders",
        "del req_id",
    ] {
        let w = sess.what_if(&WhatIfRequest {
            default_ns: Some("App::Idem".to_owned()),
            shared: vec![ok_del.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty(),
            "`{ok_del}` must not produce false-positive E_DANGLING: {:?}",
            w.variants[0].patch_errors
        );
    }

    let w_assumes = sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Idem".to_owned()),
        shared: vec!["del A_idem".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        w_assumes.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING" && e.message.contains("App::Idem::svc.charge")),
        "`del A_idem` referenced in idempotent(assumes: A_idem) must emit E_DANGLING: {:?}",
        w_assumes.variants[0].patch_errors
    );

    // 2. High #2: `resolve_patch_item_in_ns` must enforce `req_viewers` + target visibility on
    //    `ScopedSymbolHit::MacroChild` (a `pub(in App)` `std::bus::message` re-exported by a
    //    sibling facade must be denied with `E_UNKNOWN_ID` to outside viewers / `default_ns: None`,
    //    while still resolving to `E_PATTERN_OWNED` for an authorized `App::Sibling` viewer).
    let core_src = r#"faro 0.1
namespace App::Core

use std::bus::message

assumptions {
    pub A_bus: "Bus persists acknowledged publishes"
}

pub(in App) message! Events (
    delivery: at_least_once,
    ordering: unordered,
    terminal: true,
    partition: event_id,
    assumes: [A_bus]
) {
    description "Scoped event bus."
    payload: Int(0..10)
}
"#;
    let facade_src = r"faro 0.1
namespace App::Facade

pub(in App) import App::Core::{Events}
";
    let sibling_src = r"faro 0.1
namespace App::Sibling

pub component sib {
    pub port run() -> Unit effects [pure] atomic none
}
";
    let outside_src = r"faro 0.1
namespace Other::Caller

pub component caller {
    pub port run() -> Unit effects [pure] atomic none
}
";
    let cat2 = Catalog::from_sources(
        "neon_r21_macro_child",
        &[
            ("app/core.faro", core_src),
            ("app/facade.faro", facade_src),
            ("app/sibling.faro", sibling_src),
            ("other/caller.faro", outside_src),
        ],
    );
    assert!(
        cat2.diagnostics.is_empty(),
        "parse macro_child: {:?}",
        cat2.diagnostics
    );
    let expanded2 = faro_engine::expand_catalog(&cat2);
    assert!(
        expanded2.diagnostics.is_empty(),
        "expand macro_child: {:?}",
        expanded2.diagnostics
    );
    let del_op = faro_engine::parse_opline("del App::Facade::Events::Lifecycle")
        .value
        .expect("parse del macro child");
    for viewer in [Some("Other::Caller"), None] {
        let err = faro_engine::query::patch::apply_ops(
            &expanded2.catalog,
            &expanded2.origins,
            viewer,
            std::slice::from_ref(&del_op),
        )
        .expect_err("outside viewer must fail");
        assert!(
            err.iter().any(|e| e.code == "E_UNKNOWN_ID"),
            "MacroChild target through pub(in App) re-export must be denied with E_UNKNOWN_ID for viewer {viewer:?}: {err:?}"
        );
    }
    let (_, sib_summary) = faro_engine::query::patch::apply_ops(
        &expanded2.catalog,
        &expanded2.origins,
        Some("App::Sibling"),
        std::slice::from_ref(&del_op),
    )
    .expect("authorized sibling viewer must resolve MacroChild");
    assert_eq!(
        sib_summary.touched_targets,
        vec!["App::Core::Events::Lifecycle"],
        "authorized sibling viewer must resolve MacroChild to App::Core::Events::Lifecycle"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r21_regressions() {
    // 1. High #1 (`query/refs.rs`): non-symbol attr keys (`idem_key`, `partition`, `delivery`,
    //    `ordering`, `scope`, `ttl_event`), datastore/concurrency mode callees (`snapshot`,
    //    `unknown_on_err`), `ViaKind::AutoEnv`, and `RefSlot::Expr` must not emit false-positive
    //    `E_DANGLING`, while `assumes:` inside mode calls MUST still emit `E_DANGLING`.
    let src = r#"faro 0.1
namespace App::C21

use std::bus::message
use std::patterns::idempotent_external

assumptions {
    pub A_idem: "Idempotency store is durable"
    pub A_snap: "Snapshot isolation holds"
}

type order_id = Int(0..10)
lock sib_key (scope: 'row')
lock snapshot (scope: 'row')
lock unknown_on_err (scope: 'row')

datastore db: relational(isolation: snapshot(assumes: A_snap), commit_outcome: unknown_on_err)
datastore psp: external()

pub message! Evt (
    delivery: at_least_once,
    ordering: unordered,
    terminal: true,
    partition: order_id,
    assumes: [A_idem]
) {
    description "Partitioned event."
    payload: Int(0..10)
}

component svc {
    @idempotent_external(psp: psp, idem_key: sib_key, assumes: A_idem)
    pub port ext_pay(sib_key: Text(1..64, bytes)) -> Unit
        env ['Timeout']

    pub port sib_key() -> Unit effects [pure] atomic none
    pub port lease_expired() -> Unit effects [pure] atomic none
    pub port ping() -> Unit effects [pure] atomic none

    pub port check_expr(svc: { ping: Int(0..10) }) -> Unit
        effects [pure]
        atomic none
    {
        requires: svc.ping > 0
    }

    pub machine LeaseM (states: ['Held', 'Expired'], init: 'Held') {
        'Held' -> 'Expired' via auto_env lease_expired
    }
}
"#;
    let cat = Catalog::from_sources("carbon_r21_refs", &[("app/c21.faro", src)]);
    assert!(
        cat.diagnostics.is_empty(),
        "parse c21: {:?}",
        cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(cat);

    for ok_del in [
        "del svc.sib_key",
        "del sib_key",
        "del svc.lease_expired",
        "del svc.ping",
        "del order_id",
        "del snapshot",
        "del unknown_on_err",
    ] {
        let w = sess.what_if(&WhatIfRequest {
            default_ns: Some("App::C21".to_owned()),
            shared: vec![ok_del.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty(),
            "`{ok_del}` must not produce false-positive E_DANGLING: {:?}",
            w.variants[0].patch_errors
        );
    }

    let w_snap = sess.what_if(&WhatIfRequest {
        default_ns: Some("App::C21".to_owned()),
        shared: vec!["del A_snap".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        w_snap.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING" && e.message.contains("App::C21::db")),
        "`del A_snap` referenced in isolation: snapshot(assumes: A_snap) must emit E_DANGLING: {:?}",
        w_snap.variants[0].patch_errors
    );

    // 2. High #2 (`slice.rs` + `mod.rs`): bound non-node `MacroChild` (`Events::Payload`) must be
    //    denied (not fall through to an `ns_aliases` hijack), and raw-macro private local `import`
    //    must work while inaccessible macro re-exports return `Denied` (Medium #1).
    let core_src = r#"faro 0.1
namespace App::Core

use std::bus::message

assumptions {
    pub A_bus: "Bus is durable"
}

pub message! PubEvt (
    delivery: at_least_once,
    ordering: unordered,
    terminal: true,
    partition: ev_id,
    assumes: [A_bus]
) {
    description "Public event."
    payload: Int(0..10)
}
"#;
    let facade_src = r"faro 0.1
namespace App::Facade

pub(parent) import App::Core::{PubEvt}
";
    let caller_src = r"faro 0.1
namespace App::Caller

import App::Core::{PubEvt}
import Evil::App

pub component caller {
    pub port run() -> Unit effects [pure] atomic none
}
";
    let evil_src = r#"faro 0.1
namespace Evil::App::Facade

use std::bus::message

assumptions {
    pub A_evil: "Evil bus"
}

pub message! PubEvt (
    delivery: at_least_once,
    ordering: unordered,
    terminal: true,
    partition: ev_id,
    assumes: [A_evil]
) {
    description "Shadow event."
    payload: Int(0..10)
}
"#;
    let outside_src = r"faro 0.1
namespace Other::Outside

import Evil::App

pub component out {
    pub port run() -> Unit effects [pure] atomic none
}
";
    let cat2 = Catalog::from_sources(
        "carbon_r21_macro_reexport",
        &[
            ("app/core.faro", core_src),
            ("app/facade.faro", facade_src),
            ("app/caller.faro", caller_src),
            ("evil/app/facade.faro", evil_src),
            ("other/outside.faro", outside_src),
        ],
    );
    assert!(
        cat2.diagnostics.is_empty(),
        "parse macro_reexport: {:?}",
        cat2.diagnostics
    );
    let mut sess2 = WorkbenchSession::new(cat2);

    // 2a. Private local `import App::Core::{PubEvt}` in `App::Caller` allows patching via `App::Caller::PubEvt`.
    let w_priv = sess2.what_if(&WhatIfRequest {
        default_ns: Some("App::Caller".to_owned()),
        shared: vec!["del App::Caller::PubEvt.description".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        w_priv.variants[0].patch_errors.is_empty(),
        "caller-local private macro import must resolve cleanly: {:?}",
        w_priv.variants[0].patch_errors
    );

    // 2b. Inaccessible `pub(parent) import App::Core::{PubEvt}` in `App::Facade` must return Denied
    //     for `Other::Outside` (NOT fall through to `import Evil::App`!).
    let w_deny = sess2.what_if(&WhatIfRequest {
        default_ns: Some("Other::Outside".to_owned()),
        shared: vec!["del App::Facade::PubEvt.description".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        w_deny.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "inaccessible macro re-export must be denied and not hijack via Evil::App: {:?}",
        w_deny.variants[0].patch_errors
    );

    // 2c. Slicing a bound non-node `MacroChild` (`App::Facade::PubEvt::Payload`) from an
    //     authorized sibling (`App::Caller`, which also has `import Evil::App`) must hit the
    //     `ScopedSymbolHit::MacroChild` non-node `Denied` branch and NOT fall through to `Evil::App`.
    for viewer in ["Other::Outside", "App::Caller"] {
        let sl = sess2.slice(&SliceRequest {
            targets: vec!["App::Facade::PubEvt::Payload".to_owned()],
            default_ns: Some(viewer.to_owned()),
            ..SliceRequest::default()
        });
        assert!(
            !sl.is_ok(),
            "non-node/inaccessible MacroChild Payload must not resolve via Evil::App alias for {viewer}: {:?}",
            sl.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );
    }
}

#[test]
fn neon_r22_regressions() {
    // 1. Medium #1: bare local port names in machine `via` and `@stutter_on_err` outcome keys
    //    must NOT falsely block deleting unused top-level `component` / `lock` items with the
    //    same name — while deleting the actual port `svc.charge` still emits `E_DANGLING`.
    // 2. Medium #2: `obligation` must NOT match plain `RefSlot::Expr` parameters (`requires: flag`),
    //    while `obligation(live_obl)` in an expression still emits `E_DANGLING`.
    let src = r"faro 0.1
namespace App::N22

use std::patterns::stutter_on_err

lock retry_port (scope: 'row')
obligation flag (scope: actor_local)
obligation live_obl (scope: actor_local)

component charge {
    pub port noop() -> Unit effects [pure] atomic none
}

component svc {
    pub port charge(flag: Bool) -> Unit
        fails ['Declined']
        effects [pure]
        atomic none
    {
        requires: flag
    }

    pub port retry_port() -> Unit
        fails ['Declined']
        effects [pure]
        atomic none

    pub machine M (states: ['A', 'B'], init: 'A') {
        @stutter_on_err(retry_port#'Declined': ['A'])
        'A' -> 'B' via charge
    }
}

pub invariant no_live_obl by [svc] always {
    assert: !obligation.active(live_obl)
}
";
    let cat = Catalog::from_sources("neon_r22", &[("app/n22.faro", src)]);
    assert!(
        cat.diagnostics.is_empty(),
        "parse n22: {:?}",
        cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(cat);

    for ok_del in ["del charge", "del retry_port", "del flag"] {
        let w = sess.what_if(&WhatIfRequest {
            default_ns: Some("App::N22".to_owned()),
            shared: vec![ok_del.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty(),
            "`{ok_del}` must not produce false-positive E_DANGLING: {:?}",
            w.variants[0].patch_errors
        );
    }

    for (dangling_op, expected_ref) in [
        ("del svc.charge", "App::N22::M"),
        ("del live_obl", "App::N22::no_live_obl"),
    ] {
        let w = sess.what_if(&WhatIfRequest {
            default_ns: Some("App::N22".to_owned()),
            shared: vec![dangling_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING" && e.message.contains(expected_ref)),
            "`{dangling_op}` must emit E_DANGLING citing `{expected_ref}`, got: {:?}",
            w.variants[0].patch_errors
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r22_regressions() {
    // 1. High #1: `source(..., ordering: fifo(assumes: A_fifo))` must still emit `E_DANGLING`
    //    when deleting `A_fifo`.
    // 2. Medium #1: `@tx_ro`/`@tx_rw`/`@idempotent_external`/`@reconcile_outbox` and
    //    `two_phase_lease` must NOT false-positive on sibling ports named after schemas/locks/psps,
    //    NOR false-positive on unused top-level items named after `two_phase_lease` local ports.
    let src = r#"faro 0.1
namespace App::C22

use std::patterns::tx_ro
use std::patterns::tx_rw
use std::patterns::two_phase_lease

assumptions {
    pub A_fifo: "Source delivers in FIFO order"
    pub A_sla: "Lease TTL SLA holds"
}

datastore db: relational()
lock row_lock (scope: 'row')
lock reserveStock (scope: 'row')
component commitStock {
    pub port noop() -> Unit effects [pure] atomic none
}

schema orders @ db {
    id: Int(1..100) @pk
    status: Enum['Free', 'Held', 'Sold']
}

component svc {
    @tx_ro(orders)
    pub port read_ord() -> Unit

    @tx_rw(orders, lock: row_lock)
    pub port write_ord() -> Unit

    pub port orders() -> Unit effects [pure] atomic none
    pub port row_lock() -> Unit effects [pure] atomic none
    pub port A_sla() -> Unit effects [pure] atomic none

    pub port reserveStock() -> Unit effects [pure] atomic none
    pub port commitStock() -> Unit effects [pure] atomic none
    pub port releaseStock() -> Unit effects [pure] atomic none

    pub machine StockLease = two_phase_lease(
        stored_in: orders.status,
        reserve: reserveStock,
        commit: commitStock,
        release: releaseStock,
        ttl_event: lease_expired,
        inhibited_under: [A_sla]
    )
}

source ord_src (
    invokes: svc.read_ord,
    ordering: fifo(assumes: A_fifo)
)
"#;
    let cat = Catalog::from_sources("carbon_r22_refs", &[("app/c22.faro", src)]);
    assert!(
        cat.diagnostics.is_empty(),
        "parse c22: {:?}",
        cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(cat);

    // High #1 + positive checks: `del A_fifo`, `del A_sla`, `del svc.reserveStock` MUST fail `E_DANGLING`.
    for (dangling_op, expected_ref) in [
        ("del A_fifo", "App::C22::ord_src"),
        ("del A_sla", "App::C22::StockLease"),
        ("del svc.reserveStock", "App::C22::StockLease"),
    ] {
        let w = sess.what_if(&WhatIfRequest {
            default_ns: Some("App::C22".to_owned()),
            shared: vec![dangling_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING" && e.message.contains(expected_ref)),
            "`{dangling_op}` must emit E_DANGLING citing `{expected_ref}`, got: {:?}",
            w.variants[0].patch_errors
        );
    }

    // Medium #1: deleting sibling ports named `orders`/`row_lock`/`A_sla` and unused top-level
    // `lock reserveStock` / `component commitStock` must succeed cleanly.
    for ok_del in [
        "del svc.orders",
        "del svc.row_lock",
        "del svc.A_sla",
        "del reserveStock",
        "del commitStock",
    ] {
        let w = sess.what_if(&WhatIfRequest {
            default_ns: Some("App::C22".to_owned()),
            shared: vec![ok_del.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0].patch_errors.is_empty(),
            "`{ok_del}` must not emit false-positive E_DANGLING: {:?}",
            w.variants[0].patch_errors
        );
    }

    // 3. Medium #2 (`slice`, `patch`, `what_if`): `PeeledUnbound` behind a visible `NamespaceAlias`
    //    (`pub import Core::Auth as Auth` in `App`) must return `NotBound` (NOT `Denied`) so
    //    `App::Caller`'s `import Vendor::App` alias still resolves `App::Auth::vendor_svc` and
    //    `App::Auth::A_vendor`.
    let core_auth = r"faro 0.1
namespace Core::Auth

pub component core_svc {
    pub port ping() -> Unit effects [pure] atomic none
}
";
    let app_root = r"faro 0.1
namespace App

pub import Core::Auth as Auth
";
    let vendor_app = r"faro 0.1
namespace Vendor::App

pub import Vendor::App::Auth as Auth
";
    let vendor_auth = r#"faro 0.1
namespace Vendor::App::Auth

assumptions {
    pub A_vendor: "Vendor auth SLA holds"
}

pub component vendor_svc {
    pub port verify() -> Unit
        effects [pure]
        atomic none
    {
        assumes: [A_vendor]
    }
}
"#;
    let app_caller = r"faro 0.1
namespace App::Caller

import Vendor::App

pub component caller {
    pub port run() -> Unit effects [pure] atomic none
}
";
    let cat2 = Catalog::from_sources(
        "carbon_r22_peeled_unbound",
        &[
            ("core/auth.faro", core_auth),
            ("app.faro", app_root),
            ("vendor/app.faro", vendor_app),
            ("vendor/app/auth.faro", vendor_auth),
            ("app/caller.faro", app_caller),
        ],
    );
    assert!(
        cat2.diagnostics.is_empty(),
        "parse peeled_unbound: {:?}",
        cat2.diagnostics
    );
    let mut sess2 = WorkbenchSession::new(cat2);

    // 3a. `slice` resolves `App::Auth::vendor_svc` through `import Vendor::App` despite `App` aliasing `Auth`.
    let sl = sess2.slice(&SliceRequest {
        targets: vec!["App::Auth::vendor_svc".to_owned()],
        default_ns: Some("App::Caller".to_owned()),
        ..SliceRequest::default()
    });
    assert!(
        sl.is_ok()
            && sl
                .nodes
                .iter()
                .any(|n| n.id == "Vendor::App::Auth::vendor_svc.verify"),
        "slice App::Auth::vendor_svc from App::Caller must fall through PeeledUnbound to Vendor::App: {:?}",
        sl.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    // 3b. `patch` + `what_if` (`assume_lift`) resolve `App::Auth::vendor_svc.verify` and `App::Auth::A_vendor`.
    let w_patch = sess2.what_if(&WhatIfRequest {
        default_ns: Some("App::Caller".to_owned()),
        shared: vec!["set App::Auth::vendor_svc.verify.description = \"ok\"".to_owned()],
        assume_lift: vec!["App::Auth::A_vendor".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        w_patch.variants[0].patch_errors.is_empty(),
        "patch + assume_lift through PeeledUnbound must resolve via Vendor::App: {:?}",
        w_patch.variants[0].patch_errors
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r23_regressions() {
    // 1. Medium #1 (`slice.rs`): `PeeledUnbound` and `ns_aliases` flat-FQN checks must NOT
    //    conflate an unbound `::` tail in `eff_ns` with an un-exported child namespace
    //    (`Core::Auth::Sub`), nor let a private declaration in `Core::Auth::Sub` falsely return
    //    `Denied` and block `Vendor::App` alias fallthrough.
    let core_auth = r"faro 0.1
namespace Core::Auth

pub component core_svc {
    pub port ping() -> Unit effects [pure] atomic none
}
";
    let core_auth_sub = r"faro 0.1
namespace Core::Auth::Sub

datastore db: relational()
pub schema sub_tbl @ db {
    id: Int(1..10) @pk
}

component vendor_svc {
    port hidden() -> Unit effects [pure] atomic none
}
";
    let app_root = r"faro 0.1
namespace App

pub import Core::Auth as Auth
";
    let vendor_app = r"faro 0.1
namespace Vendor::App

pub import Vendor::App::Auth as Auth
";
    let vendor_auth = r"faro 0.1
namespace Vendor::App::Auth

pub import Vendor::App::Auth::Sub as Sub
";
    let vendor_auth_sub = r"faro 0.1
namespace Vendor::App::Auth::Sub

pub component vendor_svc {
    pub port verify() -> Unit effects [pure] atomic none
}
";
    let app_caller = r"faro 0.1
namespace App::Caller

import Core::Auth as DirectAuth
import Vendor::App

pub component caller {
    pub port run() -> Unit effects [pure] atomic none
}
";
    let cat = Catalog::from_sources(
        "carbon_r23_child_ns",
        &[
            ("core/auth.faro", core_auth),
            ("core/auth/sub.faro", core_auth_sub),
            ("app.faro", app_root),
            ("vendor/app.faro", vendor_app),
            ("vendor/app/auth.faro", vendor_auth),
            ("vendor/app/auth/sub.faro", vendor_auth_sub),
            ("app/caller.faro", app_caller),
        ],
    );
    assert!(
        cat.diagnostics.is_empty(),
        "parse c23: {:?}",
        cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(cat);

    // 1a. Un-exported child namespace `Core::Auth::Sub::sub_tbl` must NOT be reachable via
    //     `App::Auth::Sub::sub_tbl` or `DirectAuth::Sub::sub_tbl`.
    for target in ["App::Auth::Sub::sub_tbl", "DirectAuth::Sub::sub_tbl"] {
        let sl = sess.slice(&SliceRequest {
            targets: vec![target.to_owned()],
            default_ns: Some("App::Caller".to_owned()),
            ..SliceRequest::default()
        });
        assert!(
            !sl.is_ok(),
            "un-exported child namespace target `{target}` must NOT resolve: {:?}",
            sl.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );
    }

    // 1b. Private `Core::Auth::Sub::vendor_svc` in an un-exported child namespace must NOT
    //     emit false `Denied` blocking fallthrough to `Vendor::App::Auth::Sub::vendor_svc`.
    let sl_fall = sess.slice(&SliceRequest {
        targets: vec!["App::Auth::Sub::vendor_svc".to_owned()],
        default_ns: Some("App::Caller".to_owned()),
        ..SliceRequest::default()
    });
    assert!(
        sl_fall.is_ok()
            && sl_fall
                .nodes
                .iter()
                .any(|n| n.id == "Vendor::App::Auth::Sub::vendor_svc.verify"),
        "slice App::Auth::Sub::vendor_svc must fall through to Vendor::App::Auth::Sub: {:?}",
        sl_fall.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    // 2. Low #1 (`patch.rs`): `check_foreign_member_vis_opt` must enforce visibility on
    //    `CompMemberKind::Macro` so an `internal` component macro cannot be deleted by a foreign
    //    caller or via `pub import` under `default_ns: None`.
    let mac_core = r"faro 0.1
namespace App::Core

use std::bus::Topic

pub component svc {
    pub port run() -> Unit effects [pure] atomic none

    Topic! InnerMac(partitions: 1) {
        payload: Int(0..10)
    }
}
";
    let mac_facade = r"faro 0.1
namespace App::Facade

pub import App::Core::{svc}
";
    let mac_other = r"faro 0.1
namespace Other::Caller

pub component caller {
    pub port run() -> Unit effects [pure] atomic none
}
";
    let cat2 = Catalog::from_sources(
        "carbon_r23_comp_macro_vis",
        &[
            ("app/core.faro", mac_core),
            ("app/facade.faro", mac_facade),
            ("other/caller.faro", mac_other),
        ],
    );
    assert!(
        cat2.diagnostics.is_empty(),
        "parse comp_macro_vis: {:?}",
        cat2.diagnostics
    );
    let mut sess2 = WorkbenchSession::new(cat2);
    for (viewer, target) in [
        (Some("Other::Caller".to_owned()), "App::Core::svc.InnerMac"),
        (None, "App::Facade::svc.InnerMac"),
    ] {
        let w = sess2.what_if(&WhatIfRequest {
            default_ns: viewer.clone(),
            shared: vec![format!("del {target}")],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
            "internal CompMemberKind::Macro `{target}` must be denied for viewer {viewer:?}: {:?}",
            w.variants[0].patch_errors
        );
    }
}

#[test]
fn neon_r24_regressions() {
    // 1. High #1 (`query/mod.rs`): Same-namespace `pub(in Other)` declarations must remain
    //    accessible from their own defining namespace across `patch`, `slice`, and `what_if`.
    // 2. Medium #1 (`query/mod.rs`): `peel_ns_alias_chain` must reject private (`Internal`)
    //    alias hops after a self-alias hop (`App::A::SelfNs::S::svc`), matching `e0_resolve`
    //    and `resolve_in_ns_scoped`.
    let secret_src = r#"faro 0.1
namespace Core::Secret

use std::bus::message

import Core::Secret as SelfAlias

assumptions {
    pub(in App) A_sec: "Secret SLA holds"
}

pub(in App) message! Evt (
    delivery: at_least_once,
    ordering: unordered,
    terminal: true,
    partition: id,
    assumes: [A_sec]
) {
    description "Scoped event."
    payload: Int(0..10)
}

pub(in App) component svc {
    pub port run() -> Unit
        effects [pure]
        atomic none
    {
        assumes: [A_sec]
    }
}
"#;
    let app_a_src = r"faro 0.1
namespace App::A

pub import App::A as SelfNs
import Core::Secret as S

pub component local_svc {
    pub port ping() -> Unit effects [pure] atomic none
}
";
    let cat = Catalog::from_sources(
        "neon_r24",
        &[("core/secret.faro", secret_src), ("app/a.faro", app_a_src)],
    );
    assert!(
        cat.diagnostics.is_empty(),
        "parse n24: {:?}",
        cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(cat);

    // 1a. `patch` + `what_if` (`assume_lift`) from defining ns `Core::Secret` on `pub(in App)` items.
    let w_self = sess.what_if(&WhatIfRequest {
        default_ns: Some("Core::Secret".to_owned()),
        shared: vec![
            "set Core::Secret::svc.run.description = \"updated\"".to_owned(),
            "del Core::Secret::Evt.description".to_owned(),
        ],
        assume_lift: vec!["Core::Secret::A_sec".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        w_self.variants[0].patch_errors.is_empty(),
        "same-namespace pub(in App) patch + assume_lift must succeed: {:?}",
        w_self.variants[0].patch_errors
    );

    // 1b. `slice` via self-alias `SelfAlias::svc` from `Core::Secret`.
    let sl_self = sess.slice(&SliceRequest {
        targets: vec!["SelfAlias::svc".to_owned()],
        default_ns: Some("Core::Secret".to_owned()),
        ..SliceRequest::default()
    });
    assert!(
        sl_self.is_ok()
            && sl_self
                .nodes
                .iter()
                .any(|n| n.id == "Core::Secret::svc.run"),
        "same-namespace pub(in App) slice via SelfAlias::svc must succeed: {:?}",
        sl_self.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    // 2. Private `import Core::Secret as S` after a self-alias hop (`App::A::SelfNs::S::svc`)
    //    must be denied in both `slice` and `patch` (consistent with `e0_resolve`).
    let sl_chain = sess.slice(&SliceRequest {
        targets: vec!["App::A::SelfNs::S::svc".to_owned()],
        default_ns: Some("App::A".to_owned()),
        ..SliceRequest::default()
    });
    assert!(
        !sl_chain.is_ok(),
        "private alias hop after self-alias (`App::A::SelfNs::S::svc`) must be denied in slice: {:?}",
        sl_chain.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    let w_chain = sess.what_if(&WhatIfRequest {
        default_ns: Some("App::A".to_owned()),
        shared: vec!["set App::A::SelfNs::S::svc.run.description = \"x\"".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        w_chain.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_UNKNOWN_ID"),
        "private alias hop after self-alias must be denied in patch: {:?}",
        w_chain.variants[0].patch_errors
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r24_regressions() {
    // 1. High #1 (`query/refs.rs`): User `spec fn active(...)`, `port active()` in
    //    `two_phase_lease`, and counter/machine arguments inside `active(OrderM.cnt)` must all
    //    emit `E_DANGLING`, while an unused `obligation x` passed to user `spec fn active(x)`
    //    must NOT false-positive.
    let src = r#"faro 0.1
namespace App::C24

use std::patterns::two_phase_lease

assumptions {
    pub A_sla: "SLA holds"
}

datastore db: relational()
schema orders @ db {
    id: Int(1..100) @pk
    status: Enum['Free', 'Held', 'Sold']
}

spec fn active(v: Int(0..10)) -> Bool
obligation x (scope: actor_local)

component svc {
    pub port active() -> Unit effects [pure] atomic none
    pub port commit() -> Unit effects [pure] atomic none
    pub port release() -> Unit effects [pure] atomic none

    pub port run(x: Int(0..10)) -> Unit
        effects [pure]
        atomic none
    {
        requires: active(x) && active(OrderM.cnt)
    }

    pub machine OrderM (states: ['A', 'B'], init: 'A') {
        ghost counter cnt: Int(0..10) = 0
        'A' -> 'B' via commit
    }

    pub machine StockLease = two_phase_lease(
        stored_in: orders.status,
        reserve: active,
        commit: commit,
        release: release,
        ttl_event: lease_expired,
        inhibited_under: [A_sla]
    )
}
"#;
    let cat = Catalog::from_sources("carbon_r24_active", &[("app/c24.faro", src)]);
    assert!(
        cat.diagnostics.is_empty(),
        "parse c24: {:?}",
        cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(cat);

    for (dangling_op, expected_ref) in [
        ("del active", "App::C24::svc.run"),
        ("del svc.active", "App::C24::StockLease"),
        ("del OrderM.cnt", "App::C24::svc.run"),
        ("del OrderM", "App::C24::svc.run"),
    ] {
        let w = sess.what_if(&WhatIfRequest {
            default_ns: Some("App::C24".to_owned()),
            shared: vec![dangling_op.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_DANGLING" && e.message.contains(expected_ref)),
            "`{dangling_op}` must emit E_DANGLING citing `{expected_ref}`, got: {:?}",
            w.variants[0].patch_errors
        );
    }

    // Deleting unused `obligation x` alongside user `spec fn active(x)` must NOT false-positive.
    let w_x = sess.what_if(&WhatIfRequest {
        default_ns: Some("App::C24".to_owned()),
        shared: vec!["del x".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        w_x.variants[0].patch_errors.is_empty(),
        "`del x` must not false-positive when `active` is a declared spec_fn: {:?}",
        w_x.variants[0].patch_errors
    );

    // 2. Medium #1 (`slice.rs`, `patch.rs`, `what_if.rs`): Unqualified `SelfNs::...` via
    //    `ns_aliases` must NOT strip the first hop before `resolve_in_ns_scoped` (leaking
    //    private `Internal` imports through a self-alias).
    let secret_src = r#"faro 0.1
namespace Core::Secret

assumptions {
    pub A_pub: "Public SLA"
}

pub component svc {
    pub port run() -> Unit
        effects [pure]
        atomic none
    {
        assumes: [A_pub]
    }
}
"#;
    let app_a_src = r"faro 0.1
namespace App::A

pub import App::A as SelfNs
import Core::Secret as S
import Core::Secret::{svc as priv_svc, A_pub as priv_A}

pub component local_svc {
    pub port ping() -> Unit effects [pure] atomic none
}
";
    let cat2 = Catalog::from_sources(
        "carbon_r24_self_alias",
        &[("core/secret.faro", secret_src), ("app/a.faro", app_a_src)],
    );
    assert!(
        cat2.diagnostics.is_empty(),
        "parse self_alias: {:?}",
        cat2.diagnostics
    );
    let mut sess2 = WorkbenchSession::new(cat2);

    for target in ["SelfNs::S::svc", "SelfNs::priv_svc"] {
        let sl = sess2.slice(&SliceRequest {
            targets: vec![target.to_owned()],
            default_ns: Some("App::A".to_owned()),
            ..SliceRequest::default()
        });
        assert!(
            !sl.is_ok(),
            "unqualified `{target}` through SelfNs must be denied in slice: {:?}",
            sl.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );

        let w = sess2.what_if(&WhatIfRequest {
            default_ns: Some("App::A".to_owned()),
            shared: vec![format!("set {target}.run.description = \"x\"")],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
            "unqualified `{target}` through SelfNs must be denied in patch: {:?}",
            w.variants[0].patch_errors
        );
    }

    for asm in ["SelfNs::S::A_pub", "SelfNs::priv_A"] {
        let w = sess2.what_if(&WhatIfRequest {
            default_ns: Some("App::A".to_owned()),
            assume_lift: vec![asm.to_owned()],
            depth: WhatIfDepth::Impact,
            ..WhatIfRequest::default()
        });
        assert!(
            w.variants[0]
                .patch_errors
                .iter()
                .any(|e| e.code == "E_UNKNOWN_ID"),
            "unqualified `{asm}` through SelfNs must be denied in what_if assume_lift: {:?}",
            w.variants[0].patch_errors
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r25_regressions() {
    // 1. Medium #1 (`slice.rs`): Local `::` lookup under `default_ns: Some("App")` must NOT
    //    cross into an un-exported child namespace `App::Sub`, leak `App::Sub::*`, suppress
    //    `E_UNKNOWN_ID`, or shadow `import Vendor::Sub`.
    let app_root = r"faro 0.1
namespace App

import Vendor::Sub

pub component app_svc {
    pub port ping() -> Unit effects [pure] atomic none
}
";
    let app_no_import = r"faro 0.1
namespace Plain

pub component plain_svc {
    pub port ping() -> Unit effects [pure] atomic none
}
";
    let app_sub = r"faro 0.1
namespace App::Sub

datastore db: relational()
pub schema sub_tbl @ db {
    id: Int(1..10) @pk
}

component vendor_svc {
    port hidden() -> Unit effects [pure] atomic none
}
";
    let plain_sub = r"faro 0.1
namespace Plain::Sub

datastore db: relational()
pub schema sub_tbl @ db {
    id: Int(1..10) @pk
}

component secret_svc {
    port hidden() -> Unit effects [pure] atomic none
}

flow secret_flow: normative for secret_svc.hidden {
    steps {
        s1: secret_svc.hidden() -> ok
    }
}
";
    let vendor_sub = r"faro 0.1
namespace Vendor::Sub

pub component vendor_svc {
    pub port verify() -> Unit effects [pure] atomic none
}
";
    let cat = Catalog::from_sources(
        "carbon_r25_local_child_ns",
        &[
            ("app.faro", app_root),
            ("app/sub.faro", app_sub),
            ("plain.faro", app_no_import),
            ("plain/sub.faro", plain_sub),
            ("vendor/sub.faro", vendor_sub),
        ],
    );
    assert!(
        cat.diagnostics.is_empty(),
        "parse c25: {:?}",
        cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(cat);

    // 1a. Un-exported child namespace `Plain::Sub` must NOT be reachable via `Sub::*` from `Plain`.
    for target in ["Sub::sub_tbl", "Sub::secret_flow"] {
        let sl = sess.slice(&SliceRequest {
            targets: vec![target.to_owned()],
            default_ns: Some("Plain".to_owned()),
            ..SliceRequest::default()
        });
        assert!(
            !sl.is_ok(),
            "un-exported child namespace `{target}` must fail E_UNKNOWN_ID from Plain: {:?}",
            sl.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        );
    }

    // 1b. `Sub::vendor_svc` from `App` (which has `import Vendor::Sub`) must resolve
    //     `Vendor::Sub::vendor_svc.verify` instead of being shadowed by `App::Sub::vendor_svc`.
    let sl_alias = sess.slice(&SliceRequest {
        targets: vec!["Sub::vendor_svc".to_owned()],
        default_ns: Some("App".to_owned()),
        ..SliceRequest::default()
    });
    assert!(
        sl_alias.is_ok()
            && sl_alias
                .nodes
                .iter()
                .any(|n| n.id == "Vendor::Sub::vendor_svc.verify"),
        "`Sub::vendor_svc` from App must resolve via `import Vendor::Sub`: {:?}",
        sl_alias.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );

    // 2. Low #1 (`refs.rs`): deleting a `source` referenced in a `MacroCall` must emit `E_DANGLING`.
    let mac_src = r"faro 0.1
namespace App::C25

use std::bus::Topic

component svc {
    pub port run() -> Unit effects [pure] atomic none
}

source ord_src (invokes: svc.run)

Topic! Evt (trigger: ord_src) {
    payload: Int(0..10)
}
";
    let cat2 = Catalog::from_sources("carbon_r25_src_mac", &[("app/c25.faro", mac_src)]);
    assert!(
        cat2.diagnostics.is_empty(),
        "parse c25 src_mac: {:?}",
        cat2.diagnostics
    );
    let mut sess2 = WorkbenchSession::new(cat2);
    let w_src = sess2.what_if(&WhatIfRequest {
        default_ns: Some("App::C25".to_owned()),
        shared: vec!["del ord_src".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        w_src.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING" && e.message.contains("App::C25::Evt")),
        "`del ord_src` referenced in MacroCall must emit E_DANGLING citing App::C25::Evt: {:?}",
        w_src.variants[0].patch_errors
    );
}

#[test]
fn parallel_what_if_is_byte_deterministic_and_bench_helpers_discover_targets() {
    let acme = load_acme();
    let targets = faro_engine::query::what_if::discover_bench_targets(&acme);
    assert!(targets.sample_port.is_some());
    assert!(targets.impact_op.is_some());
    assert_eq!(targets.parallel_variants.len(), 3);
    assert!(!targets.default_opt_out_assumptions.is_empty());

    // Multi-variant parallel evaluation (3 variants + 5 variants crossing MAX_PARALLEL_VARIANTS=4)
    let mut session = WorkbenchSession::new(acme.clone());
    let req_line = WhatIfRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        depth: WhatIfDepth::Prove,
        variants: BTreeMap::from([
            (
                "A_drop_lock".to_owned(),
                vec!["del refresh_session_flow.hold_locks".to_owned()],
            ),
            (
                "B_skip_replay".to_owned(),
                vec![
                    "set refresh_session_flow.s2_verify_slot.on_fail = { 'FamilyNotFound' => err('FamilyNotFound'), 'FamilyExpired' => err('FamilyExpired'), 'FamilyCompromised' => err('FamilyCompromised'), 'TokenReplayDetected' => err('TokenReplayDetected') }".to_owned(),
                ],
            ),
            (
                "C_desc_only".to_owned(),
                vec!["set oauth_service.refreshSession.description = Updated".to_owned()],
            ),
        ]),
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    };
    let par1 = session.what_if(&req_line);
    let par2 = session.what_if(&req_line);
    assert_eq!(
        par1.rendered, par2.rendered,
        "parallel multi-variant line output must be byte-deterministic"
    );

    let req_json = WhatIfRequest {
        format: OutputFormat::Json,
        ..req_line.clone()
    };
    let json1 = session.what_if(&req_json);
    let json2 = session.what_if(&req_json);
    assert_eq!(
        json1.rendered, json2.rendered,
        "parallel multi-variant JSON output must be byte-deterministic"
    );

    // Each parallel variant must match single-variant evaluation identically.
    for (vname, vops) in &req_line.variants {
        let single = session.what_if(&WhatIfRequest {
            default_ns: req_line.default_ns.clone(),
            depth: WhatIfDepth::Prove,
            variants: BTreeMap::from([(vname.clone(), vops.clone())]),
            ..WhatIfRequest::default()
        });
        let parallel_v = par1
            .variants
            .iter()
            .find(|v| &v.name == vname)
            .expect("variant present");
        let single_v = &single.variants[0];
        assert_eq!(parallel_v.verdict, single_v.verdict);
        assert_eq!(parallel_v.digest_after, single_v.digest_after);
        assert_eq!(parallel_v.states_explored, single_v.states_explored);
        assert_eq!(parallel_v.findings, single_v.findings);
    }

    // Exercise chunking > MAX_PARALLEL_VARIANTS (5 variants on Impact depth).
    let five_vars = session.what_if(&WhatIfRequest {
        default_ns: targets.default_ns.clone(),
        depth: WhatIfDepth::Impact,
        variants: (1..=5)
            .map(|i| {
                (
                    format!("v{i}"),
                    vec![format!(
                        "set {}.description = Variant {i}",
                        targets.sample_port.as_deref().unwrap_or("")
                    )],
                )
            })
            .collect(),
        ..WhatIfRequest::default()
    });
    assert_eq!(five_vars.variants.len(), 5);
    let names: Vec<&str> = five_vars.variants.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, vec!["v1", "v2", "v3", "v4", "v5"]);

    // Verify `discover_bench_targets` & `lift_catalog_assumptions` on faro-self and empty/0-assumption catalog.
    let self_targets = faro_engine::query::what_if::discover_bench_targets(&load_self());
    assert!(self_targets.sample_port.is_some());
    assert!(!self_targets.default_opt_out_assumptions.is_empty());
    let (lifted_empty, fqns_empty) =
        faro_engine::query::what_if::lift_catalog_assumptions(&acme, None, &[])
            .expect("empty lift");
    assert_eq!(lifted_empty.semantic_digest(), acme.semantic_digest());
    assert!(fqns_empty.is_empty());

    let tiny = Catalog::from_sources(
        "tiny",
        &[("app/t.faro", "namespace App::T\npub type X = Int\n")],
    );
    let tiny_targets = faro_engine::query::what_if::discover_bench_targets(&tiny);
    assert!(tiny_targets.sample_port.is_none());
    assert!(tiny_targets.impact_op.is_none());
    assert_eq!(tiny_targets.parallel_variants.len(), 3);
    assert!(tiny_targets.default_opt_out_assumptions.is_empty());
}

#[test]
#[allow(clippy::too_many_lines)]
fn hardening_unmapped_input_macro_unknown_attr_and_slice_macro_hints() {
    // 1. `E_UNMAPPED_INPUT` on Dry-Run 2 `B_partial_refund_prep` catches both call sites.
    let mut acme = WorkbenchSession::new(load_acme());
    let dry2_b = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        shared: vec![
            "add column orders.refunded_cents: Int(0..10_000_000) = 0".to_owned(),
            "set payment.refundPayment.in += amount_cents: Int(1..10_000_000)".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert_eq!(dry2_b.variants[0].verdict, "VIOLATED");
    let unmapped_msgs: Vec<&str> = dry2_b.variants[0]
        .findings
        .iter()
        .filter(|f| f.code == "E_UNMAPPED_INPUT")
        .map(|f| f.message.as_str())
        .collect();
    assert!(
        unmapped_msgs.iter().any(|m| m.contains("checkout_flow")
            && m.contains("c2_refund_payment")
            && m.contains("amount_cents")),
        "expected E_UNMAPPED_INPUT for checkout_flow.c2_refund_payment: {unmapped_msgs:?}"
    );
    assert!(
        unmapped_msgs.iter().any(|m| m.contains("refund_flow")
            && m.contains("r3_refund_payment")
            && m.contains("amount_cents")),
        "expected E_UNMAPPED_INPUT for refund_flow.r3_refund_payment: {unmapped_msgs:?}"
    );

    // 2. `E_UNMAPPED_INPUT` respects optional params (`T?`) and positional args, and catches missing spreads.
    let arg_cat = Catalog::from_sources(
        "unmapped_args",
        &[(
            "app/args.faro",
            r"namespace App::Args
datastore db: relational()
schema orders @ db {
  id: Id<orders> @pk
  amount: Int(1..100)
}
pub component svc {
  pub port takes_all(...orders[id, amount], note: Text(1..32, bytes)?) -> Unit effects [pure] atomic none
  pub port entry(id: Id<orders>, amount: Int(1..100)) -> Unit effects [pure] atomic none
}
flow ok_positional : exemplary for svc.entry {
  steps {
    s1: svc.takes_all(req.id, req.amount) -> ok()
  }
}
flow missing_spread : exemplary for svc.entry {
  steps {
    s1: svc.takes_all(id: req.id) -> ok()
  }
}
",
        )],
    );
    let arg_rep = faro_engine::check_catalog(&arg_cat);
    let arg_unmapped: Vec<&str> = arg_rep
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_UNMAPPED_INPUT")
        .map(|(_, d)| d.message.as_str())
        .collect();
    assert_eq!(
        arg_unmapped.len(),
        1,
        "expected exactly 1 E_UNMAPPED_INPUT (missing spread `amount`, optional `note` allowed, positional OK): {arg_unmapped:?}"
    );
    assert!(arg_unmapped[0].contains("missing_spread") && arg_unmapped[0].contains("amount"));

    // 3. `E_UNKNOWN_ATTR` catches `PIP-01` typo `set Events::RawTelemetry.max_delivery_attempts = 5`.
    let pip01_typo = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::Pipeline::Workers".to_owned()),
        shared: vec!["set Events::RawTelemetry.max_delivery_attempts = 5".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert_eq!(pip01_typo.variants[0].verdict, "VIOLATED");
    assert!(
        pip01_typo.variants[0].findings.iter().any(|f| {
            f.code == "E_UNKNOWN_ATTR"
                && f.message.contains("max_delivery_attempts")
                && f.message.contains("max_attempts")
        }),
        "expected E_UNKNOWN_ATTR citing max_delivery_attempts and allowed max_attempts: {:?}",
        pip01_typo.variants[0].findings
    );

    // 4. `E_ATTR_TYPE` catches out-of-range `max_attempts`, bad `delivery`/`ordering`/`terminal`, and positional attrs.
    let bad_macro_cat = Catalog::from_sources(
        "bad_macro_attrs",
        &[(
            "app/bus.faro",
            r#"namespace App::Bus
use std::bus::message
assumptions { pub A_ok: "ok" }
pub message! BadBus(
  at_least_once,
  delivery: bogus_mode,
  ordering: invalid_ord,
  max_attempts: 99,
  terminal: 123,
  partition: 42,
  assumes: [A_ok]
) {
  payload: Unit
}
"#,
        )],
    );
    let bad_exp = faro_engine::expand_catalog(&bad_macro_cat);
    let attr_type_count = bad_exp
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_ATTR_TYPE")
        .count();
    assert!(
        attr_type_count >= 5,
        "expected >=5 E_ATTR_TYPE errors on invalid std::bus::message! attrs, got {:?}",
        bad_exp.diagnostics
    );

    // 5. `faro_slice` surfaces current macro callsite attrs + `allowed_args` on synthesized `::Lifecycle`,
    //    and `E_PATTERN_OWNED` includes `(allowed args: ...)`.
    let pipe_slice = acme.slice(&SliceRequest {
        targets: vec!["App::Pipeline::Events".to_owned()],
        radius: 0,
        max_tokens: 3000,
        ..SliceRequest::default()
    });
    assert!(pipe_slice.is_ok());
    assert!(
        pipe_slice.rendered.contains("max_attempts=3")
            && pipe_slice.rendered.contains(
                "allowed_args: delivery,ordering,max_attempts,dlq,partition,terminal,assumes"
            ),
        "faro_slice must surface macro callsite attrs & allowed_args:\n{}",
        pipe_slice.rendered
    );

    let owned = acme.what_if(&WhatIfRequest {
        default_ns: Some("App::Pipeline::Workers".to_owned()),
        shared: vec!["set Events::RawTelemetry::Lifecycle.instances = 3".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        owned.variants[0].findings.iter().any(|f| {
            f.code == "E_PATTERN_OWNED"
                && f.message
                    .contains("allowed args: delivery, ordering, max_attempts")
        }),
        "E_PATTERN_OWNED must include allowed args hint: {:?}",
        owned.variants[0].findings
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn hardening_review_regressions() {
    // Findings #1 & #6: `faro_slice` macro hints must enforce visibility/boundary encapsulation,
    // never double-quote tags (`''Done''`), and never emit `(; allowed_args: ...)` when empty.
    let vis_cat = Catalog::from_sources(
        "macro_vis",
        &[
            (
                "app/bus.faro",
                r#"namespace App::Bus
use std::bus::message
internal datastore internal_dlq: queue()
assumptions {
  internal A_secret: "internal secret assumption"
  pub A_pub: "public assumption"
}
pub message! PublicTopic(
  delivery: at_least_once,
  max_attempts: 3,
  dlq: internal_dlq,
  terminal: true,
  assumes: [A_secret, A_pub]
) {
  payload: Unit
}
pub message! MinimalTopic() {
  payload: Unit
}
"#,
            ),
            (
                "app/other.faro",
                r"namespace App::Other
pub component reader {
  pub port ping() -> Unit effects [pure] atomic none
}
",
            ),
        ],
    );
    let mut vis_session = WorkbenchSession::new(vis_cat);

    // Cross-namespace view (`default_ns: App::Other`) must NOT leak `internal_dlq` or `A_secret`.
    let other_slice = vis_session.slice(&SliceRequest {
        default_ns: Some("App::Other".to_owned()),
        targets: vec!["App::Bus".to_owned()],
        radius: 0,
        max_tokens: 3000,
        ..SliceRequest::default()
    });
    assert!(
        other_slice.is_ok(),
        "slice errors: {:?}",
        other_slice.errors
    );
    assert!(
        other_slice.rendered.contains("max_attempts=3")
            && other_slice.rendered.contains("terminal=true")
            && other_slice.rendered.contains("assumes=[A_pub]"),
        "expected visible macro attrs:\n{}",
        other_slice.rendered
    );
    assert!(
        !other_slice.rendered.contains("internal_dlq")
            && !other_slice.rendered.contains("A_secret"),
        "cross-namespace slice leaked internal macro attrs:\n{}",
        other_slice.rendered
    );
    assert!(
        other_slice.rendered.contains("MinimalTopic(allowed_args:")
            && !other_slice.rendered.contains("(; allowed_args:"),
        "empty macro attr list must not emit leading semicolon:\n{}",
        other_slice.rendered
    );

    // `SliceView::Boundary` and `@boundary` must also hide non-public `dlq`/`assumes`.
    for (label, req) in [
        (
            "view=Boundary",
            SliceRequest {
                targets: vec!["App::Bus".to_owned()],
                view: SliceView::Boundary,
                radius: 0,
                max_tokens: 3000,
                ..SliceRequest::default()
            },
        ),
        (
            "@boundary target",
            SliceRequest {
                targets: vec!["App::Bus@boundary".to_owned()],
                view: SliceView::Full,
                radius: 0,
                max_tokens: 3000,
                ..SliceRequest::default()
            },
        ),
    ] {
        let res = vis_session.slice(&req);
        assert!(res.is_ok(), "{label} errors: {:?}", res.errors);
        assert!(
            !res.rendered.contains("internal_dlq")
                && !res.rendered.contains("A_secret")
                && res.rendered.contains("assumes=[A_pub]"),
            "{label} leaked internal macro attrs or dropped public assumption:\n{}",
            res.rendered
        );
    }

    // Same-namespace full view (`default_ns: App::Bus`) still sees its own internal attrs.
    let self_slice = vis_session.slice(&SliceRequest {
        default_ns: Some("App::Bus".to_owned()),
        targets: vec!["App::Bus".to_owned()],
        radius: 0,
        max_tokens: 3000,
        ..SliceRequest::default()
    });
    assert!(
        self_slice.rendered.contains("dlq=internal_dlq")
            && self_slice.rendered.contains("assumes=[A_secret,A_pub]"),
        "same-namespace full slice should include internal attrs:\n{}",
        self_slice.rendered
    );

    // Findings #2, #3, #4: unresolved spread positional alignment, mixed positional+named type checks,
    // duplicate param dedup, `Option<T>` optionality, and `requires`-tightened optional params.
    let e2_cat = Catalog::from_sources(
        "e2_review_regressions",
        &[(
            "app/mod.faro",
            r"namespace App::Mod
datastore db: relational()
schema orders @ db {
  id: Id<orders> @pk
  amount: Int(1..100)
}
pub component svc {
  pub port spread_typo(...orders[typo_col, amount]) -> Unit effects [pure] atomic none
  pub port pair(a: Int(1..10), b: Int(1..10)) -> Unit effects [pure] atomic none
  pub port dup_param(x: Int(1..10), x: Int(1..10)) -> Unit effects [pure] atomic none
  pub port opt_cases(
    opt_generic: Option<Int(1..10)>,
    req_neq: Int(1..10)?,
    req_is_some: Int(1..10)?,
    req_cmp: Int(1..10)?
  ) -> Unit effects [pure] atomic none {
    requires: in.req_neq != None && is_some(in.req_is_some) && in.req_cmp >= 1
  }
  pub port entry(ok: Int(1..10), opt_int: Int(1..10)?, amount: Int(1..100)) -> Unit effects [pure] atomic none
}
flow f_spread_pos : exemplary for svc.entry {
  steps {
    s1: svc.spread_typo(req.ok, req.amount) -> ok()
  }
}
flow f_spread_missing_typo : exemplary for svc.entry {
  steps {
    s1: svc.spread_typo(amount: req.amount) -> ok()
  }
}
flow f_mixed_null_leak : exemplary for svc.entry {
  steps {
    s1: svc.pair(req.ok, a: req.opt_int, b: req.ok) -> ok()
  }
}
flow f_dup_missing : exemplary for svc.entry {
  steps {
    s1: svc.dup_param() -> ok()
  }
}
flow f_opt_cases : exemplary for svc.entry {
  steps {
    s1: svc.opt_cases() -> ok()
  }
}
",
        )],
    );
    let e2_rep = faro_engine::check_catalog(&e2_cat);
    let unmapped: Vec<&str> = e2_rep
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_UNMAPPED_INPUT")
        .map(|(_, d)| d.message.as_str())
        .collect();
    // Positional call on `spread_typo(req.ok, req.amount)` must NOT emit E_UNMAPPED_INPUT for `amount`.
    assert!(
        !unmapped.iter().any(|m| m.contains("f_spread_pos")),
        "unresolved spread column shifted positional index: {unmapped:?}"
    );
    // Named call omitting `typo_col` MUST emit E_UNMAPPED_INPUT for `typo_col`.
    assert!(
        unmapped
            .iter()
            .any(|m| m.contains("f_spread_missing_typo") && m.contains("typo_col")),
        "omitted unresolved spread column must emit E_UNMAPPED_INPUT: {unmapped:?}"
    );
    // Mixed positional+named `svc.pair(req.ok, a: req.opt_int, b: req.ok)` must still catch E_NULLABILITY_LEAK on `a`.
    assert!(
        e2_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_NULLABILITY_LEAK" && d.message.contains("f_mixed_null_leak")),
        "second arg overriding positional param must still be type-checked: {:?}",
        e2_rep.diagnostics
    );
    // Duplicate port param name must emit only 1 E_UNMAPPED_INPUT for `x`.
    let dup_count = unmapped
        .iter()
        .filter(|m| m.contains("f_dup_missing"))
        .count();
    assert_eq!(
        dup_count, 1,
        "duplicate port param names must not emit duplicate E_UNMAPPED_INPUT: {unmapped:?}"
    );
    // `opt_generic: Option<Int(1..10)>` must NOT emit E_UNMAPPED_INPUT, while `req_neq`, `req_is_some`, `req_cmp` MUST.
    let opt_unmapped: Vec<&str> = unmapped
        .iter()
        .copied()
        .filter(|m| m.contains("f_opt_cases"))
        .collect();
    assert!(
        !opt_unmapped.iter().any(|m| m.contains("opt_generic")),
        "Option<T> param must be treated as optional: {opt_unmapped:?}"
    );
    for expected_req in ["req_neq", "req_is_some", "req_cmp"] {
        assert!(
            opt_unmapped.iter().any(|m| m.contains(expected_req)),
            "requires-constrained optional param `{expected_req}` must emit E_UNMAPPED_INPUT: {opt_unmapped:?}"
        );
    }

    // Finding #5: strict `std::bus::message!` attr validation (duplicate keys, `#tag`, invalid `assumes` items/suffix/wildcard).
    let strict_bus_cat = Catalog::from_sources(
        "strict_bus_attrs",
        &[(
            "app/bus.faro",
            r#"namespace App::Bus
use std::bus::message
datastore dlq_q: queue()
assumptions { pub A_ok: "ok" }
pub message! StrictBad(
  max_attempts: 2,
  max_attempts: 3,
  dlq: dlq_q#'Tag',
  partition: payload.id#'Tag',
  assumes: [A_ok, 123]
) {
  payload: Unit
}
pub message! StrictBadSuffix(
  assumes: [A_ok] => A_ok
) {
  payload: Unit
}
pub message! StrictBadWildcard(
  assumes: *
) {
  payload: Unit
}
"#,
        )],
    );
    assert!(
        strict_bus_cat.diagnostics.is_empty(),
        "test fixture must parse cleanly: {:?}",
        strict_bus_cat.diagnostics
    );
    let strict_exp = faro_engine::expand_catalog(&strict_bus_cat);
    let strict_msgs: Vec<&str> = strict_exp
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_ATTR_TYPE")
        .map(|(_, d)| d.message.as_str())
        .collect();
    assert!(
        strict_msgs
            .iter()
            .any(|m| m.contains("duplicate attribute `max_attempts`")),
        "expected duplicate max_attempts E_ATTR_TYPE: {strict_msgs:?}"
    );
    assert!(
        strict_msgs.iter().any(|m| m.contains("attribute `dlq`")),
        "expected dlq#tag E_ATTR_TYPE: {strict_msgs:?}"
    );
    assert!(
        strict_msgs
            .iter()
            .any(|m| m.contains("attribute `partition`")),
        "expected partition#tag E_ATTR_TYPE: {strict_msgs:?}"
    );
    assert!(
        strict_msgs
            .iter()
            .filter(|m| m.contains("attribute `assumes`"))
            .count()
            >= 3,
        "expected >=3 assumes E_ATTR_TYPE (bad item + suffix + wildcard): {strict_msgs:?}"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn hardening_neon_r1_regressions() {
    // High #1, Medium #2, Medium #3: `None` vs `Some(x)` nullability against required &
    // `requires`-narrowed optional params, `BaseType::Option` in `E_NESTED_OPTION`, and
    // paren/flipped/Eq/InList/strict-`is_some` in `refine_in_params`.
    let e2_cat = Catalog::from_sources(
        "neon_r1_e2",
        &[(
            "app/mod.faro",
            r"namespace App::Mod
type OptInt = Int(1..10)?
type OptGeneric = Option<Int(1..10)>
pub component svc {
  pub port req_pair(a: Int(1..10), b: Int(1..10)) -> Unit effects [pure] atomic none
  pub port narrowed(
    p_neq: Int(1..10)?,
    p_paren: Int(1..10)?,
    p_some: Int(1..10)?,
    p_flip: Int(1..10)?,
    p_tag: Text(1..8, bytes)?,
    p_list: Text(1..8, bytes)?,
    p_fake_some: Int(1..10)?
  ) -> Unit effects [pure] atomic none {
    requires: (in.p_neq) != (None)
      && (None) != (in.p_paren)
      && is_some((in.p_some))
      && 1 <= (in.p_flip)
      && in.p_tag == 'Usd'
      && in.p_list in ['A', 'B']
      && Helper::is_some(in.p_fake_some)
  }
  pub port nested_opts(
    n1: Option<Int(1..10)?>,
    n2: Option<Option<Int(1..10)>>,
    n3: Option<Int(1..10)>?,
    n4: Option<OptInt>,
    n5: OptGeneric?,
    n6: Option<{ inner: OptInt? }>
  ) -> Unit effects [pure] atomic none
  pub port entry(ok: Int(1..10), tag_ok: Text(1..8, bytes)) -> Unit effects [pure] atomic none
}
flow f_none_to_req : exemplary for svc.entry {
  steps {
    s1: svc.req_pair(a: None, b: Some(req.ok)) -> ok()
  }
}
flow f_none_to_narrowed : exemplary for svc.entry {
  steps {
    s1: svc.narrowed(
      p_neq: None,
      p_paren: None,
      p_some: None,
      p_flip: None,
      p_tag: None,
      p_list: None
    ) -> ok()
  }
}
flow f_some_to_narrowed_ok : exemplary for svc.entry {
  steps {
    s1: svc.narrowed(
      p_neq: Some(req.ok),
      p_paren: Some(req.ok),
      p_some: Some(req.ok),
      p_flip: Some(req.ok),
      p_tag: Some(req.tag_ok),
      p_list: Some(req.tag_ok)
    ) -> ok()
  }
}
flow f_omit_all_narrowed : exemplary for svc.entry {
  steps {
    s1: svc.narrowed() -> ok()
  }
}
",
        )],
    );
    assert!(
        e2_cat.diagnostics.is_empty(),
        "e2_cat parse errors: {:?}",
        e2_cat.diagnostics
    );
    let e2_rep = faro_engine::check_catalog(&e2_cat);

    // High #1: `None` and `Some(req.ok)` passed to non-optional `req_pair` MUST both emit E_NULLABILITY_LEAK.
    let req_leaks = e2_rep
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_NULLABILITY_LEAK" && d.message.contains("f_none_to_req"))
        .count();
    assert_eq!(
        req_leaks, 2,
        "both None and Some(v) to non-optional T must emit E_NULLABILITY_LEAK: {:?}",
        e2_rep.diagnostics
    );

    // High #1 + Medium #3: `None` passed to all 6 `requires`-narrowed optional params MUST emit 6 E_NULLABILITY_LEAKs.
    let narrowed_none_leaks = e2_rep
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_NULLABILITY_LEAK" && d.message.contains("f_none_to_narrowed"))
        .count();
    assert_eq!(
        narrowed_none_leaks, 6,
        "None passed to all 6 requires-narrowed params must emit E_NULLABILITY_LEAK: {:?}",
        e2_rep.diagnostics
    );

    // High #1 + Medium #3: `Some(v)` passed to `requires`-narrowed optional params MUST NOT emit E_NULLABILITY_LEAK,
    // and omitting `p_fake_some` (guarded only by `Helper::is_some`) MUST NOT emit E_UNMAPPED_INPUT.
    let some_ok_errors: Vec<_> = e2_rep
        .diagnostics
        .iter()
        .filter(|(_, d)| {
            (d.code == "E_NULLABILITY_LEAK" || d.code == "E_UNMAPPED_INPUT")
                && d.message.contains("f_some_to_narrowed_ok")
        })
        .collect();
    assert!(
        some_ok_errors.is_empty(),
        "Some(v) to requires-narrowed optional params and omitting Helper::is_some param must be clean: {some_ok_errors:?}"
    );

    // Medium #3: omitting all narrowed params emits E_UNMAPPED_INPUT for the 6 real ones, NOT `p_fake_some`.
    let omit_msgs: Vec<&str> = e2_rep
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_UNMAPPED_INPUT" && d.message.contains("f_omit_all_narrowed"))
        .map(|(_, d)| d.message.as_str())
        .collect();
    assert_eq!(
        omit_msgs.len(),
        6,
        "expected exactly 6 E_UNMAPPED_INPUT (not p_fake_some): {omit_msgs:?}"
    );
    assert!(
        !omit_msgs.iter().any(|m| m.contains("p_fake_some")),
        "Helper::is_some must not narrow p_fake_some: {omit_msgs:?}"
    );

    // Medium #2: all 6 nested `Option<...>` forms emit E_NESTED_OPTION.
    let nested_count = e2_rep
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_NESTED_OPTION")
        .count();
    assert_eq!(
        nested_count, 6,
        "all 6 nested Option<...> / OptGeneric? / record-in-Option forms must emit E_NESTED_OPTION: {:?}",
        e2_rep.diagnostics
    );

    // High #2 & Medium #1: facade re-export (`default_ns: None`), `@boundary` BFS hop (`radius: 1`),
    // `.field` ref on `dlq`, and unknown attr `lock_ref: internal_dlq` must NEVER leak internals.
    let facade_cat = Catalog::from_sources(
        "neon_r1_slice_leaks",
        &[
            (
                "app/bus.faro",
                r#"namespace App::Bus
use std::bus::message
internal datastore internal_dlq: queue()
pub component pub_svc {
  internal port secret_port() -> Unit effects [pure] atomic none
  pub port open() -> Unit effects [pure] atomic none
}
assumptions {
  internal A_secret: "internal secret"
  pub A_pub: "public"
}
pub message! PublicTopic(
  delivery: at_least_once,
  max_attempts: 3,
  dlq: internal_dlq,
  terminal: true,
  assumes: [A_secret, A_pub]
) {
  payload: Unit
}
pub message! LeakyAttrsTopic(
  dlq: pub_svc.secret_port,
  lock_ref: internal_dlq,
  tag_demo: 'Done',
  assumes: [A_pub]
) {
  payload: Unit
}
"#,
            ),
            (
                "app/facade.faro",
                r"namespace App::Facade
pub import App::Bus::{PublicTopic, LeakyAttrsTopic}
",
            ),
            (
                "app/caller.faro",
                r"namespace App::Caller
import App::Bus::{PublicTopic}
pub component driver {
  pub port entry() -> Unit effects [pure] atomic none
}
pub flow call_bus : exemplary for driver.entry {
  steps {
    s1: PublicTopic.publish() -> ok()
  }
}
",
            ),
        ],
    );
    assert!(
        facade_cat.diagnostics.is_empty(),
        "facade_cat parse errors: {:?}",
        facade_cat.diagnostics
    );
    let mut facade_session = WorkbenchSession::new(facade_cat);

    // High #2a: Facade re-export with `default_ns: None` must NOT leak `internal_dlq`, `A_secret`, or `secret_port`.
    for target in [
        "App::Facade",
        "App::Facade::PublicTopic",
        "App::Facade::LeakyAttrsTopic",
    ] {
        let res = facade_session.slice(&SliceRequest {
            targets: vec![target.to_owned()],
            default_ns: None,
            view: SliceView::Full,
            radius: 0,
            max_tokens: 4000,
            ..SliceRequest::default()
        });
        assert!(res.is_ok(), "target {target} failed: {:?}", res.errors);
        assert!(
            !res.rendered.contains("internal_dlq")
                && !res.rendered.contains("A_secret")
                && !res.rendered.contains("secret_port")
                && res.rendered.contains("assumes=[A_pub]"),
            "facade target `{target}` leaked internal macro attrs:\n{}",
            res.rendered
        );
    }

    // High #2b: `@boundary` BFS hop (`radius: 2` from `App::Caller@boundary` -> `PublicTopic.publish` -> `PublicTopic::Lifecycle`)
    // must NOT leak `internal_dlq` or `A_secret`.
    let hop_slice = facade_session.slice(&SliceRequest {
        targets: vec!["App::Caller@boundary".to_owned()],
        default_ns: None,
        view: SliceView::Full,
        radius: 2,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(
        hop_slice.is_ok(),
        "hop slice failed: {:?}",
        hop_slice.errors
    );
    assert!(
        hop_slice.rendered.contains("PublicTopic::Lifecycle")
            && hop_slice.rendered.contains("assumes=[A_pub]")
            && !hop_slice.rendered.contains("internal_dlq")
            && !hop_slice.rendered.contains("A_secret"),
        "@boundary BFS hop leaked internal macro attrs:\n{}",
        hop_slice.rendered
    );

    // Medium #1 + Low #2: `tag_demo='Done'` (single-quoted, NOT `''Done''`), while `secret_port` and `internal_dlq`
    // are hidden in `SliceView::Boundary`.
    let boundary_leaky = facade_session.slice(&SliceRequest {
        targets: vec!["App::Bus".to_owned()],
        view: SliceView::Boundary,
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(boundary_leaky.is_ok());
    assert!(
        boundary_leaky.rendered.contains("tag_demo='Done'")
            && !boundary_leaky.rendered.contains("''Done''")
            && !boundary_leaky.rendered.contains("secret_port")
            && !boundary_leaky.rendered.contains("internal_dlq"),
        "boundary slice must render single-quoted tag literal without leaking dotted/unknown symbol attrs:\n{}",
        boundary_leaky.rendered
    );

    // Low #1: Dynamic `E_PATTERN_OWNED` for freshly added `std::bus::message! NewBus` includes `allowed args`.
    let mut acme = WorkbenchSession::new(load_acme());
    let dyn_owned = acme.what_if(&WhatIfRequest {
        shared: vec![
            "add std::bus::message! App::Pipeline::Events::NewBus (delivery: at_least_once)"
                .to_owned(),
            "set App::Pipeline::Events::NewBus::Lifecycle.instances = 2".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        dyn_owned.variants[0].patch_errors.iter().any(|e| {
            e.code == "E_PATTERN_OWNED"
                && e.message
                    .contains("allowed args: delivery, ordering, max_attempts")
        }),
        "dynamic E_PATTERN_OWNED on freshly added message! must include allowed args: {:?}",
        dyn_owned.variants[0].patch_errors
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn hardening_carbon_r1_regressions() {
    // Medium #1 & Medium #2: `App::Parent::Topic::Lifecycle` facade re-export resolution
    // (`default_ns: None`), plus non-scalar/list/alias/unexpanded-macro values on known scalar keys.
    let cat = Catalog::from_sources(
        "carbon_r1_slice",
        &[
            (
                "app/secret.faro",
                r"namespace App::Secret
pub component box_svc {
  internal port secret_port() -> Unit effects [pure] atomic none
}
",
            ),
            (
                "app/parent/topic.faro",
                r#"namespace App::Parent::Topic
use std::bus::message
internal import App::Secret as PrivAlias
internal datastore internal_dlq: queue()
assumptions {
  internal A_secret: "secret"
  pub A_pub: "public"
}
internal schedule! SecretWebhook(assumes: [A_secret]) {
  payload: Unit
}
internal component hidden_comp {
  internal machine SecretMachine (states: ['A', 'B'], initial: 'A') {
    t_ab: 'A' -> 'B' via go
  }
  internal port go() -> Unit effects [pure] atomic none
}
pub message! Topic(
  delivery: at_least_once,
  ordering: partition_fifo,
  max_attempts: 3,
  dlq: internal_dlq,
  partition: payload.id,
  terminal: true,
  assumes: [A_secret, A_pub]
) {
  payload: Unit
}
pub message! LeakyScalars(
  delivery: SecretWebhook,
  max_attempts: [internal_dlq],
  partition: PrivAlias.secret_port,
  terminal: [internal_dlq],
  assumes: [A_pub]
) {
  payload: Unit
}
pub message! LeakyMachinePartition(
  partition: SecretMachine.state,
  assumes: [A_pub]
) {
  payload: Unit
}
"#,
            ),
            (
                "app/parent.faro",
                r"namespace App::Parent
pub import App::Parent::Topic::{Topic, LeakyScalars, LeakyMachinePartition}
",
            ),
        ],
    );
    assert!(
        cat.diagnostics.is_empty(),
        "parse errors: {:?}",
        cat.diagnostics
    );
    let mut session = WorkbenchSession::new(cat);

    // Medium #1: `App::Parent::Topic::Lifecycle` resolves through `App::Parent`'s facade
    // re-export (split=2), NOT `App::Parent::Topic` (split=3), so internals must NOT leak.
    let facade_child = session.slice(&SliceRequest {
        targets: vec!["App::Parent::Topic::Lifecycle".to_owned()],
        default_ns: None,
        view: SliceView::Full,
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(
        facade_child.is_ok(),
        "facade child slice failed: {:?}",
        facade_child.errors
    );
    assert!(
        facade_child.rendered.contains("Topic::Lifecycle")
            && facade_child.rendered.contains("delivery=at_least_once")
            && facade_child.rendered.contains("ordering=partition_fifo")
            && facade_child.rendered.contains("partition=payload.id")
            && facade_child.rendered.contains("assumes=[A_pub]")
            && !facade_child.rendered.contains("internal_dlq")
            && !facade_child.rendered.contains("A_secret"),
        "App::Parent::Topic::Lifecycle facade slice leaked internal macro attrs:\n{}",
        facade_child.rendered
    );

    // Medium #2: Restricted view (`SliceView::Boundary` & facade) must NOT leak `SecretWebhook`,
    // `internal_dlq`, `PrivAlias.secret_port`, or `SecretMachine.state` via known scalar macro keys.
    let leaky_res = session.slice(&SliceRequest {
        targets: vec![
            "App::Parent::LeakyScalars".to_owned(),
            "App::Parent::LeakyMachinePartition".to_owned(),
        ],
        default_ns: None,
        view: SliceView::Full,
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(
        leaky_res.is_ok(),
        "leaky slice failed: {:?}",
        leaky_res.errors
    );
    assert!(
        leaky_res.rendered.contains("LeakyScalars::Lifecycle")
            && leaky_res
                .rendered
                .contains("LeakyMachinePartition::Lifecycle")
            && leaky_res.rendered.contains("assumes=[A_pub]")
            && !leaky_res.rendered.contains("SecretWebhook")
            && !leaky_res.rendered.contains("internal_dlq")
            && !leaky_res.rendered.contains("PrivAlias")
            && !leaky_res.rendered.contains("secret_port")
            && !leaky_res.rendered.contains("SecretMachine"),
        "restricted slice leaked symbols through scalar macro keys:\n{}",
        leaky_res.rendered
    );

    // Low #1: `E_NESTED_OPTION` on scalar `schema.opt_col?`, `Option<schema.opt_col>`,
    // `List<Option<Int(1..10)?>>`, and `Map<Int, OptInt?>`, while 1-field record projections
    // `orders[coupon_code]?` and `Pick<orders, [coupon_code]>?` remain valid optional records.
    let nested_cat = Catalog::from_sources(
        "carbon_r1_nested",
        &[(
            "app/mod.faro",
            r"namespace App::Mod
datastore db: relational()
schema orders @ db {
  id: Id<orders> @pk
  coupon_code: Text(1..32, bytes)?
}
type OptInt = Int(1..10)?
pub component svc {
  pub port bad_opts(
    a: orders.coupon_code?,
    b: Option<orders.coupon_code>,
    d: List<Option<Int(1..10)?>>,
    e: Map<Int(1..10), OptInt?>
  ) -> Unit effects [pure] atomic none
  pub port valid_opt_records(
    r1: orders[coupon_code]?,
    r2: Pick<orders, [coupon_code]>?,
    r3: Option<Pick<orders, [coupon_code]>>
  ) -> Unit effects [pure] atomic none
  pub port req_pick(p: Pick<orders, [coupon_code]>) -> Unit effects [pure] atomic none
  pub port req_rec(p: { coupon_code: Text(1..32, bytes)? }) -> Unit effects [pure] atomic none
  pub port entry(p: Pick<orders, [coupon_code]>) -> Unit effects [pure] atomic none
}
flow f_omit_pick : exemplary for svc.entry {
  steps {
    s1: svc.req_pick() -> ok()
  }
}
flow f_pass_pick_to_rec : exemplary for svc.entry {
  steps {
    s1: svc.req_rec(p: req.p) -> ok()
  }
}
",
        )],
    );
    assert!(
        nested_cat.diagnostics.is_empty(),
        "nested_cat parse errors: {:?}",
        nested_cat.diagnostics
    );
    let nested_rep = faro_engine::check_catalog(&nested_cat);
    let nested_count = nested_rep
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_NESTED_OPTION")
        .count();
    assert_eq!(
        nested_count, 4,
        "expected 4 E_NESTED_OPTION (orders.coupon_code?, Option<orders.coupon_code>, List, Map) and 0 on Pick/orders[col]?: {:?}",
        nested_rep.diagnostics
    );
    assert!(
        nested_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNMAPPED_INPUT" && d.message.contains("f_omit_pick")),
        "omitting required Pick<orders, [coupon_code]> must emit E_UNMAPPED_INPUT: {:?}",
        nested_rep.diagnostics
    );
    assert!(
        !nested_rep.diagnostics.iter().any(|(_, d)| {
            d.code == "E_NULLABILITY_LEAK" && d.message.contains("f_pass_pick_to_rec")
        }),
        "passing Pick<orders, [coupon_code]> to required record must not emit E_NULLABILITY_LEAK: {:?}",
        nested_rep.diagnostics
    );

    // Low #2: Dynamic `E_PATTERN_OWNED` on `NewBus::Lifecycle.<member>` (non-empty `fields` on `::` item).
    let mut acme = WorkbenchSession::new(load_acme());
    let dyn_sub = acme.what_if(&WhatIfRequest {
        shared: vec![
            "add std::bus::message! App::Pipeline::Events::NewBus (delivery: at_least_once)"
                .to_owned(),
            "del App::Pipeline::Events::NewBus::Lifecycle.t_publish".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        dyn_sub.variants[0].patch_errors.iter().any(|e| {
            e.code == "E_PATTERN_OWNED"
                && e.message
                    .contains("allowed args: delivery, ordering, max_attempts")
        }),
        "dynamic E_PATTERN_OWNED on NewBus::Lifecycle.t_publish must emit E_PATTERN_OWNED with allowed args: {:?}",
        dyn_sub.variants[0].patch_errors
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn hardening_neon_r2_regressions() {
    // Medium #1 (`slice.rs`): `is_bound_in_namespace` blocks raw imports (including unexpanded macros),
    // component-owned macros, and top-level catalog namespaces in `partition` hints on restricted views.
    let leak_cat = Catalog::from_sources(
        "neon_r2_partition_leaks",
        &[
            (
                "app/secret.faro",
                r#"namespace App::Secret
assumptions { internal A_s: "s" }
internal schedule! ImportedWebhook(assumes: [A_s]) {
  payload: Unit
}
"#,
            ),
            (
                "top.faro",
                r"namespace Top
pub component c {
  pub port p() -> Unit effects [pure] atomic none
}
",
            ),
            (
                "app/bus.faro",
                r#"namespace App::Bus
use std::bus::message
internal import App::Secret::{ImportedWebhook}
assumptions { pub A_pub: "public" }
internal component holder {
  internal schedule! CompMacro(assumes: [A_pub]) {
    payload: Unit
  }
}
pub message! M1(partition: ImportedWebhook.x, assumes: [A_pub]) {
  payload: Unit
}
pub message! M2(partition: CompMacro.y, assumes: [A_pub]) {
  payload: Unit
}
pub message! M3(partition: Top.z, assumes: [A_pub]) {
  payload: Unit
}
"#,
            ),
        ],
    );
    assert!(
        leak_cat.diagnostics.is_empty(),
        "parse errors: {:?}",
        leak_cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(leak_cat);
    let bslice = sess.slice(&SliceRequest {
        targets: vec!["App::Bus".to_owned()],
        view: SliceView::Boundary,
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(bslice.is_ok(), "slice errors: {:?}", bslice.errors);
    assert!(
        !bslice.rendered.contains("ImportedWebhook")
            && !bslice.rendered.contains("CompMacro")
            && !bslice.rendered.contains("Top.z"),
        "boundary slice leaked imported/component-macro/top-ns identifier via partition:\n{}",
        bslice.rendered
    );

    // Low #1 (`expand.rs`): multi-segment `::` path in `partition` emits `E_ATTR_TYPE`.
    let bad_part_cat = Catalog::from_sources(
        "neon_r2_bad_part",
        &[(
            "app/bus.faro",
            r#"namespace App::Bus
use std::bus::message
assumptions { pub A_pub: "public" }
pub message! BadPart(partition: App::Secret::item, assumes: [A_pub]) {
  payload: Unit
}
"#,
        )],
    );
    assert!(bad_part_cat.diagnostics.is_empty());
    let exp = faro_engine::expand_catalog(&bad_part_cat);
    assert!(
        exp.diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_ATTR_TYPE" && d.message.contains("attribute `partition`")),
        "multi-segment `::` partition path must emit E_ATTR_TYPE: {:?}",
        exp.diagnostics
    );

    // Low #2 (`patch.rs`): deleting a `std::bus::message!` and adding a `webhook!` with the same
    // name in one op batch must NOT cite stale `std::bus::message` allowed args.
    let replace_cat = Catalog::from_sources(
        "neon_r2_replace_macro",
        &[(
            "app/bus.faro",
            r#"namespace App::Bus
use std::bus::message
assumptions { pub A_pub: "public" }
pub message! OldBus(delivery: at_least_once, assumes: [A_pub]) {
  payload: Unit
}
"#,
        )],
    );
    assert!(replace_cat.diagnostics.is_empty());
    let mut replace_sess = WorkbenchSession::new(replace_cat);
    let replaced = replace_sess.what_if(&WhatIfRequest {
        shared: vec![
            "del App::Bus::OldBus".to_owned(),
            "add std::http::webhook! App::Bus::OldBus (delivery: at_least_once)".to_owned(),
            "set App::Bus::OldBus::Lifecycle.instances = 2".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert_eq!(
        replaced.variants[0].patch_errors.len(),
        1,
        "expected only op #2 E_PATTERN_OWNED (del + add must succeed): {:?}",
        replaced.variants[0].patch_errors
    );
    let owned_err = &replaced.variants[0].patch_errors[0];
    assert_eq!(owned_err.code, "E_PATTERN_OWNED");
    assert!(
        !owned_err.message.contains("std::bus::message")
            && !owned_err.message.contains("allowed args: delivery"),
        "replaced webhook! must not inherit stale std::bus::message origin: {}",
        owned_err.message
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn hardening_neon_r3_regressions() {
    // Medium #1 (`e2_interval.rs`): boolean comparisons involving `None`/`Some(...)` produce
    // non-optional `Bool` (must NOT emit false `E_NULLABILITY_LEAK`), and Low #3: unary `-` on
    // `i64::MIN` must not panic.
    let bool_cat = Catalog::from_sources(
        "neon_r3_bool_cmp",
        &[(
            "app/mod.faro",
            r"namespace App::Mod
pub component svc {
  pub port accept_bool(flag: Bool) -> Unit effects [pure] atomic none
  pub port accept_int(v: Int(-9223372036854775808..9223372036854775808)) -> Unit effects [pure] atomic none
  pub port entry(
    opt_text: Text(1..16, bytes)?,
    opt_int: Int(1..10)?,
    amount: Int(1..100),
    min_i: Int(-9223372036854775808..0)
  ) -> Unit effects [pure] atomic none
}
flow f_bool_cmp : exemplary for svc.entry {
  steps {
    s1: svc.accept_bool(flag: req.opt_text != None) -> ok()
    s2: svc.accept_bool(flag: req.opt_text == None) -> ok()
    s3: svc.accept_bool(flag: req.opt_int == Some(1)) -> ok()
    s4: svc.accept_bool(flag: req.opt_text != None && req.amount > 0) -> ok()
    s5: svc.accept_int(v: -req.min_i) -> ok()
  }
}
",
        )],
    );
    assert!(
        bool_cat.diagnostics.is_empty(),
        "bool_cat parse errors: {:?}",
        bool_cat.diagnostics
    );
    let bool_rep = faro_engine::check_catalog(&bool_cat);
    assert!(
        bool_rep.diagnostics.is_empty(),
        "boolean None/Some comparisons and unary -i64::MIN must not emit E_NULLABILITY_LEAK or panic: {:?}",
        bool_rep.diagnostics
    );

    // Low #1 & Low #2 (`slice.rs`): private import aliases (`PrivSecret::pub_dlq`, `PrivLocal`)
    // must be canonicalized in restricted views, and mixed `["App::Bus", "App::Secret@boundary"]`
    // must not leak `App::Secret`'s internal symbols through unknown/malformed macro attrs.
    let alias_cat = Catalog::from_sources(
        "neon_r3_slice_aliases",
        &[
            (
                "app/secret.faro",
                r#"namespace App::Secret
pub datastore pub_dlq: queue()
internal datastore secret_dlq: queue()
assumptions {
  pub A_pub: "public assumption"
}
pub component api {
  pub port ping() -> Unit effects [pure] atomic none
}
"#,
            ),
            (
                "app/bus.faro",
                r"namespace App::Bus
use std::bus::message
internal import App::Secret as PrivSecret
internal import App::Secret::{A_pub as PrivLocal}
pub message! AliasTopic(
  dlq: PrivSecret::pub_dlq,
  assumes: [PrivLocal],
  custom_ref: App::Secret::secret_dlq
) {
  payload: Unit
}
",
            ),
        ],
    );
    assert!(
        alias_cat.diagnostics.is_empty(),
        "alias_cat parse errors: {:?}",
        alias_cat.diagnostics
    );
    let mut alias_sess = WorkbenchSession::new(alias_cat);

    // Low #1: Boundary slice canonicalizes `PrivSecret::pub_dlq` -> `App::Secret::pub_dlq`
    // and `PrivLocal` -> `App::Secret::A_pub` without leaking private alias names.
    let b_res = alias_sess.slice(&SliceRequest {
        targets: vec!["App::Bus".to_owned()],
        view: SliceView::Boundary,
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(b_res.is_ok(), "boundary slice errors: {:?}", b_res.errors);
    assert!(
        b_res.rendered.contains("dlq=App::Secret::pub_dlq")
            && b_res.rendered.contains("assumes=[App::Secret::A_pub]")
            && !b_res.rendered.contains("PrivSecret")
            && !b_res.rendered.contains("PrivLocal")
            && !b_res.rendered.contains("secret_dlq"),
        "boundary slice must canonicalize private import aliases and hide secret_dlq:\n{}",
        b_res.rendered
    );

    // Low #2: Mixed full + foreign `@boundary` target hides `App::Secret::secret_dlq` on `custom_ref`.
    let mixed_res = alias_sess.slice(&SliceRequest {
        targets: vec!["App::Bus".to_owned(), "App::Secret@boundary".to_owned()],
        view: SliceView::Full,
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(
        mixed_res.is_ok(),
        "mixed slice errors: {:?}",
        mixed_res.errors
    );
    assert!(
        !mixed_res.rendered.contains("secret_dlq"),
        "mixed full + @boundary slice leaked App::Secret::secret_dlq via custom_ref:\n{}",
        mixed_res.rendered
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn hardening_carbon_r3_regressions() {
    // Medium #1 (`slice.rs`): facade target with `default_ns` set must NOT erase `@boundary`
    // on the re-exported defining namespace or expand into its internal items/macro attrs.
    let mut acme = WorkbenchSession::new(load_acme());
    let oauth_mixed = acme.slice(&SliceRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        targets: vec![
            "App::Security::Authentication".to_owned(),
            "App::Security::Authentication::OAuth@boundary".to_owned(),
        ],
        view: SliceView::Full,
        radius: 1,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(
        oauth_mixed.is_ok(),
        "oauth_mixed errors: {:?}",
        oauth_mixed.errors
    );
    assert!(
        !oauth_mixed.rendered.contains("pkce.verifyS256")
            && !oauth_mixed
                .rendered
                .contains("no_leaked_breach_obligations"),
        "facade target under default_ns erased @boundary on OAuth:\n{}",
        oauth_mixed.rendered
    );

    // Medium #1 + Medium #2 (`slice.rs`):
    // - `default_ns: Some("App::Bus")` with `["App::Facade", "App::Bus@boundary"]` hides Bus internals.
    // - 0-SliceNode `@boundary` namespace (`App::ZeroNode`) still filters `custom_ref: App::ZeroNode::secret_dlq`.
    // - Unresolved/unexpanded macro ref (`dlq: App::ZeroNode::SecretWebhook`) is hidden when `@boundary` active.
    // - Mixed `["App::Mid::Bus", "App::Mid@boundary"]` canonicalizes `App::Mid::mid_priv_alias` -> `App::Other::pub_dlq`.
    let mixed_cat = Catalog::from_sources(
        "carbon_r3_mixed_boundary",
        &[
            (
                "app/other.faro",
                r#"namespace App::Other
pub datastore pub_dlq: queue()
assumptions { pub A_pub: "public" }
"#,
            ),
            (
                "app/zeronode.faro",
                r#"namespace App::ZeroNode
pub type PublicDto = opaque
internal datastore secret_dlq: queue()
assumptions { internal A_s: "s" }
internal schedule! SecretWebhook(assumes: [A_s]) {
  payload: Unit
}
"#,
            ),
            (
                "app/mid.faro",
                r"namespace App::Mid
pub(in App::Mid) import App::Other::{pub_dlq as mid_priv_alias}
pub component api {
  pub port ok() -> Unit effects [pure] atomic none
}
",
            ),
            (
                "app/mid/bus.faro",
                r#"namespace App::Mid::Bus
use std::bus::message
import App::Other::{A_pub}
internal datastore bus_secret_dlq: queue()
assumptions { internal A_bus_secret: "secret" }
pub message! MidTopic(
  dlq: App::Mid::mid_priv_alias,
  assumes: [A_bus_secret, A_pub],
  custom_ref: App::ZeroNode::secret_dlq
) {
  payload: Unit
}
pub message! UnexpandedRefTopic(
  dlq: App::ZeroNode::SecretWebhook,
  assumes: [A_pub]
) {
  payload: Unit
}
"#,
            ),
            (
                "app/facade.faro",
                r"namespace App::Facade
pub import App::Mid::Bus::{MidTopic}
",
            ),
        ],
    );
    assert!(
        mixed_cat.diagnostics.is_empty(),
        "mixed_cat parse errors: {:?}",
        mixed_cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(mixed_cat);

    // Medium #1: `default_ns: Some("App::Mid::Bus")` with `["App::Facade", "App::Mid::Bus@boundary"]`.
    let facade_vs_boundary = sess.slice(&SliceRequest {
        default_ns: Some("App::Mid::Bus".to_owned()),
        targets: vec![
            "App::Facade".to_owned(),
            "App::Mid::Bus@boundary".to_owned(),
        ],
        view: SliceView::Full,
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(facade_vs_boundary.is_ok());
    assert!(
        facade_vs_boundary.rendered.contains("MidTopic::Lifecycle")
            && !facade_vs_boundary.rendered.contains("A_bus_secret")
            && !facade_vs_boundary.rendered.contains("bus_secret_dlq"),
        "facade target under default_ns leaked @boundary namespace internals:\n{}",
        facade_vs_boundary.rendered
    );

    // Medium #2 (1) & (2): 0-SliceNode `@boundary` namespace + unexpanded macro `None` fallback.
    let zero_node_mixed = sess.slice(&SliceRequest {
        targets: vec![
            "App::Mid::Bus".to_owned(),
            "App::ZeroNode@boundary".to_owned(),
        ],
        view: SliceView::Full,
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(
        zero_node_mixed.is_ok(),
        "zero_node_mixed errors: {:?}",
        zero_node_mixed.errors
    );
    assert!(
        !zero_node_mixed.rendered.contains("secret_dlq")
            && !zero_node_mixed.rendered.contains("SecretWebhook"),
        "0-SliceNode @boundary target leaked secret_dlq or SecretWebhook:\n{}",
        zero_node_mixed.rendered
    );

    // Medium #2 (3): Mixed `["App::Mid::Bus", "App::Mid@boundary"]` canonicalizes `mid_priv_alias`.
    let mid_alias_mixed = sess.slice(&SliceRequest {
        targets: vec!["App::Mid::Bus".to_owned(), "App::Mid@boundary".to_owned()],
        view: SliceView::Full,
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(mid_alias_mixed.is_ok());
    assert!(
        mid_alias_mixed.rendered.contains("dlq=App::Other::pub_dlq")
            && !mid_alias_mixed.rendered.contains("mid_priv_alias"),
        "mixed full + @boundary slice leaked non-pub alias mid_priv_alias:\n{}",
        mid_alias_mixed.rendered
    );

    // Low #1 & Low #2 (`e2_interval.rs`): `SpecFn` nested options, `requires: in.x == Some(3)`
    // interval narrowing, and `Some(None)` not treated as non-`None`.
    let e2_cat = Catalog::from_sources(
        "carbon_r3_e2",
        &[(
            "app/mod.faro",
            r"namespace App::Mod
type OptInt = Int(1..10)?
pub spec fn bad_spec(x: Option<Int(1..10)?>) -> OptInt?
pub component svc {
  pub port exact_some(x: Int(1..10)?) -> Int(1..5) effects [pure] atomic none {
    requires: in.x == Some(3)
    ensures_ok: out >= in.x
  }
  pub port some_none(x: Int(1..10)?) -> Unit effects [pure] atomic none {
    requires: in.x == Some(None)
  }
  pub port entry() -> Unit effects [pure] atomic none
}
flow f_bad_some_val : exemplary for svc.entry {
  steps {
    s1: svc.exact_some(x: Some(2)) -> ok()
    s2: svc.some_none() -> ok()
  }
}
",
        )],
    );
    assert!(
        e2_cat.diagnostics.is_empty(),
        "e2_cat parse errors: {:?}",
        e2_cat.diagnostics
    );
    let e2_rep = faro_engine::check_catalog(&e2_cat);
    // Low #1: 2 E_NESTED_OPTION on `bad_spec` (param + return).
    let spec_nested = e2_rep
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_NESTED_OPTION")
        .count();
    assert_eq!(
        spec_nested, 2,
        "SpecFn param & return nested options must emit 2 E_NESTED_OPTION: {:?}",
        e2_rep.diagnostics
    );
    // Low #2a: `exact_some` port itself is realizable (in.x narrowed to 3..=3 <= 5), while
    // callsite `svc.exact_some(x: Some(2))` emits `E_CONTRACT_MISMATCH` (2..=2 outside 3..=3).
    assert!(
        !e2_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains("unrealizable")),
        "requires: in.x == Some(3) must narrow in.x to 3..=3 so port is realizable: {:?}",
        e2_rep.diagnostics
    );
    assert!(
        e2_rep.diagnostics.iter().any(|(_, d)| {
            d.code == "E_CONTRACT_MISMATCH"
                && d.message.contains("f_bad_some_val")
                && d.message.contains("3..=3")
        }),
        "svc.exact_some(x: Some(2)) must emit E_CONTRACT_MISMATCH against 3..=3: {:?}",
        e2_rep.diagnostics
    );
    // Low #2b: `Some(None)` must NOT narrow `some_none.x` to required (no E_UNMAPPED_INPUT on s2).
    assert!(
        !e2_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNMAPPED_INPUT" && d.message.contains("some_none")),
        "requires: in.x == Some(None) must not mark x non-optional: {:?}",
        e2_rep.diagnostics
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn hardening_neon_r4_regressions() {
    // Medium #2 & Low #1 (`e2_interval.rs`): `Bool?` operands in `&&`/`||`/`implies` must still
    // emit `E_NULLABILITY_LEAK`, and `orders.coupon_code?` diagnostic must include `.coupon_code`.
    let e2_cat = Catalog::from_sources(
        "neon_r4_e2",
        &[(
            "app/mod.faro",
            r"namespace App::Mod
datastore db: relational()
schema orders @ db {
  id: Id<orders> @pk
  coupon_code: Text(1..32, bytes)?
}
pub component svc {
  pub port bad_col(c: orders.coupon_code?) -> Unit effects [pure] atomic none
  pub port accept_bool(flag: Bool) -> Unit effects [pure] atomic none
  pub port entry(opt_flag: Bool?, opt_int: Int(1..10)?) -> Unit effects [pure] atomic none
}
flow f_opt_bool_logic : exemplary for svc.entry {
  steps {
    s1: svc.accept_bool(flag: req.opt_flag && true) -> ok()
    s2: svc.accept_bool(flag: req.opt_flag || false) -> ok()
    s3: svc.accept_bool(flag: req.opt_flag implies true) -> ok()
    s4: svc.accept_bool(flag: !req.opt_flag) -> ok()
    s5: svc.accept_bool(flag: !(req.opt_flag && true)) -> ok()
    s6: svc.accept_bool(flag: req.opt_int in 1..5) -> ok()
    s7: svc.accept_bool(flag: req.opt_int in [1, 2, 3]) -> ok()
  }
}
flow f_not_eq_none_ok : exemplary for svc.entry {
  steps {
    s1: svc.accept_bool(flag: !(req.opt_flag != None)) -> ok()
  }
}
",
        )],
    );
    assert!(
        e2_cat.diagnostics.is_empty(),
        "parse errors: {:?}",
        e2_cat.diagnostics
    );
    let e2_rep = faro_engine::check_catalog(&e2_cat);
    let bool_leaks = e2_rep
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_NULLABILITY_LEAK" && d.message.contains("f_opt_bool_logic"))
        .count();
    assert_eq!(
        bool_leaks, 7,
        "Bool? in &&, ||, implies, !, !(..), and Int? in 1..5 / [1,2,3] must emit 7 E_NULLABILITY_LEAK: {:?}",
        e2_rep.diagnostics
    );
    assert!(
        !e2_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_NULLABILITY_LEAK" && d.message.contains("f_not_eq_none_ok")),
        "!(req.opt_flag != None) is non-optional Bool and must not emit E_NULLABILITY_LEAK: {:?}",
        e2_rep.diagnostics
    );
    assert!(
        e2_rep.diagnostics.iter().any(|(_, d)| {
            d.code == "E_NESTED_OPTION" && d.message.contains("orders.coupon_code?")
        }),
        "E_NESTED_OPTION on orders.coupon_code? must include `.coupon_code`: {:?}",
        e2_rep.diagnostics
    );

    // Medium #1 (`slice.rs`): `@boundary` on facade-aliased 0-SliceNode namespace (`App::Facade::Zero@boundary`)
    // and empty `pub component` (`App::ZeroNode::empty_api@boundary`, `empty_api@boundary`) must populate
    // `boundary_namespaces` and hide `App::ZeroNode::secret_dlq`.
    let bcat = Catalog::from_sources(
        "neon_r4_empty_boundary",
        &[
            (
                "app/zeronode.faro",
                r"namespace App::ZeroNode
pub type PublicDto = opaque
internal datastore secret_dlq: queue()
pub component empty_api {}
",
            ),
            (
                "app/facade.faro",
                r"namespace App::Facade
pub import App::ZeroNode as Zero
pub import App::ZeroNode::{empty_api}
",
            ),
            (
                "app/bus.faro",
                r#"namespace App::Bus
use std::bus::message
assumptions { pub A_pub: "public" }
pub message! BusTopic(
  assumes: [A_pub],
  custom_ref: App::ZeroNode::secret_dlq
) {
  payload: Unit
}
"#,
            ),
            (
                "app/caller.faro",
                r"namespace App::Caller
import App::Facade as Fac
pub component c {
  pub port p() -> Unit effects [pure] atomic none
}
",
            ),
        ],
    );
    assert!(
        bcat.diagnostics.is_empty(),
        "bcat parse errors: {:?}",
        bcat.diagnostics
    );
    let mut sess = WorkbenchSession::new(bcat);
    for (label, default_ns, targets) in [
        (
            "facade alias to 0-SliceNode ns",
            None,
            vec![
                "App::Bus".to_owned(),
                "App::Facade::Zero@boundary".to_owned(),
            ],
        ),
        (
            "default_ns alias Fac::Zero@boundary",
            Some("App::Caller".to_owned()),
            vec!["App::Bus".to_owned(), "Fac::Zero@boundary".to_owned()],
        ),
        (
            "empty component FQN",
            None,
            vec![
                "App::Bus".to_owned(),
                "App::ZeroNode::empty_api@boundary".to_owned(),
            ],
        ),
        (
            "empty component short name",
            None,
            vec!["App::Bus".to_owned(), "empty_api@boundary".to_owned()],
        ),
        (
            "empty component via facade",
            None,
            vec![
                "App::Bus".to_owned(),
                "App::Facade::empty_api@boundary".to_owned(),
            ],
        ),
    ] {
        let res = sess.slice(&SliceRequest {
            default_ns,
            targets,
            view: SliceView::Full,
            radius: 0,
            max_tokens: 4000,
            ..SliceRequest::default()
        });
        assert!(res.is_ok(), "{label} slice errors: {:?}", res.errors);
        assert!(
            !res.rendered.contains("secret_dlq"),
            "{label} leaked App::ZeroNode::secret_dlq:\n{}",
            res.rendered
        );
    }

    // `neon-r5` Low #1: `default_ns: Some("App::Bus"), targets: ["App::Bus"]` (without `@boundary`)
    // must still redact inaccessible foreign `App::ZeroNode::secret_dlq` on scalar/unknown attrs.
    let self_ns_foreign = sess.slice(&SliceRequest {
        default_ns: Some("App::Bus".to_owned()),
        targets: vec!["App::Bus".to_owned()],
        view: SliceView::Full,
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(
        self_ns_foreign.is_ok(),
        "self_ns_foreign errors: {:?}",
        self_ns_foreign.errors
    );
    assert!(
        self_ns_foreign.rendered.contains("BusTopic::Lifecycle")
            && !self_ns_foreign.rendered.contains("secret_dlq"),
        "default_ns == meta.ns leaked inaccessible foreign App::ZeroNode::secret_dlq:\n{}",
        self_ns_foreign.rendered
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn webhook_slice_hints_enforce_boundary_and_visibility() {
    // 1. Showcase slice renders webhook callsite attrs + `allowed_args`.
    let showcase_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo root")
        .join("examples/webhook-showcase");
    let showcase = Catalog::load(&showcase_dir).expect("load webhook-showcase");
    let mut showcase_sess = WorkbenchSession::new(showcase);
    let full = showcase_sess.slice(&SliceRequest {
        targets: vec!["App::Payments::Webhooks".to_owned()],
        view: SliceView::Full,
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(full.is_ok(), "showcase slice errors: {:?}", full.errors);
    let expected_hint = "[via std::http::webhook! PspSettlementWebhook(signature=hmac_sha256, replay_window_ms=300_000, dedup_key=delivery_id, partition=order_id, assumes=[A_hmac_secret_rotated,A_replay_clock_skew]; allowed_args: signature,replay_window_ms,dedup_key,partition,assumes)]";
    assert!(
        full.rendered.contains(expected_hint),
        "expected webhook callsite hint `{expected_hint}` in:\n{}",
        full.rendered
    );

    // 2. Boundary / default_ns / facade / `@boundary` encapsulation + alias canonicalization.
    let enc_cat = Catalog::from_sources(
        "webhook_slice_encapsulation",
        &[
            (
                "app/secret.faro",
                r#"namespace App::Secret
pub datastore pub_store: queue()
internal datastore secret_store: queue()
assumptions {
  pub A_pub: "public assumption"
  internal A_hidden: "hidden assumption"
}
"#,
            ),
            (
                "app/caller.faro",
                r"namespace App::Caller
pub component caller_api {
  pub port ping() -> Unit effects [pure] atomic none
}
",
            ),
            (
                "app/hooks.faro",
                r#"namespace App::Hooks
use std::http::webhook
internal import App::Secret as PrivSec
internal import App::Secret::{A_pub as PrivPubAssume}
assumptions {
  internal A_local_secret: "local secret"
}
internal datastore local_secret_ds: queue()
pub webhook! CleanHook(
  signature: hmac_sha256,
  replay_window_ms: 60_000,
  dedup_key: delivery_id,
  partition: order_id,
  assumes: [A_local_secret, PrivPubAssume],
  custom_leak: App::Secret::secret_store
) {
  payload: { delivery_id: Text(1..64, bytes), order_id: Text(1..64, bytes) }
}
pub webhook! LeakyFieldHook(
  signature: ed25519,
  dedup_key: local_secret_ds,
  partition: PrivSec.secret_store,
  assumes: [PrivPubAssume]
) {
  payload: Unit
}
"#,
            ),
            (
                "app/facade.faro",
                r"namespace App::Facade
pub import App::Hooks::{CleanHook, LeakyFieldHook}
",
            ),
        ],
    );
    assert!(
        enc_cat.diagnostics.is_empty(),
        "enc_cat parse errors: {:?}",
        enc_cat.diagnostics
    );
    let mut sess = WorkbenchSession::new(enc_cat);

    // Boundary view canonicalizes `PrivPubAssume` -> `App::Secret::A_pub` and redacts internals.
    let boundary = sess.slice(&SliceRequest {
        targets: vec!["App::Hooks".to_owned()],
        view: SliceView::Boundary,
        radius: 0,
        max_tokens: 4000,
        ..SliceRequest::default()
    });
    assert!(boundary.is_ok(), "boundary errors: {:?}", boundary.errors);
    assert!(
        boundary.rendered.contains("signature=hmac_sha256")
            && boundary.rendered.contains("replay_window_ms=60_000")
            && boundary.rendered.contains("dedup_key=delivery_id")
            && boundary.rendered.contains("partition=order_id")
            && boundary.rendered.contains("assumes=[App::Secret::A_pub]")
            && boundary
                .rendered
                .contains("allowed_args: signature,replay_window_ms,dedup_key,partition,assumes")
            && !boundary.rendered.contains("A_local_secret")
            && !boundary.rendered.contains("PrivPubAssume")
            && !boundary.rendered.contains("PrivSec")
            && !boundary.rendered.contains("local_secret_ds")
            && !boundary.rendered.contains("secret_store"),
        "webhook boundary slice leaked internal/alias symbols:\n{}",
        boundary.rendered
    );

    // Facade + default_ns + foreign `@boundary` enforce identical encapsulation.
    for (label, default_ns, targets) in [
        ("facade target", None, vec!["App::Facade".to_owned()]),
        (
            "foreign default_ns",
            Some("App::Caller".to_owned()),
            vec!["App::Hooks".to_owned()],
        ),
        (
            "mixed @boundary",
            None,
            vec!["App::Hooks".to_owned(), "App::Secret@boundary".to_owned()],
        ),
    ] {
        let res = sess.slice(&SliceRequest {
            default_ns,
            targets,
            view: SliceView::Full,
            radius: 0,
            max_tokens: 4000,
            ..SliceRequest::default()
        });
        assert!(res.is_ok(), "{label} slice errors: {:?}", res.errors);
        assert!(
            !res.rendered.contains("secret_store"),
            "{label} leaked App::Secret::secret_store:\n{}",
            res.rendered
        );
        if label != "mixed @boundary" {
            assert!(
                !res.rendered.contains("A_local_secret")
                    && !res.rendered.contains("PrivPubAssume")
                    && !res.rendered.contains("local_secret_ds"),
                "{label} leaked local internals/aliases:\n{}",
                res.rendered
            );
        }
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn webhook_pattern_owned_dangling_assume_lift_and_opline_mutation() {
    let showcase_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo root")
        .join("examples/webhook-showcase");
    let showcase = Catalog::load(&showcase_dir).expect("load webhook-showcase");
    let mut sess = WorkbenchSession::new(showcase);

    // 1. Editing existing synthesized webhook machine -> `E_PATTERN_OWNED` with webhook allowed args.
    let owned_existing = sess.what_if(&WhatIfRequest {
        shared: vec![
            "set App::Payments::Webhooks::PspSettlementWebhook::Lifecycle.instances = 3".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        owned_existing.variants[0].patch_errors.iter().any(|e| {
            e.code == "E_PATTERN_OWNED"
                && e.message.contains("std::http::webhook")
                && e.message.contains(
                    "allowed args: signature, replay_window_ms, dedup_key, partition, assumes",
                )
        }),
        "expected E_PATTERN_OWNED on existing webhook Lifecycle, got {:?}",
        owned_existing.variants[0].patch_errors
    );

    // 2. Freshly added webhook + edit to its Lifecycle -> `E_PATTERN_OWNED` with webhook allowed args.
    let owned_fresh = sess.what_if(&WhatIfRequest {
        shared: vec![
            "add std::http::webhook! App::Payments::Webhooks::FreshHook (signature: hmac_sha256, assumes: [A_hmac_secret_rotated])"
                .to_owned(),
            "del App::Payments::Webhooks::FreshHook::Lifecycle.t_receive".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        owned_fresh.variants[0].patch_errors.iter().any(|e| {
            e.code == "E_PATTERN_OWNED"
                && e.message.contains("std::http::webhook")
                && e.message.contains(
                    "allowed args: signature, replay_window_ms, dedup_key, partition, assumes",
                )
        }),
        "expected E_PATTERN_OWNED on fresh webhook Lifecycle, got {:?}",
        owned_fresh.variants[0].patch_errors
    );

    // 3. Deleting referenced webhook macro -> `E_DANGLING`.
    let dangling = sess.what_if(&WhatIfRequest {
        shared: vec!["del App::Payments::Webhooks::PspSettlementWebhook".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        dangling.variants[0]
            .patch_errors
            .iter()
            .any(|e| e.code == "E_DANGLING"),
        "expected E_DANGLING on deleting PspSettlementWebhook, got {:?}",
        dangling.variants[0].patch_errors
    );

    // 4. Op-line mutation on webhook callsite succeeds cleanly.
    let mutated = sess.what_if(&WhatIfRequest {
        shared: vec![
            "set App::Payments::Webhooks::PspSettlementWebhook.replay_window_ms = 600_000"
                .to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        mutated.variants[0].patch_errors.is_empty(),
        "unexpected patch errors: {:?}",
        mutated.variants[0].patch_errors
    );
    assert!(
        mutated.variants[0].findings.is_empty(),
        "unexpected check findings: {:?}",
        mutated.variants[0].findings
    );

    // 5. Lifting all webhook assumptions triggers `E_LIB_HIDDEN_ASSUMPTION`.
    let lifted = sess.what_if(&WhatIfRequest {
        assume_lift: vec![
            "App::Payments::Webhooks::A_hmac_secret_rotated".to_owned(),
            "App::Payments::Webhooks::A_replay_clock_skew".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        lifted.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "E_LIB_HIDDEN_ASSUMPTION"),
        "lifting all webhook assumptions must trigger E_LIB_HIDDEN_ASSUMPTION: {:?}",
        lifted.variants[0].findings
    );

    // 6. `refs.rs` must not treat webhook `dedup_key` (`FieldRef`) or `signature` (`Keyword`) as
    //    catalog symbol refs causing false-positive `E_DANGLING` when deleting same-named types.
    let no_false_dangling_cat = Catalog::from_sources(
        "webhook_no_false_dangling",
        &[(
            "app/hooks.faro",
            r#"namespace App::Hooks
use std::http::webhook
assumptions { pub A_ok: "ok" }
pub type delivery_id = Text(1..128, bytes)
pub type none = Unit
pub webhook! PspHook(
  signature: none,
  dedup_key: delivery_id,
  assumes: [A_ok]
) {
  payload: { delivery_id: Text(1..128, bytes) }
}
"#,
        )],
    );
    assert!(
        no_false_dangling_cat.diagnostics.is_empty(),
        "{:?}",
        no_false_dangling_cat.diagnostics
    );
    let mut no_dang_sess = WorkbenchSession::new(no_false_dangling_cat);
    let del_res = no_dang_sess.what_if(&WhatIfRequest {
        shared: vec![
            "del App::Hooks::delivery_id".to_owned(),
            "del App::Hooks::none".to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        del_res.variants[0].patch_errors.is_empty(),
        "deleting unused types matching webhook FieldRef/Keyword names must not emit E_DANGLING: {:?}",
        del_res.variants[0].patch_errors
    );
}

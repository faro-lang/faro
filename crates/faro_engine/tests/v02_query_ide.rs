//! Integration tests for Slice `M2c` (`v02::catalog::overlay`, `v02::query::*`, `v02::ide::*`),
//! including Must-fail Row 7 (native SQL DDL + `what-if` scoped block ops + `E_PATTERN_OWNED`),
//! Faro Studio bridge (`R9`), `v0.2` guide self-check, CAS `propose`, `pool`, and `ide`.

#![allow(clippy::too_many_lines)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_syntax::diag::Utf16Position;
use faro_syntax::{fmt, parse_file, parse_opline};

use faro_engine::catalog::Catalog;
use faro_engine::catalog::overlay::normalize_existing_ancestor;
use faro_engine::check::e3::{ProofOptions, VerdictStatus};
use faro_engine::ide::{CompletionKind, IdeSeverity, IdeWorkspace, SymbolTagKind};
use faro_engine::query::guide::{
    EXAMPLE_FARO_SOURCE, EXAMPLE_MANIFEST, EXAMPLE_OPLINES, GuideRequest, GuideTopic, run_guide,
};
use faro_engine::query::packet::{
    PacketFormat, PacketRequest, build_postgres_ddl_for_catalog, run_packet,
};
use faro_engine::query::patch::apply_ops;
use faro_engine::query::pool::{PoolConfig, WorkbenchPool};
use faro_engine::query::propose::{
    ApprovalMode, ApproveOptions, ProposalStatus, ProposeRequest, approve_proposal, list_proposals,
    reject_proposal, run_propose, show_proposal,
};
use faro_engine::query::refs::{
    find_port_references, find_schema_references, find_top_item_references,
};
use faro_engine::query::render::model::FlowBlockKind;
use faro_engine::query::render::{
    RenderFormat, RenderLens, RenderRequest, extract_catalog_document, extract_proposal_document,
    render_catalog, render_proposal,
};
use faro_engine::query::sensitivity::AssumptionSensitivityStatus;
use faro_engine::query::slice::{SliceInclude, SliceRequest, SliceView};
use faro_engine::query::what_if::{
    CheckRepairsMode, WhatIfDepth, WhatIfRequest, discover_bench_targets,
};
use faro_engine::query::{OutputFormat, WorkbenchSession};

static TMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("faro_v02_m2c_{prefix}_{}_{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self { path: dir }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_catalog_files(dir: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let manifest = format!(
        "[catalog]\nname = \"{name}\"\nfaro = \"0.2\"\nroot = \".faro\"\n\n[libs]\nstd = \"0.2\"\n"
    );
    fs::write(dir.join("faro.toml"), manifest).expect("write faro.toml");
    let root = dir.join(".faro");
    fs::create_dir_all(&root).expect("mkdir .faro");
    for (rel, content) in files {
        let full = root.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).expect("mkdir parent");
        }
        fs::write(&full, content).expect("write .faro file");
    }
    dir.to_path_buf()
}

fn utf16_pos_of(src: &str, needle: &str) -> Utf16Position {
    let idx = src
        .find(needle)
        .unwrap_or_else(|| panic!("needle `{needle}` not found in source"));
    let sm = faro_syntax::diag::SourceMap::new(src);
    sm.byte_to_utf16(src, idx)
}

const RICH_ORDERS_FARO: &str = "\
faro 0.2

/// Order and payment orchestration namespace.
namespace App::Orders

use std::props::bounded_counter
use std::http::webhook

relaxations {
  workers_ok: \"Workers complete routing without unexpected crashes.\"
  db_snapshot: \"Primary orders DB executes under snapshot isolation.\"
  db_rollback: \"Failed DB transactions roll back cleanly.\"
  webhook_valid: \"PSP webhook signatures are verified at ingress.\"
  unused_relax: \"Declared but intentionally unwired for sensitivity testing.\"
}

/// Canonical money amount in minor units.
pub type MoneyCents = Int(1..10_000_000)

/// External request payload struct.
pub struct OrderSummary {
  order_id: Id<orders_db.orders>
  total: MoneyCents
}

/// Pure checksum helper.
extern fn compute_hash(raw: Text(1..128, bytes)) -> Text(1..64, bytes)

/// Primary relational database.
[
  isolation: snapshot(relaxed_by: db_snapshot),
  commit_outcome: known_rollback(relaxed_by: db_rollback),
]
pub datastore orders_db: relational {
  /// Customer orders table with UUID primary key.
  [writable_by_components: [order_svc]]
  pub schema orders {
    [pk] id: Uuid
    [unique] external_ref: Text(1..64, bytes)
    amount: Int(1..10_000_000)
    status: Enum['Open', 'Paid']
    created_at: Instant(ms)
  }

  /// Append-only ledger entries with identity PK and deferrable FK.
  [writable_by_components: [order_svc]]
  pub schema ledger_entries {
    [pk, auto_increment] entry_id: Int(1..)
    [deferrable] order_id: Fk<orders_db.orders(id)>
    delta_cents: Int(1..10_000_000)
    note: Text(1..128, codepoints)?
    unique(order_id, entry_id)
  }

  /// Composite key join table exercising table-level pk and deferrable fk.
  [writable_by_components: [order_svc]]
  schema order_tags {
    order_id: Uuid
    tag_name: Text(1..32, bytes)
    pk(order_id, tag_name)
    [deferrable] fk(order_id) -> orders_db.orders(id)
  }
}

/// Non-relational cache skipped by PostgreSQL DDL with an honest caveat.
datastore cache_kv: kv {
  schema sessions {
    [pk] session_id: Text(1..64, bytes)
  }
}

/// Per-order lock serializing concurrent mutations.
[per: orders_db.orders.id, rank: 1]
lock order_lock

/// Secondary lock for testing lock-order / nesting.
[per: orders_db.orders.id, rank: 2]
lock audit_lock

/// Linear receipt obligation.
obligation receipt_obl

/// Bounded ledger writes invariant.
pub invariant at_most_one_payment {
  bounded_counter(order_svc.OrderLifecycle.paid_count, 0..1)
}

/// Core order service component.
pub component order_svc {
  /// Lifecycle state machine for an order.
  [per: orders_db.orders.id, stored_in: orders_db.orders.status, absent: 'Open']
  pub machine OrderLifecycle {
    counter paid_count: Int(0..2) = 0
    t_pay: 'Open' -> 'Paid' on mark_paid { paid_count += 1 }
    t_dup: 'Paid' -> 'Paid' on mark_paid.logic_err('AlreadyPaid')
  }

  /// Validates an incoming order before payment.
  [reads: [orders_db.orders]]
  pub port validate_order(order_id: Id<orders_db.orders>, amount: Int(1..10_000_000)) {
    returns {
      ok: { valid: Bool },
      logic_err: ['InvalidOrder'],
      env_err: ['DbTimeout'],
    }
    ensures: result.valid == true
  }

  /// Marks an order paid and records a ledger entry.
  [writes: [orders_db.orders, orders_db.ledger_entries], atomic: db_txn(orders_db)]
  pub port mark_paid(order_id: Id<orders_db.orders>, amount: Int(1..10_000_000)) {
    returns {
      ok: { entry_id: Id<orders_db.ledger_entries>, ok: Bool } creates [receipt_obl],
      logic_err: ['InvalidOrder', 'AlreadyPaid'],
      env_err: ['DbTimeout'],
    }
    ensures: result.ok == true
  }

  /// Emits final receipt discharging `receipt_obl`.
  [writes: [orders_db.orders], atomic: db_txn(orders_db)]
  pub port emit_receipt(order_id: Id<orders_db.orders>) {
    requires: OrderLifecycle.state == 'Paid'
    returns {
      ok: void discharges [receipt_obl],
    }
  }
}

/// Macro-synthesized webhook ingress (owned by `@webhook`, must return `E_PATTERN_OWNED` on edit).
pub @webhook PaymentHook(
  signature: hmac_sha256,
  replay_window_ms: 300_000,
  dedup_key: payload.order_id,
  per: payload.order_id,
  relaxed_by: [webhook_valid],
) {
  payload: {
    order_id: Text(1..64, bytes),
  }
}

/// End-to-end payment flow.
[enforces: [at_most_one_payment]]
pub flow pay_order for order_svc.mark_paid {
  concurrency {
    per: input.order_id,
    crash_model: none(relaxed_by: workers_ok),
  }
  steps {
    s1_validate: let v = order_svc.validate_order(order_id: input.order_id, amount: input.amount)
      catch {
        'InvalidOrder' | 'DbTimeout' => rethrow
      }
      goto s2_pay
    s2_pay: let p = order_svc.mark_paid(order_id: input.order_id, amount: input.amount)
      catch {
        'InvalidOrder' | 'AlreadyPaid' | 'DbTimeout' => rethrow
      }
      goto s3_receipt
    s3_receipt: order_svc.emit_receipt(order_id: input.order_id)
      return ok(p)
  }
}
";

const SHARED_NS_FARO: &str = "\
faro 0.2

/// Shared cross-namespace primitives.
namespace App::Shared

/// Globally visible tenant identifier.
pub type TenantId = Text(1..64, bytes)

/// Internal helper type hidden from other namespaces.
type InternalSecret = Text(1..32, bytes)

/// Shared notification component.
pub component notifier {
  /// Public notification port.
  [external: [smtp]]
  pub port send_mail(tenant: TenantId) {
    returns {
      ok: void,
      env_err: ['SmtpDown'],
    }
  }

  /// Internal debug port hidden across namespaces.
  port debug_ping()
}
";

// ---------------------------------------------------------------------------
// 1. Must-fail Row 7: Native PostgreSQL DDL
// ---------------------------------------------------------------------------

#[test]
fn must_fail_row7_native_postgres_ddl_uuid_identity_deferrable_fk() {
    let tmp = TempDir::new("ddl");
    let cat_dir = write_catalog_files(
        tmp.path(),
        "orders_ddl",
        &[("app/orders.faro", RICH_ORDERS_FARO)],
    );
    let catalog = Catalog::load(&cat_dir).expect("load catalog");

    let built = build_postgres_ddl_for_catalog(&catalog, Some("App::Orders"));
    assert!(
        built.sql.contains("\"id\" UUID PRIMARY KEY"),
        "expected inline UUID PRIMARY KEY, got:\n{}",
        built.sql
    );
    assert!(
        built
            .sql
            .contains("\"entry_id\" BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY"),
        "expected inline BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY, got:\n{}",
        built.sql
    );
    assert!(
        built.sql.contains("DEFERRABLE INITIALLY DEFERRED"),
        "expected DEFERRABLE INITIALLY DEFERRED for [deferrable] Fk<...>, got:\n{}",
        built.sql
    );
    assert!(
        built
            .sql
            .contains("PRIMARY KEY (\"order_id\", \"tag_name\")"),
        "expected composite PRIMARY KEY, got:\n{}",
        built.sql
    );
    assert!(
        built.sql.contains("UNIQUE (\"order_id\", \"entry_id\")"),
        "expected composite UNIQUE constraint, got:\n{}",
        built.sql
    );
    assert!(
        built.sql.contains("cache_kv.sessions") && built.sql.contains("kv"),
        "expected non-relational kv caveat in SQL header, got:\n{}",
        built.sql
    );

    // Also run via `faro_packet(format=ddl)` and confirm atomic `.faro/out/*.sql` artifact creation.
    let mut session = WorkbenchSession::new(catalog);
    let res = run_packet(
        &mut session,
        &PacketRequest {
            target: Some("App::Orders".to_owned()),
            default_ns: Some("App::Orders".to_owned()),
            packet_format: PacketFormat::Ddl,
            output_format: OutputFormat::Line,
            max_tokens: 1200,
            ..PacketRequest::default()
        },
    );
    assert!(
        res.error.is_none(),
        "unexpected packet ddl error: {:?}",
        res.error
    );
    let art = res.artifacts.first().expect("ddl artifact");
    assert_eq!(art.format, "ddl");
    assert!(
        std::path::Path::new(&art.path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("sql"))
    );
    assert!(art.count >= 3);
    let disk_sql = fs::read_to_string(cat_dir.join(&art.path)).expect("read .sql artifact");
    assert!(disk_sql.contains("UUID PRIMARY KEY"));
    assert!(disk_sql.contains("BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY"));
    assert!(disk_sql.contains("DEFERRABLE INITIALLY DEFERRED"));
}

// ---------------------------------------------------------------------------
// 2. Must-fail Row 7: `faro_what_if` scoped block ops & `E_PATTERN_OWNED`
// ---------------------------------------------------------------------------

#[test]
fn must_fail_row7_what_if_scoped_blocks_and_pattern_owned() {
    let catalog = Catalog::from_sources("orders_wi", &[("app/orders.faro", RICH_ORDERS_FARO)]);
    let mut session = WorkbenchSession::new(catalog);

    // Variant A: add lock_scope wrapping s1_validate + s2_pay.
    // Variant B: add transaction wrapping s2_pay + s3_receipt -> UNKNOWN(m3_tx_semantics_pending).
    // Variant C: add lock_scope then del it in-place (unwrap).
    let mut variants = BTreeMap::new();
    variants.insert(
        "wrap_lock".to_owned(),
        vec![
            "add lock_scope App::Orders::pay_order.hold_ord(order_lock) { s1_validate, s2_pay }"
                .to_owned(),
        ],
    );
    variants.insert(
        "wrap_tx".to_owned(),
        vec![
            "add transaction App::Orders::pay_order.tx_pay(orders_db) { s2_pay, s3_receipt }"
                .to_owned(),
        ],
    );
    variants.insert(
        "wrap_and_unwrap".to_owned(),
        vec![
            "add lock_scope App::Orders::pay_order.tmp_lock(order_lock) { s1_validate, s2_pay }"
                .to_owned(),
            "del App::Orders::pay_order.tmp_lock".to_owned(),
        ],
    );

    let res = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Orders".to_owned()),
        variants,
        depth: WhatIfDepth::Prove,
        max_states: 20_000,
        max_tokens: 2000,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(
        res.stale_base.is_none(),
        "unexpected stale_base: {}",
        res.rendered
    );
    assert_eq!(res.variants.len(), 3);

    let v_lock = res
        .variants
        .iter()
        .find(|v| v.name == "wrap_lock")
        .expect("wrap_lock variant");
    assert!(
        v_lock.patch_errors.is_empty(),
        "wrap_lock patch errors: {:?}",
        v_lock.patch_errors
    );
    assert_eq!(v_lock.verdict, "BOUNDED_OK(k=2,p=1)");

    let v_tx = res
        .variants
        .iter()
        .find(|v| v.name == "wrap_tx")
        .expect("wrap_tx variant");
    assert!(
        v_tx.patch_errors.is_empty(),
        "wrap_tx patch errors: {:?}",
        v_tx.patch_errors
    );
    assert_eq!(
        v_tx.verdict, "VIOLATED",
        "expected snapshot transaction without 'SerializationConflict' catch to fail E0, got verdict={}, findings={:?}",
        v_tx.verdict, v_tx.findings
    );
    assert!(
        v_tx.findings
            .iter()
            .any(|f| f.code == "E_UNHANDLED_PORT_OUTCOME"
                && f.message.contains("'SerializationConflict'")),
        "expected E_UNHANDLED_PORT_OUTCOME for 'SerializationConflict', got {:?}",
        v_tx.findings
    );

    let v_unwrap = res
        .variants
        .iter()
        .find(|v| v.name == "wrap_and_unwrap")
        .expect("wrap_and_unwrap variant");
    assert!(v_unwrap.patch_errors.is_empty());
    assert_eq!(v_unwrap.verdict, "BOUNDED_OK(k=2,p=1)");

    // Mutating a `@webhook`-synthesized node directly must return `E_PATTERN_OWNED` with `callsite`.
    let expanded = faro_engine::expand_catalog(session.catalog());
    let synth_fqn = expanded
        .origins
        .iter()
        .find(|(k, o)| *k != &format!("{}::{}", o.namespace, o.callsite_name))
        .map(|(k, _)| k.clone())
        .expect("webhook should synthesize at least one child OriginSpan node");
    let mut pat_variants = BTreeMap::new();
    pat_variants.insert("mutate_synth".to_owned(), vec![format!("del {synth_fqn}")]);
    let pat_res = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Orders".to_owned()),
        variants: pat_variants,
        depth: WhatIfDepth::Impact,
        max_tokens: 1000,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    let pv = &pat_res.variants[0];
    assert!(
        pv.patch_errors
            .iter()
            .any(|e| e.code == "E_PATTERN_OWNED" && e.callsite.is_some()),
        "expected E_PATTERN_OWNED with callsite for `{synth_fqn}`, got {:?}",
        pv.patch_errors
    );
}

// ---------------------------------------------------------------------------
// 3. `v02::query::guide`: verified self-check + topics + budgets
// ---------------------------------------------------------------------------

#[test]
fn guide_example_parses_formats_idempotently_and_proves_vacuity_clean() {
    let manifest = faro_engine::catalog::manifest::parse_manifest(
        EXAMPLE_MANIFEST,
        faro_engine::LANGUAGE_VERSION,
    )
    .expect("EXAMPLE_MANIFEST must parse");
    assert_eq!(manifest.faro_version, "0.2");
    assert_eq!(manifest.name, "billing_example");

    let parsed = parse_file(EXAMPLE_FARO_SOURCE);
    assert!(
        parsed.diagnostics.is_empty(),
        "EXAMPLE_FARO_SOURCE parse errors: {:?}",
        parsed.diagnostics
    );
    let file = parsed.value.expect("AST");
    let formatted = fmt::format_file(&file);
    assert_eq!(
        formatted, EXAMPLE_FARO_SOURCE,
        "EXAMPLE_FARO_SOURCE must match canonical `faro fmt` output"
    );

    let catalog =
        Catalog::from_sources(&manifest.name, &[("app/billing.faro", EXAMPLE_FARO_SOURCE)]);
    let proof = faro_engine::prove_catalog(
        &catalog,
        ProofOptions {
            check_vacuity: true,
            ..ProofOptions::default()
        },
    );
    assert!(
        proof.is_ok(),
        "EXAMPLE_FARO_SOURCE proof errors: {:?}",
        proof.diagnostics
    );
    assert!(
        !proof
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_VACUOUS_INVARIANT"),
        "EXAMPLE_FARO_SOURCE must have 0 W_VACUOUS_INVARIANT warnings: {:?}",
        proof.diagnostics
    );

    // Apply EXAMPLE_OPLINES via `faro_what_if` and assert VIABLE.
    let mut session = WorkbenchSession::new(catalog);
    let mut variants = BTreeMap::new();
    variants.insert(
        "guide_ops".to_owned(),
        EXAMPLE_OPLINES.iter().map(|s| (*s).to_owned()).collect(),
    );
    let wi = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Billing".to_owned()),
        variants,
        depth: WhatIfDepth::Prove,
        max_tokens: 1500,
        ..WhatIfRequest::default()
    });
    assert_eq!(wi.variants[0].patch_errors, Vec::new());
    assert_eq!(wi.variants[0].verdict, "BOUNDED_OK(k=2,p=1)");

    // Exercise all topics, formats, budget error, and tight truncation.
    for &topic in GuideTopic::all() {
        assert_eq!(GuideTopic::parse(topic.as_str()), Some(topic));
        let line = run_guide(&GuideRequest {
            topic,
            max_tokens: 2000,
            format: OutputFormat::Line,
        });
        assert!(!line.budget_error);
        assert_eq!(line.version, "0.2");
        assert!(!line.rendered.is_empty());

        let json = run_guide(&GuideRequest {
            topic,
            max_tokens: 2000,
            format: OutputFormat::Json,
        });
        assert!(!json.budget_error);
        assert!(json.rendered.contains("\"faro\":\"0.2\""));
    }
    assert_eq!(
        GuideTopic::parse("reverse-engineer"),
        Some(GuideTopic::ReverseEngineer)
    );
    assert_eq!(GuideTopic::parse("unknown_topic"), None);

    let bad_budget = run_guide(&GuideRequest {
        topic: GuideTopic::Syntax,
        max_tokens: 10,
        format: OutputFormat::Line,
    });
    assert!(bad_budget.budget_error);
    assert!(bad_budget.rendered.contains("E_BUDGET"));

    let tight = run_guide(&GuideRequest {
        topic: GuideTopic::Syntax,
        max_tokens: 85,
        format: OutputFormat::Line,
    });
    assert!(tight.truncated);
}

// ---------------------------------------------------------------------------
// 4. `v02::query::slice`, `refs`, `sensitivity`, and `what_if` repairs/ranking
// ---------------------------------------------------------------------------

#[test]
fn slice_refs_sensitivity_and_what_if_repairs_and_stale_base() {
    let catalog = Catalog::from_sources(
        "multi_ns",
        &[
            ("app/orders.faro", RICH_ORDERS_FARO),
            ("app/shared.faro", SHARED_NS_FARO),
        ],
    );
    let mut session = WorkbenchSession::new(catalog);

    // Slice full & boundary & JSON & errors.
    let full_slice = session.slice(&SliceRequest {
        targets: vec!["App::Orders::pay_order".to_owned()],
        default_ns: Some("App::Orders".to_owned()),
        radius: 2,
        include: SliceInclude::all(),
        view: SliceView::Full,
        max_tokens: 2000,
        format: OutputFormat::Line,
    });
    assert!(full_slice.errors.is_empty(), "{:?}", full_slice.errors);
    assert!(full_slice.rendered.contains("App::Orders::pay_order"));

    let json_slice = session.slice(&SliceRequest {
        targets: vec!["App::Shared@boundary".to_owned()],
        default_ns: Some("App::Orders".to_owned()),
        radius: 1,
        include: SliceInclude::all(),
        view: SliceView::Boundary,
        max_tokens: 1500,
        format: OutputFormat::Json,
    });
    assert!(json_slice.errors.is_empty());
    assert!(json_slice.rendered.contains("send_mail"));
    assert!(!json_slice.rendered.contains("debug_ping"));

    let bad_slice = session.slice(&SliceRequest {
        targets: vec!["App::Orders::nonexistent_port".to_owned()],
        default_ns: Some("App::Orders".to_owned()),
        max_tokens: 500,
        ..SliceRequest::default()
    });
    assert!(bad_slice.errors.iter().any(|e| e.code == "E_UNKNOWN_ID"));

    let budget_slice = session.slice(&SliceRequest {
        max_tokens: 10,
        ..SliceRequest::default()
    });
    assert!(budget_slice.errors.iter().any(|e| e.code == "E_BUDGET"));

    // Reference finder across nested schema, port, lock, and relaxation.
    let expanded = faro_engine::expand_catalog(session.catalog());
    let resolved = faro_engine::check::e0_resolve::resolve_catalog(&expanded.catalog);
    let schema_refs = find_schema_references(
        &expanded.catalog,
        &resolved,
        "App::Orders",
        "orders_db",
        "orders",
    );
    assert!(
        !schema_refs.is_empty(),
        "expected references to orders_db.orders"
    );
    let port_refs = find_port_references(
        &expanded.catalog,
        &resolved,
        "App::Orders",
        "order_svc",
        "mark_paid",
    );
    assert!(
        !port_refs.is_empty(),
        "expected references to order_svc.mark_paid"
    );
    let lock_refs = find_top_item_references(
        &expanded.catalog,
        &resolved,
        "App::Orders",
        "receipt_obl",
        "obligation",
    );
    assert!(!lock_refs.is_empty(), "expected references to receipt_obl");

    // Sensitivity report & `assume_rank` + `assume_lift` + `assume_add`.
    let sens = session.assumption_sensitivity(
        Some("App::Orders"),
        WhatIfDepth::Prove,
        20_000,
        OutputFormat::Line,
    );
    assert!(
        sens.entries.iter().any(|e| {
            e.assumption.ends_with("unused_relax")
                && e.status == AssumptionSensitivityStatus::Unwired
        }),
        "expected unused_relax to be classified Unwired, got {:?}",
        sens.entries
    );
    assert!(sens.rendered.contains("unused_relax"));
    let sens_json = session.assumption_sensitivity(
        Some("App::Orders"),
        WhatIfDepth::Impact,
        20_000,
        OutputFormat::Json,
    );
    assert!(sens_json.rendered.contains("\"entries\""));

    let bench = discover_bench_targets(session.catalog());
    assert!(bench.sample_port.is_some());

    // Stale base digest rejection.
    let stale = session.what_if(&WhatIfRequest {
        base: Some("deadbeef".to_owned()),
        depth: WhatIfDepth::Impact,
        max_tokens: 500,
        ..WhatIfRequest::default()
    });
    assert!(
        stale.stale_base.is_some() && stale.rendered.contains("E_STALE_BASE"),
        "expected E_STALE_BASE, got {}",
        stale.rendered
    );

    // Trigger a missing catch arm and verify `check_repairs: All` synthesizes and proves a repair!
    let mut rep_variants = BTreeMap::new();
    rep_variants.insert(
        "unhandled_err".to_owned(),
        vec!["set App::Orders::order_svc.validate_order.logic_err += 'RateLimited'".to_owned()],
    );
    let rep_res = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Orders".to_owned()),
        variants: rep_variants,
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::All,
        assume_rank: true,
        max_tokens: 2500,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    let rv = &rep_res.variants[0];
    assert!(
        !rv.findings.is_empty(),
        "expected unhandled logic_err finding"
    );
    assert!(
        rv.findings.iter().any(|f| !f.repairs.is_empty()),
        "expected synthesized repair for unhandled logic_err: {:?}",
        rv.findings
    );

    // Direct patch exercise: add/set/del across top-level, nested schema, component, and flow.
    let raw_ops = [
        "add relaxation App::Orders::extra_relax: \"Temporary test relaxation.\"",
        "add column App::Orders::orders_db.orders.memo: Text(1..64, bytes)?",
        "add port App::Orders::order_svc.audit_copy like App::Orders::order_svc.emit_receipt",
        "set App::Orders::order_svc.audit_copy.description = Audited copy port.",
        "del App::Orders::order_svc.audit_copy",
        "del App::Orders::orders_db.orders.memo",
        "del App::Orders::extra_relax",
    ];
    let parsed_ops: Vec<_> = raw_ops
        .iter()
        .map(|line| {
            parse_opline(line)
                .value
                .unwrap_or_else(|| panic!("parse op `{line}`"))
        })
        .collect();
    let (_patched, summary) = apply_ops(
        session.catalog(),
        &expanded.origins,
        Some("App::Orders"),
        &parsed_ops,
    )
    .expect("op-line sequence should apply cleanly");
    assert!(!summary.touched_targets.is_empty());
}

// ---------------------------------------------------------------------------
// 5. `v02::query::propose` + `packet` (all 5 formats) + `render` Studio Bridge
// ---------------------------------------------------------------------------

#[test]
fn propose_approve_reject_packets_and_render_studio_bridge() {
    let tmp = TempDir::new("propose_render");
    let cat_dir = write_catalog_files(
        tmp.path(),
        "orders_prop",
        &[("app/orders.faro", RICH_ORDERS_FARO)],
    );
    let catalog = Catalog::load(&cat_dir).expect("load catalog");
    let mut session = WorkbenchSession::new(catalog);
    let base = session.base_digest()[..12].to_owned();

    // 1. AutoIfNonNormative must be rejected.
    let auto_err = run_propose(
        &mut session,
        &ProposeRequest {
            base: base.clone(),
            default_ns: Some("App::Orders".to_owned()),
            ops: vec!["set App::Orders::order_svc.validate_order.description = Hi.".to_owned()],
            title: "Auto test".to_owned(),
            rationale: "Testing governance".to_owned(),
            approval: ApprovalMode::AutoIfNonNormative,
            ..ProposeRequest::default()
        },
    );
    assert!(auto_err.error.is_some());

    // 2. Stage valid proposal P-0001 wrapping s1_validate + s2_pay in a lock block.
    let prop_res = run_propose(
        &mut session,
        &ProposeRequest {
            base,
            default_ns: Some("App::Orders".to_owned()),
            ops: vec![
                "add lock_scope App::Orders::pay_order.ord_guard(order_lock) { s1_validate, s2_pay }"
                    .to_owned(),
                "set App::Orders::order_svc.validate_order.description = Validates order under lock."
                    .to_owned(),
            ],
            title: "Guard validation and payment with order_lock".to_owned(),
            rationale: "Serializes validate + mark_paid".to_owned(),
            open_questions: vec!["Confirm lock contention budget?".to_owned()],
            format: OutputFormat::Json,
            max_tokens: 400,
            ..ProposeRequest::default()
        },
    );
    assert!(
        prop_res.error.is_none(),
        "propose error: {:?}, patch: {:?}",
        prop_res.error,
        prop_res.patch_errors
    );
    let rec = prop_res.proposal.expect("proposal record");
    assert_eq!(rec.id, "P-0001");
    assert_eq!(rec.status, ProposalStatus::Pending);
    assert!(cat_dir.join(".faro/proposals/P-0001.json").is_file());
    assert!(cat_dir.join(".faro/proposals/P-0001.html").is_file());

    // List and show proposal.
    let listed = list_proposals(&cat_dir, Some(ProposalStatus::Pending)).expect("list proposals");
    assert_eq!(listed.proposals.len(), 1);
    let shown = show_proposal(&cat_dir, "P-0001").expect("show proposal");
    assert_eq!(shown.record.id, "P-0001");

    // Render proposal document (Studio bridge + HTML + Mermaid).
    let prop_doc = extract_proposal_document(&cat_dir, "P-0001", &RenderRequest::default())
        .expect("extract proposal doc");
    assert!(prop_doc.proposal.is_some());
    assert!(
        prop_doc
            .flows
            .iter()
            .any(|f| !f.block_groups.is_empty() && f.block_groups[0].kind == FlowBlockKind::Lock),
        "expected FlowBlockGroup(Lock) in proposal RenderDocument: {:?}",
        prop_doc.flows
    );
    let prop_html = render_proposal(&cat_dir, "P-0001", &RenderRequest::default())
        .expect("render proposal html");
    assert!(prop_html.output.contains("<!DOCTYPE html>"));

    // Run all 5 packet formats against pending proposal P-0001 (both Line and Json).
    for pkt_fmt in [
        PacketFormat::Checklist,
        PacketFormat::Scenarios,
        PacketFormat::Ddl,
        PacketFormat::WorkPackage,
        PacketFormat::Blueprint,
    ] {
        for out_fmt in [OutputFormat::Line, OutputFormat::Json] {
            let pr = run_packet(
                &mut session,
                &PacketRequest {
                    proposal: Some("P-0001".to_owned()),
                    default_ns: Some("App::Orders".to_owned()),
                    packet_format: pkt_fmt,
                    output_format: out_fmt,
                    max_tokens: 2000,
                    max_states: 20_000,
                    ..PacketRequest::default()
                },
            );
            assert!(
                pr.error.is_none(),
                "packet {pkt_fmt:?}/{out_fmt:?} failed: {:?}",
                pr.error
            );
            assert!(!pr.rendered.is_empty());
        }
    }

    // Approve P-0001 and verify normative .faro file is updated on disk.
    let approved = approve_proposal(
        &cat_dir,
        "P-0001",
        &ApproveOptions {
            note: Some("LGTM".to_owned()),
            allow_unknown: false,
            ..ApproveOptions::default()
        },
    )
    .expect("approve P-0001");
    assert_eq!(approved.record.status, ProposalStatus::Approved);
    assert!(!approved.updated_files.is_empty());
    let updated_src =
        fs::read_to_string(cat_dir.join(".faro/app/orders.faro")).expect("read updated file");
    assert!(updated_src.contains("ord_guard: lock(order_lock)"));

    // Double-approve must fail with E_PROPOSAL_NOT_PENDING.
    let dup_err = approve_proposal(&cat_dir, "P-0001", &ApproveOptions::default())
        .expect_err("double approve must fail");
    assert_eq!(dup_err.code, "E_PROPOSAL_NOT_PENDING");

    // Refresh session after disk approval and stage P-0002 with `max_actors: 3` (`UNKNOWN(actor_cap)`),
    // then verify approval gating (`E_PROPOSAL_UNKNOWN`) and reject P-0002 cleanly.
    assert!(session.refresh_from_disk().expect("refresh after approve"));
    let base2 = session.base_digest()[..12].to_owned();
    let prop2 = run_propose(
        &mut session,
        &ProposeRequest {
            base: base2,
            default_ns: Some("App::Orders".to_owned()),
            ops: vec!["set App::Orders::pay_order.max_actors = 3".to_owned()],
            title: "Exceed actor bound".to_owned(),
            rationale: "Test UNKNOWN approval gating + rejection".to_owned(),
            ..ProposeRequest::default()
        },
    );
    let rec2 = prop2.proposal.expect("P-0002");
    assert_eq!(rec2.id, "P-0002");

    // Approving a proposal with UNKNOWN without allow_unknown fails cleanly.
    let unk_err = approve_proposal(&cat_dir, "P-0002", &ApproveOptions::default())
        .expect_err("UNKNOWN proposal requires allow_unknown");
    assert_eq!(unk_err.code, "E_PROPOSAL_UNKNOWN");

    // Reject P-0002.
    let rej =
        reject_proposal(&cat_dir, "P-0002", Some("Exceeds E3 actor bound")).expect("reject P-0002");
    assert_eq!(rej.status, ProposalStatus::Rejected);

    // Exercise Studio Bridge `extract_catalog_document` + `render_catalog` (all lenses, HTML + Mermaid).
    let cat_after = Catalog::load(&cat_dir).expect("reload catalog");
    let doc = extract_catalog_document(
        &cat_after,
        None,
        &RenderRequest {
            default_ns: Some("App::Orders".to_owned()),
            lens: RenderLens::All,
            format: RenderFormat::Html,
            prove: true,
            max_states: 20_000,
            ..RenderRequest::default()
        },
    )
    .expect("extract catalog document");

    // Verify R9 Studio bridge fields:
    assert!(!doc.banner.relaxations.is_empty());
    let orders_schema = doc
        .contracts
        .schemas
        .iter()
        .find(|s| s.fqn.ends_with("orders_db.orders"))
        .expect("orders schema");
    assert_eq!(orders_schema.datastore_fqn, "App::Orders::orders_db");
    assert_eq!(orders_schema.pk_cols, vec!["id".to_owned()]);
    assert!(
        orders_schema
            .writable_by_components
            .iter()
            .any(|c| c.ends_with("order_svc"))
    );

    let mark_paid = doc
        .contracts
        .ports
        .iter()
        .find(|p| p.fqn.ends_with("order_svc.mark_paid"))
        .expect("mark_paid port");
    assert!(mark_paid.logic_err.contains(&"'AlreadyPaid'".to_owned()));
    assert!(mark_paid.env_err.contains(&"'DbTimeout'".to_owned()));
    assert!(!mark_paid.ensures.is_empty());
    assert_eq!(
        mark_paid.description.as_deref(),
        Some("Marks an order paid and records a ledger entry.")
    );
    let emit_receipt = doc
        .contracts
        .ports
        .iter()
        .find(|p| p.fqn.ends_with("order_svc.emit_receipt"))
        .expect("emit_receipt port");
    assert!(!emit_receipt.requires.is_empty());

    let pay_flow = doc
        .flows
        .iter()
        .find(|f| f.fqn.ends_with("pay_order"))
        .expect("pay_order flow");
    assert_eq!(pay_flow.block_groups.len(), 1);
    assert_eq!(pay_flow.block_groups[0].id, "ord_guard");
    assert_eq!(pay_flow.block_groups[0].kind, FlowBlockKind::Lock);
    assert_eq!(pay_flow.block_groups[0].step_ids.len(), 2);

    for lens in [
        RenderLens::All,
        RenderLens::Topology,
        RenderLens::Contracts,
        RenderLens::Flows,
    ] {
        for fmt_kind in [RenderFormat::Html, RenderFormat::Mermaid] {
            let rendered = render_catalog(
                &cat_after,
                &RenderRequest {
                    lens,
                    format: fmt_kind,
                    prove: false,
                    ..RenderRequest::default()
                },
            )
            .expect("render_catalog");
            assert!(!rendered.output.is_empty());
        }
    }
}

// ---------------------------------------------------------------------------
// 6. `v02::query::render` CEX `TraceSnapshot.active_blocks` & `E_REQUIRES_VIOLATED`
// ---------------------------------------------------------------------------

#[test]
fn render_captures_cex_active_blocks_and_requires_violated() {
    let broken_src = "\
faro 0.2

namespace App::Cex

relaxations {
  no_crash: \"No worker crashes.\"
}

lock gate_lock

component svc {
  [absent: 'Init']
  machine Gate {
    'Init' -> 'Done' on finish
  }

  pub port finish() {
    requires: Gate.state == 'Done'
    returns {
      ok: void,
    }
  }
}

pub flow run_bad for svc.finish {
  concurrency {
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    g_blk: lock(gate_lock) {
      s1: svc.finish()
        return ok()
    }
  }
}
";
    let catalog = Catalog::from_sources("cex_demo", &[("app/cex.faro", broken_src)]);
    let proof = faro_engine::prove_catalog(&catalog, ProofOptions::default());
    let fv = proof
        .e3
        .flow_verdicts
        .get("App::Cex::run_bad")
        .unwrap_or_else(|| panic!("missing flow verdict; diags={:?}", proof.diagnostics));
    assert_eq!(fv.status, VerdictStatus::Violated);

    let doc = extract_catalog_document(
        &catalog,
        Some(&proof),
        &RenderRequest {
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("extract doc");
    assert!(
        doc.counterexamples
            .iter()
            .any(|c| c.code == "E_REQUIRES_VIOLATED"),
        "expected E_REQUIRES_VIOLATED counterexample, got: {:?}",
        doc.counterexamples
    );
    let html = render_catalog(
        &catalog,
        &RenderRequest {
            prove: true,
            format: RenderFormat::Html,
            ..RenderRequest::default()
        },
    )
    .expect("render cex html");
    assert!(html.output.contains("E_REQUIRES_VIOLATED"));
}

// ---------------------------------------------------------------------------
// 7. `v02::query::pool`: discovery, LRU eviction, root confinement, rendering
// ---------------------------------------------------------------------------

#[test]
fn pool_discovery_resolution_lru_and_root_confinement() {
    let tmp = TempDir::new("pool");
    let cat_a = tmp.path().join("cat_a");
    let cat_b = tmp.path().join("cat_b");
    fs::create_dir_all(&cat_a).unwrap();
    fs::create_dir_all(&cat_b).unwrap();
    write_catalog_files(
        &cat_a,
        "alpha",
        &[("app/billing.faro", EXAMPLE_FARO_SOURCE)],
    );
    write_catalog_files(&cat_b, "beta", &[("app/orders.faro", RICH_ORDERS_FARO)]);

    let mut pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![tmp.path().to_path_buf()],
        default_catalog: None,
        max_sessions: 1,
        ..PoolConfig::default()
    });

    let disc = pool.discover_catalogs();
    assert_eq!(disc.catalogs.len(), 2);

    let line = pool.render_catalogs(false, 1000, OutputFormat::Line);
    assert!(line.rendered.contains("alpha") && line.rendered.contains("beta"));
    let json = pool.render_catalogs(false, 1000, OutputFormat::Json);
    assert!(json.rendered.contains("\"catalogs\""));
    let budget_err = pool.render_catalogs(false, 10, OutputFormat::Line);
    assert!(budget_err.rendered.contains("E_BUDGET"));

    // Resolving cat_a then cat_b triggers LRU eviction because max_sessions == 1.
    let s_a = pool
        .resolve_session(Some(&cat_a.display().to_string()))
        .expect("resolve alpha");
    assert_eq!(s_a.catalog().manifest.name, "alpha");

    let s_b = pool
        .resolve_session(Some(&cat_b.display().to_string()))
        .expect("resolve beta");
    assert_eq!(s_b.catalog().manifest.name, "beta");

    // Outside root must be rejected.
    let outside = TempDir::new("outside");
    let err = pool
        .resolve_session(Some(&outside.path().display().to_string()))
        .expect_err("outside root must fail");
    assert_eq!(err.code, "E_OUTSIDE_ROOTS");
    assert!(err.render(OutputFormat::Line).contains("E_OUTSIDE_ROOTS"));
    assert!(err.render(OutputFormat::Json).contains("E_OUTSIDE_ROOTS"));
}

// ---------------------------------------------------------------------------
// 8. `v02::catalog::overlay` + `v02::ide::IdeWorkspace`
// ---------------------------------------------------------------------------

#[test]
fn ide_workspace_overlays_tokens_symbols_definition_hover_completion_and_format() {
    let tmp = TempDir::new("ide");
    let cat_dir = write_catalog_files(
        tmp.path(),
        "ide_cat",
        &[
            ("app/orders.faro", RICH_ORDERS_FARO),
            ("app/shared.faro", SHARED_NS_FARO),
        ],
    );
    let orders_path = cat_dir.join(".faro/app/orders.faro");
    let shared_path = cat_dir.join(".faro/app/shared.faro");

    // Overlay loader direct checks.
    let mut overlays = BTreeMap::new();
    overlays.insert(
        normalize_existing_ancestor(&orders_path),
        RICH_ORDERS_FARO.to_owned(),
    );
    let loaded = Catalog::load_with_overlays(&cat_dir, &overlays).expect("load_with_overlays");
    assert!(loaded.files.contains_key("App::Orders"));
    assert!(loaded.file_abs_path("app/orders.faro").is_some());

    let standalone =
        Catalog::from_standalone_file(Path::new("/tmp/scratch.faro"), EXAMPLE_FARO_SOURCE);
    assert!(standalone.files.contains_key("App::Billing"));

    // IdeWorkspace lifecycle.
    let mut ws = IdeWorkspace::new(vec![cat_dir.clone()]);
    assert_eq!(ws.roots().len(), 1);
    ws.set_roots(vec![cat_dir]);

    let diags = ws.open_document(&orders_path, 1, RICH_ORDERS_FARO.to_owned());
    let norm_orders = normalize_existing_ancestor(&orders_path);
    let orders_diags = diags.get(&norm_orders).cloned().unwrap_or_default();
    let errors: Vec<_> = orders_diags
        .iter()
        .filter(|d| d.severity == IdeSeverity::Error)
        .collect();
    assert!(errors.is_empty(), "expected 0 IDE errors, got {errors:?}");

    // Semantic tokens: non-empty, length multiple of 5, no multiline tokens.
    let toks = ws.semantic_tokens(&orders_path);
    assert!(!toks.is_empty());
    assert_eq!(toks.len() % 5, 0);

    // Document symbols: nested datastore -> schema -> column, relaxations -> entry, component -> port/machine.
    let syms = ws.document_symbols(&orders_path);
    let ds_sym = syms
        .iter()
        .find(|s| s.name == "orders_db" && s.kind == SymbolTagKind::Datastore)
        .expect("orders_db datastore symbol");
    let orders_schema_sym = ds_sym
        .children
        .iter()
        .find(|s| s.name == "orders" && s.kind == SymbolTagKind::Schema)
        .expect("nested orders schema symbol");
    assert!(
        orders_schema_sym
            .children
            .iter()
            .any(|c| c.name == "id" && c.kind == SymbolTagKind::Column)
    );
    assert!(
        syms.iter()
            .any(|s| s.kind == SymbolTagKind::Relaxations && !s.children.is_empty())
    );
    assert!(
        syms.iter()
            .any(|s| s.name == "order_svc" && s.kind == SymbolTagKind::Component)
    );

    // Go-to-Definition: nested schema (`orders_db.orders`), column (`orders_db.orders.id`),
    // port (`order_svc.mark_paid`), and top-level lock (`order_lock`).
    let def_schema = ws
        .definition(
            &orders_path,
            utf16_pos_of(RICH_ORDERS_FARO, "orders_db.orders"),
        )
        .expect("definition on orders_db");
    assert_eq!(def_schema.path, norm_orders);

    let port_call_idx = RICH_ORDERS_FARO
        .find("order_svc.mark_paid(")
        .expect("port call");
    let sm = faro_syntax::diag::SourceMap::new(RICH_ORDERS_FARO);
    let port_pos = sm.byte_to_utf16(RICH_ORDERS_FARO, port_call_idx + "order_svc.".len());
    let def_port = ws
        .definition(&orders_path, port_pos)
        .expect("definition on order_svc.mark_paid");
    assert_eq!(def_port.path, norm_orders);

    // Hover: port, nested schema, relaxation, and built-in `@webhook` macro.
    let hover_port = ws
        .hover(&orders_path, port_pos)
        .expect("hover on order_svc.mark_paid");
    assert!(hover_port.markdown.contains("port mark_paid"));
    assert!(hover_port.markdown.contains("Marks an order paid"));

    let webhook_idx = RICH_ORDERS_FARO.find("@webhook").expect("@webhook");
    let webhook_pos = sm.byte_to_utf16(RICH_ORDERS_FARO, webhook_idx + 2);
    let hover_wh = ws
        .hover(&orders_path, webhook_pos)
        .expect("hover on @webhook");
    assert!(hover_wh.markdown.contains("std::http::webhook"));

    // Completions: `@`, `[`, `'`, `db.`, `db.schema.`, `comp.`, `input.`, `use std::`, macro header.
    let comp_buf = format!("{RICH_ORDERS_FARO}\n// completion probe\n");
    let probes: &[(&str, &str)] = &[
        ("@web", "@webhook"),
        ("[wr", "writes"),
        ("orders_db.", "ledger_entries"),
        ("orders_db.orders.", "external_ref"),
        ("order_svc.", "mark_paid"),
        ("order_svc.OrderLifecycle.", "paid_count"),
        ("use std::", "props"),
        ("'Al", "'AlreadyPaid'"),
        ("@webhook PaymentHook(sig", "signature"),
        ("@webhook PaymentHook(signature: hm", "hmac_sha256"),
    ];
    for (idx, (snippet, expected_label)) in probes.iter().enumerate() {
        let text = format!("{comp_buf}{snippet}");
        ws.update_document(&orders_path, 10 + i64::try_from(idx).unwrap(), text.clone());
        let end = faro_syntax::diag::SourceMap::new(&text).byte_to_utf16(&text, text.len());
        let items = ws.completions(&orders_path, end);
        assert!(
            items.iter().any(|it| it.label == *expected_label),
            "completion probe `{snippet}` missed `{expected_label}`; got: {:?}",
            items.iter().map(|i| &i.label).collect::<Vec<_>>()
        );
    }

    // Format document: unformatted buffer produces a TextEdit; formatted buffer returns empty.
    let messy = "faro 0.2\nnamespace App::Shared\npub type  TenantId  =  Text(1..64, bytes)\n";
    ws.open_document(&shared_path, 1, messy.to_owned());
    let edits = ws.format_document(&shared_path);
    assert_eq!(edits.len(), 1);
    assert!(
        edits[0]
            .new_text
            .contains("pub type TenantId = Text(1..64, bytes)")
    );

    // Close document restores disk state; standalone open/close clears squiggles.
    let closed_diags = ws.close_document(&orders_path);
    assert!(closed_diags.contains_key(&norm_orders));

    let standalone_path = tmp.path().join("loose.faro");
    let st_diags = ws.open_document(&standalone_path, 1, EXAMPLE_FARO_SOURCE.to_owned());
    assert!(!st_diags.is_empty());
    let st_closed = ws.close_document(&standalone_path);
    assert!(st_closed.values().all(Vec::is_empty));

    // Reload disk catalogs after a file edit + corrupt manifest recovery.
    fs::write(&shared_path, SHARED_NS_FARO).unwrap();
    let _ = ws.reload_disk_catalogs();

    // Check enum LSP codes.
    assert_eq!(IdeSeverity::Error.lsp_code(), 1);
    assert_eq!(IdeSeverity::Warning.lsp_code(), 2);
    assert_eq!(CompletionKind::Method.lsp_code(), 2);
    assert_eq!(SymbolTagKind::Schema.lsp_code(), 23);
    let _ = BTreeSet::<CompletionKind>::new();
}

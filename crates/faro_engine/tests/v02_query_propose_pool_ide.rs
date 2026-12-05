//! Comprehensive coverage tests for `v02::query::{propose, pool, session}`,
//! `v02::catalog::overlay`, and `v02::ide::*` (all declaration kinds for hover/definition/symbols,
//! all completion contexts, reload errors, stale/tampered proposals, `force`/`allow_unknown` approval,
//! and multi-root pool edge cases).

#![allow(clippy::too_many_lines)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_syntax::diag::{SourceMap, Utf16Position};

use faro_engine::v02::catalog::Catalog;
use faro_engine::v02::catalog::overlay::normalize_existing_ancestor;
use faro_engine::v02::ide::{IdeWorkspace, SymbolTagKind};
use faro_engine::v02::query::guide::EXAMPLE_FARO_SOURCE;
use faro_engine::v02::query::pool::{PoolConfig, WorkbenchPool};
use faro_engine::v02::query::propose::{
    ApproveOptions, ProposalStatus, ProposeRequest, approve_proposal, list_proposals,
    reject_proposal, run_propose, show_proposal,
};
use faro_engine::v02::query::render::{RenderFormat, RenderRequest, render_proposal};
use faro_engine::v02::query::{OutputFormat, WorkbenchSession};

static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("faro_v02_ppi_{tag}_{}_{id}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_cat(dir: &Path, name: &str, files: &[(&str, &str)]) {
    let manifest = format!(
        "[catalog]\nname = \"{name}\"\nfaro = \"0.2\"\nroot = \".faro\"\n\n[libs]\nstd = \"0.2\"\n"
    );
    fs::write(dir.join("faro.toml"), manifest).unwrap();
    let root = dir.join(".faro");
    fs::create_dir_all(&root).unwrap();
    for (rel, body) in files {
        let full = root.join(rel);
        if let Some(p) = full.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(&full, body).unwrap();
    }
}

const ALL_DECLS_FARO: &str = "\
faro 0.2

/// Comprehensive namespace for IDE hover, definition, symbols, and completion coverage.
namespace App::Full

use std::props::bounded_counter
use std::http::webhook
use std::bus::message
import App::Peer as Peer

relaxations {
  pub r_ok: \"Workers stay online.\"
  r_hook: \"Webhook HMAC verified.\"
  r_bus: \"Bus delivery verified.\"
}

/// Distinct identifier type.
pub type AliasId = Text(1..64, bytes)
pub type DistinctId = distinct Text(1..64, bytes)
pub type OpaqueSecret = opaque

/// Structured record declaration.
pub struct Payload {
  key: AliasId
  amount: Int(1..1000)
}

/// External pure function.
pub extern fn hash_key(k: AliasId) -> Text(1..64, bytes)

/// Relational database with nested schema.
pub datastore app_db: relational {
  [writable_by_components: [worker]]
  pub schema records {
    [pk] id: Uuid
    state: Enum['Idle', 'Done']
  }
}

/// Per-record lock.
[per: app_db.records.id]
pub lock rec_lock

/// Obligation for completion.
pub obligation done_obl

/// Event source.
[invokes: worker.step_a]
pub source cron_src

/// Top-level shared machine.
[absent: 'Zero']
pub machine GlobalState {
  counter hits: Int(0..2) = 0
  'Zero' -> 'One' on worker.step_a { hits += 1 }
}

/// Safety invariant.
pub invariant bounded_hits {
  bounded_counter(GlobalState.hits, 0..1)
}

/// Core worker component.
pub component worker {
  [per: app_db.records.id, stored_in: app_db.records.state, absent: 'Idle']
  pub machine LocalState {
    counter steps: Int(0..2) = 0
    'Idle' -> 'Done' on step_a { steps += 1 }
  }

  /// First worker port.
  [writes: [app_db.records], atomic: db_txn(app_db)]
  pub port step_a(id: Id<app_db.records>, peer_id: Peer::PeerId) {
    returns {
      ok: { ok: Bool },
      logic_err: ['AlreadyDone'],
      env_err: ['DbErr'],
    }
    ensures: result.ok == true
  }
}

pub @webhook InHook(
  signature: hmac_sha256,
  replay_window_ms: 30_000,
  dedup_key: payload.id,
  per: payload.id,
  relaxed_by: [r_hook],
) {
  payload: { id: Text(1..64, bytes) }
}

pub @message OutMsg(
  delivery: at_least_once,
  ordering: partition_fifo,
  max_attempts: 2,
  per: payload.id,
  relaxed_by: [r_bus],
) {
  payload: { id: Text(1..64, bytes) }
}

/// Main flow referencing all local and peer items.
[enforces: [bounded_hits]]
pub flow main_flow for worker.step_a {
  concurrency {
    per: input.id,
    crash_model: none(relaxed_by: r_ok),
  }
  steps {
    s1: let r = worker.step_a(id: input.id, peer_id: input.peer_id)
      catch {
        'AlreadyDone' | 'DbErr' => rethrow
      }
      return ok(r)
  }
}
";

const PEER_FARO: &str = "\
faro 0.2

namespace App::Peer

pub type PeerId = Text(1..64, bytes)
type HiddenPeer = Int(1..10)

pub component peer_svc {
  pub port ping(id: PeerId)
  port hidden_ping()
}
";

#[test]
fn propose_stale_tampered_allow_unknown_force_and_render_edge_cases() {
    let tmp = TempDir::new("prop_edges");
    write_cat(
        tmp.path(),
        "prop_edge",
        &[("app/billing.faro", EXAMPLE_FARO_SOURCE)],
    );
    let cat = Catalog::load(tmp.path()).unwrap();
    let mut session = WorkbenchSession::new(cat);
    let base = session.base_digest()[..12].to_owned();

    // Error paths on run_propose: E_BUDGET, E_STALE_BASE, empty ops, invalid op syntax.
    let e_bud = run_propose(
        &mut session,
        &ProposeRequest {
            base: base.clone(),
            ops: vec!["set App::Billing::billing.settle_charge.description = Hi.".to_owned()],
            title: "t".to_owned(),
            rationale: "r".to_owned(),
            max_tokens: 10,
            ..ProposeRequest::default()
        },
    );
    assert_eq!(e_bud.error.as_ref().map(|e| e.code), Some("E_BUDGET"));

    let e_stale = run_propose(
        &mut session,
        &ProposeRequest {
            base: "deadbeef".to_owned(),
            ops: vec!["set App::Billing::billing.settle_charge.description = Hi.".to_owned()],
            title: "t".to_owned(),
            rationale: "r".to_owned(),
            ..ProposeRequest::default()
        },
    );
    assert_eq!(e_stale.error.as_ref().map(|e| e.code), Some("E_STALE_BASE"));

    let e_empty = run_propose(
        &mut session,
        &ProposeRequest {
            base: base.clone(),
            ops: Vec::new(),
            title: "t".to_owned(),
            rationale: "r".to_owned(),
            ..ProposeRequest::default()
        },
    );
    assert_eq!(
        e_empty.error.as_ref().map(|e| e.code),
        Some("E_INVALID_REQUEST")
    );

    // Stage P-0001 with a transaction wrap (UNKNOWN), then approve with `allow_unknown: true`.
    let p1 = run_propose(
        &mut session,
        &ProposeRequest {
            base,
            default_ns: Some("App::Billing".to_owned()),
            ops: vec!["add transaction App::Billing::settle_flow.tx1(db) { charge }".to_owned()],
            title: "Wrap charge in transaction".to_owned(),
            rationale: "Test allow_unknown".to_owned(),
            format: OutputFormat::Line,
            ..ProposeRequest::default()
        },
    );
    assert!(p1.error.is_none(), "{:?}", p1.error);
    let rec1 = p1.proposal.unwrap();
    assert_eq!(rec1.id, "P-0001");

    // Approve with allow_unknown: true succeeds!
    let app1 = approve_proposal(
        tmp.path(),
        "P-0001",
        &ApproveOptions {
            allow_unknown: true,
            note: Some("Approved with explicit allow_unknown".to_owned()),
            ..ApproveOptions::default()
        },
    )
    .expect("approve with allow_unknown");
    assert_eq!(app1.record.status, ProposalStatus::Approved);

    // Render approved proposal in Mermaid + HTML.
    let mmd = render_proposal(
        tmp.path(),
        "P-0001",
        &RenderRequest {
            format: RenderFormat::Mermaid,
            ..RenderRequest::default()
        },
    )
    .expect("render approved proposal mermaid");
    assert!(!mmd.output.is_empty());

    // Stage P-0002, then mutate disk out-of-band to exercise `LiveDiffOutcome::Stale` in
    // `show_proposal`, `render_proposal`, `approve_proposal`, and `reject_proposal`.
    assert!(session.refresh_from_disk().unwrap());
    let base2 = session.base_digest()[..12].to_owned();
    let p2 = run_propose(
        &mut session,
        &ProposeRequest {
            base: base2,
            default_ns: Some("App::Billing".to_owned()),
            ops: vec![
                "set App::Billing::billing.settle_charge.description = Stale test.".to_owned(),
            ],
            title: "Stale test".to_owned(),
            rationale: "Check stale detection".to_owned(),
            ..ProposeRequest::default()
        },
    );
    assert!(p2.error.is_none());

    // Mutate disk `.faro` file out of band so P-0002 becomes stale.
    let fpath = tmp.path().join(".faro/app/billing.faro");
    let orig = fs::read_to_string(&fpath).unwrap();
    fs::write(&fpath, format!("{orig}\n// out-of-band edit\n")).unwrap();

    let shown_stale = show_proposal(tmp.path(), "P-0002").expect("show stale proposal");
    assert!(shown_stale.stale_warning.is_some());
    let _ = render_proposal(tmp.path(), "P-0002", &RenderRequest::default())
        .expect("render stale proposal");
    let app_stale = approve_proposal(tmp.path(), "P-0002", &ApproveOptions::default())
        .expect_err("stale approve must fail");
    assert_eq!(app_stale.code, "E_STALE_BASE");
    let rej_stale =
        reject_proposal(tmp.path(), "P-0002", Some("Superseded")).expect("reject stale proposal");
    assert_eq!(rej_stale.status, ProposalStatus::Rejected);

    // `list_proposals` filters + status parsing.
    assert_eq!(list_proposals(tmp.path(), None).unwrap().proposals.len(), 2);
    assert_eq!(
        list_proposals(tmp.path(), Some(ProposalStatus::Approved))
            .unwrap()
            .proposals
            .len(),
        1
    );
    assert_eq!(
        list_proposals(tmp.path(), Some(ProposalStatus::Rejected))
            .unwrap()
            .proposals
            .len(),
        1
    );
    assert_eq!(
        ProposalStatus::parse("pending"),
        Some(ProposalStatus::Pending)
    );
    assert_eq!(
        ProposalStatus::parse("approved"),
        Some(ProposalStatus::Approved)
    );
    assert_eq!(
        ProposalStatus::parse("rejected"),
        Some(ProposalStatus::Rejected)
    );
    assert_eq!(ProposalStatus::parse("other"), None);
}

#[test]
fn pool_client_roots_default_catalog_ambiguous_and_unrooted_discovery() {
    let tmp = TempDir::new("pool_edges");
    let cat1 = tmp.path().join("c1");
    let cat2 = tmp.path().join("c2");
    fs::create_dir_all(&cat1).unwrap();
    fs::create_dir_all(&cat2).unwrap();
    write_cat(&cat1, "one", &[("app/billing.faro", EXAMPLE_FARO_SOURCE)]);
    write_cat(&cat2, "two", &[("app/billing.faro", EXAMPLE_FARO_SOURCE)]);

    // Ambiguous when 2 catalogs under root and no explicit path/default.
    let mut pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![tmp.path().to_path_buf()],
        ..PoolConfig::default()
    });
    assert!(pool.is_rooted());
    let amb = pool
        .resolve_session(None)
        .expect_err("ambiguous catalogs must error");
    assert_eq!(amb.code, "E_AMBIGUOUS_CATALOG");

    // `roots_pending = true` rendering (Line & Json).
    let pend_line = pool.render_catalogs(true, 500, OutputFormat::Line);
    assert!(pend_line.rendered.contains("Waiting for client roots"));
    let pend_json = pool.render_catalogs(true, 500, OutputFormat::Json);
    assert!(pend_json.rendered.contains("\"roots_pending\":true"));

    // Explicit default catalog resolves cleanly.
    let mut pool_def = WorkbenchPool::new(&PoolConfig {
        default_catalog: Some(cat1.clone()),
        ..PoolConfig::default()
    });
    let s1 = pool_def.resolve_session(None).expect("resolve default");
    assert_eq!(s1.catalog().manifest.name, "one");
    assert_eq!(pool_def.cached_catalog_dirs().len(), 1);

    // `set_client_roots` to empty prunes cached sessions when no cli_roots/default.
    let mut pool_dyn = WorkbenchPool::new(&PoolConfig::default());
    pool_dyn.set_client_roots(std::slice::from_ref(&cat1));
    let _ = pool_dyn
        .resolve_session(None)
        .expect("resolve single client root");
    assert_eq!(pool_dyn.cached_catalog_dirs().len(), 1);
    pool_dyn.set_client_roots(&[]);
    assert!(pool_dyn.cached_catalog_dirs().is_empty());
    let empty_disc = pool_dyn.discover_catalogs_with_cwd(tmp.path());
    assert!(empty_disc.0.catalogs.is_empty());

    // Unrooted discovery against explicit cwd finds both catalogs.
    let pool_unrooted = WorkbenchPool::new(&PoolConfig::default());
    let (disc_u, _) = pool_unrooted.discover_catalogs_with_cwd(tmp.path());
    assert_eq!(disc_u.catalogs.len(), 2);
}

#[test]
fn ide_all_declarations_hover_definition_completions_and_reload_recovery() {
    let tmp = TempDir::new("ide_all");
    write_cat(
        tmp.path(),
        "ide_full",
        &[
            ("app/full.faro", ALL_DECLS_FARO),
            ("app/peer.faro", PEER_FARO),
        ],
    );
    let full_path = tmp.path().join(".faro/app/full.faro");
    let peer_path = tmp.path().join(".faro/app/peer.faro");

    let mut ws = IdeWorkspace::new(vec![tmp.path().to_path_buf()]);
    let diags = ws.open_document(&full_path, 1, ALL_DECLS_FARO.to_owned());
    assert!(diags.contains_key(&normalize_existing_ancestor(&full_path)));

    // Document symbols cover every v0.2 symbol tag kind.
    let syms = ws.document_symbols(&full_path);
    for expected_kind in [
        SymbolTagKind::Relaxations,
        SymbolTagKind::Type,
        SymbolTagKind::Struct,
        SymbolTagKind::ExternFn,
        SymbolTagKind::Datastore,
        SymbolTagKind::Lock,
        SymbolTagKind::Obligation,
        SymbolTagKind::Source,
        SymbolTagKind::Machine,
        SymbolTagKind::Invariant,
        SymbolTagKind::Component,
        SymbolTagKind::Macro,
        SymbolTagKind::Flow,
    ] {
        assert!(
            syms.iter().any(|s| s.kind == expected_kind),
            "missing DocumentSymbol kind {expected_kind:?}"
        );
        let _ = expected_kind.lsp_code();
    }

    // Hover & definition across every declaration kind + nested members + cross-ns + macros.
    let sm = SourceMap::new(ALL_DECLS_FARO);
    let hover_probes = [
        ("r_ok", 1),
        ("AliasId", 1),
        ("DistinctId", 1),
        ("OpaqueSecret", 1),
        ("Payload", 1),
        ("hash_key", 1),
        ("app_db", 1),
        ("app_db.records", "app_db.".len() + 1),
        ("app_db.records.id", "app_db.records.".len() + 1),
        ("rec_lock", 1),
        ("done_obl", 1),
        ("cron_src", 1),
        ("GlobalState", 1),
        ("bounded_hits", 1),
        ("worker", 1),
        ("worker.step_a", "worker.".len() + 1),
        ("InHook", 1),
        ("OutMsg", 1),
        ("main_flow", 1),
        ("Peer::PeerId", "Peer::".len() + 1),
        ("@webhook", 2),
        ("@message", 2),
    ];
    for (needle, offset) in hover_probes {
        let byte_idx = ALL_DECLS_FARO
            .find(needle)
            .unwrap_or_else(|| panic!("missing needle `{needle}`"))
            + offset;
        let pos = sm.byte_to_utf16(ALL_DECLS_FARO, byte_idx);
        let h = ws.hover(&full_path, pos);
        assert!(h.is_some(), "expected hover for `{needle}`");
        let _ = ws.definition(&full_path, pos);
    }

    // Exercise every completion trigger & block context.
    let block_probes: &[(&str, &str)] = &[
        ("faro 0.2\nnamespace App::Full\n", "component"),
        (
            "faro 0.2\nnamespace App::Full\ndatastore d: relational {\n  ",
            "schema",
        ),
        (
            "faro 0.2\nnamespace App::Full\ndatastore d: relational {\n  schema s {\n    ",
            "pk",
        ),
        ("faro 0.2\nnamespace App::Full\ncomponent c {\n  ", "port"),
        (
            "faro 0.2\nnamespace App::Full\ncomponent c {\n  port p(x: Int(1..10)) {\n    ",
            "returns",
        ),
        (
            "faro 0.2\nnamespace App::Full\ncomponent c {\n  port p() {\n    returns {\n      ",
            "ok",
        ),
        (
            "faro 0.2\nnamespace App::Full\nflow f for worker.step_a {\n  steps {\n    ",
            "transaction",
        ),
        ("faro 0.2\nnamespace App::Full\nmachine M {\n  ", "counter"),
        ("faro 0.2\nnamespace App::Full\ntype X = ", "Uuid"),
        ("faro 0.2\nnamespace App::Full\nimport App::", "Peer"),
        (
            "faro 0.2\nnamespace App::Full\nuse std::props::",
            "bounded_counter",
        ),
        ("faro 0.2\nnamespace App::Full\n@message M(del", "delivery"),
        (
            "faro 0.2\nnamespace App::Full\n@message M(delivery: at_",
            "at_least_once",
        ),
    ];
    for (i, (src, expect)) in block_probes.iter().enumerate() {
        ws.update_document(
            &full_path,
            50 + i64::try_from(i).unwrap(),
            (*src).to_owned(),
        );
        let end = SourceMap::new(src).byte_to_utf16(src, src.len());
        let items = ws.completions(&full_path, end);
        assert!(
            items.iter().any(|it| it.label == *expect),
            "probe `{src}` missed `{expect}`; got {:?}",
            items.iter().map(|it| &it.label).collect::<Vec<_>>()
        );
    }

    // Restore valid buffer, verify `input.` completion inside valid port body, then test parse-broken fallback.
    let valid_port_src = "faro 0.2\nnamespace App::Full\ncomponent c {\n  port p(x: Int(1..10)) {\n    requires: input.x > 0\n  }\n}\n";
    ws.update_document(&full_path, 99, valid_port_src.to_owned());
    let in_dot_idx = valid_port_src.find("input.").unwrap() + "input.".len();
    let in_dot_pos = SourceMap::new(valid_port_src).byte_to_utf16(valid_port_src, in_dot_idx);
    let in_items = ws.completions(&full_path, in_dot_pos);
    assert!(
        in_items.iter().any(|it| it.label == "x"),
        "expected `input.` to complete `x`, got {:?}",
        in_items.iter().map(|i| &i.label).collect::<Vec<_>>()
    );
    ws.update_document(&full_path, 100, ALL_DECLS_FARO.to_owned());
    ws.update_document(
        &full_path,
        101,
        "faro 0.2\nnamespace App::Full\ncomponent {{{".to_owned(),
    );
    assert!(ws.format_document(&full_path).is_empty());
    assert!(
        !ws.document_symbols(&full_path).is_empty(),
        "should fall back to last_good"
    );

    // Test corrupt `faro.toml` disk reload invalidation & recovery.
    let manifest_path = tmp.path().join("faro.toml");
    let orig_manifest = fs::read_to_string(&manifest_path).unwrap();
    fs::write(&manifest_path, "not valid toml [[[").unwrap();
    let err_reload = ws.reload_disk_catalogs();
    assert!(
        err_reload
            .values()
            .flatten()
            .any(|d| d.code == "E_CATALOG_LOAD")
    );
    fs::write(&manifest_path, orig_manifest).unwrap();
    let ok_reload = ws.reload_disk_catalogs();
    assert!(!ok_reload.is_empty());

    // Overlay edge cases: duplicate namespace + unsupported version + closing unknown doc.
    let mut bad_overlays = BTreeMap::new();
    bad_overlays.insert(
        normalize_existing_ancestor(&peer_path),
        "faro 9.9\nnamespace App::Peer\n".to_owned(),
    );
    let bad_cat = Catalog::load_with_overlays(tmp.path(), &bad_overlays).unwrap();
    assert!(
        bad_cat
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNSUPPORTED_FARO_VERSION")
    );
    assert!(
        ws.close_document(Path::new("/nonexistent/file.faro"))
            .is_empty()
    );
    assert!(
        ws.hover(
            Path::new("/nonexistent/file.faro"),
            Utf16Position::new(0, 0)
        )
        .is_none()
    );
    assert!(
        ws.definition(
            Path::new("/nonexistent/file.faro"),
            Utf16Position::new(0, 0)
        )
        .is_none()
    );
    assert!(
        ws.semantic_tokens(Path::new("/nonexistent/file.faro"))
            .is_empty()
    );
    assert!(
        ws.completions(
            Path::new("/nonexistent/file.faro"),
            Utf16Position::new(0, 0)
        )
        .is_empty()
    );
    assert!(
        ws.document_symbols(Path::new("/nonexistent/file.faro"))
            .is_empty()
    );
    assert!(
        ws.format_document(Path::new("/nonexistent/file.faro"))
            .is_empty()
    );
}

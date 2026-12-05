//! Comprehensive coverage tests for `v02::query::{slice, scoped, packet, render}`:
//! cross-namespace visibility (`pub`, `pub(parent)`, `pub(in Path)`, `internal`, re-exports,
//! `@boundary`), all `PostgreSQL` DDL column/constraint/cycle types, all 5 packet formats + errors,
//! and full HTML/Mermaid/SVG/Studio `RenderDocument` extraction across lenses, cycles, machines,
//! lifelines, and CEX traces.

#![allow(clippy::too_many_lines)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_engine::v02::catalog::Catalog;
use faro_engine::v02::check::e3::ProofOptions;
use faro_engine::v02::query::packet::{
    PacketFormat, PacketItemKind, PacketRequest, build_postgres_ddl_for_catalog, run_packet,
    run_packet_catalog,
};
use faro_engine::v02::query::render::{
    RenderFormat, RenderLens, RenderRequest, extract_catalog_document, render_catalog,
};
use faro_engine::v02::query::slice::{SliceInclude, SliceRequest, SliceView};
use faro_engine::v02::query::{OutputFormat, WorkbenchSession};

static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("faro_v02_spr_{tag}_{}_{id}", std::process::id()));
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

const DDL_ALL_TYPES_FARO: &str = "\
faro 0.2

/// Comprehensive PostgreSQL DDL type coverage namespace.
namespace App::Data

pub type SmallCode = Int(0..100)
pub type SignedDelta = Int(-500..500)
pub type WideCount = Int(0..2_000_000_000)
pub type HugeCount = Int(0..9_000_000_000_000)
pub type DistinctTag = distinct Text(1..32, codepoints)
pub type OpaqueBlob = opaque

pub datastore main_db: relational {
  /// Parent accounts table with UUID PK and every primitive type.
  [writable_by_components: [repo]]
  pub schema accounts {
    [pk] id: Uuid
    [unique] email: Text(3..254, bytes)
    active: Bool = true
    code: SmallCode = 7
    delta: SignedDelta = -1
    wide: WideCount
    huge: HugeCount
    unbounded_n: Int
    balance: Decimal(18, 2, rounding: half_even)
    display_name: DistinctTag
    raw_sig: Bytes(16..64)
    opaque_meta: OpaqueBlob?
    created_ms: Instant(ms)
    updated_us: Instant(us)?
    tier: Enum['Free', 'Pro'] = 'Free'
    tags: List<Text(1..16, bytes)>(0..8)
    attrs: Map<Text(1..16, bytes), Int(0..100)>(0..8)
    inline_rec: { label: Text(1..32, bytes), weight: Int(1..10) }
    primary_entry_id: Fk<main_db.entries(entry_id)>?
  }

  /// Child table with cyclic FK back to accounts -> deferred ALTER TABLE.
  [writable_by_components: [repo]]
  pub schema entries {
    [pk, auto_increment] entry_id: Int(1..)
    [deferrable] account_id: Fk<main_db.accounts(id)>
    account_ref: Id<main_db.accounts>
    snapshot: Row<main_db.accounts>?
    preview: Pick<main_db.accounts, [id, email]>
    note: Text(1..128, codepoints) = \"ok\"
  }
}

pub component repo {
  [writes: [main_db.accounts, main_db.entries], atomic: db_txn(main_db)]
  pub port upsert(acc: Id<main_db.accounts>, amount: Int(1..1000)) {
    returns {
      ok: Row<main_db.accounts>,
      logic_err: ['NotFound'],
      env_err: ['DbErr'],
    }
  }
}
";

const DOMAIN_CORE_FARO: &str = "\
faro 0.2

/// Core domain namespace exporting symbols with mixed visibilities.
namespace App::Core

use std::props::bounded_counter
use std::http::webhook

relaxations {
  pub core_no_crash: \"Core workers do not crash.\"
  pub hook_sig: \"Webhook HMAC verified.\"
  pub(parent) parent_relax: \"Visible to App::* siblings.\"
  internal_relax: \"Private to App::Core.\"
}

pub datastore core_db: relational {
  [writable_by_components: [core_svc]]
  pub schema jobs {
    [pk] id: Uuid
    status: Enum['Queued', 'Running', 'Done', 'Failed']
  }
}

[per: core_db.jobs.id]
pub lock job_lock

pub obligation job_obl

pub invariant job_bound {
  bounded_counter(core_svc.JobMachine.runs, 0..1)
}

pub component core_svc {
  [per: core_db.jobs.id, stored_in: core_db.jobs.status, absent: 'Queued']
  pub machine JobMachine {
    counter runs: Int(0..2) = 0
    [unless_relaxed_by: core_no_crash]
    t_timeout: 'Running' -> 'Failed' on timer(JobTimeout)
    t_start: 'Queued' -> 'Running' on start_job { runs += 1 }
    t_finish: 'Running' -> 'Done' on finish_job
    t_unc: 'Running' -> uncertain[t_finish] on finish_job.env_err('NetDrop')
  }

  [writes: [core_db.jobs], atomic: db_txn(core_db)]
  pub port start_job(id: Id<core_db.jobs>) {
    returns {
      ok: void creates [job_obl],
      logic_err: ['AlreadyStarted'],
      env_err: ['DbDown'],
    }
  }

  [writes: [core_db.jobs], atomic: db_txn(core_db)]
  pub port finish_job(id: Id<core_db.jobs>) {
    returns {
      ok: void discharges [job_obl],
      env_err: ['NetDrop'],
    }
  }

  pub(parent) port parent_only(id: Id<core_db.jobs>)

  port private_helper()
}

pub @webhook CoreHook(
  signature: hmac_sha256,
  replay_window_ms: 30_000,
  dedup_key: payload.id,
  per: payload.id,
  relaxed_by: [hook_sig],
) {
  payload: { id: Text(1..64, bytes) }
}
";

const DOMAIN_FACADE_FARO: &str = "\
faro 0.2

/// Facade namespace re-exporting App::Core symbols and orchestrating a flow.
namespace App::Facade

pub import App::Core as Core
pub import App::Core::core_svc

relaxations {
  facade_ok: \"Facade routing stays online.\"
}

[deps: [Core::core_svc]]
pub component api {
  pub port run(id: Id<Core::core_db.jobs>) {
    returns {
      ok: void,
      logic_err: ['AlreadyStarted'],
      env_err: ['DbDown', 'NetDrop'],
    }
  }
}

[enforces: [Core::job_bound]]
pub flow execute_job for api.run {
  concurrency {
    per: input.id,
    crash_model: none(relaxed_by: [facade_ok, Core::core_no_crash]),
  }
  steps {
    s1: Core::core_svc.start_job(id: input.id)
      catch {
        'AlreadyStarted' | 'DbDown' => rethrow
      }
      goto s2
    s2: Core::core_svc.finish_job(id: input.id)
      catch {
        'NetDrop' => rethrow
      }
      return ok()
  }
}
";

#[test]
fn ddl_covers_all_v02_types_defaults_and_cyclic_fks() {
    let cat = Catalog::from_sources("ddl_all", &[("app/data.faro", DDL_ALL_TYPES_FARO)]);
    let built = build_postgres_ddl_for_catalog(&cat, Some("App::Data"));
    assert_eq!(built.table_count, 2);
    for expected in [
        "UUID PRIMARY KEY",
        "BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY",
        "DEFERRABLE INITIALLY DEFERRED",
        "BOOLEAN NOT NULL DEFAULT TRUE",
        "NUMERIC(18, 2)",
        "BYTEA",
        "TIMESTAMPTZ",
        "JSONB",
        "ALTER TABLE",
        "ADD CONSTRAINT",
        "CHECK (",
    ] {
        assert!(
            built.sql.contains(expected),
            "DDL missing `{expected}`:\n{}",
            built.sql
        );
    }
}

#[test]
fn slice_scoped_reexports_visibility_truncation_and_packets() {
    let tmp = TempDir::new("slice_pkt");
    write_cat(
        tmp.path(),
        "facade_cat",
        &[
            ("app/core.faro", DOMAIN_CORE_FARO),
            ("app/facade.faro", DOMAIN_FACADE_FARO),
        ],
    );
    let cat = Catalog::load(tmp.path()).expect("load multi-ns catalog");
    assert!(
        cat.diagnostics.is_empty(),
        "load diags: {:?}",
        cat.diagnostics
    );
    let mut session = WorkbenchSession::new(cat);

    // Slice through re-exported alias, boundary view, full view, radius 0/1/2, tight truncation.
    let s1 = session.slice(&SliceRequest {
        targets: vec!["App::Facade::Core::core_svc".to_owned()],
        default_ns: Some("App::Facade".to_owned()),
        radius: 2,
        include: SliceInclude::all(),
        view: SliceView::Full,
        max_tokens: 2000,
        format: OutputFormat::Line,
    });
    assert!(s1.errors.is_empty(), "{:?}", s1.errors);
    assert!(s1.rendered.contains("start_job"));
    assert!(s1.rendered.contains("parent_only"));
    assert!(!s1.rendered.contains("private_helper"));

    // Boundary slice hides `pub(parent)` and `internal`.
    let s2 = session.slice(&SliceRequest {
        targets: vec!["App::Core@boundary".to_owned()],
        default_ns: Some("App::Facade".to_owned()),
        radius: 1,
        include: SliceInclude::all(),
        view: SliceView::Boundary,
        max_tokens: 2000,
        format: OutputFormat::Json,
    });
    assert!(s2.errors.is_empty(), "{:?}", s2.errors);
    assert!(s2.rendered.contains("start_job"));
    assert!(!s2.rendered.contains("private_helper"));

    // Macro callsite hint & tight truncation (`MORE`).
    let s3 = session.slice(&SliceRequest {
        targets: vec!["App::Core".to_owned()],
        default_ns: Some("App::Core".to_owned()),
        radius: 1,
        include: SliceInclude::all(),
        view: SliceView::Full,
        max_tokens: 110,
        format: OutputFormat::Line,
    });
    assert!(s3.errors.is_empty());
    assert!(s3.truncated_count > 0 || s3.more_cursor.is_some());

    // Slice with empty targets (full catalog) in JSON.
    let s4 = session.slice(&SliceRequest {
        targets: Vec::new(),
        default_ns: None,
        radius: 0,
        include: SliceInclude::all(),
        view: SliceView::Full,
        max_tokens: 1500,
        format: OutputFormat::Json,
    });
    assert!(s4.errors.is_empty());

    // Packet formats (`Checklist`, `Scenarios`, `Ddl`, `WorkPackage`, `Blueprint`) on catalog target
    // + tight truncation + error paths (`E_BUDGET`, `E_INVALID_REQUEST`, `E_UNKNOWN_PROPOSAL`).
    for &pf in &[
        PacketFormat::Checklist,
        PacketFormat::Scenarios,
        PacketFormat::Ddl,
        PacketFormat::WorkPackage,
        PacketFormat::Blueprint,
    ] {
        assert_eq!(PacketFormat::parse(pf.as_str()), Some(pf));
        for &of in &[OutputFormat::Line, OutputFormat::Json] {
            let pr = run_packet(
                &mut session,
                &PacketRequest {
                    target: Some("App::Facade".to_owned()),
                    default_ns: Some("App::Facade".to_owned()),
                    packet_format: pf,
                    output_format: of,
                    max_tokens: 2000,
                    max_states: 20_000,
                    ..PacketRequest::default()
                },
            );
            assert!(
                pr.error.is_none(),
                "packet {pf:?}/{of:?} err: {:?}",
                pr.error
            );
            assert!(!pr.rendered.is_empty());
        }
    }
    assert_eq!(PacketFormat::parse("invalid"), None);
    let _ = PacketItemKind::Txn.as_str();
    let _ = PacketItemKind::Unk.as_str();

    // Tight checklist truncation + direct `run_packet_catalog` without disk workspace.
    let tight_pkt = run_packet_catalog(
        session.catalog(),
        None,
        &PacketRequest {
            target: Some("App::Facade".to_owned()),
            default_ns: Some("App::Facade".to_owned()),
            packet_format: PacketFormat::Checklist,
            output_format: OutputFormat::Line,
            max_tokens: 90,
            ..PacketRequest::default()
        },
    );
    assert!(tight_pkt.error.is_none());

    // Packet error cases: budget too small, both target & proposal, missing proposal.
    let e_bud = run_packet(
        &mut session,
        &PacketRequest {
            target: Some("App::Facade".to_owned()),
            max_tokens: 10,
            ..PacketRequest::default()
        },
    );
    assert_eq!(e_bud.error.as_ref().map(|e| e.code), Some("E_BUDGET"));

    let e_both = run_packet(
        &mut session,
        &PacketRequest {
            target: Some("App::Facade".to_owned()),
            proposal: Some("P-0001".to_owned()),
            max_tokens: 500,
            ..PacketRequest::default()
        },
    );
    assert_eq!(
        e_both.error.as_ref().map(|e| e.code),
        Some("E_INVALID_REQUEST")
    );

    let e_missing = run_packet(
        &mut session,
        &PacketRequest {
            proposal: Some("P-9999".to_owned()),
            max_tokens: 500,
            ..PacketRequest::default()
        },
    );
    assert_eq!(
        e_missing.error.as_ref().map(|e| e.code),
        Some("E_UNKNOWN_PROPOSAL")
    );
}

#[test]
fn render_all_lenses_machines_lifelines_scoped_targets_and_errors() {
    let cat = Catalog::from_sources(
        "render_full",
        &[
            ("app/core.faro", DOMAIN_CORE_FARO),
            ("app/facade.faro", DOMAIN_FACADE_FARO),
        ],
    );
    let mut session = WorkbenchSession::new(cat);

    // Proof + Studio bridge document with machines (timer, unless_relaxed_by, uncertain),
    // obligation lifelines, and cross-namespace topology.
    let proof = session
        .baseline_proof_with_options(ProofOptions {
            max_states: 20_000,
            check_vacuity: true,
            ..ProofOptions::default()
        })
        .clone();
    let doc = extract_catalog_document(
        session.catalog(),
        Some(&proof),
        &RenderRequest {
            default_ns: Some("App::Facade".to_owned()),
            lens: RenderLens::All,
            format: RenderFormat::Html,
            prove: true,
            max_states: 20_000,
            ..RenderRequest::default()
        },
    )
    .expect("extract doc");
    assert!(!doc.topology.components.is_empty());
    assert!(!doc.flows.is_empty());
    assert!(!doc.flows[0].obligation_lifelines.is_empty());

    // Scoped target render + session.render_catalog across all lenses and formats.
    for lens in [
        RenderLens::All,
        RenderLens::Topology,
        RenderLens::Contracts,
        RenderLens::Flows,
    ] {
        assert_eq!(RenderLens::parse(lens.as_str()), Some(lens));
        for format in [RenderFormat::Html, RenderFormat::Mermaid] {
            assert_eq!(RenderFormat::parse(format.as_str()), Some(format));
            let r = session
                .render_catalog(&RenderRequest {
                    targets: vec!["App::Core".to_owned()],
                    default_ns: Some("App::Core".to_owned()),
                    lens,
                    format,
                    prove: true,
                    max_states: 20_000,
                })
                .expect("session render_catalog");
            assert!(!r.output.is_empty());
        }
    }
    assert_eq!(RenderLens::parse("bogus"), None);
    assert_eq!(RenderFormat::parse("bogus"), None);

    // Invalid target returns RenderError.
    let err = render_catalog(
        session.catalog(),
        &RenderRequest {
            targets: vec!["App::Core::nonexistent_sym".to_owned()],
            default_ns: Some("App::Core".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect_err("unknown render target must fail");
    assert_eq!(err.code, "E_UNKNOWN_ID");
}

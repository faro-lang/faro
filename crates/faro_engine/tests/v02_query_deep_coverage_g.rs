//! Deep coverage suite G: final targeted sweep across `session.rs`, `catalog/overlay.rs`,
//! `sensitivity/*`, `packet/{checklist,work_package_members,blueprint,scenarios}`,
//! `slice/graph.rs`, `patch/{set_port,add_like}`, `ide/{completion/members,workspace}`,
//! and `check/e2_smt/encode.rs`.

#![allow(clippy::too_many_lines)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_syntax::diag::SourceMap;
use faro_syntax::v02::opline::{OpLine, parse_line};

use faro_engine::v02::catalog::Catalog;
use faro_engine::v02::check::e0_resolve::resolve_catalog;
use faro_engine::v02::check::e2_smt::{NullSolver, run_smt_realizability};
use faro_engine::v02::expand_catalog;
use faro_engine::v02::ide::IdeWorkspace;
use faro_engine::v02::query::packet::{PacketFormat, PacketRequest};
use faro_engine::v02::query::patch::apply_ops;
use faro_engine::v02::query::propose::ProposeRequest;
use faro_engine::v02::query::sensitivity::run_assumption_sensitivity;
use faro_engine::v02::query::slice::{SliceInclude, SliceRequest, SliceView};
use faro_engine::v02::query::what_if::{WhatIfDepth, WhatIfRequest};
use faro_engine::v02::query::{OutputFormat, WorkbenchSession};

static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("faro_v02_deepg_{tag}_{}_{id}", std::process::id()));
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

fn parse_ops(lines: &[&str]) -> Vec<OpLine> {
    lines
        .iter()
        .map(|l| {
            let p = parse_line(l);
            assert!(
                p.diagnostics.is_empty(),
                "parse op `{l}` failed: {:?}",
                p.diagnostics
            );
            p.value.expect("op value")
        })
        .collect()
}

const CAT_G_MAIN: &str = "\
faro 0.2

namespace App::Gamma

use std::http::webhook

relaxations {
  pub r_snap: \"Snapshot isolation.\"
  pub r_crash: \"Crash model relaxed.\"
  pub r_fair: \"Fair scheduling.\"
  pub r_ord: \"Per-key ordering.\"
  pub r_src: \"Source relaxation.\"
}

pub struct GammaMeta {
  code: Text(1..16, bytes)
  retries: Int(0..5)
}

pub machine TopGammaMach {
  counter ticks: Int(0..4) = 0
  t_tick: 'Idle' -> 'Busy' on gamma_svc.run_step { ticks += 1 }
}

[isolation: snapshot(relaxed_by: r_snap)]
pub datastore gdb: relational {
  pub schema jobs {
    [pk] id: Uuid
    status: Enum['Open', 'Closed']
  }
}

[per: gdb.jobs.id, rank: 1]
pub lock glk

pub obligation gobl

[ordering: per_key(relaxed_by: r_ord), invokes: gamma_svc.entry, relaxed_by: [r_src]]
pub source gamma_src

pub component gamma_svc {
  [idempotent_by: key(input.id), writes: [gdb.jobs], atomic: db_txn(gdb)]
  pub port run_step(id: Id<gdb.jobs>, x: Int(1..100), opt_x: Int(1..10)?, kind: Enum['A', 'B']) {
    requires: (opt_x != none) && (x * 2 >= 2) && ('A' == kind)
    returns {
      ok: { ok: Bool } creates [gobl],
      logic_err: ['Already'],
      env_err: ['DbDown'],
    }
    ensures: ok.ok == true
  }

  [writes: [gdb.jobs], atomic: db_txn(gdb)]
  pub port finish_step(id: Id<gdb.jobs>) {
    returns {
      ok: void discharges [gobl],
    }
  }

  pub port bare_port()

  pub port smt_port(x: Int(1..100), opt_x: Int(1..10)?, kind: Enum['A', 'B']) {
    requires: (opt_x != none) && (x * 2 >= 2) && ('A' == kind)
    returns {
      ok: Int(1..100),
    }
    ensures: ok >= x
  }

  [reads: [gdb.jobs]]
  pub port entry(id: Id<gdb.jobs>, x: Int(1..100), opt_x: Int(1..10)?, kind: Enum['A', 'B']) {
    returns {
      ok: { ok: Bool },
      logic_err: ['Already'],
      env_err: ['DbDown'],
    }
  }
}

pub flow gamma_flow for gamma_svc.entry {
  concurrency {
    per: input.id,
    max_inflight: 2,
    crash_model: crash_at_any_step(relaxed_by: r_crash),
    liveness: fair(relaxed_by: r_fair),
  }
  steps {
    tx_blk: transaction(gdb) {
      s1: gamma_svc.run_step(id: input.id, x: input.x, opt_x: input.opt_x, kind: input.kind)
        catch {
          'Already' => rethrow,
          'DbDown' => rethrow,
        }
        goto s2
    } catch {
      'DbDown' => rethrow,
    } goto s2
    s2: gamma_svc.finish_step(id: input.id)
      return ok({ ok: true })
  }
}
";

const CAT_G_PEER: &str = "\
faro 0.2

namespace App::Peer

import App::Gamma as G

pub component peer_svc {
  pub port call_g(id: Id<G::gdb.jobs>)
}
";

#[test]
fn session_reload_errors_changed_ids_sensitivity_source_packets_and_smt_encode() {
    let tmp = TempDir::new("gamma");
    write_cat(
        tmp.path(),
        "gamma_cat",
        &[
            ("app/gamma.faro", CAT_G_MAIN),
            ("app/peer.faro", CAT_G_PEER),
        ],
    );
    let cat = Catalog::load(tmp.path()).unwrap();
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);

    // 1. Exercise `E2b` SMT encode paths (`!= none`, `x * 2`, `'A' == kind` LHS tag literal!)
    //    AND render `CAT_G_MAIN` (with `source gamma_src`) across Topology & All lenses!
    let exp = expand_catalog(&cat);
    let res = resolve_catalog(&exp.catalog);
    let smt = run_smt_realizability(&exp.catalog, &res, &mut NullSolver);
    assert!(!smt.queries.is_empty());
    let topo = faro_engine::v02::query::render::render_catalog(
        &cat,
        &faro_engine::v02::query::render::RenderRequest {
            lens: faro_engine::v02::query::render::RenderLens::All,
            format: faro_engine::v02::query::render::RenderFormat::Html,
            ..Default::default()
        },
    )
    .expect("render gamma");
    assert!(!topo.output.is_empty());

    // 2. Sensitivity with `source` ordering/relaxed_by + `max_states: 1` (UNKNOWN) + Json bundle!
    let sens_unk =
        run_assumption_sensitivity(&cat, None, WhatIfDepth::Prove, 1, OutputFormat::Json);
    assert!(!sens_unk.rendered.is_empty());
    let sens_cross = run_assumption_sensitivity(
        &cat,
        Some("App::Peer"),
        WhatIfDepth::Prove,
        10_000,
        OutputFormat::Line,
    );
    assert!(!sens_cross.rendered.is_empty());

    // 3. Patch bodyless port (`set_port` ensure_body_mut / ensure_returns_mut / ensure_ok_mut /
    //    update_obl_mods) + `add lock_scope` inside an existing `transaction` block (`add_like` recursion)!
    let patch_ops = parse_ops(&[
        "set App::Gamma::gamma_svc.bare_port.requires = true",
        "set App::Gamma::gamma_svc.bare_port.ok = Int(1..10)",
        "set App::Gamma::gamma_svc.bare_port.ok.when = true",
        "set App::Gamma::gamma_svc.bare_port.ok.creates += gobl",
        "set App::Gamma::gamma_svc.bare_port.ok.creates -= gobl",
        "set App::Gamma::gamma_svc.bare_port.logic_err += 'BareL'",
        "set App::Gamma::gamma_svc.bare_port.env_err += 'BareE'",
        "set App::Gamma::gamma_svc.bare_port.ensures = ok >= 1",
        "add lock_scope App::Gamma::gamma_flow.inner_lk(glk) { s1 }",
    ]);
    assert!(apply_ops(&cat, &exp.origins, Some("App::Gamma"), &patch_ops).is_ok());

    // 4. Packets on rich catalog: Checklist (`idempotent_by: key(...)`), WorkPackage (transaction block),
    //    Blueprint (tight header shrink!), Scenarios (`max_states: 1` + normal), Slice (`source` node)!
    let mut sess = WorkbenchSession::from_catalog(cat, Some(tmp.path().to_path_buf()));
    let _sl = sess.slice(&SliceRequest {
        targets: vec!["App::Gamma::gamma_src".to_owned(), "App::Gamma".to_owned()],
        radius: 2,
        include: SliceInclude::all(),
        view: SliceView::Full,
        max_tokens: 1500,
        format: OutputFormat::Line,
        default_ns: None,
    });
    for pf in [
        PacketFormat::Checklist,
        PacketFormat::WorkPackage,
        PacketFormat::Blueprint,
        PacketFormat::Scenarios,
    ] {
        let r = sess.packet(&PacketRequest {
            target: Some("App::Gamma::gamma_svc".to_owned()),
            packet_format: pf,
            output_format: OutputFormat::Line,
            max_tokens: 1200,
            ..PacketRequest::default()
        });
        assert!(r.error.is_none(), "{pf:?}: {:?}", r.error);
    }
    // Blueprint tight budget shrink on long target name!
    let _bp_tight = sess.packet(&PacketRequest {
        target: Some("App::Gamma::gamma_svc".to_owned()),
        packet_format: PacketFormat::Blueprint,
        output_format: OutputFormat::Line,
        max_tokens: 85,
        ..PacketRequest::default()
    });
    // Scenarios with `max_states: 1` (hits state_cap UNKNOWN in `scenarios.rs`).
    let _sc_cap = sess.packet(&PacketRequest {
        target: Some("App::Gamma::gamma_svc".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        max_states: 1,
        max_tokens: 600,
        ..PacketRequest::default()
    });

    // 5. Modify disk file -> `refresh_from_disk()` -> call `what_if` with OLD base digest ->
    //    hits `WorkbenchSession::changed_ids_since`!
    let old_base = sess.base_digest()[..12].to_owned();
    let extra = tmp.path().join(".faro/app/delta.faro");
    fs::write(&extra, "faro 0.2\nnamespace App::Delta\npub lock dlk\n").unwrap();
    let wi_stale = sess.what_if(&WhatIfRequest {
        base: Some(old_base),
        depth: WhatIfDepth::Impact,
        max_tokens: 500,
        ..WhatIfRequest::default()
    });
    assert!(wi_stale.stale_base.is_some());

    // 6. Corrupt `faro.toml` on disk so `refresh_from_disk()` fails -> hits ALL `session.rs`
    //    `make_catalog_load_error*` arms across `slice`, `what_if`, `sensitivity`, `packet`, `propose`!
    let manifest = tmp.path().join("faro.toml");
    fs::write(&manifest, "[[[ corrupt toml").unwrap();
    let e_sl = sess.slice(&SliceRequest::default());
    assert!(!e_sl.rendered.is_empty());
    let e_wi = sess.what_if(&WhatIfRequest::default());
    assert!(e_wi.catalog_load_error.is_some());
    let e_sens = sess.assumption_sensitivity(None, WhatIfDepth::Impact, 1000, OutputFormat::Line);
    assert!(!e_sens.rendered.is_empty());
    let e_pkt = sess.packet(&PacketRequest {
        target: Some("App::Gamma".to_owned()),
        ..PacketRequest::default()
    });
    assert!(e_pkt.error.is_some());
    let e_prop = sess.propose(&ProposeRequest {
        base: "abcdef012345".to_owned(),
        ops: vec!["add pub lock App::Gamma::x".to_owned()],
        title: "T".to_owned(),
        rationale: "R".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(e_prop.error.is_some());
}

#[test]
fn ide_standalone_file_and_all_completion_member_import_std_branches() {
    let tmp = TempDir::new("ide_g");
    write_cat(
        tmp.path(),
        "ide_g_cat",
        &[
            ("app/gamma.faro", CAT_G_MAIN),
            ("app/peer.faro", CAT_G_PEER),
        ],
    );
    let mut ws = IdeWorkspace::new(vec![tmp.path().to_path_buf()]);
    let gamma_path = tmp.path().join(".faro/app/gamma.faro");
    let peer_path = tmp.path().join(".faro/app/peer.faro");
    let gamma_src = fs::read_to_string(&gamma_path).unwrap();
    ws.open_document(&gamma_path, 1, gamma_src);

    // 1. Probe struct fields (`GammaMeta.`), top-level machine counters (`TopGammaMach.`),
    //    `use std::`, `import App::`, and port-body `input.`!
    let probes = [
        ("faro 0.2\nnamespace App::Gamma\nuse std::", "http"),
        ("faro 0.2\nnamespace App::Gamma\nimport App::", "Peer"),
        (
            "faro 0.2\nnamespace App::Gamma\npub struct S { f1: Bool }\npub component c {\n  pub port p(x: S) {\n    requires: S.",
            "f1",
        ),
        (
            "faro 0.2\nnamespace App::Gamma\npub machine M { counter c1: Int(0..2) = 0  t: 'A' -> 'B' on c.p }\npub invariant i { M.",
            "c1",
        ),
    ];
    for (idx, (buf, expected)) in probes.iter().enumerate() {
        ws.update_document(
            &gamma_path,
            10 + i64::try_from(idx).unwrap(),
            (*buf).to_owned(),
        );
        let pos = SourceMap::new(buf).byte_to_utf16(buf, buf.len());
        let items = ws.completions(&gamma_path, pos);
        assert!(
            items.iter().any(|it| it.label.contains(expected)),
            "probe {idx} missed `{expected}`, got {:?}",
            items.iter().map(|i| &i.label).collect::<Vec<_>>()
        );
    }

    // 2. Standalone `.faro` file outside any `faro.toml` root -> hits `workspace.rs` standalone paths!
    let standalone_dir = TempDir::new("standalone");
    let solo_file = standalone_dir.path().join("solo.faro");
    let solo_src = "faro 0.2\nnamespace Solo::App\npub component s { pub port p() }\n";
    fs::write(&solo_file, solo_src).unwrap();
    let diags = ws.open_document(&solo_file, 1, solo_src.to_owned());
    assert!(!diags.is_empty());
    let sm = SourceMap::new(solo_src);
    let _ = ws.semantic_tokens(&solo_file);
    let _ = ws.document_symbols(&solo_file);
    let _ = ws.hover(
        &solo_file,
        sm.byte_to_utf16(solo_src, solo_src.find("port p").unwrap() + 5),
    );
    let _ = ws.definition(
        &solo_file,
        sm.byte_to_utf16(solo_src, solo_src.find("port p").unwrap() + 5),
    );
    let _ = ws.format_document(&solo_file);
    let _ = ws.close_document(&solo_file);
    let _ = ws.close_document(&peer_path);
}

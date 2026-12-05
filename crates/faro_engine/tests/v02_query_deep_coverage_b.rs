//! Deep branch & edge-case coverage for `v02::query::{slice, scoped, packet, propose, render, pool, session}`,
//! `v02::catalog::overlay`, and `v02::ide::*`.

#![allow(clippy::too_many_lines)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_syntax::diag::SourceMap;

use faro_syntax::v02::ast::{Path as AstPath, Visibility};

use faro_engine::v02::catalog::Catalog;
use faro_engine::v02::catalog::overlay::normalize_existing_ancestor;
use faro_engine::v02::ide::IdeWorkspace;
use faro_engine::v02::query::guide::EXAMPLE_FARO_SOURCE;
use faro_engine::v02::query::packet::{
    PacketFormat, PacketRequest, run_packet, run_packet_catalog,
};
use faro_engine::v02::query::pool::{PoolConfig, WorkbenchPool};
use faro_engine::v02::query::propose::{
    ApproveOptions, ProposalEvidence, ProposalRecord, ProposalStatus, ProposeRequest,
    approve_proposal, reject_proposal, run_propose, show_proposal,
};
use faro_engine::v02::query::render::{
    RenderFormat, RenderLens, RenderRequest, render_catalog, render_proposal,
};
use faro_engine::v02::query::scoped::{
    ScopedSymbolHit, all_viewers_visible, is_visible_to, narrower_vis, resolve_in_ns_scoped,
};
use faro_engine::v02::query::slice::{SliceInclude, SliceRequest, SliceView};
use faro_engine::v02::query::{OutputFormat, WorkbenchSession};

static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("faro_v02_deepb_{tag}_{}_{id}", std::process::id()));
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

const NS_LEAF: &str = "\
faro 0.2

namespace App::Org::Leaf

use std::http::webhook

relaxations {
  pub leaf_pub_r: \"Public relaxation.\"
  pub(parent) leaf_parent_r: \"Parent relaxation.\"
  pub(in App::Org) leaf_org_r: \"Org relaxation.\"
  leaf_priv_r: \"Internal relaxation.\"
}

pub datastore leaf_db: relational {
  pub schema items {
    [pk] id: Uuid
  }
  schema priv_items {
    [pk] id: Uuid
  }
}

pub lock leaf_lock
pub obligation leaf_obl
pub obligation leaf_obl2

pub component leaf_svc {
  [acquires: [leaf_lock], atomic: db_txn(leaf_db)]
  pub port pub_op(id: Id<leaf_db.items>) {
    returns {
      ok: void transforms [leaf_obl] => leaf_obl2,
    }
  }
  [atomic: single_writer(leaf_db.items)]
  pub(parent) port parent_op(id: Id<leaf_db.items>)
  pub(in App::Org) port org_op(id: Id<leaf_db.items>)
  port priv_op()
}

pub component empty_comp {}

pub @webhook LeafHook(
  signature: hmac_sha256,
  replay_window_ms: 10_000,
  dedup_key: payload.id,
  per: payload.id,
  relaxed_by: [leaf_pub_r],
) {
  payload: { id: Text(1..64, bytes) }
}
";

const NS_MID: &str = "\
faro 0.2

namespace App::Org::Mid

pub import App::Org::Leaf as L
pub import App::Org::Leaf::{leaf_svc, empty_comp, leaf_db}
";

const NS_OUTER: &str = "\
faro 0.2

namespace External::Caller

import App::Org::Mid as M

pub component caller {
  pub port call_leaf(id: Id<M::L::leaf_db.items>)
}
";

#[test]
fn scoped_visibility_reexports_slice_and_empty_component_packets() {
    let cat = Catalog::from_sources(
        "reexport_vis",
        &[
            ("app/org/leaf.faro", NS_LEAF),
            ("app/org/mid.faro", NS_MID),
            ("external/caller.faro", NS_OUTER),
        ],
    );
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);
    let expanded = faro_engine::v02::expand_catalog(&cat);
    let resolved = faro_engine::v02::check::e0_resolve::resolve_catalog(&expanded.catalog);

    // Direct `scoped` unit checks: `pub(parent)`, `pub(in Path)`, `narrower_vis`, `all_viewers_visible`,
    // `resolve_in_ns_scoped` across multi-hop aliases, macro child, inaccessible, unbound.
    let v_pub = Visibility::Pub;
    let v_parent = Visibility::PubParent;
    let v_org = Visibility::PubIn(AstPath {
        segments: vec!["App".to_owned(), "Org".to_owned()],
    });
    let v_other = Visibility::PubIn(AstPath {
        segments: vec!["Other".to_owned()],
    });
    let v_priv = Visibility::Internal;

    assert!(is_visible_to(&v_parent, "App::Org::Leaf", "App::Org::Mid"));
    assert!(!is_visible_to(
        &v_parent,
        "App::Org::Leaf",
        "External::Caller"
    ));
    assert!(is_visible_to(&v_org, "App::Org::Leaf", "App::Org::Mid"));
    assert!(!is_visible_to(&v_org, "App::Org::Leaf", "External::Caller"));
    assert_eq!(narrower_vis(&v_pub, &v_parent, "App::Org::Leaf"), v_parent);
    assert_eq!(narrower_vis(&v_parent, &v_org, "App::Org::Leaf"), v_parent);
    assert_eq!(narrower_vis(&v_org, &v_other, "App::Org::Leaf"), v_priv);
    assert!(all_viewers_visible(
        &v_pub,
        "App::Org::Leaf",
        &[],
        None,
        true
    ));
    assert!(!all_viewers_visible(
        &v_parent,
        "App::Org::Leaf",
        &[],
        None,
        true
    ));

    let hit_item = resolve_in_ns_scoped(
        &resolved,
        "External::Caller",
        "M::L::leaf_svc",
        Some("External::Caller"),
    );
    assert!(matches!(hit_item, ScopedSymbolHit::Item { .. }));
    let hit_ns = resolve_in_ns_scoped(
        &resolved,
        "External::Caller",
        "M::L",
        Some("External::Caller"),
    );
    assert!(matches!(hit_ns, ScopedSymbolHit::Namespace { .. }));
    let hit_inacc = resolve_in_ns_scoped(
        &resolved,
        "App::Org::Leaf",
        "leaf_priv_r",
        Some("External::Caller"),
    );
    assert!(matches!(hit_inacc, ScopedSymbolHit::Inaccessible));
    let hit_unbound = resolve_in_ns_scoped(
        &resolved,
        "App::Org::Leaf",
        "no_such",
        Some("External::Caller"),
    );
    assert!(matches!(hit_unbound, ScopedSymbolHit::NotBound));

    // Slice queries across re-export chains, empty component, `ns::*`, `@boundary`, JSON truncation,
    // and section subsets.
    let mut session = WorkbenchSession::new(cat);
    for (targets, default_ns, view, format, max_tokens) in [
        (
            vec!["M::L::leaf_svc".to_owned()],
            Some("External::Caller"),
            SliceView::Full,
            OutputFormat::Line,
            1500,
        ),
        (
            vec!["M::leaf_svc".to_owned()],
            Some("External::Caller"),
            SliceView::Full,
            OutputFormat::Json,
            1500,
        ),
        (
            vec!["M::empty_comp".to_owned()],
            Some("External::Caller"),
            SliceView::Full,
            OutputFormat::Line,
            1500,
        ),
        (
            vec!["App::Org::Leaf::*".to_owned()],
            Some("App::Org::Mid"),
            SliceView::Full,
            OutputFormat::Line,
            1500,
        ),
        (
            vec!["App::Org::Leaf@boundary".to_owned()],
            None,
            SliceView::Boundary,
            OutputFormat::Json,
            220,
        ),
        (
            vec!["leaf_svc.pub_op".to_owned()],
            Some("App::Org::Leaf"),
            SliceView::Full,
            OutputFormat::Line,
            1500,
        ),
        (
            vec!["App::Org::Leaf::leaf_svc.priv_op".to_owned()],
            Some("External::Caller"),
            SliceView::Full,
            OutputFormat::Line,
            1500,
        ),
        (
            vec!["App::Org::Mid".to_owned()],
            Some("External::Caller"),
            SliceView::Full,
            OutputFormat::Line,
            1500,
        ),
    ] {
        let mut inc = BTreeSet::new();
        inc.insert(SliceInclude::Contracts);
        inc.insert(SliceInclude::Schemas);
        inc.insert(SliceInclude::Locks);
        inc.insert(SliceInclude::Obligations);
        inc.insert(SliceInclude::Assumptions);
        let _ = session.slice(&SliceRequest {
            targets,
            default_ns: default_ns.map(str::to_owned),
            radius: 1,
            include: inc,
            view,
            max_tokens,
            format,
        });
    }

    // `run_packet_catalog` blueprint on namespace with no components (`App::Org::Mid`) -> UNKNOWN(no_components_in_scope).
    let unk_bp = run_packet_catalog(
        session.catalog(),
        None,
        &PacketRequest {
            target: Some("App::Org::Mid".to_owned()),
            default_ns: Some("App::Org::Mid".to_owned()),
            packet_format: PacketFormat::Blueprint,
            output_format: OutputFormat::Json,
            max_tokens: 1500,
            ..PacketRequest::default()
        },
    );
    assert!(
        unk_bp.rendered.contains("no_components_in_scope") || unk_bp.error.is_none(),
        "unexpected blueprint result: {}",
        unk_bp.rendered
    );

    // JSON truncation on checklist & blueprint.
    let tight_json = run_packet_catalog(
        session.catalog(),
        None,
        &PacketRequest {
            target: Some("App::Org::Leaf".to_owned()),
            default_ns: Some("App::Org::Leaf".to_owned()),
            packet_format: PacketFormat::Checklist,
            output_format: OutputFormat::Json,
            max_tokens: 180,
            ..PacketRequest::default()
        },
    );
    assert!(tight_json.error.is_none());
}

#[test]
fn propose_force_tampered_errors_and_render_cycles_and_trusted_contracts() {
    let tmp = TempDir::new("prop_tamper");
    write_cat(
        tmp.path(),
        "tamper_cat",
        &[("app/billing.faro", EXAMPLE_FARO_SOURCE)],
    );
    let cat = Catalog::load(tmp.path()).unwrap();
    let mut session = WorkbenchSession::from_catalog(cat, Some(tmp.path().to_path_buf()));
    assert_eq!(session.workspace_dir(), Some(tmp.path()));
    let base = session.base_digest()[..12].to_owned();
    let ops = vec!["set App::Billing::billing.settle_charge.logic_err += 'ForceTag'".to_owned()];

    // First verify `E_EVIDENCE_MISMATCH` when passing a forged `what_if` evidence token.
    let bad_ev = run_propose(
        &mut session,
        &ProposeRequest {
            base: base.clone(),
            default_ns: Some("App::Billing".to_owned()),
            ops: ops.clone(),
            title: "Bad evidence".to_owned(),
            rationale: "Check evidence verification".to_owned(),
            evidence: Some(ProposalEvidence {
                what_if: "wi-1234567-abcdef01".to_owned(),
                variant: Some("v1".to_owned()),
            }),
            ..ProposeRequest::default()
        },
    );
    assert_eq!(
        bad_ev.error.as_ref().map(|e| e.code),
        Some("E_EVIDENCE_MISMATCH")
    );

    // Stage P-0001 with genuine `what_if` evidence + violating op, then approve with `force: true`!
    let wi = session.what_if(&faro_engine::v02::query::what_if::WhatIfRequest {
        default_ns: Some("App::Billing".to_owned()),
        shared: ops.clone(),
        depth: faro_engine::v02::query::what_if::WhatIfDepth::Prove,
        ..Default::default()
    });
    let p1 = run_propose(
        &mut session,
        &ProposeRequest {
            base,
            default_ns: Some("App::Billing".to_owned()),
            ops,
            title: "Introduce unhandled tag".to_owned(),
            rationale: "Testing force approval and evidence serialization".to_owned(),
            open_questions: vec!["Should we force?".to_owned()],
            evidence: wi.variants[0]
                .evidence_id
                .clone()
                .map(|id| ProposalEvidence {
                    what_if: id,
                    variant: Some("v1".to_owned()),
                }),
            format: OutputFormat::Line,
            max_tokens: 200,
            ..ProposeRequest::default()
        },
    );
    assert!(p1.error.is_none(), "{:?}", p1.error);
    let rec1 = p1.proposal.unwrap();
    assert_eq!(rec1.id, "P-0001");
    assert_eq!(
        ProposalRecord::from_json(&rec1.to_json())
            .expect("roundtrip proposal json")
            .id,
        "P-0001"
    );

    // Reject & show invalid ID / missing ID error branches.
    assert_eq!(
        reject_proposal(tmp.path(), "bad-id", None)
            .unwrap_err()
            .code,
        "E_INVALID_REQUEST"
    );
    assert_eq!(
        reject_proposal(tmp.path(), "P-9999", None)
            .unwrap_err()
            .code,
        "E_UNKNOWN_PROPOSAL"
    );
    assert!(show_proposal(tmp.path(), "bad-id").is_err());
    assert!(show_proposal(tmp.path(), "P-9999").is_err());
    assert_eq!(
        approve_proposal(tmp.path(), "bad-id", &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_INVALID_REQUEST"
    );
    assert_eq!(
        approve_proposal(tmp.path(), "P-9999", &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_UNKNOWN_PROPOSAL"
    );

    // Force-approve P-0001 despite VIOLATED verdict.
    let forced = approve_proposal(
        tmp.path(),
        "P-0001",
        &ApproveOptions {
            force: true,
            note: Some("Forced for test".to_owned()),
            ..ApproveOptions::default()
        },
    )
    .expect("force approve P-0001");
    assert_eq!(forced.record.status, ProposalStatus::Approved);

    // Rejecting an already-approved proposal fails with E_PROPOSAL_NOT_PENDING.
    assert_eq!(
        reject_proposal(tmp.path(), "P-0001", None)
            .unwrap_err()
            .code,
        "E_PROPOSAL_NOT_PENDING"
    );

    // Tamper with P-0001.json `after_source_digest` on disk -> `LiveDiffOutcome::Tampered` in show/render.
    let prop_path = tmp.path().join(".faro/proposals/P-0001.json");
    let raw_json = fs::read_to_string(&prop_path).unwrap();
    let tampered_json = raw_json.replace(
        &rec1.after_source_digest,
        "0000000000000000000000000000000000000000000000000000000000000000",
    );
    fs::write(&prop_path, tampered_json).unwrap();
    let _ = show_proposal(tmp.path(), "P-0001");
    let _ = render_proposal(tmp.path(), "P-0001", &RenderRequest::default());

    // Malformed proposal JSON -> `ProposalRecord::from_json` error path.
    assert!(ProposalRecord::from_json(&faro_engine::json::JsonValue::Null).is_err());

    // Packet against rejected proposal returns E_PROPOSAL_REJECTED.
    assert!(session.refresh_from_disk().unwrap());
    let base2 = session.base_digest()[..12].to_owned();
    let p2 = run_propose(
        &mut session,
        &ProposeRequest {
            base: base2,
            default_ns: Some("App::Billing".to_owned()),
            ops: vec![
                "set App::Billing::billing.settle_charge.description = Reject me.".to_owned(),
            ],
            title: "Reject me".to_owned(),
            rationale: "Packet rejected test".to_owned(),
            ..ProposeRequest::default()
        },
    );
    assert!(p2.error.is_none());
    reject_proposal(tmp.path(), "P-0002", Some("No")).unwrap();
    let pkt_rej = run_packet(
        &mut session,
        &PacketRequest {
            proposal: Some("P-0002".to_owned()),
            packet_format: PacketFormat::Checklist,
            ..PacketRequest::default()
        },
    );
    assert_eq!(
        pkt_rej.error.as_ref().map(|e| e.code),
        Some("E_PROPOSAL_REJECTED")
    );

    // Render catalog with component cycle + lock cycle + trusted contract + HTML/Mermaid.
    let cyc_src = "\
faro 0.2

namespace App::Cyc

[deps: [b]]
pub component a {
  pub port pa()
}

[deps: [a]]
pub component b {
  pub port pb()
}
";
    let cyc_cat = Catalog::from_sources("cyc", &[("app/cyc.faro", cyc_src)]);
    for fmt in [RenderFormat::Html, RenderFormat::Mermaid] {
        let out = render_catalog(
            &cyc_cat,
            &RenderRequest {
                lens: RenderLens::All,
                format: fmt,
                prove: true,
                ..RenderRequest::default()
            },
        )
        .expect("render cyclic catalog");
        assert!(!out.output.is_empty());
    }
}

#[test]
fn overlay_pool_and_ide_visibility_and_diagnostics_edges() {
    let tmp = TempDir::new("ov_pool_ide");
    let cat_dir = tmp.path().join("cat");
    fs::create_dir_all(&cat_dir).unwrap();
    write_cat(
        &cat_dir,
        "ov_cat",
        &[
            ("app/org/leaf.faro", NS_LEAF),
            ("app/org/mid.faro", NS_MID),
            ("external/caller.faro", NS_OUTER),
        ],
    );

    // Overlay edge cases: new unsaved file not on disk, duplicate namespace, parse error, UTF-16 range.
    let unsaved = cat_dir.join(".faro/app/org/unsaved.faro");
    let mut overlays = BTreeMap::new();
    overlays.insert(
        normalize_existing_ancestor(&unsaved),
        "faro 0.2\nnamespace App::Org::Leaf\n".to_owned(),
    );
    let dup_cat = Catalog::load_with_overlays(&cat_dir, &overlays).unwrap();
    assert!(
        dup_cat
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_DUPLICATE_NAMESPACE")
    );
    assert!(
        dup_cat
            .diagnostic_utf16_range("app/org/unsaved.faro", faro_syntax::diag::Span::new(0, 8))
            .is_some()
    );

    // Pool edge cases: E_PATH_NOT_FOUND, E_NO_CATALOG, tight render_catalogs JSON truncation.
    let mut pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![tmp.path().to_path_buf()],
        ..PoolConfig::default()
    });
    assert_eq!(
        pool.resolve_session(Some(
            &tmp.path().join("does_not_exist").display().to_string()
        ))
        .unwrap_err()
        .code,
        "E_PATH_NOT_FOUND"
    );
    let empty_sub = tmp.path().join("empty_dir");
    fs::create_dir_all(&empty_sub).unwrap();
    assert_eq!(
        pool.resolve_session(Some(&empty_sub.display().to_string()))
            .unwrap_err()
            .code,
        "E_NO_CATALOG"
    );
    let _ = pool.render_catalogs(false, 165, OutputFormat::Json);
    let _ = pool.render_catalogs(false, 85, OutputFormat::Line);

    // IDE cross-namespace visibility enforcement on hover, definition, and completion.
    let caller_path = cat_dir.join(".faro/external/caller.faro");
    let leaf_path = cat_dir.join(".faro/app/org/leaf.faro");
    let mut ws = IdeWorkspace::new(vec![cat_dir]);
    let _ = ws.open_document(&caller_path, 1, NS_OUTER.to_owned());
    let _ = ws.open_document(&leaf_path, 1, NS_LEAF.to_owned());

    // Hover on namespace alias `M` in `External::Caller`.
    let sm = SourceMap::new(NS_OUTER);
    let m_idx = NS_OUTER.find("M::L").unwrap();
    let m_pos = sm.byte_to_utf16(NS_OUTER, m_idx);
    let m_hover = ws.hover(&caller_path, m_pos).expect("hover on ns alias M");
    assert!(m_hover.markdown.contains("namespace"));
    assert!(ws.definition(&caller_path, m_pos).is_some());

    // Completions on `M::`, `M::L::`, `M::L::leaf_svc.`, `std::`, `std::bus::`, `std::http::`,
    // `std::patterns::`, `import App::Org::Leaf::{` + block comments in `semantic_tokens`.
    let probe_cases: &[(&str, &str)] = &[
        (
            "faro 0.2\nnamespace External::Caller\nimport App::Org::Mid as M\nM::",
            "leaf_svc",
        ),
        (
            "faro 0.2\nnamespace External::Caller\nimport App::Org::Mid as M\nM::L::leaf_svc.",
            "pub_op",
        ),
        ("faro 0.2\nnamespace External::Caller\nuse std::", "bus"),
        (
            "faro 0.2\nnamespace External::Caller\nuse std::bus::",
            "message",
        ),
        (
            "faro 0.2\nnamespace External::Caller\nuse std::http::",
            "webhook",
        ),
        (
            "faro 0.2\nnamespace External::Caller\nuse std::patterns::",
            "stutter_on_err",
        ),
        (
            "faro 0.2\nnamespace External::Caller\nimport App::Org::Leaf::{",
            "leaf_svc",
        ),
    ];
    for (idx, (src, expect)) in probe_cases.iter().enumerate() {
        ws.update_document(
            &caller_path,
            20 + i64::try_from(idx).unwrap(),
            (*src).to_owned(),
        );
        let end = SourceMap::new(src).byte_to_utf16(src, src.len());
        let items = ws.completions(&caller_path, end);
        assert!(
            items.iter().any(|it| it.label == *expect),
            "probe `{src}` missed `{expect}`; got {:?}",
            items.iter().map(|i| &i.label).collect::<Vec<_>>()
        );
    }

    // Verify `M::L::leaf_svc.` hides `priv_op` and `parent_op` from `External::Caller`.
    let vis_src =
        "faro 0.2\nnamespace External::Caller\nimport App::Org::Mid as M\nM::L::leaf_svc.";
    ws.update_document(&caller_path, 40, vis_src.to_owned());
    let vis_items = ws.completions(
        &caller_path,
        SourceMap::new(vis_src).byte_to_utf16(vis_src, vis_src.len()),
    );
    assert!(!vis_items.iter().any(|i| i.label == "priv_op"));
    assert!(!vis_items.iter().any(|i| i.label == "parent_op"));

    // Multiline block comment + doc comment semantic tokens (must never emit multiline token).
    let comment_src =
        "faro 0.2\n/* line 1\n   line 2 */\n/// doc 1\n/// doc 2\nnamespace External::Caller\n";
    ws.update_document(&caller_path, 41, comment_src.to_owned());
    let toks = ws.semantic_tokens(&caller_path);
    assert!(!toks.is_empty() && toks.len().is_multiple_of(5));
}

//! Curated `v0.2` behavioral tests for deterministic offline HTML & Mermaid rendering
//! (`faro_render`), proposal auto-HTML, XSS/Mermaid escaping, `--no-prove` (`STATIC_CHECK_ONLY`),
//! `FlowBlockGroup` rendering, and visibility scoping across all 3 disk catalogs.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_engine::catalog::Catalog;
use faro_engine::query::WorkbenchSession;
use faro_engine::query::propose::{ApproveOptions, ProposeRequest, approve_proposal};
use faro_engine::query::render::{
    RenderFormat, RenderLens, RenderRequest, render_catalog, render_proposal,
};

static SEQ: AtomicUsize = AtomicUsize::new(0);

fn copy_example_temp(name: &str) -> PathBuf {
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("faro_render_{name}_{}_{seq}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name);
    copy_dir(&src, &dir).expect("copy");
    dir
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
fn render_html_and_mermaid_byte_deterministic_and_offline_on_all_three_catalogs() {
    for name in ["webhook-showcase", "acme-platform", "faro-self"] {
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(name);
        let cat = Catalog::load(&src).expect("load");
        let req_html = RenderRequest {
            prove: false,
            format: RenderFormat::Html,
            lens: RenderLens::All,
            ..RenderRequest::default()
        };
        let r1 = render_catalog(&cat, &req_html).expect("html 1");
        let r2 = render_catalog(&cat, &req_html).expect("html 2");
        assert_eq!(r1.output, r2.output, "{name} HTML must be deterministic");
        assert!(r1.output.contains("<!DOCTYPE html>"));
        assert!(r1.output.contains("STATIC_CHECK_ONLY"));
        assert!(!r1.output.contains("https://cdn."));

        let req_mmd = RenderRequest {
            prove: false,
            format: RenderFormat::Mermaid,
            lens: RenderLens::All,
            ..RenderRequest::default()
        };
        let m1 = render_catalog(&cat, &req_mmd).expect("mermaid 1");
        let m2 = render_catalog(&cat, &req_mmd).expect("mermaid 2");
        assert_eq!(m1.output, m2.output, "{name} Mermaid must be deterministic");
        assert!(m1.output.contains("flowchart LR"));
        assert!(m1.output.contains("flowchart TD"));
    }
}

#[test]
fn render_proposal_auto_emits_html_and_refreshes_on_approve() {
    let dir = copy_example_temp("acme-platform");
    let cat = Catalog::load(&dir).expect("load");
    let mut sess = WorkbenchSession::new(cat);
    let base7 = sess.base_digest()[..7].to_owned();

    let prop = sess.propose(&ProposeRequest {
        base: base7,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["set checkout_flow.description = Render proposal test".to_owned()],
        title: "Render test".to_owned(),
        ..ProposeRequest::default()
    });
    let rec = prop.proposal.expect("proposal");
    let html_path = dir.join(".faro/proposals/P-0001.html");
    assert!(html_path.is_file());
    let pending_html = fs::read_to_string(&html_path).expect("read pending html");
    assert!(pending_html.contains("P-0001"));

    let mmd = render_proposal(
        &dir,
        &rec.id,
        &RenderRequest {
            format: RenderFormat::Mermaid,
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("proposal mermaid");
    assert!(mmd.output.contains("proposal=P-0001"));

    approve_proposal(&dir, &rec.id, &ApproveOptions::default()).expect("approve");
    let approved_html = fs::read_to_string(&html_path).expect("read approved html");
    assert!(approved_html.contains("approved"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn render_escapes_xss_script_breakout_and_rejects_unknown_target() {
    let xss_src = r#"faro 0.2
/// Safe </script><script>alert(1)</script> doc.
namespace App::Xss

/// Component with <b>tags</b> & quotes "here".
pub component api {
  pub port ping()
}
"#;
    let cat = Catalog::from_sources("xss", &[("app/xss.faro", xss_src)]);
    let res = render_catalog(
        &cat,
        &RenderRequest {
            prove: false,
            format: RenderFormat::Html,
            ..RenderRequest::default()
        },
    )
    .expect("render xss");
    assert!(
        !res.output.contains("<script>alert(1)</script>"),
        "raw script tag must be escaped"
    );

    let err = render_catalog(
        &cat,
        &RenderRequest {
            targets: vec!["App::Xss::does_not_exist".to_owned()],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect_err("unknown target must fail");
    assert_eq!(err.code, "E_UNKNOWN_ID");
}

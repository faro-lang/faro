//! Integration tests for Post-M1 Step 5: deterministic offline HTML/SVG & Mermaid architecture
//! and proposal diff rendering (all 8 Must-Fail cases + edge-case coverage).

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_engine::catalog::Catalog;
use faro_engine::check::e3::ProofOptions;
use faro_engine::diag::Severity;
use faro_engine::json::parse_json;
use faro_engine::query::propose::{
    ApproveOptions, ProposeRequest, approve_proposal, proposal_html_rel_path, reject_proposal,
};
use faro_engine::query::render::{
    MAX_SVG_NODES_PER_DIAGRAM, RenderFormat, RenderLens, RenderRequest, render_catalog,
    render_proposal,
};
use faro_engine::query::{OutputFormat, WorkbenchSession};

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

struct TempWorkspace {
    path: PathBuf,
}

impl TempWorkspace {
    fn new(label: &str) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "faro_render_test_{label}_{}_{}",
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp workspace");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("mkdir dst");
    for entry in fs::read_dir(src).expect("read src") {
        let entry = entry.expect("entry");
        let name = entry.file_name();
        let src_path = entry.path();
        let dst_path = dst.join(&name);
        if src_path.is_dir() {
            let s = name.to_string_lossy();
            if s == "proposals" || s == "out" {
                continue;
            }
            copy_dir_recursive(&src_path, &dst_path);
        } else {
            fs::copy(&src_path, &dst_path).expect("copy file");
        }
    }
}

fn copy_acme_workspace(label: &str) -> TempWorkspace {
    let ws = TempWorkspace::new(label);
    copy_dir_recursive(&repo_root().join("examples/acme-platform"), ws.path());
    ws
}

/// Must-Fail #1: Byte-deterministic offline HTML + Mermaid across all 3 example catalogs,
/// strict CSP, zero external URLs, valid Mermaid `erDiagram` and `stateDiagram-v2` syntax.
#[test]
fn render_html_and_mermaid_byte_deterministic_and_offline() {
    for rel in [
        "examples/acme-platform",
        "examples/faro-self",
        "examples/webhook-showcase",
    ] {
        let cat = Catalog::load(&repo_root().join(rel)).expect("load example");
        let html_req = RenderRequest {
            format: RenderFormat::Html,
            lens: RenderLens::All,
            prove: true,
            ..RenderRequest::default()
        };
        let r1 = render_catalog(&cat, &html_req).expect("render html 1");
        let r2 = render_catalog(&cat, &html_req).expect("render html 2");
        assert_eq!(
            r1.output, r2.output,
            "HTML not byte-deterministic for {rel}"
        );
        assert!(!r1.truncated, "example {rel} must not hit render_cap");
        assert!(r1.output.contains("<!DOCTYPE html>"));
        assert!(
            r1.output.contains(
                "Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:;\""
            ),
            "missing strict offline CSP in {rel}"
        );
        assert!(r1.output.contains("<svg class=\"faro-svg\""));
        assert!(r1.output.contains("data-lens=\"topology\""));
        assert!(r1.output.contains("data-lens=\"contracts\""));
        assert!(r1.output.contains("data-lens=\"flows\""));
        assert!(r1.output.contains("code_sync=unverified"));
        assert!(
            !r1.output.contains("http://") && !r1.output.contains("https://"),
            "offline HTML must contain zero external URLs for {rel}"
        );

        let mmd_req = RenderRequest {
            format: RenderFormat::Mermaid,
            lens: RenderLens::All,
            prove: false,
            ..RenderRequest::default()
        };
        let m1 = render_catalog(&cat, &mmd_req).expect("render mermaid 1");
        let m2 = render_catalog(&cat, &mmd_req).expect("render mermaid 2");
        assert_eq!(
            m1.output, m2.output,
            "Mermaid not byte-deterministic for {rel}"
        );
        assert!(m1.output.contains("flowchart LR"));
        assert!(m1.output.contains("flowchart TD"));
        assert!(m1.output.contains("erDiagram"));
        assert!(m1.output.contains("stateDiagram-v2"));

        // Verify Mermaid erDiagram entity & TYPE grammar validity (no `::` in entity IDs, no `?`/`..` in TYPE tokens).
        let mut in_er = false;
        for line in m1.output.lines() {
            let trimmed = line.trim();
            if trimmed == "erDiagram" {
                in_er = true;
                continue;
            }
            if in_er
                && (trimmed.starts_with("flowchart")
                    || trimmed.starts_with("stateDiagram")
                    || trimmed.starts_with("%%"))
            {
                in_er = false;
            }
            if in_er && trimmed.ends_with('{') {
                let entity = trimmed.trim_end_matches('{').trim();
                assert!(
                    !entity.contains("::"),
                    "erDiagram entity `{entity}` must not contain `::`"
                );
            } else if in_er && !trimmed.is_empty() && trimmed != "}" && !trimmed.contains("}o--||")
            {
                let type_tok = trimmed.split_whitespace().next().unwrap_or("");
                assert!(
                    !type_tok.contains('?') && !type_tok.contains("..") && !type_tok.contains('<'),
                    "invalid erDiagram TYPE token `{type_tok}` in line `{trimmed}`"
                );
            }
        }
    }

    // Verify WorkbenchSession::render_catalog reuses cached proof and matches render_catalog byte-for-byte.
    let acme = Catalog::load(&repo_root().join("examples/acme-platform")).expect("load acme");
    let direct = render_catalog(&acme, &RenderRequest::default()).expect("direct render");
    let mut sess = WorkbenchSession::new(acme);
    let cached = sess
        .render_catalog(&RenderRequest::default())
        .expect("session render");
    assert_eq!(direct.output, cached.output);
    // Check L1-L2 nullability pills (`?` for optional discount_pct, solid bullet for required columns).
    assert!(direct.output.contains("pill-opt\">? "));
    assert!(direct.output.contains("pill-req\">&#9679; "));
}

/// Must-Fail #2: `faro_propose` auto-emits `P-nnnn.html` atomically within 200-token cap (`url=`),
/// and `approve`/`reject` refresh `P-nnnn.html` with updated status and decision notes.
#[test]
fn propose_auto_emits_html_within_token_cap_and_refreshes_on_approve_reject() {
    let ws = copy_acme_workspace("propose_html_lifecycle");
    let cat = Catalog::load(ws.path()).expect("load temp acme");
    let mut session = WorkbenchSession::new(cat);
    let base = session.base_digest().to_owned();

    // 1. Propose P-0001 in line mode
    let req_line = ProposeRequest {
        base: base.clone(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec![
            "set checkout_flow.description = Verified checkout saga with visual HTML diff"
                .to_owned(),
        ],
        title: "Document checkout visual diff".to_owned(),
        rationale: "Adds human-readable description for checkout reviewers.".to_owned(),
        open_questions: vec!["Confirm wording matches checkout runbook?".to_owned()],
        format: OutputFormat::Line,
        ..ProposeRequest::default()
    };
    let res1 = session.propose(&req_line);
    assert!(res1.is_ok(), "propose failed: {:?}", res1.error);
    assert!(
        res1.tok_used <= 200,
        "line propose exceeded 200 tokens: {}",
        res1.tok_used
    );
    assert!(res1.rendered.contains("url=.faro/proposals/P-0001.html"));
    assert!(!res1.rendered.contains("path=.faro/proposals/P-0001.json"));

    let p1_html_path = ws.path().join(proposal_html_rel_path("P-0001"));
    assert!(p1_html_path.is_file(), "P-0001.html must be auto-emitted");
    let p1_pending_html = fs::read_to_string(&p1_html_path).expect("read P-0001.html");
    assert!(p1_pending_html.contains("PENDING"));
    assert!(p1_pending_html.contains("Document checkout visual diff"));
    assert!(p1_pending_html.contains("Confirm wording matches checkout runbook?"));
    assert!(p1_pending_html.contains("Verified checkout saga with visual HTML diff"));
    assert!(p1_pending_html.contains("Unified .faro Diff"));

    // 2. Propose P-0002 in JSON mode — verify `"url"` (not `"path"`) and `"diff"` preserved <= 200 tokens!
    let req_json = ProposeRequest {
        base,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec![
            "set refund_flow.description = Clarified refund flow".to_owned(),
            "set checkout_service.description = Clarified checkout service".to_owned(),
        ],
        title: "Clarify refund and service docs".to_owned(),
        rationale: "Ensure JSON response preserves diff under 200-token cap.".to_owned(),
        format: OutputFormat::Json,
        ..ProposeRequest::default()
    };
    let res2 = session.propose(&req_json);
    assert!(res2.is_ok(), "json propose failed: {:?}", res2.error);
    assert!(
        res2.tok_used <= 200,
        "json propose exceeded 200 tokens: {}",
        res2.tok_used
    );
    let parsed = parse_json(&res2.rendered).expect("valid propose json");
    assert_eq!(
        parsed
            .get("url")
            .and_then(faro_engine::json::JsonValue::as_str),
        Some(".faro/proposals/P-0002.html")
    );
    assert!(
        parsed.get("path").is_none(),
        "JSON must emit `url` not `path`"
    );
    assert!(
        parsed.get("diff").is_some(),
        "JSON must retain `diff` within 200-token cap: {}",
        res2.rendered
    );

    // 3. Reject P-0002 -> refreshes P-0002.html with REJECTED + note
    let rej = reject_proposal(ws.path(), "P-0002", Some("Superseded by P-0001")).expect("reject");
    assert_eq!(rej.id, "P-0002");
    let p2_html = fs::read_to_string(ws.path().join(proposal_html_rel_path("P-0002")))
        .expect("read P-0002.html");
    assert!(p2_html.contains("REJECTED"));
    assert!(p2_html.contains("Superseded by P-0001"));

    // 4. Approve P-0001 -> refreshes P-0001.html with APPROVED + note + applied_files
    let app = approve_proposal(
        ws.path(),
        "P-0001",
        &ApproveOptions {
            note: Some("Verified against ops runbook".to_owned()),
            ..ApproveOptions::default()
        },
    )
    .expect("approve P-0001");
    assert_eq!(app.record.id, "P-0001");
    let p1_approved_html = fs::read_to_string(&p1_html_path).expect("read approved P-0001.html");
    assert!(p1_approved_html.contains("APPROVED"));
    assert!(p1_approved_html.contains("Verified against ops runbook"));
    assert!(p1_approved_html.contains("Unified .faro Diff"));

    // 5. Re-rendering an Approved proposal via render_proposal renders post-approval catalog honestly
    let post_render = render_proposal(ws.path(), "P-0001", &RenderRequest::default())
        .expect("render approved proposal");
    assert!(post_render.output.contains("APPROVED"));
    assert!(
        post_render
            .output
            .contains("Pre-approval snapshot is no longer on disk")
    );
}

/// Must-Fail #3: Isolated mutant checks for (a) C4 static lock-across-IO hazard + core[],
/// (b) C1 obligation leak lifeline + E3 CEX, and (c) S2 race CEX scrubber (`state_summary` + `data-step-id`).
#[test]
#[allow(clippy::too_many_lines)]
fn render_captures_lock_hazard_obligation_lifelines_and_cex_scrubber() {
    // (a) C4: hold_locks across external PSP in refund_flow -> static E0 error + hazard stripes + core[]
    let ws_c4 = copy_acme_workspace("mutant_c4");
    let mut sess_c4 = WorkbenchSession::new(Catalog::load(ws_c4.path()).expect("load"));
    let base_c4 = sess_c4.base_digest().to_owned();
    let res_c4 = sess_c4.propose(&ProposeRequest {
        base: base_c4,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec![
            "set refund_flow.hold_locks += order_row from r2_begin_refund to r5_complete_refund"
                .to_owned(),
        ],
        title: "C4 lock across external IO".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(res_c4.is_ok(), "propose C4 failed: {:?}", res_c4.error);
    let c4_html = fs::read_to_string(ws_c4.path().join(proposal_html_rel_path("P-0001")))
        .expect("read C4 html");
    assert!(
        c4_html.contains("url(#fl_") && c4_html.contains("_faro-hazard)"),
        "C4 must render per-SVG prefixed diagonal hazard pattern on hold_locks span"
    );
    assert!(
        !c4_html.contains("id=\"faro-hazard\""),
        "must not emit duplicate unprefixed id=\"faro-hazard\" across inline SVGs"
    );
    assert!(c4_html.contains("E_LOCK_HELD_ACROSS_EXTERNAL_IO"));
    assert!(c4_html.contains("core:"), "C4 finding must surface core[]");

    // (b) C1: obligation leak in checkout_flow -> lifeline LEAK + E3 CEX + fallback --no-prove scrubber/Mermaid
    let ws_c1 = copy_acme_workspace("mutant_c1");
    let mut sess_c1 = WorkbenchSession::new(Catalog::load(ws_c1.path()).expect("load"));
    let base_c1 = sess_c1.base_digest().to_owned();
    let res_c1 = sess_c1.propose(&ProposeRequest {
        base: base_c1,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["set checkout_flow.c1_release_stock.next = err('CheckoutAborted')".to_owned()],
        title: "C1 obligation leak".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(res_c1.is_ok(), "propose C1 failed: {:?}", res_c1.error);
    let c1_html = fs::read_to_string(ws_c1.path().join(proposal_html_rel_path("P-0001")))
        .expect("read C1 html");
    assert!(c1_html.contains("E_OBLIGATION_LEAK"));
    assert!(
        c1_html.contains("[LEAK]"),
        "C1 must mark leaked obligation in lifeline SVG"
    );
    assert!(c1_html.contains("id=\"faro-cex-data\""));

    // Fallback CEX under `--no-prove` must recover flow_fqn so svg_step_id is non-null & Mermaid highlights faroCex.
    let c1_noprove = render_proposal(
        ws_c1.path(),
        "P-0001",
        &RenderRequest {
            format: RenderFormat::Html,
            lens: RenderLens::Flows,
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("C1 --no-prove html");
    assert!(
        c1_noprove
            .output
            .contains("\"svg_step_id\":\"App::Commerce::Checkout::checkout_flow::"),
        "fallback CEX scrubber must recover flow_fqn for non-null svg_step_id"
    );
    let c1_mmd_noprove = render_proposal(
        ws_c1.path(),
        "P-0001",
        &RenderRequest {
            format: RenderFormat::Mermaid,
            lens: RenderLens::Flows,
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("C1 --no-prove mermaid");
    assert!(
        c1_mmd_noprove.output.contains(":::faroCex"),
        "fallback CEX under --no-prove must highlight :::faroCex in Mermaid"
    );

    // (c) S2: drop hold_locks in refresh_session_flow -> E3 multi-actor race CEX + state_summary + data-step-id
    let race_ws = copy_acme_workspace("mutant_s2");
    let mut race_sess = WorkbenchSession::new(Catalog::load(race_ws.path()).expect("load"));
    let race_base = race_sess.base_digest().to_owned();
    let race_res = race_sess.propose(&ProposeRequest {
        base: race_base,
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        ops: vec![
            "set refresh_session_flow.hold_locks -= Tokens::family_row_lock from s2_verify_slot to s3_commit_rotation"
                .to_owned(),
        ],
        title: "S2 concurrent race".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(race_res.is_ok(), "propose S2 failed: {:?}", race_res.error);
    let s2_html = fs::read_to_string(race_ws.path().join(proposal_html_rel_path("P-0001")))
        .expect("read S2 html");
    assert!(s2_html.contains("E_INVARIANT_VIOLATED"));
    assert!(s2_html.contains("id=\"faro-cex-data\""));
    assert!(s2_html.contains(
        "data-step-id=\"App::Security::Authentication::OAuth::refresh_session_flow::s2_verify_slot\""
    ));
    assert!(
        s2_html.contains("\"state_summary\""),
        "S2 scrubber JSON must include structured E3 state_summary"
    );
    assert!(
        s2_html.contains("\"owner_ns\":\"App::Security::Authentication::OAuth\""),
        "S2 scrubber JSON must include structured owner_ns"
    );

    // (d) Non-step E3 event (`dispatch`) emits `"svg_step_id":null` in `#faro-cex-data`
    let p4_ws = copy_acme_workspace("mutant_p4_nonstep");
    let workers_path = p4_ws.path().join(".faro/app/pipeline/workers.faro");
    let workers_src = fs::read_to_string(&workers_path).expect("read workers.faro");
    let mutated_workers = workers_src.replace(
        "on_fail { 'MaxRetriesExhausted' => c2_mark_poisoned }",
        "on_fail { 'MaxRetriesExhausted' => err('FrameRequeued') }",
    );
    fs::write(&workers_path, mutated_workers).expect("write workers.faro");
    let p2_cat = Catalog::load(p4_ws.path()).expect("load P2");
    let p2_html = render_catalog(
        &p2_cat,
        &RenderRequest {
            format: RenderFormat::Html,
            lens: RenderLens::Flows,
            targets: vec!["App::Pipeline::Workers::process_telemetry_flow".to_owned()],
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render P2");
    assert!(p2_html.output.contains("id=\"faro-cex-data\""));
    assert!(
        p2_html.output.contains("\"svg_step_id\":null"),
        "source-dispatched E3 CEX must serialize non-step events with svg_step_id: null"
    );
}

/// Must-Fail #4: XSS script breakout and Mermaid directive injection are completely neutralized.
#[test]
fn render_escapes_xss_script_breakout_and_mermaid_injection() {
    let ws = TempWorkspace::new("xss_mermaid_escape");
    fs::create_dir_all(ws.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws.path().join("faro.toml"),
        "[catalog]\nname = \"xss-test\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws.path().join(".faro/app/svc.faro"),
        r#"faro 0.1
namespace App::Svc
description "Safe </script><img src=x onerror=alert(1)> %%{init:{'theme':'dark'}}%%"

assumptions {
  pub A_ok: "No crash </script> & 'quotes'"
}

pub component api {
  description "<b>bold</b> & `ticks` | trail\\"
  pub port ping() -> Unit effects [pure] atomic none {
    description "ping <script>alert(1)</script> | trail\\"
    creates_on_ok: [LeakObl]
  }
}

internal obligation LeakObl(scope: actor_local)

flow ping_flow: exemplary for api.ping {
  description "flow %%{init:evil}%% | trail\\"
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: api.ping() -> ok()
  }
}
"#,
    )
    .expect("write faro");

    let cat = Catalog::load(ws.path()).expect("load xss catalog");
    let mut sess = WorkbenchSession::new(cat);
    let base = sess.base_digest().to_owned();

    let prop_res = sess.propose(&ProposeRequest {
        base,
        default_ns: Some("App::Svc".to_owned()),
        ops: vec!["set ping_flow.description = </script><img src=x onerror=alert(1)>".to_owned()],
        title: "Title </script><img src=x onerror=alert(2)>".to_owned(),
        rationale: "Rationale 'single' & \"double\" <tag>".to_owned(),
        open_questions: vec!["Q1 </script><svg onload=alert(3)> %%{init: bad}%%".to_owned()],
        ..ProposeRequest::default()
    });
    assert!(prop_res.is_ok(), "propose xss failed: {:?}", prop_res.error);

    let html = fs::read_to_string(ws.path().join(proposal_html_rel_path("P-0001")))
        .expect("read xss html");
    assert!(
        !html.contains("<img src=x"),
        "unescaped <img> found in HTML"
    );
    assert!(
        !html.contains("<svg onload="),
        "unescaped <svg onload> found in HTML"
    );
    assert!(
        !html.contains("<script>alert"),
        "unescaped <script> found in HTML"
    );
    assert!(html.contains("&lt;/script&gt;&lt;img"));
    // Verify `#faro-cex-data` script tag is emitted and contains zero raw `</script>` breakouts.
    let cex_start = html
        .find("<script type=\"application/json\" id=\"faro-cex-data\">")
        .expect("XSS test must emit #faro-cex-data to verify script breakout escaping");
    let cex_rest = &html[cex_start + 51..];
    let cex_end = cex_rest.find("</script>").expect("closing cex script tag");
    let cex_payload = &cex_rest[..cex_end];
    assert!(
        !cex_payload.contains('<') && !cex_payload.contains('>'),
        "raw angle brackets must be escaped inside #faro-cex-data: {cex_payload}"
    );

    let mmd = render_proposal(
        ws.path(),
        "P-0001",
        &RenderRequest {
            format: RenderFormat::Mermaid,
            lens: RenderLens::All,
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("mermaid render");
    assert!(
        !mmd.output.contains("%%{"),
        "Mermaid directive injection must be stripped: {}",
        mmd.output
    );
    assert!(
        !mmd.output.contains("\\\""),
        "Mermaid quoted labels must not allow trailing backslash quote breakout: {}",
        mmd.output
    );
    for line in mmd.output.lines() {
        assert_eq!(
            line.matches('"').count() % 2,
            0,
            "Mermaid line has unbalanced double quotes: {line}"
        );
    }
}

/// Must-Fail #5: Oversized catalog hits `render_cap` honestly, and `--no-prove` emits `STATIC_CHECK_ONLY`.
#[test]
fn render_honest_render_cap_and_no_prove_banner() {
    // 1. Oversized catalog with 210 components (> MAX_SVG_NODES_PER_DIAGRAM = 200)
    let ws = TempWorkspace::new("render_cap_210");
    fs::create_dir_all(ws.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws.path().join("faro.toml"),
        "[catalog]\nname = \"big-cat\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    let mut src = String::from("faro 0.1\nnamespace App::Big\n");
    for i in 0..(MAX_SVG_NODES_PER_DIAGRAM + 10) {
        let _ = writeln!(
            src,
            "pub component c{i:03} {{\n  pub port p() -> Unit effects [pure] atomic none\n}}"
        );
    }
    fs::write(ws.path().join(".faro/app/big.faro"), src).expect("write big.faro");

    let big_cat = Catalog::load(ws.path()).expect("load big");
    let html_res = render_catalog(
        &big_cat,
        &RenderRequest {
            format: RenderFormat::Html,
            lens: RenderLens::Topology,
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render big html");
    assert!(html_res.truncated, "210 components must set truncated=true");
    assert!(html_res.output.contains("render_cap"));
    assert!(html_res.output.contains("STATIC_CHECK_ONLY"));
    assert!(!html_res.verdict_summary.contains("BOUNDED_OK"));

    let mmd_res = render_catalog(
        &big_cat,
        &RenderRequest {
            format: RenderFormat::Mermaid,
            lens: RenderLens::Topology,
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render big mermaid");
    assert!(mmd_res.truncated);
    assert!(mmd_res.output.contains("WARNING render_cap"));

    // 2. acme-platform under `--no-prove` never displays PROVED / BOUNDED_OK
    let acme = Catalog::load(&repo_root().join("examples/acme-platform")).expect("load acme");
    let static_res = render_catalog(
        &acme,
        &RenderRequest {
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render acme static");
    assert!(static_res.verdict_summary.contains("STATIC_CHECK_ONLY"));
    assert!(static_res.output.contains("STATIC_CHECK_ONLY"));
}

/// Must-Fail #6: Stale proposal warning, tampered JSON `E_DIGEST_MISMATCH`, and legacy v1 JSON
/// without `findings[].core` backwards compatibility.
#[test]
fn render_stale_tampered_proposal_and_legacy_v1_json_compat() {
    let ws = copy_acme_workspace("stale_tampered_compat");
    let mut sess = WorkbenchSession::new(Catalog::load(ws.path()).expect("load"));
    let base = sess.base_digest().to_owned();

    // Create a pending proposal with a finding so findings[] is non-empty
    let res = sess.propose(&ProposeRequest {
        base,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["set checkout_flow.c1_release_stock.next = err('CheckoutAborted')".to_owned()],
        title: "Pending finding proposal".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(res.is_ok(), "propose failed: {:?}", res.error);
    let prop_json_path = ws.path().join(".faro/proposals/P-0001.json");
    let orig_json = fs::read_to_string(&prop_json_path).expect("read P-0001.json");

    // (c) Strip `"core": [...]` from P-0001.json to simulate a legacy Step 3/4 v1 file
    let parsed_val = parse_json(&orig_json).expect("parse json");
    let mut root = parsed_val.as_object().expect("obj").clone();
    let findings_arr = root
        .get("findings")
        .and_then(faro_engine::json::JsonValue::as_array)
        .expect("findings");
    let stripped_findings: Vec<faro_engine::json::JsonValue> = findings_arr
        .iter()
        .map(|f| {
            let mut m = f.as_object().expect("f obj").clone();
            m.remove("core");
            faro_engine::json::JsonValue::Object(m)
        })
        .collect();
    root.insert(
        "findings".to_owned(),
        faro_engine::json::JsonValue::Array(stripped_findings),
    );
    fs::write(
        &prop_json_path,
        faro_engine::json::JsonValue::Object(root.clone()).to_json_pretty(),
    )
    .expect("write legacy v1 json");
    let legacy_res = render_proposal(
        ws.path(),
        "P-0001",
        &RenderRequest {
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("legacy v1 JSON without findings[].core must render cleanly");
    assert!(legacy_res.output.contains("Pending finding proposal"));

    // (b) Tamper `digest_after` -> render_proposal fails closed with E_DIGEST_MISMATCH
    let mut tampered = root;
    tampered.insert(
        "digest_after".to_owned(),
        faro_engine::json::JsonValue::Str("0".repeat(64)),
    );
    fs::write(
        &prop_json_path,
        faro_engine::json::JsonValue::Object(tampered).to_json_pretty(),
    )
    .expect("write tampered json");
    let tamp_err = render_proposal(ws.path(), "P-0001", &RenderRequest::default())
        .expect_err("tampered digest_after must fail closed");
    assert_eq!(tamp_err.code, "E_DIGEST_MISMATCH");

    // Restore original JSON, then mutate disk catalog -> stale-base warning without fabricated diff
    fs::write(&prop_json_path, &orig_json).expect("restore json");
    let checkout_path = ws.path().join(".faro/app/commerce/checkout.faro");
    let raw_co = fs::read_to_string(&checkout_path).expect("read checkout");
    let mutated = raw_co.replace("discount_pct: Int(0..100)?", "discount_pct: Int(0..99)?");
    assert_ne!(raw_co, mutated);
    fs::write(&checkout_path, mutated).expect("mutate checkout");

    let stale_res = render_proposal(
        ws.path(),
        "P-0001",
        &RenderRequest {
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("stale proposal renders with warning");
    assert!(stale_res.output.contains("Stale / Integrity Warning"));
    assert!(stale_res.output.contains("base digest moved"));
    assert!(!stale_res.output.contains("Unified .faro Diff"));

    // Even with `prove: true`, a stale VIOLATED proposal must NEVER show false-green BOUNDED_OK.
    let stale_proved = render_proposal(
        ws.path(),
        "P-0001",
        &RenderRequest {
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("stale proposal prove:true renders honestly");
    assert!(
        stale_proved.verdict_summary.starts_with("STALE_BASE"),
        "stale proposal with prove:true must start with STALE_BASE, got: {}",
        stale_proved.verdict_summary
    );
    assert!(
        !stale_proved.verdict_summary.contains("BOUNDED_OK")
            && !stale_proved.output.contains("BOUNDED_OK"),
        "stale VIOLATED proposal must never emit false-green BOUNDED_OK"
    );
    assert!(
        html_body(&stale_proved.output).contains("class=\"pill pill-fail\""),
        "stale VIOLATED proposal must render with fail pill in HTML body"
    );
}

/// Must-Fail #7: `--ns` standalone scoping with visibility enforcement, `--target` preserving
/// owning Component/Datastore, unknown target `E_UNKNOWN_ID`, and path traversal `E_INVALID_REQUEST`.
#[test]
fn render_scoping_visibility_and_invalid_id_rejection() {
    let acme = Catalog::load(&repo_root().join("examples/acme-platform")).expect("load acme");

    // 1. Standalone `--ns` scopes to namespace and hides cross-ns internals
    let ns_res = render_catalog(
        &acme,
        &RenderRequest {
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render --ns");
    assert!(
        ns_res
            .output
            .contains("scope=namespace App::Commerce::Checkout")
    );
    assert!(ns_res.output.contains("checkout_service"));
    assert!(
        !ns_res.output.contains("signing_keys"),
        "cross-ns internal signing_keys must not leak into Checkout namespace render"
    );

    // 2. `--target` preserves owning Component and referenced Datastore
    let tgt_res = render_catalog(
        &acme,
        &RenderRequest {
            targets: vec!["App::Commerce::Checkout::checkout_flow".to_owned()],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render --target");
    assert!(tgt_res.output.contains("checkout_service"));
    assert!(tgt_res.output.contains("commerce_db"));
    assert!(tgt_res.output.contains("checkout_flow"));

    // 3. Unknown namespace or target -> E_UNKNOWN_ID
    let bad_ns = render_catalog(
        &acme,
        &RenderRequest {
            default_ns: Some("App::DoesNotExist".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect_err("unknown ns");
    assert_eq!(bad_ns.code, "E_UNKNOWN_ID");

    let bad_tgt = render_catalog(
        &acme,
        &RenderRequest {
            targets: vec!["App::Commerce::Checkout::nonexistent_port".to_owned()],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect_err("unknown target");
    assert_eq!(bad_tgt.code, "E_UNKNOWN_ID");

    // 4. Path traversal proposal ID & mutually exclusive --proposal + --target -> E_INVALID_REQUEST
    let trav = render_proposal(
        &repo_root().join("examples/acme-platform"),
        "../etc/passwd",
        &RenderRequest::default(),
    )
    .expect_err("path traversal");
    assert_eq!(trav.code, "E_INVALID_REQUEST");

    let mutex_err = render_proposal(
        &repo_root().join("examples/acme-platform"),
        "P-0001",
        &RenderRequest {
            targets: vec!["App::Commerce::Checkout::checkout_flow".to_owned()],
            ..RenderRequest::default()
        },
    )
    .expect_err("mutually exclusive");
    assert_eq!(mutex_err.code, "E_INVALID_REQUEST");
}

/// Must-Fail #8: All 3 example catalogs (`faro-self`, `acme-platform`, `webhook-showcase`) pass
/// `prove_catalog` with `--vacuity` and 100% invariant kills (including `expanded_before_render`).
#[test]
fn self_model_and_all_examples_vacuity_gate() {
    let opts = ProofOptions {
        check_vacuity: true,
        ..ProofOptions::default()
    };
    for (rel, min_flows, min_invs) in [
        ("examples/faro-self", 8usize, 13usize),
        ("examples/acme-platform", 7, 13),
        ("examples/webhook-showcase", 1, 2),
    ] {
        let cat = Catalog::load(&repo_root().join(rel)).expect("load catalog");
        let rep = faro_engine::prove_catalog(&cat, opts);
        assert_eq!(
            rep.count(Severity::Error),
            0,
            "{rel} errors: {:?}",
            rep.diagnostics
        );
        assert_eq!(
            rep.count(Severity::Warning),
            0,
            "{rel} warnings: {:?}",
            rep.diagnostics
        );
        assert!(
            rep.e3.flow_verdicts.len() >= min_flows,
            "{rel} expected >= {min_flows} flows"
        );
        assert!(
            rep.e3.vacuity.len() >= min_invs,
            "{rel} expected >= {min_invs} vacuity invariants"
        );
        assert!(
            rep.e3.vacuity.iter().all(|v| v.killed_by.is_some()),
            "{rel} vacuity not 100% killed: {:?}",
            rep.e3.vacuity
        );
        if rel == "examples/faro-self" {
            assert!(
                rep.e3
                    .vacuity
                    .iter()
                    .any(|v| v.invariant_fqn == "Faro::Query::expanded_before_render"
                        && v.killed_by.is_some()),
                "expanded_before_render must be killed by vacuity mutant"
            );
        }
    }
}

/// Nice-to-have + expanded-macro diff bubbling & cycle highlighting coverage.
#[test]
fn render_highlights_cycles_and_bubbles_expanded_macro_diffs() {
    // 1. P3 cycle mutant (move BackpressureSignal from async_deps into sync deps) highlights
    //    the cycle edge in SVG (`faro-cycle`) and Mermaid (`linkStyle`).
    let ws_p3 = copy_acme_workspace("render_cycle_p3");
    let ing_path = ws_p3.path().join(".faro/app/pipeline/ingestion.faro");
    let ing_src = fs::read_to_string(&ing_path).expect("read ingestion.faro");
    assert!(
        ing_src.contains("async_deps [Events::BackpressureSignal]"),
        "expected async_deps in ingestion.faro"
    );
    let mutated_ing = ing_src.replace(
        "deps [rate_gate, Events::RawTelemetry] async_deps [Events::BackpressureSignal]",
        "deps [rate_gate, Events::RawTelemetry, Events::BackpressureSignal]",
    );
    fs::write(&ing_path, mutated_ing).expect("write mutated ingestion.faro");

    let p3_cat = Catalog::load(ws_p3.path()).expect("load cycle catalog");
    let p3_html = render_catalog(
        &p3_cat,
        &RenderRequest {
            format: RenderFormat::Html,
            lens: RenderLens::All,
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render cycle HTML");
    assert!(html_body(&p3_html.output).contains("E_COMPONENT_CYCLE"));
    assert!(
        html_body(&p3_html.output).contains("faro-cycle"),
        "P3 cycle edge must carry faro-cycle class in rendered SVG body"
    );

    let p3_mmd = render_catalog(
        &p3_cat,
        &RenderRequest {
            format: RenderFormat::Mermaid,
            lens: RenderLens::Topology,
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render cycle Mermaid");
    assert!(p3_mmd.output.contains("linkStyle"));

    // 2. Expanded-macro edit (`set RawTelemetry.max_attempts = 4`) bubbles Modified status
    //    to the expanded `RawTelemetry::Lifecycle` machine and parent `RawTelemetry` component,
    //    and column edit bubbles Modified to its parent `orders` schema card.
    let ws_mac = copy_acme_workspace("render_bubble_macro");
    let mut sess_mac = WorkbenchSession::new(Catalog::load(ws_mac.path()).expect("load"));
    let base_mac = sess_mac.base_digest().to_owned();
    let res_mac = sess_mac.propose(&ProposeRequest {
        base: base_mac,
        default_ns: Some("App::Pipeline::Events".to_owned()),
        ops: vec!["set RawTelemetry.max_attempts = 4".to_owned()],
        title: "Raise RawTelemetry max_attempts".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(res_mac.is_ok(), "propose macro failed: {:?}", res_mac.error);
    let mac_html = fs::read_to_string(ws_mac.path().join(proposal_html_rel_path("P-0001")))
        .expect("read macro html");
    let mac_body = html_body(&mac_html);
    assert!(
        mac_body.contains("~App::Pipeline::Events::RawTelemetry::Lifecycle")
            && mac_body.contains("~RawTelemetry")
            && mac_body.contains("faro-svg-modified"),
        "macro attribute edit must mark RawTelemetry::Lifecycle and bubble Modified to RawTelemetry in body"
    );

    let ws_col = copy_acme_workspace("render_bubble_col");
    let mut sess_col = WorkbenchSession::new(Catalog::load(ws_col.path()).expect("load"));
    let base_col = sess_col.base_digest().to_owned();
    let res_col = sess_col.propose(&ProposeRequest {
        base: base_col,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["add column orders.notes Text(0..256, bytes)?".to_owned()],
        title: "Add optional notes column".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(res_col.is_ok(), "propose col failed: {:?}", res_col.error);
    let col_html = fs::read_to_string(ws_col.path().join(proposal_html_rel_path("P-0001")))
        .expect("read col html");
    let col_body = html_body(&col_html);
    assert!(col_body.contains("+notes"));
    assert!(
        col_body.contains("class=\"card faro-modified\""),
        "column addition must bubble Modified status to parent orders schema card in body"
    );
}

/// Regression tests for review findings: cross-namespace `CEX/state_summary/trusted_contracts`
/// redaction, broken-disk `reject_proposal` hygiene, and `--no-prove` `STATIC_VIOLATED` honesty.
#[test]
#[allow(clippy::too_many_lines)]
fn render_review_regressions_visibility_cex_redaction_and_broken_disk_reject() {
    // 1. Cross-namespace CEX redaction: App::Viewer invokes App::Secret::vault.debit which drives
    //    internal machine `SecretVaultFsm` and leaks a counter invariant in `App::Viewer`.
    let ws = TempWorkspace::new("cex_vis_redact");
    fs::create_dir_all(ws.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws.path().join("faro.toml"),
        "[catalog]\nname = \"cex-vis\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws.path().join(".faro/app/secret.faro"),
        r#"faro 0.1
namespace App::Secret
description "Secret namespace with internal machine."

pub component vault {
  internal machine SecretVaultFsm(partition: id, initial: 'Open') {
    ghost counter hits: Int(0..3) = 0
    t_debit: ['Open', 'Done'] -> 'Done' via debit delta(hits: +1)
  }
  pub port debit() -> Unit effects [pure] atomic none
  internal port secretInternalPort() -> Unit effects [external(secret_ext)] atomic none
}
"#,
    )
    .expect("write secret.faro");
    fs::write(
        ws.path().join(".faro/app/viewer.faro"),
        r#"faro 0.1
namespace App::Viewer
description "Viewer namespace calling Secret::vault."
import App::Secret as Secret

assumptions {
  pub A_ok: "No crash"
}

pub component frontend deps [Secret::vault] {
  pub port run() -> Unit effects [pure] atomic none
}

internal invariant no_overflow by [frontend] always: Secret::vault.debit == Secret::vault.debit

flow viewer_flow: exemplary for frontend.run {
  concurrency(partition_key: id, max_actors: 2, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: Secret::vault.debit()
    s2: Secret::vault.debit() -> ok()
  }
}
"#,
    )
    .expect("write viewer.faro");

    let cat = Catalog::load(ws.path()).expect("load vis catalog");
    let rendered = render_catalog(
        &cat,
        &RenderRequest {
            format: RenderFormat::Html,
            lens: RenderLens::All,
            default_ns: Some("App::Viewer".to_owned()),
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render scoped viewer");
    assert!(
        !rendered.output.contains("SecretVaultFsm"),
        "internal cross-ns machine must be redacted from scoped viewer HTML/CEX/trusted_contracts"
    );
    assert!(
        !rendered.output.contains("secretInternalPort") && !rendered.output.contains("secret_ext"),
        "internal cross-ns port/external must not leak into scoped viewer component summary"
    );

    // 2. Rejecting a proposal when disk has syntax errors must not crash or render broken AST;
    //    and `--no-prove` on a statically violated proposal must keep `STATIC_VIOLATED`.
    let ws_rej = copy_acme_workspace("broken_disk_reject");
    let mut sess = WorkbenchSession::new(Catalog::load(ws_rej.path()).expect("load"));
    let base = sess.base_digest().to_owned();
    let res_c4 = sess.propose(&ProposeRequest {
        base,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec![
            "set refund_flow.hold_locks += order_row from r2_begin_refund to r5_complete_refund"
                .to_owned(),
        ],
        title: "C4 static error".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(res_c4.is_ok(), "propose C4 failed: {:?}", res_c4.error);

    let noprove_c4 = render_proposal(
        ws_rej.path(),
        "P-0001",
        &RenderRequest {
            format: RenderFormat::Html,
            lens: RenderLens::All,
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render C4 --no-prove");
    assert!(
        noprove_c4.verdict_summary.starts_with("STATIC_VIOLATED"),
        "--no-prove on statically violated proposal must preserve STATIC_VIOLATED, got: {}",
        noprove_c4.verdict_summary
    );

    // Corrupt a .faro file on disk, then reject P-0001 cleanly.
    let ck = ws_rej.path().join(".faro/app/commerce/checkout.faro");
    fs::write(&ck, "faro 0.1\nnamespace Broken { @@@ }\n").expect("write broken faro");
    let rej = reject_proposal(ws_rej.path(), "P-0001", Some("reject on broken disk"))
        .expect("reject_proposal must succeed cleanly on broken disk");
    assert_eq!(
        rej.status,
        faro_engine::query::propose::ProposalStatus::Rejected
    );
    let rej_html = fs::read_to_string(ws_rej.path().join(proposal_html_rel_path("P-0001")))
        .expect("read rejected html");
    assert!(rej_html.contains("STORED_ONLY"));
}

/// Regression tests for `neon-r1` findings: cross-namespace `--ns` redaction in Contracts/Flows/Sources,
/// scoped banner diagnostics, `-Removed` ghosts (columns/steps), `render_contracts_mermaid` aliased
/// `enforced_by` + `render_cap`, and diff copy-paste newlines.
#[test]
#[allow(clippy::too_many_lines)]
fn neon_r1_regressions_visibility_scoping_ghosts_and_mermaid_caps() {
    // 1. Foreign `pub schema` with `internal` datastore/owner/FK, foreign `pub port` with `internal`
    //    lock/obligation/assumption, and an unrelated broken namespace must NOT leak into `--ns App::Viewer`.
    let ws = TempWorkspace::new("neon_r1_vis_scope");
    fs::create_dir_all(ws.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws.path().join("faro.toml"),
        "[catalog]\nname = \"neon-r1-vis\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws.path().join(".faro/app/secret.faro"),
        r#"faro 0.1
namespace App::Secret
description "Foreign namespace with internal datastore, lock, obligation, and assumption."

internal datastore secret_db: relational()
assumptions {
  internal A_secret_internal: "Secret internal assumption"
}
internal lock secret_lock(partition: id, reentrant: false, rank: 1)
internal obligation SecretObl(scope: actor_local, cleanup_via: secret_owner.secretCleanup)

internal schema secret_parent @ secret_db (owner: secret_owner, partition: id) {
  id: Id<secret_parent> @pk
}

pub schema shared_records @ secret_db (owner: secret_owner, partition: id) {
  id: Id<shared_records> @pk
  parent_id: Id<secret_parent> @fk(secret_parent.id)
}

internal component secret_owner modifies [secret_parent, shared_records] {
  internal port secretCleanup() -> Unit effects [pure] atomic none
}

pub component gateway modifies [shared_records] {
  pub port fetch(id: Id<shared_records>) -> Unit
    effects [reads(shared_records), acquires(secret_lock)]
    atomic db_txn(secret_db)
  {
    assumes: [A_secret_internal]
    creates_on_ok: [SecretObl]
    discharges_on_ok: [SecretObl]
  }
}
"#,
    )
    .expect("write secret.faro");
    fs::write(
        ws.path().join(".faro/app/viewer.faro"),
        r#"faro 0.1
namespace App::Viewer
description "Viewer namespace referencing Secret::gateway and Secret::shared_records."
import App::Secret as Secret

assumptions {
  pub A_viewer_ok: "No crash"
}

pub component ui deps [Secret::gateway] {
  pub port load(id: Id<Secret::shared_records>) -> Unit effects [pure] atomic none
}

flow load_flow: exemplary for ui.load {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_viewer_ok), assumes: [A_viewer_ok])
  steps {
    s1: Secret::gateway.fetch(id: req.id) -> ok()
  }
}
"#,
    )
    .expect("write viewer.faro");
    // Unrelated namespace with a static error (cycle) to verify scoped banner ignores out-of-scope errors.
    fs::write(
        ws.path().join(".faro/app/unrelated.faro"),
        "faro 0.1\nnamespace App::Unrelated\npub component a deps [b] { pub port p() -> Unit effects [pure] atomic none }\npub component b deps [a] { pub port q() -> Unit effects [pure] atomic none }\n",
    )
    .expect("write unrelated.faro");

    let cat = Catalog::load(ws.path()).expect("load");
    let viewer_res = render_catalog(
        &cat,
        &RenderRequest {
            format: RenderFormat::Html,
            lens: RenderLens::All,
            default_ns: Some("App::Viewer".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render App::Viewer");
    assert!(
        viewer_res.verdict_summary.starts_with("STATIC_CHECK_ONLY"),
        "out-of-scope errors in App::Unrelated must not taint App::Viewer verdict, got: {}",
        viewer_res.verdict_summary
    );
    for secret_tok in [
        "secret_db",
        "secret_owner",
        "secret_parent",
        "secret_lock",
        "SecretObl",
        "secretCleanup",
        "A_secret_internal",
    ] {
        assert!(
            !viewer_res.output.contains(secret_tok),
            "internal foreign token `{secret_tok}` leaked into --ns App::Viewer HTML"
        );
    }

    // 2. Deleted column & deleted step emit ghost `-Removed` entries and copy-safe diff newlines.
    let ws_del = copy_acme_workspace("neon_r1_ghosts");
    let mut sess = WorkbenchSession::new(Catalog::load(ws_del.path()).expect("load"));
    let base = sess.base_digest().to_owned();
    let res = sess.propose(&ProposeRequest {
        base,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["del reconciliation_outbox.created_at".to_owned()],
        title: "Delete created_at column".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(res.is_ok(), "propose del failed: {:?}", res.error);
    let del_html = fs::read_to_string(ws_del.path().join(proposal_html_rel_path("P-0001")))
        .expect("read del html");
    assert!(
        del_html.contains("faro-removed") && del_html.contains("-created_at"),
        "deleted column must appear as ghost -Removed row in Contracts HTML"
    );
    assert!(
        del_html.contains("</span>\n"),
        "styled unified diff lines must end with newline for copy-paste fidelity"
    );

    // 3. `render_contracts_mermaid` emits `enforced_by` for aliased imports & enforces `render_cap`.
    let acme = Catalog::load(&repo_root().join("examples/acme-platform")).expect("load acme");
    let acme_contracts_mmd = render_catalog(
        &acme,
        &RenderRequest {
            format: RenderFormat::Mermaid,
            lens: RenderLens::Contracts,
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("acme contracts mermaid");
    assert!(
        acme_contracts_mmd.output.contains("enforced_by"),
        "contracts Mermaid must resolve aliased enforced_by edges"
    );

    let ws_big = TempWorkspace::new("neon_r1_contracts_cap");
    fs::create_dir_all(ws_big.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_big.path().join("faro.toml"),
        "[catalog]\nname = \"big-contracts\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    let mut src = String::from("faro 0.1\nnamespace App::Big\n");
    for i in 0..(MAX_SVG_NODES_PER_DIAGRAM + 10) {
        let _ = writeln!(
            src,
            "pub component c{i:03} {{\n  pub port p() -> Unit effects [pure] atomic none\n}}"
        );
    }
    fs::write(ws_big.path().join(".faro/app/big.faro"), src).expect("write big");
    let big_cat = Catalog::load(ws_big.path()).expect("load big");
    let big_contracts = render_catalog(
        &big_cat,
        &RenderRequest {
            format: RenderFormat::Mermaid,
            lens: RenderLens::Contracts,
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render big contracts mermaid");
    assert!(
        big_contracts.truncated && big_contracts.output.contains("WARNING render_cap"),
        "contracts Mermaid with >200 ports must set truncated=true and emit WARNING render_cap"
    );

    // 4. Approved proposal whose disk subsequently moved past `digest_after` emits
    //    `POST_APPROVAL_MOVED` with `pill-warn` instead of bare `BOUNDED_OK`.
    let ws_app = copy_acme_workspace("neon_r1_post_approval_moved");
    let mut app_sess = WorkbenchSession::new(Catalog::load(ws_app.path()).expect("load"));
    let app_base = app_sess.base_digest().to_owned();
    let app_prop = app_sess.propose(&ProposeRequest {
        base: app_base,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["add column orders.loyalty_tag Text(0..32, bytes)?".to_owned()],
        title: "Add loyalty_tag".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(app_prop.is_ok(), "propose failed: {:?}", app_prop.error);
    let _ = approve_proposal(ws_app.path(), "P-0001", &ApproveOptions::default()).expect("approve");
    let ck_path = ws_app.path().join(".faro/app/commerce/checkout.faro");
    let ck_src = fs::read_to_string(&ck_path).expect("read checkout");
    fs::write(
        &ck_path,
        ck_src.replace("discount_pct: Int(0..100)?", "discount_pct: Int(0..98)?"),
    )
    .expect("mutate checkout post-approval");
    let moved_res = render_proposal(
        ws_app.path(),
        "P-0001",
        &RenderRequest {
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render moved approved proposal");
    assert!(
        moved_res.verdict_summary.starts_with("POST_APPROVAL_MOVED"),
        "moved approved proposal must emit POST_APPROVAL_MOVED, got: {}",
        moved_res.verdict_summary
    );
    assert!(
        moved_res
            .output
            .contains("<span class=\"pill pill-warn\">POST_APPROVAL_MOVED"),
        "moved approved proposal must render with warn pill, not green ok pill"
    );
}

/// Strips `<head>...</head>` (including `<style>` CSS selectors) so assertions test rendered body DOM.
fn html_body(html: &str) -> &str {
    html.split_once("<body>").map_or(html, |(_, body)| body)
}

/// Regression tests for `carbon-r1` findings: `reject_proposal` matched E3 preservation & stale
/// stored-only honesty, code-mode expression / `idempotent` / foreign-machine redaction, foreign
/// dependency cycle isolation in `diag_in_scope`, and scoped `banner.assumptions`.
#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r1_regressions_reject_proof_code_sanitize_and_scoped_banner() {
    // 1. `reject_proposal` on a Matched E3-violated proposal preserves `[LEAK]` lifeline & non-zero
    //    error count, and `--no-prove` proposal render preserves recorded error count.
    let ws_c1 = copy_acme_workspace("carbon_r1_reject_c1");
    let mut sess = WorkbenchSession::new(Catalog::load(ws_c1.path()).expect("load"));
    let base = sess.base_digest().to_owned();
    let prop = sess.propose(&ProposeRequest {
        base,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["set checkout_flow.c1_release_stock.next = err('CheckoutAborted')".to_owned()],
        title: "C1 reject preserves proof".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(prop.is_ok(), "propose C1 failed: {:?}", prop.error);

    let noprove_c1 = render_proposal(
        ws_c1.path(),
        "P-0001",
        &RenderRequest {
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("C1 --no-prove");
    assert!(
        !html_body(&noprove_c1.output).contains("errors=0 "),
        "--no-prove on E3-violated proposal must preserve recorded error count"
    );

    let _ = reject_proposal(ws_c1.path(), "P-0001", Some("reject violated")).expect("reject");
    let rej_html = fs::read_to_string(ws_c1.path().join(proposal_html_rel_path("P-0001")))
        .expect("read rejected html");
    let rej_body = html_body(&rej_html);
    assert!(
        rej_body.contains("[LEAK]"),
        "reject_proposal on matched catalog must preserve E3 [LEAK] obligation lifelines"
    );
    assert!(
        !rej_body.contains("errors=0 "),
        "reject_proposal on violated proposal must not show errors=0"
    );

    // 2. `reject_proposal` on a Stale (cleanly moved) disk catalog emits STALE_BASE STORED_ONLY
    //    and never renders the unrelated moved disk catalog's verdict or `errors=0`.
    let ws_stale = copy_acme_workspace("carbon_r1_reject_stale");
    let mut sess_s = WorkbenchSession::new(Catalog::load(ws_stale.path()).expect("load"));
    let base_s = sess_s.base_digest().to_owned();
    let prop_s = sess_s.propose(&ProposeRequest {
        base: base_s,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["set checkout_flow.c1_release_stock.next = err('CheckoutAborted')".to_owned()],
        title: "C1 stale reject".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(prop_s.is_ok());
    let ck = ws_stale.path().join(".faro/app/commerce/checkout.faro");
    let raw_ck = fs::read_to_string(&ck).expect("read ck");
    fs::write(
        &ck,
        raw_ck.replace("discount_pct: Int(0..100)?", "discount_pct: Int(0..97)?"),
    )
    .expect("move disk");
    let _ = reject_proposal(ws_stale.path(), "P-0001", Some("stale")).expect("reject stale");
    let stale_rej_html = fs::read_to_string(ws_stale.path().join(proposal_html_rel_path("P-0001")))
        .expect("read stale rej html");
    assert!(
        html_body(&stale_rej_html).contains("STALE_BASE (STORED_ONLY; recorded: VIOLATED)"),
        "stale reject_proposal must emit STALE_BASE STORED_ONLY"
    );

    // 3. Foreign `idempotent(assumes: [A_secret_idem])`, unbackticked `requires` spec-fn,
    //    foreign `pub machine` internals (`stored_in`, `via`, `inhibited_under`), and an internal
    //    cycle inside the referenced dependency namespace must NOT leak into `--ns App::Viewer`.
    let ws_sec = TempWorkspace::new("carbon_r1_code_redact");
    fs::create_dir_all(ws_sec.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_sec.path().join("faro.toml"),
        "[catalog]\nname = \"carbon-r1-sec\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_sec.path().join(".faro/app/secret.faro"),
        r#"faro 0.1
namespace App::Secret
description "Foreign dependency namespace with internal cycle, idempotent assumes, spec fn, and pub machine."

internal datastore secret_store: relational()
assumptions {
  internal A_secret_idem: "Secret idempotency assumption"
  internal A_secret_inhibit: "Secret inhibit assumption"
}
internal spec fn secret_check(x: Int(0..10)) -> Bool
internal schema secret_tbl @ secret_store (owner: svc, partition: id) {
  id: Int(0..10) @pk
  st: Enum['A', 'B']
}
internal component cyc_a deps [cyc_b] { internal port pa() -> Unit effects [pure] atomic none }
internal component cyc_b deps [cyc_a] { internal port pb() -> Unit effects [pure] atomic none }
pub component svc modifies [secret_tbl] {
  pub machine PublicFsm(partition: id, stored_in: secret_tbl.st, initial: 'A') {
    t_go: 'A' -> 'B' via internalStep
    t_ttl: 'B' -> 'A' via auto_env expire inhibited_under [A_secret_inhibit]
  }
  internal port internalStep() -> Unit effects [pure] atomic none
  pub port call(x: Int(0..10)) -> Unit
    effects [pure]
    atomic none
    idempotent(key: [x], assumes: [A_secret_idem])
  {
    requires: secret_check(in.x) == true && in.x >= 0
  }
}
"#,
    )
    .expect("write secret.faro");
    fs::write(
        ws_sec.path().join(".faro/app/viewer.faro"),
        r#"faro 0.1
namespace App::Viewer
import App::Secret as Secret
assumptions {
  pub A_view_ok: "No crash"
}
pub component app deps [Secret::svc] {
  pub port run(x: Int(0..10)) -> Unit effects [pure] atomic none
}
flow run_flow: exemplary for app.run {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_view_ok), assumes: [A_view_ok])
  steps {
    s1: Secret::svc.call(x: req.x) -> ok()
  }
}
"#,
    )
    .expect("write viewer.faro");

    let sec_cat = Catalog::load(ws_sec.path()).expect("load sec");
    let view_html = render_catalog(
        &sec_cat,
        &RenderRequest {
            default_ns: Some("App::Viewer".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render App::Viewer");
    assert!(
        view_html.verdict_summary.starts_with("STATIC_CHECK_ONLY"),
        "internal cycle inside referenced App::Secret must not taint App::Viewer verdict, got: {}",
        view_html.verdict_summary
    );
    let view_body = html_body(&view_html.output);
    for leaked in ["A_secret_idem", "secret_check", "cyc_a", "cyc_b"] {
        assert!(
            !view_body.contains(leaked),
            "foreign internal symbol `{leaked}` leaked into --ns App::Viewer"
        );
    }
    assert!(
        view_body.contains("in.x"),
        "public signature expression `in.x` must be preserved"
    );

    // Also render foreign `pub machine` directly via `--target Secret::PublicFsm --ns App::Viewer`.
    let mach_html = render_catalog(
        &sec_cat,
        &RenderRequest {
            targets: vec!["App::Secret::PublicFsm".to_owned()],
            default_ns: Some("App::Viewer".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render foreign pub machine");
    let mach_body = html_body(&mach_html.output);
    for leaked in ["secret_tbl", "internalStep", "A_secret_inhibit"] {
        assert!(
            !mach_body.contains(leaked),
            "foreign machine internal `{leaked}` leaked into --ns App::Viewer"
        );
    }

    // 4. Scoped `--target` filters `banner.assumptions` (no unrelated Pipeline assumptions).
    let acme = Catalog::load(&repo_root().join("examples/acme-platform")).expect("load acme");
    let scoped_tgt = render_catalog(
        &acme,
        &RenderRequest {
            targets: vec!["App::Commerce::Checkout::checkout_flow".to_owned()],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render checkout_flow target");
    assert!(
        !html_body(&scoped_tgt.output).contains("App::Pipeline::Events::A_broker_durable"),
        "scoped --target render must not dump unrelated namespace assumptions"
    );

    // 5. Scoped `prove: true` with an out-of-scope static error (which short-circuits E2b/E3)
    //    must NEVER emit false-green `BOUNDED_OK` / `pill-ok`, even when in-scope flow leaks.
    let ws_short = TempWorkspace::new("carbon_r1_e3_short_circuit");
    fs::create_dir_all(ws_short.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_short.path().join("faro.toml"),
        "[catalog]\nname = \"sc-e3\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_short.path().join(".faro/app/other.faro"),
        "faro 0.1\nnamespace App::Other\npub component x deps [y] { pub port px() -> Unit effects [pure] atomic none }\npub component y deps [x] { pub port py() -> Unit effects [pure] atomic none }\n",
    )
    .expect("write other");
    fs::write(
        ws_short.path().join(".faro/app/viewer.faro"),
        r#"faro 0.1
namespace App::Viewer
assumptions { pub A_ok: "No crash" }
internal obligation LeakedObl(scope: actor_local)
pub component svc {
  pub port leak() -> Unit effects [pure] atomic none { creates_on_ok: [LeakedObl] }
}
flow leak_flow: exemplary for svc.leak {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.leak() -> ok() }
}
"#,
    )
    .expect("write viewer");
    let short_cat = Catalog::load(ws_short.path()).expect("load sc");
    let sc_res = render_catalog(
        &short_cat,
        &RenderRequest {
            default_ns: Some("App::Viewer".to_owned()),
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render sc");
    assert_eq!(
        sc_res.verdict_summary, "UNKNOWN(e3_skipped_catalog_errors)",
        "short-circuited E3 must never emit BOUNDED_OK"
    );
    let sc_body = html_body(&sc_res.output);
    assert!(sc_body.contains("class=\"pill pill-warn\">UNKNOWN(e3_skipped_catalog_errors)"));
    assert!(!sc_body.contains("BOUNDED_OK"));

    // 6. In-scope `E_VISIBILITY_VIOLATION` and `E_NAMESPACE_IMPORT_CYCLE` are never dropped by
    //    `diag_in_scope` under `--ns` or `--target`.
    let ws_vis_err = TempWorkspace::new("carbon_r1_vis_and_ns_cycle");
    fs::create_dir_all(ws_vis_err.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_vis_err.path().join("faro.toml"),
        "[catalog]\nname = \"vis-err\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_vis_err.path().join(".faro/app/secret.faro"),
        "faro 0.1\nnamespace App::Secret\ninternal component hidden_svc { internal port p() -> Unit effects [pure] atomic none }\n",
    )
    .expect("write secret");
    fs::write(
        ws_vis_err.path().join(".faro/app/viewer.faro"),
        r#"faro 0.1
namespace App::Viewer
import App::Secret as Secret
assumptions { pub A_ok: "No crash" }
pub component ui { pub port go() -> Unit effects [pure] atomic none }
flow bad_flow: exemplary for ui.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: Secret::hidden_svc.p() -> ok() }
}
"#,
    )
    .expect("write viewer");
    let vis_err_cat = Catalog::load(ws_vis_err.path()).expect("load vis_err");
    let vis_err_ns = render_catalog(
        &vis_err_cat,
        &RenderRequest {
            default_ns: Some("App::Viewer".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render vis_err ns");
    assert!(
        vis_err_ns.verdict_summary.starts_with("STATIC_VIOLATED"),
        "in-scope E_VISIBILITY_VIOLATION must not be dropped under --ns, got: {}",
        vis_err_ns.verdict_summary
    );
    let vis_err_tgt = render_catalog(
        &vis_err_cat,
        &RenderRequest {
            targets: vec!["App::Viewer::bad_flow".to_owned()],
            default_ns: Some("App::Viewer".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render vis_err tgt");
    assert!(
        vis_err_tgt.verdict_summary.starts_with("STATIC_VIOLATED"),
        "in-scope E_VISIBILITY_VIOLATION must not be dropped under --target, got: {}",
        vis_err_tgt.verdict_summary
    );

    // Namespace import cycle involving App::A must be reported under `--ns App::A`.
    let ws_nsc = TempWorkspace::new("carbon_r1_ns_import_cycle");
    fs::create_dir_all(ws_nsc.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_nsc.path().join("faro.toml"),
        "[catalog]\nname = \"ns-cyc\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_nsc.path().join(".faro/app/a.faro"),
        "faro 0.1\nnamespace App::A\nimport App::B as B\npub component ca { pub port p() -> Unit effects [pure] atomic none }\n",
    )
    .expect("write a");
    fs::write(
        ws_nsc.path().join(".faro/app/b.faro"),
        "faro 0.1\nnamespace App::B\nimport App::A as A\npub component cb { pub port p() -> Unit effects [pure] atomic none }\n",
    )
    .expect("write b");
    let nsc_cat = Catalog::load(ws_nsc.path()).expect("load nsc");
    let nsc_res = render_catalog(
        &nsc_cat,
        &RenderRequest {
            default_ns: Some("App::A".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render nsc");
    assert!(
        nsc_res.verdict_summary.starts_with("STATIC_VIOLATED")
            && html_body(&nsc_res.output).contains("E_NAMESPACE_IMPORT_CYCLE"),
        "E_NAMESPACE_IMPORT_CYCLE involving App::A must be preserved under --ns App::A"
    );
}

/// Regression tests for `neon-r2` findings:
/// 1. Cross-namespace `--ns` redaction of schema/port types, `Effect::External`, invariant scopes,
///    and foreign `pub flow` entry/guards/ok-targets.
/// 2. Cross-namespace `--ns` CEX redaction of foreign `auto_env` private machines.
/// 3. `diag_in_scope` under `--target` preserves `E_CROSS_DATASTORE_FK`, `E_NESTED_OPTION`, and
///    machine errors (`comp.Machine`).
/// 4. `render_cap` enforcement across flow Mermaid (`steps + terminals <= 200`) and obligation
///    lifeline SVGs (`steps <= 200`, surfaced in HTML `Render Cap Notice`).
#[test]
#[allow(clippy::too_many_lines)]
fn neon_r2_regressions_contracts_auto_env_diag_scope_and_render_cap() {
    use std::fmt::Write as _;

    // 1. Cross-namespace `--ns` redacts column `Id<secret_parent>`, port types, declared internal
    //    `external(secret_ext)`, invariant `on invoke` scope, and foreign `pub flow` internals.
    let ws_c = TempWorkspace::new("neon_r2_contracts_and_flow_redact");
    fs::create_dir_all(ws_c.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_c.path().join("faro.toml"),
        "[catalog]\nname = \"neon-r2-sec\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_c.path().join(".faro/app/secret.faro"),
        r#"faro 0.1
namespace App::Secret

assumptions { pub A_sec: "No crash" }
internal datastore ds: relational()
internal spec fn secret_guard(x: Int(0..10)) -> Bool
internal schema secret_parent @ ds (partition: id) {
  id: Int(0..10) @pk
}
pub schema shared_records @ ds (partition: id) {
  id: Int(0..10) @pk
  parent_id: Id<secret_parent> @fk(secret_parent.id)
}
internal component secret_ext {
  internal port hidden_ep() -> Unit effects [pure] atomic none
}
pub component api {
  pub port fetch(p: Id<secret_parent>) -> Id<secret_parent>
    effects [external(secret_ext), external(public_vendor_api)]
    atomic none
  pub port step_ok(x: Int(0..10)) -> Int(0..10) effects [pure] atomic none
}
pub invariant pub_inv by [api] on invoke secret_ext.hidden_ep:
  true
pub flow pub_flow: exemplary for secret_ext.hidden_ep {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_sec), assumes: [A_sec])
  steps {
    s1: api.step_ok(x: req.x) -> when secret_guard(req.x) => ok(secret_guard(req.x)) | else => ok()
  }
}
"#,
    )
    .expect("write secret.faro");
    fs::write(
        ws_c.path().join(".faro/app/viewer.faro"),
        r#"faro 0.1
namespace App::Viewer
import App::Secret as Secret

assumptions { pub A_v: "No crash" }
pub component ui deps [Secret::api] modifies [Secret::shared_records] {
  pub port run(p: Int(0..10)) -> Unit effects [pure] atomic none
}
flow ui_flow: exemplary for ui.run {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_v), assumes: [A_v])
  steps {
    s1: Secret::api.fetch(p: req.p) -> ok()
  }
}
"#,
    )
    .expect("write viewer.faro");

    let cat_c = Catalog::load(ws_c.path()).expect("load cat_c");
    // Render `--ns App::Viewer` (includes `Secret::shared_records` via `modifies` & `Secret::api` via `deps`).
    let viewer_html = render_catalog(
        &cat_c,
        &RenderRequest {
            default_ns: Some("App::Viewer".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render viewer html");
    let viewer_body = html_body(&viewer_html.output);
    for leaked in ["secret_parent", "secret_ext"] {
        assert!(
            !viewer_body.contains(leaked),
            "internal `{leaked}` leaked into --ns App::Viewer HTML"
        );
    }
    assert!(
        viewer_body.contains("public_vendor_api"),
        "undeclared free external service name must remain visible"
    );

    let viewer_mmd = render_catalog(
        &cat_c,
        &RenderRequest {
            format: RenderFormat::Mermaid,
            lens: RenderLens::Contracts,
            default_ns: Some("App::Viewer".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render viewer mermaid");
    assert!(
        !viewer_mmd.output.contains("secret_parent"),
        "internal `secret_parent` leaked into Mermaid ER comment"
    );

    // Directly target foreign `pub invariant` & `pub flow` with `--ns App::Viewer`.
    let foreign_targets = render_catalog(
        &cat_c,
        &RenderRequest {
            targets: vec![
                "App::Secret::pub_inv".to_owned(),
                "App::Secret::pub_flow".to_owned(),
            ],
            default_ns: Some("App::Viewer".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render foreign pub targets");
    let foreign_body = html_body(&foreign_targets.output);
    for leaked in ["secret_ext", "hidden_ep", "secret_guard"] {
        assert!(
            !foreign_body.contains(leaked),
            "foreign internal `{leaked}` leaked via pub invariant/flow"
        );
    }

    // 2. Cross-namespace `--ns` CEX redacts foreign `internal machine` `auto_env` trace steps.
    let ws_ae = TempWorkspace::new("neon_r2_auto_env_cex");
    fs::create_dir_all(ws_ae.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_ae.path().join("faro.toml"),
        "[catalog]\nname = \"neon-r2-ae\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_ae.path().join(".faro/app/secret.faro"),
        r"faro 0.1
namespace App::Secret

internal datastore vault_db: relational()
internal obligation VaultLease(scope: actor_local)
internal schema vault_tbl @ vault_db (partition: id) {
  id: Int(0..10) @pk
  st: Enum['None', 'Open', 'Done', 'VaultDeadState']
}
pub component vault modifies [vault_tbl] {
  internal machine SecretVaultFsm(partition: id, stored_in: vault_tbl.st, initial: 'None') {
    t_res: 'None' -> 'Open' via reserve
    t_exp: 'Open' -> 'VaultDeadState' via auto_env expire_secret_token
    t_com: 'Open' -> 'Done' via commit
    t_com_exp: 'VaultDeadState' -> self via err commit#'VaultExpired'
  }
  pub port reserve() -> Unit effects [writes(vault_tbl)] atomic none {
    creates_on_ok: [VaultLease]
  }
  pub port commit() -> Unit fails ['VaultExpired'] effects [writes(vault_tbl)] atomic none {
    discharges_on_ok: [VaultLease]
  }
}
",
    )
    .expect("write secret auto_env");
    fs::write(
        ws_ae.path().join(".faro/app/viewer.faro"),
        r#"faro 0.1
namespace App::Viewer
import App::Secret as Secret

assumptions { pub A_ok: "No crash" }
pub component ui deps [Secret::vault] {
  pub port go() -> Unit fails ['VaultExpired'] effects [pure] atomic none
}
flow call_vault: exemplary for ui.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: Secret::vault.reserve()
    s2: Secret::vault.commit() -> ok() ?fail['VaultExpired']
  }
}
"#,
    )
    .expect("write viewer auto_env");
    let cat_ae = Catalog::load(ws_ae.path()).expect("load ae");
    let ae_res = render_catalog(
        &cat_ae,
        &RenderRequest {
            default_ns: Some("App::Viewer".to_owned()),
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render ae");
    let ae_body = html_body(&ae_res.output);
    assert!(
        ae_res.verdict_summary == "VIOLATED",
        "auto_env transition should violate call_vault, got: {}",
        ae_res.verdict_summary
    );
    for leaked in ["SecretVaultFsm", "expire_secret_token", "VaultDeadState"] {
        assert!(
            !ae_body.contains(leaked),
            "private auto_env detail `{leaked}` leaked into --ns App::Viewer CEX"
        );
    }
    assert!(
        ae_body.contains("auto_env &lt;inaccessible&gt;")
            || ae_body.contains("auto_env <inaccessible>"),
        "redacted auto_env step must render `auto_env <inaccessible>`"
    );

    // 3. `diag_in_scope` under `--target` catches `E_CROSS_DATASTORE_FK`, `E_NESTED_OPTION`, and
    //    machine `E_VISIBILITY_VIOLATION` (`comp.Machine`).
    let ws_diag = TempWorkspace::new("neon_r2_diag_scope");
    fs::create_dir_all(ws_diag.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_diag.path().join("faro.toml"),
        "[catalog]\nname = \"neon-r2-diag\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_diag.path().join(".faro/app/secret.faro"),
        "faro 0.1\nnamespace App::Secret\ninternal datastore sdb: relational()\ninternal schema htbl @ sdb (partition: id) { id: Int(0..10) @pk\n st: Enum['A', 'B'] }\n",
    )
    .expect("write secret diag");
    fs::write(
        ws_diag.path().join(".faro/app/main.faro"),
        r"faro 0.1
namespace App::Main
import App::Secret as Secret

internal datastore db_a: relational()
internal datastore db_b: relational()
pub schema users @ db_b (partition: id) {
  id: Int(0..10) @pk
}
pub schema orders @ db_a (partition: id) {
  id: Int(0..10) @pk
  user_id: Id<users> @fk(users.id)
}
pub schema nested_opt @ db_a (partition: id) {
  id: Int(0..10) @pk
  bad: Option<Int(0..10)>?
}
pub component svc {
  pub machine BadMach(partition: id, stored_in: Secret::htbl.st, initial: 'A') {
    t1: 'A' -> 'B' via step
  }
  pub port step() -> Unit effects [pure] atomic none
}
",
    )
    .expect("write main diag");
    let cat_diag = Catalog::load(ws_diag.path()).expect("load diag");
    for (target, expected_code) in [
        ("App::Main::orders", "E_CROSS_DATASTORE_FK"),
        ("App::Main::nested_opt", "E_NESTED_OPTION"),
        ("App::Main::BadMach", "E_VISIBILITY_VIOLATION"),
    ] {
        let r = render_catalog(
            &cat_diag,
            &RenderRequest {
                targets: vec![target.to_owned()],
                prove: false,
                ..RenderRequest::default()
            },
        )
        .expect("render diag target");
        assert!(
            r.verdict_summary.starts_with("STATIC_VIOLATED"),
            "target `{target}` must report STATIC_VIOLATED for {expected_code}, got: {}",
            r.verdict_summary
        );
    }

    // 4. `render_cap` (`200` nodes): flow Mermaid counts `steps + terminals` together, and
    //    obligation lifelines cap at 200 steps and surface `render_cap` in HTML.
    let ws_cap = TempWorkspace::new("neon_r2_render_cap");
    fs::create_dir_all(ws_cap.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_cap.path().join("faro.toml"),
        "[catalog]\nname = \"neon-r2-cap\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    let mut big_src = String::from(
        "faro 0.1\nnamespace App::Cap\nassumptions { pub A_ok: \"ok\" }\ninternal obligation Hold(scope: actor_local)\npub component svc {\n  pub port work() -> Unit fails [",
    );
    for i in 0..30 {
        if i > 0 {
            big_src.push_str(", ");
        }
        let _ = write!(big_src, "'Err{i}'");
    }
    big_src.push_str(
        "] effects [pure] atomic none {\n    creates_on_ok: [Hold]\n  }\n  pub port done() -> Unit effects [pure] atomic none {\n    discharges_on_ok: [Hold]\n  }\n}\nflow cap_flow: exemplary for svc.work {\n  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])\n  steps {\n",
    );
    for i in 0..180 {
        if i < 30 {
            let _ = writeln!(
                big_src,
                "    s{i}: svc.work() on_fail {{ 'Err{i}' => err('Err{i}') }}"
            );
        } else if i < 179 {
            let _ = writeln!(big_src, "    s{i}: svc.done()");
        } else {
            let _ = writeln!(big_src, "    s{i}: svc.done() -> ok()");
        }
    }
    big_src.push_str("  }\n}\nflow life_flow: exemplary for svc.work {\n  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])\n  steps {\n");
    for i in 0..210 {
        if i < 209 {
            let _ = writeln!(big_src, "    l{i}: svc.work()");
        } else {
            let _ = writeln!(big_src, "    l{i}: svc.done() -> ok()");
        }
    }
    big_src.push_str("  }\n}\n");
    fs::write(ws_cap.path().join(".faro/app/cap.faro"), big_src).expect("write cap.faro");

    let cat_cap = Catalog::load(ws_cap.path()).expect("load cap");
    let mmd_cap = render_catalog(
        &cat_cap,
        &RenderRequest {
            format: RenderFormat::Mermaid,
            lens: RenderLens::Flows,
            targets: vec!["App::Cap::cap_flow".to_owned()],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render cap_flow mermaid");
    assert!(
        mmd_cap.truncated
            && mmd_cap
                .truncation_notes
                .iter()
                .any(|n| n.contains("200/211 nodes (render_cap)")),
        "180 steps + 31 terminals must trigger 200/211 render_cap in Mermaid, got: {:?}",
        mmd_cap.truncation_notes
    );

    let html_life = render_catalog(
        &cat_cap,
        &RenderRequest {
            format: RenderFormat::Html,
            lens: RenderLens::Flows,
            targets: vec!["App::Cap::life_flow".to_owned()],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render life_flow html");
    assert!(
        html_life.truncated
            && html_life
                .truncation_notes
                .iter()
                .any(|n| n.contains("obligation lifelines truncated at 200/210 steps (render_cap)")),
        "210-step lifeline SVG must cap at 200 and emit render_cap notice, got: {:?}",
        html_life.truncation_notes
    );
    assert!(
        html_body(&html_life.output)
            .contains("obligation lifelines truncated at 200/210 steps (render_cap)"),
        "lifeline render_cap notice must appear in top HTML Render Cap Notice banner"
    );
}

/// Regression tests for `carbon-r2` findings:
/// 1. `@boundary` visibility redaction (both `default_ns: None` and parent `--ns` hiding `pub(parent)`).
/// 2. Foreign datastore summary, `pub machine` enum-column states, `comp.HiddenFsm` / `#'Tag'`,
///    and foreign `pub flow` `req.*`/`bind`/outcome tags + `spans_external_io` preservation.
/// 3. Viewer-owned CEX self-redaction fix + homonym `state_summary` preservation.
/// 4. `diag_in_scope`: `svc.HiddenMach.hits` isolation + span-scoped `E_NESTED_OPTION` isolation.
/// 5. Flow-card `STATIC_VIOLATED` (`pill-fail`) & `UNKNOWN(e3_skipped_catalog_errors)` verdicts.
/// 6. `WorkbenchSession::render_catalog` non-normative prose freshness with cached `E3`.
#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r2_regressions_boundary_diag_scope_cex_flow_verdict_and_prose_cache() {
    // 1. `@boundary` hides both `internal` and `pub(parent)` items/attrs even with `default_ns: None`
    //    or `default_ns: Some("App::Parent")`.
    let ws_b = TempWorkspace::new("carbon_r2_boundary");
    fs::create_dir_all(ws_b.path().join(".faro/app/parent")).expect("mkdir");
    fs::write(
        ws_b.path().join("faro.toml"),
        "[catalog]\nname = \"c2-boundary\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_b.path().join(".faro/app/parent/child.faro"),
        r#"faro 0.1
namespace App::Parent::Child

assumptions {
  internal A_int_only: "Internal child assumption"
  pub(parent) A_parent_only: "Parent-scoped assumption"
  pub A_public_ok: "Public assumption"
}
internal datastore int_db: relational(isolation: snapshot(assumes: A_int_only))
pub(parent) datastore parent_db: relational()
pub datastore pub_db: relational(isolation: snapshot(assumes: A_int_only))
internal schema int_tbl @ int_db (partition: id) {
  id: Int(0..10) @pk
  st: Enum['A', 'B', 'SecretEnumOnly']
}
pub(parent) schema parent_tbl @ parent_db (partition: id) {
  id: Int(0..10) @pk
}
pub schema pub_tbl @ pub_db (partition: id) {
  id: Int(0..10) @pk
}
pub component api modifies [pub_tbl, int_tbl] {
  internal machine IntMach(partition: id, stored_in: int_tbl.st, initial: 'A') {
    ghost counter secret_ctr: Int(0..3) = 0
    t1: 'A' -> 'B' via int_port delta(secret_ctr: +1)
  }
  pub machine PubMach(partition: id, stored_in: int_tbl.st, initial: 'A') {
    t1: 'A' -> 'B' via pub_port
  }
  internal port int_port() -> Unit fails ['IntFailTag'] effects [external(int_ext)] atomic db_txn(int_db)
  pub(parent) port parent_port() -> Unit effects [pure] atomic db_txn(parent_db)
  pub port pub_port() -> Unit effects [pure] atomic db_txn(pub_db) {
    requires: api.IntMach.secret_ctr >= 0 && int_port#'IntFailTag' == int_port#'IntFailTag'
  }
}
internal component int_ext { internal port p() -> Unit effects [pure] atomic none }
"#,
    )
    .expect("write child.faro");
    fs::write(
        ws_b.path().join(".faro/app/parent.faro"),
        r"faro 0.1
namespace App::Parent
import App::Parent::Child as Child

pub component parent_ui deps [Child::api] {
  pub port run() -> Unit effects [pure] atomic none
}
",
    )
    .expect("write parent.faro");

    let cat_b = Catalog::load(ws_b.path()).expect("load boundary cat");
    assert!(
        cat_b.diagnostics.is_empty(),
        "cat_b syntax errors: {:?}",
        cat_b.diagnostics
    );
    for default_ns in [None, Some("App::Parent".to_owned())] {
        let res = render_catalog(
            &cat_b,
            &RenderRequest {
                targets: vec!["App::Parent::Child@boundary".to_owned()],
                default_ns: default_ns.clone(),
                prove: false,
                ..RenderRequest::default()
            },
        )
        .expect("render @boundary");
        let body = html_body(&res.output);
        for leaked in [
            "A_int_only",
            "A_parent_only",
            "int_db",
            "parent_db",
            "int_tbl",
            "parent_tbl",
            "IntMach",
            "int_port",
            "parent_port",
            "secret_ctr",
            "IntFailTag",
            "SecretEnumOnly",
            "int_ext",
        ] {
            assert!(
                !body.contains(leaked),
                "@boundary (default_ns={default_ns:?}) leaked `{leaked}`"
            );
        }
        assert!(
            body.contains("pub_port") && body.contains("PubMach"),
            "@boundary must preserve truly `pub` items"
        );
    }

    // 2. Foreign `pub flow` redacts `req.*` (when entry port is `internal`), step `bind` vars,
    //    and `!callee_visible` outcome tags while preserving `spans_external_io` hazard stripes;
    //    plus `svc.HiddenMach.hits` `W_UNKNOWN_VERDICT` must not taint `--ns App::Viewer`.
    let ws_f = TempWorkspace::new("carbon_r2_foreign_flow_and_diag");
    fs::create_dir_all(ws_f.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_f.path().join("faro.toml"),
        "[catalog]\nname = \"c2-flow\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_f.path().join(".faro/app/secret.faro"),
        r#"faro 0.1
namespace App::Secret

assumptions { pub A_sec: "No crash" }
pub lock pub_lk(partition: id, reentrant: false, rank: 1)
pub component svc {
  internal machine HiddenMach(partition: id, initial: 'A') {
    ghost counter hits: Int(0..1000000) = 0
    t_big: 'A' -> 'A' via int_ext_call delta(hits: +500)
  }
  internal port int_entry(secret_param: Int(0..10)) -> Unit effects [pure] atomic none
  internal port int_ext_call() -> Int(0..10) fails ['SecretOnlyFail'] effects [external(vendor)] atomic none
}
pub flow pub_hazard_flow: exemplary for svc.int_entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_sec), assumes: [A_sec])
  hold_locks pub_lk from s1 to s1
  steps {
    s1: secret_row = svc.int_ext_call() -> when req.secret_param > 0 && secret_row > 0 => ok(secret_row) | else => ok() ?fail['SecretOnlyFail']
  }
}
"#,
    )
    .expect("write secret flow");
    fs::write(
        ws_f.path().join(".faro/app/viewer.faro"),
        r"faro 0.1
namespace App::Viewer
import App::Secret as Secret

pub component ui deps [Secret::svc] {
  pub port run() -> Unit effects [pure] atomic none
}
",
    )
    .expect("write viewer flow");
    let cat_f = Catalog::load(ws_f.path()).expect("load cat_f");
    let viewer_only = render_catalog(
        &cat_f,
        &RenderRequest {
            default_ns: Some("App::Viewer".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render App::Viewer");
    assert!(
        viewer_only.verdict_summary.starts_with("STATIC_CHECK_ONLY"),
        "foreign internal machine W_UNKNOWN_VERDICT must not taint App::Viewer, got: {}",
        viewer_only.verdict_summary
    );

    let foreign_flow_res = render_catalog(
        &cat_f,
        &RenderRequest {
            targets: vec!["App::Secret::pub_hazard_flow".to_owned()],
            default_ns: Some("App::Viewer".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render foreign pub_hazard_flow");
    let ff_body = html_body(&foreign_flow_res.output);
    for leaked in [
        "int_entry",
        "secret_param",
        "secret_row",
        "SecretOnlyFail",
        "int_ext_call",
    ] {
        assert!(
            !ff_body.contains(leaked),
            "foreign pub flow leaked `{leaked}` into --ns App::Viewer"
        );
    }
    assert!(
        ff_body.contains("HAZARD: lock held across external()"),
        "spans_external_io hazard stripe must still fire on an `<internal>` external callee"
    );

    // 3. Viewer-owned CEX preserves viewer's own step/machine names (not corrupted to `<inaccessible>`)
    //    even when another namespace declares an `internal machine` with the same short name.
    let ws_cex = TempWorkspace::new("carbon_r2_viewer_cex");
    fs::create_dir_all(ws_cex.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_cex.path().join("faro.toml"),
        "[catalog]\nname = \"c2-cex\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_cex.path().join(".faro/app/other.faro"),
        r"faro 0.1
namespace App::Other
internal component c {
  internal machine OrderFsm(partition: id, initial: 'Init') {
    t1: 'Init' -> 'Done' via p
  }
  internal port p() -> Unit effects [pure] atomic none
}
",
    )
    .expect("write other");
    fs::write(
        ws_cex.path().join(".faro/app/viewer.faro"),
        r#"faro 0.1
namespace App::Viewer
assumptions { pub A_ok: "No crash" }
internal obligation OwnObl(scope: actor_local)
pub component svc {
  pub machine OrderFsm(partition: id, initial: 'Pending') {
    t_go: 'Pending' -> 'Active' via start
  }
  pub port start() -> Unit effects [pure] atomic none {
    creates_on_ok: [OwnObl]
  }
}
flow own_flow: exemplary for svc.start {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    step_begin: svc.start() -> ok()
  }
}
"#,
    )
    .expect("write viewer cex");
    let cat_cex = Catalog::load(ws_cex.path()).expect("load cex");
    let cex_res = render_catalog(
        &cat_cex,
        &RenderRequest {
            default_ns: Some("App::Viewer".to_owned()),
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render viewer cex");
    let cex_body = html_body(&cex_res.output);
    let cex_json_snippet = cex_body
        .split("id=\"faro-cex-data\">")
        .nth(1)
        .and_then(|s| s.split("</script>").next())
        .unwrap_or("");
    assert!(
        cex_body.contains("OrderFsm=")
            && cex_body.contains("Active")
            && cex_body.contains("step_begin")
            && !cex_json_snippet.contains("<inaccessible>"),
        "viewer-owned CEX must preserve viewer's own OrderFsm state and step name; cex_json={cex_json_snippet}"
    );

    // 4. Span-scoped `diag_in_scope`: `E_NESTED_OPTION` on `broken_schema` does NOT taint
    //    `--target App::Main::clean_schema`.
    let ws_sp = TempWorkspace::new("carbon_r2_span_isolation");
    fs::create_dir_all(ws_sp.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_sp.path().join("faro.toml"),
        "[catalog]\nname = \"c2-span\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_sp.path().join(".faro/app/main.faro"),
        r"faro 0.1
namespace App::Main
internal datastore db: relational()
pub schema clean_schema @ db (partition: id) {
  id: Int(0..10) @pk
}
pub schema broken_schema @ db (partition: id) {
  id: Int(0..10) @pk
  bad: Option<Int(0..10)>?
}
",
    )
    .expect("write main span");
    let cat_sp = Catalog::load(ws_sp.path()).expect("load span cat");
    let clean_res = render_catalog(
        &cat_sp,
        &RenderRequest {
            targets: vec!["App::Main::clean_schema".to_owned()],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render clean_schema");
    assert!(
        clean_res.verdict_summary.starts_with("STATIC_CHECK_ONLY"),
        "E_NESTED_OPTION on unrelated broken_schema must not taint clean_schema, got: {}",
        clean_res.verdict_summary
    );

    // 5. Flow-card verdict shows `STATIC_VIOLATED` (`pill-fail`) on a statically broken flow
    //    and `UNKNOWN(e3_skipped_catalog_errors)` on an unaffected flow when E3 is short-circuited.
    let ws_fv = TempWorkspace::new("carbon_r2_flow_verdicts");
    fs::create_dir_all(ws_fv.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_fv.path().join("faro.toml"),
        "[catalog]\nname = \"c2-fv\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_fv.path().join(".faro/app/fv.faro"),
        r#"faro 0.1
namespace App::Fv
assumptions { pub A_ok: "No crash" }
internal lock lk(partition: id, reentrant: false, rank: 1)
pub component svc {
  pub port ext_p() -> Unit effects [external(ext_api)] atomic none
  pub port pure_p() -> Unit effects [pure] atomic none
}
flow bad_lock_flow: exemplary for svc.ext_p {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  hold_locks lk from s1 to s1
  steps { s1: svc.ext_p() -> ok() }
}
flow clean_flow: exemplary for svc.pure_p {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.pure_p() -> ok() }
}
"#,
    )
    .expect("write fv.faro");
    let cat_fv = Catalog::load(ws_fv.path()).expect("load fv");
    let fv_html = render_catalog(
        &cat_fv,
        &RenderRequest {
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render fv");
    let flow_verdict_body = html_body(&fv_html.output);
    assert!(
        flow_verdict_body.contains("class=\"pill pill-fail\">STATIC_VIOLATED</span>"),
        "statically broken flow card must display pill-fail STATIC_VIOLATED"
    );
    assert!(
        flow_verdict_body.contains("UNKNOWN(e3_skipped_catalog_errors)"),
        "unaffected flow card when E3 is skipped must display UNKNOWN(e3_skipped_catalog_errors)"
    );

    // 6. `WorkbenchSession::render_catalog` (`prove: true`) reflects updated non-normative prose
    //    immediately after a disk edit while keeping cached `E3` fast.
    let ws_prose = copy_acme_workspace("carbon_r2_prose_cache");
    let mut sess = WorkbenchSession::new(Catalog::load(ws_prose.path()).expect("load prose ws"));
    let first = sess
        .render_catalog(&RenderRequest {
            targets: vec!["App::Commerce::Checkout::orders".to_owned()],
            prove: true,
            ..RenderRequest::default()
        })
        .expect("first session render");
    assert!(
        html_body(&first.output).contains("Authoritative order ledger"),
        "baseline description should appear"
    );
    let ck_path = ws_prose.path().join(".faro/app/commerce/checkout.faro");
    let ck_src = fs::read_to_string(&ck_path).expect("read ck");
    let updated_desc = "Updated fresh prose description for carbon-r2 cache test";
    fs::write(
        &ck_path,
        ck_src.replace(
            "Authoritative order ledger linking opaque customer ID, stock hold, and amount.",
            updated_desc,
        ),
    )
    .expect("update description on disk");
    let second = sess
        .render_catalog(&RenderRequest {
            targets: vec!["App::Commerce::Checkout::orders".to_owned()],
            prove: true,
            ..RenderRequest::default()
        })
        .expect("second session render");
    assert!(
        html_body(&second.output).contains(updated_desc),
        "WorkbenchSession::render_catalog must reflect updated non-normative prose immediately"
    );

    // 7. `carbon-r2` delta regressions:
    //    (a) Port `E_NESTED_OPTION` attribution (alphabetically-first hidden port must not hide
    //        public port errors, and clean public port must not inherit hidden port errors);
    //    (b) `@boundary` radius-1 neighbor redacts neighbor's internal wired assumptions & db attrs;
    //    (c) Foreign/boundary `pub flow` CEX strips bare fail tags on `<inaccessible>` ports;
    //    (d) Common field/attr names (`id`, `status`, `snapshot`) are not corrupted by homonym
    //        internal ports in `def_ns`.
    let ws_d = TempWorkspace::new("carbon_r2_delta_fixes");
    fs::create_dir_all(ws_d.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_d.path().join("faro.toml"),
        "[catalog]\nname = \"c2-delta\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_d.path().join(".faro/app/neighbor.faro"),
        r#"faro 0.1
namespace App::Neighbor

assumptions {
  internal A_neighbor_secret: "Secret neighbor assumption"
}
pub datastore nb_db: kv(iso: snapshot, assumes: [A_neighbor_secret])
internal component worker {
  internal port id() -> Unit effects [pure] atomic none
  internal port status() -> Unit effects [pure] atomic none
  internal port snapshot() -> Unit effects [pure] atomic none
}
pub component nb_api {
  internal port hidden_helper() -> Unit effects [pure] atomic none
  pub port pub_op(id: Int(0..10)) -> { status: Int(0..5) }
    effects [pure]
    atomic db_txn(nb_db)
    idempotent(key: [id])
  {
    assumes: [A_neighbor_secret]
  }
}
"#,
    )
    .expect("write neighbor.faro");
    fs::write(
        ws_d.path().join(".faro/app/target.faro"),
        r#"faro 0.1
namespace App::Target
import App::Neighbor as Nb

assumptions { pub A_ok: "No crash" }
internal obligation TgtObl(scope: actor_local)
pub component svc deps [Nb::nb_api] {
  internal port a_hidden() -> Unit effects [pure] atomic none
  pub port z_bad_port(x: Option<Int(0..10)>?) -> Unit effects [pure] atomic none
  pub port clean_pub() -> Unit effects [pure] atomic none
  internal port z_hidden_bad(x: Option<Int(0..10)>?) -> Unit effects [pure] atomic none
}
pub component cex_svc {
  internal port int_fail() -> Unit fails ['SecretBareTag'] effects [pure] atomic none {
    creates_on_fail: { 'SecretBareTag' => [TgtObl] }
  }
  pub port entry() -> Unit fails ['SecretBareTag'] effects [pure] atomic none
}
pub flow nb_caller: exemplary for svc.clean_pub {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: Nb::nb_api.pub_op(id: req.id) -> ok()
  }
}
pub flow leak_fail_flow: exemplary for cex_svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: cex_svc.int_fail() -> ok() ?fail['SecretBareTag']
  }
}
"#,
    )
    .expect("write target.faro");

    let cat_d = Catalog::load(ws_d.path()).expect("load delta cat");
    assert!(cat_d.diagnostics.is_empty(), "{:?}", cat_d.diagnostics);

    // (a) `z_bad_port`'s `E_NESTED_OPTION` is NOT dropped onto `a_hidden`!
    let z_bad = render_catalog(
        &cat_d,
        &RenderRequest {
            targets: vec!["App::Target::svc.z_bad_port".to_owned()],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render z_bad_port");
    assert!(
        z_bad.verdict_summary.starts_with("STATIC_VIOLATED"),
        "z_bad_port E_NESTED_OPTION must not be misattributed to a_hidden, got: {}",
        z_bad.verdict_summary
    );

    // (a2) `clean_pub` does NOT inherit `z_hidden_bad`'s `E_NESTED_OPTION`!
    let clean_p = render_catalog(
        &cat_d,
        &RenderRequest {
            targets: vec!["App::Target::svc.clean_pub".to_owned()],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render clean_pub");
    assert!(
        clean_p.verdict_summary.starts_with("STATIC_CHECK_ONLY"),
        "clean_pub must not inherit sibling z_hidden_bad error, got: {}",
        clean_p.verdict_summary
    );

    // (b) & (d) `@boundary` on `App::Target` reaching `App::Neighbor::nb_api.pub_op`:
    //     redacts `A_neighbor_secret` and `hidden_helper`, while preserving `status`, `id`, `snapshot`.
    let bnd_nb = render_catalog(
        &cat_d,
        &RenderRequest {
            targets: vec!["App::Target::nb_caller@boundary".to_owned()],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render nb_caller@boundary");
    let bnd_body = html_body(&bnd_nb.output);
    for leaked in ["A_neighbor_secret", "hidden_helper"] {
        assert!(
            !bnd_body.contains(leaked),
            "@boundary radius-1 neighbor leaked `{leaked}`"
        );
    }
    for kept in ["status", "snapshot", "key: [id]"] {
        assert!(
            bnd_body.contains(kept),
            "homonym internal port must not corrupt public `{kept}`"
        );
    }

    // (c) `@boundary` CEX on a clean catalog strips bare fail tag on `<inaccessible>` port.
    let ws_cex2 = TempWorkspace::new("carbon_r2_delta_cex_bare_tag");
    fs::create_dir_all(ws_cex2.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_cex2.path().join("faro.toml"),
        "[catalog]\nname = \"c2-bare\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_cex2.path().join(".faro/app/sec.faro"),
        r#"faro 0.1
namespace App::Sec
assumptions { pub A_ok: "No crash" }
internal obligation SecObl(scope: actor_local)
pub component cex_svc {
  internal port int_fail() -> Unit fails ['SecretBareTag'] effects [pure] atomic none {
    creates_on_fail: { 'SecretBareTag' => [SecObl] }
  }
  pub port entry() -> Unit fails ['SecretBareTag'] effects [pure] atomic none
}
pub flow leak_fail_flow: exemplary for cex_svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: cex_svc.int_fail() -> ok() ?fail['SecretBareTag']
  }
}
"#,
    )
    .expect("write sec.faro");
    let cat_cex2 = Catalog::load(ws_cex2.path()).expect("load cex2");
    let bnd_cex = render_catalog(
        &cat_cex2,
        &RenderRequest {
            targets: vec!["App::Sec::leak_fail_flow@boundary".to_owned()],
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render leak_fail_flow@boundary");
    let bnd_cex_json = html_body(&bnd_cex.output)
        .split("id=\"faro-cex-data\">")
        .nth(1)
        .and_then(|s| s.split("</script>").next())
        .unwrap_or("");
    assert!(
        bnd_cex_json.contains(r"\u003cinaccessible\u003e -\u003e fail \u003cinaccessible\u003e")
            && !bnd_cex_json.contains("SecretBareTag"),
        "boundary CEX must strip bare fail tag on `<inaccessible>` port; got: {bnd_cex_json}"
    );
}

/// Regression tests for `neon-r3` findings:
/// 1. Scoped `--target` assumption ledger preserves dotted sites (`flow:*.crash_model`,
///    `datastore:*.commit_outcome`, `port:*.idempotent`, `machine:*.*`).
/// 2. Mixed `--target <full> --target <foreign>@boundary` (no `--ns`) redacts `@boundary`
///    internal machine `state_summary` in CEX JSON without hiding the full target's own internals.
/// 3. Foreign `pub flow` with `internal` entry port calling a `pub` callee redacts entry-port
///    outcome tags (`err(...)`, `env(...)`, `?fail`, `?env`).
/// 4. `diag_targets_flow` honors AST span ownership and never taints a sibling flow mentioned in
///    another declaration's diagnostic.
/// 5. Foreign `pub machine` `ghost counter` redacts `internal type` alias names.
#[test]
#[allow(clippy::too_many_lines)]
fn neon_r3_regressions_dotted_sites_mixed_boundary_cex_entry_tags_and_ghost_ty() {
    // 1. Scoped `--target App::Commerce::Checkout::checkout_flow` (no `--ns`) keeps load-bearing
    //    dotted assumption sites while excluding unrelated `Pipeline` assumptions.
    let acme = Catalog::load(&repo_root().join("examples/acme-platform")).expect("load acme");
    let scoped = render_catalog(
        &acme,
        &RenderRequest {
            targets: vec!["App::Commerce::Checkout::checkout_flow".to_owned()],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render scoped checkout_flow");
    let scoped_body = html_body(&scoped.output);
    for expected in [
        "App::Commerce::Checkout::A_no_process_crash",
        "App::Commerce::Checkout::A_commit_outcome_known",
        "App::Commerce::Checkout::A_atomic_txn",
        "App::Commerce::Checkout::A_idempotent_psp",
        "App::Commerce::Checkout::A_hold_ttl_exceeds_checkout_sla",
    ] {
        assert!(
            scoped_body.contains(expected),
            "scoped --target checkout_flow must include dotted assumption `{expected}`"
        );
    }
    assert!(
        !scoped_body.contains("App::Pipeline::Events::A_broker_durable"),
        "unrelated Pipeline assumption must remain excluded"
    );

    // 2. Mixed `--target App::Viewer::viewer_flow --target App::Secret@boundary` (no `--ns`)
    //    redacts `SecretVaultFsm` from CEX `state_summary` while preserving `ViewerOwnFsm`.
    let ws_mix = TempWorkspace::new("neon_r3_mixed_boundary_cex");
    fs::create_dir_all(ws_mix.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_mix.path().join("faro.toml"),
        "[catalog]\nname = \"n3-mix\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_mix.path().join(".faro/app/secret.faro"),
        r"faro 0.1
namespace App::Secret
pub component vault {
  internal machine SecretVaultFsm(partition: id, initial: 'Open') {
    t_go: 'Open' -> 'Used' via debit
  }
  pub port debit() -> Unit effects [pure] atomic none
}
",
    )
    .expect("write secret mix");
    fs::write(
        ws_mix.path().join(".faro/app/viewer.faro"),
        r#"faro 0.1
namespace App::Viewer
import App::Secret as Secret
assumptions { pub A_ok: "No crash" }
internal obligation ViewerObl(scope: actor_local)
pub component ui deps [Secret::vault] {
  internal machine ViewerOwnFsm(partition: id, initial: 'Idle') {
    t_run: 'Idle' -> 'Running' via start
  }
  pub port start() -> Unit effects [pure] atomic none {
    creates_on_ok: [ViewerObl]
  }
}
flow viewer_flow: exemplary for ui.start {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: ui.start()
    s2: Secret::vault.debit() -> ok()
  }
}
"#,
    )
    .expect("write viewer mix");
    let cat_mix = Catalog::load(ws_mix.path()).expect("load mix");
    let mix_res = render_catalog(
        &cat_mix,
        &RenderRequest {
            targets: vec![
                "App::Viewer::viewer_flow".to_owned(),
                "App::Secret@boundary".to_owned(),
            ],
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render mixed target + boundary");
    let mix_cex = html_body(&mix_res.output)
        .split("id=\"faro-cex-data\">")
        .nth(1)
        .and_then(|s| s.split("</script>").next())
        .unwrap_or("");
    assert!(
        !mix_cex.contains("SecretVaultFsm") && mix_cex.contains("ViewerOwnFsm"),
        "mixed full+@boundary CEX must redact SecretVaultFsm while keeping ViewerOwnFsm; got: {mix_cex}"
    );

    // 3 & 5. Foreign `pub flow` with `internal` entry port calling a `pub` callee redacts
    //        entry-port outcome tags, and foreign `pub machine` redacts `internal type` on ghost counter.
    let ws_ep = TempWorkspace::new("neon_r3_entry_tags_and_ghost_ty");
    fs::create_dir_all(ws_ep.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_ep.path().join("faro.toml"),
        "[catalog]\nname = \"n3-ep\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_ep.path().join(".faro/app/secret.faro"),
        r#"faro 0.1
namespace App::Secret
assumptions { pub A_sec: "No crash" }
internal type SecretCounterTy = Int(0..10)
pub component api {
  pub machine PubCounterFsm(partition: id, initial: 'A') {
    ghost counter cnt: SecretCounterTy = 0
    t1: 'A' -> 'A' via pub_callee delta(cnt: +1)
  }
  internal port int_entry() -> Unit fails ['SecretEntryOnlyErr', 'SecretPropErr'] env ['SecretPropEnv'] effects [pure] atomic none
  pub port pub_callee() -> Unit fails ['SecretPropErr'] env ['SecretPropEnv'] effects [pure] atomic none
}
pub flow pub_wrapper: exemplary for api.int_entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_sec), assumes: [A_sec])
  steps {
    s1: api.pub_callee() -> err('SecretEntryOnlyErr') ?fail['SecretPropErr'] ?env['SecretPropEnv']
  }
}
"#,
    )
    .expect("write secret ep");
    fs::write(
        ws_ep.path().join(".faro/app/viewer.faro"),
        "faro 0.1\nnamespace App::Viewer\nimport App::Secret as Secret\npub component ui deps [Secret::api] { pub port go() -> Unit effects [pure] atomic none }\n",
    )
    .expect("write viewer ep");
    let cat_ep = Catalog::load(ws_ep.path()).expect("load ep");
    let ep_res = render_catalog(
        &cat_ep,
        &RenderRequest {
            lens: RenderLens::Flows,
            targets: vec![
                "App::Secret::pub_wrapper".to_owned(),
                "App::Secret::PubCounterFsm".to_owned(),
            ],
            default_ns: Some("App::Viewer".to_owned()),
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render ep targets");
    let ep_body = html_body(&ep_res.output);
    for leaked in [
        "SecretEntryOnlyErr",
        "SecretPropErr",
        "SecretPropEnv",
        "SecretCounterTy",
    ] {
        assert!(
            !ep_body.contains(leaked),
            "foreign pub flow/machine leaked `{leaked}` into --ns App::Viewer"
        );
    }

    // 4. `diag_targets_flow` honors AST span ownership: error inside `flow_a` mentioning
    //    healthy `flow_b` does NOT mark `flow_b` as `STATIC_VIOLATED`.
    let ws_fl = TempWorkspace::new("neon_r3_flow_span_owner");
    fs::create_dir_all(ws_fl.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_fl.path().join("faro.toml"),
        "[catalog]\nname = \"n3-fl\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_fl.path().join(".faro/app/main.faro"),
        r#"faro 0.1
namespace App::Main
assumptions { pub A_ok: "No crash" }
pub component svc {
  pub port ok_p() -> Unit effects [pure] atomic none
  pub port bad_p() -> Unit fails ['UnhandledErr'] effects [pure] atomic none
}
flow flow_b: exemplary for svc.ok_p {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.ok_p() -> ok() }
}
flow flow_a: exemplary for svc.ok_p {
  concurrency(partition_key: id, max_actors: 1, conflicts: [flow_b], crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.bad_p() -> ok() }
}
"#,
    )
    .expect("write main fl");
    let cat_fl = Catalog::load(ws_fl.path()).expect("load fl");
    let fl_res = render_catalog(
        &cat_fl,
        &RenderRequest {
            targets: vec!["App::Main::flow_b".to_owned()],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render flow_b");
    assert!(
        !html_body(&fl_res.output).contains("STATIC_VIOLATED"),
        "healthy flow_b must not be marked STATIC_VIOLATED by error inside flow_a"
    );
}

/// Regression tests for `carbon-r3` findings:
/// 1. Mixed `--target <full> --target <foreign>@boundary` redacts `@boundary` callee locks &
///    obligation lifelines, and `--ns App::Parent` + `@boundary` hides `pub(parent)` symbols.
/// 2. Cross-namespace `--ns` redacts `Pick<secret, [cols]>`, `secret[cols]`, `in.*` on hidden
///    `on invoke` invariants, and `TransitionKind::Env` branches on hidden `via` ports.
/// 3. `WorkbenchSession::render_catalog` keeps cached diagnostic spans aligned with pre-edit AST
///    spans after large non-normative prose insertions while serving fresh descriptions.
#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r3_regressions_boundary_locks_pick_cols_env_branches_and_shifted_spans() {
    // 1. Mixed `--target App::Viewer::viewer_flow --target App::Secret@boundary` hides `Secret`'s
    //    `internal lock` and `internal obligation` lifeline; and `--ns App::Parent` +
    //    `--target App::Parent::Child@boundary` hides `Child`'s `pub(parent)` items.
    let ws_m = TempWorkspace::new("carbon_r3_mixed_boundary_locks");
    fs::create_dir_all(ws_m.path().join(".faro/app/parent")).expect("mkdir");
    fs::write(
        ws_m.path().join("faro.toml"),
        "[catalog]\nname = \"c3-mix\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_m.path().join(".faro/app/parent/child.faro"),
        r"faro 0.1
namespace App::Parent::Child
internal lock secret_lock(partition: id, reentrant: false, rank: 1)
internal obligation SecretObl(scope: actor_local)
pub(parent) component parent_only_comp {
  pub(parent) port pp() -> Unit effects [pure] atomic none
}
pub component vault {
  pub port debit() -> Unit effects [acquires(secret_lock)] atomic none {
    creates_on_ok: [SecretObl]
    discharges_on_ok: [SecretObl]
  }
}
",
    )
    .expect("write child");
    fs::write(
        ws_m.path().join(".faro/app/parent.faro"),
        r#"faro 0.1
namespace App::Parent
import App::Parent::Child as Child
assumptions { pub A_ok: "No crash" }
pub component caller deps [Child::vault, Child::parent_only_comp] {
  pub port go() -> Unit effects [pure] atomic none {
    requires: Child::parent_only_comp.pp == Child::parent_only_comp.pp
  }
}
flow caller_flow: exemplary for caller.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: Child::vault.debit() -> ok()
  }
}
"#,
    )
    .expect("write parent");
    let cat_m = Catalog::load(ws_m.path()).expect("load mix");
    assert!(cat_m.diagnostics.is_empty(), "{:?}", cat_m.diagnostics);
    let mix_flow = render_catalog(
        &cat_m,
        &RenderRequest {
            targets: vec![
                "App::Parent::caller_flow".to_owned(),
                "App::Parent::Child@boundary".to_owned(),
            ],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render mixed flow + boundary");
    let mix_body = html_body(&mix_flow.output);
    for leaked in ["secret_lock", "SecretObl", "parent_only_comp"] {
        assert!(
            !mix_body.contains(leaked),
            "mixed full+@boundary leaked `{leaked}`"
        );
    }

    let ns_plus_bnd = render_catalog(
        &cat_m,
        &RenderRequest {
            default_ns: Some("App::Parent".to_owned()),
            targets: vec![
                "App::Parent::caller.go".to_owned(),
                "App::Parent::Child@boundary".to_owned(),
            ],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render --ns + @boundary");
    assert!(
        !html_body(&ns_plus_bnd.output).contains("parent_only_comp"),
        "--ns App::Parent + Child@boundary must still hide Child's pub(parent) symbols"
    );

    // 2. `Pick<secret, [cols]>`, `secret[cols]`, `in.*` on hidden `on invoke` invariant, and
    //    `TransitionKind::Env` branches on hidden `via` ports.
    let ws_p = TempWorkspace::new("carbon_r3_pick_inv_env");
    fs::create_dir_all(ws_p.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_p.path().join("faro.toml"),
        "[catalog]\nname = \"c3-pick\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_p.path().join(".faro/app/secret.faro"),
        r"faro 0.1
namespace App::Secret
internal datastore db: relational()
internal schema secret_schema @ db (partition: id) {
  id: Int(0..10) @pk
  secret_ssn: Text(1..16, bytes)
  secret_salary: Int(0..1000)
}
pub component api {
  pub machine PubEnvFsm(partition: id, initial: 'Idle') {
    t_env: 'Idle' ~> [SecretEnvBranch] via env hidden_port
  }
  internal port hidden_port(secret_arg: Int(0..10)) -> Unit effects [pure] atomic none
  pub port fetch(
    a: Pick<secret_schema, [secret_ssn, secret_salary]>
  ) -> secret_schema[secret_ssn, secret_salary]
    effects [pure]
    atomic none
}
pub invariant pub_hidden_inv by [api] on invoke api.hidden_port:
  in.secret_arg >= 0
",
    )
    .expect("write secret pick");
    fs::write(
        ws_p.path().join(".faro/app/viewer.faro"),
        "faro 0.1\nnamespace App::Viewer\nimport App::Secret as Secret\npub component ui deps [Secret::api] { pub port run() -> Unit effects [pure] atomic none }\n",
    )
    .expect("write viewer pick");
    let cat_p = Catalog::load(ws_p.path()).expect("load pick");
    let pick_res = render_catalog(
        &cat_p,
        &RenderRequest {
            default_ns: Some("App::Viewer".to_owned()),
            targets: vec![
                "App::Secret::api.fetch".to_owned(),
                "App::Secret::pub_hidden_inv".to_owned(),
                "App::Secret::PubEnvFsm".to_owned(),
            ],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render pick targets");
    let pick_body = html_body(&pick_res.output);
    for leaked in [
        "secret_schema",
        "secret_ssn",
        "secret_salary",
        "secret_arg",
        "SecretEnvBranch",
        "hidden_port",
    ] {
        assert!(
            !pick_body.contains(leaked),
            "cross-ns render leaked `{leaked}`"
        );
    }

    // 3. `WorkbenchSession::render_catalog` keeps cached diagnostic spans aligned after a large
    //    non-normative prose edit shifts byte offsets in `fresh_expanded`.
    let ws_sh = TempWorkspace::new("carbon_r3_shifted_spans");
    fs::create_dir_all(ws_sh.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_sh.path().join("faro.toml"),
        "[catalog]\nname = \"c3-shift\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    let main_path = ws_sh.path().join(".faro/app/main.faro");
    fs::write(
        &main_path,
        r#"faro 0.1
namespace App::Main
internal datastore db: relational()
pub schema broken_first @ db (partition: id) {
  description "Short desc"
  id: Int(0..10) @pk
  bad: Option<Int(0..10)>?
}
pub schema clean_second @ db (partition: id) {
  description "Clean target"
  id: Int(0..10) @pk
}
"#,
    )
    .expect("write main shift");
    let mut sess = WorkbenchSession::new(Catalog::load(ws_sh.path()).expect("load shift"));
    let _ = sess
        .render_catalog(&RenderRequest {
            targets: vec!["App::Main::clean_second".to_owned()],
            prove: true,
            ..RenderRequest::default()
        })
        .expect("prime cached proof");
    // Insert a long non-normative description on `broken_first` (same `semantic_digest`, shifted
    // byte offsets for `clean_second`!) and update `clean_second`'s description too.
    let long_pad = "x".repeat(400);
    fs::write(
        &main_path,
        format!(
            r#"faro 0.1
namespace App::Main
internal datastore db: relational()
pub schema broken_first @ db (partition: id) {{
  description "{long_pad}"
  id: Int(0..10) @pk
  bad: Option<Int(0..10)>?
}}
pub schema clean_second @ db (partition: id) {{
  description "Fresh updated clean description"
  id: Int(0..10) @pk
}}
"#
        ),
    )
    .expect("shift spans on disk");
    let shifted = sess
        .render_catalog(&RenderRequest {
            targets: vec!["App::Main::clean_second".to_owned()],
            prove: true,
            ..RenderRequest::default()
        })
        .expect("render shifted clean_second");
    let sh_body = html_body(&shifted.output);
    assert!(
        sh_body.contains("Fresh updated clean description")
            && shifted.verdict_summary != "VIOLATED",
        "shifted non-normative edit must serve fresh prose and never misattribute broken_first's error onto clean_second; verdict={}",
        shifted.verdict_summary
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r4_regressions_boundary_cex_trusted_contracts_and_full_flow_binds() {
    // 1. Mixed full + `@boundary` where `App::A` uses `import App::B` (not `use App::B::...`):
    //    E3 CEX emits unqualified `b_svc.parent_port -> fail SecretTag`, `` `parent_inv` ``,
    //    `` `parent_obl` ``, and `` `parent_lock` ``; none may leak into HTML/JSON/`<noscript>`,
    //    while `App::A`'s own visible step bind (`my_res`, `my_res.ok_flag`) must NOT be redacted.
    let ws_cex = TempWorkspace::new("neon_r4_boundary_cex_and_binds");
    fs::create_dir_all(ws_cex.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_cex.path().join("faro.toml"),
        "[catalog]\nname = \"n4-cex\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_cex.path().join(".faro/app/b.faro"),
        r"faro 0.1
namespace App::B
pub(parent) lock parent_lock(partition: id, reentrant: false, rank: 1)
pub(parent) obligation parent_obl(scope: actor_local)
pub component b_svc {
  pub(parent) port parent_port(x: Int(0..10)) -> Unit
    fails ['SecretTag']
    effects [acquires(parent_lock)]
    atomic none {
      creates_on_ok: [parent_obl]
    }
}
pub(parent) invariant parent_inv by [b_svc] on invoke b_svc.parent_port:
  in.x >= 0
",
    )
    .expect("write b.faro");
    fs::write(
        ws_cex.path().join(".faro/app/a.faro"),
        r#"faro 0.1
namespace App::A
import App::B as B
assumptions { pub A_ok: "No crash" }
pub schema LocalRes {
  ok_flag: Bool
}
pub component a_svc deps [B::b_svc] {
  pub port local_op() -> LocalRes effects [pure] atomic none
  pub port entry() -> LocalRes fails ['Fail'] effects [pure] atomic none
}
flow call_b: exemplary for a_svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: my_res = a_svc.local_op() -> s2
    s2: B::b_svc.parent_port(x: 1) -> when my_res.ok_flag => ok(my_res) | else => err('Fail')
      on_fail { 'SecretTag' => err('Fail') }
  }
}
"#,
    )
    .expect("write a.faro");
    let cat_cex = Catalog::load(ws_cex.path()).expect("load cex");
    assert!(cat_cex.diagnostics.is_empty(), "{:?}", cat_cex.diagnostics);
    let mix_html = render_catalog(
        &cat_cex,
        &RenderRequest {
            targets: vec!["App::A::call_b".to_owned(), "App::B@boundary".to_owned()],
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render mixed cex");
    let mix_body = html_body(&mix_html.output);
    assert!(
        !mix_body.contains("e3_skipped_catalog_errors"),
        "E3 must execute on mixed boundary CEX fixture (must not be short-circuited by static errors)"
    );
    for leaked in [
        "parent_port",
        "SecretTag",
        "parent_inv",
        "parent_obl",
        "parent_lock",
    ] {
        assert!(
            !mix_body.contains(leaked),
            "mixed full+@boundary CEX leaked `{leaked}`"
        );
    }
    assert!(
        mix_body.contains("when my_res.ok_flag") && mix_body.contains("ok(my_res)"),
        "full-visibility flow must preserve its own step bind variables when a sibling @boundary target is present"
    );
    let mix_mmd = render_catalog(
        &cat_cex,
        &RenderRequest {
            format: RenderFormat::Mermaid,
            targets: vec!["App::A::call_b".to_owned(), "App::B@boundary".to_owned()],
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render mixed mermaid");
    assert!(
        mix_mmd.output.contains("when my_res.ok_flag") && mix_mmd.output.contains("ok(my_res)"),
        "Mermaid flow must preserve visible step binds under sibling @boundary"
    );

    // 2. `TrustedContract` on a non-`pub` machine in a `@boundary`-constrained namespace must
    //    not leak into `VerdictBanner` (both with no `--ns` and with `--ns App::Core`).
    let ws_tc = TempWorkspace::new("neon_r4_trusted_contract_boundary");
    fs::create_dir_all(ws_tc.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_tc.path().join("faro.toml"),
        "[catalog]\nname = \"n4-tc\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_tc.path().join(".faro/app/core.faro"),
        r#"faro 0.1
namespace App::Core
assumptions { pub A_ok: "No crash" }
pub component core_svc {
  pub port do_thing() -> Unit effects [pure] atomic none
  pub port entry() -> Unit effects [pure] atomic none
}
flow run_core: exemplary for core_svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: core_svc.do_thing() -> s2
    s2: core_svc.do_thing() -> ok()
  }
}
"#,
    )
    .expect("write core.faro");
    fs::write(
        ws_tc.path().join(".faro/app/sub.faro"),
        r"faro 0.1
namespace App::Sub
import App::Core as Core
pub component sub_comp deps [Core::core_svc] {
  pub(parent) machine ParentOnlyFsm(partition: id, initial: 'Idle') {
    t1: 'Idle' -> 'Done' via Core::core_svc.do_thing
    t2: 'Done' -> 'SecretArchived' via sub_comp.finish
  }
  pub port finish() -> Unit effects [pure] atomic none
}
",
    )
    .expect("write sub.faro");
    let cat_tc = Catalog::load(ws_tc.path()).expect("load tc");
    assert!(cat_tc.diagnostics.is_empty(), "{:?}", cat_tc.diagnostics);
    for default_ns in [None, Some("App::Core".to_owned())] {
        let res = render_catalog(
            &cat_tc,
            &RenderRequest {
                default_ns: default_ns.clone(),
                targets: vec![
                    "App::Core::run_core".to_owned(),
                    "App::Sub@boundary".to_owned(),
                ],
                prove: true,
                ..RenderRequest::default()
            },
        )
        .expect("render tc boundary");
        let body = html_body(&res.output);
        for leaked in ["ParentOnlyFsm", "SecretArchived"] {
            assert!(
                !body.contains(leaked),
                "TrustedContract leaked `{leaked}` for default_ns={default_ns:?}"
            );
        }
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r4_regressions_primitive_unknown_comp_boundary_escalation_and_obl_cap() {
    use std::fmt::Write as _;

    // 1. Scoped `prove: true` renders must NOT collapse primitive `UNKNOWN(instance_cap)` to
    //    `BOUNDED_OK` when an out-of-scope flow covers the primitive (`already_covered`).
    let ws_unk = TempWorkspace::new("carbon_r4_primitive_unknown");
    fs::create_dir_all(ws_unk.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_unk.path().join("faro.toml"),
        "[catalog]\nname = \"c4-unk\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_unk.path().join(".faro/app/shared.faro"),
        r"faro 0.1
namespace App::Shared
pub component c {
  pub machine BigMach(partition: id, instances: 3, initial: 'A') {
    t1: 'A' -> 'B' via p
  }
  pub port p() -> Unit effects [pure] atomic none
}
",
    )
    .expect("write shared");
    fs::write(
        ws_unk.path().join(".faro/app/other.faro"),
        r#"faro 0.1
namespace App::Other
import App::Shared as Shared
assumptions { pub A_ok: "No crash" }
pub component caller deps [Shared::c] {
  pub port go() -> Unit effects [pure] atomic none
}
flow other_flow: exemplary for caller.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: Shared::c.p() -> ok()
  }
}
"#,
    )
    .expect("write other");
    let cat_unk = Catalog::load(ws_unk.path()).expect("load unk");
    assert!(cat_unk.diagnostics.is_empty(), "{:?}", cat_unk.diagnostics);
    let ns_res = render_catalog(
        &cat_unk,
        &RenderRequest {
            default_ns: Some("App::Shared".to_owned()),
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render --ns App::Shared");
    assert!(
        ns_res.verdict_summary.contains("UNKNOWN(instance_cap)"),
        "--ns App::Shared must report UNKNOWN(instance_cap), got {}",
        ns_res.verdict_summary
    );
    let tgt_res = render_catalog(
        &cat_unk,
        &RenderRequest {
            targets: vec!["App::Shared::BigMach".to_owned()],
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render --target App::Shared::BigMach");
    assert!(
        tgt_res.verdict_summary.contains("UNKNOWN(instance_cap)"),
        "--target App::Shared::BigMach must report UNKNOWN(instance_cap), got {}",
        tgt_res.verdict_summary
    );

    // 2. Component-level `@boundary` in a shared namespace (`other_flow` + `vault@boundary`)
    //    must redact `vault`'s non-`pub` ports, `in.*` invariant refs, and `internal` machines
    //    including inside CEX `state_summary`.
    let ws_cb = TempWorkspace::new("carbon_r4_comp_boundary");
    fs::create_dir_all(ws_cb.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_cb.path().join("faro.toml"),
        "[catalog]\nname = \"c4-cb\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_cb.path().join(".faro/app/shared.faro"),
        r#"faro 0.1
namespace App::Shared
assumptions { pub A_ok: "No crash" }
pub component vault {
  internal machine SecretVaultFsm(partition: id, initial: 'Idle') {
    t1: 'Idle' -> 'SecretState' via pub_op
  }
  pub port pub_op() -> Unit effects [pure] atomic none
  internal port secret_port(secret_arg: Int(0..10)) -> Unit effects [pure] atomic none
}
pub component caller deps [vault] {
  pub port go() -> Unit effects [pure] atomic none
}
pub invariant fail_pub by [caller] on invoke vault.pub_op:
  1 == 2
flow other_flow: exemplary for caller.go {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: vault.pub_op() -> ok()
  }
}
"#,
    )
    .expect("write shared cb");
    let cat_cb = Catalog::load(ws_cb.path()).expect("load cb");
    assert!(cat_cb.diagnostics.is_empty(), "{:?}", cat_cb.diagnostics);
    let cb_res = render_catalog(
        &cat_cb,
        &RenderRequest {
            targets: vec![
                "App::Shared::other_flow".to_owned(),
                "App::Shared::vault@boundary".to_owned(),
            ],
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render comp boundary");
    let cb_body = html_body(&cb_res.output);
    for leaked in ["secret_port", "secret_arg", "SecretVaultFsm", "SecretState"] {
        assert!(
            !cb_body.contains(leaked),
            "component-level @boundary leaked `{leaked}`"
        );
    }

    // 3. `E_DETERMINISTIC_ESCALATION` must redact bare failure tags under `--ns` and `@boundary`.
    let ws_esc = TempWorkspace::new("carbon_r4_det_escalation");
    fs::create_dir_all(ws_esc.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_esc.path().join("faro.toml"),
        "[catalog]\nname = \"c4-esc\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    fs::write(
        ws_esc.path().join(".faro/app/sec.faro"),
        r#"faro 0.1
namespace App::Sec
assumptions { pub A_ok: "No crash" }
internal obligation OblA(scope: actor_local)
internal obligation OblB(scope: actor_local)
internal component int_svc {
  internal port int_fail() -> Unit fails ['SecretDetTag'] effects [pure] atomic none
}
pub component pub_comp deps [int_svc] {
  pub port entry() -> Unit fails ['OutFail'] effects [pure] atomic none
  pub compensation port reconcile() -> Unit effects [pure] atomic none {
    transforms_on_ok: [OblA] => OblB
  }
}
pub flow esc_flow: exemplary for pub_comp.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: int_svc.int_fail() -> ok()
      on_fail { 'SecretDetTag' => c1 }
  }
  compensate {
    c1: pub_comp.reconcile() -> err('OutFail')
  }
}
"#,
    )
    .expect("write sec esc");
    fs::write(
        ws_esc.path().join(".faro/app/viewer.faro"),
        "faro 0.1\nnamespace App::Viewer\nimport App::Sec as Sec\npub component ui deps [Sec::pub_comp] { pub port run() -> Unit effects [pure] atomic none }\n",
    )
    .expect("write viewer esc");
    let cat_esc = Catalog::load(ws_esc.path()).expect("load esc");
    assert!(cat_esc.diagnostics.is_empty(), "{:?}", cat_esc.diagnostics);
    for (default_ns, target) in [
        (Some("App::Viewer".to_owned()), "App::Sec::esc_flow"),
        (None, "App::Sec::esc_flow@boundary"),
    ] {
        let esc_res = render_catalog(
            &cat_esc,
            &RenderRequest {
                default_ns: default_ns.clone(),
                targets: vec![target.to_owned()],
                prove: true,
                ..RenderRequest::default()
            },
        )
        .expect("render esc");
        let esc_body = html_body(&esc_res.output);
        assert!(
            esc_body.contains("E_DETERMINISTIC_ESCALATION"),
            "expected E_DETERMINISTIC_ESCALATION for {target}"
        );
        assert!(
            !esc_body.contains("SecretDetTag"),
            "E_DETERMINISTIC_ESCALATION leaked `SecretDetTag` for default_ns={default_ns:?}, target={target}"
        );
    }

    // 4. Obligation lifeline SVG caps obligation rows at `MAX_SVG_NODES_PER_DIAGRAM` (200)
    //    and reports a `render_cap` notice.
    let ws_obl = TempWorkspace::new("carbon_r4_obl_row_cap");
    fs::create_dir_all(ws_obl.path().join(".faro/app")).expect("mkdir");
    fs::write(
        ws_obl.path().join("faro.toml"),
        "[catalog]\nname = \"c4-obl\"\nversion = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("toml");
    let mut obl_src = String::from("faro 0.1\nnamespace App::Obl\n");
    let mut obl_names = Vec::with_capacity(205);
    for i in 0..205 {
        let name = format!("Obl{i:03}");
        let _ = writeln!(obl_src, "pub obligation {name}(scope: actor_local)");
        obl_names.push(name);
    }
    let obl_list = obl_names.join(", ");
    let _ = write!(
        obl_src,
        r#"assumptions {{ pub A_ok: "No crash" }}
pub component svc {{
  pub port emit_many() -> Unit effects [pure] atomic none {{
    creates_on_ok: [{obl_list}]
    discharges_on_ok: [{obl_list}]
  }}
  pub port entry() -> Unit effects [pure] atomic none
}}
flow many_obls: exemplary for svc.entry {{
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {{
    s1: svc.emit_many() -> ok()
  }}
}}
"#
    );
    fs::write(ws_obl.path().join(".faro/app/obl.faro"), obl_src).expect("write obl");
    let cat_obl = Catalog::load(ws_obl.path()).expect("load obl");
    assert!(cat_obl.diagnostics.is_empty(), "{:?}", cat_obl.diagnostics);
    let obl_res = render_catalog(
        &cat_obl,
        &RenderRequest {
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("render obl cap");
    assert!(
        obl_res.truncated && obl_res.output.contains("200/205 obligations (render_cap)"),
        "expected obligation row cap truncation notice; truncated={}",
        obl_res.truncated
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn render_on_invoke_diag_scoping_and_boundary_redaction() {
    // Case A: Private `internal invariant secret_inv` targeting a `pub port` on an `@boundary`
    // component must NOT leak `secret_inv` into HTML/JSON/Mermaid when rendering
    // `--target App::A::pub_flow --target App::A::svc@boundary`.
    let src_a = r#"faro 0.1
namespace App::A

assumptions { pub A_ok: "No crash" }
pub type OpaqueId = opaque

pub component svc {
  pub port open_op(a: OpaqueId, b: OpaqueId) -> Unit effects [pure] atomic none
  pub port entry() -> Unit effects [pure] atomic none
}

internal invariant secret_inv by [svc] on invoke svc.open_op:
  in.a == in.b

pub flow pub_flow: exemplary for svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: svc.entry() -> ok()
  }
}
"#;
    let cat_a = Catalog::from_sources("render_on_invoke_a", &[("app/a.faro", src_a)]);
    for fmt in [RenderFormat::Html, RenderFormat::Mermaid] {
        let res = render_catalog(
            &cat_a,
            &RenderRequest {
                format: fmt,
                prove: true,
                targets: vec![
                    "App::A::pub_flow".to_owned(),
                    "App::A::svc@boundary".to_owned(),
                ],
                ..RenderRequest::default()
            },
        )
        .expect("render case A");
        assert!(
            !res.output.contains("secret_inv"),
            "internal on-invoke invariant leaked under {fmt:?}:\n{}",
            res.output
        );
    }

    // Case B & C: In-scope `App::Caller::my_inv` (`W_UNKNOWN_VERDICT` on `pub(in App)` port of
    // `@boundary` callee) keeps its `W_UNKNOWN_VERDICT` (no false-green `BOUNDED_OK`), redacts
    // the non-`pub` callee port, and `v_inv` strips `: violated at [` private column witnesses.
    let callee_src = r#"faro 0.1
namespace App::Callee

internal datastore sdb: kv(consistency: strong(assumes: A_c))
assumptions { pub A_c: "c" }
pub type OpaqueId = opaque
pub type Tier = Enum['STANDARD', 'VIP']

internal schema secret_rec @ sdb (owner: api, partition: id) {
  id: Int(1..10) @pk
  secret_col: Bool
}

pub component api {
  pub(in App) port op(a: OpaqueId, b: OpaqueId) -> Unit effects [pure] atomic none
  pub port do_work(tier: Tier, mfa: Bool, ...secret_rec[secret_col]) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_c]
    requires: in.secret_col == true || in.tier == 'VIP'
  }
}
"#;
    let invoker_src = r"faro 0.1
namespace App::Caller

import App::Callee as Callee

pub invariant my_inv by [Callee::api] on invoke Callee::api.op:
  in.a == in.b

pub invariant v_inv by [Callee::api] on invoke Callee::api.do_work:
  in.tier == 'VIP' implies in.mfa == true

pub component c {
  pub port ping() -> Unit effects [pure] atomic none
}
";
    let cat_bc = Catalog::from_sources(
        "render_on_invoke_bc",
        &[
            ("app/callee.faro", callee_src),
            ("app/caller.faro", invoker_src),
        ],
    );

    // Case B: `my_inv` + `Callee@boundary` -> `my_inv` UNKNOWN preserved, `api.op` redacted.
    let res_b = render_catalog(
        &cat_bc,
        &RenderRequest {
            format: RenderFormat::Html,
            prove: true,
            targets: vec![
                "App::Caller::my_inv".to_owned(),
                "App::Callee@boundary".to_owned(),
            ],
            ..RenderRequest::default()
        },
    )
    .expect("render case B");
    assert!(
        res_b.output.contains("my_inv") && res_b.output.contains("on_invoke_unmodeled_expr"),
        "in-scope invariant targeting @boundary port must retain W_UNKNOWN_VERDICT:\n{}",
        res_b.output
    );
    assert!(
        !res_b.output.contains("Callee::api.op"),
        "non-pub @boundary callee port must be redacted:\n{}",
        res_b.output
    );

    // Case C: `v_inv` + `Callee@boundary` -> `secret_col` witness stripped.
    for fmt in [RenderFormat::Html, RenderFormat::Mermaid] {
        let res_c = render_catalog(
            &cat_bc,
            &RenderRequest {
                format: fmt,
                prove: true,
                targets: vec![
                    "App::Caller::v_inv".to_owned(),
                    "App::Callee@boundary".to_owned(),
                ],
                ..RenderRequest::default()
            },
        )
        .expect("render case C");
        assert!(
            !res_c.output.contains("secret_col"),
            "private witness column leaked in render under {fmt:?}:\n{}",
            res_c.output
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn render_r2_regressions_utf8_subfields_typeexpr_invs_and_mixed_comp_boundary() {
    // 1. Non-ASCII UTF-8 string literal (`"€foo"`), nested `.subfield` chain (`in.secret_rec.secret_pin`),
    //    `TypeExpr` preservation (`bytes`, `{ status: Int }`), quoted `'status'` guard literal, and
    //    visible-port `on invoke` invariant body redaction under `@boundary`.
    let sub_a = r#"faro 0.1
namespace App::SubA

internal datastore db: kv(consistency: strong(assumes: A_a))
assumptions { pub A_a: "a" }

pub(in App) schema secret_s @ db (owner: api_a, partition: id) {
  id: Int(1..10) @pk
  secret_rec: { secret_pin: Int(1..9999) }
  status: Bool
  bytes: Bool
}

pub(in App) component api_a modifies [secret_s] {
  pub(in App) port noop() -> Unit effects [pure] atomic none
}
"#;
    let sub_b = r#"faro 0.1
namespace App::SubB

import App::SubA as SubA

pub(in App) component svc {
  pub(in App) port op(
    label: Text(1..64, bytes),
    mode: Enum['status', 'other'],
    ...SubA::secret_s[secret_rec, status, bytes]
  ) -> { status: Int(0..10) }
    fails ['Bad' when in.mode == 'status']
    effects [pure]
    atomic none
  {
    requires: in.label == "€foo" && in.secret_rec.secret_pin > 0 && status == true
  }
}

pub(in App) invariant inv_sub by [svc] on invoke svc.op:
  in.secret_rec.secret_pin > 0
"#;
    let cat = Catalog::from_sources(
        "render_r2_redact",
        &[("app/suba.faro", sub_a), ("app/subb.faro", sub_b)],
    );
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);

    let res = render_catalog(
        &cat,
        &RenderRequest {
            format: RenderFormat::Html,
            prove: false,
            default_ns: Some("App".to_owned()),
            targets: vec![
                "App::SubB::svc.op".to_owned(),
                "App::SubB::inv_sub".to_owned(),
                "App::SubA@boundary".to_owned(),
            ],
            ..RenderRequest::default()
        },
    )
    .expect("render r2 utf8/subfield/inv");

    assert!(
        !res.output.contains("secret_rec") && !res.output.contains("secret_pin"),
        "nested subfield or hidden spread field leaked in port/invariant HTML:\n{}",
        res.output
    );
    assert!(
        res.output.contains("Text(1..64, bytes)"),
        "TypeExpr `bytes` unit must NOT be corrupted by hidden spread field named `bytes`:\n{}",
        res.output
    );
    assert!(
        res.output.contains("{ status: Int(0..10) }"),
        "return TypeExpr `{{ status: ... }}` must NOT be corrupted:\n{}",
        res.output
    );
    assert!(
        res.output.contains("&#39;status&#39;"),
        "quoted tag literal `'status'` must NOT be corrupted:\n{}",
        res.output
    );

    // 2. Mixed `--target App::Core::Comp@boundary --target App::Core::Comp.internal_port`:
    //    explicitly requested non-boundary member `internal_port` MUST remain visible (not dropped).
    let core_src = r"faro 0.1
namespace App::Core

pub component Comp {
  pub port pub_port() -> Unit effects [pure] atomic none
  internal port internal_port() -> Unit effects [pure] atomic none
}
";
    let core_cat = Catalog::from_sources("render_r2_mixed_comp", &[("app/core.faro", core_src)]);
    let res_mixed = render_catalog(
        &core_cat,
        &RenderRequest {
            format: RenderFormat::Html,
            prove: false,
            targets: vec![
                "App::Core::Comp@boundary".to_owned(),
                "App::Core::Comp.internal_port".to_owned(),
            ],
            ..RenderRequest::default()
        },
    )
    .expect("render mixed comp boundary + explicit member");
    assert!(
        res_mixed.output.contains("App::Core::Comp.internal_port"),
        "explicitly requested non-boundary member port must NOT be dropped by Comp@boundary:\n{}",
        res_mixed.output
    );
}

#[test]
fn render_html_shows_inline_flow_failure_explanations_and_lifeline_legend() {
    let src = r#"faro 0.1
namespace App::Failviz
use std::props::{no_active_obligations}

assumptions {
  internal A_ok: "ok"
}

internal obligation Unrecorded(scope: actor_local, cleanup_via: store.record)

pub invariant at_most_once by [api, gw] always:
  Disb.state != 'Double'

internal invariant no_leak by [api] on terminal_exit =
  no_active_obligations([Unrecorded])

internal component gw {
  internal machine Disb(partition: id, states: ['None', 'Once', 'Double'], initial: 'None') {
    t1: 'None' -> 'Once' via pay
    t2: ['Once', 'Double'] -> 'Double' via pay
  }
  internal port pay(id: Text(1..32, bytes)) -> Unit
    env ['PspDown']
    effects [external(psp)]
    atomic none
  {
    assumes: [A_ok]
    creates_on_ok: [Unrecorded]
  }
}

internal component store {
  internal port record(id: Text(1..32, bytes)) -> Unit
    env ['DbDown']
    atomic none
  {
    assumes: [A_ok]
    discharges_on_ok: [Unrecorded]
  }
}

pub component api deps [gw, store] {
  pub port run(id: Text(1..32, bytes)) -> Unit
    env ['PspDown', 'DbDown']
    atomic none
  {
    assumes: [A_ok]
  }
}

flow pay_flow: exemplary for api.run {
  concurrency(partition_key: id, conflicts: [pay_flow], max_actors: 2, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: *)
  enforces [at_most_once, no_leak]
  steps {
    s1: _ = gw.pay(id: req.id) ?env['PspDown']
    s2: _ = store.record(id: req.id) -> ok() ?env['DbDown']
  }
}
"#;
    let cat = Catalog::from_sources("failviz", &[("app/failviz.faro", src)]);
    let res = render_catalog(
        &cat,
        &RenderRequest {
            format: RenderFormat::Html,
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("render violated flow html");

    assert!(res.output.contains("Why This Flow Failed ("));
    assert!(res.output.contains("E_OBLIGATION_LEAK"));
    assert!(res.output.contains("E_INVARIANT_VIOLATED"));
    assert!(res.output.contains("Highlight in Scrubber"));
    assert!(res.output.contains("lifeline-legend"));
    assert!(res.output.contains("leaked on unhandled exit"));
    assert!(res.output.contains("Unrecorded"));
    assert!(res.output.contains("leaked at <code>s2</code>"));
}

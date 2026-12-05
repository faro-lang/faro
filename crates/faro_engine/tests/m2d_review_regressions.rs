//! Targeted regression tests for M2d Round-1 review fixes covering E3 predicate soundness,
//! E2a CFG dominator isolation, `...local` spread & `two_phase_lease` lifting, AST span-free
//! diffs, symlink containment, scoped render/redaction/HTML/Mermaid, pool CWD handling, and IDE
//! member visibility & root confinement.

use std::fs;
use std::path::PathBuf;

use faro_engine::catalog::Catalog;
use faro_engine::check::e3::{ProofOptions, VerdictStatus};
use faro_engine::check::{check_catalog, prove_catalog};
use faro_engine::ide::IdeWorkspace;
use faro_engine::query::packet::{PacketFormat, PacketRequest, run_packet};
use faro_engine::query::pool::{PoolConfig, WorkbenchPool};
use faro_engine::query::propose::{
    ApproveOptions, ProposeRequest, approve_proposal, compute_structural_diff, list_proposals,
    load_proposal_by_id, reject_proposal, run_propose,
};
use faro_engine::query::render::{
    RenderFormat, RenderLens, RenderRequest, extract_catalog_document, render_catalog,
};
use faro_engine::query::what_if::{WhatIfDepth, WhatIfRequest, run_what_if_session};
use faro_engine::query::{OutputFormat, WorkbenchSession};
use faro_syntax::diag::{SourceMap, Utf16Position};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("faro_m2d_reg_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

#[test]
fn e3_assertion_does_not_collapse_mixed_data_predicates_and_negated_guard_explores_branch() {
    // 1. Mixed control + data `requires` disjunction must NOT collapse `input.amt > 10` to True
    // and silently mask `M.state == 'Ready'` failure.
    let mixed_req = r"faro 0.2
namespace App::Mixed

component svc {
    [initial: 'Idle']
    machine M {
        'Idle' -> 'Ready' on ready
    }

    pub port ready()

    pub port act(amt: Int(0..100)) {
        requires: M.state == 'Ready' || input.amt > 10
        returns { ok: void }
    }
}

pub flow run for svc.act {
    steps {
        s1: svc.act(input.amt)
    }
}
";
    let cat = Catalog::from_sources("mixed-req", &[("app/mixed.faro", mixed_req)]);
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);
    let rep = prove_catalog(&cat, ProofOptions::default());
    let fv = rep
        .e3
        .flow_verdicts
        .get("App::Mixed::run")
        .expect("verdict");
    assert!(
        !matches!(fv.status, VerdictStatus::Proved),
        "mixed requires disjunction must not silently prove: {:?}",
        fv.status
    );

    // 2. Mixed invariant disjunction with an abstract data-plane `extern fn` leaf must emit
    // `UNKNOWN(unsupported_predicate)`, never `PROVED` (collapsing `check_limit()` to `True`
    // would mask `svc.M.state == 'Open'` failing on `'Open' -> 'Bad'`).
    let mixed_inv = r"faro 0.2
namespace App::MixedInv

extern fn check_limit() -> Bool

component svc {
    [initial: 'Open']
    machine M {
        'Open' -> 'Bad' on trip
    }

    pub port trip(amt: Int(0..100))
}

pub invariant safe {
    svc.M.state == 'Open' || check_limit()
}

[enforces: [safe]]
pub flow run for svc.trip {
    steps {
        s1: svc.trip(input.amt)
    }
}
";
    let cat_inv = Catalog::from_sources("mixed-inv", &[("app/mixedinv.faro", mixed_inv)]);
    assert!(cat_inv.diagnostics.is_empty(), "{:?}", cat_inv.diagnostics);
    let rep_inv = prove_catalog(&cat_inv, ProofOptions::default());
    let fv_inv = rep_inv
        .e3
        .flow_verdicts
        .get("App::MixedInv::run")
        .unwrap_or_else(|| panic!("expected E3 verdict; diags={:?}", rep_inv.diagnostics));
    assert_eq!(
        fv_inv.status,
        VerdictStatus::Unknown("unsupported_predicate".to_owned()),
        "invariant with abstract data leaf must emit UNKNOWN(unsupported_predicate), never PROVED"
    );

    // 3. Negated data guard `!input.flag` on a machine transition `when` guard must
    // over-approximate to True (exploring the transition rather than pruning it as false).
    let neg_guard = r"faro 0.2
namespace App::NegGuard

component svc {
    [initial: 'Good']
    machine M {
        'Good' -> 'Bad' on check when !input.flag
    }

    pub port check(flag: Bool)
}

pub invariant stays_good {
    svc.M.state == 'Good'
}

[enforces: [stays_good]]
pub flow run for svc.check {
    steps {
        s1: svc.check(input.flag)
    }
}
";
    let cat_ng = Catalog::from_sources("neg-guard", &[("app/negguard.faro", neg_guard)]);
    assert!(cat_ng.diagnostics.is_empty(), "{:?}", cat_ng.diagnostics);
    let rep_ng = prove_catalog(&cat_ng, ProofOptions::default());
    let fv_ng = rep_ng
        .e3
        .flow_verdicts
        .get("App::NegGuard::run")
        .expect("verdict");
    assert_eq!(
        fv_ng.status,
        VerdictStatus::Violated,
        "negated data guard on machine transition must explore transition and detect invariant violation; diags={:?}",
        rep_ng.diagnostics
    );
}

#[test]
fn e2a_does_not_leak_ensures_across_sibling_branches_or_into_compensate() {
    let src = r"faro 0.2
namespace App::BranchIso

component svc {
    pub port decide(x: Int(0..100)) {
        returns { ok: Bool }
    }
    pub port branch_a(x: Int(0..100)) {
        returns { ok: void }
        ensures: input.x >= 50
    }
    pub port need_high(x: Int(0..100)) {
        requires: input.x >= 50
        returns { ok: void }
    }
}

pub flow run for svc.decide {
    steps {
        s0: let flag = svc.decide(input.x)
            if flag { goto a } else { goto b }
        a: svc.branch_a(input.x)
            return ok(flag)
        b: svc.need_high(input.x)
            return ok(flag)
    }
}
";
    let cat = Catalog::from_sources("branch-iso", &[("app/branchiso.faro", src)]);
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);
    let rep = check_catalog(&cat);
    assert!(
        rep.diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" || d.code == "E_REQUIRES_VIOLATED"),
        "expected E2a contract/requires violation on sibling branch `b`, got: {:?}",
        rep.diagnostics
    );
}

#[test]
fn e3_expands_spread_local_and_what_if_lifts_two_phase_lease_relaxation() {
    let src = r#"faro 0.2
namespace App::LeaseSpread

use std::patterns::two_phase_lease

relaxations {
    pub R_NO_TIMEOUT: "Leases never expire during processing"
}

datastore db: postgres {
    schema leases {
        [pk] id: Uuid
        state: Enum['None', 'Held', 'Committed', 'Released', 'Expired']
    }
}

component svc {
    machine Lease = two_phase_lease(
        per: db.leases.id,
        stored_in: db.leases.state,
        absent: 'None',
        reserve: svc.start,
        commit: svc.done,
        release: svc.rel,
        ttl_event: lease_ttl,
        unless_relaxed_by: [...local],
    )

    pub port start(id: Uuid)
    pub port done(id: Uuid)
    pub port rel(id: Uuid)
}

pub invariant no_expired {
    svc.Lease.state != 'Expired'
}

[enforces: [no_expired]]
pub flow run for svc.start {
    steps {
        s1: svc.start(input.id)
        s2: svc.done(input.id)
    }
}
"#;
    let cat = Catalog::from_sources("lease-spread", &[("app/leasespread.faro", src)]);
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);
    let base_rep = prove_catalog(&cat, ProofOptions::default());
    let base_fv = base_rep
        .e3
        .flow_verdicts
        .get("App::LeaseSpread::run")
        .unwrap_or_else(|| panic!("no verdict; diags={:?}", base_rep.diagnostics));
    assert_eq!(
        base_fv.status,
        VerdictStatus::Proved,
        "`...local` spread on two_phase_lease must suppress timer expiry at baseline"
    );

    let mut sess = WorkbenchSession::new(cat);
    let base = sess.base_digest().to_owned();
    let wi = run_what_if_session(
        &mut sess,
        &WhatIfRequest {
            base: Some(base),
            depth: WhatIfDepth::Prove,
            assume_lift: vec!["App::LeaseSpread::R_NO_TIMEOUT".to_owned()],
            ..WhatIfRequest::default()
        },
    );
    let outcome = wi.variants.first().expect("outcome");
    assert!(
        outcome.verdict.starts_with("VIOLATED"),
        "lifting R_NO_TIMEOUT from two_phase_lease must expose timeout violation; got {}",
        outcome.verdict
    );
}

#[test]
fn structural_diff_ignores_span_shifts_and_detects_concurrency_and_unlabeled_blocks() {
    let before_src = r"faro 0.2
namespace App::DiffTest

datastore db: postgres

component svc {
    pub port p1()
    pub port p2()
}

pub flow f for svc.p1 {
    concurrency {
        max_actors: 1
    }
    steps {
        transaction(db) {
            s1: svc.p1()
        }
        s2: svc.p2()
    }
}
";
    let shifted_src = r"faro 0.2
namespace App::DiffTest

// Extra leading comment shifting all spans down by several lines.
/// Added doc comment on datastore.
datastore db: postgres

component svc {
    pub port p1()
    pub port p2()
}

pub flow f for svc.p1 {
    concurrency {
        max_actors: 1
    }
    steps {
        transaction(db) {
            s1: svc.p1()
        }
        s2: svc.p2()
    }
}
";
    let c_before = Catalog::from_sources("diff-test", &[("app/diff_test.faro", before_src)]);
    let c_shifted = Catalog::from_sources("diff-test", &[("app/diff_test.faro", shifted_src)]);
    let summary = faro_engine::query::patch::PatchSummary::default();
    let (diff_shift, norm_shift) = compute_structural_diff(&c_before, &c_shifted, &summary);
    assert_eq!(
        norm_shift, 0,
        "comment/doc/span shift must be 0 normative changes"
    );
    assert_eq!(
        diff_shift.modified.get("flow").copied().unwrap_or(0),
        0,
        "unchanged flow must not report false modified diff on span shift: {diff_shift:?}"
    );

    let conc_src = before_src.replace("max_actors: 1", "max_actors: 2");
    let c_conc = Catalog::from_sources("diff-test", &[("app/diff_test.faro", &conc_src)]);
    let (diff_conc, norm_conc) = compute_structural_diff(&c_before, &c_conc, &summary);
    assert_eq!(norm_conc, 1, "concurrency block change must be normative");
    assert_eq!(diff_conc.modified.get("flow").copied(), Some(1));
}

#[cfg(unix)]
#[test]
fn propose_and_packet_reject_symlink_escapes_without_touching_external_targets() {
    use std::os::unix::fs::symlink;

    let root = temp_dir("symlink_escape");
    let cat_dir = root.join("cat");
    let outside = root.join("outside");
    fs::create_dir_all(cat_dir.join("src/app")).expect("mkdir cat");
    fs::create_dir_all(&outside).expect("mkdir outside");
    fs::write(
        cat_dir.join("faro.toml"),
        "[catalog]\nname = \"sym-cat\"\nfaro = \"0.2\"\nroot = \"src\"\n\n[libs]\nstd = \"0.2\"\n",
    )
    .expect("toml");
    fs::write(
        cat_dir.join("src/app/main.faro"),
        "faro 0.2\nnamespace App::Main\npub lock lk1\npub component svc {\n    pub port ping()\n}\n",
    )
    .expect("main.faro");

    let victim_file = outside.join("victim.txt");
    fs::write(&victim_file, "DO_NOT_TRUNCATE").expect("victim");

    // 1. Symlinked `.faro/proposals` directory pointing outside catalog_dir.
    fs::create_dir_all(cat_dir.join(".faro")).expect("mkdir .faro");
    symlink(&outside, cat_dir.join(".faro/proposals")).expect("symlink proposals");

    let mut sess = WorkbenchSession::new(Catalog::load(&cat_dir).expect("load"));
    let base = sess.base_digest().to_owned();
    let prop_res = run_propose(
        &mut sess,
        &ProposeRequest {
            base: base.clone(),
            ops: vec!["add pub lock App::Main::lk2".to_owned()],
            title: "Escape attempt".to_owned(),
            rationale: "Should fail".to_owned(),
            ..ProposeRequest::default()
        },
    );
    assert_eq!(
        prop_res.error.as_ref().map(|e| e.code),
        Some("E_SYMLINK_ESCAPE")
    );
    assert!(list_proposals(&cat_dir, None).is_err());
    assert_eq!(
        load_proposal_by_id(&cat_dir, "P-0001").unwrap_err().code,
        "E_SYMLINK_ESCAPE"
    );
    assert_eq!(
        approve_proposal(&cat_dir, "P-0001", &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_SYMLINK_ESCAPE"
    );
    assert_eq!(
        reject_proposal(&cat_dir, "P-0001", None).unwrap_err().code,
        "E_SYMLINK_ESCAPE"
    );

    // 2. Real `.faro/proposals` with symlinked `.lock` pointing to `victim.txt` must not truncate.
    fs::remove_file(cat_dir.join(".faro/proposals")).expect("rm symlink");
    fs::create_dir_all(cat_dir.join(".faro/proposals")).expect("mkdir real proposals");
    symlink(&victim_file, cat_dir.join(".faro/proposals/.lock")).expect("symlink .lock");
    let lock_res = run_propose(
        &mut sess,
        &ProposeRequest {
            base,
            ops: vec!["add pub lock App::Main::lk2".to_owned()],
            title: "Lock symlink".to_owned(),
            rationale: "Should fail".to_owned(),
            ..ProposeRequest::default()
        },
    );
    assert_eq!(
        lock_res.error.as_ref().map(|e| e.code),
        Some("E_SYMLINK_ESCAPE")
    );
    assert_eq!(
        fs::read_to_string(&victim_file).expect("victim intact"),
        "DO_NOT_TRUNCATE"
    );

    // 3. Symlinked `.faro/out` directory rejected by `run_packet` scenarios write.
    symlink(&outside, cat_dir.join(".faro/out")).expect("symlink out");
    let pkt = run_packet(
        &mut sess,
        &PacketRequest {
            target: Some("App::Main::svc".to_owned()),
            packet_format: PacketFormat::Scenarios,
            output_format: OutputFormat::Json,
            ..PacketRequest::default()
        },
    );
    assert_eq!(pkt.error.as_ref().map(|e| e.code), Some("E_SYMLINK_ESCAPE"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
#[allow(clippy::too_many_lines)]
fn render_target_topology_boundary_redaction_concurrency_html_and_mermaid_hardening() {
    let core_src = r"faro 0.2
namespace App::Core

datastore secret_db: postgres {
    schema secrets {
        [pk] id: Uuid
    }
}

lock secret_lk

pub component api {
    [initial: 'start']
    machine Status {
        'start' -> 'end' on call
    }

    pub port call()
    internal port secret_op()
}

pub flow run for api.call {
    concurrency {
        max_actors: 2
    }
    steps {
        lock(secret_lk) {
            s1: api.secret_op()
        }
        s2: api.call()
    }
}
";
    let caller_src = r"faro 0.2
namespace App::Caller

import App::Core as Core

pub component client {
    pub port trigger()
}
";
    let cat = Catalog::from_sources(
        "render-hardening",
        &[("app/core.faro", core_src), ("app/caller.faro", caller_src)],
    );
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);

    // 1. `--target` scoped render retains enclosing component in `TopologyView` and populates
    // `FlowView.concurrency`.
    let doc_target = extract_catalog_document(
        &cat,
        None,
        &RenderRequest {
            targets: vec!["App::Core::api".to_owned()],
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("target extract");
    assert!(
        doc_target
            .topology
            .components
            .iter()
            .any(|c| c.fqn == "App::Core::api"),
        "scoped --target render must include enclosing component in topology"
    );
    let flow = doc_target
        .flows
        .iter()
        .find(|f| f.fqn == "App::Core::run")
        .expect("flow");
    assert!(
        flow.concurrency
            .as_deref()
            .is_some_and(|c| c.contains("max_actors: 2")),
        "FlowView.concurrency must extract from flow.concurrency block; got {:?}",
        flow.concurrency
    );

    // 2. `@boundary` render redacts internal step callees and lock block targets.
    let doc_bound = extract_catalog_document(
        &cat,
        None,
        &RenderRequest {
            targets: vec!["App::Core@boundary".to_owned()],
            default_ns: Some("App::Caller".to_owned()),
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("boundary extract");
    assert!(
        !doc_bound
            .contracts
            .ports
            .iter()
            .any(|p| p.name == "secret_op"),
        "@boundary render must hide internal ports"
    );
    if let Some(bflow) = doc_bound.flows.iter().find(|f| f.fqn == "App::Core::run") {
        assert!(
            bflow.steps.iter().all(|s| !s.callee.contains("secret_op")),
            "@boundary flow must redact internal step callee"
        );
        assert!(
            bflow
                .block_groups
                .iter()
                .all(|bg| !bg.target_fqn.contains("secret_lk")),
            "@boundary flow must redact internal lock target_fqn"
        );
    }

    // 3. Offline HTML contains zero-network CSP directives (`default-src 'none'`, `img-src data:;`
    // with inline CSS/JS for self-contained offline viewing), `<noscript>`, tab buttons, active
    // lens panel, and `.faro-node[data-step-id]`.
    let html_res = render_catalog(
        &cat,
        &RenderRequest {
            format: RenderFormat::Html,
            lens: RenderLens::All,
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("html render");
    assert!(
        html_res.output.contains(
            "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:;\">"
        ),
        "offline HTML must emit exact zero-network CSP meta directives"
    );
    assert!(html_res.output.contains("<noscript>"));
    assert!(html_res.output.contains("tab-btn active"));
    assert!(html_res.output.contains("lens-panel active"));
    assert!(html_res.output.contains("class=\"faro-node faro-step"));

    // 4. Mermaid prefixes reserved state ID `end` (`st_end`).
    let mmd_res = render_catalog(
        &cat,
        &RenderRequest {
            format: RenderFormat::Mermaid,
            lens: RenderLens::Flows,
            prove: false,
            ..RenderRequest::default()
        },
    )
    .expect("mermaid render");
    assert!(
        mmd_res.output.contains("st__end_") && !mmd_res.output.contains("--> end"),
        "reserved state name `end` must be prefixed in Mermaid stateDiagram-v2: {}",
        mmd_res.output
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn pool_external_cwd_and_ide_visibility_and_root_confinement() {
    let root = temp_dir("pool_ide");
    let ws_root = root.join("workspace");
    let outside_cwd = root.join("outside_cwd");
    let cat_dir = ws_root.join("mycat");
    let rogue_dir = root.join("rogue_cat");
    fs::create_dir_all(cat_dir.join("src/app")).expect("mkdir cat");
    fs::create_dir_all(&outside_cwd).expect("mkdir cwd");
    fs::create_dir_all(rogue_dir.join("src/rogue")).expect("mkdir rogue");

    fs::write(
        cat_dir.join("faro.toml"),
        "[catalog]\nname = \"mycat\"\nfaro = \"0.2\"\nroot = \"src\"\n\n[libs]\nstd = \"0.2\"\n",
    )
    .expect("toml");
    let secret_src = r"faro 0.2
namespace App::Secret

pub component svc {
    [initial: 'A']
    internal machine PrivM {
        'A' -> 'B' on pub_op
    }

    pub port pub_op()
    internal port priv_op()
}
";
    let caller_src = r"faro 0.2
namespace App::Caller

import App::Secret as S

pub component cli {
    pub port run()
}

pub flow f for cli.run {
    steps {
        s1: S::svc.priv_op()
    }
}
";
    let secret_path = cat_dir.join("src/app/secret.faro");
    let caller_path = cat_dir.join("src/app/caller.faro");
    fs::write(&secret_path, secret_src).expect("secret");
    fs::write(&caller_path, caller_src).expect("caller");

    // 1. Pool with `cwd` outside `roots` still resolves relative path `"mycat"` inside `roots`.
    let mut pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![ws_root.clone()],
        ..PoolConfig::default()
    });
    let resolved_session = pool.resolve_session_with_cwd(Some("mycat"), &outside_cwd);
    assert!(
        resolved_session.is_ok(),
        "relative path inside roots should resolve even when daemon cwd is outside roots: {:?}",
        resolved_session.err()
    );

    // 2. IDE hides `S::svc.priv_op` from go-to-def and hover, and `S::svc.PrivM.` from completion.
    let mut ide = IdeWorkspace::new(vec![ws_root]);
    ide.open_document(&caller_path, 1, caller_src.to_owned());
    let priv_off = caller_src.find("priv_op").expect("priv_op");
    let priv_pos = SourceMap::new(caller_src).byte_to_utf16(caller_src, priv_off + 2);
    assert!(
        ide.definition(&caller_path, priv_pos).is_none(),
        "go-to-definition must not jump to internal port across namespaces"
    );
    assert!(
        ide.hover(&caller_path, priv_pos).is_none(),
        "hover must not expose internal port across namespaces"
    );

    let comp_probe = "faro 0.2\nnamespace App::Caller\nimport App::Secret as S\nS::svc.PrivM.";
    ide.update_document(&caller_path, 2, comp_probe.to_owned());
    let end_pos = SourceMap::new(comp_probe).byte_to_utf16(comp_probe, comp_probe.len());
    let items = ide.completions(&caller_path, end_pos);
    assert!(
        items.is_empty(),
        "completion on internal machine must be empty across namespaces; got {:?}",
        items.iter().map(|i| &i.label).collect::<Vec<_>>()
    );

    // 3. IDE `pub import ` completion works and `@boundary` is removed from macro completions.
    let pub_imp = "faro 0.2\nnamespace App::Caller\npub import App::";
    ide.update_document(&caller_path, 3, pub_imp.to_owned());
    let pub_end = SourceMap::new(pub_imp).byte_to_utf16(pub_imp, pub_imp.len());
    let pub_items = ide.completions(&caller_path, pub_end);
    assert!(
        pub_items.iter().any(|i| i.label == "Secret"),
        "`pub import ` should offer namespace completions: {:?}",
        pub_items.iter().map(|i| &i.label).collect::<Vec<_>>()
    );

    let at_probe = "faro 0.2\nnamespace App::Caller\n@";
    ide.update_document(&caller_path, 4, at_probe.to_owned());
    let at_end = SourceMap::new(at_probe).byte_to_utf16(at_probe, at_probe.len());
    let at_items = ide.completions(&caller_path, at_end);
    assert!(
        at_items.iter().all(|i| i.label != "@boundary"),
        "`@boundary` must not appear in v0.2 macro completions"
    );

    // 4. IDE confines catalog discovery to `self.roots`: opening a file outside `ws_root` does
    // not load `rogue_cat`.
    fs::write(
        rogue_dir.join("faro.toml"),
        "[catalog]\nname = \"rogue\"\nfaro = \"0.2\"\nroot = \"src\"\n\n[libs]\nstd = \"0.2\"\n",
    )
    .expect("rogue toml");
    let rogue_a = rogue_dir.join("src/rogue/a.faro");
    let rogue_b = rogue_dir.join("src/rogue/b.faro");
    fs::write(&rogue_a, "faro 0.2\nnamespace Rogue::A\npub lock lk_a\n").expect("a");
    let rogue_b_src = "faro 0.2\nnamespace Rogue::B\nimport Rogue::A as A\n";
    fs::write(&rogue_b, rogue_b_src).expect("b");
    ide.open_document(&rogue_b, 1, rogue_b_src.to_owned());
    let pos_a = Utf16Position::new(2, 16);
    assert!(
        ide.definition(&rogue_b, pos_a).is_none(),
        "out-of-roots file must remain standalone and not load sibling catalog files"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn r2_e3_negated_disjunction_and_implies_guard_polarity() {
    // 1. Negated disjunction `!(M.state == 'Other' || input.amt > 10)`:
    // Under negative polarity, `input.amt > 10` must abstract to `false` (not `true`), so
    // `!(false || false) == true` and the transition to `'Bad'` IS explored.
    let neg_or = r"faro 0.2
namespace App::NegOr

component svc {
    [initial: 'Good']
    machine M {
        'Good' -> 'Bad' on check when !(M.state == 'Bad' || input.amt > 10)
    }

    pub port check(amt: Int(0..100))
}

pub invariant stays_good {
    svc.M.state == 'Good'
}

[enforces: [stays_good]]
pub flow run for svc.check {
    steps {
        s1: svc.check(input.amt)
    }
}
";
    let cat1 = Catalog::from_sources("neg-or", &[("app/negor.faro", neg_or)]);
    assert!(cat1.diagnostics.is_empty(), "{:?}", cat1.diagnostics);
    let rep1 = prove_catalog(&cat1, ProofOptions::default());
    assert_eq!(
        rep1.e3.flow_verdicts["App::NegOr::run"].status,
        VerdictStatus::Violated,
        "negated disjunction guard must explore transition under GuardNeg polarity"
    );

    // 2. Implication `(input.amt > 10) implies (M.state == 'Other')`:
    // Antecedent is negative polarity, so `input.amt > 10` abstracts to `false`,
    // making `false implies false == true` and exploring the transition to `'Bad'`.
    let imp_src = r"faro 0.2
namespace App::ImpGuard

component svc {
    [initial: 'Good']
    machine M {
        'Good' -> 'Bad' on check when (input.amt > 10) implies (M.state == 'Bad')
    }

    pub port check(amt: Int(0..100))
}

pub invariant stays_good {
    svc.M.state == 'Good'
}

[enforces: [stays_good]]
pub flow run for svc.check {
    steps {
        s1: svc.check(input.amt)
    }
}
";
    let cat2 = Catalog::from_sources("imp-guard", &[("app/impguard.faro", imp_src)]);
    assert!(cat2.diagnostics.is_empty(), "{:?}", cat2.diagnostics);
    let rep2 = prove_catalog(&cat2, ProofOptions::default());
    assert_eq!(
        rep2.e3.flow_verdicts["App::ImpGuard::run"].status,
        VerdictStatus::Violated,
        "implication antecedent must flip polarity to GuardNeg and explore transition"
    );
}

#[test]
fn r2_e2a_parallel_ok_catch_edge_and_typeinfo_join() {
    // 1. Parallel ok fallthrough AND catch goto to the same successor step `s2`:
    // `s1`'s `ensures` must NOT be assumed at `s2` because `s2` is also reachable on `s1` error.
    let par_src = r"faro 0.2
namespace App::ParEdge

component svc {
    pub port entry(x: Int(0..100))
    pub port maybe_high(x: Int(0..100)) {
        returns {
            ok: void
            logic_err: ['Fail']
        }
        ensures: input.x >= 50
    }
    pub port need_high(x: Int(0..100)) {
        requires: input.x >= 50
        returns { ok: void }
    }
}

pub flow run for svc.entry {
    steps {
        s1: svc.maybe_high(input.x)
            catch {
                'Fail' => goto s2
            }
        s2: svc.need_high(input.x)
    }
}
";
    let cat_par = Catalog::from_sources("par-edge", &[("app/paredge.faro", par_src)]);
    assert!(cat_par.diagnostics.is_empty(), "{:?}", cat_par.diagnostics);
    let rep_par = check_catalog(&cat_par);
    assert!(
        rep_par
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" || d.code == "E_REQUIRES_VIOLATED"),
        "parallel ok+catch edge to same successor must not leak s1 ensures; diags={:?}",
        rep_par.diagnostics
    );

    // 2. Multi-path `TypeInfo` join: two branches bind `val` with different intervals (`1..10` vs
    // `50..100`) and converge at `join`, which requires `Int(1..10)`. Joined hull `1..100` must
    // trigger a contract mismatch rather than taking the last branch's narrow type.
    let join_src = r"faro 0.2
namespace App::JoinType

component svc {
    pub port entry(flag: Bool)
    pub port make_high() { returns { ok: Int(50..100) } }
    pub port make_low() { returns { ok: Int(1..10) } }
    pub port need_low(v: Int(1..10))
}

pub flow run for svc.entry {
    steps {
        s0: svc.entry(input.flag)
            if input.flag { goto hi } else { goto lo }
        hi: let val = svc.make_high()
            goto join
        lo: let val = svc.make_low()
            goto join
        join: svc.need_low(val)
    }
}
";
    let cat_join = Catalog::from_sources("join-type", &[("app/jointype.faro", join_src)]);
    assert!(
        cat_join.diagnostics.is_empty(),
        "{:?}",
        cat_join.diagnostics
    );
    let rep_join = check_catalog(&cat_join);
    assert!(
        rep_join
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH"),
        "converging branch bindings must join TypeInfo intervals (1..100 violates 1..10); diags={:?}",
        rep_join.diagnostics
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn r2_what_if_port_idempotency_relaxation_and_bare_sibling_state_plane() {
    let src = r#"faro 0.2
namespace App::IdemLift

use std::patterns::idempotent_external

relaxations {
    pub R_IDEM: "Gateway honors idempotency key"
}

datastore db: postgres {
    schema payments {
        [pk] key: Text(1..64, bytes)
        status: Enum['Idle', 'Done']
    }
}

component gw {
    [initial: 'Idle', stored_in: db.payments.status]
    machine M {
        counter calls: Int(0..5) = 0
        'Idle' -> 'Done' on charge { calls += 1 }
        'Done' -> 'Done' on charge { calls += 1 }
    }

    @idempotent_external(
        psp: stripe_psp,
        writes: db.payments,
        env_err: 'Timeout',
        env_from: ['Idle', 'Done'],
        idem_key: [key],
        relaxed_by: [...local],
    )
    pub port charge(key: Text(1..64, bytes)) {
        requires: M.calls >= 0
        returns {
            ok: void
            env_err: ['Timeout']
        }
    }
}

pub invariant at_most_once {
    gw.M.calls <= 1
}

[enforces: [at_most_once]]
pub flow pay for gw.charge {
    concurrency {
        max_actors: 1
    }
    steps {
        s1: gw.charge(input.key)
            retry(on: ['Timeout'], max_attempts: 2)
            catch { 'Timeout' => rethrow }
    }
}
"#;
    let cat = Catalog::from_sources("idem-lift", &[("app/idemlift.faro", src)]);
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);

    // 1. Bare sibling machine `M.calls >= 0` inside `component gw` is recognized as state-plane.
    let rep_chk = check_catalog(&cat);
    for entry in &cat.files["App::IdemLift"].file.entries {
        if let faro_syntax::syntax::ast::TopEntryKind::Component(comp) = &entry.kind {
            for m in &comp.members {
                if let faro_syntax::syntax::ast::CompMemberKind::Port(p) = &m.kind
                    && let Some(req) = p.body.as_ref().and_then(|b| b.requires.as_ref())
                {
                    assert!(
                        faro_engine::check::e2_interval::requires::expr_references_state_plane(
                            req,
                            "App::IdemLift",
                            Some(&comp.name),
                            &rep_chk.resolved,
                        ),
                        "bare sibling machine field `M.calls` must be recognized as state-plane"
                    );
                }
            }
        }
    }

    // 2. Baseline proves (`R_IDEM` via `...local` protects retry); lifting `R_IDEM` via what-if
    // strips idempotency protection so retry triggers `at_most_once` violation.
    let base_rep = prove_catalog(&cat, ProofOptions::default());
    let base_fv = base_rep
        .e3
        .flow_verdicts
        .get("App::IdemLift::pay")
        .unwrap_or_else(|| panic!("no verdict; diags={:?}", base_rep.diagnostics));
    assert_eq!(
        base_fv.status,
        VerdictStatus::Proved,
        "baseline with @idempotent_external(..., relaxed_by: [...local]) must prove; diags={:?}",
        base_rep.diagnostics
    );

    let mut sess = WorkbenchSession::new(cat);
    let base = sess.base_digest().to_owned();
    let wi = run_what_if_session(
        &mut sess,
        &WhatIfRequest {
            base: Some(base),
            depth: WhatIfDepth::Prove,
            assume_lift: vec!["App::IdemLift::R_IDEM".to_owned()],
            ..WhatIfRequest::default()
        },
    );
    let outcome = wi.variants.first().expect("variant outcome");
    assert!(
        outcome.verdict.starts_with("VIOLATED"),
        "lifting R_IDEM from @idempotent_external port must expose retry violation; got {}",
        outcome.verdict
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn r2_render_cex_fqn_script_json_escape_and_scoped_block_edges() {
    let src = r"faro 0.2
namespace App::CexEsc

pub lock lk

component svc {
    [initial: 'Good']
    machine M {
        'Good' -> 'Bad' on trip
    }

    pub port decide() { returns { ok: Bool, logic_err: ['Alt'] } }
    pub port trip() { returns { ok: Bool } }
    pub port finish() { returns { ok: Bool } }
}

pub invariant stays_good {
    svc.M.state == 'Good'
}

[enforces: [stays_good]]
pub flow run for svc.decide {
    steps {
        s0: let _ = svc.decide()
            catch { 'Alt' => goto s2 }
            goto lk1
        lk1: lock(lk) {
            s1: let ok_res = svc.trip()
        }
        return ok(ok_res)
        s2: let done = svc.finish()
        return ok(done)
    }
}
";
    let cat = Catalog::from_sources("cex-esc", &[("app/cexesc.faro", src)]);
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);

    // 1. CexStepView.flow is fully qualified (`App::CexEsc::run`) and `tx1` explicit `return`
    // does NOT emit a spurious fallthrough edge `s1 -> s2`.
    let doc = extract_catalog_document(
        &cat,
        None,
        &RenderRequest {
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("extract");
    assert!(
        !doc.counterexamples.is_empty(),
        "expected counterexample for violated flow; banner={:?} diags={:?}",
        doc.banner,
        doc.diagnostics
    );
    let cex = &doc.counterexamples[0];
    assert!(
        cex.steps.iter().any(|s| s.flow == "App::CexEsc::run"),
        "CexStepView.flow must be namespace-qualified FQN; got {:?}",
        cex.steps.iter().map(|s| &s.flow).collect::<Vec<_>>()
    );
    let fview = doc
        .flows
        .iter()
        .find(|f| f.fqn == "App::CexEsc::run")
        .expect("flow view");
    assert!(
        fview
            .edges
            .iter()
            .any(|e| e.from == "App::CexEsc::run.s0" && e.to == "App::CexEsc::run.s1"),
        "`goto lk1` must resolve block label `lk1` to entry step `s1`; edges={:?}",
        fview.edges
    );
    assert!(
        !fview
            .edges
            .iter()
            .any(|e| e.from == "App::CexEsc::run.s1" && e.to == "App::CexEsc::run.s2"),
        "ScopedBlock with explicit `return` must not fall through to s2; edges={:?}",
        fview.edges
    );

    // 2. HTML `#faro-cex-data` script tag contains strictly RFC-8259-valid JSON with non-null
    // `svg_step_id` matching the SVG node `App::CexEsc::run.s1` and zero unescaped `<`.
    let html_res = render_catalog(
        &cat,
        &RenderRequest {
            format: RenderFormat::Html,
            lens: RenderLens::All,
            prove: true,
            ..RenderRequest::default()
        },
    )
    .expect("html render");
    let html = html_res.output;
    let marker = "<script id=\"faro-cex-data\" type=\"application/json\">";
    let start = html.find(marker).expect("cex script tag") + marker.len();
    let end = html[start..].find("</script>").expect("closing script tag") + start;
    let raw_json = &html[start..end];
    assert!(
        !raw_json.contains('<'),
        "embedded JSON must not contain raw `<`: {raw_json}"
    );
    let parsed = faro_engine::json::parse_json(raw_json)
        .unwrap_or_else(|e| panic!("embedded CEX JSON must be RFC 8259 valid: {e}\n{raw_json}"));
    let arr = parsed.as_array().expect("cex array");
    let steps = arr[0]
        .get("steps")
        .and_then(faro_engine::json::JsonValue::as_array)
        .expect("steps");
    assert!(
        steps.iter().any(|st| {
            st.get("svg_step_id")
                .and_then(faro_engine::json::JsonValue::as_str)
                == Some("App::CexEsc::run.s1")
        }),
        "CEX scrubber step must resolve non-null svg_step_id `App::CexEsc::run.s1`: {raw_json}"
    );
}

#[test]
fn r2_ide_set_roots_eviction_and_pool_nonexistent_cli_roots_fail_closed() {
    let root = temp_dir("r2_roots");
    let ws_root = root.join("ws");
    let cat_dir = ws_root.join("cat");
    fs::create_dir_all(cat_dir.join("src/app")).expect("mkdir");
    fs::write(
        cat_dir.join("faro.toml"),
        "[catalog]\nname = \"evict-cat\"\nfaro = \"0.2\"\nroot = \"src\"\n\n[libs]\nstd = \"0.2\"\n",
    )
    .expect("toml");
    let a_path = cat_dir.join("src/app/a.faro");
    let b_path = cat_dir.join("src/app/b.faro");
    fs::write(
        &a_path,
        "faro 0.2\nnamespace App::A\npub component svc {\n    pub port ping()\n}\n",
    )
    .expect("a");
    let b_src = "faro 0.2\nnamespace App::B\nimport App::A as A\npub component cli {\n    pub port run()\n}\npub flow f for cli.run {\n    steps {\n        s1: A::svc.ping()\n    }\n}\n";
    fs::write(&b_path, b_src).expect("b");

    // 1. IDE initially resolves cross-file `A::svc.ping` inside `ws_root`.
    let mut ide = IdeWorkspace::new(vec![ws_root]);
    ide.open_document(&b_path, 1, b_src.to_owned());
    let ping_off = b_src.find("ping").expect("ping");
    let ping_pos = SourceMap::new(b_src).byte_to_utf16(b_src, ping_off + 2);
    assert!(
        ide.definition(&b_path, ping_pos).is_some(),
        "definition should resolve inside configured root"
    );

    // 2. Removing all workspace roots (`set_roots(vec![])`) evicts cached catalogs and fails
    // closed instead of falling back to unrestricted discovery.
    ide.set_roots(Vec::new());
    assert!(
        ide.definition(&b_path, ping_pos).is_none(),
        "after set_roots(empty), cached catalogs must be evicted and cross-file def must fail closed"
    );

    // 3. WorkbenchPool with nonexistent `cli_roots` must fail closed (never fall back to CWD).
    let missing_root = root.join("does_not_exist");
    let mut pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![missing_root],
        ..PoolConfig::default()
    });
    let res = pool.resolve_session_with_cwd(None, &cat_dir);
    assert!(
        res.is_err(),
        "WorkbenchPool with nonexistent cli_roots must fail closed instead of discovering CWD"
    );

    let _ = fs::remove_dir_all(&root);
}

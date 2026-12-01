//! Blocking Must-Fail integration tests (#2 catalogs half, #6, #7, #8) for
//! `Catalog::discover_under`, `Catalog::resolve_within_roots`, `WorkbenchPool`, and
//! `faro_what_if` empty-ops audit mode + `E_PARSE`/`E_LEX_*` `line:col` spans.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use faro_engine::catalog::Catalog;
use faro_engine::json::{JsonValue, parse_json};
use faro_engine::query::pool::{
    MIN_CATALOGS_JSON_TOKENS, MIN_CATALOGS_LINE_TOKENS, PoolConfig, WorkbenchPool,
    render_single_catalog,
};
use faro_engine::query::what_if::{WhatIfDepth, WhatIfRequest};
use faro_engine::query::{OutputFormat, WorkbenchSession, estimate_tokens};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn fresh_temp_dir(label: &str) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("faro_pool_{label}_{}_{seq}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write_clean_catalog(dir: &Path, name: &str, ns: &str, rel_file: &str) {
    fs::create_dir_all(
        dir.join(".faro").join(
            Path::new(rel_file)
                .parent()
                .unwrap_or_else(|| Path::new("")),
        ),
    )
    .expect("create .faro dirs");
    fs::write(
        dir.join("faro.toml"),
        format!("[catalog]\nname = \"{name}\"\nfaro = \"0.1\"\nroot = \".faro\"\n\n[libs]\nstd = \"0.1\"\n"),
    )
    .expect("write faro.toml");
    let src = format!(
        "faro 0.1\nnamespace {ns}\ndescription \"Test catalog {name}.\"\n\npub component api {{\n  pub port ping() -> Unit\n    effects [pure]\n    atomic none\n  {{\n    description \"Ping.\"\n  }}\n}}\n"
    );
    fs::write(dir.join(".faro").join(rel_file), src).expect("write .faro file");
}

/// Must-Fail #2 (catalogs half): `render_catalogs` enforces `MIN_CATALOGS_*_TOKENS`, guarantees
/// `tokens_used <= max_tokens` in both `line` and `json`, includes `tok=` in line header, and
/// separates `discovery_truncated` from `output_truncated`.
#[test]
fn catalogs_budget_and_line_json_parity() {
    let base = fresh_temp_dir("budget");
    let repo_a = base.join("repo_a");
    let repo_b = base.join("repo_b");
    let repo_c = base.join("repo_c");
    write_clean_catalog(&repo_a, "alpha_svc", "App::Alpha", "app/alpha.faro");
    write_clean_catalog(&repo_b, "beta_svc", "App::Beta", "app/beta.faro");
    fs::create_dir_all(&repo_c).expect("repo_c");

    let pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![repo_a, repo_b, repo_c],
        ..PoolConfig::default()
    });

    // Below minimum budget -> budget_error
    let bad_line = pool.render_catalogs(false, MIN_CATALOGS_LINE_TOKENS - 1, OutputFormat::Line);
    assert!(bad_line.budget_error);
    assert!(bad_line.rendered.contains("E_BUDGET"));

    let bad_json = pool.render_catalogs(false, MIN_CATALOGS_JSON_TOKENS - 1, OutputFormat::Json);
    assert!(bad_json.budget_error);
    let bj = parse_json(&bad_json.rendered).expect("valid budget JSON");
    assert_eq!(bj.get("error").and_then(|v| v.as_str()), Some("E_BUDGET"));

    // Generous budget: both line and json succeed cleanly with tok= header and parity fields.
    let ok_line = pool.render_catalogs(false, 1000, OutputFormat::Line);
    assert!(!ok_line.budget_error);
    assert!(!ok_line.output_truncated);
    assert!(!ok_line.discovery_truncated);
    assert!(ok_line.rendered.contains("tok="));
    assert!(ok_line.rendered.contains("discovery_truncated=false"));
    assert!(ok_line.rendered.contains("output_truncated=false"));
    assert!(ok_line.rendered.contains("HINT No faro.toml found"));

    let ok_json = pool.render_catalogs(false, 1000, OutputFormat::Json);
    assert!(!ok_json.budget_error);
    let jv = parse_json(&ok_json.rendered).expect("valid catalogs JSON");
    assert_eq!(
        jv.get("catalogs")
            .and_then(|v| v.as_array())
            .map(<[faro_engine::json::JsonValue]>::len),
        Some(2)
    );
    assert_eq!(
        jv.get("roots_pending").and_then(JsonValue::as_bool),
        Some(false)
    );
    assert_eq!(
        jv.get("discovery_truncated").and_then(JsonValue::as_bool),
        Some(false)
    );
    assert_eq!(
        jv.get("output_truncated").and_then(JsonValue::as_bool),
        Some(false)
    );

    // Tight budget (180 tokens): must trim cleanly so tokens_used <= 180 in BOTH line and json.
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let tight = pool.render_catalogs(false, 180, fmt);
        assert!(!tight.budget_error);
        assert!(
            tight.tokens_used <= 180,
            "tokens_used={} > 180 for {fmt:?}: {}",
            tight.tokens_used,
            tight.rendered
        );
        assert_eq!(estimate_tokens(&tight.rendered), tight.tokens_used);
        if fmt == OutputFormat::Json {
            let v = parse_json(&tight.rendered).expect("valid tight catalogs JSON");
            assert_eq!(
                v.get("output_truncated").and_then(JsonValue::as_bool),
                Some(true)
            );
        }
    }

    // Synthetic in-memory single session renders cleanly via `render_single_catalog`.
    let synth = Catalog::from_sources(
        "mem_cat",
        &[(
            "app/mem.faro",
            "faro 0.1\nnamespace App::Mem\npub component c {\n  pub port p() -> Unit effects [pure] atomic none\n}\n",
        )],
    );
    let synth_sess = WorkbenchSession::new(synth);
    let single_res = render_single_catalog(&synth_sess, 400, OutputFormat::Json);
    assert!(!single_res.budget_error);
    let sj = parse_json(&single_res.rendered).expect("valid single JSON");
    assert_eq!(
        sj.get("catalogs")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|c| c.get("path"))
            .and_then(|v| v.as_str()),
        Some("<in-memory>")
    );

    let _ = fs::remove_dir_all(&base);
}

/// Must-Fail #6: `Catalog::resolve_within_roots`, `Catalog::load`, and `Catalog::discover_under`
/// block upward parent traversal, external symlinks, and escaping `manifest.root`.
#[test]
#[allow(clippy::too_many_lines)]
fn resolve_and_discover_block_upward_symlink_and_manifest_root_escape() {
    let base = fresh_temp_dir("escape");
    // Parent directory has a faro.toml; child `repo_a` does NOT.
    write_clean_catalog(&base, "parent_cat", "App::Parent", "app/parent.faro");
    let repo_a = base.join("repo_a");
    fs::create_dir_all(&repo_a).expect("repo_a");

    // External secret catalog outside `repo_a`.
    let secret = fresh_temp_dir("secret_outside");
    write_clean_catalog(&secret, "secret_cat", "App::Secret", "app/secret.faro");

    // 1. Upward traversal escape: candidate inside `repo_a` finds parent `base/faro.toml` -> E_OUTSIDE_ROOTS.
    let err_up = Catalog::resolve_within_roots(&repo_a, std::slice::from_ref(&repo_a))
        .expect_err("must reject parent faro.toml outside allowed root");
    assert_eq!(err_up.code, "E_OUTSIDE_ROOTS");

    // 2. Symlink escape (Unix): `repo_a/link -> secret`.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let link_path = repo_a.join("link");
        symlink(&secret, &link_path).expect("create symlink");

        let err_sym = Catalog::resolve_within_roots(&link_path, std::slice::from_ref(&repo_a))
            .expect_err("must reject external symlink target");
        assert_eq!(err_sym.code, "E_OUTSIDE_ROOTS");

        // `discover_under` must NOT leak `secret_cat` through `repo_a/link`.
        let disc = Catalog::discover_under(std::slice::from_ref(&repo_a), 4, 1000);
        assert!(
            disc.catalogs.is_empty(),
            "discover_under leaked external catalog through symlink: {:?}",
            disc.catalogs
        );
    }

    // 3. `manifest.root = "../../..."` escape.
    let repo_b = base.join("repo_b");
    fs::create_dir_all(&repo_b).expect("repo_b");
    fs::write(
        repo_b.join("faro.toml"),
        "[catalog]\nname = \"evil\"\nfaro = \"0.1\"\nroot = \"../.faro\"\n",
    )
    .expect("write evil faro.toml");

    let err_root = Catalog::resolve_within_roots(&repo_b, std::slice::from_ref(&repo_b))
        .expect_err("must reject escaping manifest.root");
    assert_eq!(err_root.code, "E_OUTSIDE_ROOTS");
    let load_err = Catalog::load(&repo_b).expect_err("Catalog::load must reject escaping root");
    assert!(
        load_err.contains("escapes"),
        "unexpected load_err: {load_err}"
    );

    // 4. Symlinked `.faro -> secret/.faro` escape inside `repo_c`.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let repo_c = base.join("repo_c");
        fs::create_dir_all(&repo_c).expect("repo_c");
        fs::write(
            repo_c.join("faro.toml"),
            "[catalog]\nname = \"symroot\"\nfaro = \"0.1\"\nroot = \".faro\"\n",
        )
        .expect("write symroot faro.toml");
        symlink(secret.join(".faro"), repo_c.join(".faro")).expect("symlink .faro");

        let err_symlink_root =
            Catalog::resolve_within_roots(&repo_c, std::slice::from_ref(&repo_c))
                .expect_err("must reject symlinked .faro escaping catalog");
        assert_eq!(err_symlink_root.code, "E_OUTSIDE_ROOTS");
        assert!(Catalog::load(&repo_c).is_err());

        // 4b. Nested symlinked subdir & symlinked .faro file inside `.faro/` must be rejected.
        let repo_nested_dir = base.join("repo_nested_dir");
        write_clean_catalog(&repo_nested_dir, "nd", "App::Nd", "app/nd.faro");
        symlink(
            secret.join(".faro"),
            repo_nested_dir.join(".faro/escaped_sub"),
        )
        .expect("symlink nested dir");
        assert!(
            Catalog::load(&repo_nested_dir)
                .expect_err("must reject escaped nested dir inside .faro")
                .contains("escapes")
        );

        let repo_nested_file = base.join("repo_nested_file");
        write_clean_catalog(&repo_nested_file, "nf", "App::Nf", "app/nf.faro");
        symlink(
            secret.join(".faro/app/secret.faro"),
            repo_nested_file.join(".faro/app/leak.faro"),
        )
        .expect("symlink nested .faro file");
        assert!(
            Catalog::load(&repo_nested_file)
                .expect_err("must reject escaped .faro file symlink")
                .contains("escapes")
        );

        // 4c. Symlink cycle inside `.faro/` must not stack-overflow Catalog::load.
        let repo_cycle = base.join("repo_cycle");
        write_clean_catalog(&repo_cycle, "cyc", "App::Cyc", "app/cyc.faro");
        symlink(repo_cycle.join(".faro"), repo_cycle.join(".faro/loop_back"))
            .expect("symlink cycle in .faro");
        assert!(Catalog::load(&repo_cycle).is_ok());
    }

    // 4d. Multi-root relative `../` escape returns E_OUTSIDE_ROOTS (not E_AMBIGUOUS_CATALOG),
    // and identical canonical targets deduplicate cleanly.
    let rel_parent = fresh_temp_dir("rel_multi");
    let ra = rel_parent.join("ra");
    let rb = rel_parent.join("rb");
    let rc_outside = rel_parent.join("rc_outside");
    write_clean_catalog(&ra, "ra_cat", "App::Ra", "app/ra.faro");
    write_clean_catalog(&rb, "rb_cat", "App::Rb", "app/rb.faro");
    write_clean_catalog(&rc_outside, "rc_cat", "App::Rc", "app/rc.faro");
    let mut rel_pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![ra, rb],
        ..PoolConfig::default()
    });
    let rel_esc = rel_pool
        .resolve_session(Some("../rc_outside"))
        .expect_err("relative .. escape must fail");
    assert_eq!(rel_esc.code, "E_OUTSIDE_ROOTS");
    let rel_dedup = rel_pool
        .resolve_session(Some("../rb"))
        .expect("deduplicated relative sibling inside roots must resolve");
    assert_eq!(rel_dedup.catalog().manifest.name, "rb_cat");
    let _ = fs::remove_dir_all(&rel_parent);

    // 5. Malformed faro.toml inside allowed root returns Ok(canon_cat) so Catalog::load reports E_CATALOG_LOAD.
    let repo_bad = base.join("repo_bad");
    fs::create_dir_all(&repo_bad).expect("repo_bad");
    fs::write(repo_bad.join("faro.toml"), "not valid toml\n").expect("write bad toml");
    assert!(Catalog::resolve_within_roots(&repo_bad, std::slice::from_ref(&repo_bad)).is_ok());

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&secret);
}

/// Must-Fail #7: Deterministic counter-LRU eviction in `WorkbenchPool`, stale deleted catalog
/// pruning, and brownfield broken -> vacuous -> clean audit via empty-ops `faro_what_if`.
#[test]
#[allow(clippy::too_many_lines)]
fn pool_lru_eviction_and_brownfield_broken_to_clean_audit() {
    let base = fresh_temp_dir("lru_brownfield");
    let r1 = base.join("r1");
    let r2 = base.join("r2");
    let r3 = base.join("r3");
    write_clean_catalog(&r1, "c1", "App::One", "app/one.faro");
    write_clean_catalog(&r2, "c2", "App::Two", "app/two.faro");
    write_clean_catalog(&r3, "c3", "App::Three", "app/three.faro");

    let c1 = fs::canonicalize(&r1).expect("canon r1");
    let c2 = fs::canonicalize(&r2).expect("canon r2");
    let c3 = fs::canonicalize(&r3).expect("canon r3");

    let mut pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![base.clone()],
        max_sessions: 2,
        ..PoolConfig::default()
    });

    // Touch r1, then r2, then r1 again -> r2 is LRU and must be evicted when r3 loads.
    assert!(pool.resolve_session(Some(r1.to_str().unwrap())).is_ok());
    assert!(pool.resolve_session(Some(r2.to_str().unwrap())).is_ok());
    assert!(pool.resolve_session(Some(r1.to_str().unwrap())).is_ok());
    assert!(pool.resolve_session(Some(r3.to_str().unwrap())).is_ok());
    assert_eq!(pool.cached_catalog_dirs(), vec![c1.clone(), c3]);
    assert!(!pool.cached_catalog_dirs().contains(&c2));

    // Delete r3/faro.toml -> next resolve prunes r3 from cache.
    fs::remove_file(r3.join("faro.toml")).expect("delete faro.toml");
    let deleted_err = pool
        .resolve_session(Some(r3.to_str().unwrap()))
        .expect_err("deleted catalog must fail");
    assert_eq!(deleted_err.code, "E_NO_CATALOG");
    assert_eq!(pool.cached_catalog_dirs(), vec![c1]);

    // Brownfield hot onboarding in a fresh directory inside `base` created AFTER pool init.
    let brown = base.join("brownfield");
    fs::create_dir_all(brown.join(".faro/app")).expect("create brownfield dirs");
    fs::write(
        brown.join("faro.toml"),
        "[catalog]\nname = \"brown\"\nfaro = \"0.1\"\nroot = \".faro\"\n\n[libs]\nstd = \"0.1\"\n",
    )
    .expect("write brown faro.toml");
    // Step A: Write broken syntax (parse error on line 4).
    fs::write(
        brown.join(".faro/app/svc.faro"),
        "faro 0.1\nnamespace App::Svc\npub component api {\n  broken syntax here\n}\n",
    )
    .expect("write broken faro");

    let audit_req = WhatIfRequest {
        depth: WhatIfDepth::Prove,
        check_vacuity: true,
        include_preexisting: true,
        ..WhatIfRequest::default()
    };
    let sess = pool
        .resolve_session(Some(brown.to_str().unwrap()))
        .expect("resolve brownfield");
    let r_broken = sess.what_if(&audit_req);
    assert_eq!(r_broken.variants.len(), 1);
    let parse_f = r_broken.variants[0]
        .findings
        .iter()
        .find(|f| f.code == "E_PARSE")
        .expect("E_PARSE finding must be surfaced, not hidden");
    assert!(
        parse_f.location.starts_with("app/svc.faro:4:"),
        "expected line:col on E_PARSE, got `{}`",
        parse_f.location
    );

    // Step B: Write lexer error (unterminated string on line 3).
    fs::write(
        brown.join(".faro/app/svc.faro"),
        "faro 0.1\nnamespace App::Svc\ndescription \"unterminated\n",
    )
    .expect("write lex error");
    let r_lex = sess.what_if(&audit_req);
    let lex_f = r_lex.variants[0]
        .findings
        .iter()
        .find(|f| f.code.starts_with("E_LEX_"))
        .expect("E_LEX_* finding must be surfaced");
    assert!(
        lex_f.location.starts_with("app/svc.faro:3:"),
        "expected line:col on E_LEX_*, got `{}`",
        lex_f.location
    );

    // Step C: Write syntactically valid catalog with a vacuous invariant.
    let vacuous_src = "\
faro 0.1
namespace App::Svc
use std::props::bounded_counter

internal datastore db: kv(
  consistency: strong(assumes: A_db),
  commit_outcome: known_rollback(assumes: A_db)
)

assumptions {
  internal A_db: \"DB atomic.\"
  internal A_nc: \"No crash.\"
}

internal schema items @ db (owner: store, partition: id) {
  id: Text(1..32, bytes) @pk
  status: Enum['Init', 'Done']
}

pub invariant vacuous_inv by [api] always =
  bounded_counter(M.writes, 0..3)

internal component store modifies [items] {
  internal machine M(partition: id, stored_in: items.status, absent: 'Init', initial: 'Init') {
    ghost counter writes: Int(0..3) = 0
    t_go: 'Init' -> 'Done' via go delta(writes: +1)
  }

  internal port go(id: Text(1..32, bytes)) -> Unit
    effects [reads(items), writes(items)]
    atomic db_txn(db)
}

pub component api deps [store] {
  pub port run(id: Text(1..32, bytes)) -> Unit atomic none
}

flow f: exemplary for api.run {
  concurrency(partition_key: id, conflicts: [f], max_actors: 1, crash_model: none(assumes: A_nc), assumes: *)
  enforces [vacuous_inv]
  steps {
    s1: store.go(id: req.id) -> ok()
  }
}
";
    fs::write(brown.join(".faro/app/svc.faro"), vacuous_src).expect("write vacuous faro");
    let r_vac = sess.what_if(&audit_req);
    assert!(
        r_vac.variants[0]
            .findings
            .iter()
            .any(|f| f.code == "W_VACUOUS_INVARIANT"),
        "expected W_VACUOUS_INVARIANT in audit findings: {:?}",
        r_vac.variants[0].findings
    );

    // Step D: Replace with clean catalog -> 0 findings!
    write_clean_catalog(&brown, "brown", "App::Svc", "app/svc.faro");
    let r_clean = sess.what_if(&audit_req);
    assert!(
        r_clean.variants[0].findings.is_empty(),
        "expected clean audit, got: {:?}",
        r_clean.variants[0].findings
    );

    let _ = fs::remove_dir_all(&base);
}

/// Must-Fail #8: Symlink cycles, `max_entries` discovery cap honesty, malformed sibling manifest
/// resilience, and unrooted nested-subdir / `$HOME` guard.
#[test]
#[allow(clippy::too_many_lines)]
fn discovery_bounds_symlink_cycle_and_unrooted_home_guard() {
    let base = fresh_temp_dir("disc_bounds");
    let good = base.join("good_repo");
    write_clean_catalog(&good, "good_cat", "App::Good", "app/good.faro");

    // Malformed sibling (missing `.faro` root dir).
    let broken = base.join("broken_repo");
    fs::create_dir_all(&broken).expect("broken dir");
    fs::write(
        broken.join("faro.toml"),
        "[catalog]\nname = \"broken\"\nfaro = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("write broken faro.toml");

    // Symlink cycle inside `cyc_dir`.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let cyc = base.join("cyc_dir");
        fs::create_dir_all(cyc.join("sub")).expect("cyc sub");
        symlink(&cyc, cyc.join("sub/loop")).expect("symlink cycle");
    }

    // Full walk terminates despite cycle and captures both good and malformed sibling.
    let disc = Catalog::discover_under(std::slice::from_ref(&base), 6, 10_000);
    assert!(!disc.truncated);
    assert_eq!(disc.catalogs.len(), 2);
    let broken_cat = disc
        .catalogs
        .iter()
        .find(|c| c.name.as_deref() == Some("broken"))
        .expect("broken sibling reported");
    assert!(broken_cat.manifest_error.is_some());

    // Tight `max_entries` cap triggers honest `truncated = true`, `unknown_reason = Some("discovery_cap")`
    // without buffering all entries of a wide flat directory, and `resolve_session(None)` fails
    // closed with `E_DISCOVERY_INCOMPLETE` instead of silently auto-selecting a sole discovered catalog.
    let wide = fresh_temp_dir("disc_wide");
    write_clean_catalog(&wide, "wide_root_cat", "App::Wide", "app/wide.faro");
    for idx in 0..50 {
        fs::create_dir_all(wide.join(format!("dir_{idx:02}"))).expect("wide dir");
    }
    let capped = Catalog::discover_under(std::slice::from_ref(&wide), 4, 5);
    assert!(capped.truncated);
    assert_eq!(capped.unknown_reason, Some("discovery_cap"));
    assert!(capped.scanned_entries <= 5);
    assert_eq!(capped.catalogs.len(), 1);

    let mut capped_pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![wide.clone()],
        max_discovery_entries: 5,
        ..PoolConfig::default()
    });
    let incomplete_err = capped_pool
        .resolve_session(None)
        .expect_err("incomplete discovery must not silently auto-select sole catalog");
    assert_eq!(incomplete_err.code, "E_DISCOVERY_INCOMPLETE");
    assert_eq!(incomplete_err.candidates.len(), 1);
    // Explicit `catalog` still succeeds even when broad discovery would be capped.
    let explicit_sess = capped_pool
        .resolve_session(Some(wide.to_str().expect("utf8")))
        .expect("explicit catalog must still resolve");
    assert_eq!(explicit_sess.catalog().manifest.name, "wide_root_cat");

    // Incomplete scan with 0 catalogs suppresses onboarding hint (`No faro.toml found` / `reverse_engineer`).
    let wide_no_root_cat = fresh_temp_dir("disc_wide_empty");
    for idx in 0..20 {
        fs::create_dir_all(wide_no_root_cat.join(format!("dir_{idx:02}"))).expect("wide empty dir");
    }
    let wide_empty_pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![wide_no_root_cat.clone()],
        max_discovery_entries: 5,
        ..PoolConfig::default()
    });
    let trunc_render = wide_empty_pool.render_catalogs(false, 1000, OutputFormat::Line);
    assert!(trunc_render.discovery_truncated);
    assert!(!trunc_render.rendered.contains("No faro.toml found"));
    assert!(!trunc_render.rendered.contains("reverse_engineer"));
    assert!(
        trunc_render
            .rendered
            .contains("Discovery was incomplete (discovery_cap)")
    );
    let _ = fs::remove_dir_all(&wide_no_root_cat);

    // Depth-limited discovery with 1 shallow catalog and 1 deeper catalog marks `discovery_depth_cap`
    // and fails closed (`E_DISCOVERY_INCOMPLETE`) on omitted `catalog`.
    let depth_root = fresh_temp_dir("disc_depth");
    write_clean_catalog(
        &depth_root,
        "shallow_cat",
        "App::Shallow",
        "app/shallow.faro",
    );
    let deep_cat = depth_root.join("level1/level2");
    write_clean_catalog(&deep_cat, "deep_cat", "App::Deep", "app/deep.faro");

    let depth_disc = Catalog::discover_under(std::slice::from_ref(&depth_root), 1, 1000);
    assert!(depth_disc.truncated);
    assert_eq!(depth_disc.unknown_reason, Some("discovery_depth_cap"));
    assert_eq!(depth_disc.catalogs.len(), 1);

    let mut depth_pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![depth_root.clone()],
        max_discovery_depth: 1,
        ..PoolConfig::default()
    });
    let depth_err = depth_pool
        .resolve_session(None)
        .expect_err("depth-limited scan must not silently auto-select shallow catalog");
    assert_eq!(depth_err.code, "E_DISCOVERY_INCOMPLETE");
    assert!(depth_err.message.contains("discovery_depth_cap"));
    let depth_cats = depth_pool.render_catalogs(false, 1000, OutputFormat::Line);
    assert!(depth_cats.discovery_truncated);
    assert!(depth_cats.rendered.contains("reason=discovery_depth_cap"));
    assert!(
        depth_cats
            .rendered
            .contains("Discovery was incomplete (discovery_depth_cap)")
    );
    let _ = fs::remove_dir_all(&depth_root);

    // Positional `default_catalog` succeeds on omitted `catalog` even when the repository has
    // ordinary directories deeper than `max_discovery_depth`, and stays pinned (never silently
    // switching to another discoverable catalog) if its `faro.toml` disappears.
    let pos_root = fresh_temp_dir("pos_default_cat");
    write_clean_catalog(&pos_root, "pos_cat", "App::Pos", "app/pos.faro");
    let pos_nested = pos_root.join("nested");
    write_clean_catalog(
        &pos_nested,
        "pos_nested_cat",
        "App::PosNested",
        "app/nested.faro",
    );
    fs::create_dir_all(pos_root.join("src/a/b/c/d/e/f/g/h")).expect("deep ordinary dirs");
    let mut pos_pool = WorkbenchPool::new(&PoolConfig {
        default_catalog: Some(pos_root.clone()),
        max_discovery_depth: 1,
        ..PoolConfig::default()
    });
    let pos_sess = pos_pool
        .resolve_session(None)
        .expect("explicit positional default_catalog must not fail on deep repository dirs");
    assert_eq!(pos_sess.catalog().manifest.name, "pos_cat");
    // Deleting `faro.toml` must error with `E_NO_CATALOG` rather than silently switching to `nested`
    // (even when `max_discovery_depth` would easily discover `nested`).
    let mut pinned_pool = WorkbenchPool::new(&PoolConfig {
        default_catalog: Some(pos_root.clone()),
        max_discovery_depth: 10,
        ..PoolConfig::default()
    });
    fs::remove_file(pos_root.join("faro.toml")).expect("remove faro.toml");
    let after_del = pinned_pool
        .resolve_session(None)
        .expect_err("deleted default_catalog must stay pinned and error instead of switching");
    assert_eq!(after_del.code, "E_NO_CATALOG");
    assert!(after_del.message.contains("faro.toml"));
    // Explicit `catalog` still targets `nested` cleanly when asked directly.
    let nested_sess = pinned_pool
        .resolve_session(Some(pos_nested.to_str().expect("utf8")))
        .expect("explicit nested catalog still resolves");
    assert_eq!(nested_sess.catalog().manifest.name, "pos_nested_cat");

    // Unavailable `default_catalog` at pool initialization stays pinned and never falls back to
    // discovering an alternate root or crawling `cwd`.
    let missing_default = pos_root.join("does_not_exist_at_init");
    let mut missing_with_alt = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![pos_nested.clone()],
        default_catalog: Some(missing_default.clone()),
        ..PoolConfig::default()
    });
    let missing_err = missing_with_alt
        .resolve_session(None)
        .expect_err("unavailable default_catalog must not silently select alternate root");
    assert_eq!(missing_err.code, "E_NO_CATALOG");
    assert!(missing_err.message.contains("does_not_exist_at_init"));
    let alt_sess = missing_with_alt
        .resolve_session(Some(pos_nested.to_str().expect("utf8")))
        .expect("explicit alternate root catalog still resolves");
    assert_eq!(alt_sess.catalog().manifest.name, "pos_nested_cat");

    let mut missing_only = WorkbenchPool::new(&PoolConfig {
        default_catalog: Some(missing_default),
        ..PoolConfig::default()
    });
    assert!(missing_only.is_rooted());
    let missing_cwd_err = missing_only
        .resolve_session_with_cwd(None, &pos_nested, None)
        .expect_err("unavailable default_catalog must not fall back to unrooted cwd");
    assert_eq!(missing_cwd_err.code, "E_NO_CATALOG");
    let _ = fs::remove_dir_all(&pos_root);

    // Overlapping roots (`parent` + `nested_root`): `nested_root` is explored from depth 0,
    // finding a catalog within `max_depth` of `nested_root` with `truncated == false`.
    let overlap_parent = fresh_temp_dir("overlap_roots");
    let overlap_nested = overlap_parent.join("a/b");
    let overlap_cat = overlap_nested.join("c/d");
    write_clean_catalog(&overlap_cat, "nested_cat", "App::Nested", "app/nested.faro");
    let overlap_disc =
        Catalog::discover_under(&[overlap_parent.clone(), overlap_nested.clone()], 2, 1000);
    assert!(
        !overlap_disc.truncated,
        "overlapping nested root should cover depth-2 catalog without truncation: {overlap_disc:?}"
    );
    assert_eq!(overlap_disc.unknown_reason, None);
    assert_eq!(overlap_disc.catalogs.len(), 1);
    assert_eq!(overlap_disc.catalogs[0].name.as_deref(), Some("nested_cat"));
    let mut overlap_pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![overlap_parent.clone(), overlap_nested],
        max_discovery_depth: 2,
        ..PoolConfig::default()
    });
    let overlap_sess = overlap_pool
        .resolve_session(None)
        .expect("overlapping roots must resolve unique nested catalog cleanly");
    assert_eq!(overlap_sess.catalog().manifest.name, "nested_cat");
    let _ = fs::remove_dir_all(&overlap_parent);

    // Symlink at `max_depth` pointing to a directory covered via a shallower or equal-depth path
    // must NOT spuriously mark discovery incomplete.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let sym_root = fresh_temp_dir("depth_symlink");
        let shallow_target = sym_root.join("z_target");
        write_clean_catalog(
            &shallow_target,
            "sym_target",
            "App::SymTarget",
            "app/sym.faro",
        );
        let same_depth_target = sym_root.join("z_branch/leaf_target");
        fs::create_dir_all(&same_depth_target).expect("same_depth_target");
        let deep_holder = sym_root.join("a/b");
        fs::create_dir_all(&deep_holder).expect("deep_holder");
        // `a/b` sorts lexicographically before `z_target` and `z_branch`, yet BFS visits depth 1
        // and enqueues depth 2 before processing any depth-2 children.
        symlink(&shallow_target, deep_holder.join("link_shallow")).expect("link shallow");
        symlink(&same_depth_target, deep_holder.join("link_same")).expect("link same");

        let sym_disc = Catalog::discover_under(std::slice::from_ref(&sym_root), 2, 1000);
        assert!(
            !sym_disc.truncated,
            "symlinks to already-covered directories must not truncate: {sym_disc:?}"
        );
        assert_eq!(sym_disc.unknown_reason, None);
        assert_eq!(sym_disc.catalogs.len(), 1);
        assert_eq!(sym_disc.catalogs[0].name.as_deref(), Some("sym_target"));

        let mut sym_pool = WorkbenchPool::new(&PoolConfig {
            cli_roots: vec![sym_root.clone()],
            max_discovery_depth: 2,
            ..PoolConfig::default()
        });
        let sym_sess = sym_pool
            .resolve_session(None)
            .expect("covered symlinks at depth cap must still auto-select unique catalog");
        assert_eq!(sym_sess.catalog().manifest.name, "sym_target");
        let _ = fs::remove_dir_all(&sym_root);
    }

    // Unrooted U1 behavior:
    // (a) Nested subdir inside `good_repo` finds parent `good_cat` immediately via `find_dir`.
    let nested = good.join("src/handlers");
    fs::create_dir_all(&nested).expect("nested");
    let mut unrooted_pool = WorkbenchPool::new(&PoolConfig::default());
    let (disc_nested, _) = unrooted_pool.discover_catalogs_with_cwd(&nested, None);
    assert_eq!(disc_nested.catalogs.len(), 1);
    assert_eq!(disc_nested.catalogs[0].name.as_deref(), Some("good_cat"));
    let sess = unrooted_pool
        .resolve_session_with_cwd(None, &nested, None)
        .expect("unrooted nested subdir finds parent catalog");
    assert_eq!(sess.catalog().manifest.name, "good_cat");

    // (b) When `cwd == $HOME`, unrooted `faro_catalogs` skips recursive crawl and emits hint.
    let fake_home = fresh_temp_dir("fake_home");
    let child_repo = fake_home.join("nested_project");
    write_clean_catalog(&child_repo, "hidden_under_home", "App::H", "app/h.faro");
    let res_home = unrooted_pool.render_catalogs_for_cwd(
        false,
        1000,
        OutputFormat::Line,
        &fake_home,
        Some(&fake_home),
    );
    assert!(res_home.catalogs.is_empty(), "must not crawl $HOME");
    assert!(
        res_home.rendered.contains("Skipped recursive crawl"),
        "expected skip hint: {}",
        res_home.rendered
    );

    // Sole malformed catalog under a root -> `resolve_session(None)` returns `E_CATALOG_LOAD` (not `E_NO_CATALOG`).
    let mut broken_pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![broken],
        ..PoolConfig::default()
    });
    let err_sole = broken_pool
        .resolve_session(None)
        .expect_err("sole malformed catalog must error");
    assert_eq!(err_sole.code, "E_CATALOG_LOAD");

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&wide);
    let _ = fs::remove_dir_all(&fake_home);
}

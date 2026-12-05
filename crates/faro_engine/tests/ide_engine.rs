//! Behavioral & Must-Fail regression tests (#2–#6) for `faro_engine::ide` and `catalog/overlay`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use faro_engine::catalog::{Catalog, normalize_existing_ancestor};
use faro_engine::diag::{SourceMap, Utf16Position};
use faro_engine::ide::{DocumentSymbol, IdeWorkspace, SEMANTIC_TOKEN_TYPES};
use faro_engine::query::WorkbenchSession;
use faro_engine::query::patch::PatchSummary;
use faro_engine::query::propose::compute_structural_diff;

fn acme_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/acme-platform")
}

fn find_pos(src: &str, needle: &str, offset_in_needle: usize) -> Utf16Position {
    let idx = src
        .find(needle)
        .unwrap_or_else(|| panic!("needle not found: {needle}"));
    let sm = SourceMap::new(src);
    sm.byte_to_utf16(src, idx + offset_in_needle)
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("faro_ide_test_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
#[allow(clippy::too_many_lines)]
fn overlay_standalone_duplicate_diff_invariance() {
    // (a) Unsaved overlay error on acme-platform checkout.faro + clear on fix.
    let checkout_path = acme_dir().join(".faro/app/commerce/checkout.faro");
    let orig_src = fs::read_to_string(&checkout_path).unwrap();
    let mut ws = IdeWorkspace::new(vec![acme_dir()]);
    let norm_checkout = normalize_existing_ancestor(&checkout_path);

    let open_diags = ws.open_document(&checkout_path, 1, orig_src.clone());
    assert!(
        open_diags.get(&norm_checkout).is_none_or(Vec::is_empty),
        "clean checkout.faro should have zero diagnostics: {open_diags:?}"
    );

    let broken = orig_src.replacen(
        "Auth::oauth_service.verifyAccessToken",
        "Auth::oauth_service.missingPortXYZ",
        1,
    );
    let bad_diags = ws.update_document(&checkout_path, 2, broken);
    let checkout_bad = bad_diags
        .get(&norm_checkout)
        .expect("broken overlay must emit diagnostics");
    assert!(
        checkout_bad.iter().any(|d| d.code == "E_UNRESOLVED_SYMBOL"),
        "expected E_UNRESOLVED_SYMBOL, got: {checkout_bad:?}"
    );

    let fixed_diags = ws.update_document(&checkout_path, 3, orig_src);
    assert_eq!(
        fixed_diags.get(&norm_checkout).map(Vec::as_slice),
        Some(&[][..]),
        "fixing overlay must publish empty [] to clear stale diagnostics"
    );

    // (b) Standalone scratch file outside any faro.toml emits zero E_NAMESPACE_PATH_MISMATCH.
    let scratch_path = std::env::temp_dir().join("faro_standalone_scratch.faro");
    let scratch_src = "faro 0.2\nnamespace App::Demo\n\npub type WidgetId = Int(1..100)\n";
    let standalone_diags = ws.open_document(&scratch_path, 1, scratch_src.to_owned());
    let norm_scratch = normalize_existing_ancestor(&scratch_path);
    assert!(
        standalone_diags
            .get(&norm_scratch)
            .is_none_or(Vec::is_empty),
        "standalone file must not emit E_NAMESPACE_PATH_MISMATCH: {standalone_diags:?}"
    );

    // Closing standalone file clears its diagnostics explicitly.
    let close_standalone = ws.close_document(&scratch_path);
    assert_eq!(
        close_standalone.get(&norm_scratch).map(Vec::as_slice),
        Some(&[][..])
    );

    // (c) Duplicate namespace overlay emits visible E_DUPLICATE_NAMESPACE & didClose restores disk.
    let dup_path = acme_dir().join(".faro/app/commerce/checkout_dup.faro");
    let dup_src = "faro 0.2\nnamespace App::Commerce::Checkout\n";
    let dup_diags = ws.open_document(&dup_path, 1, dup_src.to_owned());
    let norm_dup = normalize_existing_ancestor(&dup_path);
    let dup_list = dup_diags
        .get(&norm_dup)
        .expect("E_DUPLICATE_NAMESPACE must be published for duplicate overlay");
    let dup_err = dup_list
        .iter()
        .find(|d| d.code == "E_DUPLICATE_NAMESPACE")
        .expect("expected E_DUPLICATE_NAMESPACE");
    assert!(
        dup_err.range.end > dup_err.range.start,
        "zero-width Span(0,0) must be widened to a visible range: {:?}",
        dup_err.range
    );
    let after_close = ws.close_document(&dup_path);
    assert_eq!(
        after_close.get(&norm_dup).map(Vec::as_slice),
        Some(&[][..]),
        "closing unsaved duplicate overlay must clear diagnostics"
    );

    // (d) Comment & doc-comment insertion must not perturb semantic_digest or structural diff.
    let base_src = "\
faro 0.2
namespace App::Demo

relaxations {
  db_ok: \"Database is ACID.\"
}

[isolation: serializable(relaxed_by: db_ok), commit_outcome: known_rollback(relaxed_by: db_ok)]
datastore db: relational {
  [writable_by_components: [svc]]
  schema orders {
    [pk] id: Text(1..16, bytes)
  }
}

pub component svc {
  [pure]
  pub port ping()
}
";
    let shifted_src =
        format!("// Extra header comment line 1\n// Extra header comment line 2\n{base_src}");
    let base_cat = Catalog::from_sources("demo", &[("app/demo.faro", base_src)]);
    let shifted_cat = Catalog::from_sources("demo", &[("app/demo.faro", &shifted_src)]);

    assert_eq!(
        base_cat.semantic_digest(),
        shifted_cat.semantic_digest(),
        "comment shift must not alter semantic_digest"
    );
    let (diff, normative_count) =
        compute_structural_diff(&base_cat, &shifted_cat, &PatchSummary::default());
    assert_eq!(normative_count, 0);
    assert!(
        diff.add.is_empty() && diff.del.is_empty() && diff.modified.is_empty(),
        "comment shift must not produce structural diff entries: {diff:?}"
    );
    let diff_dir = temp_dir("comment_shift");
    fs::create_dir_all(diff_dir.join(".faro/app")).unwrap();
    fs::write(
        diff_dir.join("faro.toml"),
        "[catalog]\nname = \"shift\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .unwrap();
    let demo_path = diff_dir.join(".faro/app/demo.faro");
    fs::write(&demo_path, base_src).unwrap();
    let mut sess = WorkbenchSession::new(Catalog::load(&diff_dir).unwrap());
    let before_digest = sess.base_digest().to_owned();
    fs::write(&demo_path, &shifted_src).unwrap();
    let _ = sess.refresh_from_disk().unwrap();
    assert_eq!(sess.base_digest(), before_digest);
    let _ = fs::remove_dir_all(&diff_dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn completion_facade_visibility_and_tags() {
    let checkout_path = acme_dir().join(".faro/app/commerce/checkout.faro");
    let orig_src = fs::read_to_string(&checkout_path).unwrap();
    let mut ws = IdeWorkspace::new(vec![acme_dir()]);

    // Mid-edit incomplete `Auth::` inside checkout_flow.
    let auth_edit = orig_src.replacen("Auth::oauth_service.verifyAccessToken", "Auth::", 1);
    ws.open_document(&checkout_path, 1, auth_edit.clone());
    let auth_pos = find_pos(&auth_edit, "actor = Auth::", "actor = Auth::".len());
    let auth_items = ws.completions(&checkout_path, auth_pos);
    let auth_labels: Vec<&str> = auth_items.iter().map(|i| i.label.as_str()).collect();
    assert!(
        auth_labels.contains(&"oauth_service"),
        "got: {auth_labels:?}"
    );
    assert!(auth_labels.contains(&"UserId"), "got: {auth_labels:?}");
    assert!(auth_labels.contains(&"TokenPair"), "got: {auth_labels:?}");
    assert!(
        auth_labels.contains(&"VerifiedActor"),
        "got: {auth_labels:?}"
    );
    assert!(
        auth_labels.contains(&"CustomerTier"),
        "got: {auth_labels:?}"
    );
    assert!(auth_labels.contains(&"AccessToken"), "got: {auth_labels:?}");
    assert_eq!(auth_items, ws.completions(&checkout_path, auth_pos));

    // Member completion on `Auth::oauth_service.`
    let port_edit = orig_src.replacen(
        "Auth::oauth_service.verifyAccessToken",
        "Auth::oauth_service.",
        1,
    );
    ws.update_document(&checkout_path, 2, port_edit.clone());
    let port_pos = find_pos(
        &port_edit,
        "Auth::oauth_service.",
        "Auth::oauth_service.".len(),
    );
    let port_items = ws.completions(&checkout_path, port_pos);
    let port_labels: Vec<&str> = port_items.iter().map(|i| i.label.as_str()).collect();
    assert!(
        port_labels.contains(&"verifyAccessToken"),
        "expected verifyAccessToken, got: {port_labels:?}"
    );

    // `@` macro completion with explicit `text_edit`.
    let at_edit = format!("{orig_src}\n@tx");
    ws.update_document(&checkout_path, 3, at_edit.clone());
    let at_pos = find_pos(&at_edit, "@tx", 3);
    let at_items = ws.completions(&checkout_path, at_pos);
    assert!(
        at_items.iter().any(|i| i.label.contains("tx_rw")),
        "expected @tx_rw completion, got: {at_items:?}"
    );

    // Single-quoted tag completion.
    let single_quote_edit = format!("{orig_src}\n'He");
    ws.update_document(&checkout_path, 4, single_quote_edit.clone());
    let sq_pos = find_pos(&single_quote_edit, "\n'He", 4);
    let sq_items = ws.completions(&checkout_path, sq_pos);
    assert!(
        sq_items.iter().any(|i| i.text_edit.is_some()),
        "single-quoted tag completion should carry text_edit: {sq_items:?}"
    );

    // Synthetic pub-import facade over a `pub(parent)` symbol must NOT leak to outside namespace.
    let dir = temp_dir("facade_vis");
    fs::create_dir_all(dir.join(".faro/app/sec")).unwrap();
    fs::create_dir_all(dir.join(".faro/app/other")).unwrap();
    fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"facade\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .unwrap();
    fs::write(
        dir.join(".faro/app/sec/inner.faro"),
        "faro 0.2\nnamespace App::Sec::Inner\n\npub type PublicId = Int(1..10)\npub(parent) type ParentOnly = Int(1..10)\ntype SecretId = Int(1..10)\n",
    )
    .unwrap();
    fs::write(
        dir.join(".faro/app/sec/mod.faro"),
        "faro 0.2\nnamespace App::Sec\n\npub import App::Sec::Inner::{PublicId, ParentOnly}\n",
    )
    .unwrap();
    let caller_path = dir.join(".faro/app/other/caller.faro");
    let caller_src =
        "faro 0.2\nnamespace App::Other::Caller\n\nimport App::Sec as Sec\n\npub type X = Sec::\n";
    fs::write(&caller_path, caller_src).unwrap();

    let mut ws2 = IdeWorkspace::new(vec![dir.clone()]);
    ws2.open_document(&caller_path, 1, caller_src.to_owned());
    let pos2 = find_pos(caller_src, "Sec::", "Sec::".len());
    let sec_items = ws2.completions(&caller_path, pos2);
    let sec_labels: Vec<&str> = sec_items.iter().map(|i| i.label.as_str()).collect();
    assert!(sec_labels.contains(&"PublicId"), "got: {sec_labels:?}");
    assert!(
        !sec_labels.contains(&"ParentOnly"),
        "pub(parent) item must NOT leak through pub import facade: {sec_labels:?}"
    );
    assert!(
        !sec_labels.contains(&"SecretId"),
        "internal item must NOT leak: {sec_labels:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn semantic_tokens_sorted_non_overlapping_single_line() {
    let checkout_path = acme_dir().join(".faro/app/commerce/checkout.faro");
    let orig_src = fs::read_to_string(&checkout_path).unwrap();
    let rich_src =
        format!("/* outer /* nested */\nmultiline comment */\n{orig_src}\n// trailing\n");

    let mut ws = IdeWorkspace::new(vec![acme_dir()]);
    ws.open_document(&checkout_path, 1, rich_src.clone());
    let data = ws.semantic_tokens(&checkout_path);
    assert!(!data.is_empty());
    assert_eq!(data.len() % 5, 0);
    assert_tokens_valid(&data, &rich_src);

    // Syntactically broken buffer still yields non-empty valid tokens.
    let broken = "faro 0.2\nnamespace App::Broken\n/* multi\nline */ @tx_rw 'Tag' \"\"\"triple\nstr\"\"\" pub component {";
    ws.update_document(&checkout_path, 2, broken.to_owned());
    let broken_data = ws.semantic_tokens(&checkout_path);
    assert!(!broken_data.is_empty());
    assert_tokens_valid(&broken_data, broken);
}

fn assert_tokens_valid(data: &[u32], src: &str) {
    let line_lens: Vec<u32> = src
        .split('\n')
        .map(|l| u32::try_from(l.trim_end_matches('\r').encode_utf16().count()).unwrap())
        .collect();
    let mut line = 0u32;
    let mut start = 0u32;
    let mut prev_end: Option<(u32, u32)> = None;
    for chunk in data.chunks_exact(5) {
        let (dl, ds, len, tt, _mods) = (chunk[0], chunk[1], chunk[2], chunk[3], chunk[4]);
        line += dl;
        start = if dl == 0 { start + ds } else { ds };
        assert!(len > 0, "token length must be > 0");
        assert!(
            (tt as usize) < SEMANTIC_TOKEN_TYPES.len(),
            "token type index out of range: {tt}"
        );
        if let Some((pl, pe)) = prev_end {
            assert!(
                line > pl || (line == pl && start >= pe),
                "tokens must be strictly monotonic and non-overlapping"
            );
        }
        let max_col = line_lens.get(line as usize).copied().unwrap_or(0);
        assert!(
            start + len <= max_col,
            "token must not span past end of line {line}: start={start} len={len} max={max_col}"
        );
        prev_end = Some((line, start + len));
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn hover_definition_and_all_symbols_with_fallback() {
    let checkout_path = acme_dir().join(".faro/app/commerce/checkout.faro");
    let orig_src = fs::read_to_string(&checkout_path).unwrap();
    let mut ws = IdeWorkspace::new(vec![acme_dir()]);
    ws.open_document(&checkout_path, 1, orig_src.clone());

    // Hover & definition on cross-namespace `Auth::oauth_service.verifyAccessToken`.
    let call_pos = find_pos(
        &orig_src,
        "Auth::oauth_service.verifyAccessToken",
        "Auth::oauth_service.".len() + 3,
    );
    let hover = ws
        .hover(&checkout_path, call_pos)
        .expect("hover on verifyAccessToken");
    assert!(hover.markdown.contains("port verifyAccessToken"));
    assert!(hover.markdown.contains("```faro"));

    let def = ws
        .definition(&checkout_path, call_pos)
        .expect("definition on verifyAccessToken");
    assert!(
        def.path.ends_with("oauth.faro"),
        "expected oauth.faro, got: {}",
        def.path.display()
    );
    assert!(def.range.end > def.range.start);

    // Definition & hover on macro-synthesized `@message RawTelemetry` in pipeline/events.faro.
    let events_path = acme_dir().join(".faro/app/pipeline/events.faro");
    let events_src = fs::read_to_string(&events_path).unwrap();
    ws.open_document(&events_path, 1, events_src.clone());
    if let Some(idx) = events_src.find("RawTelemetry") {
        let sm = SourceMap::new(&events_src);
        let pos = sm.byte_to_utf16(&events_src, idx + 2);
        let m_def = ws.definition(&events_path, pos);
        assert!(
            m_def.is_some(),
            "macro-synthesized RawTelemetry should resolve via OriginSpan"
        );
        let m_hover = ws.hover(&events_path, pos);
        assert!(m_hover.is_some(), "macro hover should succeed");
    }

    // Multi-construct fixture covering all v0.2 TopEntryKind variants + parse-error last_good fallback.
    let fixture_path = std::env::temp_dir().join("faro_all_v02_constructs.faro");
    let fixture = r#"faro 0.2

/// Covers all v0.2 top-level constructs.
namespace App::AllKinds

use std::props::bounded_counter
use std::bus::message

relaxations {
  pg_acid: "Postgres ACID guarantees."
}

/// Primary SQL datastore.
[isolation: serializable(relaxed_by: pg_acid), commit_outcome: known_rollback(relaxed_by: pg_acid)]
datastore pg: relational {
  /// Items table.
  [writable_by_components: [worker]]
  schema items {
    [pk] id: Text(1..16, bytes)
    qty: Int(0..100)
    status: Enum['Empty', 'Full']
  }
}

/// Distinct item identifier.
pub type ItemId = distinct Text(1..16, bytes)

/// Item record struct.
pub struct ItemView {
  id: ItemId
  qty: Int(0..100)
}

/// Pure extern function.
extern fn calc(x: Int(0..10)) -> Int(0..20)

/// Item lock.
[per: pg.items.id, reentrant: false, rank: 1]
lock item_lock

/// Cleanup obligation.
obligation CleanupOb

/// Incoming feed.
[ordering: unordered]
source feed

/// Bounded counter invariant.
pub invariant qty_safe {
  bounded_counter(worker.ItemLife.edits, 0..1)
}

/// Worker service.
pub component worker {
  /// Item lifecycle.
  [per: pg.items.id, stored_in: pg.items.status, absent: 'Empty', initial: 'Empty']
  machine ItemLife {
    counter edits: Int(0..2) = 0
    t1: 'Empty' -> 'Full' on reserve { edits += 1 }
  }

  /// Reserves an item.
  [writes: [pg.items], atomic: db_txn(pg)]
  pub port reserve(id: ItemId) {
    returns {
      ok: void creates [CleanupOb],
      logic_err: ['Taken'],
    }
  }

  /// Releases an item.
  [compensation, writes: [pg.items], atomic: db_txn(pg)]
  pub port release(id: ItemId) {
    returns {
      ok: void discharges [CleanupOb],
    }
  }
}

/// Happy path reserve flow.
flow reserve_flow for worker.reserve {
  steps {
    s1: worker.reserve(id: input.id)
      catch {
        'Taken' => rethrow
      }
      return ok()
  }
}

/// Topic macro.
pub @message ItemTopic(delivery: at_least_once, relaxed_by: [pg_acid]) {
  payload: ItemId
}
"#;
    ws.open_document(&fixture_path, 1, fixture.to_owned());
    let syms = ws.document_symbols(&fixture_path);
    assert!(
        syms.len() >= 11,
        "expected all declaration symbols, got: {}",
        syms.len()
    );
    assert_symbol_invariants(&syms);

    let f_tokens = ws.semantic_tokens(&fixture_path);
    assert!(!f_tokens.is_empty());
    for target in [
        "pg",
        "pg_acid",
        "ItemId",
        "ItemView",
        "calc",
        "item_lock",
        "CleanupOb",
        "feed",
        "qty_safe",
        "worker",
        "ItemLife",
        "reserve_flow",
    ] {
        let p = find_pos(fixture, target, 1);
        assert!(
            ws.hover(&fixture_path, p).is_some(),
            "expected hover for `{target}`"
        );
    }

    // Break syntax and verify document_symbols falls back safely to paired `last_good`.
    ws.update_document(
        &fixture_path,
        2,
        "faro 0.2\nnamespace App::AllKinds\npub component broken {".to_owned(),
    );
    let fallback_syms = ws.document_symbols(&fixture_path);
    assert_eq!(fallback_syms.len(), syms.len());
    assert_symbol_invariants(&fallback_syms);
}

fn assert_symbol_invariants(syms: &[DocumentSymbol]) {
    for s in syms {
        assert!(
            s.selection_range.start >= s.range.start && s.selection_range.end <= s.range.end,
            "selection_range must be inside range for `{}`: range={:?}, sel={:?}",
            s.name,
            s.range,
            s.selection_range
        );
        assert_symbol_invariants(&s.children);
    }
}

#[test]
fn formatting_idempotent_and_safe_on_syntax_error() {
    let path = std::env::temp_dir().join("faro_fmt_test.faro");
    let mut ws = IdeWorkspace::new(Vec::new());

    let messy = "faro 0.2\nnamespace   App::Fmt\n\n\npub   type   Foo=Int(1..10)\n";
    ws.open_document(&path, 1, messy.to_owned());
    let edits = ws.format_document(&path);
    assert_eq!(edits.len(), 1);
    let formatted = edits[0].new_text.clone();
    assert_eq!(formatted, faro_engine::format_source(messy).unwrap());

    // Already canonical -> empty edits.
    ws.update_document(&path, 2, formatted);
    assert!(ws.format_document(&path).is_empty());

    // Broken syntax -> empty edits (never corrupts user buffer).
    ws.update_document(
        &path,
        3,
        "faro 0.2\nnamespace App::Fmt\npub type = ???".to_owned(),
    );
    assert!(ws.format_document(&path).is_empty());

    // Exercise `load_with_overlays` directly and `set_roots` / `reload_disk_catalogs`.
    let cat = Catalog::load_with_overlays(&acme_dir(), &BTreeMap::new()).unwrap();
    assert!(!cat.files.is_empty());
    ws.set_roots(vec![acme_dir()]);
    let _ = ws.reload_disk_catalogs();
}

#[test]
#[allow(clippy::too_many_lines)]
fn completions_imports_blocks_members_and_disk_reload() {
    let checkout_path = acme_dir().join(".faro/app/commerce/checkout.faro");
    let orig_src = fs::read_to_string(&checkout_path).unwrap();
    let mut ws = IdeWorkspace::new(vec![acme_dir()]);
    ws.open_document(&checkout_path, 1, orig_src.clone());

    // Hover & Go-to-Definition on namespace alias (`Auth`).
    let alias_pos = find_pos(&orig_src, "Auth::UserId", 2);
    let alias_hover = ws.hover(&checkout_path, alias_pos).expect("hover on Auth");
    assert!(
        alias_hover
            .markdown
            .contains("namespace App::Security::Authentication")
    );
    let alias_def = ws
        .definition(&checkout_path, alias_pos)
        .expect("definition on Auth");
    assert!(alias_def.path.ends_with("mod.faro"));

    // Import / use / std:: completions.
    let imp_src = format!("{orig_src}\nuse std::props::bou");
    ws.update_document(&checkout_path, 2, imp_src.clone());
    let imp_items = ws.completions(
        &checkout_path,
        find_pos(&imp_src, "std::props::bou", "std::props::bou".len()),
    );
    assert!(imp_items.iter().any(|i| i.label == "bounded_counter"));

    let imp_ns = format!("{orig_src}\nimport App::");
    ws.update_document(&checkout_path, 3, imp_ns.clone());
    let ns_items = ws.completions(
        &checkout_path,
        find_pos(&imp_ns, "import App::", "import App::".len()),
    );
    assert!(ns_items.iter().any(|i| i.label == "Commerce"));

    // Type-position and block-context completions.
    let type_src = format!("{orig_src}\npub type MyAlias = In");
    ws.update_document(&checkout_path, 4, type_src.clone());
    let ty_items = ws.completions(&checkout_path, find_pos(&type_src, "= In", 4));
    assert!(ty_items.iter().any(|i| i.label == "Int"));

    let comp_src = format!("{orig_src}\npub component tmp_c {{\n  po");
    ws.update_document(&checkout_path, 5, comp_src.clone());
    let comp_items = ws.completions(
        &checkout_path,
        find_pos(&comp_src, "tmp_c {\n  po", "tmp_c {\n  po".len()),
    );
    assert!(comp_items.iter().any(|i| i.label == "port"));

    // `input.` param completion & disk reload recovery after corrupt faro.toml / missing root dir.
    let dir = temp_dir("reload_and_machine");
    fs::create_dir_all(dir.join(".faro/app")).unwrap();
    fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"m\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .unwrap();
    let fpath = dir.join(".faro/app/demo.faro");
    let demo_src = r#"faro 0.2
namespace App::Demo

relaxations {
  db_ok: "ACID"
}

[isolation: serializable(relaxed_by: db_ok), commit_outcome: known_rollback(relaxed_by: db_ok)]
datastore db: relational {
  [writable_by_components: [svc]]
  schema tbl {
    [pk] id: Text(1..16, bytes)
    st: Enum['A', 'B']
  }
}

pub component svc {
  [per: db.tbl.id, stored_in: db.tbl.st, absent: 'A', initial: 'A']
  machine Life {
    counter steps_run: Int(0..2) = 0
    t1: 'A' -> 'B' on go { steps_run += 1 }
  }

  [writes: [db.tbl], atomic: db_txn(db)]
  pub port go(id: Text(1..16, bytes)) {
    requires: input.id == input.id
    returns { ok: void }
  }
}
"#;
    fs::write(&fpath, demo_src).unwrap();
    let mut ws2 = IdeWorkspace::new(vec![dir.clone()]);
    ws2.open_document(&fpath, 1, demo_src.to_owned());

    // `input.` inside valid port suggests `id`.
    let in_pos = find_pos(demo_src, "requires: input.id", "requires: input.".len());
    let in_items = ws2.completions(&fpath, in_pos);
    assert!(
        in_items.iter().any(|i| i.label == "id"),
        "got: {in_items:?}"
    );

    // Definition on `svc`, `Life`, `db_ok`.
    assert!(
        ws2.definition(&fpath, find_pos(demo_src, "svc", 1))
            .is_some()
    );
    assert!(
        ws2.definition(&fpath, find_pos(demo_src, "Life", 1))
            .is_some()
    );
    assert!(
        ws2.definition(&fpath, find_pos(demo_src, "db_ok", 1))
            .is_some()
    );

    // Corrupt faro.toml on disk while doc is open -> E_CATALOG_LOAD & recover on fix.
    let manifest_path = dir.join("faro.toml");
    let norm_manifest = normalize_existing_ancestor(&manifest_path);
    let norm_fpath = normalize_existing_ancestor(&fpath);
    fs::write(&manifest_path, "not valid toml line without equals\n").unwrap();
    let fail_reload = ws2.reload_disk_catalogs();
    assert!(
        fail_reload
            .get(&norm_manifest)
            .is_some_and(|ds| ds.iter().any(|d| d.code == "E_CATALOG_LOAD")),
        "corrupt faro.toml must surface E_CATALOG_LOAD on manifest: {fail_reload:?}"
    );
    assert!(
        ws2.definition(&fpath, find_pos(demo_src, "svc", 1))
            .is_none(),
        "stale catalog symbols must be invalidated after failed reload"
    );
    fs::write(
        &manifest_path,
        "[catalog]\nname = \"m\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .unwrap();
    let recovered = ws2.reload_disk_catalogs();
    assert_eq!(
        recovered.get(&norm_manifest).map(Vec::as_slice),
        Some(&[][..]),
        "restoring valid faro.toml must clear E_CATALOG_LOAD on manifest"
    );
    assert!(
        ws2.definition(&fpath, find_pos(demo_src, "svc", 1))
            .is_some(),
        "catalog navigation must recover after valid faro.toml reload"
    );

    // Removing root dir triggers E_CATALOG_LOAD; recreating it recovers.
    let root_faro_dir = dir.join(".faro");
    fs::remove_dir_all(&root_faro_dir).unwrap();
    let missing_root = ws2.reload_disk_catalogs();
    assert!(
        missing_root
            .get(&norm_manifest)
            .is_some_and(|ds| ds.iter().any(|d| d.code == "E_CATALOG_LOAD")),
        "missing root dir must surface E_CATALOG_LOAD: {missing_root:?}"
    );
    fs::create_dir_all(dir.join(".faro/app")).unwrap();
    fs::write(&fpath, demo_src).unwrap();
    let _ = ws2.reload_disk_catalogs();
    let _ = ws2.close_document(&fpath);
    fs::write(
        &fpath,
        "faro 0.2\nnamespace App::Demo\npub component broken {",
    )
    .unwrap();
    let reloaded = ws2.reload_disk_catalogs();
    assert!(
        reloaded
            .get(&norm_fpath)
            .is_some_and(|ds| ds.iter().any(|d| d.code == "E_PARSE")),
        "reload_disk_catalogs must detect disk change and emit E_PARSE: {reloaded:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

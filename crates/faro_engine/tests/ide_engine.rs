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
    let scratch_src = "faro 0.1\nnamespace App::Demo\n\npub type WidgetId = Int(1..100)\n";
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

    // (c) Duplicate namespace overlay emits visible E_DUPLICATE_NAMESPACE (never dropped) & didClose restores disk.
    let dup_path = acme_dir().join(".faro/app/commerce/checkout_dup.faro");
    let dup_src = "faro 0.1\nnamespace App::Commerce::Checkout\n";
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

    // (d) Comment insertion above schema/component/assumptions must not perturb changed_ids_since or structural diff.
    let base_src = "\
faro 0.1
namespace App::Demo

datastore db: relational(consistency: strong(assumes: A_db), commit_outcome: known_rollback(assumes: A_db))

assumptions {
  internal A_db: \"Database is ACID.\"
}

internal schema orders @ db (owner: svc, partition: id) {
  id: Text(1..16, bytes) @pk
}

pub component svc modifies [orders] {
  pub port ping() -> Unit
    effects [pure]
    atomic none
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
    // Also verify WorkbenchSession::refresh_from_disk sees zero semantic drift on comment shift.
    let diff_dir = temp_dir("comment_shift");
    fs::create_dir_all(diff_dir.join(".faro/app")).unwrap();
    fs::write(
        diff_dir.join("faro.toml"),
        "[catalog]\nname = \"shift\"\nfaro = \"0.1\"\nroot = \".faro\"\n",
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
    // 1. Real acme-platform Auth:: facade, Auth::oauth_service., orders., @attr, and #'Tag'.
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
    // Deterministic across repeated calls.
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

    // Schema column completion on `orders.`
    let col_edit = orig_src.replacen("orders.status", "orders.", 1);
    ws.update_document(&checkout_path, 3, col_edit.clone());
    let col_pos = find_pos(&col_edit, "orders.", "orders.".len());
    let col_items = ws.completions(&checkout_path, col_pos);
    let col_labels: Vec<&str> = col_items.iter().map(|i| i.label.as_str()).collect();
    assert!(col_labels.contains(&"status"), "got: {col_labels:?}");

    // `@` attribute completion with explicit `text_edit` replacing `@bo`.
    let at_edit = format!("{orig_src}\n@bo");
    ws.update_document(&checkout_path, 4, at_edit.clone());
    let at_pos = find_pos(&at_edit, "@bo", 3);
    let at_items = ws.completions(&checkout_path, at_pos);
    let boundary = at_items
        .iter()
        .find(|i| i.label == "@boundary")
        .expect("expected @boundary");
    assert_eq!(
        boundary.text_edit.as_ref().map(|te| te.new_text.as_str()),
        Some("@boundary")
    );
    assert_eq!(
        boundary
            .text_edit
            .as_ref()
            .map(|te| te.range.end.character - te.range.start.character),
        Some(3),
        "text_edit must replace entire `@bo` prefix"
    );

    // `#'` and `'` tag completions with explicit `text_edit`.
    let tag_edit = format!("{orig_src}\n// probe\nAuth::oauth_service.verifyAccessToken#'Se");
    ws.update_document(&checkout_path, 5, tag_edit.clone());
    let tag_pos = find_pos(
        &tag_edit,
        "verifyAccessToken#'Se",
        "verifyAccessToken#'Se".len(),
    );
    let tag_items = ws.completions(&checkout_path, tag_pos);
    let sess_exp = tag_items
        .iter()
        .find(|i| i.label == "'SessionExpired'")
        .expect("expected 'SessionExpired' tag from verifyAccessToken");
    assert_eq!(
        sess_exp.text_edit.as_ref().map(|te| te.new_text.as_str()),
        Some("#'SessionExpired'")
    );

    let single_quote_edit = format!("{orig_src}\n'Un");
    ws.update_document(&checkout_path, 6, single_quote_edit.clone());
    let sq_pos = find_pos(&single_quote_edit, "\n'Un", 4);
    let sq_items = ws.completions(&checkout_path, sq_pos);
    assert!(
        sq_items.iter().any(|i| i.text_edit.is_some()),
        "single-quoted tag completion should carry text_edit: {sq_items:?}"
    );

    // 2. Synthetic pub-import facade over a `pub(parent)` symbol must NOT leak to outside namespace!
    let dir = temp_dir("facade_vis");
    fs::create_dir_all(dir.join(".faro/app/sec")).unwrap();
    fs::create_dir_all(dir.join(".faro/app/other")).unwrap();
    fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"facade\"\nfaro = \"0.1\"\nroot = \".faro\"\n",
    )
    .unwrap();
    fs::write(
        dir.join(".faro/app/sec/inner.faro"),
        "faro 0.1\nnamespace App::Sec::Inner\n\npub type PublicId = Int(1..10)\npub(parent) type ParentOnly = Int(1..10)\ninternal type SecretId = Int(1..10)\n",
    )
    .unwrap();
    fs::write(
        dir.join(".faro/app/sec/mod.faro"),
        "faro 0.1\nnamespace App::Sec\n\npub import App::Sec::Inner::{PublicId, ParentOnly}\n",
    )
    .unwrap();
    let caller_path = dir.join(".faro/app/other/caller.faro");
    let caller_src =
        "faro 0.1\nnamespace App::Other::Caller\n\nimport App::Sec as Sec\n\npub type X = Sec::\n";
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
    let broken = "faro 0.1\nnamespace App::Broken\n/* multi\nline */ @boundary 'Tag' \"\"\"triple\nstr\"\"\" pub component {";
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

    // Definition & hover on macro-synthesized `std::bus::message!` in acme-platform pipeline/events.faro.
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

    // Multi-construct fixture covering all 15 TopEntryKind variants + parse-error last_good fallback.
    let fixture_path = std::env::temp_dir().join("faro_all_15_constructs.faro");
    let fixture = r#"faro 0.1
namespace App::AllKinds
description "Covers all 15 top-level constructs."

use std::props::bounded_counter
import std::bus::message

datastore pg: relational(
  consistency: strong(assumes: A_pg),
  commit_outcome: known_rollback(assumes: A_pg)
) {
  description "Primary SQL datastore."
}

assumptions {
  internal A_pg: "Postgres ACID guarantees."
}

internal assumption A_solo: "Single assumption."

internal schema items @ pg (owner: worker, partition: id) {
  description "Items table."
  id: Text(1..16, bytes) @pk
  qty: Int(0..100)
}

pub type ItemId = distinct Text(1..16, bytes) {
  description "Distinct item identifier."
}

internal spec fn calc(x: Int(0..10)) -> Int(0..20) {
  description "Pure spec function."
}

internal lock item_lock(partition: id, reentrant: false, rank: 1) {
  description "Item lock."
}

internal obligation cleanup_ob(scope: actor_local, cleanup_via: worker.release) {
  description "Cleanup obligation."
}

internal source feed(delivery: at_least_once, ordering: unordered) {
  description "Incoming feed."
}

pub invariant qty_safe by [worker] always = bounded_counter(ItemLife.edits, 0..1) {
  description "Bounded counter invariant."
}

pub component worker modifies [items] {
  description "Worker service."

  internal machine ItemLife(partition: id, stored_in: items.qty, absent: 'Empty', initial: 'Empty') {
    description "Item lifecycle."
    ghost counter edits: Int(0..2) = 0
    t1: 'Empty' -> 'Full' via reserve delta { edits += 1 }
  }

  pub port reserve(id: ItemId) -> Unit
    fails ['Taken']
    effects [writes(items)]
    atomic db_txn(pg)
  {
    description "Reserves an item."
    creates_on_ok: [cleanup_ob]
  }

  pub compensation port release(id: ItemId) -> Unit
    effects [writes(items)]
    atomic db_txn(pg)
  {
    description "Releases an item."
    discharges_on_ok: [cleanup_ob]
  }
}

flow reserve_flow: exemplary for worker.reserve {
  description "Happy path reserve flow."
  steps {
    s1: _ = worker.reserve(id: in.id)
  }
}

pub std::bus::message! ItemTopic(delivery: at_least_once, assumes: [A_pg]) {
  description "Topic macro."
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

    // Exercise semantic tokens and hover across diverse constructs in fixture.
    let f_tokens = ws.semantic_tokens(&fixture_path);
    assert!(!f_tokens.is_empty());
    for target in [
        "pg",
        "A_pg",
        "A_solo",
        "items",
        "ItemId",
        "calc",
        "item_lock",
        "cleanup_ob",
        "feed",
        "qty_safe",
        "worker",
        "ItemLife",
        "reserve_flow",
        "message",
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
        "faro 0.1\nnamespace App::AllKinds\npub component broken {".to_owned(),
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

    let messy = "faro 0.1\nnamespace   App::Fmt\n\n\npub   type   Foo=Int(1..10)\n";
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
        "faro 0.1\nnamespace App::Fmt\npub type = ???".to_owned(),
    );
    assert!(ws.format_document(&path).is_empty());

    // Exercise macro header completion & `in.` param completion & reload_disk_catalogs.
    let macro_buf = "faro 0.1\nnamespace App::Fmt\npub std::bus::message! T(delivery: at_";
    ws.update_document(&path, 4, macro_buf.to_owned());
    let mpos = find_pos(macro_buf, "at_", 3);
    let mitems = ws.completions(&path, mpos);
    assert!(mitems.iter().any(|i| i.label == "at_least_once"));

    let macro_key_buf = "faro 0.1\nnamespace App::Fmt\npub std::bus::message! T(del";
    ws.update_document(&path, 5, macro_key_buf.to_owned());
    let key_pos = find_pos(macro_key_buf, "(del", 4);
    let key_items = ws.completions(&path, key_pos);
    assert!(key_items.iter().any(|i| i.label == "delivery"));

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

    // Hover & Go-to-Definition on namespace alias (`Auth`), schema column (`orders.status`), and local item (`orders`).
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
    let mod_src = fs::read_to_string(&alias_def.path).unwrap();
    let expected_ns_byte = mod_src.find("App::Security::Authentication").unwrap();
    let mod_sm = SourceMap::new(&mod_src);
    let expected_ns_range = mod_sm.span_to_utf16(
        &mod_src,
        faro_engine::diag::Span::new(
            expected_ns_byte,
            expected_ns_byte + "App::Security::Authentication".len(),
        ),
    );
    assert_eq!(
        alias_def.range, expected_ns_range,
        "namespace definition must point to declared namespace name, not `namespace` keyword"
    );

    let col_pos = find_pos(&orig_src, "orders.status", "orders.".len() + 2);
    let col_hover = ws
        .hover(&checkout_path, col_pos)
        .expect("hover on orders.status");
    assert!(col_hover.markdown.contains("Column of"));
    let col_def = ws
        .definition(&checkout_path, col_pos)
        .expect("def on orders.status");
    assert!(col_def.path.ends_with("checkout.faro"));

    // Import / use / std:: / import group completions.
    let imp_src = format!("{orig_src}\nuse std::props::bou");
    ws.update_document(&checkout_path, 2, imp_src.clone());
    let imp_items = ws.completions(
        &checkout_path,
        find_pos(&imp_src, "std::props::bou", "std::props::bou".len()),
    );
    assert!(imp_items.iter().any(|i| i.label == "bounded_counter"));

    let std_src = format!("{orig_src}\nuse std::p");
    ws.update_document(&checkout_path, 3, std_src.clone());
    let std_items = ws.completions(&checkout_path, find_pos(&std_src, "std::p", "std::p".len()));
    assert!(std_items.iter().any(|i| i.label == "props"));

    let use_root = format!("{orig_src}\nuse st");
    ws.update_document(&checkout_path, 4, use_root.clone());
    let use_items = ws.completions(&checkout_path, find_pos(&use_root, "\nuse st", 7));
    assert!(use_items.iter().any(|i| i.label == "std::props"));

    let imp_ns = format!("{orig_src}\nimport App::");
    ws.update_document(&checkout_path, 5, imp_ns.clone());
    let ns_items = ws.completions(
        &checkout_path,
        find_pos(&imp_ns, "import App::", "import App::".len()),
    );
    assert!(ns_items.iter().any(|i| i.label == "Commerce"));

    let imp_group = format!("{orig_src}\nimport App::Security::Authentication::{{Us");
    ws.update_document(&checkout_path, 6, imp_group.clone());
    let grp_items = ws.completions(&checkout_path, find_pos(&imp_group, "{Us", 3));
    assert!(grp_items.iter().any(|i| i.label == "UserId"));

    // Type-position and block-context completions (`component`, `port`, `flow`, `machine`, `top-level`).
    let type_src = format!("{orig_src}\npub type MyAlias = In");
    ws.update_document(&checkout_path, 7, type_src.clone());
    let ty_items = ws.completions(&checkout_path, find_pos(&type_src, "= In", 4));
    assert!(ty_items.iter().any(|i| i.label == "Int"));

    let comp_src = format!("{orig_src}\npub component tmp_c {{\n  po");
    ws.update_document(&checkout_path, 8, comp_src.clone());
    let comp_items = ws.completions(
        &checkout_path,
        find_pos(&comp_src, "tmp_c {\n  po", "tmp_c {\n  po".len()),
    );
    assert!(comp_items.iter().any(|i| i.label == "port"));

    let port_src = format!(
        "{orig_src}\npub component tmp_c {{\n  pub port p(x: Int(0..1)) -> Unit {{\n    in."
    );
    ws.update_document(&checkout_path, 9, port_src.clone());
    let _ = ws.completions(&checkout_path, find_pos(&port_src, "in.", 3));

    let flow_src =
        format!("{orig_src}\nflow tmp_f: exemplary for checkout_service.submitOrder {{\n  st");
    ws.update_document(&checkout_path, 10, flow_src.clone());
    let flow_items = ws.completions(
        &checkout_path,
        find_pos(
            &flow_src,
            "submitOrder {\n  st",
            "submitOrder {\n  st".len(),
        ),
    );
    assert!(flow_items.iter().any(|i| i.label == "steps"));

    let mach_src = format!(
        "{orig_src}\npub component tmp_c {{\n  internal machine M(partition: id, stored_in: orders.status, absent: 'A', initial: 'A') {{\n    gh"
    );
    ws.update_document(&checkout_path, 11, mach_src.clone());
    let mach_items = ws.completions(
        &checkout_path,
        find_pos(
            &mach_src,
            "initial: 'A') {\n    gh",
            "initial: 'A') {\n    gh".len(),
        ),
    );
    assert!(mach_items.iter().any(|i| i.label == "ghost"));

    // Machine member (`state` + ghost counter) completion + disk reload after real file change.
    let dir = temp_dir("reload_and_machine");
    fs::create_dir_all(dir.join(".faro/app")).unwrap();
    fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"m\"\nfaro = \"0.1\"\nroot = \".faro\"\n",
    )
    .unwrap();
    let fpath = dir.join(".faro/app/demo.faro");
    let demo_src = r#"faro 0.1
namespace App::Demo

datastore db: relational(consistency: strong(assumes: A_db), commit_outcome: known_rollback(assumes: A_db))
assumptions { internal A_db: "ACID" }
internal schema tbl @ db (owner: svc, partition: id) {
  id: Text(1..16, bytes) @pk
  st: Enum['A', 'B']
}
pub component svc modifies [tbl] {
  internal machine Life(partition: id, stored_in: tbl.st, absent: 'A', initial: 'A') {
    ghost counter steps_run: Int(0..2) = 0
    t1: 'A' -> 'B' via go delta { steps_run += 1 }
  }
  pub port go(id: Text(1..16, bytes)) -> Unit
    effects [writes(tbl)]
    atomic db_txn(db)
  {
    requires: in.id == in.id
  }
}
"#;
    fs::write(&fpath, demo_src).unwrap();
    let mut ws2 = IdeWorkspace::new(vec![dir.clone()]);
    ws2.open_document(&fpath, 1, demo_src.to_owned());

    // `in.` inside valid port suggests `id`.
    let in_pos = find_pos(demo_src, "requires: in.id", "requires: in.".len());
    let in_items = ws2.completions(&fpath, in_pos);
    assert!(in_items.iter().any(|i| i.label == "id"));

    // `Life.` suggests `state` and `steps_run`.
    let with_life = format!("{demo_src}\n// Life.");
    ws2.update_document(&fpath, 2, with_life.clone());
    let life_items = ws2.completions(&fpath, find_pos(&with_life, "Life.", 5));
    assert!(life_items.iter().any(|i| i.label == "state"));
    assert!(life_items.iter().any(|i| i.label == "steps_run"));

    // Definition on `svc.go`, `Life`, `tbl`, `A_db`, `db`.
    assert!(
        ws2.definition(&fpath, find_pos(demo_src, "svc", 1))
            .is_some()
    );
    assert!(
        ws2.definition(&fpath, find_pos(demo_src, "Life", 1))
            .is_some()
    );
    assert!(
        ws2.definition(&fpath, find_pos(demo_src, "A_db", 1))
            .is_some()
    );

    // Corrupt faro.toml on disk while doc is open: reload_disk_catalogs must surface E_CATALOG_LOAD
    // and invalidate stale catalog state rather than silently serving stale symbols; fixing faro.toml
    // must clear E_CATALOG_LOAD and recover.
    ws2.open_document(&fpath, 3, demo_src.to_owned());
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
        fail_reload
            .get(&norm_fpath)
            .is_some_and(|ds| ds.iter().any(|d| d.code == "E_CATALOG_LOAD")),
        "corrupt faro.toml must surface E_CATALOG_LOAD on open doc: {fail_reload:?}"
    );
    assert!(
        ws2.definition(&fpath, find_pos(demo_src, "svc", 1))
            .is_none(),
        "stale catalog symbols must be invalidated after failed reload"
    );
    // Editing or closing documents while reload is failing must preserve E_CATALOG_LOAD and the
    // invalidated catalog state rather than rebuilding a partial overlay-only catalog.
    let edited_during_fail = ws2.update_document(&fpath, 4, format!("{demo_src}\n// edit\n"));
    assert!(
        edited_during_fail
            .get(&norm_manifest)
            .is_some_and(|ds| ds.iter().any(|d| d.code == "E_CATALOG_LOAD")),
        "editing during failed reload must preserve E_CATALOG_LOAD on manifest: {edited_during_fail:?}"
    );
    assert!(
        edited_during_fail
            .get(&norm_fpath)
            .is_some_and(|ds| ds.iter().any(|d| d.code == "E_CATALOG_LOAD")),
        "editing during failed reload must preserve E_CATALOG_LOAD on open doc: {edited_during_fail:?}"
    );
    assert!(
        ws2.definition(&fpath, find_pos(demo_src, "svc", 1))
            .is_none(),
        "editing during failed reload must not leak partial overlay-only catalog symbols"
    );
    let closed_during_fail = ws2.close_document(&fpath);
    assert_eq!(
        closed_during_fail.get(&norm_fpath).map(Vec::as_slice),
        Some(&[][..]),
        "closing doc during failed reload should clear its diagnostics"
    );
    assert!(
        closed_during_fail
            .get(&norm_manifest)
            .is_some_and(|ds| ds.iter().any(|d| d.code == "E_CATALOG_LOAD")),
        "closing doc during failed reload must preserve E_CATALOG_LOAD on manifest: {closed_during_fail:?}"
    );
    let reopened_during_fail = ws2.open_document(&fpath, 5, demo_src.to_owned());
    assert!(
        reopened_during_fail
            .get(&norm_fpath)
            .is_some_and(|ds| ds.iter().any(|d| d.code == "E_CATALOG_LOAD")),
        "reopening doc during failed reload must still surface E_CATALOG_LOAD: {reopened_during_fail:?}"
    );
    // Restore valid faro.toml and verify recovery clears E_CATALOG_LOAD.
    fs::write(
        &manifest_path,
        "[catalog]\nname = \"m\"\nfaro = \"0.1\"\nroot = \".faro\"\n",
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

    // Removing root dir triggers E_CATALOG_LOAD; recreating it empty (same file fingerprint!)
    // must still retry and clear E_CATALOG_LOAD cleanly.
    let root_faro_dir = dir.join(".faro");
    fs::remove_dir_all(&root_faro_dir).unwrap();
    let missing_root = ws2.reload_disk_catalogs();
    assert!(
        missing_root
            .get(&norm_manifest)
            .is_some_and(|ds| ds.iter().any(|d| d.code == "E_CATALOG_LOAD")),
        "missing root dir must surface E_CATALOG_LOAD: {missing_root:?}"
    );
    fs::create_dir_all(&root_faro_dir).unwrap();
    let recreated_empty = ws2.reload_disk_catalogs();
    assert_eq!(
        recreated_empty.get(&norm_manifest).map(Vec::as_slice),
        Some(&[][..]),
        "recreating empty root dir must retry and clear E_CATALOG_LOAD"
    );
    // Removing an already-empty root dir (zero disk .faro files -> unchanged file fingerprint)
    // must still detect the missing directory and emit E_CATALOG_LOAD.
    fs::remove_dir_all(&root_faro_dir).unwrap();
    let removed_empty_root = ws2.reload_disk_catalogs();
    assert!(
        removed_empty_root
            .get(&norm_manifest)
            .is_some_and(|ds| ds.iter().any(|d| d.code == "E_CATALOG_LOAD")),
        "removing an already-empty root dir must surface E_CATALOG_LOAD: {removed_empty_root:?}"
    );
    fs::create_dir_all(&root_faro_dir).unwrap();
    let recovered_empty_again = ws2.reload_disk_catalogs();
    assert_eq!(
        recovered_empty_again.get(&norm_manifest).map(Vec::as_slice),
        Some(&[][..]),
        "recreating empty root dir a second time must clear E_CATALOG_LOAD"
    );

    // Restore disk file, close overlay, mutate disk file with error, call `reload_disk_catalogs`.
    fs::create_dir_all(dir.join(".faro/app")).unwrap();
    fs::write(&fpath, demo_src).unwrap();
    let _ = ws2.reload_disk_catalogs();
    let _ = ws2.close_document(&fpath);
    fs::write(
        &fpath,
        "faro 0.1\nnamespace App::Demo\npub component broken {",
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

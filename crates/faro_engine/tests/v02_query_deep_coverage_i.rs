//! Deep coverage integration suite I for `v0.2` `patch` (`add`/`set_top`/`resolve`),
//! cross-namespace `slice` resolution/visibility, and `refs` AST walkers.

#![allow(clippy::too_many_lines)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use faro_engine::v02::catalog::Catalog;
use faro_engine::v02::check::check_catalog;
use faro_engine::v02::check::e0_resolve::resolve_catalog;
use faro_engine::v02::expand::expand_catalog;
use faro_engine::v02::query::OutputFormat;
use faro_engine::v02::query::patch::apply_ops;
use faro_engine::v02::query::refs::{
    expr_mentions_ident, find_column_references, find_counter_references, find_machine_references,
    find_port_references, find_schema_references, find_top_item_references,
};
use faro_engine::v02::query::slice::{SliceInclude, SliceRequest, SliceView, run_slice};
use faro_syntax::v02::opline::parse_line;

fn parse_ops(lines: &[&str]) -> Vec<faro_syntax::v02::opline::OpLine> {
    lines
        .iter()
        .map(|l| {
            let p = parse_line(l);
            assert!(
                p.diagnostics.is_empty(),
                "op-line `{l}` failed to parse: {:?}",
                p.diagnostics
            );
            p.value.expect("parsed op")
        })
        .collect()
}

fn expect_patch_err(
    cat: &Catalog,
    origins: &BTreeMap<String, faro_engine::v02::expand::OriginSpan>,
    default_ns: Option<&str>,
    line: &str,
) {
    let ops = parse_ops(&[line]);
    let res = apply_ops(cat, origins, default_ns, &ops);
    assert!(res.is_err(), "expected patch error for `{line}`, got Ok");
}

#[test]
fn v02_patch_add_set_top_and_resolve_edge_cases() {
    let priv_src = r#"faro 0.2
namespace App::Priv

use std::bus::topic
use std::patterns::job_machine

pub type PubId = Int(1..100)
type HiddenId = Int(1..10)

pub struct Item {
  id: PubId
}

pub datastore db: relational {
  pub schema rows {
    [pk] id: PubId
  }
  schema hidden_rows {
    [pk] id: PubId
  }
}

datastore priv_db: relational {
  schema priv_rows {
    [pk] id: PubId
  }
}

pub lock pub_lk
lock priv_lk

pub obligation pub_obl
[invokes: pub_svc.ping]
pub source pub_src

relaxations {
  pub rel_a: "initial relaxation text"
}

pub machine TopMach {
  counter cnt: Int(0..5) = 0
  t_go: 'A' -> 'B' on pub_svc.ping { cnt += 1 }
}

pub component pub_svc {
  pub machine PubInner {
    'S0' -> 'S1' on ping
  }
  machine PrivInner {
    'H0' -> 'H1' on secret
  }
  pub port ping(x: PubId) {
    returns { ok: PubId }
  }
  port secret(x: PubId) {
    returns { ok: PubId }
  }
}

component priv_svc {
  port hidden(x: PubId) {
    returns { ok: PubId }
  }
}

pub component empty_pub_comp {}
component empty_priv_comp {}

pub @topic Events(delivery: at_least_once) {
  payload: Item
}

@topic SecretEvents(delivery: at_least_once) {
  payload: Item
}

pub flow pub_flow for pub_svc.ping {
  steps {
    s1: pub_svc.ping(x)
  }
}
"#;

    let user_src = r"faro 0.2
namespace App::User

import App::Priv as P
pub import App::Priv::{pub_svc, PubId, Events}
import App::Priv::{priv_svc, SecretEvents}

pub component caller {
  pub port run(x: PubId) {
    returns { ok: PubId }
  }
}

pub flow call_flow for caller.run {
  steps {
    s1: pub_svc.ping(x)
  }
}
";

    let empty_src = r"faro 0.2
namespace App::Empty
";

    let cat = Catalog::from_sources(
        "patch-edge-cat",
        &[
            ("app/priv.faro", priv_src),
            ("app/user.faro", user_src),
            ("app/empty.faro", empty_src),
        ],
    );
    assert!(cat.diagnostics.is_empty(), "diags: {:?}", cat.diagnostics);
    let expanded = expand_catalog(&cat);
    let origins = &expanded.origins;

    // --- 1. `patch/add.rs` positive & negative branches ---
    let ok_ops = parse_ops(&[
        "add datastore App::Priv::ds_auto",
        "add pub component App::Priv::fresh_comp",
        "add pub machine App::Priv::fresh_comp.SubMach",
        "add counter App::Priv::fresh_comp.SubMach.c: Int(0..3) = 0",
        "add transition App::Priv::fresh_comp.SubMach t1: 'A' -> 'B' on pub_svc.ping",
        "add pub machine App::Priv::PatMach = job_machine(start: pub_svc.ping, complete: pub_svc.ping)",
        "add pub lock App::Priv::lk2",
        "add pub obligation App::Priv::obl2",
        "add pub source App::Priv::src2",
        "add pub @topic App::Priv::NewEv(delivery: at_least_once) { payload: PubId }",
        "add pub flow cloned_flow like App::Priv::pub_flow",
        "add pub schema App::Priv::ds_auto.tbl",
        "add column App::Priv::ds_auto.tbl.k: Int(0..10) = 0",
    ]);
    let (patched, _) =
        apply_ops(&cat, origins, None, &ok_ops).expect("valid add ops should succeed");
    assert!(
        patched.files["App::Priv"].file.entries.len() > cat.files["App::Priv"].file.entries.len()
    );

    // Negative `add` cases (arity, duplicates, unknown targets, non-inline machine, like+body).
    for bad in [
        "add @topic App::Priv::bad.field(delivery: at_least_once)",
        "add @topic App::Priv::Events(delivery: at_least_once)",
        "add @topic NoSuch::Ev(delivery: at_least_once)",
        "add schema App::Priv::db",
        "add schema App::Priv::missing_ds.s",
        "add schema App::Priv::db.rows",
        "add column App::Priv::db.rows: Int",
        "add column App::Priv::db.missing_schema.c: Int",
        "add column App::Priv::db.rows.id: Int",
        "add machine App::Priv::pub_svc.PubInner",
        "add machine App::Priv::missing_comp.M",
        "add machine App::Priv::pub_svc.a.b",
        "add counter App::Priv::TopMach: Int = 0",
        "add counter App::Priv::MissingMach.c: Int = 0",
        "add counter App::Priv::TopMach.cnt: Int = 0",
        "add transition App::Priv::pub_svc.PubInner.extra 'A' -> 'B' on pub_svc.ping",
        "add transition App::Priv::MissingMach 'A' -> 'B' on pub_svc.ping",
        "add transition App::Priv::TopMach t_go: 'A' -> 'B' on pub_svc.ping",
        "add port App::Priv::pub_svc(x: PubId)",
        "add port App::Priv::missing_comp.p(x: PubId)",
        "add port App::Priv::pub_svc.ping(x: PubId)",
        "add step App::Priv::pub_flow: pub_svc.ping(x)",
        "add step App::Priv::missing_flow.s2: pub_svc.ping(x)",
        "add step App::Priv::pub_flow.s1: pub_svc.ping(x)",
        "add flow App::Priv::f2 like App::Priv::pub_flow for pub_svc.ping",
    ] {
        expect_patch_err(&cat, origins, None, bad);
    }

    // Adding counter & transition to a non-inline (pattern) machine must fail.
    let pat_expanded = expand_catalog(&patched);
    expect_patch_err(
        &patched,
        &pat_expanded.origins,
        None,
        "add counter App::Priv::PatMach.c: Int = 0",
    );
    expect_patch_err(
        &patched,
        &pat_expanded.origins,
        None,
        "add transition App::Priv::PatMach 'A' -> 'B' on pub_svc.ping",
    );

    // --- 2. `patch/set_top.rs` positive & negative branches ---
    let set_ok = parse_ops(&[
        "set App::Priv::pub_lk.description = \"lock desc\"",
        "set App::Priv::pub_lk.rank = 2",
        "set App::Priv::db.description = \"db desc\"",
        "set App::Priv::db.tier = \"primary\"",
        "set App::Priv::Events.description = \"events desc\"",
        "set App::Priv::Events.payload = Int(0..9)",
        "set App::Priv::Events.delivery = at_most_once",
        "set App::Priv::rel_a.description = \"updated relaxation\"",
        "set App::Priv::Item.description = \"item desc\"",
        "set App::Priv::Item.id = Int(1..50)",
        "set App::Priv::pub_svc.description = \"svc desc\"",
        "set App::Priv::pub_svc.deps = [db]",
        "set App::Priv::pub_svc.async_deps = [Events]",
        "set App::Priv::PubId.description = \"id desc\"",
    ]);
    let _ = apply_ops(&cat, origins, None, &set_ok).expect("valid set_top ops");

    // Also test setting `payload` on a macro that doesn't yet have a body (synthesizes body item).
    let mac_no_body = parse_ops(&[
        "add pub @topic App::Priv::BareEv(delivery: at_least_once)",
        "set App::Priv::BareEv.payload = PubId",
    ]);
    let _ = apply_ops(&cat, origins, None, &mac_no_body).expect("set payload on bodyless macro");

    for bad in [
        "set App::Priv::pub_lk.rank += 1",
        "set App::Priv::db.tier += 1",
        "set App::Priv::Events.delivery += 1",
        "set App::Priv::Events.payload = 123",
        "set App::Priv::rel_a.other = \"x\"",
        "set App::Priv::Item.id += 1",
        "set App::Priv::Item.id = 123",
        "set App::Priv::Item.nonexistent = Int",
        "set App::Priv::pub_svc.nonexistent = 1",
        "set App::Priv::PubId.other = 1",
    ] {
        expect_patch_err(&cat, origins, None, bad);
    }

    // --- 3. `patch/resolve.rs` cross-ns visibility, aliases, re-exports, macros ---
    let cross_ok = parse_ops(&[
        "set P::pub_svc.ping.description = \"via alias\"",
        "set P::Events.description = \"macro via alias\"",
        "set pub_svc.ping.description = \"via import\"",
        "set App::Priv::db.rows.description = \"pub schema\"",
    ]);
    let _ = apply_ops(&cat, origins, Some("App::User"), &cross_ok).expect("visible cross-ns ops");

    for denied in [
        "set P::pub_svc.secret.description = \"no\"",
        "set P::db.hidden_rows.description = \"no\"",
        "set P::pub_svc.PrivInner.description = \"no\"",
        "set P::priv_svc.hidden.description = \"no\"",
        "set P::SecretEvents.description = \"no\"",
        "set P.description = \"no\"",
        "set priv_svc.hidden.description = \"no\"",
        "set pub_svc.secret.description = \"no\"",
        "set SecretEvents.description = \"no\"",
        "add @topic P::NewBad(delivery: at_least_once)",
    ] {
        expect_patch_err(&cat, origins, Some("App::User"), denied);
    }

    let _ = apply_ops(
        &cat,
        origins,
        None,
        &parse_ops(&["set App::User::pub_svc.ping.description = \"reexport\""]),
    )
    .expect("pub reexport with default_ns=None");
    expect_patch_err(
        &cat,
        origins,
        None,
        "set App::User::pub_svc.secret.description = \"priv member via reexport\"",
    );

    // --- 4. `slice/{mod, resolve, index}.rs` cross-ns, aliases, empty ns/comp, visibility ---
    let check = check_catalog(&cat);
    let slice_cases: Vec<(Option<&str>, &str, SliceView)> = vec![
        (Some("App::User"), "P", SliceView::Full),
        (Some("App::User"), "P@boundary", SliceView::Full),
        (Some("App::User"), "P.bad_field", SliceView::Full),
        (Some("App::User"), "P::pub_svc", SliceView::Full),
        (Some("App::User"), "P::pub_svc.ping", SliceView::Boundary),
        (Some("App::User"), "P::pub_svc.secret", SliceView::Full),
        (Some("App::User"), "P::priv_svc", SliceView::Full),
        (Some("App::User"), "P::priv_svc.hidden", SliceView::Full),
        (Some("App::User"), "P::empty_pub_comp", SliceView::Full),
        (Some("App::User"), "P::empty_priv_comp", SliceView::Full),
        (Some("App::User"), "P::Events", SliceView::Full),
        (Some("App::User"), "P::Events::topic", SliceView::Full),
        (Some("App::User"), "P::NoSuch", SliceView::Full),
        (Some("App::User"), "App::Empty", SliceView::Full),
        (Some("App::User"), "App::Priv", SliceView::Full),
        (
            Some("App::User"),
            "App::Priv::empty_pub_comp",
            SliceView::Full,
        ),
        (
            Some("App::User"),
            "App::Priv::empty_priv_comp",
            SliceView::Full,
        ),
        (Some("App::User"), "caller", SliceView::Full),
        (Some("App::User"), "caller.run", SliceView::Full),
        (Some("App::User"), "pub_svc", SliceView::Full),
        (Some("App::User"), "pub_svc.ping", SliceView::Full),
        (Some("App::User"), "pub_svc.secret", SliceView::Full),
        (Some("App::User"), "priv_svc", SliceView::Full),
        (Some("App::User"), "Events::sub", SliceView::Full),
        (None, "App::User", SliceView::Full),
        (None, "App::Empty", SliceView::Full),
        (None, "App::Priv::empty_pub_comp", SliceView::Full),
        (None, "App::User::pub_svc.ping", SliceView::Full),
        (None, "App::User::pub_svc.secret", SliceView::Full),
        (None, "pub_flow", SliceView::Full),
        (None, "App::Priv::PubId", SliceView::Boundary),
    ];
    for (default_ns, target, view) in slice_cases {
        let req = SliceRequest {
            targets: vec![target.to_owned()],
            default_ns: default_ns.map(str::to_owned),
            radius: 2,
            include: SliceInclude::all(),
            view,
            max_tokens: 1500,
            format: OutputFormat::Line,
        };
        let res = run_slice(&cat, &check, &req);
        assert!(!res.rendered.is_empty(), "empty slice output for {target}");
    }
    let miss_json = run_slice(
        &cat,
        &check,
        &SliceRequest {
            targets: vec!["App::Priv::does_not_exist".to_owned()],
            default_ns: Some("App::User".to_owned()),
            radius: 1,
            include: SliceInclude::all(),
            view: SliceView::Full,
            max_tokens: 1000,
            format: OutputFormat::Json,
        },
    );
    assert!(miss_json.rendered.contains("E_UNKNOWN_ID") || miss_json.rendered.contains("error"));
    let boundary_all = run_slice(
        &cat,
        &check,
        &SliceRequest {
            targets: Vec::new(),
            default_ns: Some("App::User".to_owned()),
            radius: 1,
            include: SliceInclude::all(),
            view: SliceView::Boundary,
            max_tokens: 1500,
            format: OutputFormat::Line,
        },
    );
    assert!(!boundary_all.rendered.is_empty());
}

#[test]
fn v02_refs_walkers_and_expr_mentions_ident() {
    let src = r#"faro 0.2
namespace App::Refs

use std::props::bounded_counter
use std::bus::topic

pub type OpaqueT = opaque
pub type DistinctT = distinct Int(0..10)
pub type AliasT = DistinctT

pub struct Payload {
  a: DistinctT
  b: AliasT?
}

pub extern fn calc(x: DistinctT) -> Int(0..100)

pub datastore db: relational {
  pub schema parent {
    [pk] id: DistinctT
    [unique] code: DistinctT
  }
  [writable_by_components: [svc]]
  pub schema child {
    [pk] id: DistinctT
    parent_id: Fk<db.parent(id)>
  }
}

pub lock lk
pub obligation obl

relaxations {
  pub r1: "allow relaxed check"
}

[invokes: svc.work, dispatch: svc.work]
pub source entry_src

pub invariant inv_expr {
  TopM.c >= 0
}

pub invariant inv_pat {
  bounded_counter(TopM.c, 0..5)
}

pub machine TopM {
  counter c: Int(0..5) = 0
  'S0' -> 'S1' on svc.work { c += 1 }
}

pub @topic BusEv(delivery: at_least_once) {
  payload: Payload
}

[deps: [db], async_deps: [BusEv]]
pub component svc {
  pub machine InnerM {
    'I0' -> 'I1' on work
  }
  [acquires: [lk], atomic: db_txn(db), enforces: [inv_expr], without_relaxations: [r1]]
  pub port work(p: Payload) {
    requires: p.a >= 0 && !(p.a == 9) && p.a in [0, 1, 2] && p.a in 0..10 && calc(p.a) >= 0
    returns {
      ok: DistinctT creates [obl],
      logic_err: ['Bad'],
    }
    ensures: ok >= 0
  }
}

pub flow main_flow for svc.work {
  steps {
    s1: svc.work(p)
  }
}
"#;

    let cat = Catalog::from_standalone_file(&PathBuf::from("/tmp/refs.faro"), src);
    assert!(cat.diagnostics.is_empty(), "diags: {:?}", cat.diagnostics);
    let resolved = resolve_catalog(&cat);

    assert!(!find_port_references(&cat, &resolved, "App::Refs", "svc", "work").is_empty());
    assert!(!find_machine_references(&cat, &resolved, "App::Refs", None, "TopM").is_empty());
    assert!(find_machine_references(&cat, &resolved, "App::Refs", None, "InnerM").is_empty());
    assert!(!find_counter_references(&cat, &resolved, "App::Refs", None, "TopM", "c").is_empty());
    assert!(!find_schema_references(&cat, &resolved, "App::Refs", "db", "parent").is_empty());
    assert!(!find_column_references(&cat, &resolved, "App::Refs", "db", "parent", "id").is_empty());
    for (top, kind) in [
        ("DistinctT", "type"),
        ("AliasT", "type"),
        ("Payload", "struct"),
        ("calc", "extern_fn"),
        ("db", "datastore"),
        ("lk", "lock"),
        ("obl", "obligation"),
        ("r1", "relaxation"),
        ("inv_expr", "invariant"),
        ("BusEv", "macro"),
        ("svc", "component"),
    ] {
        assert!(
            !find_top_item_references(&cat, &resolved, "App::Refs", top, kind).is_empty(),
            "expected references for `{top}` ({kind})"
        );
    }

    // Exercise `expr_mentions_ident` across Expr & AttrVal variants via parsed expressions.
    let parsed_file = &cat.files["App::Refs"].file;
    for entry in &parsed_file.entries {
        if let faro_syntax::v02::ast::TopEntryKind::Component(c) = &entry.kind {
            for m in &c.members {
                if let faro_syntax::v02::ast::CompMemberKind::Port(p) = &m.kind
                    && let Some(b) = &p.body
                {
                    if let Some(req) = &b.requires {
                        assert!(expr_mentions_ident(req, "p"));
                        assert!(expr_mentions_ident(req, "calc"));
                        assert!(!expr_mentions_ident(req, "unrelated_ident"));
                    }
                    if let Some(ens) = &b.ensures {
                        assert!(!expr_mentions_ident(ens, "unrelated_ident"));
                    }
                }
            }
        }
    }
}

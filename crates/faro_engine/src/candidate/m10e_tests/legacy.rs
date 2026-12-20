//! Extract the shipping interpretation of the original bytes with the 0.2 front end.
use super::records::{Fields, array, object, q};
use crate::{
    candidate::m10c_tests::records::emit,
    catalog::{Catalog, manifest::sha256_hex, snapshot::Snapshot},
    check::{
        e0_resolve::resolve_catalog,
        e3::{
            ProofOptions,
            explore::explore_model,
            model::{FlowModel, compile_catalog_models},
        },
    },
    expand::expand_catalog,
    query::packet::{PacketRequest, build_postgres_ddl_for_catalog, run_packet_catalog},
};
use faro_syntax::syntax::ast::{
    BaseType, CompMemberKind, MachineMember, MachineTail, TopEntryKind,
};

fn message_counter(cat: &Catalog) -> String {
    let mut counters = Vec::new();
    for entry in &cat.files["A"].file.entries {
        let TopEntryKind::Component(c) = &entry.kind else {
            continue;
        };
        for member in &c.members {
            let CompMemberKind::Machine(m) = &member.kind else {
                continue;
            };
            let MachineTail::Inline { members, .. } = &m.tail else {
                continue;
            };
            for row in members {
                if let MachineMember::Counter(counter) = row {
                    assert_eq!(counter.name, "delivery_attempts");
                    let BaseType::Int(Some(range)) = &counter.ty.base else {
                        panic!("missing range")
                    };
                    counters.push(array([
                        counter.init.clone(),
                        range.lo.clone().unwrap(),
                        range.hi.clone().unwrap(),
                    ]));
                }
            }
        }
    }
    assert_eq!(counters.len(), 1);
    counters.pop().unwrap()
}

fn retries(id: &str, m: &FlowModel) -> String {
    let owner = id.split('_').nth(1).unwrap();
    let f = &m.flows[0];
    let entry = |name: &str, tags: &std::collections::BTreeSet<String>, limit: u8| {
        array([q(name), array(tags.iter().map(|t| q(t))), limit.to_string()])
    };
    array([
        q(owner),
        array(
            f.steps
                .iter()
                .map(|s| entry(&s.name, &s.retry_env, s.max_attempts)),
        ),
        array(
            f.tx_blocks
                .iter()
                .map(|b| entry(&b.label, &b.retry_env, b.max_attempts)),
        ),
    ])
}
fn extract(id: &str, cat: &Catalog) -> String {
    assert!(cat.diagnostics.is_empty(), "{id} {:?}", cat.diagnostics);
    let exp = expand_catalog(cat);
    if id.starts_with("fields.legacy_message_") {
        let errors = array(exp.diagnostics.iter().map(|(_, d)| q(d.code)));
        let counter = if exp.diagnostics.is_empty() {
            message_counter(&exp.catalog)
        } else {
            "null".into()
        };
        return array([q("message"), counter, errors]);
    }
    assert!(exp.diagnostics.is_empty(), "{id} {:?}", exp.diagnostics);
    if id == "fields.uk_shipping" {
        let ddl = build_postgres_ddl_for_catalog(cat, None);
        assert_eq!(ddl.table_count, 2);
        assert!(ddl.extra_unknowns.is_empty());
        let mut blocks = ddl
            .sql
            .split("-- schema: ")
            .skip(1)
            .map(|s| format!("-- schema: {});\n", s.split_once(");").unwrap().0))
            .collect::<Vec<_>>();
        blocks.sort_by_key(|s| !s.starts_with("-- schema: A::db.orders "));
        return array([q("ddl"), q(&blocks.concat())]);
    }
    let r = resolve_catalog(&exp.catalog);
    let models = compile_catalog_models(&exp.catalog, &r);
    let [m] = models.as_slice() else {
        panic!("{id}: missing model")
    };
    if id == "fields.iam_shipping" {
        let packet = run_packet_catalog(
            cat,
            None,
            &PacketRequest {
                target: Some("A::f".into()),
                ..Default::default()
            },
        );
        assert!(packet.error.is_none());
        let note = packet
            .items
            .iter()
            .find(|i| i.text.starts_with("c.send: enforce idempotency key"))
            .unwrap();
        let send = &m.ports[m.flows[0].steps[1].callee_port];
        return array([
            q("iam"),
            r.ports["A"]["c"]["check"].is_pure.to_string(),
            send.is_external.to_string(),
            send.is_idempotent.to_string(),
            q(&note.text),
        ]);
    }
    if id.starts_with("fields.cleanup_") {
        let steps = &m.flows[0].steps;
        let start = &m.ports[steps[0].callee_port];
        let end = &m.ports[steps[1].callee_port];
        let verdict = explore_model(m, ProofOptions::default());
        let numbers = |ns: &[usize]| array(ns.iter().map(ToString::to_string));
        let hits = verdict
            .counterexamples
            .iter()
            .map(|h| h.code)
            .collect::<std::collections::BTreeSet<_>>();
        return array([
            q("cleanup"),
            q(end.fqn.rsplit('.').next().unwrap()),
            numbers(&start.creates_on_ok),
            numbers(&end.discharges_on_ok),
            numbers(&end.discharges_if_active_on_ok),
            array(hits.into_iter().map(q)),
        ]);
    }
    retries(id, m)
}

pub(super) fn observe(id: &str, source: &str, request: &str, snapshot: &Snapshot, mode: &str) {
    let rev = &snapshot.revision;
    let inputs = rev
        .files
        .iter()
        .map(|(p, f)| (p.as_str(), f.text.as_str()))
        .collect::<Vec<_>>();
    let cat = Catalog::from_sources("coupons", &inputs);
    let actual = object(&Fields::from([
        ("mode", q(mode)),
        ("extraction", extract(id, &cat)),
        (
            "version",
            array([q(&cat.manifest.faro_version), q(&cat.manifest.libs["std"])]),
        ),
    ]));
    let expected = super::records::registry()
        .get("variants")
        .unwrap()
        .get(id)
        .unwrap()
        .get("expected")
        .unwrap()
        .get(mode)
        .unwrap();
    assert_eq!(&crate::json::parse_json(&actual).unwrap(), expected, "{id}");
    let raw = object(&Fields::from([
        ("id", q(id)),
        ("mode", q(mode)),
        ("manifest", q(&rev.manifest.as_ref().unwrap().text)),
        ("revision", q(&rev.digest)),
        ("actual_digest", q(&sha256_hex(actual.as_bytes()))),
        ("stage", q("shipping")),
        (
            "evidence",
            q(&format!("shipping=0.2 request={request}\n{actual}\n")),
        ),
    ]));
    emit(id, source, request, &actual, &raw);
}

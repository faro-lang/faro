//! Effective receiver and actor checks on the same fixtures as the public loader.
use crate as engine;
const REPORT: &str = "M9_PRIVATE_RECORDS";
const SUITE: &str = "m9_contexts";
include!("../../tests/support/contexts/cases.rs");
use super::{
    CheckedModel,
    activation::{Actor, History, joint},
    claims::{Claim, Guarantee, inventory},
    destination::{Data, Lowered, Source as Producer},
    diagnostics::{Diagnostics, Location, Remedy},
    evidence::{self, Reason, assess},
    graph::CheckedGraph,
    identity::{DeclId, Kind, Origin},
    parameters::Scalar,
    properties::{Cell, Test},
};
use crate::check::{e3::ProofOptions, smt_solver::NullSolver};
use faro_syntax::syntax::{
    ast::{
        BaseType, Literal, MachineMember, MachineTail, OblMod, TransitionRhs, TransitionTrigger,
    },
    authored::SiteRole,
};
use std::{collections::BTreeSet, sync::Arc};
// Recheck the independent receiver, constructor and provenance oracles before
// comparing completed effective values and the actual claim inventory.
include!("destinations_evidence/products.rs");
include!("destinations_evidence/values.rs");
include!("destinations_evidence/constructors.rs");
include!("contexts_evidence/fields.rs");
include!("contexts_evidence/actors.rs");

fn source_at(l: &Location) -> &str {
    &l.revision.files[l.path.as_ref()].text[l.span.start..l.span.end]
}
fn inspect(c: &Case, input: Snapshot) {
    let rev = input.revision.clone();
    let a = super::analyze(input);
    super::view_tests::observe(c.id, &a);
    assert_eq!(
        a.status().expect("unexpected refusal"),
        c.status(),
        "{}",
        c.id
    );
    let m = match a.result {
        Ok(m) => m,
        Err(d) => {
            let d = d.language();
            for i in &d.issues {
                for l in std::iter::once(&i.primary).chain(i.related_sites()) {
                    assert!(Arc::ptr_eq(&l.revision, &rev));
                    let f = &rev.files[l.path.as_ref()];
                    assert_eq!(f.map.utf16_to_byte(&f.text, l.utf16.start), l.span.start);
                    assert_eq!(f.map.utf16_to_byte(&f.text, l.utf16.end), l.span.end);
                }
            }
            assert!(
                rejected(c, &d),
                "{} {:?}",
                c.id,
                d.issues
                    .iter()
                    .map(|i| (
                        i.code,
                        source_at(&i.primary),
                        i.related_sites().map(source_at).collect::<Vec<_>>()
                    ))
                    .collect::<Vec<_>>()
            );
            return;
        }
    };
    assert!(Arc::ptr_eq(&m.graph.catalog.0, &rev));
    match c.group {
        "billing" => assert!(billing_ok(c, &m), "{}", c.id),
        "peers" => assert!(peers_ok(c, &m), "{}", c.id),
        "static" => assert!(static_ok(c, &m), "{}", c.id),
        g if g.ends_with("-activation") => assert!(activation_ok(c, &m), "{}", c.id),
        _ => receiver(c, &m),
    }
}
fn rejected(c: &Case, d: &Diagnostics) -> bool {
    if d.stage != c.stage || !d.retained.is_empty() {
        return false;
    }
    let mut codes = d.issues.iter().map(|i| i.code).collect::<Vec<_>>();
    codes.sort_unstable();
    let mut expected = vec![c.code];
    if c.label == "lock-cycle" {
        expected.push("E_LOCK_RANK_INVERSION");
    }
    if codes != expected {
        return false;
    }
    let i = &d.issues[0];
    let at = source_at(&i.primary);
    if c.group.starts_with("field-") {
        return match c.code {
            "E_ATTR_REQUIRED" => {
                matches!(&i.remedy,Remedy::Destination(r) if r.field.as_ref()==row(c.group,"item").split(':').next().unwrap() && r.domain.is_some())
            }
            "E_EXTERNAL_WITHOUT_ENV" => at == "target",
            "E_LIB_HIDDEN_ASSUMPTION" => matches!(at, "OrderCreated" | "Paid"),
            "E_LIBRARY_SIGNATURE" => at.contains('(') || at.contains("webhook"),
            _ => false,
        };
    }
    d.issues.iter().all(|i| {
        let at = source_at(&i.primary);
        let related = i.related_sites().map(source_at).collect::<Vec<_>>();
        match i.code {
            "E_NAMESPACE_IMPORT_CYCLE" => {
                at == "A" && related == ["B", "B", "A"] && i.primary.path.as_ref() == "b.faro"
            }
            "E_UNHANDLED_PORT_OUTCOME" if c.group == "static" => {
                at.starts_with("change: transaction(db)")
                    && at.contains("store.finish()")
                    && related == ["serializable(relaxed_by: r)", "strict"]
            }
            "E_UNKNOWN_OUTCOME_TAG" => {
                let tag = if c.label == "logic-only" {
                    "'Busy'"
                } else {
                    "'Other'"
                };
                at == tag && related == ["on", &format!("[{tag}]"), "a", "c.run"]
            }
            "E_UNHANDLED_PORT_OUTCOME" => at == "c.run" && related == ["'Busy'", "enter"],
            "E_DUPLICATE_OUTCOME_TAG" => {
                at == "'Busy'"
                    && related.contains(&"c.run")
                    && related.contains(&"'Busy'")
                    && i.primary.span.start == c.files[0].text.find("'Busy', 'Busy'").unwrap() + 8
            }
            "E_LOCK_RANK_INVERSION" => {
                at == "lock(low){x:c.work()}" && related.starts_with(&["high", "3", "low", "2"])
            }
            "E_LOCK_ORDER_CYCLE" => {
                at == "lock(high){y:c.work()}"
                    && related == ["lock(low){x:c.work()}", "low", "high"]
            }
            "E_SCHEMA_FK_CYCLE" => {
                at == "other: Fk<db.t(id)>" && related == ["other: Fk<db.u(id)>", "u", "t"]
            }
            "E_COMPONENT_CYCLE" => at == "c" && related == ["d", "d", "c"],
            "E_SCHEMA_WRITE_DENIED" => {
                at == "db.rows" && related == ["writes", "[db.rows]", "finish", "rows"]
            }
            "E_EFFECT_CONFLICT" => at == "db.t" && related == ["reads", "[db.t]", "inspect"],
            "E_LOCK_HELD_ACROSS_EXTERNAL_IO" => at == "s:c.send()" && related == ["gate", "send"],
            _ => false,
        }
    })
}
fn control(owner: &str, label: &str) -> Case {
    let (id, group, code) = scheduled(owner)
        .into_iter()
        .find(|r| r.0.ends_with(&format!(".{label}")))
        .unwrap();
    let mut c = Case {
        id,
        group,
        label: id.splitn(3, '.').nth(2).unwrap(),
        code,
        stage: Stage::Static,
        files: vec![],
        item: String::new(),
        spread: false,
    };
    configure(&mut c);
    c
}
fn damage(
    owner: &str,
    label: &str,
    compare: fn(&Case, &CheckedModel) -> bool,
    mutate: impl FnOnce(&mut CheckedModel),
) {
    let c = control(owner, label);
    let mut m = super::analyze(Snapshot::synthetic(&c.files).unwrap())
        .result
        .unwrap();
    assert!(compare(&c, &m));
    mutate(&mut m);
    assert!(!compare(&c, &m));
}
#[test]
fn comparator_faults() {
    damage("billing", "inherited", billing_ok, |m| {
        let a = m.facts.actors.values_mut().next().unwrap();
        std::mem::swap(&mut a.target, &mut a.flow);
    });
    damage("billing", "excluded", billing_ok, |m| {
        m.facts
            .actors
            .values_mut()
            .next()
            .unwrap()
            .ledger
            .negatives
            .clear();
    });
    damage("peers", "common-inhibitor", peers_ok, |m| {
        m.facts
            .participants
            .values_mut()
            .find(|j| j.participants.len() == 2)
            .unwrap()
            .participants
            .clear();
    });
    damage("peers", "future", peers_ok, |m| {
        let j = m
            .facts
            .participants
            .values_mut()
            .find(|j| j.participants.len() == 2)
            .unwrap();
        j.inhibitors
            .insert(m.effective.timers.values().next().unwrap()[0].clone());
    });
    damage("retry_activation", "inactive", activation_ok, |m| {
        let a = m.facts.actors.values_mut().next().unwrap();
        a.decisions
            .iter_mut()
            .find(|d| d.field == "retry_effect")
            .unwrap()
            .fallback = "";
    });
    damage("external_activation", "active", activation_ok, |m| {
        let a = m.facts.actors.values_mut().next().unwrap();
        a.decisions
            .iter_mut()
            .find(|d| d.field == "external_failure")
            .unwrap()
            .request
            .as_mut()
            .unwrap()
            .premises
            .clear();
    });
    damage("retry_activation", "active", activation_ok, |m| {
        let a = m.facts.actors.values_mut().next().unwrap();
        a.decisions
            .iter_mut()
            .find(|d| d.field == "retry_effect")
            .unwrap()
            .repeats
            .as_mut()
            .unwrap()
            .remove(&History::Unapplied);
    });
    damage(
        "step_spread",
        "effective-255",
        |c, m| attempts_ok(c, m, 0),
        |m| {
            m.facts
                .retries
                .values_mut()
                .next()
                .unwrap()
                .values_mut()
                .next()
                .unwrap()
                .attempts = 16;
        },
    );
    damage(
        "field_696",
        "effective",
        |c, m| requested(c, m, 696),
        |m| {
            m.effective.fields.values_mut().for_each(|f| {
                f.values.remove("delivery");
            });
        },
    );
    damaged_diagnostic();
}

fn damaged_diagnostic() {
    let c = control("static", "missing-catch");
    let mut d = super::analyze(Snapshot::synthetic(&c.files).unwrap())
        .result
        .unwrap_err()
        .language();
    assert!(rejected(&c, &d));
    d.issues[0].related.swap(0, 1);
    assert!(!rejected(&c, &d));
    d.issues[0].related.swap(0, 1);
    assert!(rejected(&c, &d));
    d.stage = Stage::Destination;
    assert!(!rejected(&c, &d));
}

use super::Status;

include!("m10_tests/contexts.rs");

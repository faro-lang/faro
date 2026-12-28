use super::{
    destination::{Data, Lowered, Source as Producer},
    diagnostics::{Diagnostics, Location},
    graph::CheckedGraph,
    identity::{DeclId, Kind, Origin},
    parameters::Scalar,
    properties::{Cell, Test},
};
use faro_syntax::syntax::{
    ast::{
        BaseType, Literal, MachineMember, MachineTail, OblMod, TransitionRhs, TransitionTrigger,
    },
    authored::SiteRole,
};
use std::sync::Arc;
include!("products.rs");
include!("repairs.rs");
include!("values.rs");
include!("constructors.rs");

fn source_at(l: &Location) -> &str {
    &l.revision.files[l.path.as_ref()].text[l.span.start..l.span.end]
}

fn inspect(c: &Case, input: Snapshot) {
    let revision = input.revision.clone();
    let prefix_input = input.clone();
    let analysis = super::analyze(input);
    super::view_tests::observe(c.id, &analysis);
    let errors = analysis
        .result
        .as_ref()
        .err()
        .map(|e| {
            e.language_ref()
                .issues
                .iter()
                .map(|i| (i.code, source_at(&i.primary).to_owned()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    assert_eq!(
        analysis.status().expect("unexpected refusal"),
        c.status(),
        "{} spread={} {errors:?}",
        c.id,
        c.spread
    );
    let prefix = if c.later().is_empty() {
        analysis.result.map(|m| (m.graph, m.lowered))
    } else {
        let failure = analysis.result.unwrap_err().language();
        assert_eq!(
            failure
                .issues
                .iter()
                .map(|i| (i.code, source_at(&i.primary)))
                .collect::<Vec<_>>(),
            c.later(),
            "{}",
            c.id
        );
        super::settled(&prefix_input)
    };
    match prefix {
        Err(e) => {
            let e = e.language();
            for issue in &e.issues {
                for l in std::iter::once(&issue.primary).chain(issue.related_sites()) {
                    assert!(Arc::ptr_eq(&l.revision, &revision));
                    let f = &revision.files[l.path.as_ref()];
                    assert_eq!(f.map.utf16_to_byte(&f.text, l.utf16.start), l.span.start);
                    assert_eq!(f.map.utf16_to_byte(&f.text, l.utf16.end), l.span.end);
                    assert!(l.operation.is_none());
                }
            }
            assert!(
                failure(c, &e),
                "{} spread={} {errors:?} {:?} {:?}",
                c.id,
                c.spread,
                e.issues[0]
                    .related
                    .iter()
                    .map(source_at)
                    .collect::<Vec<_>>(),
                e.issues[0].remedy
            );
        }
        Ok((g, l)) => {
            assert!(Arc::ptr_eq(&g.catalog.0, &revision));
            assert_eq!(
                l.products.len(),
                g.source.table.generators.len(),
                "{}",
                c.id
            );
            for (id, p) in &l.products {
                assert!(product(c, &g, &l, id, p), "{} {}", c.id, id.name());
            }
            validate_sites(c, &g, &l);
            check_constructors(c, &g, &l);
        }
    }
}

fn failure(c: &Case, e: &Diagnostics) -> bool {
    if e.stage != c.stage
        || !e.retained.is_empty()
        || e.issues
            .iter()
            .any(|i| i.stage != c.stage || i.code != c.code)
    {
        return false;
    }
    if c.group == "worker" && c.label.contains('.') {
        return worker_errors(c, e);
    }
    let [i] = e.issues.as_slice() else {
        return false;
    };
    let at = source_at(&i.primary);
    let related = i.related_sites().map(source_at).collect::<Vec<_>>();
    if c.code == "E_ATTR_REQUIRED" {
        return required(c, i);
    }
    if at.is_empty() {
        return false;
    }
    if c.group.starts_with("field-") {
        if c.spread && c.stage == Stage::Destination {
            let key = c.item.split(':').next().unwrap();
            let file = &c.files[0];
            return exact(
                file,
                &i.primary,
                file.text.find("...probe").unwrap(),
                "...probe",
            ) && matches!(i.expansion.as_deref(),Some(Failure::Output(p)) if p.path().iter().map(source_at).eq(["...probe",key])&&p.field.key.path==i.primary.path&&p.field.key.span.start==file.text.find("attrs probe = [").unwrap()+"attrs probe = [".len())
                && related.contains(&key);
        }
        if c.label == "omitted" {
            return match c.code {
                "E_ATTR_REQUIRED" => {
                    matches!(at, "retry" | "Paid" | "webhook_dispatch" | "M")
                        || at.contains("idempotent_external")
                }
                "E_LIB_HIDDEN_ASSUMPTION" => matches!(at, "OrderCreated" | "Paid"),
                "E_EXTERNAL_WITHOUT_ENV" => at == "target",
                _ => at.contains('(') || at.contains("webhook"),
            };
        }
        return field_position(c, &i.primary);
    }
    match c.group {
        "effects" => match c.label {
            "second-payload" => {
                at == "...group" && related.contains(&"B") && related.contains(&"payload.order_id")
            }
            "missing-input" => at == "missing",
            "wrong-record" | "dedup-key" => at == "payload.delivery_id",
            "missing-per-input" => at == "...group" && related.contains(&"input.events.id"),
            "decorator-after-list" | "generated-key" | "generated-flag" => {
                generated_collision(c, i)
            }
            v if v.contains("idempotent-by") || v.contains("retry-effect") => {
                let token = match v.rsplit('-').next().unwrap() {
                    "duplicate" => "input.id",
                    "missing" => "missing",
                    "deep" => "input.id.x",
                    "literal" => "true",
                    _ => unreachable!(),
                };
                if c.spread && c.stage == Stage::Destination {
                    at == "...probe" && related.contains(&token)
                } else {
                    at == token
                }
            }
            _ => lock_collision(c, i),
        },
        "owners" => at == "App::Topic::Pending" && i.routes.len() == 2,
        "domains" => match c.label {
            "profile" => at == "profile",
            "on-error" => at == "on_error",
            "kv-isolation" => at == "isolation",
            "scope-port" => at == "scope",
            "struct-prefix" => at == "rank",
            "signature-required" => at == "Paid",
            "terminal-dlq" => at == "DeadLetters",
            "bad-flag" => at == "true" || at == "pure",
            "bad-limit" => at == "0",
            "uk" => at == "uk",
            "cleanup-via" => at == "cleanup_via",
            "enforces" => at == "enforces",
            "effects" => at == "effects",
            "idempotent" => at == "idempotent",
            "generator-argument" => at == "delivery",
            "decorator-argument" => at == "idem_key",
            "lease-argument" => at == "per",
            _ => false,
        },
        _ => other_failure(c, i, at, &related),
    }
}
fn other_failure(c: &Case, i: &super::diagnostics::Issue, at: &str, related: &[&str]) -> bool {
    match c.group {
        "message-consent" | "webhook-consent" => match c.label {
            "missing" => matches!(at, "Paid" | "OrderCreated"),
            "empty" => at == "[]",
            "scalar" => at == "r",
            "enumeration" => at == "...local",
            _ => false,
        },
        "retry-gate" | "external-gate" | "dead-letter-gate" | "consent" => gate_failure(c, i),
        "generators" => generator_error(c, i),
        "lease-inline" | "lease-spread" => {
            let tag = c.item.split_once(": ").unwrap().1;
            (if c.spread {
                at == "...probe" && related.contains(&tag)
            } else {
                at == tag
            }) && related.iter().any(|r| r.contains("two_phase_lease"))
        }
        "properties" => match c.label {
            "bad-column" | "wrong-arity" => at == "2",
            "bad-cell" => at == "[]",
            "bad-width" => at.contains("'Open'") || at == "*",
            "bad-tag" => at == "c.M: 'Closed'",
            "bad-owner" => at == "c.Other: 'Open'",
            "wrong-type" => at == "'Open'",
            _ => false,
        },
        "worker" | "arguments" => argument_error(c, i),
        "actors-direct" | "instances-direct" => at == c.item.split_once(": ").unwrap().1,
        _ => {
            if c.stage == Stage::Expansion {
                at == c.label && related.contains(&"max_attempts") && related.contains(&"n")
            } else if c.spread {
                at == c.item && related.contains(&c.label) && related.contains(&"max_attempts")
            } else {
                at == c.item.split_once(": ").unwrap().1
            }
        }
    }
}
fn worker_errors(c: &Case, e: &Diagnostics) -> bool {
    let wanted = [
        ("s5_ack_bus", "ack", "event_id"),
        ("d1_ack_duplicate", "ack", "event_id"),
        ("c4_ack_after_write", "ack", "event_id"),
        ("c5_send_dlq", "dead_letter", "msg"),
        ("c5_send_dlq", "dead_letter", "reason"),
        ("c6_nack_bus", "nack", "event_id"),
    ];
    let worker = &c.files[1];
    e.issues.len() == 6
        && wanted.iter().any(|(s, _, k)| c.label == format!("{s}.{k}"))
        && e.issues.iter().zip(wanted).all(|(i, (step, port, label))| {
            let start = worker.text.find(&format!("{step}:")).unwrap();
            let pos = start + worker.text[start..].find(&format!("{label}:")).unwrap();
            let call = format!("Events::RawTelemetry.{port}");
            let site = start + step.len() + ": ".len();
            let events = &c.files[0];
            repair(i, label, port)
                && exact(worker, &i.primary, pos, label)
                && i.related.len() == 2
                && i.related_sites().count() == 2
                && exact(worker, &i.related[0], site, &call)
                && exact(
                    events,
                    &i.related[1],
                    events.text.find("RawTelemetry").unwrap(),
                    "RawTelemetry",
                )
        })
}
include!("challenges.rs");

fn field_position(case: &Case, location: &Location) -> bool {
    let file = &case.files[0];
    let prefix = if case.spread {
        "attrs probe = ["
    } else {
        row(
            case.group,
            if case.group == "field-958" {
                "invalid_template"
            } else {
                "template"
            },
        )
        .split_once('$')
        .unwrap()
        .0
    };
    let needle = format!("{prefix}{}", case.item);
    let needle = needle.replace(
        "[check: always]",
        if file.text.contains("...trigger") {
            "attrs trigger = [check: always] [...trigger]"
        } else {
            "[check: always]"
        },
    );
    let Some(index) = file.text.find(&needle) else {
        return false;
    };
    let start = index + needle.len() - case.item.len();
    let item = case.item.as_str();
    let (key, value) = item.split_once(": ").unwrap_or((item, item));
    let token = match case.group {
        "field-930" | "field-931" | "field-933" => {
            let call = if case.group == "field-933" {
                "finish("
            } else {
                "hold("
            };
            return exact(
                file,
                location,
                start - call.len(),
                &format!("{call}{item})"),
            );
        }
        "field-818" | "field-913" | "field-959" => "missing",
        "field-946" => "1",
        "field-948" => "2",
        "field-949" => "['Open']",
        "field-947" | "field-950" | "field-958" => item,

        "field-961" => "when",
        "field-960" | "field-962" => "unknown",
        _ if matches!(case.code, "E_RETIRED_FIELD" | "E_UNKNOWN_ATTR") => key,
        _ => value,
    };
    exact(file, location, start + item.find(token).unwrap(), token)
}

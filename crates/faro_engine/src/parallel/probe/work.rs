//! Optional machine-readable evidence for the existing M9p measurement.
use super::{Record, SmtResult, VerdictStatus};
use crate::json::JsonValue::{self as J, Array, Bool, Object, Str};
use std::{io::Write, sync::Arc};

fn text(value: impl ToString + Copy) -> J {
    Str(value.to_string())
}
fn answer(value: &SmtResult) -> J {
    match value {
        SmtResult::Sat => text("sat"),
        SmtResult::Unsat { core } => {
            Array(vec![text("unsat"), Array(core.iter().map(text).collect())])
        }
        SmtResult::Unknown(reason) => Array(vec![text("unknown"), text(reason)]),
    }
}

fn proof(row: &Arc<Record>) -> J {
    row.validate(true).unwrap();
    let key = &row.key;
    assert!(key.repair.is_none());
    let o = row.options;
    let report = row.finished.get().unwrap().as_ref().unwrap();
    let queries = report
        .queries
        .iter()
        .map(|q| {
            Array(vec![
                text(&q.port_fqn),
                text(&q.rel_path),
                text(q.span.start),
                text(q.span.end),
                text(&q.script),
                answer(&q.result),
            ])
        })
        .collect();
    let raw = row
        .raw
        .lock()
        .unwrap()
        .iter()
        .map(|(s, r)| Array(vec![text(s), answer(r)]))
        .collect();
    let flows = row
        .flows()
        .iter()
        .map(|slot| {
            let (visited, status) = slot.result.get().unwrap();
            let verdict = match status {
                VerdictStatus::Proved => text("PROVED"),
                VerdictStatus::Violated => text("VIOLATED"),
                VerdictStatus::Unknown(reason) => Array(vec![text("UNKNOWN"), text(reason)]),
            };
            Array(vec![text(&slot.name), text(visited), verdict])
        })
        .collect();
    Object(
        [
            ("role".into(), text(key.role)),
            ("index".into(), text(key.index)),
            ("name".into(), text(&key.name)),
            ("ops".into(), Array(key.ops.iter().map(text).collect())),
            ("scratch".into(), text(&key.digest)),
            ("digest".into(), text(&row.digest)),
            ("occurrence".into(), text(key.occurrence)),
            ("launched".into(), Bool(row.launched.unwrap())),
            ("solver".into(), text(&report.solver)),
            ("raw".into(), Array(raw)),
            ("queries".into(), Array(queries)),
            ("flows".into(), Array(flows)),
            (
                "options".into(),
                Array(vec![
                    text(o.max_states),
                    text(o.max_trace_steps),
                    Bool(o.check_vacuity),
                    Bool(o.exhaustive_reachability),
                    text(o.max_post_violation_states),
                    Bool(o.validate_bindings),
                ]),
            ),
        ]
        .into(),
    )
}

pub(super) fn emit(label: &str, ns: u128, records: &[Arc<Record>]) {
    let Some(path) = std::env::var_os("M10_WORK_OUT") else {
        return;
    };
    let frame = Array(vec![
        text(label),
        text(ns),
        Array(records.iter().map(proof).collect()),
    ])
    .to_json_string();
    let mut file = std::fs::OpenOptions::new()
        .create_new(label == "prime")
        .append(true)
        .open(path)
        .unwrap();
    file.write_all(&frame.len().to_le_bytes()).unwrap();
    file.write_all(frame.as_bytes()).unwrap();
}

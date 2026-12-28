//! The wide call spends a single acquisition, three channels and three
//! additional typed assignments before the first extra timeout disposition.
use crate::{
    candidate::{
        evidence::Reason,
        operational::{events::Cause, limits::EntryLedger, report::Report},
    },
    check::e3::model::operational::Channel,
};
pub(super) fn check(id: &str, r: &Report) {
    if id != "bounds.wide_remote" {
        return;
    }
    let work = r.ledgers.values().next().unwrap();
    let mut vectors = 0;
    for event in &r.events.edges {
        if matches!(event.cause, Cause::Call(Channel::Environment(_))) {
            let row = event
                .operands
                .as_ref()
                .unwrap()
                .disposition
                .as_ref()
                .unwrap();
            assert_eq!(row.remote.len(), 128);
            assert_eq!(row.ordinal, vectors);
            vectors += 1;
        }
    }
    assert_eq!(vectors, 4090);
    let denial = work
        .denied
        .iter()
        .find(|s| s.kind == "disposition")
        .unwrap();
    assert_eq!(denial.reason, Reason::ProofBudget("operation", 4097, 4096));
    assert_eq!(denial.position[2], 4090);
    assert_eq!(denial.position.len(), 131);
    assert_eq!(denial.position[3..].iter().fold(0, |n, i| n * 2 + i), 4090);
    assert!(EntryLedger::reserve(4095, 999_999).is_ok());
    assert_eq!(
        EntryLedger::reserve(4096, 1_000_000),
        Err(Reason::ProofBudget("operation", 4097, 4096))
    );
    assert_eq!(
        EntryLedger::reserve(0, 1_000_000),
        Err(Reason::ProofBudget("entry", 1_000_001, 1_000_000))
    );
}

/// Check effective policy costs without constructing a million parameters.
/// A root consisting solely of a spread is charged the nested body.
pub(super) fn policy_and_runtime() {
    use crate::candidate::{
        binding, graph,
        operational::limits::{self, Width},
    };
    use crate::catalog::{
        snapshot::{Snapshot, Source},
        versions,
    };
    formula_limit();
    let check = |text: String, expected: Result<usize, &str>| {
        let snap = Snapshot::synthetic(&[Source {
            path: "a.faro".into(),
            text: format!("namespace A\n{text}"),
        }])
        .unwrap();
        let catalog = versions::validate(&snap).unwrap();
        let graph = binding::collect(&catalog).unwrap();
        match (
            graph::preflight((catalog, graph)).map_err(crate::candidate::CheckFailure::language),
            expected,
        ) {
            (Ok(checked), Ok(total)) => assert_eq!(checked.budget.catalog, total),
            (Err(d), Err(code)) => assert_eq!(d.issues[0].code, code),
            (Err(d), Ok(_)) => panic!("unexpected preflight failure {:?}", d.issues),
            (Ok(_), Err(code)) => panic!("missing {code}"),
        }
    };
    let mut depth = "attrs p1 = [pure]\n".to_owned();
    for i in 2..=33 {
        use std::fmt::Write as _;
        writeln!(depth, "attrs p{i} = [...p{}]", i - 1).unwrap();
        if i == 32 {
            check(depth.clone(), Ok((2..=33).sum()));
        }
    }
    check(depth, Err("E_POLICY_DEPTH"));
    let wide = |key: &str, n: usize| {
        let names = (0..n)
            .map(|i| format!("a{i}"))
            .collect::<Vec<_>>()
            .join(",");
        format!("attrs {key} = [idempotent_by: [{names}]]\n")
    };
    check(wide("batch", 4093), Ok(4096));
    check(wide("batch", 4094), Err("E_POLICY_ROOT_WORK"));
    let mut catalog = wide("batch", 4093);
    for i in 0..243 {
        use std::fmt::Write as _;
        writeln!(catalog, "[...batch] component service{i} {{}}").unwrap();
    }
    check(catalog.clone() + &wide("z", 573), Ok(1_000_000));
    check(catalog + &wide("z", 574), Err("E_POLICY_CATALOG_WORK"));
    let mut width = Width {
        world: 4093,
        key: 1,
        cursor: 1,
        snapshot: 1,
        ..Default::default()
    };
    assert_eq!(width.preflight(), Ok(4096));
    width.staged = 1;
    assert_eq!(
        width.preflight(),
        Err(Reason::ProofBudget("live_slots", 4097, 4096))
    );
    let mut ledger = EntryLedger::new(1);
    for _ in 0..limits::QUERIES {
        crate::check::e2_smt::paths::charge_query(&mut ledger.remaining).unwrap();
    }
    assert!(crate::check::e2_smt::paths::charge_query(&mut ledger.remaining).is_err());
    assert_eq!(ledger.remaining, 0);
    for _ in 0..limits::ENTRY {
        ledger.charge(&mut 0).unwrap();
    }
    assert_eq!(
        ledger.charge(&mut 0),
        Err(Reason::ProofBudget("entry", 1_000_001, 1_000_000))
    );
    assert_eq!(ledger.total(), limits::ENTRY);
}

fn formula_limit() {
    use crate::candidate::operational::properties::size;
    use faro_syntax::syntax::ast::{Expr, Literal, UnaryOp};
    let mut term = Expr::Literal(Literal::Bool(true));
    for n in 2..=16385 {
        term = Expr::Unary {
            op: UnaryOp::Not,
            expr: Box::new(term),
        };
        if n == 16384 {
            assert_eq!(size(&term, std::iter::empty()).unwrap(), n);
        }
    }
    let failure = size(&term, std::iter::empty()).unwrap_err();
    while let Expr::Unary { expr, .. } = term {
        term = *expr;
    }
    assert_eq!(
        Reason::from(&failure),
        Reason::ProofBudget("formula_nodes", 16385, 16384)
    );
}

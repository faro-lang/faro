//! Exercise narrow counters without constructing the enormous catalog suffix.
use super::records::emit;
use crate::{
    candidate::{
        evidence::Reason,
        operational::limits::{self, Choices, EntryLedger},
    },
    check::e3::model::checked,
};

fn exercise(d: &'static str, n: usize, max: usize) -> (usize, usize, Result<(), Reason>) {
    let mut ledger = EntryLedger::new(usize::MAX);
    let mut local = 0;
    let mut built = 0usize;
    match d {
        "operation_combinations" | "entry_combinations" => {
            let result = (0..n).try_for_each(|_| {
                if d == "entry_combinations" {
                    local = 0;
                }
                ledger.charge(&mut local)?;
                built += 1;
                Ok(())
            });
            (ledger.combinations, built, result)
        }
        "queries" | "port_queries" => {
            let result = (0..n).try_for_each(|_| {
                crate::check::e2_smt::paths::charge_query(&mut ledger.remaining)
                    .map_err(crate::candidate::operational::values::backend)?;
                built += 1;
                Ok(())
            });
            (limits::QUERIES - ledger.remaining, built, result)
        }
        _ => {
            let result = match d {
                "live_slots" => limits::Choices::new(n).map(|choices| built = choices.width()),
                "formula_nodes" => formula(n, &mut built),
                "counter_upper" => checked::bound::<i8>(d, n as i128, max as i128)
                    .map(|_| built = n)
                    .map_err(|e| Reason::from(&e)),
                _ => checked::count(d, n, max)
                    .map(|()| built = n)
                    .map_err(|e| Reason::from(&e)),
            };
            (if result.is_ok() { n } else { 0 }, built, result)
        }
    }
}
fn boundary(d: &'static str, max: usize) {
    let harness = if matches!(
        d,
        "queries" | "port_queries" | "operation_combinations" | "entry_combinations"
    ) {
        "checked_cursor"
    } else {
        "preflight"
    };
    for (suffix, n) in [("exact", max), ("over", max + 1)] {
        let source = format!(r#"{{"dimension":"{d}","requested":{n},"limit":{max}}}"#);
        let (consumed, built, result) = exercise(d, n, max);
        let (replay, rebuilt, repeated) = exercise(d, n, max);
        assert_eq!((&result, consumed, built), (&repeated, replay, rebuilt));
        let excess = built.checked_sub(consumed).unwrap();
        assert_eq!(excess, 0);
        assert_eq!(result.is_ok(), n == max);
        let omission = match &result {
            Ok(()) => "null".into(),
            Err(Reason::ProofBudget(_, needed, limit)) => {
                format!(r#"["proof_budget","{d}",{needed},{limit},[{limit},{needed}]]"#)
            }
            Err(other) => panic!("{other:?}"),
        };
        emit(
            &format!("bounds.{d}_{suffix}"),
            &source,
            &format!(r#"{{"harness":"{harness}"}}"#),
            &format!(
                r#"{{"consumed":{consumed},"accepted":{},"omission":{omission},"constructed_suffix":{excess},"replay_consumed":{replay}}}"#,
                result.is_ok()
            ),
            &format!("{d} {n} {result:?} {consumed} {repeated:?} {replay}"),
        );
    }
}
fn cursor() {
    let mut choices = Choices::new(128).unwrap();
    let mut work = EntryLedger::new(usize::MAX);
    let mut first = String::new();
    let mut last = String::new();
    let mut built = 0;
    let error = loop {
        match choices.next(&mut work) {
            Ok(Some(bits)) => {
                built += 1;
                if first.is_empty() {
                    first = bits.iter().map(|b| if *b { '1' } else { '0' }).collect();
                }
                last.clear();
                last.extend(bits.iter().map(|b| if *b { '1' } else { '0' }));
            }
            Err(e) => break e,
            Ok(None) => panic!("missing operation limit"),
        }
    };
    let Reason::ProofBudget("operation", n, limit) = error else {
        panic!("{error:?}")
    };
    let accepted = work.combinations;
    assert_eq!(accepted, limits::EXPANSION);
    let excess = built - accepted;
    assert_eq!(excess, 0);
    let next = format!("{accepted:0128b}");
    let end = "1".repeat(last.len());
    emit(
        "bounds.cursor_128",
        r#"{"width":128,"first_bit":"rightmost","limit":4096}"#,
        r#"{"harness":"effect_cursor"}"#,
        &format!(
            r#"{{"accepted":{accepted},"first":"{first}","last":"{last}","omission":["proof_budget","operation_combinations",{n},{limit},"{next}","{end}"],"constructed_suffix":{excess},"peak_pending":1,"applied":false}}"#
        ),
        &format!("{work:?} {error:?} {first} {last}"),
    );
}
pub(super) fn run() {
    for (d, max) in [
        ("live_slots", limits::SLOTS),
        ("formula_nodes", limits::FORMULAS),
        ("queries", limits::QUERIES),
        ("port_queries", limits::QUERIES),
        ("operation_combinations", limits::EXPANSION),
        ("entry_combinations", limits::ENTRY),
        ("max_actors", 2),
        ("instances", 2),
        ("states", 31),
        ("obligations", 63),
        ("max_events", 2),
        ("max_duplicates", 1),
        ("counter_upper", 127),
    ] {
        boundary(d, max);
    }
    for d in ["flows", "counters", "lock_depth"] {
        boundary(d, u8::MAX.into());
    }
    for d in ["machines", "ports", "datastores", "steps", "blocks"] {
        boundary(d, u16::MAX.into());
    }
    for n in [-128, -129] {
        let result = checked::bound::<i8>("counter_lower", n, 127);
        let omission = match &result {
            Ok(value) => {
                assert_eq!(*value, i8::MIN);
                "null".into()
            }
            Err(checked::CoverageGap::Limit(d, needed, limit)) => {
                format!(r#"["proof_budget","{d}",{needed},{limit}]"#)
            }
            Err(e) => panic!("{e:?}"),
        };
        emit(
            &format!("bounds.counter_{}", -n),
            &n.to_string(),
            r#"{"harness":"signed_preflight"}"#,
            &format!(r#"{{"accepted":{},"omission":{omission}}}"#, result.is_ok()),
            &format!("{n} {result:?}"),
        );
    }
    for d in ["slots_product", "formula_growth"] {
        let width = usize::MAX / 2 + 1;
        let mut allocated = 0;
        let result = limits::product(
            d,
            width,
            2,
            if d == "slots_product" {
                limits::SLOTS
            } else {
                limits::FORMULAS
            },
            |n| allocated += n,
        );
        assert!(matches!(result, Err(Reason::ProofBudget(_, _, _))));
        assert_eq!(allocated, 0);
        emit(
            &format!("bounds.{d}"),
            &format!("[{width},2]"),
            r#"{"harness":"checked_arithmetic"}"#,
            &format!(
                r#"{{"accepted":{},"detail":"proof_budget","allocated":{allocated}}}"#,
                result.is_ok()
            ),
            &format!("{width} * 2 = {result:?}"),
        );
    }
    cursor();
    identity();
    products();
    arm_limits();
    seed_limits();
    enum_formula();
    lazy_regions();
    contract_width();
    channel_limits();
}

fn identity() {
    use crate::check::e3::explore::operational::identity_probe;
    let a = super::flow("port run() port tick()", "s:c.tick() return ok()");
    let proof = super::assessment(&a);
    let r = proof.raw.operational.as_ref().unwrap();
    let model = r.runs.values().next().unwrap().admission.as_ref().unwrap();
    for field in [
        "tuple",
        "application_bits",
        "attempt",
        "outcome",
        "history",
        "transaction",
        "lock_owner",
        "lock_depth",
        "machine",
        "obligation",
        "live_value",
        "residual",
        "source",
        "parent_trace",
        "dead_exact",
    ] {
        let (merge, keys, log) = identity_probe(model, field);
        assert_eq!(
            merge,
            matches!(field, "parent_trace" | "dead_exact"),
            "{field}"
        );
        assert_eq!(keys, if merge { 1 } else { 2 });
        emit(
            &format!("bounds.identity_{field}"),
            &format!(r#"{{"field":"{field}","before":0,"after":1}}"#),
            r#"{"harness":"checked_state_identity"}"#,
            &format!(r#"{{"merge":{merge},"keys":{keys}}}"#),
            &log,
        );
    }
}

fn formula(n: usize, allocated: &mut usize) -> Result<(), Reason> {
    use crate::candidate::operational::properties::{expression, size};
    use crate::check::e3::model::{SigmaPred, operational::evaluate};
    use faro_syntax::syntax::ast::{Expr, Literal, UnaryOp};
    let mut expr = Expr::Literal(Literal::Bool(true));
    for _ in 1..n {
        expr = Expr::Unary {
            op: UnaryOp::Not,
            expr: Box::new(expr),
        };
    }
    let mut built = 0;
    let result = size(&expr, std::iter::empty()).and_then(|_| {
        expression(&expr, |_| {
            built += 1;
            Ok(SigmaPred::True)
        })
    });
    while let Expr::Unary { expr: inner, .. } = expr {
        expr = *inner;
    }
    if let Ok(SigmaPred::Program(code)) = &result {
        *allocated = code.len();
        assert_eq!(code.len(), n);
        assert_eq!(evaluate(code, |p| matches!(p, SigmaPred::True)), n % 2 == 1);
    }
    assert_eq!(built, usize::from(n <= limits::FORMULAS));
    result.map(drop).map_err(|g| Reason::from(&g))
}

fn products() {
    // A missing success theory must leave an executable error alternative.
    let mixed = super::flow(
        "port run() port choose(){returns {ok:Instant(ms),logic_err:['Lost']}} port take(x:Int(1..10))",
        "s:let v=c.choose() catch {'Lost'=>goto t} return ok() t:c.take(0) return ok()",
    );
    let proof = super::assessment(&mixed);
    let r = proof.raw.operational.as_ref().unwrap();
    assert!(r.calls.iter().any(|(_, _, _, ok)| !*ok));
    assert!(
        r.omissions
            .iter()
            .any(|(_, _, reason)| *reason == Reason::Unsupported("value_theory"))
    );

    for accepted in [false, true] {
        let a = super::flow(
            &format!(
                "port run(x:Int(0..4095)) port choose(y:Int(0..4095)){{returns {{ok:Int(0..4095)}} ensures:{accepted}}}"
            ),
            "s:let v = c.choose(input.x) return ok()",
        );
        let proof = super::assessment(&a);
        let report = proof.raw.operational.as_ref().unwrap();
        let ledger = report
            .ledgers
            .iter()
            .find(|(id, _)| id.name() == "f")
            .unwrap()
            .1;
        assert_eq!(ledger.constructed, 4096);
        assert_eq!(ledger.typed, 4095);
        assert_eq!(ledger.omitted_products, [(0, 1, 0)]);
        assert_eq!(
            report
                .conditions
                .iter()
                .filter(|(_, name, ..)| *name == "ensures")
                .count(),
            4096
        );
        assert_eq!(report.calls.len(), 1);
        assert_eq!(report.edges.is_empty(), !accepted);
        assert!(
            report
                .omissions
                .iter()
                .any(|(_, _, r)| matches!(r, Reason::ProofBudget("operation", 4097, 4096)))
        );
    }
}

fn seed_limits() {
    let params = (0..8)
        .map(|i| format!("k{i}:Uuid"))
        .collect::<Vec<_>>()
        .join(",");
    let a = super::flow(
        &format!("port run({params}) port take(x:Int(1..10))"),
        "s:c.take(0) return ok()",
    );
    let proof = super::assessment(&a);
    let r = proof.raw.operational.as_ref().unwrap();
    let ledger = r.ledgers.iter().find(|(id, _)| id.name() == "f").unwrap().1;
    assert_eq!(ledger.seed_assignments, 4096);
    assert!(
        r.omissions
            .iter()
            .any(|(_, _, r)| matches!(r, Reason::ProofBudget("operation", 4097, 4096)))
    );
    assert!(r.calls.iter().any(|(_, _, _, ok)| !ok));
    assert_eq!(proof.raw.status, super::Status::Violated);
    for (actors, width) in [(1, 4097), (2, 2049)] {
        let params = (0..width)
            .map(|i| format!("k{i}:Int(1..1)"))
            .collect::<Vec<_>>()
            .join(",");
        let a = super::fixture(&format!(
            "component c {{port run({params}) port tick()}} flow f for c.run {{concurrency {{max_actors:{actors}}} steps {{s:c.tick() return ok()}}}}"
        ));
        let proof = super::assessment(&a);
        let r = proof.raw.operational.as_ref().unwrap();
        let ledger = r.ledgers.iter().find(|(id, _)| id.name() == "f").unwrap().1;
        assert_eq!((ledger.seed_assignments, ledger.root_allocations), (0, 0));
        assert!(
            r.omissions
                .iter()
                .any(|(_, _, r)| matches!(r, Reason::ProofBudget("live_slots", _, 4096))),
            "{:?}",
            r.omissions
        );
    }
}
fn arm_limits() {
    for width in [0, 4095] {
        let a = super::flow(
            &format!(
                "port run(x:Int(0..{width})) port choose(){{returns {{ok:Int(0..4095)}}}} port take(x:Int(1..10))"
            ),
            "s:let v=c.choose() if v == 0 {return ok()} else {goto t} t:c.take(0) return ok()",
        );
        let proof = super::assessment(&a);
        let r = proof.raw.operational.as_ref().unwrap();
        let ledger = r.ledgers.iter().find(|(id, _)| id.name() == "f").unwrap().1;
        assert_eq!(ledger.constructed, 4096);
        assert!(
            r.omissions
                .iter()
                .any(|(_, _, r)| matches!(r, Reason::ProofBudget("operation", 4097, 4096)))
        );
        assert!(r.branches.iter().any(|(_, arm, n)| *arm == 0 && *n == 1));
        assert!(r.branches.iter().all(|(_, arm, _)| *arm == 0));
        assert!(r.calls.iter().all(|(_, _, _, ok)| *ok));
    }
}
fn enum_formula() {
    for (width, count) in [(3500, 1), (150, 32)] {
        let tags = (0..width)
            .map(|i| format!("'T{i}'"))
            .collect::<Vec<_>>()
            .join(",");
        let cond = vec!["input.x == 'T0'"; count].join(" || ");
        let a = super::fixture(&format!(
            "component c {{port f(x:Enum[{tags}],n:Int(0..5000)){{returns {{ok:Bool}} ensures:{cond}}}}}"
        ));
        let proof = super::assessment(&a);
        let r = proof.raw.operational.as_ref().unwrap();
        assert!(
            r.omissions
                .iter()
                .any(|(_, _, r)| matches!(r, Reason::ProofBudget("formula_nodes", _, 16384))),
            "{:?}",
            r.omissions
        );
        assert!(r.ledgers.values().all(|l| l.remaining == limits::QUERIES));
    }
}

fn lazy_regions() {
    for (small, large, dimension) in [
        ("Bytes(0..20000)", "Bytes(18000..20000)", "value_bytes"),
        (
            "Text(0..20000,codepoints)",
            "Text(18000..20000,codepoints)",
            "value_scalars",
        ),
    ] {
        let a = super::fixture(&format!(
            "component c {{port run(x:{small}) port split(x:{large}) port take(x:Int(1..10))}} flow f for c.run {{concurrency {{max_actors:1}} steps {{s:c.take(0) return ok()}}}}"
        ));
        let proof = super::assessment(&a);
        let r = proof.raw.operational.as_ref().unwrap();
        let ledger = r.ledgers.iter().find(|(id, _)| id.name() == "f").unwrap().1;
        assert_eq!(ledger.seed_assignments, 2);
        assert!(
            r.omissions
                .iter()
                .any(|(_, _, r)| *r == Reason::ProofBudget(dimension, 18000, 16384)),
            "{:?}",
            r.omissions
        );
        assert!(r.calls.iter().any(|(_, _, _, ok)| !ok));
    }
}

fn contract_width() {
    let fields = |count| {
        (0..count)
            .map(|i| format!("k{i}:Int(1..1)"))
            .collect::<Vec<_>>()
            .join(",")
    };
    for (width, output, needed) in [(2049, "R", 4098), (4097, "Bool", 4097)] {
        let a = super::fixture(&format!(
            "struct R {{{}}} component c {{port f(x:R){{returns {{ok:{output}}} ensures:true}}}}",
            fields(width)
        ));
        let proof = super::assessment(&a);
        let r = proof.raw.operational.as_ref().unwrap();
        let ledger = r.ledgers.values().next().unwrap();
        assert_eq!((ledger.typed, ledger.constructed), (0, 0));
        assert!(
            r.omissions
                .iter()
                .any(|(_, _, r)| *r == Reason::ProofBudget("live_slots", needed, 4096)),
            "{:?}",
            r.omissions
        );
        assert!(r.conditions.is_empty());
    }
    for (actors, width) in [(1, 2049), (2, 1366)] {
        let a = super::fixture(&format!(
            "struct R {{{}}} component c {{port run(x:R) port make(){{returns {{ok:R}}}}}} flow f for c.run {{concurrency {{max_actors:{actors}}} steps {{s:let v=c.make() return ok()}}}}",
            fields(width)
        ));
        let proof = super::assessment(&a);
        let r = proof.raw.operational.as_ref().unwrap();
        let ledger = r.ledgers.iter().find(|(id, _)| id.name() == "f").unwrap().1;
        assert_eq!(ledger.constructed, 0);
        assert!(
            r.omissions
                .iter()
                .any(|(_, _, r)| *r == Reason::ProofBudget("live_slots", 4098, 4096)),
            "{:?}",
            r.omissions
        );
    }
}
fn channel_limits() {
    for (args, n, guard) in [("x:Int(0..4096)", 8192, ""), ("", 4096, " when false")] {
        let tags = (0..n)
            .map(|i| format!("'E{i}'{guard}"))
            .collect::<Vec<_>>()
            .join(",");
        let a = super::fixture(&format!(
            "component c {{port f({args}){{returns {{ok:Bool when false,logic_err:[{tags}]}} ensures:true}}}}"
        ));
        let proof = super::assessment(&a);
        let r = proof.raw.operational.as_ref().unwrap();
        let ledger = r.ledgers.values().next().unwrap();
        assert_eq!(ledger.remaining, limits::QUERIES);
        let dimension = if args.is_empty() {
            assert_eq!(ledger.typed, 4096);
            assert_eq!(ledger.omitted_products, [(4095, 0, 0)]);
            assert_eq!(r.conditions.len(), 4096);
            "operation"
        } else {
            assert_eq!(ledger.typed, 0);
            assert!(r.conditions.is_empty());
            "formula_nodes"
        };
        assert!(
            r.omissions
                .iter()
                .any(|(_, _, r)| matches!(r,Reason::ProofBudget(d,_,_) if *d==dimension)),
            "{:?}",
            r.omissions
        );
    }
}

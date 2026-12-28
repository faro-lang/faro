pub(in crate::candidate) mod cases;
use crate::{
    candidate::{self, CheckFailure, Refusal},
    catalog::snapshot::{Snapshot, Source},
};

#[test]
fn confirmation() {
    cases::measure::assertion_environment();
    cases::measure::member_controls();
    clipped_records();
    cases::measure::withheld_checks();
    cases::measure::fault_checks(4, 52);
    cases::measure::inspect_checks(4, 28);
    cases::measure::assess_checks(4, 26);
    cases::measure::withheld_assessments();
    cases::measure::retry_checks();
    cases::measure::reload_checks();
    cases::measure::call_checks();
    candidate::m10_tests::driven_refreshes();
    withdrawal();
    cases::measure::authorization_checks();
    for key in [
        "[pk] id: HoldKey",
        "[...chain] id: HoldKey",
        "id: HoldKey pk(id)",
    ] {
        let input = Snapshot::synthetic(&[Source {
            path: "a.faro".into(),
            text: format!(
                "namespace A
pub type HoldKey = opaque
attrs key = [pk]
attrs chain = [...key]
pub datastore db: relational {{
    schema holds {{ {key} }}
    pub schema orders {{
        first: Fk<db.holds(id)>
        second: Fk<db.holds(id)>
    }}
}}"
            ),
        }])
        .unwrap();
        let mut model = candidate::analyze(input).result.unwrap();
        assert_eq!(model.graph.source.eligible.len(), 2);
        model.lift(&std::collections::BTreeSet::default()).unwrap();
        let first = model
            .graph
            .source
            .eligible
            .values()
            .next()
            .unwrap()
            .member
            .clone();
        model
            .graph
            .source
            .eligible
            .values_mut()
            .last()
            .unwrap()
            .member = first;
        assert!(matches!(
            model.lift(&std::collections::BTreeSet::default()),
            Err(CheckFailure::Refused(Refusal::Confirmation))
        ));
    }
    cases::measure::assigned(4);
}

#[derive(Clone, Copy)]
pub(in crate::candidate) enum Fault {
    Omit,
    Repeat,
    Receiver(Swap),
}

/// The one observed receiver value which a test replaces. A target is named
/// by its qualified spelling, a producer by its token in the source.
#[derive(Clone, Copy)]
pub(in crate::candidate) enum Swap {
    Deferral,
    Producer(&'static str),
    Target(&'static str),
}

struct Assignment {
    revision: std::sync::Arc<crate::catalog::snapshot::Revision>,
    path: &'static str,
    member: std::ops::Range<usize>,
    ordinal: usize,
    visited: usize,
    fault: Fault,
}

thread_local! {
    static EDGE: std::cell::RefCell<Option<Assignment>> = const {std::cell::RefCell::new(None)};
}

pub(super) fn edge_intervention(mark: &super::Mark) -> Option<Fault> {
    intervention(mark, |fault| !matches!(fault, Fault::Receiver(_)))
}

pub(super) fn receiver_intervention(mark: &super::Mark) -> Option<Swap> {
    match intervention(mark, |fault| matches!(fault, Fault::Receiver(_)))? {
        Fault::Receiver(swap) => Some(swap),
        Fault::Omit | Fault::Repeat => None,
    }
}

/// Count a visit only where the assigned fault belongs.
fn intervention(mark: &super::Mark, here: impl FnOnce(Fault) -> bool) -> Option<Fault> {
    EDGE.with_borrow_mut(|current| {
        let target = current.as_mut().filter(|target| here(target.fault))?;
        let location = &mark.location;
        if location.revision != target.revision
            || location.path.as_ref() != target.path
            || (location.span.start..location.span.end) != target.member
        {
            return None;
        }
        target.visited += 1;
        (target.visited == target.ordinal).then_some(target.fault)
    })
}

pub(in crate::candidate) fn at_edge<T>(
    input: &Snapshot,
    path: &'static str,
    member: std::ops::Range<usize>,
    ordinal: usize,
    fault: Fault,
    run: impl FnOnce() -> T,
) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            EDGE.take();
        }
    }
    EDGE.with_borrow_mut(|current| {
        assert!(current.is_none() && ordinal > 0);
        *current = Some(Assignment {
            revision: input.revision.clone(),
            path,
            member,
            ordinal,
            visited: 0,
            fault,
        });
    });
    let _reset = Reset;
    let outcome = run();
    assert_eq!(EDGE.take().unwrap().visited, ordinal);
    outcome
}

fn withdrawal() {
    use candidate::{
        ClaimRequest, Probe, Scope, Selection,
        inspection::{INVALID, LOOKUPS, SPAWN_ATTEMPTS, UNAVAILABLE, UNRESOLVED},
    };
    let text = "namespace A
pub type HoldKey = opaque
pub datastore db: relational {
    schema holds { [pk] id: HoldKey }
    pub schema orders { hold_id: Fk<db.holds(id)> }
}";
    let input = |text: &str| {
        Snapshot::synthetic(&[Source {
            path: "a.faro".into(),
            text: text.into(),
        }])
        .unwrap()
    };
    let member = "hold_id: Fk<db.holds(id)>";
    let start = text.find(member).unwrap();
    let at = start..start + member.len();
    let source = input(text);
    for lexical in [
        candidate::m10c_tests::lexical_analyze,
        candidate::m10d_tests::lexical_analyze,
    ] {
        assert!(lexical(source.clone()).result.is_ok());
        let denied = at_edge(&source, "a.faro", at.clone(), 1, Fault::Omit, || {
            lexical(source.clone())
        });
        assert!(matches!(
            denied.result,
            Err(CheckFailure::Refused(Refusal::Confirmation))
        ));
        assert!(denied.update.is_none() && denied.lifted.is_empty());
    }
    for fault in [Fault::Omit, Fault::Repeat] {
        let good = candidate::analyze(source.clone());
        assert!(good.result.is_ok());
        let denied = at_edge(&source, "a.faro", at.clone(), 1, fault, || {
            good.refresh(Ok(source.clone())).unwrap()
        });
        assert!(matches!(
            denied.result,
            Err(CheckFailure::Refused(Refusal::Confirmation))
        ));
        assert!(denied.update.is_none() && denied.lifted.is_empty());
        let prior = (LOOKUPS.get(), SPAWN_ATTEMPTS.get());
        for selection in [
            Selection::All,
            Selection::Changes,
            Selection::Targets(vec![Probe::new("A", "missing")]),
        ] {
            assert_eq!(
                denied.inspect(&Scope::Full, &selection, 0).unwrap_err(),
                UNAVAILABLE
            );
        }
        let probes = ClaimRequest::Targets(vec![Probe::new("A", "missing")]);
        let zero = candidate::ProofOptions {
            max_states: 0,
            ..Default::default()
        };
        assert_eq!(
            denied.assess(&Scope::Public, &probes, zero).err(),
            Some(UNRESOLVED)
        );
        assert_eq!(
            denied.assess(&Scope::Full, &probes, zero).err(),
            Some(INVALID)
        );
        assert_eq!(
            denied
                .assess(&Scope::Full, &probes, candidate::ProofOptions::default())
                .err(),
            Some(UNAVAILABLE)
        );
        assert_eq!(prior, (LOOKUPS.get(), SPAWN_ATTEMPTS.get()));
        let cold = denied.refresh(Ok(source.clone())).unwrap();
        assert!(cold.result.is_ok() && cold.update.is_none());
    }
    let cycle = input(&format!("{text}
datastore extra: relational {{ schema t {{ [pk] id: Uuid other: Uuid? fk(other) -> extra.u(id) }} schema u {{ [pk] id: Uuid other: Fk<extra.t(id)> }} }}"));
    let failure = at_edge(&cycle, "a.faro", at, 1, Fault::Omit, || {
        candidate::analyze(cycle.clone())
    });
    let issues = failure.result.unwrap_err().language();
    assert_eq!(issues.stage, candidate::Stage::Static);
    assert_eq!(
        issues.issues.iter().map(|i| i.code).collect::<Vec<_>>(),
        ["E_SCHEMA_FK_CYCLE"]
    );
}

/// Enforce the cold and lift order independently of the final tuple. Never
/// count a refused cold check as a successful intervention in a later lift.
#[derive(Debug, PartialEq, Eq)]
enum Visit {
    Checked(bool, bool),
    Requested,
    RefusedAfterLift,
}
thread_local! {
    static CAPTURE: std::cell::RefCell<Option<Vec<Visit>>> = const { std::cell::RefCell::new(None) };
}

pub(in crate::candidate) fn capture_selection(ids: &super::BTreeSet<super::DeclId>) {
    CAPTURE.with_borrow_mut(|state| {
        if let Some(log) = state {
            assert_eq!(ids.len(), 1);
            assert!(
                ids.iter()
                    .all(|id| id.namespace == ["A"] && id.name() == "nc")
            );
            log.push(Visit::Requested);
        }
    });
}

/// Analyze one side of an authorization, or lift what it asks for.
pub(in crate::candidate) fn capture_visit(
    after: bool,
    lifted: Option<&super::BTreeSet<super::DeclId>>,
    make: impl FnOnce() -> candidate::Analysis,
) -> candidate::Analysis {
    let lift = lifted.is_some();
    cases::measure::visiting(after, lifted);
    let input = make();
    cases::measure::visited(&input);
    CAPTURE.with_borrow_mut(|state| {
        if let Some(log) = state {
            if input.result.is_ok() {
                assert_eq!(input.lifted.len(), usize::from(lift));
                log.push(Visit::Checked(after, lift));
            } else {
                assert!(after && lift && input.lifted.is_empty() && input.update.is_none());
                assert!(matches!(
                    input.result,
                    Err(CheckFailure::Refused(Refusal::Confirmation))
                ));
                log.push(Visit::RefusedAfterLift);
            }
        }
    });
    input
}

pub(in crate::candidate) fn observe_capture(
    omit: bool,
    run: impl FnOnce() -> Result<(), candidate::operational::mutation::Rejection>,
) -> Result<(), candidate::operational::mutation::Rejection> {
    use candidate::operational::mutation::Rejection;
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            CAPTURE.take();
        }
    }
    CAPTURE.with_borrow_mut(|state| {
        assert!(state.is_none());
        *state = Some(Vec::new());
    });
    let _reset = Reset;
    let result = run();
    let visits = CAPTURE.take().unwrap();
    if result.is_ok() || omit {
        assert_eq!(
            result,
            if omit {
                Err(Rejection::Refused)
            } else {
                Ok(())
            }
        );
        assert_eq!(
            visits,
            [
                Visit::Checked(false, false),
                Visit::Requested,
                Visit::Checked(false, true),
                Visit::Checked(true, false),
                Visit::Requested,
                if omit {
                    Visit::RefusedAfterLift
                } else {
                    Visit::Checked(true, true)
                },
            ]
        );
    } else {
        assert!(visits.is_empty());
    }
    result
}

#[test]
fn audience() {
    use candidate::{
        Probe, Scope, Selection, Validation,
        inspection::{LOOKUPS, UNRESOLVED},
    };
    cases::measure::branch_checks(5);
    cases::measure::inspect_checks(5, 21);
    cases::measure::assess_checks(5, 14);
    cases::measure::change_checks();
    cases::measure::paired_checks();
    candidate::m10_tests::registered_proofs();
    cases::audience_transfers();
    let one = audience_input("Fk<db.holds_one(id)>", "HoldKey");
    let two = audience_input("Fk<db.holds_two(id)>", "HoldKey");
    let plain = audience_input("V::HoldKey", "HoldKey");
    let twin = audience_input("Fk<db.holds_one(id)>", "TwinKey");
    let changed = audience_input("V::TwinKey", "TwinKey");
    let [first, second, direct, other, bare] =
        [&one, &two, &plain, &twin, &changed].map(|s| candidate::analyze(s.clone()));
    let reader = Scope::Local("Reader".into());
    let targets = |names: &[&str]| {
        Selection::Targets(
            names
                .iter()
                .map(|name| Probe::new("Reader", name))
                .collect(),
        )
    };
    for (scope, selection, count) in [
        (Scope::Public, Selection::All, 1),
        (Scope::Full, Selection::Boundary("A".into()), 1),
        (Scope::Full, Selection::WithBoundary("A".into()), 1),
        (reader.clone(), targets(&["A::db.orders"]), 1),
        (reader.clone(), targets(&["A::Summary"]), 0),
        (reader.clone(), targets(&["A::Summary", "A::db.orders"]), 1),
        (reader.clone(), targets(&["A::db.orders", "A::Summary"]), 1),
    ] {
        let view = |a: &candidate::Analysis| a.inspect(&scope, &selection, usize::MAX).unwrap();
        let initial = view(&first);
        assert_eq!(initial.status, Validation::Checked, "{initial:?}");
        assert_eq!(initial, view(&second));
        assert_eq!(initial, view(&direct));
        let next = view(&other);
        assert_eq!(next, view(&bare));
        for (report, expected) in [(&initial, "HoldKey"), (&next, "TwinKey")] {
            let associations: Vec<_> = report
                .details
                .dependencies
                .iter()
                .filter(|row| row.kind == "column value")
                .collect();
            assert_eq!(associations.len(), count);
            if let Some(value) = associations.first() {
                assert!(report.restricted);
                assert!(value.site.is_none() && value.route.is_empty());
                assert_eq!(value.consumer.path.last().unwrap().name, "hold_id");
                assert_eq!(value.target.namespace, "V");
                assert_eq!(value.target.path.last().unwrap().name, expected);
                assert_eq!(report.details.dependencies.last(), Some(*value));
            }
        }
        for budget in [
            initial.summary_cost - 1,
            initial.summary_cost,
            initial.cost - 1,
            initial.cost,
        ] {
            assert_eq!(
                first.inspect(&scope, &selection, budget),
                direct.inspect(&scope, &selection, budget)
            );
        }
    }
    check_full_audience(&first);
    for name in ["A::db.holds_one", "A::db.holds_nil"] {
        let lookups = LOOKUPS.get();
        let denied = Selection::Targets(vec![Probe::new("A", name)]);
        assert_eq!(first.inspect(&Scope::Public, &denied, 0), Err(UNRESOLVED));
        assert_eq!(LOOKUPS.get(), lookups);
        assert_eq!(
            first.inspect(&reader, &targets(&[name]), 0),
            Err(UNRESOLVED)
        );
        assert_eq!(LOOKUPS.get(), lookups + 1);
    }
    audience_changes(&one, &two, &plain, &twin, &changed);
    audience_routes();
    shared_hops();
    ordered_links();
    separate_sides();
    chained_hops();
    repeated_hop();
    paired_columns();
    paired_viewers();
    paired_references();
    cases::measure::assigned(5);
}

/// Forwarding files, then the columns that use them. Aliases stay outside the
/// columns' namespace, so none is stripped as local.
fn forwarded(files: &[(&str, &str)], columns: &str) -> Snapshot {
    let mut sources: Vec<_> = files
        .iter()
        .map(|(name, body)| Source {
            path: format!("{}.faro", name.to_lowercase()),
            text: format!("namespace {name}\n{body}\n"),
        })
        .collect();
    sources.push(Source {
        path: "orders.faro".into(),
        text: format!("namespace Orders\npub datastore db: relational {{\n{columns}\n}}\n"),
    });
    Snapshot::synthetic(&sources).unwrap()
}

/// Outcomes of the hop joins and the first position of each joined hop.
fn joins(log: &[cases::measure::Captures]) -> Vec<(&'static str, usize)> {
    let hops: Vec<_> = log
        .iter()
        .filter_map(|row| match row {
            cases::measure::Captures::Join(result, hop) => Some((*result, hop)),
            cases::measure::Captures::Storage(..) => None,
        })
        .collect();
    hops.iter()
        .map(|(result, hop)| (*result, hops.iter().position(|(_, h)| h == hop).unwrap()))
        .collect()
}

/// Ordinals of one operation on one resource, in event order.
fn ordinals(log: &[cases::measure::Captures], op: &str, resource: &str) -> Vec<u64> {
    log.iter()
        .filter_map(|row| match row {
            cases::measure::Captures::Storage(o, name, data) if *o == op && *name == resource => {
                Some(data[0])
            }
            _ => None,
        })
        .collect()
}

/// Facts and their keys in transfer order.
fn transfers(log: &[cases::measure::Captures]) -> Vec<(&'static str, u64)> {
    log.iter()
        .filter_map(|row| match row {
            cases::measure::Captures::Storage("transfer", name, data) => {
                assert_eq!(data[0], data[1]);
                Some((*name, data[0]))
            }
            _ => None,
        })
        .collect()
}

fn link_reads(log: &[cases::measure::Captures]) -> Vec<&[u64]> {
    log.iter()
        .filter_map(|row| match row {
            cases::measure::Captures::Storage("read", "hop-link", data) => Some(data.as_slice()),
            _ => None,
        })
        .collect()
}

const SHARED: [(&str, &str); 3] = [
    ("B", "pub import C as Keys"),
    ("C", "pub import V as Inner\npub type NearKey = opaque"),
    ("V", "pub type FarKey = opaque"),
];

/// Routes `[a, b]` then `[a]`, then a current revision without captured facts.
fn shared_hops() {
    let routed = "pub schema t { first: B::Keys::Inner::FarKey second: B::Keys::NearKey }";
    let before = || forwarded(&SHARED, routed);
    let plain = "pub schema t { first: Uuid second: Uuid }";
    let log = cases::measure::refresh_captures(before(), forwarded(&SHARED, plain), true);
    assert_eq!(joins(&log), [("miss", 0), ("miss", 1), ("hit", 0)]);
    assert_eq!(link_reads(&log), [[0, 1]]);
    for op in ["reserve", "copy"] {
        assert_eq!(ordinals(&log, op, "fact-key"), [0, 1, 2, 3, 4, 5, 6, 7]);
    }
    assert_eq!(ordinals(&log, "release", "hop-link"), [1, 0]);
    let keys = |range: std::ops::Range<u64>| range.map(|n| ("fact-key", n));
    let mut moved = vec![("fact", 0)];
    moved.extend(keys(0..5));
    moved.push(("fact", 1));
    moved.extend(keys(5..8));
    assert_eq!(transfers(&log), moved);
    assert_eq!(
        ordinals(&log, "release", "fact-key"),
        [7, 6, 5, 4, 3, 2, 1, 0]
    );
    assert_eq!(ordinals(&log, "release", "fact"), [1, 0]);

    // A failed current revision disposes of the prior side without a transfer.
    let broken = forwarded(&SHARED, "pub schema t { first: B::Keys::Absent }");
    let log = cases::measure::refresh_captures(before(), broken, false);
    assert_eq!(joins(&log), [("miss", 0), ("miss", 1), ("hit", 0)]);
    assert!(transfers(&log).is_empty());
    assert_eq!(
        ordinals(&log, "release", "fact-key"),
        [7, 6, 5, 4, 3, 2, 1, 0]
    );
    assert_eq!(ordinals(&log, "release", "fact"), [1, 0]);
}

/// Route `[b, c, a]`. Links leave in descending identity order, which is
/// neither creation order nor its reverse.
fn ordered_links() {
    let files = [
        ("A", "pub import V as To"),
        ("B", "pub import C as To"),
        ("C", "pub import A as To"),
        ("V", "pub type Key = opaque"),
    ];
    let log = cases::measure::refresh_captures(
        forwarded(&files, "pub schema t { only: B::To::To::To::Key }"),
        forwarded(&files, "pub schema t { only: Uuid }"),
        true,
    );
    assert_eq!(joins(&log), [("miss", 0), ("miss", 1), ("miss", 2)]);
    assert_eq!(ordinals(&log, "reserve", "hop-link"), [0, 1, 2]);
    assert_eq!(ordinals(&log, "release", "hop-link"), [1, 0, 2]);
    assert_eq!(ordinals(&log, "release", "fact-key"), [5, 4, 3, 2, 1, 0]);
}

/// Equal routes on both sides keep separate copies. Links restart, while fact
/// and key ordinals continue.
fn separate_sides() {
    let routed = "pub schema t { only: B::Keys::NearKey }";
    let log = cases::measure::refresh_captures(
        forwarded(&SHARED, routed),
        forwarded(&SHARED, &format!("/// amended\n{routed}")),
        true,
    );
    let results: Vec<_> = joins(&log).into_iter().map(|(result, _)| result).collect();
    assert_eq!(results, ["miss", "miss"]);
    assert!(link_reads(&log).is_empty());
    assert_eq!(ordinals(&log, "reserve", "fact"), [0, 1]);
    assert_eq!(ordinals(&log, "copy", "fact-key"), [0, 1, 2, 3, 4, 5, 6, 7]);
    for op in ["reserve", "release"] {
        assert_eq!(ordinals(&log, op, "hop-link"), [0, 0]);
    }
    assert_eq!(
        ordinals(&log, "release", "fact-key"),
        [7, 6, 5, 4, 3, 2, 1, 0]
    );
}

/// Forty foreign keys reuse one route through twelve forwarding files.
fn chained_hops() {
    let names: Vec<_> = (0..=12).map(|i| format!("N{i:02}")).collect();
    let mut bodies: Vec<_> = names[1..]
        .iter()
        .map(|next| format!("pub import {next} as To"))
        .collect();
    bodies.push("pub type Key = opaque".into());
    let files: Vec<_> = names
        .iter()
        .zip(&bodies)
        .map(|(name, body)| (name.as_str(), body.as_str()))
        .collect();
    let columns = |ty: &str| {
        (0..40).fold(
            format!(
                "schema k {{ [pk] id: N00{}::Key }}\npub schema t {{",
                "::To".repeat(12)
            ),
            |text, i| format!("{text} c{i:02}: {ty}"),
        ) + " }"
    };
    let log = cases::measure::refresh_captures(
        forwarded(&files, &columns("Fk<db.k(id)>")),
        forwarded(&files, &columns("Uuid")),
        true,
    );
    let joined = joins(&log);
    let count = |result| joined.iter().filter(|(r, _)| *r == result).count();
    assert_eq!((joined.len(), count("miss"), count("hit")), (480, 12, 468));
    assert_eq!(link_reads(&log).len(), 468);
    assert_eq!(ordinals(&log, "copy", "fact-key").len(), 40 * 3 + 12);
    assert_eq!(
        ordinals(&log, "release", "fact-key"),
        (0..132).rev().collect::<Vec<_>>()
    );
}

/// Synthetic only, since a checked route never repeats a hop.
fn repeated_hop() {
    let input = forwarded(&SHARED, "pub schema t { only: B::Keys::NearKey }");
    let log = cases::measure::repeated_captures(input);
    assert_eq!(joins(&log), [("miss", 0), ("hit", 0)]);
    assert_eq!(link_reads(&log), [[0, 1]]);
    assert_eq!(ordinals(&log, "copy", "fact-key"), [0, 1, 2, 3]);
    assert_eq!(ordinals(&log, "release", "fact-key"), [3, 2, 1, 0]);
}

/// How often one decision had one outcome.
fn count(tally: &Tally, op: &str, result: &str) -> u64 {
    tally
        .iter()
        .filter(|((o, r), _)| *o == op && *r == result)
        .map(|(_, n)| n)
        .sum()
}
type Tally = std::collections::BTreeMap<(&'static str, &'static str), u64>;

const ONE: &str = "pub type One = opaque\npub type Two = opaque";
const AMENDED: &str = "/// amended\npub type One = opaque\npub type Two = opaque";

/// `a` and `z` exist in one revision only and `m` in both. Either order must
/// drain the tail of the side which ends last, and never pair two columns.
fn paired_columns() {
    let early = forwarded(&[("V", ONE)], "pub schema t { a: V::One m: V::One }");
    let late = forwarded(&[("V", ONE)], "pub schema t { m: V::Two z: V::One }");
    // Facts are numbered by revision, then by column. A held head is not read
    // again while the other side catches up.
    for (before, after, endpoint, reads) in [
        (&early, &late, "Two", [0, 2, 1, 3]),
        (&late, &early, "One", [0, 2, 3, 1]),
    ] {
        let (view, tally, log) =
            cases::measure::compared((before, after, after), candidate::Scope::Public);
        let [row] = view.details.dependencies.as_slice() else {
            panic!("{view:?}")
        };
        assert_eq!(row.kind, "column value");
        assert_eq!(row.consumer.path.last().unwrap().name, "m");
        assert_eq!(row.target.path.last().unwrap().name, endpoint);
        assert_eq!(count(&tally, "visit.fact", "seen"), 4);
        assert_eq!(count(&tally, "join.source", "hit"), 1);
        assert_eq!(count(&tally, "join.source", "miss"), 2);
        let heads: Vec<_> = log
            .iter()
            .filter_map(|row| match row {
                cases::measure::Captures::Storage("read", "fact", data) if data[1] == 0 => {
                    Some(data[0])
                }
                _ => None,
            })
            .collect();
        assert_eq!(heads, reads);
    }
}

/// Outside its namespace a column shows its value, never its raw operand.
/// A stale comparison drops the refresh record and each impact.
fn paired_viewers() {
    use candidate::Scope;
    let columns = "pub schema t { m: V::One }";
    let before = forwarded(&[("V", ONE)], columns);
    let after = forwarded(&[("V", AMENDED)], columns);
    let compared = |resident, scope| cases::measure::compared((&before, &after, resident), scope);
    // The type itself, then the column and its two containers.
    for (scope, internal, impacts) in [
        (Scope::Public, false, 1),
        (Scope::Local("Orders".into()), true, 4),
    ] {
        let (view, tally, _) = compared(&after, scope);
        assert_eq!(view.details.impacts.len(), impacts, "{view:?}");
        let raw = |sides: fn(&candidate::Impact) -> &[candidate::Application]| {
            view.details
                .impacts
                .iter()
                .flat_map(sides)
                .filter(|a| a.kind == "reference")
                .count()
        };
        let expected = usize::from(internal);
        assert_eq!(
            (raw(|i| &i.before), raw(|i| &i.after)),
            (expected, expected)
        );
        let (yes, no) = if internal { (4, 0) } else { (0, 3) };
        assert_eq!(count(&tally, "test.internal", "yes"), yes);
        assert_eq!(count(&tally, "test.internal", "no"), no);
    }
    let (view, tally, _) = compared(&before, Scope::Full);
    assert!(view.details.impacts.is_empty() && view.details.refresh.is_none());
    assert_eq!(count(&tally, "visit.impact", "seen"), 4);
    assert_eq!(count(&tally, "drop", "drop"), 1 + 4);
}

/// Pricing keeps a prefix of the optional records and drops the rest in order.
/// A refusal also drops the summary. The kinds and counts are those of the
/// frozen refusal `control-for-withhold-inspect-Full-All-0` on this source.
fn clipped_records() {
    let text = cases::pair().replace(
        "first_key: Fk<commerce_db.holds_one(hold_id)>\n    second_key",
        "hold_id",
    );
    let path = "a.faro".into();
    let input = Snapshot::synthetic(&[Source { path, text }]).unwrap();
    let all: Vec<_> = [
        ("expansion", 1),
        ("setting", 8),
        ("dependency", 4),
        ("declaration", 10),
    ]
    .into_iter()
    .flat_map(|(kind, count)| (0..count).map(move |n| (kind.to_owned(), n)))
    .collect();
    let inspect = |budget| cases::measure::clipped(&input, &candidate::Selection::All, budget);
    let (full, drops) = inspect(usize::MAX);
    let full = full.unwrap();
    assert!(drops.is_empty() && !full.truncated);
    for budget in [0, full.summary_cost - 1] {
        let (denied, drops) = inspect(budget);
        assert_eq!(denied.unwrap_err().code, "E_BUDGET");
        assert_eq!(drops[0], ("summary".to_owned(), 0));
        assert_eq!(drops[1..], all);
    }
    let mut lengths = vec![];
    let middle = usize::midpoint(full.summary_cost, full.cost);
    for budget in [full.summary_cost, middle, full.cost - 1, full.cost] {
        let (view, drops) = inspect(budget);
        let view = view.unwrap();
        let kept = usize::from(view.details.expansion.is_some())
            + view.details.settings.len()
            + view.details.dependencies.len()
            + view.details.declarations.len();
        assert_eq!(drops, all[kept..], "budget {budget}");
        assert_eq!(view.truncated, kept < all.len());
        lengths.push(kept);
    }
    let [none, some, most, every] = lengths[..] else {
        unreachable!()
    };
    assert!(none == 0 && 1 < some && some < most);
    assert_eq!((most, every), (all.len() - 1, all.len()));
    // Keep one impact, then clip the single expansion record which follows it.
    let paired = Snapshot::synthetic(&[Source {
        path: "a.faro".into(),
        text: cases::pair().into(),
    }])
    .unwrap();
    let next = candidate::analyze(input).refresh(Ok(paired)).unwrap();
    let selection = candidate::Selection::Changes;
    let changes = next.inspect(&candidate::Scope::Full, &selection, usize::MAX);
    let mut view = full;
    (view.cost, view.summary_cost) = (0, 0);
    view.details.impacts = changes.unwrap().details.impacts[..1].to_vec();
    let mut first = view.clone();
    first.details = candidate::inspection::Details {
        impacts: view.details.impacts.clone(),
        ..Default::default()
    };
    let (first, drops) = cases::measure::repriced(first, usize::MAX);
    assert!(drops.is_empty());
    let (view, drops) = cases::measure::repriced(view, first.unwrap().cost);
    let view = view.unwrap();
    assert_eq!(view.details.impacts.len(), 1);
    assert!(view.truncated && view.details.expansion.is_none());
    assert_eq!(drops, all);
}

/// Equal written paths pair only when their fields, expected kind and settled
/// route also agree. Equal rows without coordinates appear once.
fn paired_references() {
    use candidate::Scope;
    let check = |before: &Snapshot, after: &Snapshot, op: &str, others: u64| {
        let (view, tally, _) = cases::measure::compared((before, after, after), Scope::Full);
        assert!(view.details.diagnostics.is_empty(), "{op} {view:?}");
        assert_eq!(count(&tally, "test.path", "yes"), others + 1, "{op}");
        let order = ["test.fields", "test.expected", "test.lookup"];
        let last = order.iter().position(|o| *o == op).unwrap();
        for (i, op) in order.into_iter().enumerate() {
            assert_eq!(
                count(&tally, op, "yes"),
                others + u64::from(i < last),
                "{op}"
            );
            assert_eq!(count(&tally, op, "no"), u64::from(i == last), "{op}");
        }
        let rows = view.details.dependencies.iter();
        let paired = rows.filter(|row| row.kind == "paired reference").count();
        assert_eq!(u64::try_from(paired).unwrap(), others, "{op}");
    };
    let machine = "pub component c {
  pub port tick()
  [states: ['Open']] pub machine M {
    counter n: Int(0..2) = 0
    counter k: Int(0..2) = 0
    'Open' -> 'Open' on tick { n += 1 }
  }
}";
    let counters = |field: &str| {
        let bound = format!("invariant i {{ P::c.M.{field} <= 2 }}");
        forwarded(&[("P", machine), ("O", &bound)], "")
    };
    // The transition also names its port, which pairs unchanged.
    check(&counters("n"), &counters("k"), "test.fields", 1);
    let port = |item: &str, setting: &str| {
        forwarded(
            &[
                ("N", item),
                (
                    "O",
                    &format!("pub component c {{ [{setting}] pub port y() }}"),
                ),
            ],
            "",
        )
    };
    check(
        &port("pub lock X", "acquires: [N::X]"),
        &port("relaxations { pub X: \"text\" }", "relaxed_by: [N::X]"),
        "test.expected",
        0,
    );
    let aliased = |target: &str| {
        let facade = format!("pub import {target} as Keys");
        let files = [("B", facade.as_str()), ("V", ONE), ("W", ONE)];
        forwarded(&files, "pub schema t { m: B::Keys::One }")
    };
    check(&aliased("V"), &aliased("W"), "test.lookup", 0);

    // A shared setting reached through an alias adds a second reference to a
    // column. Only the column's own operand gives way to its value.
    let spread = |target: &str| {
        let facade = format!("pub import {target} as Keys");
        let files = [
            ("B", facade.as_str()),
            ("V", ONE),
            ("W", "pub attrs uniq = [unique]"),
            ("X", "pub attrs uniq = [unique]"),
        ];
        forwarded(&files, "pub schema t { [...B::Keys::uniq] m: V::One }")
    };
    let (before, after) = (spread("W"), spread("X"));
    let reader = Scope::Local("B".into());
    let (view, _, _) = cases::measure::compared((&before, &after, &after), reader);
    let used: Vec<_> = view
        .details
        .impacts
        .iter()
        .filter(|i| i.consumer.path.last().unwrap().name == "m")
        .flat_map(|i| [&i.before, &i.after])
        .map(|side| side.iter().map(|a| a.kind.as_str()).collect::<Vec<_>>())
        .collect();
    assert_eq!(used, [["reference"], ["reference"]]);

    let twice = |lock: &str| port(lock, "acquires: [N::X], releases: [N::X]");
    let (before, after) = (twice("pub lock X"), twice("/// amended\npub lock X"));
    let (view, tally, _) = cases::measure::compared((&before, &after, &after), Scope::Public);
    let rows = &view.details.dependencies;
    assert_eq!(
        rows.iter().map(|row| row.kind).collect::<Vec<_>>(),
        ["paired reference"]
    );
    let used: Vec<_> = view
        .details
        .impacts
        .iter()
        .filter(|i| i.consumer.path.last().unwrap().name == "y")
        .map(|i| (i.before.len(), i.after.len()))
        .collect();
    assert_eq!(used, [(1, 1)]);
    // One repeat in each revision, then one between the paired rows.
    assert_eq!(count(&tally, "test.contains", "yes"), 3);
}

fn check_full_audience(first: &candidate::Analysis) {
    use candidate::{Scope, Selection};
    for scope in [Scope::Full, Scope::Local("A".into())] {
        let full = first.inspect(&scope, &Selection::All, usize::MAX).unwrap();
        assert!(
            !full
                .details
                .dependencies
                .iter()
                .any(|d| d.kind == "column value")
        );
        assert!(
            full.details
                .dependencies
                .iter()
                .any(|d| d.kind == "reference"
                    && d.site.is_some()
                    && d.target.path.last().is_some_and(|p| p.name == "holds_one"))
        );
        assert_eq!(
            full.details
                .dependencies
                .iter()
                .any(|d| d.kind == "foreign key"),
            scope == Scope::Full
        );
    }
}

fn audience_input(operand: &str, endpoint: &str) -> Snapshot {
    Snapshot::synthetic(&[
        Source {
            path: "v.faro".into(),
            text: "namespace V\npub type HoldKey = opaque\npub type TwinKey = opaque\n".into(),
        },
        Source {
            path: "reader.faro".into(),
            text: "namespace Reader\n".into(),
        },
        Source {
            path: "a.faro".into(),
            text: format!(
                "namespace A
pub datastore db: relational {{
    schema holds_one {{ [pk] id: V::{endpoint} }}
    schema holds_two {{ [pk] id: V::HoldKey }}
    pub schema orders {{ [pk] id: Uuid hold_id: {operand} }}
}}
pub type Summary = Pick<db.orders, [hold_id]>
"
            ),
        },
    ])
    .unwrap()
}

fn audience_changes(
    one: &Snapshot,
    two: &Snapshot,
    plain: &Snapshot,
    twin: &Snapshot,
    changed: &Snapshot,
) {
    use candidate::{
        Scope, Selection,
        inspection::{Grants, operations::changes::Pair},
    };
    let delta = |before: &Snapshot, after: &Snapshot| {
        candidate::analyze(before.clone())
            .refresh(Ok(after.clone()))
            .unwrap()
            .inspect(&Scope::Public, &Selection::Changes, usize::MAX)
            .unwrap()
    };
    assert_eq!(delta(one, two), delta(one, plain));
    assert!(delta(one, two).details.dependencies.is_empty());
    let next = delta(one, twin);
    assert_eq!(next, delta(plain, changed));
    assert_eq!(next.details.dependencies.len(), 1);
    assert_eq!(next.details.dependencies[0].kind, "column value");
    let pair = |before: &Snapshot,
                after: &Snapshot,
                resident: &Snapshot,
                retained: Scope,
                current: Scope| {
        Pair::install(before.clone(), after.clone(), Grants::uniform(retained))
            .unwrap()
            .project(before, after, resident, &Grants::uniform(current))
            .unwrap()
    };
    let restricted = pair(one, twin, twin, Scope::Public, Scope::Full);
    let public = pair(one, twin, twin, Scope::Full, Scope::Public);
    assert_eq!(restricted.details, public.details);
    assert_eq!(
        public,
        pair(plain, changed, changed, Scope::Full, Scope::Public)
    );
    let kinds = |v: &candidate::Inspection| {
        v.details
            .dependencies
            .iter()
            .map(|d| d.kind)
            .collect::<Vec<_>>()
    };
    assert_eq!(kinds(&public), ["paired reference", "column value"]);
    for (resident, expected) in [(one, vec!["paired reference"]), (plain, vec![])] {
        let stale = pair(one, twin, resident, Scope::Full, Scope::Public);
        assert_eq!(kinds(&stale), expected);
        assert!(stale.details.refresh.is_none() && stale.details.impacts.is_empty());
    }
    let mut prefix = public.clone();
    prefix.details.declarations.clear();
    let both = prefix.clone().priced(usize::MAX).unwrap().cost;
    prefix.details.dependencies.pop();
    let before = prefix.priced(usize::MAX).unwrap().cost;
    for (budget, len) in [(before - 1, 0), (before, 1), (both - 1, 1), (both, 2)] {
        let cut = public.clone().priced(budget).unwrap();
        assert_eq!(cut.details.dependencies.len(), len);
        assert!(cut.restricted && cut.truncated);
    }
}

fn audience_routes() {
    use candidate::{Scope, Selection, Validation};
    let model = |facade: &str, key: &str, operand: &str, documentation: &str| {
        Snapshot::synthetic(&[
            Source { path: "a.faro".into(), text: format!("namespace A
pub datastore db: relational {{
    schema target {{ [pk] id: {key} }}
    pub schema orders {{ hold_id: {operand} }}
}}
") },
            Source { path: "b.faro".into(), text: format!("namespace B\n{facade}\n") },
            Source { path: "v.faro".into(), text: format!("namespace V\n{documentation}pub type HoldKey = opaque\npub type TwinKey = opaque\n") },
        ]).unwrap()
    };
    let changes = |before: &Snapshot, after: &Snapshot, scope: &Scope| {
        let old = candidate::analyze(before.clone());
        assert!(old.result.is_ok(), "{:?}", old.result.err());
        let next = old.refresh(Ok(after.clone())).unwrap();
        assert!(next.result.is_ok(), "{:?}", next.result.err());
        let view = next
            .inspect(scope, &Selection::Changes, usize::MAX)
            .unwrap();
        assert_eq!(view.status, Validation::Checked);
        view
    };
    let foreign = "Fk<db.target(id)>";
    let alias = "pub import V as Keys";
    let via = model(alias, "B::Keys::HoldKey", foreign, "");
    let direct = model(alias, "V::HoldKey", foreign, "");
    for replacement in ["", "import V as Keys"] {
        let after = model(replacement, "V::TwinKey", foreign, "");
        for reverse in [false, true] {
            let project = |input| {
                if reverse {
                    changes(&after, input, &Scope::Public)
                } else {
                    changes(input, &after, &Scope::Public)
                }
            };
            let view = project(&via);
            assert_eq!(view, project(&direct));
            assert_eq!(view.details.dependencies.len(), 1);
            let row = &view.details.dependencies[0];
            assert_eq!(row.kind, "column value");
            assert_eq!(
                row.target.path.last().unwrap().name,
                if reverse { "HoldKey" } else { "TwinKey" }
            );
        }
    }
    let plain = model("", "V::HoldKey", "V::HoldKey", "");
    let docs = model("", "V::HoldKey", "V::HoldKey", "/// amended\n");
    for scope in [Scope::Full, Scope::Public] {
        let view = changes(&plain, &docs, &scope);
        assert!(view.details.dependencies.is_empty());
        assert!(view.details.impacts.iter().any(|change| {
            change
                .consumer
                .path
                .last()
                .is_some_and(|p| p.name == "HoldKey")
        }));
        assert_eq!(
            view.details.impacts.iter().any(|change| change
                .consumer
                .path
                .last()
                .is_some_and(|p| p.name == "hold_id")),
            scope == Scope::Full
        );
    }
}

#[derive(Default)]
struct IndexAudit {
    stream: Vec<u8>,
    remap: Vec<usize>,
    moves: usize,
    comparisons: usize,
    compared: usize,
    releases: usize,
    failures: Vec<(super::RefId, Vec<&'static str>)>,
    intervene: Option<&'static str>,
    hits: usize,
    poisoned: Vec<(super::SiteId, usize, super::RefId, super::DeclId)>,
}

thread_local! {
    static AUDIT: std::cell::RefCell<Option<IndexAudit>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn index_op(op: &'static str, key: &[u8], data: &[usize]) {
    cases::measure::index(op, key, data);
    AUDIT.with_borrow_mut(|current| {
        let Some(audit) = current.as_mut() else {
            return;
        };
        match op {
            "register" => {
                audit
                    .stream
                    .extend(u64::try_from(key.len()).unwrap().to_le_bytes());
                audit.stream.extend(key);
                audit.remap.push(usize::MAX);
            }
            "move" => audit.moves += 1,
            "less" | "equal" | "greater" => {
                audit.comparisons += 1;
                audit.compared += data[3] + data[4];
            }
            "commit" | "reuse" => {
                audit.remap[data[0]] = data[1];
            }
            "release.unique-key" => audit.releases += 1,
            _ => {}
        }
    });
}

pub(super) fn failed_reference(
    id: &super::RefId,
    evidence: &(super::Mark, candidate::routes::Expected, Vec<&'static str>),
) {
    AUDIT.with_borrow_mut(|current| {
        if let Some(audit) = current {
            assert_eq!(id.offset, evidence.0.location.span.start);
            audit.failures.push((id.clone(), evidence.2.clone()));
        }
    });
}

pub(super) fn member_join(
    file: &super::File<'_>,
    node: super::NodeId,
    member: super::NodeId,
    key: Option<&[u8]>,
    ordinal: usize,
    len: usize,
) -> usize {
    let Some(key) = key else { return ordinal };
    cases::measure::ordinal(
        "eligible-FK-checked-ordinal",
        key,
        || file.node(member),
        member_ordinal(file, node, ordinal),
        len,
    )
}

pub(super) fn item_join(
    file: &super::File<'_>,
    id: &super::SiteId,
    items: &[super::Setting],
    key: &[u8],
    ordinal: usize,
) -> usize {
    use super::Setting;
    cases::measure::ordinal(
        "written-item-join",
        key,
        || {
            file.node(match &items[ordinal] {
                Setting::Spread { node, .. }
                | Setting::Flag { node, .. }
                | Setting::Named { node, .. } => *node,
            })
        },
        item_ordinal(id, ordinal, items.len()),
        items.len(),
    )
}

fn member_ordinal(file: &super::File<'_>, node: super::NodeId, ordinal: usize) -> usize {
    AUDIT.with_borrow_mut(|current| {
        if let Some(audit) = current
            && audit.intervene == Some("member")
            && file.site.path == "a.faro"
            && node.0 == 24
            && ordinal == 1
        {
            audit.hits += 1;
            return 2;
        }
        ordinal
    })
}

fn item_ordinal(site: &super::SiteId, ordinal: usize, len: usize) -> usize {
    AUDIT.with_borrow_mut(|current| {
        if let Some(audit) = current
            && audit.intervene == Some("item")
            && site.owner.name() == "order_id"
            && ordinal == 0
        {
            audit.hits += 1;
            return len;
        }
        ordinal
    })
}

const DIRECT: &str = "namespace A
pub type HoldKey = opaque
pub type OrderKey = opaque
pub datastore commerce_db: relational {
  schema inventory_holds { [pk] hold_id: HoldKey }
  pub schema orders {
    [pk] order_id: OrderKey
    hold_id: Fk<commerce_db.inventory_holds(hold_id)>
  }
}
";

fn attempt(source: &str, intervention: Option<&'static str>) -> (candidate::Analysis, IndexAudit) {
    let input = Snapshot::synthetic(&[Source {
        path: "a.faro".into(),
        text: source.into(),
    }])
    .unwrap();
    assert!(
        AUDIT
            .replace(Some(IndexAudit {
                intervene: intervention,
                ..IndexAudit::default()
            }))
            .is_none()
    );
    let result = candidate::analyze(input);
    (result, AUDIT.take().unwrap())
}

#[test]
fn direct() {
    use crate::catalog::manifest::sha256_hex;
    cases::measure::branch_checks(0);
    cases::measure::inspect_checks(0, 5);
    cases::measure::direct();
    cases::measure::fed_controls();
    cases::measure::table_names();
    let (a, audit) = attempt(DIRECT, None);
    assert_eq!(a.result.unwrap().graph.source.eligible.len(), 1);
    assert_eq!(audit.remap.len(), 39);
    assert_eq!(audit.stream.len(), 3214 + 39 * 8);
    assert_eq!(audit.releases, 39);
    assert_eq!(audit.moves, 39 * 6);
    assert!(audit.comparisons >= 38 && audit.compared >= audit.comparisons * 2);
    assert_eq!(
        sha256_hex(&audit.stream),
        "21318a1c11a6bd9c87091cd1290ec0f2e80dd2de01dbfb1cb5ad4cce24ab851a"
    );
    let bytes: Vec<_> = audit
        .remap
        .into_iter()
        .flat_map(|i| u64::try_from(i).unwrap().to_le_bytes())
        .collect();
    assert_eq!(
        sha256_hex(&bytes),
        "7a65645fb42be076abb8af5230a51bd53071a8c8a8634dfd3ff87ea151285d2b"
    );
    for checkpoint in ["member", "item"] {
        let (a, audit) = attempt(DIRECT, Some(checkpoint));
        assert_eq!(audit.hits, 1);
        assert!(matches!(
            a.result,
            Err(CheckFailure::Refused(Refusal::Index))
        ));
        assert_eq!(
            sha256_hex(&audit.stream),
            "21318a1c11a6bd9c87091cd1290ec0f2e80dd2de01dbfb1cb5ad4cce24ab851a"
        );
    }
    failed_joins();
    cases::measure::assigned(0);
}

/// A failed join leaves facts open. It must neither invent a privacy error nor
/// hide one which the other facts already prove.
fn failed_joins() {
    let run = |source: &str, intervention: Option<&'static str>| {
        let (a, audit) = attempt(source, intervention);
        assert_eq!(audit.hits, usize::from(intervention.is_some()));
        a.result
    };
    let refused = |source: &str, eligible: usize, intervention| {
        let model = run(source, None).unwrap();
        assert_eq!(model.graph.source.eligible.len(), eligible);
        assert!(matches!(
            run(source, Some(intervention)),
            Err(CheckFailure::Refused(Refusal::Index))
        ));
    };
    let reported = |source: &str, at: &str, intervention| {
        let [plain, failed] = [None, Some(intervention)].map(|intervention| {
            let d = run(source, intervention).unwrap_err().language();
            assert_eq!(d.stage, candidate::Stage::Binding);
            d.issues
        });
        assert_eq!(plain.len(), 1);
        assert_eq!(plain[0].code, "E_PRIVATE_IN_PUBLIC_SIGNATURE");
        let span = plain[0].primary.span;
        assert_eq!(&source[span.start..span.end], at);
        assert_eq!(format!("{plain:?}"), format!("{failed:?}"));
    };
    let own = "Fk<commerce_db.inventory_holds(hold_id)>";

    let sibling = |ty: &str| DIRECT.replace(own, &format!("{own}\n    other: {ty}"));
    refused(&sibling(own), 2, "member");
    reported(&sibling(&format!("{own}?")), "other", "member");
    let deferred = sibling(own).replace("other:", "[deferrable] other:");
    reported(&deferred, "other", "member");

    // The failed column still counts as a key, and an FK is never an opaque type.
    let moved = DIRECT
        .replace("[pk] order_id", "order_id")
        .replace("hold_id: Fk", "[pk] hold_id: Fk");
    let client = |source: &str, column: &str| {
        let fk = format!("ref_id: Fk<commerce_db.orders({column})>");
        let source = source.replace("pub schema", "internal schema");
        let body = source.strip_suffix("}\n").unwrap();
        format!("{body}  pub schema clients {{ [pk] id: OrderKey {fk} }}\n}}\n")
    };
    reported(&client(&moved, "order_id"), "ref_id", "member");
    let table = DIRECT
        .replace("[pk] order_id", "[unique] order_id")
        .replace(own, &format!("{own}\n    pk(hold_id)"));
    reported(&client(&table, "hold_id"), "ref_id", "member");
    // Only the FK whose own join failed is withheld.
    let two = moved.replace(
        own,
        &format!("{own}\n    [pk] third: OrderKey other: {own}"),
    );
    let [plain, failed] =
        [None, Some("member")].map(|i| run(&two, i).unwrap_err().language().issues);
    assert_eq!(plain.len(), 2);
    assert_eq!(format!("{:?}", &plain[1..]), format!("{failed:?}"));

    // The item intervention follows the name order_id. Free it for each site.
    let free = DIRECT.replace("order_id", "id");
    let target = free
        .replace("hold_id: HoldKey", "order_id: HoldKey")
        .replace("(hold_id)", "(order_id)");
    refused(&target, 1, "item");
    // A later flag of the same list still counts.
    let later = free.replace(
        "[pk] hold_id: HoldKey",
        "[unique, pk] order_id: HoldKey hold_id: HoldKey",
    );
    reported(&later, "hold_id", "item");
    // The type of the same column does not depend on its settings.
    let source = |ty: &str| {
        free.replace(
            &format!("hold_id: {own}"),
            &format!("[unique] order_id: {ty}"),
        )
    };
    refused(&source(own), 1, "item");
    reported(&source(&format!("{own}?")), "order_id", "item");
    let plain = DIRECT.replace("pub type OrderKey", "type OrderKey");
    reported(&plain, "order_id", "item");
    // A set can fail without a use, or below the key of the target.
    let set = free.replace("pub datastore", "attrs order_id = [pk]\npub datastore");
    refused(&set, 1, "item");
    refused(
        &set.replace("[pk] hold_id", "[...order_id] hold_id"),
        1,
        "item",
    );
    reported(&set.replace(own, &format!("{own}?")), "hold_id", "item");
}

#[test]
fn bounds() {
    use super::batch::{Batch, Handle, Slot};
    cases::measure::branch_checks(6);
    cases::measure::controls();
    let mut batch = Batch::default();
    batch.open();
    let mut slots = Vec::new();
    for key in [b"abc".as_slice(), b"a", b"abc", b"ab", b"b"] {
        slots.push(batch.submit(key.to_vec()));
    }
    batch.seal().unwrap();
    for (slot, expected) in slots.into_iter().zip([2, 0, 2, 1, 3]) {
        assert_eq!(batch.resolve(slot), Ok(Handle(expected)));
    }
    assert_eq!(batch.resolve(Slot(5)), Err(Refusal::Index));
    assert_eq!(batch.probe(b"abc".to_vec()), Ok(Some(Handle(2))));
    for key in [b"".as_slice(), b"aa", b"abd", b"z"] {
        assert_eq!(batch.probe(key.to_vec()), Ok(None));
    }
    let mut empty = Batch::default();
    empty.open();
    empty.seal().unwrap();
    assert_eq!(empty.probe(vec![1]), Ok(None));
    cases::measure::assigned(6);
}

fn diagnostic_codes(analysis: candidate::Analysis) -> Vec<&'static str> {
    analysis
        .result
        .err()
        .unwrap()
        .language()
        .issues
        .into_iter()
        .map(|issue| issue.code)
        .collect()
}

#[test]
fn routes() {
    cases::measure::branch_checks(1);
    let bad = DIRECT
        .replace("namespace A", "namespace A\nuse Missing::Broken")
        .replace("commerce_db.inventory_holds", "commerce_db.absent");
    let (a, audit) = attempt(&bad, None);
    assert_eq!(diagnostic_codes(a), ["E_UNRESOLVED_SYMBOL"; 2]);
    assert_eq!(audit.failures.len(), 2);
    assert_eq!(audit.failures[0].0.author.name(), "Broken");
    assert_eq!(audit.failures[1].0.author.name(), "hold_id");
    for (_, codes) in audit.failures {
        assert_eq!(codes, ["E_UNRESOLVED_SYMBOL"]);
    }
    let visible = DIRECT.replace("schema inventory_holds", "pub schema inventory_holds");
    assert!(
        attempt(&visible, None)
            .0
            .result
            .unwrap()
            .graph
            .source
            .eligible
            .is_empty()
    );
    cases::measure::assigned(1);
}

#[test]
fn flags() {
    cases::measure::branch_checks(2);
    cases::measure::inspect_checks(2, 3);
    let nested = DIRECT
        .replace(
            "pub datastore",
            "attrs key = [pk]\nattrs chain = [...key]\npub datastore",
        )
        .replace("[pk] hold_id", "[...chain] hold_id");
    let model = attempt(&nested, None).0.result.unwrap();
    let key = &model
        .graph
        .source
        .eligible
        .values()
        .next()
        .unwrap()
        .producer;
    assert!(matches!(key, super::Producer::Column(site,0) if site.owner.name()=="key"));
    let repeated = nested.replace("[...chain]", "[...chain, ...chain]");
    assert_eq!(
        diagnostic_codes(attempt(&repeated, None).0),
        ["E_DUPLICATE_ATTR"]
    );
    let cyclic = DIRECT
        .replace(
            "pub datastore",
            "attrs first = [...second]\nattrs second = [...first, deferrable]\npub datastore",
        )
        .replace("hold_id: Fk", "[...first] hold_id: Fk");
    assert_eq!(
        diagnostic_codes(attempt(&cyclic, None).0),
        ["E_PRIVATE_IN_PUBLIC_SIGNATURE"]
    );
    cases::measure::assigned(2);
}

#[test]
fn replay() {
    use crate::catalog::versions;
    cases::measure::branch_checks(3);
    cases::measure::fault_checks(3, 36);
    cases::measure::replay_controls();
    poisoned_spread();
    for terminal in [true, false] {
        let src = DIRECT
            .replace(
                "pub type HoldKey",
                &format!("[terminal: {terminal}] @std::bus::message Topic\npub type HoldKey"),
            )
            .replace("hold_id: Fk", "[...Topic::Pending] hold_id: Fk");
        let mut files = [
            Source {
                path: "a.faro".into(),
                text: src,
            },
            Source {
                path: "topic.faro".into(),
                text: "namespace Topic\npub attrs Pending = [deferrable]".into(),
            },
        ];
        for _ in 0..2 {
            let input = Snapshot::synthetic(&files).unwrap();
            let catalog = versions::validate(&input).unwrap();
            let source = candidate::binding::collect(&catalog).unwrap();
            assert_eq!(source.holds.len(), 1);
            let d = candidate::graph::preflight((catalog, source))
                .unwrap_err()
                .language();
            assert_eq!(d.stage, candidate::Stage::Preflight);
            let expected = if terminal {
                "E_PRIVATE_IN_PUBLIC_SIGNATURE"
            } else {
                "E_AMBIGUOUS_ROUTE"
            };
            assert_eq!(
                d.issues.into_iter().map(|i| i.code).collect::<Vec<_>>(),
                [expected]
            );
            files.reverse();
        }
    }
    cases::measure::assigned(3);
}

// Observe only the actual silent failure of a spread. The provisional
// alternatives and installed decision belong to this validation alone.
pub(in crate::candidate) fn blocked_spread(
    prior: &super::SourceGraph,
    replay: &super::SourceGraph,
    id: &super::RefId,
    site: &super::SiteId,
    ordinal: usize,
) {
    let Some(candidate::routes::Lookup::Deferred(routes)) =
        prior.references.get(id).map(|r| &r.lookup)
    else {
        return;
    };
    for route in routes {
        if route.conditional
            && let Some(generator) = route.target.parent()
            && matches!(replay.table.shapes.get(&generator), Some(None))
        {
            cases::measure::poisoned_spread(site, ordinal);
            AUDIT.with_borrow_mut(|current| {
                if let Some(audit) = current {
                    audit
                        .poisoned
                        .push((site.clone(), ordinal, id.clone(), generator));
                }
            });
            break;
        }
    }
}

fn poisoned_spread() {
    const APP: &str = r#"namespace App
use std::bus::message
relaxations {
  pub broker_durable: "Acknowledged publishes survive broker failover."
}
[terminal: 1, relaxed_by: [broker_durable]]
pub @message Topic
pub type HoldKey = opaque
pub datastore commerce_db: relational {
  schema holds_one { [...Topic::Pending] hold_id: HoldKey }
  pub schema orders {
    [pk] order_id: Uuid
    hold_id: Fk<commerce_db.holds_one(hold_id)>
  }
}
"#;
    for name in ["App", "Zed"] {
        let mut files = [
            Source {
                path: format!("{}.faro", name.to_lowercase()),
                text: APP.replace("App", name),
            },
            Source {
                path: "topic.faro".into(),
                text: "namespace Topic\npub attrs Pending = [pk]\n".into(),
            },
        ];
        for _ in 0..2 {
            for refresh in [false, true] {
                assert!(AUDIT.replace(Some(IndexAudit::default())).is_none());
                let mut analysis = candidate::analyze(Snapshot::synthetic(&files).unwrap());
                if refresh {
                    analysis = analysis.refresh(Snapshot::synthetic(&files)).unwrap();
                }
                let audit = AUDIT.take().unwrap();
                assert_eq!(diagnostic_codes(analysis), ["E_ATTR_TYPE"]);
                assert_eq!(audit.poisoned.len(), 1 + usize::from(refresh));
                for (site, ordinal, id, generator) in audit.poisoned {
                    assert_eq!(site.owner, id.author);
                    assert_eq!(
                        (id.author.name(), ordinal, generator.name()),
                        ("hold_id", 0, "Topic")
                    );
                    assert!(
                        audit
                            .failures
                            .iter()
                            .any(|(failed, codes)| failed == &id && codes.is_empty())
                    );
                }
            }
            files.reverse();
        }
    }
}

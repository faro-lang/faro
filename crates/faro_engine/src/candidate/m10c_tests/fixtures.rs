//! Authored 0.3 revisions. Reconstruct the historical authority once per root,
//! then replace its sources and version selectors entirely in memory.
use super::{Snapshot, Source, lexical_analyze, reconstruction::Fixture, records};
use crate::catalog::snapshot::Change;

pub(super) fn run(group: &str) {
    let root = Fixture::new("first-spec");
    let base = Snapshot::load(&root.0).unwrap();
    let manifest = &base.revision.manifest.as_ref().unwrap().text;
    let mut changes = vec![Change::Manifest(Some(
        manifest.replace("\"0.2\"", "\"0.3\""),
    ))];
    changes.extend(
        base.revision
            .files
            .keys()
            .map(|p| Change::Delete(format!(".faro/{p}"))),
    );
    for &(id, text, request) in cases(group) {
        let path = if text.contains("namespace App::Ledger") {
            "app/ledger.faro"
        } else if text.contains("namespace App::Z3Probe") {
            "app/z3probe.faro"
        } else {
            "a.faro"
        };
        let text = text
            .replace("@cols", &"c.M.n,".repeat(8191))
            .replace("@ones", &"1,".repeat(8191))
            .replace("@zeros", &"[0],".repeat(8191));
        changes.push(Change::Put(Source {
            path: format!(".faro/{path}"),
            text: text.clone(),
        }));
        let snapshot = base.with_changes(&changes).unwrap();
        changes.pop();
        assert_eq!(snapshot.revision.files.len(), 1);
        assert_eq!(snapshot.revision.files[path].text, text);
        let revision = snapshot.revision.digest.clone();
        let start = records::Activity::now();
        let analysis = if group == "paths"
            && (text.contains("when M.state")
                || text.contains("requires:M.state")
                || text.contains(".outcome"))
        {
            lexical_analyze(snapshot)
        } else {
            crate::candidate::analyze(snapshot)
        };
        records::observe(id, &text, request, &analysis, &revision, start);
    }
}

type Case = (&'static str, &'static str, &'static str);
fn cases(group: &str) -> &'static [Case] {
    match group {
        "coverage" => COVERAGE,
        "properties" => PROPERTIES,
        "bounds" => BOUNDS,
        "parity" => PARITY,
        "paths" => PATHS,
        "boundary" => BOUNDARY,
        _ => unreachable!(),
    }
}

const COVERAGE: &[Case] = &[
    (
        "coverage.escalation_direct",
        r"faro 0.3
namespace A
obligation Debt obligation Outstanding
component c {port run() port tick() port work() {returns {ok:void,logic_err:['Bad']}} [compensation] port clean() {returns {ok:void transforms [Debt] => Outstanding}}}
flow f for c.run {concurrency {max_actors:3} steps {x:c.work() catch {'Bad' => goto recover} return ok()} compensate {recover:c.clean() return ok()}}
",
        r#"{"focus":"All"}"#,
    ),
    (
        "coverage.escalation_ordinary",
        r"faro 0.3
namespace A
obligation Debt obligation Outstanding
component c {port run() port tick() port work() {returns {ok:void,logic_err:['Bad']}}  port clean() {returns {ok:void transforms [Debt] => Outstanding}}}
flow f for c.run {concurrency {max_actors:3} steps {x:c.work() catch {'Bad' => goto recover} return ok()} compensate {recover:c.clean() return ok()}}
",
        r#"{"focus":"All"}"#,
    ),
    (
        "coverage.escalation_no_transform",
        r"faro 0.3
namespace A
obligation Debt obligation Outstanding
component c {port run() port tick() port work() {returns {ok:void,logic_err:['Bad']}} [compensation] port clean() {returns {ok:void }}}
flow f for c.run {concurrency {max_actors:3} steps {x:c.work() catch {'Bad' => goto recover} return ok()} compensate {recover:c.clean() return ok()}}
",
        r#"{"focus":"All"}"#,
    ),
    (
        "coverage.escalation_indirect",
        r"faro 0.3
namespace A
obligation Debt obligation Outstanding
component c {port run() port tick() port work() {returns {ok:void,logic_err:['Bad']}} [compensation] port clean() {returns {ok:void transforms [Debt] => Outstanding}}}
flow f for c.run {concurrency {max_actors:3} steps {x:c.work() catch {'Bad' => goto jump} return ok()} compensate {jump:c.tick() goto recover recover:c.clean() return ok()}}
",
        r#"{"focus":"All"}"#,
    ),
    (
        "coverage.branch",
        r#"faro 0.3
namespace A
extern fn flag() -> Bool
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port split(){returns {ok:void,logic_err:['Other' when flag()]}} port take(x:Int(1..10)) port finish()}
[check:on_quiescence] invariant i {true} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.split() catch {'Other'=>goto t} s:c.take(0) return ok() t:c.finish() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "coverage.disjoint",
        r#"faro 0.3
namespace A
extern fn flag() -> Bool
relaxations { nc:"One actor turn completes without a crash." }
datastore db:relational {schema rows {[pk] id:Uuid status:Enum['Open','Done']} schema other {[pk] id:Uuid}} component c {port run(id:Uuid) port split(){returns {ok:void,logic_err:['Other' when flag()]}} port take(x:Int(1..10)) [writes:[db.other]] port finish(id:Uuid) [writes:[db.rows]] port unrelated(id:Uuid) [per:db.rows.id,stored_in:db.rows.status,states:['Open','Done'],initial:'Open'] machine M {'Open' -> 'Done' on unrelated}}
[check:always] invariant i {c.M.state == 'Open'} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.split() catch {'Other'=>goto t} s:c.take(0) return ok() t:c.finish(input.id) return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "coverage.unknown_alias",
        r#"faro 0.3
namespace A
extern fn flag() -> Bool
relaxations { nc:"One actor turn completes without a crash." }
datastore db:relational {schema rows {[pk] id:Uuid status:Enum['Open','Done']} schema other {[pk] id:Uuid}} component c {port run(id:Uuid) port split(){returns {ok:void,logic_err:['Other' when flag()]}} port take(x:Int(1..10)) [writes:[db.rows]] port finish(id:Uuid) [writes:[db.rows]] port unrelated(id:Uuid) [per:db.rows.id,stored_in:db.rows.status,states:['Open','Done'],initial:'Open'] machine M {'Open' -> 'Done' on finish}}
[check:always] invariant i {c.M.state == 'Open'} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.split() catch {'Other'=>goto t} s:c.take(0) return ok() t:c.finish(input.id) return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "coverage.precedence",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port take(x:Int(1..10)) port other(){returns {ok:Int(0..1)} ensures:result == 2} port good(){returns {ok:Bool} ensures:result == true} [idempotent_by:[key]] port push(key:Uuid)}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.take(0)}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "coverage.peer",
        r#"faro 0.3
namespace A
extern fn flag() -> Bool
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port other(){requires:flag() } port done()}
[check:on_quiescence] invariant i {true} [enforces:[i]] flow f for c.run {concurrency {max_actors:2,conflicts:[p],crash_model:none(relaxed_by:nc)} steps {s:c.tick()}}
flow p for c.other {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {x:c.done()}}
"#,
        r#"{"focus":"Claims(f)"}"#,
    ),
    (
        "coverage.repeated_gap",
        r#"faro 0.3
namespace A
extern fn flag() -> Bool
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick(){returns {ok:void,logic_err:['A' when flag(),'B' when flag()]}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() catch {'A'|'B'=>return ok()} return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
];

const PROPERTIES: &[Case] = &[
    (
        "properties.bounded",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 2}}}
[check:on_flow_exit] invariant i {bounded_counter(c.M.n,0..1)} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.bounded_composed",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 2}}}
[check:on_flow_exit] invariant i {c.M.n >= 0 && c.M.n <= 1} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.inactive",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O obligation P component c {port run() port tick(){returns {ok:void creates [P]}}}
[check:on_flow_exit] invariant i {no_active_obligations([O,P])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.inactive_composed",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O obligation P component c {port run() port tick(){returns {ok:void creates [P]}}}
[check:on_flow_exit] invariant i {!obligation.active(O) && !obligation.active(P)} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.states",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Done' on tick {n += 1}}}
[check:on_flow_exit] invariant i {require_states(c.M:'Open')} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.states_call",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port check_it(){requires:require_states(c.M:'Open')} [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Done' on tick {n += 1}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() s:c.check_it() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.states_composed",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Done' on tick {n += 1}}}
[check:on_flow_exit] invariant i {c.M.state == 'Open'} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.states_composed_call",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port check_it(){requires:c.M.state == 'Open'} [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Done' on tick {n += 1}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() s:c.check_it() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.open",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[['Open',0],['Done',*]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.done",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Done' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[['Open',0],['Done',*]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.list",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[[['Done','Open'],[0,1]]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.list_miss",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[[['Open','Done'],[0,2]]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.wildcard",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[[*,*]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.counter_only",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port disconnected() [states:['Open','Done'],initial:'Open'] machine A {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick} [states:['Open','Done'],initial:'Open'] machine B {counter n:Int(0..3) = 1 'Open' -> 'Open' on disconnected}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.B.n],rows:[[0]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.cross_machine",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port disconnected() [states:['Open','Done'],initial:'Open'] machine A {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick} [states:['Open','Done'],initial:'Open'] machine B {counter n:Int(0..3) = 1 'Open' -> 'Open' on disconnected}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.A.state,c.B.n],rows:[['Open',0]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.ordered",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port disconnected() [states:['Open','Done'],initial:'Open'] machine A {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick} [states:['Open','Done'],initial:'Open'] machine B {counter n:Int(0..3) = 1 'Open' -> 'Open' on disconnected}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.A.n,c.B.n],rows:[[0,1]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.reversed",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port disconnected() [states:['Open','Done'],initial:'Open'] machine A {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick} [states:['Open','Done'],initial:'Open'] machine B {counter n:Int(0..3) = 1 'Open' -> 'Open' on disconnected}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.B.n,c.A.n],rows:[[0,1]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.any_O",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
[allow_open_on_err:true] obligation O [allow_open_on_err:true] obligation P component c {port run(b:Bool){returns {ok:void,logic_err:['Exit']}} port open_it(){returns {ok:void creates [O]}} port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick}}
[check:on_quiescence] invariant i {conservation_table(cols:[c.M.state],rows:[['Done']],or_escalated:O)} [enforces:[i]] flow f for c.run {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.b {goto b} else {return logic_err('Exit')} b:c.open_it() return logic_err('Exit')}}
"#,
        r#"{"focus":"All","seed":[false,true]}"#,
    ),
    (
        "properties.any_P",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
[allow_open_on_err:true] obligation O [allow_open_on_err:true] obligation P component c {port run(b:Bool){returns {ok:void,logic_err:['Exit']}} port open_it(){returns {ok:void creates [P]}} port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick}}
[check:on_quiescence] invariant i {conservation_table(cols:[c.M.state],rows:[['Done']],or_escalated:O)} [enforces:[i]] flow f for c.run {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.b {goto b} else {return logic_err('Exit')} b:c.open_it() return logic_err('Exit')}}
"#,
        r#"{"focus":"All","seed":[false,true]}"#,
    ),
    (
        "properties.state_for_counter",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {bounded_counter(c.M.state,0..1)} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.inverted",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {bounded_counter(c.M.n,1..0)} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.third",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {bounded_counter(c.M.n,0..1,2)} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.nonpath",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {no_active_obligations([O,1])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.tag",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {require_states(c.M:'Unknown')} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.column",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.state,1],rows:[['Open',0],['Done',*]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.short",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[['Open']])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.long",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[['Open',0,1]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.bad_literal",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[['Open','Done']])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.empty_list",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[['Open',[]]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.wrong_kind",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[['Open',0],['Done',*]],or_escalated:c.M)} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.missing_obligation",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[['Open',0],['Done',*]],or_escalated:Missing)} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.last_cell",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[@colsc.M.n],rows:[[@ones0]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"Claims(i)"}"#,
    ),
    (
        "properties.last_row",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.n],rows:[@zeros[1]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"Claims(i)"}"#,
    ),
    (
        "properties.first_excess",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:on_flow_exit] invariant i {conservation_table(cols:[c.M.n],rows:[@zeros[0],[1]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"Claims(i)"}"#,
    ),
    (
        "properties.always_bounded_hook",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 2}}}
[check:always] invariant i {bounded_counter(c.M.n,0..1)} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_bounded_expr",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 2}}}
[check:always] invariant i {c.M.n >= 0 && c.M.n <= 1} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_states_hook",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Done' on tick {n += 1}}}
[check:always] invariant i {require_states(c.M:'Open')} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_states_expr",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Done' on tick {n += 1}}}
[check:always] invariant i {c.M.state == 'Open'} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_open_hook",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:always] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[['Open',0],['Done',*]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_open_expr",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:always] invariant i {(c.M.state == 'Open' && c.M.n == 0) || c.M.state == 'Done'} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_done_hook",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Done' on tick {n += 1}}}
[check:always] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[['Open',0],['Done',*]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_done_expr",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Done' on tick {n += 1}}}
[check:always] invariant i {(c.M.state == 'Open' && c.M.n == 0) || c.M.state == 'Done'} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_list_hook",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:always] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[[['Done','Open'],[0,1]]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_list_expr",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:always] invariant i {(c.M.state == 'Done' || c.M.state == 'Open') && (c.M.n == 0 || c.M.n == 1)} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_wildcard_hook",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:always] invariant i {conservation_table(cols:[c.M.state,c.M.n],rows:[[*,*]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_wildcard_expr",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick {n += 1}}}
[check:always] invariant i {true} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_inactive_hook",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O obligation P component c {port run() port tick(){returns {ok:void creates [P]}}}
[check:always] invariant i {no_active_obligations([O,P])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_inactive_expr",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
obligation O obligation P component c {port run() port tick(){returns {ok:void creates [P]}}}
[check:always] invariant i {!obligation.active(O) && !obligation.active(P)} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_ordered_hook",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port disconnected() [states:['Open','Done'],initial:'Open'] machine A {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick} [states:['Open','Done'],initial:'Open'] machine B {counter n:Int(0..3) = 1 'Open' -> 'Open' on disconnected}}
[check:always] invariant i {conservation_table(cols:[c.A.n,c.B.n],rows:[[0,1]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_ordered_expr",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port disconnected() [states:['Open','Done'],initial:'Open'] machine A {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick} [states:['Open','Done'],initial:'Open'] machine B {counter n:Int(0..3) = 1 'Open' -> 'Open' on disconnected}}
[check:always] invariant i {c.A.n == 0 && c.B.n == 1} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_reversed_hook",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port disconnected() [states:['Open','Done'],initial:'Open'] machine A {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick} [states:['Open','Done'],initial:'Open'] machine B {counter n:Int(0..3) = 1 'Open' -> 'Open' on disconnected}}
[check:always] invariant i {conservation_table(cols:[c.B.n,c.A.n],rows:[[0,1]])} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_reversed_expr",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port disconnected() [states:['Open','Done'],initial:'Open'] machine A {counter n:Int(0..3) = 0 'Open' -> 'Open' on tick} [states:['Open','Done'],initial:'Open'] machine B {counter n:Int(0..3) = 1 'Open' -> 'Open' on disconnected}}
[check:always] invariant i {c.B.n == 0 && c.A.n == 1} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "properties.always_any_O_hook",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
[allow_open_on_err:true] obligation O [allow_open_on_err:true] obligation P component c {port run(b:Bool){returns {ok:void,logic_err:['Exit']}} port tick() port open_it(){returns {ok:void creates [O]}} [states:['Open','Done'],initial:'Open'] machine M {'Open' -> 'Done' on open_it}}
[check:always] invariant i {conservation_table(cols:[c.M.state],rows:[['Open']],or_escalated:O)} [enforces:[i]] flow f for c.run {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.b {goto b} else {return logic_err('Exit')} b:c.open_it() return logic_err('Exit')}}
"#,
        r#"{"focus":"All","seed":[false,true]}"#,
    ),
    (
        "properties.always_any_O_expr",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
[allow_open_on_err:true] obligation O [allow_open_on_err:true] obligation P component c {port run(b:Bool){returns {ok:void,logic_err:['Exit']}} port tick() port open_it(){returns {ok:void creates [O]}} [states:['Open','Done'],initial:'Open'] machine M {'Open' -> 'Done' on open_it}}
[check:always] invariant i {c.M.state == 'Open' || obligation.any_active(O)} [enforces:[i]] flow f for c.run {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.b {goto b} else {return logic_err('Exit')} b:c.open_it() return logic_err('Exit')}}
"#,
        r#"{"focus":"All","seed":[false,true]}"#,
    ),
    (
        "properties.always_any_P_hook",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
[allow_open_on_err:true] obligation O [allow_open_on_err:true] obligation P component c {port run(b:Bool){returns {ok:void,logic_err:['Exit']}} port tick() port open_it(){returns {ok:void creates [P]}} [states:['Open','Done'],initial:'Open'] machine M {'Open' -> 'Done' on open_it}}
[check:always] invariant i {conservation_table(cols:[c.M.state],rows:[['Open']],or_escalated:O)} [enforces:[i]] flow f for c.run {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.b {goto b} else {return logic_err('Exit')} b:c.open_it() return logic_err('Exit')}}
"#,
        r#"{"focus":"All","seed":[false,true]}"#,
    ),
    (
        "properties.always_any_P_expr",
        r#"faro 0.3
namespace A
use std::props::{bounded_counter,no_active_obligations,require_states,conservation_table}
relaxations { nc:"One actor turn completes without a crash." }
[allow_open_on_err:true] obligation O [allow_open_on_err:true] obligation P component c {port run(b:Bool){returns {ok:void,logic_err:['Exit']}} port tick() port open_it(){returns {ok:void creates [P]}} [states:['Open','Done'],initial:'Open'] machine M {'Open' -> 'Done' on open_it}}
[check:always] invariant i {c.M.state == 'Open' || obligation.any_active(O)} [enforces:[i]] flow f for c.run {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.b {goto b} else {return logic_err('Exit')} b:c.open_it() return logic_err('Exit')}}
"#,
        r#"{"focus":"All","seed":[false,true]}"#,
    ),
];

const BOUNDS_STATES_2: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick()}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}
"#;

const BOUNDS_ROOTS_1_0_0: &str = r#"faro 0.3
namespace A
relaxations { nc:"No crash." } component c {port run() port other() port tick()}
flow E for c.run {concurrency {max_actors:2,conflicts:[P],crash_model:none(relaxed_by:nc)} steps {e:c.tick()}}
flow P for c.other {concurrency {max_actors:2,conflicts:[E],crash_model:none(relaxed_by:nc)} steps {p:c.tick()}}
"#;

const BOUNDS_ROOTS_1_1_0: &str = r#"faro 0.3
namespace A
relaxations { nc:"No crash." } component c {port run() port other() port tick()}
flow P for c.other {concurrency {max_actors:2,conflicts:[E],crash_model:none(relaxed_by:nc)} steps {p:c.tick()}}
flow E for c.run {concurrency {max_actors:2,conflicts:[P],crash_model:none(relaxed_by:nc)} steps {e:c.tick()}}
"#;

const BOUNDS_OBSERVERS_FOCUS: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port other() [states:['S0','S1','S2','S3','S4','S5','S6','S7','S8','S9','S10','S11','S12','S13','S14','S15','S16','S17','S18','S19','S20','S21','S22','S23','S24','S25','S26','S27','S28','S29','S30','S31'],initial:'S0'] machine L {'S0' -> 'S0' on other}}
invariant i {true} invariant wide {c.L.state == 'S0'} [enforces:[i,wide]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#;

const BOUNDS_CROSSED_0: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(x:Int(0..1),b:Bool) port take(y:Int(1..1)) port tick()}
flow f for c.run {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.b {goto s} else {return ok()} s:c.take(input.x) return ok()}}
"#;

const BOUNDS: &[Case] = &[
    (
        "bounds.delta_127",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() machine M {counter n:Int(-128..127) = 0 'On' -> 'On' on tick {n += 127}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "bounds.delta_128",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() machine M {counter n:Int(-128..127) = 0 'On' -> 'On' on tick {n += 128}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "bounds.delta_-128",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() machine M {counter n:Int(-128..127) = 0 'On' -> 'On' on tick {n -= 128}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "bounds.delta_-129",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() machine M {counter n:Int(-128..127) = 0 'On' -> 'On' on tick {n -= 129}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "bounds.max_attempts_255",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick(){returns {ok:void,env_err:['Busy']}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() retry(on:['Busy'],max_attempts:255) catch {'Busy'=>return ok()} return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "bounds.max_attempts_256",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick(){returns {ok:void,env_err:['Busy']}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() retry(on:['Busy'],max_attempts:256) catch {'Busy'=>return ok()} return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "bounds.states_2",
        BOUNDS_STATES_2,
        r#"{"focus":"All","max_states":2}"#,
    ),
    (
        "bounds.states_3",
        BOUNDS_STATES_2,
        r#"{"focus":"All","max_states":3}"#,
    ),
    (
        "bounds.roots_1_0_0",
        BOUNDS_ROOTS_1_0_0,
        r#"{"focus":"Claims(E)","max_states":1,"duplicate_initial":false}"#,
    ),
    (
        "bounds.roots_2_0_0",
        BOUNDS_ROOTS_1_0_0,
        r#"{"focus":"Claims(E)","max_states":2,"duplicate_initial":false}"#,
    ),
    (
        "bounds.roots_8_0_0",
        BOUNDS_ROOTS_1_0_0,
        r#"{"focus":"Claims(E)","max_states":8,"duplicate_initial":false}"#,
    ),
    (
        "bounds.roots_1_0_1",
        BOUNDS_ROOTS_1_0_0,
        r#"{"focus":"Claims(E)","max_states":1,"duplicate_initial":true}"#,
    ),
    (
        "bounds.roots_2_0_1",
        BOUNDS_ROOTS_1_0_0,
        r#"{"focus":"Claims(E)","max_states":2,"duplicate_initial":true}"#,
    ),
    (
        "bounds.roots_8_0_1",
        BOUNDS_ROOTS_1_0_0,
        r#"{"focus":"Claims(E)","max_states":8,"duplicate_initial":true}"#,
    ),
    (
        "bounds.roots_1_1_0",
        BOUNDS_ROOTS_1_1_0,
        r#"{"focus":"Claims(E)","max_states":1,"duplicate_initial":false}"#,
    ),
    (
        "bounds.roots_2_1_0",
        BOUNDS_ROOTS_1_1_0,
        r#"{"focus":"Claims(E)","max_states":2,"duplicate_initial":false}"#,
    ),
    (
        "bounds.roots_8_1_0",
        BOUNDS_ROOTS_1_1_0,
        r#"{"focus":"Claims(E)","max_states":8,"duplicate_initial":false}"#,
    ),
    (
        "bounds.roots_1_1_1",
        BOUNDS_ROOTS_1_1_0,
        r#"{"focus":"Claims(E)","max_states":1,"duplicate_initial":true}"#,
    ),
    (
        "bounds.roots_2_1_1",
        BOUNDS_ROOTS_1_1_0,
        r#"{"focus":"Claims(E)","max_states":2,"duplicate_initial":true}"#,
    ),
    (
        "bounds.roots_8_1_1",
        BOUNDS_ROOTS_1_1_0,
        r#"{"focus":"Claims(E)","max_states":8,"duplicate_initial":true}"#,
    ),
    (
        "bounds.observers_focus",
        BOUNDS_OBSERVERS_FOCUS,
        r#"{"focus":"Claims(i)"}"#,
    ),
    (
        "bounds.observers_all",
        BOUNDS_OBSERVERS_FOCUS,
        r#"{"focus":"All"}"#,
    ),
    (
        "bounds.crossed_0",
        BOUNDS_CROSSED_0,
        r#"{"harness":"checked_state_identity","x":[0,1],"b":[[true,false],[false,true]],"insert":[["s","done"],["done","s"],["s","done"]]}"#,
    ),
    (
        "bounds.crossed_1",
        BOUNDS_CROSSED_0,
        r#"{"harness":"checked_state_identity","x":[0,1],"b":[[true,false],[false,true]],"insert":[["done","s"],["s","done"],["done","s"]]}"#,
    ),
    (
        "bounds.retry_loop",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick(){returns {ok:void,env_err:['Busy']}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() retry(on:['Busy'],max_attempts:2) catch {'Busy'=>return ok()} goto s}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "bounds.hit_before_cap",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(b:Bool) port tick() port take(x:Int(1..10))}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.b {goto s} else {goto t} s:c.take(0) return ok() t:c.tick() return ok()}}
"#,
        r#"{"focus":"All","max_states":3}"#,
    ),
];

const PARITY: &[Case] = &[
    (
        "parity.least",
        r"faro 0.3

namespace App::Z3Probe

pub component math {
  [pure]
  pub port parity(x: Int(0..10)) {
    returns {
      ok: { a: Int(0..10), b: Int(0..10) },
    }
    ensures: result.a + result.b == input.x && result.a - result.b == 1
  }
}
",
        r#"{"focus":"All"}"#,
    ),
    (
        "parity.unique",
        r"faro 0.3

namespace App::Z3Probe

pub component math {
  [pure]
  pub port parity(x: Int(3..3)) {
    returns {
      ok: { a: Int(0..10), b: Int(0..10) },
    }
    ensures: result.a + result.b == input.x && result.a - result.b == 1
  }
}
",
        r#"{"focus":"All"}"#,
    ),
    (
        "parity.empty_tuple",
        r"faro 0.3
namespace A
component c {port run(){returns {ok:Int(0..1)} ensures:result == 2}}
",
        r#"{"focus":"All"}"#,
    ),
    (
        "parity.empty_domain",
        r"faro 0.3
namespace A
component c {port run(){requires:false returns {ok:Int(0..1)} ensures:result == 2}}
",
        r#"{"focus":"All"}"#,
    ),
    (
        "parity.disabled",
        r"faro 0.3
namespace A
component c {port run(){returns {ok:Int(0..1) when false} ensures:result == 2}}
",
        r#"{"focus":"All"}"#,
    ),
    (
        "parity.legal_error",
        r"faro 0.3
namespace A
component c {port run(){returns {ok:Int(0..1) when false,logic_err:['Bad' when true]} ensures:result == 2}}
",
        r#"{"focus":"All"}"#,
    ),
    (
        "parity.disabled_error",
        r"faro 0.3
namespace A
component c {port run(){returns {ok:Int(0..1) when false,logic_err:['Bad' when false]} ensures:result == 2}}
",
        r#"{"focus":"All"}"#,
    ),
    (
        "parity.environment",
        r"faro 0.3
namespace A
component c {port run(){returns {ok:Int(0..1),env_err:['Busy']} ensures:result == 2}}
",
        r#"{"focus":"All"}"#,
    ),
    (
        "parity.nominal",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
datastore db:relational {schema orders {[pk] id:Uuid} schema users {[pk] id:Uuid}} component c {port run(x:Id<db.orders>) port take(y:Id<db.users>)}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.take(input.x)}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "parity.null",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
datastore db:relational {schema orders {[pk] id:Uuid} schema users {[pk] id:Uuid}} component c {port run(x:Id<db.users>?) port take(y:Id<db.users>)}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.take(input.x)}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "parity.missing",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
datastore db:relational {schema orders {[pk] id:Uuid} schema users {[pk] id:Uuid}} component c {port run(x:Id<db.users>) port take(y:Id<db.users>)}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.take()}}
"#,
        r#"{"focus":"All"}"#,
    ),
];

const PATHS_OVERLAP: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(x:Int(0..10),y:Int(0..10)) port tick() port take(v:Int(1..10))}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.x + input.y == 1 {goto s} else {return ok()} s:c.take(input.x) return ok()}}
"#;

const PATHS_STATE_NO_CALLER: &str = r"faro 0.3
namespace A
component c {port run() port tick() port finish() machine M {'Open' -> 'Done' on finish} port test(){returns {ok:Bool when M.state == 'Open'} ensures:result == true}}
";

const PATHS_STATE_OPEN: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port finish() machine M {'Open' -> 'Done' on finish} port test(){returns {ok:Bool when M.state == 'Open'} ensures:result == true}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() s:let b=c.test() return ok()}}
"#;

const PATHS_STATE_DONE: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port finish() machine M {'Open' -> 'Done' on finish} port test(){returns {ok:Bool when M.state == 'Open'} ensures:result == true}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.finish() s:let b=c.test() return ok()}}
"#;

const PATHS_STATE_LEGAL: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port finish() machine M {'Open' -> 'Done' on finish} port test(){returns {ok:Bool when M.state == 'Open',logic_err:['Closed' when M.state == 'Done']} ensures:result == true}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.finish() s:let b=c.test() catch {'Closed'=>return ok()} return ok()}}
"#;

const PATHS_STATE_REQUIRES: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port finish() machine M {'Open' -> 'Done' on finish} port test(){requires:M.state == 'Open' returns {ok:Bool when M.state == 'Open'} ensures:result == true}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.finish() s:let b=c.test() return ok()}}
"#;

const PATHS: &[Case] = &[
    (
        "paths.bad",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(x:Int(0..10)) port tick() port take(y:Int(1..10))}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.x >= 0 {goto s} else {return ok()} s:c.take(input.x) return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.safe",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(x:Int(0..10)) port tick() port take(y:Int(1..10))}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.x >= 1 {goto s} else {return ok()} s:c.take(input.x) return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.else",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(x:Int(0..10)) port tick() port take(y:Int(1..10))}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.x == 0 {return ok()} else {goto s} s:c.take(input.x) return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.ordered",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(x:Int(0..10)) port tick() port take(y:Int(1..10))}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.x == 0 {return ok()} else if input.x >= 0 {goto s} else {return ok()} s:c.take(input.x) return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.unreachable",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(x:Int(0..10)) port tick() port take(y:Int(1..10))}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.x > 10 {goto s} else {return ok()} s:c.take(input.x) return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.overlap",
        PATHS_OVERLAP,
        r#"{"focus":"All","feasibility":"overlap"}"#,
    ),
    (
        "paths.unanswered",
        PATHS_OVERLAP,
        r#"{"focus":"All","feasibility":"unanswered"}"#,
    ),
    (
        "paths.late_return",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(){returns {ok:Int(1..10)}} port first(){returns {ok:Bool}} port tick()}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:let b=c.first() if b {return ok(1)} else {goto t} t:c.tick() return ok(0)}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.history_skipped",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port try_it(){returns {ok:void when false,logic_err:['Bad']}} port take(x:Int(1..10))}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() goto b p:c.try_it() catch {'Bad'=>goto b} b:c.tick() if p.outcome == 'Bad' {goto s} else {return ok()} s:c.take(0)}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.history_known",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port try_it(){returns {ok:void when false,logic_err:['Bad']}} port take(x:Int(1..10))}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() goto p p:c.try_it() catch {'Bad'=>goto b} b:c.tick() if p.outcome == 'Bad' {goto s} else {return ok()} s:c.take(0)}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.present_none",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port opt(){returns {ok:Bool?} ensures:is_none(result)} port take(x:Int(1..10))}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:let x=c.opt() if is_none(x) {goto s} else {return ok()} s:c.take(0)}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.stale_failed",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port produce(){returns {ok:Int(1..1) when M.state == 'Open',logic_err:['Lost' when M.state == 'Done']}} machine M {'Open' -> 'Done' on advance} port advance()}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() goto p p:let x=c.produce() catch {'Lost'=>goto t} b:c.advance() goto a t:c.tick() if x > 0 {return ok()} else {return ok()}}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.stale_skipped",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port tick() port produce(){returns {ok:Int(1..1) when M.state == 'Open',logic_err:['Lost' when M.state == 'Done']}} machine M {'Open' -> 'Done' on advance} port advance()}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if c.M.state == 'Open' {goto p} else {goto t} p:let x=c.produce() catch {'Lost'=>goto t} b:c.advance() goto a t:c.tick() if x > 0 {return ok()} else {return ok()}}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.retry_exhaustion",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(){returns {ok:Int(1..10)}} port tick(){returns {ok:void,env_err:['Busy']}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() retry(on:['Busy'],max_attempts:2) catch {'Busy'=>return ok(0)} return ok(1)}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.transaction",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
datastore db:relational {schema rows {[pk] id:Uuid}} component c {port run(){returns {ok:Int(1..10)}} [reads:[db.rows]] port read_it(){returns {ok:Int(1..1)}} [reads:[db.rows]] port next_one(){returns {ok:void,env_err:['Busy']}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:let v=c.read_it() b:c.next_one()} catch {'Busy'=>return ok(0)} return ok(1)}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.state_no_caller",
        PATHS_STATE_NO_CALLER,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.state_no_caller_port",
        PATHS_STATE_NO_CALLER,
        r#"{"focus":"Claims(c.test)"}"#,
    ),
    ("paths.state_open", PATHS_STATE_OPEN, r#"{"focus":"All"}"#),
    (
        "paths.state_open_port",
        PATHS_STATE_OPEN,
        r#"{"focus":"Claims(c.test)"}"#,
    ),
    ("paths.state_done", PATHS_STATE_DONE, r#"{"focus":"All"}"#),
    (
        "paths.state_done_port",
        PATHS_STATE_DONE,
        r#"{"focus":"Claims(c.test)"}"#,
    ),
    ("paths.state_legal", PATHS_STATE_LEGAL, r#"{"focus":"All"}"#),
    (
        "paths.state_legal_port",
        PATHS_STATE_LEGAL,
        r#"{"focus":"Claims(c.test)"}"#,
    ),
    (
        "paths.state_requires",
        PATHS_STATE_REQUIRES,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.state_requires_port",
        PATHS_STATE_REQUIRES,
        r#"{"focus":"Claims(c.test)"}"#,
    ),
    (
        "paths.write_env",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
datastore db:relational {schema rows {[pk] id:Uuid}} component c {port run() [writes:[db.rows]] port write_it(){returns {ok:Bool when false,env_err:['Busy']} ensures:result == true}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:let b=c.write_it() catch {'Busy'=>return ok()} return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "paths.write_logic",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
datastore db:relational {schema rows {[pk] id:Uuid}} component c {port run() [writes:[db.rows]] port write_it(){returns {ok:Bool when false,logic_err:['Closed' when true],env_err:['Busy']} ensures:result == true}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:let b=c.write_it() catch {'Closed'=>return ok() 'Busy'=>return ok()} return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
];

const BOUNDARY_CALL_ALL: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port take(x:Int(1..10))}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.take(0) return ok()}}
"#;

const BOUNDARY_BOOL_FALSE_ALL: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(){returns {ok:Bool} ensures: result == true} port tick()}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok(false)}}
"#;

const BOUNDARY_BOOL_EXTERNAL_ALL: &str = r#"faro 0.3
namespace A
extern fn valid(v:Bool) -> Bool
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(){returns {ok:Bool} ensures: valid(v:result)} port tick()}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok(true)}}
"#;

const BOUNDARY_RETURN_ALL: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() {returns {ok:Int(1..10)}} port tick()}
invariant i {true} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok(0)}}
"#;

const BOUNDARY_EMPTY_CATALOG: &str = r"faro 0.3
namespace A
component c {port tick()} invariant idle {true}
";

const BOUNDARY_MIXED_REFERENCE: &str = r#"namespace App::Ledger

relaxations {
  r: "The ledger supplies serializable transactions for the opted-in client."
}

[isolation: serializable(relaxed_by: r)]
datastore db: relational {
  [writable_by_components: [store]]
  schema rows {
    [pk] id: Uuid
    status: Enum['Open', 'Done']
  }
}

component store {
  [stored_in: db.rows.status, states: ['Open', 'Done']]
  machine Status {
    inspect_status: ['Open', 'Done'] -> self on read_row
    finish_status: ['Open', 'Done'] -> 'Done' on finish
  }

  [reads: [db.rows]]
  port read_row()

  [writes: [db.rows]]
  port finish()
}

[deps: [store]]
component service {
  port strict() {
    returns {
      ok: void
      env_err: ['SerializationConflict']
    }
  }
  port ordinary()
}

flow strict_flow for service.strict {
  concurrency {
    max_actors:3, crash_model:none(relaxed_by:r), conflicts: [ordinary_flow],
    relaxed_by: [r],
  }
  steps {
    change: transaction(db) {
      read: store.read_row()
      write: store.finish()
    }
      catch { 'SerializationConflict' => rethrow }
      return ok()
  }
}

flow ordinary_flow for service.ordinary {
  concurrency {
    max_actors:3, crash_model:none(relaxed_by:r), conflicts: [strict_flow],
    without_relaxations: [r],
  }
  steps {
    change: transaction(db) {
      read: store.read_row()
      write: store.finish()
    }
      return ok()
  }
}
"#;

const BOUNDARY: &[Case] = &[
    ("boundary.call_all", BOUNDARY_CALL_ALL, r#"{"focus":"All"}"#),
    (
        "boundary.call_flow",
        BOUNDARY_CALL_ALL,
        r#"{"focus":"Claims(f)"}"#,
    ),
    (
        "boundary.call_singleton",
        BOUNDARY_CALL_ALL,
        r#"{"focus":"private(f,s)"}"#,
    ),
    (
        "boundary.step_target_reference",
        BOUNDARY_CALL_ALL,
        r#"{"capability":"Reference","focus":"Targets(f.s)","scope":"Full","max_states":100000}"#,
    ),
    (
        "boundary.step_claim_reference",
        BOUNDARY_CALL_ALL,
        r#"{"capability":"Reference","focus":"Claims(f.s)","scope":"Full","max_states":100000}"#,
    ),
    (
        "boundary.denied_reference",
        BOUNDARY_CALL_ALL,
        r#"{"capability":"Reference","focus":"Claims(f)","scope":"Public","max_states":100000}"#,
    ),
    (
        "boundary.precedence_reference",
        BOUNDARY_CALL_ALL,
        r#"{"capability":"Reference","focus":"Claims(f.s)","scope":"Full","max_states":0}"#,
    ),
    (
        "boundary.zero_reference",
        BOUNDARY_CALL_ALL,
        r#"{"capability":"Reference","focus":"All","scope":"Full","max_states":0}"#,
    ),
    (
        "boundary.step_target_operational",
        BOUNDARY_CALL_ALL,
        r#"{"capability":"Operational","focus":"Targets(f.s)","scope":"Full","max_states":100000}"#,
    ),
    (
        "boundary.step_claim_operational",
        BOUNDARY_CALL_ALL,
        r#"{"capability":"Operational","focus":"Claims(f.s)","scope":"Full","max_states":100000}"#,
    ),
    (
        "boundary.denied_operational",
        BOUNDARY_CALL_ALL,
        r#"{"capability":"Operational","focus":"Claims(f)","scope":"Public","max_states":100000}"#,
    ),
    (
        "boundary.precedence_operational",
        BOUNDARY_CALL_ALL,
        r#"{"capability":"Operational","focus":"Claims(f.s)","scope":"Full","max_states":0}"#,
    ),
    (
        "boundary.zero_operational",
        BOUNDARY_CALL_ALL,
        r#"{"capability":"Operational","focus":"All","scope":"Full","max_states":0}"#,
    ),
    (
        "boundary.bool_false_all",
        BOUNDARY_BOOL_FALSE_ALL,
        r#"{"focus":"All"}"#,
    ),
    (
        "boundary.bool_false_flow",
        BOUNDARY_BOOL_FALSE_ALL,
        r#"{"focus":"Claims(f)"}"#,
    ),
    (
        "boundary.bool_false_port",
        BOUNDARY_BOOL_FALSE_ALL,
        r#"{"focus":"Claims(c.run)"}"#,
    ),
    (
        "boundary.bool_true_all",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(){returns {ok:Bool} ensures: result == true} port tick()}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok(true)}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "boundary.bool_external_all",
        BOUNDARY_BOOL_EXTERNAL_ALL,
        r#"{"focus":"All"}"#,
    ),
    (
        "boundary.bool_external_flow",
        BOUNDARY_BOOL_EXTERNAL_ALL,
        r#"{"focus":"Claims(f)"}"#,
    ),
    (
        "boundary.logic_false",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(){returns {ok:void,logic_err:['Bad' when false]}} port tick()}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return logic_err('Bad')}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "boundary.logic_true",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(){returns {ok:void,logic_err:['Bad' when true]}} port tick()}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return logic_err('Bad')}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "boundary.rethrow_false",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(){returns {ok:void,logic_err:['Bad' when false]}} port tick(){returns {ok:void when false,logic_err:['Bad']}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() catch {'Bad'=>rethrow} return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "boundary.rethrow_true",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run(){returns {ok:void,logic_err:['Bad' when true]}} port tick(){returns {ok:void when false,logic_err:['Bad']}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() catch {'Bad'=>rethrow} return ok()}}
"#,
        r#"{"focus":"All"}"#,
    ),
    (
        "boundary.return_all",
        BOUNDARY_RETURN_ALL,
        r#"{"focus":"All"}"#,
    ),
    (
        "boundary.return_flow",
        BOUNDARY_RETURN_ALL,
        r#"{"focus":"Claims(f)"}"#,
    ),
    (
        "boundary.return_invariant",
        BOUNDARY_RETURN_ALL,
        r#"{"focus":"Claims(i)"}"#,
    ),
    (
        "boundary.call_invariant",
        r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
component c {port run() port take(x:Int(1..10))}
invariant i {true} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.take(0) return ok()}}
"#,
        r#"{"focus":"Claims(i)"}"#,
    ),
    (
        "boundary.empty_catalog",
        BOUNDARY_EMPTY_CATALOG,
        r#"{"focus":"All"}"#,
    ),
    (
        "boundary.empty_focus",
        BOUNDARY_EMPTY_CATALOG,
        r#"{"focus":"Targets(c.tick)"}"#,
    ),
    (
        "boundary.guarantee",
        r"faro 0.3
namespace A
component c {[idempotent_by:[id]] port tick(id:Uuid)}
",
        r#"{"focus":"All"}"#,
    ),
    (
        "boundary.mixed_reference",
        BOUNDARY_MIXED_REFERENCE,
        r#"{"focus":"All","order":["Reference","Operational"]}"#,
    ),
    (
        "boundary.mixed_operational",
        BOUNDARY_MIXED_REFERENCE,
        r#"{"focus":"All","order":["Operational","Reference"]}"#,
    ),
];

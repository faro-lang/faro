//! Fresh managed 0.3 revisions. Only source and request bytes live here.
use super::super::m10_tests::fixtures::Fixture;
use crate::{
    catalog::snapshot::{Change, Snapshot, Source},
    json::parse_json,
};

type Case = (&'static str, &'static str, &'static str);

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
    let reset = changes.len();
    for &(id, source, request) in cases(group) {
        let input = parse_json(source).unwrap();
        let files = input.as_object().unwrap();
        changes.truncate(reset);
        changes.extend(files.iter().map(|(path, text)| {
            Change::Put(Source {
                path: format!(".faro/{path}"),
                text: text.as_str().unwrap().to_owned(),
            })
        }));
        let snapshot = base.with_changes(&changes).unwrap();
        assert_eq!(snapshot.revision.files.len(), files.len());
        for (path, text) in files {
            assert_eq!(snapshot.revision.files[path].text, text.as_str().unwrap());
        }
        super::records::observe(id, source, request, snapshot);
    }
}

fn cases(group: &str) -> &'static [Case] {
    match group {
        "actors" => ACTORS,
        "bounds" => BOUNDS,
        "commit" => COMMIT,
        "controls" => CONTROLS,
        "directions" => DIRECTIONS,
        "events" => EVENTS,
        "isolation" => ISOLATION,
        "waits" => WAITS,
        _ => unreachable!(),
    }
}

const ACTORS: &[Case] = &[
    (
        "actors.bad_exclusion",
        SOURCE_0,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "actors.bad_spread",
        SOURCE_1,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "actors.bare",
        SOURCE_2,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "actors.calls_inactive",
        SOURCE_3,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "actors.calls_veto",
        SOURCE_4,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "actors.cold",
        SOURCE_5,
        r#"{"capability":"Actors","discovery":"cold","focus":"All","kind":"proof"}"#,
    ),
    (
        "actors.empty",
        SOURCE_6,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "actors.exclude",
        SOURCE_7,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "actors.explicit",
        SOURCE_8,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "actors.fair",
        SOURCE_9,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "actors.inherit",
        SOURCE_10,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "actors.local",
        SOURCE_11,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "actors.private",
        SOURCE_12,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "actors.refreshed",
        SOURCE_5,
        r#"{"capability":"Actors","discovery":"refreshed","focus":"All","kind":"proof"}"#,
    ),
    (
        "actors.reverse",
        SOURCE_5,
        r#"{"capability":"Actors","discovery":"reverse","focus":"All","kind":"proof"}"#,
    ),
    (
        "actors.target_veto",
        SOURCE_13,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "actors.unfair",
        SOURCE_14,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "actors.unicode",
        SOURCE_15,
        r#"{"capability":"Actors","discovery":"unicode","focus":"All","kind":"proof"}"#,
    ),
    (
        "actors.union",
        SOURCE_16,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
];

const BOUNDS: &[Case] = &[
    (
        "bounds.commit_fanout",
        SOURCE_17,
        r#"{"capability":"Actors","focus":"All","kind":"limit","local":2,"order":["write_one","write_two"],"origins":2052,"route":"tail","sequence":[["crash",1],["ok",1],["commit_dispositions",4104]]}"#,
    ),
    (
        "bounds.depth_exact",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"depth","focus":"All","kind":"limit","requested":255,"sequence":[["depth",255]]}"#,
    ),
    (
        "bounds.depth_over",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"depth","focus":"All","kind":"limit","requested":256,"sequence":[["depth",256]]}"#,
    ),
    (
        "bounds.entry_exact",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"entry","focus":"All","kind":"limit","requested":1000000,"sequence":[["descriptor",1],["preflight_rejection",1],["seed",2],["typed",999995],["channel",1]]}"#,
    ),
    (
        "bounds.entry_over",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"entry","focus":"All","kind":"limit","requested":1000001,"sequence":[["descriptor",1],["preflight_rejection",1],["seed",2],["typed",999995],["channel",1],["timer",1]]}"#,
    ),
    (
        "bounds.formula_nodes_exact",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"formula_nodes","focus":"All","kind":"limit","requested":16384,"sequence":[["formula_nodes",16384]]}"#,
    ),
    (
        "bounds.formula_nodes_over",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"formula_nodes","focus":"All","kind":"limit","requested":16385,"sequence":[["formula_nodes",16385]]}"#,
    ),
    (
        "bounds.good",
        SOURCE_19,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.high",
        SOURCE_20,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.key_attempt",
        SOURCE_21,
        r#"{"actor":0,"capability":"Actors","coordinate":"attempt","difference":"attempt","flow":"debit_flow","focus":"All","kind":"key","left":1,"pc":"s","right":2}"#,
    ),
    (
        "bounds.key_bindings",
        SOURCE_22,
        r#"{"actor":0,"capability":"Actors","coordinate":"locals.b","difference":"bindings","flow":"f","focus":"All","kind":"key","left":false,"pc":"q","right":true}"#,
    ),
    (
        "bounds.key_cursor",
        SOURCE_23,
        r#"{"actor":0,"capability":"Actors","coordinate":"acquire.next","difference":"cursor","flow":"f","focus":"All","kind":"key","left":0,"pc":"a","right":1}"#,
    ),
    (
        "bounds.key_depth",
        SOURCE_24,
        r#"{"actor":0,"capability":"Actors","coordinate":"gate.scope_depth","difference":"depth","flow":"f","focus":"All","kind":"key","left":1,"pc":"b","right":2}"#,
    ),
    (
        "bounds.key_equivalent",
        SOURCE_5,
        r#"{"actor":0,"capability":"Actors","coordinate":"trace.parent","difference":"equivalent","flow":"strict_flow","focus":"All","kind":"key","left":0,"pc":"write","right":1}"#,
    ),
    (
        "bounds.key_history",
        SOURCE_21,
        r#"{"actor":0,"capability":"Actors","coordinate":"history.psp.applied","difference":"history","flow":"debit_flow","focus":"All","kind":"key","left":false,"pc":"s","right":true}"#,
    ),
    (
        "bounds.key_obligation",
        SOURCE_25,
        r#"{"actor":0,"capability":"Actors","coordinate":"O.active","difference":"obligation","flow":"f","focus":"All","kind":"key","left":false,"pc":"x","right":true}"#,
    ),
    (
        "bounds.key_origin",
        SOURCE_26,
        r#"{"actor":0,"capability":"Actors","coordinate":"writers","difference":"origin","flow":"submit_flow","focus":"All","kind":"key","left":[["first","write_one","rows_one","Busy",["app/ledger.faro",1173,58,13,1190,58,30],["app/ledger.faro",777,32,16,783,32,22]]],"pc":"tail","right":[["first","write_one","rows_one","Busy",["app/ledger.faro",1173,58,13,1190,58,30],["app/ledger.faro",777,32,16,783,32,22]],["second","write_two","rows_two","Busy",["app/ledger.faro",1318,61,14,1335,61,31],["app/ledger.faro",887,39,16,893,39,22]],["second","write_two","rows_two","Other",["app/ledger.faro",1318,61,14,1335,61,31],["app/ledger.faro",894,39,23,901,39,30]]]}"#,
    ),
    (
        "bounds.key_participant",
        SOURCE_27,
        r#"{"actor":0,"capability":"Actors","coordinate":"participants[1]","difference":"participant","flow":"f","focus":"All","kind":"key","left":"f","pc":"a","right":"g"}"#,
    ),
    (
        "bounds.key_prior",
        SOURCE_28,
        r#"{"actor":0,"capability":"Actors","coordinate":"prior.a","difference":"prior","flow":"f","focus":"All","kind":"key","left":"ok","pc":"b","right":"Busy","validation_mode":"lexical"}"#,
    ),
    (
        "bounds.key_snapshot",
        SOURCE_5,
        r#"{"actor":0,"capability":"Actors","coordinate":"snapshot.Status[0]","difference":"snapshot","flow":"strict_flow","focus":"All","kind":"key","left":"Open","pc":"write","right":"Done"}"#,
    ),
    (
        "bounds.key_source",
        SOURCE_29,
        r#"{"actor":0,"capability":"Actors","coordinate":"inbox.events_spawned","difference":"source","flow":"process_order","focus":"All","kind":"key","left":0,"pc":"inspect","right":1}"#,
    ),
    (
        "bounds.key_write",
        SOURCE_30,
        r#"{"actor":0,"capability":"Actors","coordinate":"staged.Y[0]","difference":"write","flow":"f","focus":"All","kind":"key","left":"Open","pc":"b","right":"Done"}"#,
    ),
    (
        "bounds.late_family",
        SOURCE_31,
        r#"{"capability":"Actors","focus":"All","kind":"proof","private":["Safety(f)","Escalation(f)","Call(f.a)"]}"#,
    ),
    (
        "bounds.live_slots_exact",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"live_slots","focus":"All","kind":"limit","requested":4096,"sequence":[["world",4089],["key",1],["cursor",1],["origins",2],["staged",1],["snapshot",2]]}"#,
    ),
    (
        "bounds.live_slots_over",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"live_slots","focus":"All","kind":"limit","requested":4097,"sequence":[["world",4089],["key",1],["cursor",1],["origins",2],["staged",1],["snapshot",3]]}"#,
    ),
    (
        "bounds.low",
        SOURCE_32,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.max_states_exact",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"max_states","focus":"All","kind":"limit","requested":2,"sequence":[["visited",1],["queued",1]]}"#,
    ),
    (
        "bounds.max_states_over",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"max_states","focus":"All","kind":"limit","requested":3,"sequence":[["visited",1],["queued",1],["queued",1]]}"#,
    ),
    (
        "bounds.no_claims",
        SOURCE_33,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.operation_exact",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"operation","focus":"All","kind":"limit","requested":4096,"sequence":[["acquire",1],["crash",1],["channel",4093],["commit_rollback",1]]}"#,
    ),
    (
        "bounds.operation_over",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"operation","focus":"All","kind":"limit","requested":4097,"sequence":[["acquire",1],["crash",1],["channel",4093],["commit_rollback",1],["commit_apply",1]]}"#,
    ),
    (
        "bounds.overflow_actors",
        SOURCE_34,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.overflow_instances",
        SOURCE_35,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.queries_exact",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"queries","focus":"All","kind":"limit","requested":65536,"sequence":[["queries",65536]]}"#,
    ),
    (
        "bounds.queries_over",
        SOURCE_18,
        r#"{"capability":"Actors","dimension":"queries","focus":"All","kind":"limit","requested":65537,"sequence":[["queries",65537]]}"#,
    ),
    (
        "bounds.simultaneous",
        SOURCE_36,
        r#"{"capability":"Actors","entry":1000000,"focus":"All","kind":"limit","local":4096,"sequence":[["entry",1000000],["local",4096],["acquire",1]]}"#,
    ),
    (
        "bounds.solver",
        SOURCE_37,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.timer_fanout",
        SOURCE_36,
        r#"{"capability":"Actors","focus":"All","kind":"limit","local":4095,"sequence":[["disabled",4095],["slot0",1],["slot1",1]],"slots":2}"#,
    ),
    (
        "bounds.totality_enabled",
        SOURCE_38,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.totality_excluded",
        SOURCE_39,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.totality_unsettled",
        SOURCE_40,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.unrepresentable",
        SOURCE_41,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.vacuity",
        SOURCE_42,
        r#"{"capability":"Actors","check_vacuity":true,"focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.work_crash",
        SOURCE_43,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.work_lock",
        SOURCE_44,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.work_pair",
        SOURCE_45,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.work_plain",
        SOURCE_46,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.work_timer",
        SOURCE_47,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
];

const COMMIT: &[Case] = &[
    (
        "commit.absent",
        SOURCE_48,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.absent_initial",
        SOURCE_49,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.bad_absent",
        SOURCE_50,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "commit.bad_initial",
        SOURCE_51,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "commit.bad_transition",
        SOURCE_52,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "commit.bare_kv",
        SOURCE_53,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "commit.bare_relational",
        SOURCE_54,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "commit.both",
        SOURCE_55,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.bypass",
        SOURCE_26,
        r#"{"capability":"Actors","focus":"All","kind":"proof","select":{"b":false}}"#,
    ),
    (
        "commit.extra_seed",
        SOURCE_56,
        r#"{"capability":"Actors","focus":"All","kind":"proof","states":["Done","Open","Done"]}"#,
    ),
    (
        "commit.failed_binding",
        SOURCE_57,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.failed_exit",
        SOURCE_58,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.forward",
        SOURCE_56,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.goto_inner",
        SOURCE_59,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.goto_outer",
        SOURCE_60,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.inferred",
        SOURCE_61,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.initial",
        SOURCE_62,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.inner_rethrow",
        SOURCE_63,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.instances_1",
        SOURCE_64,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.instances_170141183460469231731687303715884105727",
        SOURCE_65,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.instances_2",
        SOURCE_66,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.instances_3",
        SOURCE_67,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.kv_active",
        SOURCE_68,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.kv_block",
        SOURCE_69,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.kv_default",
        SOURCE_70,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.kv_isolation",
        SOURCE_71,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "commit.kv_veto",
        SOURCE_72,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.missing_column",
        SOURCE_73,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "commit.missing_per",
        SOURCE_74,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "commit.modifier",
        SOURCE_75,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.multi_store",
        SOURCE_76,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.negative",
        SOURCE_77,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "commit.nested",
        SOURCE_78,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.obligations_63",
        SOURCE_79,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.obligations_64",
        SOURCE_80,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.origins",
        SOURCE_81,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.pattern",
        SOURCE_82,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "commit.preserve_obligation",
        SOURCE_83,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.relational_active",
        SOURCE_84,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.relational_default",
        SOURCE_85,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.relational_veto",
        SOURCE_86,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.reversed",
        SOURCE_87,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.rollback_global",
        SOURCE_88,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.rollback_per",
        SOURCE_89,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.rollback_stored",
        SOURCE_90,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.states_31",
        SOURCE_91,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.states_32",
        SOURCE_92,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "commit.through",
        SOURCE_26,
        r#"{"capability":"Actors","focus":"All","kind":"proof","select":{"b":true}}"#,
    ),
    (
        "commit.zero",
        SOURCE_93,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
];

const CONTROLS: &[Case] = &[
    (
        "controls.bad_key",
        SOURCE_94,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.bad_local",
        SOURCE_95,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.bad_missing",
        SOURCE_96,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.bad_resource",
        SOURCE_97,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.debit_inline_active_clock_ok_sensitivity",
        SOURCE_98,
        r#"{"baseline":"controls.debit_inline_active_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_inline_active_clock_ok_what_if",
        SOURCE_98,
        r#"{"baseline":"controls.debit_inline_active_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_inline_active_debit_once_baseline",
        SOURCE_98,
        r#"{"baseline":"controls.debit_inline_active_debit_once_baseline","capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_active_debit_once_empty",
        SOURCE_98,
        r#"{"baseline":"controls.debit_inline_active_debit_once_baseline","capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_active_debit_once_rerun",
        SOURCE_98,
        r#"{"baseline":"controls.debit_inline_active_debit_once_baseline","capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_active_debit_once_sensitivity",
        SOURCE_98,
        r#"{"baseline":"controls.debit_inline_active_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_inline_active_debit_once_what_if",
        SOURCE_98,
        r#"{"baseline":"controls.debit_inline_active_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_inline_flow_clock_ok_sensitivity",
        SOURCE_99,
        r#"{"baseline":"controls.debit_inline_flow_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_inline_flow_clock_ok_what_if",
        SOURCE_99,
        r#"{"baseline":"controls.debit_inline_flow_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_inline_flow_debit_once_baseline",
        SOURCE_99,
        r#"{"baseline":"controls.debit_inline_flow_debit_once_baseline","capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_flow_debit_once_empty",
        SOURCE_99,
        r#"{"baseline":"controls.debit_inline_flow_debit_once_baseline","capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_flow_debit_once_rerun",
        SOURCE_99,
        r#"{"baseline":"controls.debit_inline_flow_debit_once_baseline","capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_flow_debit_once_sensitivity",
        SOURCE_99,
        r#"{"baseline":"controls.debit_inline_flow_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_inline_flow_debit_once_what_if",
        SOURCE_99,
        r#"{"baseline":"controls.debit_inline_flow_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_inline_inactive_clock_ok_sensitivity",
        SOURCE_100,
        r#"{"baseline":"controls.debit_inline_inactive_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_inline_inactive_clock_ok_what_if",
        SOURCE_100,
        r#"{"baseline":"controls.debit_inline_inactive_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_inline_inactive_debit_once_baseline",
        SOURCE_100,
        r#"{"baseline":"controls.debit_inline_inactive_debit_once_baseline","capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_inactive_debit_once_empty",
        SOURCE_100,
        r#"{"baseline":"controls.debit_inline_inactive_debit_once_baseline","capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_inactive_debit_once_rerun",
        SOURCE_100,
        r#"{"baseline":"controls.debit_inline_inactive_debit_once_baseline","capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_inactive_debit_once_sensitivity",
        SOURCE_100,
        r#"{"baseline":"controls.debit_inline_inactive_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_inline_inactive_debit_once_what_if",
        SOURCE_100,
        r#"{"baseline":"controls.debit_inline_inactive_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_inline_port_clock_ok_sensitivity",
        SOURCE_101,
        r#"{"baseline":"controls.debit_inline_port_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_inline_port_clock_ok_what_if",
        SOURCE_101,
        r#"{"baseline":"controls.debit_inline_port_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_inline_port_debit_once_baseline",
        SOURCE_101,
        r#"{"baseline":"controls.debit_inline_port_debit_once_baseline","capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_port_debit_once_empty",
        SOURCE_101,
        r#"{"baseline":"controls.debit_inline_port_debit_once_baseline","capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_port_debit_once_rerun",
        SOURCE_101,
        r#"{"baseline":"controls.debit_inline_port_debit_once_baseline","capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_port_debit_once_sensitivity",
        SOURCE_101,
        r#"{"baseline":"controls.debit_inline_port_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_inline_port_debit_once_what_if",
        SOURCE_101,
        r#"{"baseline":"controls.debit_inline_port_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_inline_ungated_clock_ok_sensitivity",
        SOURCE_102,
        r#"{"baseline":"controls.debit_inline_ungated_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_inline_ungated_clock_ok_what_if",
        SOURCE_102,
        r#"{"baseline":"controls.debit_inline_ungated_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_inline_ungated_debit_once_baseline",
        SOURCE_102,
        r#"{"baseline":"controls.debit_inline_ungated_debit_once_baseline","capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_ungated_debit_once_empty",
        SOURCE_102,
        r#"{"baseline":"controls.debit_inline_ungated_debit_once_baseline","capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_ungated_debit_once_rerun",
        SOURCE_102,
        r#"{"baseline":"controls.debit_inline_ungated_debit_once_baseline","capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_ungated_debit_once_sensitivity",
        SOURCE_102,
        r#"{"baseline":"controls.debit_inline_ungated_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_inline_ungated_debit_once_what_if",
        SOURCE_102,
        r#"{"baseline":"controls.debit_inline_ungated_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_inline_unrelated_clock_ok_sensitivity",
        SOURCE_103,
        r#"{"baseline":"controls.debit_inline_unrelated_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_inline_unrelated_clock_ok_what_if",
        SOURCE_103,
        r#"{"baseline":"controls.debit_inline_unrelated_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_inline_unrelated_debit_once_baseline",
        SOURCE_103,
        r#"{"baseline":"controls.debit_inline_unrelated_debit_once_baseline","capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_unrelated_debit_once_empty",
        SOURCE_103,
        r#"{"baseline":"controls.debit_inline_unrelated_debit_once_baseline","capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_unrelated_debit_once_rerun",
        SOURCE_103,
        r#"{"baseline":"controls.debit_inline_unrelated_debit_once_baseline","capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_inline_unrelated_debit_once_sensitivity",
        SOURCE_103,
        r#"{"baseline":"controls.debit_inline_unrelated_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_inline_unrelated_debit_once_what_if",
        SOURCE_103,
        r#"{"baseline":"controls.debit_inline_unrelated_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_spread_active_clock_ok_sensitivity",
        SOURCE_21,
        r#"{"baseline":"controls.debit_spread_active_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_spread_active_clock_ok_what_if",
        SOURCE_21,
        r#"{"baseline":"controls.debit_spread_active_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_spread_active_debit_once_baseline",
        SOURCE_21,
        r#"{"baseline":"controls.debit_spread_active_debit_once_baseline","capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_active_debit_once_empty",
        SOURCE_21,
        r#"{"baseline":"controls.debit_spread_active_debit_once_baseline","capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_active_debit_once_rerun",
        SOURCE_21,
        r#"{"baseline":"controls.debit_spread_active_debit_once_baseline","capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_active_debit_once_sensitivity",
        SOURCE_21,
        r#"{"baseline":"controls.debit_spread_active_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_spread_active_debit_once_what_if",
        SOURCE_21,
        r#"{"baseline":"controls.debit_spread_active_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_spread_flow_clock_ok_sensitivity",
        SOURCE_104,
        r#"{"baseline":"controls.debit_spread_flow_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_spread_flow_clock_ok_what_if",
        SOURCE_104,
        r#"{"baseline":"controls.debit_spread_flow_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_spread_flow_debit_once_baseline",
        SOURCE_104,
        r#"{"baseline":"controls.debit_spread_flow_debit_once_baseline","capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_flow_debit_once_empty",
        SOURCE_104,
        r#"{"baseline":"controls.debit_spread_flow_debit_once_baseline","capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_flow_debit_once_rerun",
        SOURCE_104,
        r#"{"baseline":"controls.debit_spread_flow_debit_once_baseline","capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_flow_debit_once_sensitivity",
        SOURCE_104,
        r#"{"baseline":"controls.debit_spread_flow_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_spread_flow_debit_once_what_if",
        SOURCE_104,
        r#"{"baseline":"controls.debit_spread_flow_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_spread_inactive_clock_ok_sensitivity",
        SOURCE_105,
        r#"{"baseline":"controls.debit_spread_inactive_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_spread_inactive_clock_ok_what_if",
        SOURCE_105,
        r#"{"baseline":"controls.debit_spread_inactive_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_spread_inactive_debit_once_baseline",
        SOURCE_105,
        r#"{"baseline":"controls.debit_spread_inactive_debit_once_baseline","capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_inactive_debit_once_empty",
        SOURCE_105,
        r#"{"baseline":"controls.debit_spread_inactive_debit_once_baseline","capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_inactive_debit_once_rerun",
        SOURCE_105,
        r#"{"baseline":"controls.debit_spread_inactive_debit_once_baseline","capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_inactive_debit_once_sensitivity",
        SOURCE_105,
        r#"{"baseline":"controls.debit_spread_inactive_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_spread_inactive_debit_once_what_if",
        SOURCE_105,
        r#"{"baseline":"controls.debit_spread_inactive_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_spread_port_clock_ok_sensitivity",
        SOURCE_106,
        r#"{"baseline":"controls.debit_spread_port_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_spread_port_clock_ok_what_if",
        SOURCE_106,
        r#"{"baseline":"controls.debit_spread_port_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_spread_port_debit_once_baseline",
        SOURCE_106,
        r#"{"baseline":"controls.debit_spread_port_debit_once_baseline","capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_port_debit_once_empty",
        SOURCE_106,
        r#"{"baseline":"controls.debit_spread_port_debit_once_baseline","capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_port_debit_once_rerun",
        SOURCE_106,
        r#"{"baseline":"controls.debit_spread_port_debit_once_baseline","capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_port_debit_once_sensitivity",
        SOURCE_106,
        r#"{"baseline":"controls.debit_spread_port_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_spread_port_debit_once_what_if",
        SOURCE_106,
        r#"{"baseline":"controls.debit_spread_port_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_spread_ungated_clock_ok_sensitivity",
        SOURCE_107,
        r#"{"baseline":"controls.debit_spread_ungated_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_spread_ungated_clock_ok_what_if",
        SOURCE_107,
        r#"{"baseline":"controls.debit_spread_ungated_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_spread_ungated_debit_once_baseline",
        SOURCE_107,
        r#"{"baseline":"controls.debit_spread_ungated_debit_once_baseline","capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_ungated_debit_once_empty",
        SOURCE_107,
        r#"{"baseline":"controls.debit_spread_ungated_debit_once_baseline","capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_ungated_debit_once_rerun",
        SOURCE_107,
        r#"{"baseline":"controls.debit_spread_ungated_debit_once_baseline","capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_ungated_debit_once_sensitivity",
        SOURCE_107,
        r#"{"baseline":"controls.debit_spread_ungated_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_spread_ungated_debit_once_what_if",
        SOURCE_107,
        r#"{"baseline":"controls.debit_spread_ungated_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_spread_unrelated_clock_ok_sensitivity",
        SOURCE_108,
        r#"{"baseline":"controls.debit_spread_unrelated_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_spread_unrelated_clock_ok_what_if",
        SOURCE_108,
        r#"{"baseline":"controls.debit_spread_unrelated_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["clock_ok"]}"#,
    ),
    (
        "controls.debit_spread_unrelated_debit_once_baseline",
        SOURCE_108,
        r#"{"baseline":"controls.debit_spread_unrelated_debit_once_baseline","capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_unrelated_debit_once_empty",
        SOURCE_108,
        r#"{"baseline":"controls.debit_spread_unrelated_debit_once_baseline","capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_unrelated_debit_once_rerun",
        SOURCE_108,
        r#"{"baseline":"controls.debit_spread_unrelated_debit_once_baseline","capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.debit_spread_unrelated_debit_once_sensitivity",
        SOURCE_108,
        r#"{"baseline":"controls.debit_spread_unrelated_debit_once_baseline","capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.debit_spread_unrelated_debit_once_what_if",
        SOURCE_108,
        r#"{"baseline":"controls.debit_spread_unrelated_debit_once_baseline","capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["debit_once"]}"#,
    ),
    (
        "controls.dispatch_actors_baseline",
        SOURCE_29,
        r#"{"capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.dispatch_actors_empty",
        SOURCE_29,
        r#"{"capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.dispatch_actors_rerun",
        SOURCE_29,
        r#"{"capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.dispatch_actors_sensitivity",
        SOURCE_29,
        r#"{"capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["broker_durable"]}"#,
    ),
    (
        "controls.dispatch_actors_what_if",
        SOURCE_29,
        r#"{"capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["broker_durable"]}"#,
    ),
    (
        "controls.dispatch_reference_baseline",
        SOURCE_29,
        r#"{"capability":"Reference","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.dispatch_reference_empty",
        SOURCE_29,
        r#"{"capability":"Reference","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.dispatch_reference_rerun",
        SOURCE_29,
        r#"{"capability":"Reference","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.dispatch_reference_sensitivity",
        SOURCE_29,
        r#"{"capability":"Reference","comparison":"sensitivity","focus":"All","kind":"proof","lift":["broker_durable"]}"#,
    ),
    (
        "controls.dispatch_reference_what_if",
        SOURCE_29,
        r#"{"capability":"Reference","comparison":"what_if","focus":"All","kind":"proof","lift":["broker_durable"]}"#,
    ),
    (
        "controls.equality",
        SOURCE_21,
        r#"{"capability":"Actors","focus":"All","kind":"history"}"#,
    ),
    (
        "controls.hook_expiry",
        SOURCE_109,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.hook_signature",
        SOURCE_110,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.inner",
        SOURCE_111,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.lock_direct_0",
        SOURCE_112,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.lock_direct_1",
        SOURCE_113,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.lock_direct_16",
        SOURCE_114,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.lock_direct_17",
        SOURCE_115,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.lock_direct_255",
        SOURCE_116,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.lock_direct_256",
        SOURCE_117,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.lock_direct_omit",
        SOURCE_118,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.lock_spread_0",
        SOURCE_119,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.lock_spread_1",
        SOURCE_120,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.lock_spread_16",
        SOURCE_121,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.lock_spread_17",
        SOURCE_122,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.lock_spread_255",
        SOURCE_123,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.lock_spread_256",
        SOURCE_124,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.lock_spread_default",
        SOURCE_125,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_baseline",
        SOURCE_126,
        r#"{"capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.message_direct_0",
        SOURCE_127,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_direct_1",
        SOURCE_128,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_direct_16",
        SOURCE_129,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_direct_17",
        SOURCE_130,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_direct_255",
        SOURCE_131,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_direct_256",
        SOURCE_132,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_direct_omit",
        SOURCE_133,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_empty",
        SOURCE_126,
        r#"{"capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.message_rerun",
        SOURCE_126,
        r#"{"capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "controls.message_sensitivity",
        SOURCE_126,
        r#"{"capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["broker_durable"]}"#,
    ),
    (
        "controls.message_spread_0",
        SOURCE_134,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_spread_1",
        SOURCE_135,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_spread_16",
        SOURCE_136,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_spread_17",
        SOURCE_137,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_spread_255",
        SOURCE_138,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_spread_256",
        SOURCE_139,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_spread_default",
        SOURCE_140,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.message_what_if",
        SOURCE_126,
        r#"{"capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["broker_durable"]}"#,
    ),
    (
        "controls.mixed",
        SOURCE_141,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.no_signature",
        SOURCE_142,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.none_valid",
        SOURCE_143,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.notify_inline",
        SOURCE_144,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.notify_spread",
        SOURCE_145,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.recurring_1_actors",
        SOURCE_146,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.recurring_1_reference",
        SOURCE_146,
        r#"{"capability":"Reference","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.recurring_2_actors",
        SOURCE_147,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.recurring_2_reference",
        SOURCE_147,
        r#"{"capability":"Reference","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.redirect",
        SOURCE_148,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.route_absent",
        SOURCE_149,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.route_active",
        SOURCE_150,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.route_spread",
        SOURCE_151,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.route_veto",
        SOURCE_152,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.source_fifo",
        SOURCE_153,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.stale_expiry",
        SOURCE_154,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.step_direct_0",
        SOURCE_155,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.step_direct_1",
        SOURCE_156,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.step_direct_16",
        SOURCE_157,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.step_direct_17",
        SOURCE_158,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.step_direct_255",
        SOURCE_159,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.step_direct_256",
        SOURCE_160,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.step_direct_omit",
        SOURCE_161,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "controls.step_spread_0",
        SOURCE_162,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.step_spread_1",
        SOURCE_163,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.step_spread_16",
        SOURCE_164,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.step_spread_17",
        SOURCE_165,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.step_spread_255",
        SOURCE_166,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.step_spread_256",
        SOURCE_167,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.step_spread_default",
        SOURCE_168,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.terminal",
        SOURCE_169,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.terminal_valid",
        SOURCE_170,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_direct_0",
        SOURCE_171,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_direct_1",
        SOURCE_172,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_direct_16",
        SOURCE_173,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_direct_17",
        SOURCE_174,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_direct_255",
        SOURCE_175,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_direct_256",
        SOURCE_176,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_direct_omit",
        SOURCE_177,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_spread_0",
        SOURCE_178,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_spread_1",
        SOURCE_179,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_spread_16",
        SOURCE_180,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_spread_17",
        SOURCE_181,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_spread_255",
        SOURCE_182,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_spread_256",
        SOURCE_183,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.transaction_spread_default",
        SOURCE_184,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "controls.unordered",
        SOURCE_185,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
];

const DIRECTIONS: &[Case] = &[
    (
        "directions.absent",
        SOURCE_18,
        r#"{"capability":"Actors","focus":"missing","kind":"request","max_states":0,"scope":"Full"}"#,
    ),
    (
        "directions.both",
        SOURCE_18,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "directions.crossed_0",
        SOURCE_186,
        r#"{"additional_seeds":[[{"b":false,"x":0},{"b":true,"x":1}]],"capability":"Actors","focus":"All","kind":"proof","seed":[{"b":true,"x":0},{"b":false,"x":1}]}"#,
    ),
    (
        "directions.crossed_1",
        SOURCE_186,
        r#"{"additional_seeds":[[{"b":true,"x":0},{"b":false,"x":1}]],"capability":"Actors","focus":"All","kind":"proof","seed":[{"b":false,"x":0},{"b":true,"x":1}]}"#,
    ),
    (
        "directions.denied",
        SOURCE_18,
        r#"{"capability":"Actors","focus":"f","kind":"request","max_states":0,"scope":"Public"}"#,
    ),
    (
        "directions.early_cap",
        SOURCE_18,
        r#"{"capability":"Actors","focus":"f","kind":"proof","max_states":1}"#,
    ),
    (
        "directions.focus_f",
        SOURCE_18,
        r#"{"capability":"Actors","focus":"f","kind":"proof"}"#,
    ),
    (
        "directions.focus_g",
        SOURCE_18,
        r#"{"capability":"Actors","focus":"g","kind":"proof"}"#,
    ),
    (
        "directions.ineligible",
        SOURCE_187,
        r#"{"capability":"Actors","focus":"f","kind":"proof"}"#,
    ),
    (
        "directions.missing_per",
        SOURCE_188,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "directions.one_way",
        SOURCE_189,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "directions.per",
        SOURCE_190,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "directions.removed",
        SOURCE_191,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "directions.singleton",
        SOURCE_192,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "directions.source_peer",
        SOURCE_193,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "directions.source_two",
        SOURCE_194,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "directions.step",
        SOURCE_18,
        r#"{"capability":"Actors","focus":"f.a","kind":"request","max_states":100000,"scope":"Full"}"#,
    ),
    (
        "directions.unreachable",
        SOURCE_195,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "directions.unresolved",
        SOURCE_196,
        r#"{"capability":"Actors","focus":"f","kind":"proof"}"#,
    ),
    (
        "directions.width_1",
        SOURCE_197,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "directions.width_170141183460469231731687303715884105727",
        SOURCE_198,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "directions.width_2",
        SOURCE_199,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "directions.width_3",
        SOURCE_200,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "directions.width_zero",
        SOURCE_201,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "directions.zero",
        SOURCE_18,
        r#"{"capability":"Actors","focus":"f","kind":"request","max_states":0,"scope":"Full"}"#,
    ),
];

const EVENTS: &[Case] = &[
    (
        "events.common_baseline",
        SOURCE_202,
        r#"{"capability":"Actors","comparison":"baseline","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "events.common_empty",
        SOURCE_202,
        r#"{"capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "events.common_rerun",
        SOURCE_202,
        r#"{"capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "events.common_sensitivity",
        SOURCE_202,
        r#"{"capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["r"]}"#,
    ),
    (
        "events.common_what_if",
        SOURCE_202,
        r#"{"capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["r"]}"#,
    ),
    (
        "events.descriptive",
        SOURCE_203,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "events.disjoint_f",
        SOURCE_27,
        r#"{"capability":"Actors","focus":"f","kind":"proof"}"#,
    ),
    (
        "events.disjoint_g",
        SOURCE_27,
        r#"{"capability":"Actors","focus":"g","kind":"proof"}"#,
    ),
    (
        "events.empty",
        SOURCE_202,
        r#"{"capability":"Actors","change":"empty_set","family":["f","g"],"focus":"All","kind":"joint","participants":[]}"#,
    ),
    (
        "events.enforced",
        SOURCE_25,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "events.exit_env",
        SOURCE_204,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "events.exit_logic",
        SOURCE_205,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "events.exit_ok",
        SOURCE_206,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "events.guard_alone",
        SOURCE_207,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "events.guard_sibling",
        SOURCE_208,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "events.none_f",
        SOURCE_209,
        r#"{"capability":"Actors","focus":"f","kind":"proof"}"#,
    ),
    (
        "events.none_g",
        SOURCE_209,
        r#"{"capability":"Actors","focus":"g","kind":"proof"}"#,
    ),
    (
        "events.reject_owner",
        SOURCE_23,
        r#"{"capability":"Actors","focus":"All","kind":"reject","preimage":1,"replace":"owner","replacement":0}"#,
    ),
    (
        "events.reject_participant",
        SOURCE_27,
        r#"{"capability":"Actors","focus":"All","kind":"reject","preimage":[1,"g"],"replace":"participant","replacement":[1,"f"]}"#,
    ),
    (
        "events.reject_skipped",
        SOURCE_26,
        r#"{"capability":"Actors","focus":"All","kind":"reject","preimage":[["first","write_one","rows_one","Busy",["app/ledger.faro",1173,58,13,1190,58,30],["app/ledger.faro",777,32,16,783,32,22]]],"replace":"skipped","replacement":[["first","write_one","rows_one","Busy",["app/ledger.faro",1173,58,13,1190,58,30],["app/ledger.faro",777,32,16,783,32,22]],["second","write_two","rows_two","Busy",["app/ledger.faro",1318,61,14,1335,61,31],["app/ledger.faro",887,39,16,893,39,22]],["second","write_two","rows_two","Other",["app/ledger.faro",1318,61,14,1335,61,31],["app/ledger.faro",894,39,23,901,39,30]]]}"#,
    ),
    (
        "events.removed",
        SOURCE_210,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "events.shared_f",
        SOURCE_211,
        r#"{"capability":"Actors","focus":"f","kind":"proof"}"#,
    ),
    (
        "events.shared_g",
        SOURCE_211,
        r#"{"capability":"Actors","focus":"g","kind":"proof"}"#,
    ),
    (
        "events.slots",
        SOURCE_36,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "events.unresolved",
        SOURCE_202,
        r#"{"capability":"Actors","change":"unresolved_slot_1","family":["f","g"],"focus":"All","kind":"joint","participants":["f","missing"]}"#,
    ),
    (
        "events.update_alone",
        SOURCE_212,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "events.update_sibling",
        SOURCE_213,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
];

const ISOLATION: &[Case] = &[
    (
        "isolation.aba",
        SOURCE_214,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.bare",
        SOURCE_215,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "isolation.commit_conflict",
        SOURCE_216,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.counter",
        SOURCE_217,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.enclosing",
        SOURCE_218,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.entry_tag",
        SOURCE_219,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "isolation.full",
        SOURCE_5,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.invalid_baseline",
        SOURCE_220,
        r#"{"capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["r"]}"#,
    ),
    (
        "isolation.lift_empty",
        SOURCE_5,
        r#"{"capability":"Actors","comparison":"empty","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "isolation.lift_rerun",
        SOURCE_5,
        r#"{"capability":"Actors","comparison":"rerun","focus":"All","kind":"proof","lift":[]}"#,
    ),
    (
        "isolation.lift_sensitivity",
        SOURCE_5,
        r#"{"capability":"Actors","comparison":"sensitivity","focus":"All","kind":"proof","lift":["r"]}"#,
    ),
    (
        "isolation.lift_what_if",
        SOURCE_5,
        r#"{"capability":"Actors","comparison":"what_if","focus":"All","kind":"proof","lift":["r"]}"#,
    ),
    (
        "isolation.missing",
        SOURCE_221,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "isolation.missing_catch",
        SOURCE_220,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "isolation.misspelled",
        SOURCE_222,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "isolation.multi",
        SOURCE_223,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.operational",
        SOURCE_5,
        r#"{"capability":"Operational","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.ordinary_flow",
        SOURCE_5,
        r#"{"capability":"Actors","focus":"ordinary_flow","kind":"proof"}"#,
    ),
    (
        "isolation.own_write",
        SOURCE_224,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.rc_default",
        SOURCE_225,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.rc_inline",
        SOURCE_226,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.rc_spread",
        SOURCE_227,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.read_committed_read_twice",
        SOURCE_228,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.read_committed_read_x_write_x",
        SOURCE_229,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.read_committed_read_x_write_y",
        SOURCE_230,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.reference",
        SOURCE_5,
        r#"{"capability":"Reference","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.repeatable_read_read_twice",
        SOURCE_231,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.repeatable_read_read_x_write_x",
        SOURCE_232,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.repeatable_read_read_x_write_y",
        SOURCE_233,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.retry",
        SOURCE_234,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "isolation.serializable_read_twice",
        SOURCE_235,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.serializable_read_x_write_x",
        SOURCE_236,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.serializable_read_x_write_y",
        SOURCE_237,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.snapshot_read_twice",
        SOURCE_238,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.snapshot_read_x_write_x",
        SOURCE_239,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.snapshot_read_x_write_y",
        SOURCE_240,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.strict_flow",
        SOURCE_5,
        r#"{"capability":"Actors","focus":"strict_flow","kind":"proof"}"#,
    ),
    (
        "isolation.unrelated",
        SOURCE_241,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "isolation.view_contract",
        SOURCE_242,
        r#"{"capability":"Actors","focus":"All","kind":"proof","validation_mode":"common"}"#,
    ),
    (
        "isolation.view_guard",
        SOURCE_243,
        r#"{"capability":"Actors","focus":"All","kind":"proof","validation_mode":"common"}"#,
    ),
];

const WAITS: &[Case] = &[
    (
        "waits.acquires_alias",
        SOURCE_244,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.acquires_duplicate",
        SOURCE_245,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.acquires_overlap",
        SOURCE_246,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.acquires_producer",
        SOURCE_247,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.acquires_reverse",
        SOURCE_248,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.acquires_spread",
        SOURCE_249,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.atomic",
        SOURCE_250,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.bad_key",
        SOURCE_251,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.cycle",
        SOURCE_252,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.db_t_id",
        SOURCE_253,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.db_txn",
        SOURCE_254,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.decorator",
        SOURCE_255,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.denied_reader",
        SOURCE_256,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.depth",
        SOURCE_257,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.explicit",
        SOURCE_258,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.extra",
        SOURCE_259,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.global",
        SOURCE_260,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.implicit",
        SOURCE_261,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.increasing",
        SOURCE_262,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.inside_ordinary_flow",
        SOURCE_263,
        r#"{"capability":"Actors","focus":"ordinary_flow","kind":"proof"}"#,
    ),
    (
        "waits.inside_strict_flow",
        SOURCE_263,
        r#"{"capability":"Actors","focus":"strict_flow","kind":"proof"}"#,
    ),
    (
        "waits.io_lock",
        SOURCE_264,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.io_tx",
        SOURCE_265,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.missing",
        SOURCE_266,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.mutual_escape",
        SOURCE_267,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.mutual_opposite",
        SOURCE_268,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.mutual_same",
        SOURCE_269,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.mutual_self",
        SOURCE_270,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.nested",
        SOURCE_24,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.no_arg",
        SOURCE_271,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.none",
        SOURCE_272,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.nonlock",
        SOURCE_273,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.ordered",
        SOURCE_274,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.outside_ordinary_flow",
        SOURCE_275,
        r#"{"capability":"Actors","focus":"ordinary_flow","kind":"proof"}"#,
    ),
    (
        "waits.outside_strict_flow",
        SOURCE_275,
        r#"{"capability":"Actors","focus":"strict_flow","kind":"proof"}"#,
    ),
    (
        "waits.partial",
        SOURCE_23,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.port_ordinary_flow",
        SOURCE_276,
        r#"{"capability":"Actors","focus":"ordinary_flow","kind":"proof"}"#,
    ),
    (
        "waits.port_strict_flow",
        SOURCE_276,
        r#"{"capability":"Actors","focus":"strict_flow","kind":"proof"}"#,
    ),
    (
        "waits.rank_2",
        SOURCE_277,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.rank_3",
        SOURCE_278,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.release_crash",
        SOURCE_279,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.release_goto",
        SOURCE_280,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.release_rethrow",
        SOURCE_281,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.release_return",
        SOURCE_282,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.releases_alias",
        SOURCE_283,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.releases_duplicate",
        SOURCE_284,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.releases_overlap",
        SOURCE_285,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.releases_producer",
        SOURCE_286,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.releases_reverse",
        SOURCE_287,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.releases_spread",
        SOURCE_288,
        r#"{"capability":"Actors","focus":"All","kind":"analyze"}"#,
    ),
    (
        "waits.self",
        SOURCE_289,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "waits.single_writer",
        SOURCE_290,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
];

const SOURCE_0: &str = r#"{"app/billing.faro":"namespace App::Billing\n\nimport App::Gateway as G\n\nrelaxations {\n  clock_ok: \"The billing clock is synchronized.\"\n}\n\nattrs local = [max_actors: 1]\n\ncomponent ledger {\n  [relaxed_by: [G::clock_ok]]\n  port record(id: Uuid)\n}\n\nflow submit_bill for G::sender.submit {\n  concurrency {\n    ...local,without_relaxations: [missing]\n  }\n  steps {\n    record_bill: ledger.record(id: input.id)\n      return ok()\n  }\n}\n","app/gateway.faro":"namespace App::Gateway\n\nrelaxations {\n  pub clock_ok: \"The gateway clock is synchronized.\"\n  pub link_ok: \"The link stays up during submission.\"\n  audit_ok: \"Gateway auditing is available.\"\n}\n\npub component sender {\n  [relaxed_by: [...local], without_relaxations: [clock_ok]]\n  pub port submit(id: Uuid)\n}\n"}"#;

const SOURCE_1: &str = r#"{"app/billing.faro":"namespace App::Billing\n\nimport App::Gateway as G\n\nrelaxations {\n  clock_ok: \"The billing clock is synchronized.\"\n}\n\nattrs local = [max_actors: 1]\n\ncomponent ledger {\n  [relaxed_by: [G::clock_ok]]\n  port record(id: Uuid)\n}\n\nflow submit_bill for G::sender.submit {\n  concurrency {\n    ...local,relaxed_by: [...G::local]\n  }\n  steps {\n    record_bill: ledger.record(id: input.id)\n      return ok()\n  }\n}\n","app/gateway.faro":"namespace App::Gateway\n\nrelaxations {\n  pub clock_ok: \"The gateway clock is synchronized.\"\n  pub link_ok: \"The link stays up during submission.\"\n  audit_ok: \"Gateway auditing is available.\"\n}\n\npub component sender {\n  [relaxed_by: [...local], without_relaxations: [clock_ok]]\n  pub port submit(id: Uuid)\n}\n"}"#;

const SOURCE_2: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none} steps {s:c.tick()}}\n"}"#;

const SOURCE_3: &str = r#"{"a.faro":"namespace A\nrelaxations { r:\"Writes roll back.\" nc:\"The actor finishes without crash.\" }\n[commit_outcome:known_rollback(relaxed_by:r)] datastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [writes:[db.t]] port first(){returns {ok:void,env_err:['Busy']}} [writes:[db.t],without_relaxations:[r]] port other(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc),without_relaxations:[r]} steps {a:c.first() catch {'Busy'=>return ok()} b:c.other() catch {'Busy'=>return ok()} again:c.first() catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_4: &str = r#"{"a.faro":"namespace A\nrelaxations { r:\"Writes roll back.\" nc:\"The actor finishes without crash.\" }\n[commit_outcome:known_rollback(relaxed_by:r)] datastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [writes:[db.t]] port first(){returns {ok:void,env_err:['Busy']}} [writes:[db.t],without_relaxations:[r]] port other(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.first() catch {'Busy'=>return ok()} b:c.other() catch {'Busy'=>return ok()} again:c.first() catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_5: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_6: &str = r#"{"app/billing.faro":"namespace App::Billing\n\nimport App::Gateway as G\n\nrelaxations {\n  clock_ok: \"The billing clock is synchronized.\"\n}\n\nattrs local = [max_actors: 1]\n\ncomponent ledger {\n  [relaxed_by: [G::clock_ok]]\n  port record(id: Uuid)\n}\n\nflow submit_bill for G::sender.submit {\n  concurrency {\n    ...local,relaxed_by: []\n  }\n  steps {\n    record_bill: ledger.record(id: input.id)\n      return ok()\n  }\n}\n","app/gateway.faro":"namespace App::Gateway\n\nrelaxations {\n  pub clock_ok: \"The gateway clock is synchronized.\"\n  pub link_ok: \"The link stays up during submission.\"\n  audit_ok: \"Gateway auditing is available.\"\n}\n\npub component sender {\n  [relaxed_by: [...local], without_relaxations: [clock_ok]]\n  pub port submit(id: Uuid)\n}\n"}"#;

const SOURCE_7: &str = r#"{"app/billing.faro":"namespace App::Billing\n\nimport App::Gateway as G\n\nrelaxations {\n  clock_ok: \"The billing clock is synchronized.\"\n}\n\nattrs local = [max_actors: 1]\n\ncomponent ledger {\n  [relaxed_by: [G::clock_ok]]\n  port record(id: Uuid)\n}\n\nflow submit_bill for G::sender.submit {\n  concurrency {\n    ...local,without_relaxations: [G::link_ok]\n  }\n  steps {\n    record_bill: ledger.record(id: input.id)\n      return ok()\n  }\n}\n","app/gateway.faro":"namespace App::Gateway\n\nrelaxations {\n  pub clock_ok: \"The gateway clock is synchronized.\"\n  pub link_ok: \"The link stays up during submission.\"\n  audit_ok: \"Gateway auditing is available.\"\n}\n\npub component sender {\n  [relaxed_by: [...local], without_relaxations: [clock_ok]]\n  pub port submit(id: Uuid)\n}\n"}"#;

const SOURCE_8: &str = r#"{"app/billing.faro":"namespace App::Billing\n\nimport App::Gateway as G\n\nrelaxations {\n  clock_ok: \"The billing clock is synchronized.\"\n}\n\nattrs local = [max_actors: 1]\n\ncomponent ledger {\n  [relaxed_by: [G::clock_ok]]\n  port record(id: Uuid)\n}\n\nflow submit_bill for G::sender.submit {\n  concurrency {\n    ...local,relaxed_by: [G::clock_ok, G::link_ok], without_relaxations: [G::link_ok]\n  }\n  steps {\n    record_bill: ledger.record(id: input.id)\n      return ok()\n  }\n}\n","app/gateway.faro":"namespace App::Gateway\n\nrelaxations {\n  pub clock_ok: \"The gateway clock is synchronized.\"\n  pub link_ok: \"The link stays up during submission.\"\n  audit_ok: \"Gateway auditing is available.\"\n}\n\npub component sender {\n  [relaxed_by: [...local], without_relaxations: [clock_ok]]\n  pub port submit(id: Uuid)\n}\n"}"#;

const SOURCE_9: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc),liveness:fair(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_10: &str = r#"{"app/billing.faro":"namespace App::Billing\n\nimport App::Gateway as G\n\nrelaxations {\n  clock_ok: \"The billing clock is synchronized.\"\n}\n\nattrs local = [max_actors: 1]\n\ncomponent ledger {\n  [relaxed_by: [G::clock_ok]]\n  port record(id: Uuid)\n}\n\nflow submit_bill for G::sender.submit {\n  concurrency {\n    ...local,\n  }\n  steps {\n    record_bill: ledger.record(id: input.id)\n      return ok()\n  }\n}\n","app/gateway.faro":"namespace App::Gateway\n\nrelaxations {\n  pub clock_ok: \"The gateway clock is synchronized.\"\n  pub link_ok: \"The link stays up during submission.\"\n  audit_ok: \"Gateway auditing is available.\"\n}\n\npub component sender {\n  [relaxed_by: [...local], without_relaxations: [clock_ok]]\n  pub port submit(id: Uuid)\n}\n"}"#;

const SOURCE_11: &str = r#"{"app/billing.faro":"namespace App::Billing\n\nimport App::Gateway as G\n\nrelaxations {\n  clock_ok: \"The billing clock is synchronized.\"\n}\n\nattrs local = [max_actors: 1]\n\ncomponent ledger {\n  [relaxed_by: [G::clock_ok]]\n  port record(id: Uuid)\n}\n\nflow submit_bill for G::sender.submit {\n  concurrency {\n    ...local,relaxed_by: [...local]\n  }\n  steps {\n    record_bill: ledger.record(id: input.id)\n      return ok()\n  }\n}\n","app/gateway.faro":"namespace App::Gateway\n\nrelaxations {\n  pub clock_ok: \"The gateway clock is synchronized.\"\n  pub link_ok: \"The link stays up during submission.\"\n  audit_ok: \"Gateway auditing is available.\"\n}\n\npub component sender {\n  [relaxed_by: [...local], without_relaxations: [clock_ok]]\n  pub port submit(id: Uuid)\n}\n"}"#;

const SOURCE_12: &str = r#"{"app/billing.faro":"namespace App::Billing\n\nimport App::Gateway as G\n\nrelaxations {\n  clock_ok: \"The billing clock is synchronized.\"\n}\n\nattrs local = [max_actors: 1]\n\ncomponent ledger {\n  [relaxed_by: [G::clock_ok]]\n  port record(id: Uuid)\n}\n\nflow submit_bill for G::sender.submit {\n  concurrency {\n    ...local,relaxed_by: [G::audit_ok]\n  }\n  steps {\n    record_bill: ledger.record(id: input.id)\n      return ok()\n  }\n}\n","app/gateway.faro":"namespace App::Gateway\n\nrelaxations {\n  pub clock_ok: \"The gateway clock is synchronized.\"\n  pub link_ok: \"The link stays up during submission.\"\n  audit_ok: \"Gateway auditing is available.\"\n}\n\npub component sender {\n  [relaxed_by: [...local], without_relaxations: [clock_ok]]\n  pub port submit(id: Uuid)\n}\n"}"#;

const SOURCE_13: &str = r#"{"app/billing.faro":"namespace App::Billing\n\nimport App::Gateway as G\n\nrelaxations {\n  clock_ok: \"The billing clock is synchronized.\"\n}\n\nattrs local = [max_actors: 1]\n\ncomponent ledger {\n  [relaxed_by: [G::clock_ok]]\n  port record(id: Uuid)\n}\n\nflow submit_bill for G::sender.submit {\n  concurrency {\n    ...local,relaxed_by:[G::clock_ok]\n  }\n  steps {\n    record_bill: ledger.record(id: input.id)\n      return ok()\n  }\n}\n","app/gateway.faro":"namespace App::Gateway\n\nrelaxations {\n  pub clock_ok: \"The gateway clock is synchronized.\"\n  pub link_ok: \"The link stays up during submission.\"\n  audit_ok: \"Gateway auditing is available.\"\n}\n\npub component sender {\n  [relaxed_by: [clock_ok], external:[smtp],external_failure:none(resources:[smtp],relaxed_by:clock_ok),without_relaxations: [clock_ok]]\n  pub port submit(id: Uuid) {returns {ok:void,env_err:[]}}\n}\n"}"#;

const SOURCE_14: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc),liveness:fair(relaxed_by:nc),relaxed_by:[]} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_15: &str = r#"{"app/ledger.faro":"// 🧪\nnamespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_16: &str = r#"{"app/billing.faro":"namespace App::Billing\n\nimport App::Gateway as G\n\nrelaxations {\n  clock_ok: \"The billing clock is synchronized.\"\n}\n\nattrs local = [max_actors: 1]\n\ncomponent ledger {\n  [relaxed_by: [G::clock_ok]]\n  port record(id: Uuid)\n}\n\nflow submit_bill for G::sender.submit {\n  concurrency {\n    ...local,relaxed_by: [...local, G::link_ok]\n  }\n  steps {\n    record_bill: ledger.record(id: input.id)\n      return ok()\n  }\n}\n","app/gateway.faro":"namespace App::Gateway\n\nrelaxations {\n  pub clock_ok: \"The gateway clock is synchronized.\"\n  pub link_ok: \"The link stays up during submission.\"\n  audit_ok: \"Gateway auditing is available.\"\n}\n\npub component sender {\n  [relaxed_by: [...local], without_relaxations: [clock_ok]]\n  pub port submit(id: Uuid)\n}\n"}"#;

const SOURCE_17: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy','Err0000','Err0001','Err0002','Err0003','Err0004','Err0005','Err0006','Err0007','Err0008','Err0009','Err0010','Err0011','Err0012','Err0013','Err0014','Err0015','Err0016','Err0017','Err0018','Err0019','Err0020','Err0021','Err0022','Err0023','Err0024','Err0025','Err0026','Err0027','Err0028','Err0029','Err0030','Err0031','Err0032','Err0033','Err0034','Err0035','Err0036','Err0037','Err0038','Err0039','Err0040','Err0041','Err0042','Err0043','Err0044','Err0045','Err0046','Err0047','Err0048','Err0049','Err0050','Err0051','Err0052','Err0053','Err0054','Err0055','Err0056','Err0057','Err0058','Err0059','Err0060','Err0061','Err0062','Err0063','Err0064','Err0065','Err0066','Err0067','Err0068','Err0069','Err0070','Err0071','Err0072','Err0073','Err0074','Err0075','Err0076','Err0077','Err0078','Err0079','Err0080','Err0081','Err0082','Err0083','Err0084','Err0085','Err0086','Err0087','Err0088','Err0089','Err0090','Err0091','Err0092','Err0093','Err0094','Err0095','Err0096','Err0097','Err0098','Err0099','Err0100','Err0101','Err0102','Err0103','Err0104','Err0105','Err0106','Err0107','Err0108','Err0109','Err0110','Err0111','Err0112','Err0113','Err0114','Err0115','Err0116','Err0117','Err0118','Err0119','Err0120','Err0121','Err0122','Err0123','Err0124','Err0125','Err0126','Err0127','Err0128','Err0129','Err0130','Err0131','Err0132','Err0133','Err0134','Err0135','Err0136','Err0137','Err0138','Err0139','Err0140','Err0141','Err0142','Err0143','Err0144','Err0145','Err0146','Err0147','Err0148','Err0149','Err0150','Err0151','Err0152','Err0153','Err0154','Err0155','Err0156','Err0157','Err0158','Err0159','Err0160','Err0161','Err0162','Err0163','Err0164','Err0165','Err0166','Err0167','Err0168','Err0169','Err0170','Err0171','Err0172','Err0173','Err0174','Err0175','Err0176','Err0177','Err0178','Err0179','Err0180','Err0181','Err0182','Err0183','Err0184','Err0185','Err0186','Err0187','Err0188','Err0189','Err0190','Err0191','Err0192','Err0193','Err0194','Err0195','Err0196','Err0197','Err0198','Err0199','Err0200','Err0201','Err0202','Err0203','Err0204','Err0205','Err0206','Err0207','Err0208','Err0209','Err0210','Err0211','Err0212','Err0213','Err0214','Err0215','Err0216','Err0217','Err0218','Err0219','Err0220','Err0221','Err0222','Err0223','Err0224','Err0225','Err0226','Err0227','Err0228','Err0229','Err0230','Err0231','Err0232','Err0233','Err0234','Err0235','Err0236','Err0237','Err0238','Err0239','Err0240','Err0241','Err0242','Err0243','Err0244','Err0245','Err0246','Err0247','Err0248','Err0249','Err0250','Err0251','Err0252','Err0253','Err0254','Err0255','Err0256','Err0257','Err0258','Err0259','Err0260','Err0261','Err0262','Err0263','Err0264','Err0265','Err0266','Err0267','Err0268','Err0269','Err0270','Err0271','Err0272','Err0273','Err0274','Err0275','Err0276','Err0277','Err0278','Err0279','Err0280','Err0281','Err0282','Err0283','Err0284','Err0285','Err0286','Err0287','Err0288','Err0289','Err0290','Err0291','Err0292','Err0293','Err0294','Err0295','Err0296','Err0297','Err0298','Err0299','Err0300','Err0301','Err0302','Err0303','Err0304','Err0305','Err0306','Err0307','Err0308','Err0309','Err0310','Err0311','Err0312','Err0313','Err0314','Err0315','Err0316','Err0317','Err0318','Err0319','Err0320','Err0321','Err0322','Err0323','Err0324','Err0325','Err0326','Err0327','Err0328','Err0329','Err0330','Err0331','Err0332','Err0333','Err0334','Err0335','Err0336','Err0337','Err0338','Err0339','Err0340','Err0341','Err0342','Err0343','Err0344','Err0345','Err0346','Err0347','Err0348','Err0349','Err0350','Err0351','Err0352','Err0353','Err0354','Err0355','Err0356','Err0357','Err0358','Err0359','Err0360','Err0361','Err0362','Err0363','Err0364','Err0365','Err0366','Err0367','Err0368','Err0369','Err0370','Err0371','Err0372','Err0373','Err0374','Err0375','Err0376','Err0377','Err0378','Err0379','Err0380','Err0381','Err0382','Err0383','Err0384','Err0385','Err0386','Err0387','Err0388','Err0389','Err0390','Err0391','Err0392','Err0393','Err0394','Err0395','Err0396','Err0397','Err0398','Err0399','Err0400','Err0401','Err0402','Err0403','Err0404','Err0405','Err0406','Err0407','Err0408','Err0409','Err0410','Err0411','Err0412','Err0413','Err0414','Err0415','Err0416','Err0417','Err0418','Err0419','Err0420','Err0421','Err0422','Err0423','Err0424','Err0425','Err0426','Err0427','Err0428','Err0429','Err0430','Err0431','Err0432','Err0433','Err0434','Err0435','Err0436','Err0437','Err0438','Err0439','Err0440','Err0441','Err0442','Err0443','Err0444','Err0445','Err0446','Err0447','Err0448','Err0449','Err0450','Err0451','Err0452','Err0453','Err0454','Err0455','Err0456','Err0457','Err0458','Err0459','Err0460','Err0461','Err0462','Err0463','Err0464','Err0465','Err0466','Err0467','Err0468','Err0469','Err0470','Err0471','Err0472','Err0473','Err0474','Err0475','Err0476','Err0477','Err0478','Err0479','Err0480','Err0481','Err0482','Err0483','Err0484','Err0485','Err0486','Err0487','Err0488','Err0489','Err0490','Err0491','Err0492','Err0493','Err0494','Err0495','Err0496','Err0497','Err0498','Err0499','Err0500','Err0501','Err0502','Err0503','Err0504','Err0505','Err0506','Err0507','Err0508','Err0509','Err0510','Err0511','Err0512','Err0513','Err0514','Err0515','Err0516','Err0517','Err0518','Err0519','Err0520','Err0521','Err0522','Err0523','Err0524','Err0525','Err0526','Err0527','Err0528','Err0529','Err0530','Err0531','Err0532','Err0533','Err0534','Err0535','Err0536','Err0537','Err0538','Err0539','Err0540','Err0541','Err0542','Err0543','Err0544','Err0545','Err0546','Err0547','Err0548','Err0549','Err0550','Err0551','Err0552','Err0553','Err0554','Err0555','Err0556','Err0557','Err0558','Err0559','Err0560','Err0561','Err0562','Err0563','Err0564','Err0565','Err0566','Err0567','Err0568','Err0569','Err0570','Err0571','Err0572','Err0573','Err0574','Err0575','Err0576','Err0577','Err0578','Err0579','Err0580','Err0581','Err0582','Err0583','Err0584','Err0585','Err0586','Err0587','Err0588','Err0589','Err0590','Err0591','Err0592','Err0593','Err0594','Err0595','Err0596','Err0597','Err0598','Err0599','Err0600','Err0601','Err0602','Err0603','Err0604','Err0605','Err0606','Err0607','Err0608','Err0609','Err0610','Err0611','Err0612','Err0613','Err0614','Err0615','Err0616','Err0617','Err0618','Err0619','Err0620','Err0621','Err0622','Err0623','Err0624','Err0625','Err0626','Err0627','Err0628','Err0629','Err0630','Err0631','Err0632','Err0633','Err0634','Err0635','Err0636','Err0637','Err0638','Err0639','Err0640','Err0641','Err0642','Err0643','Err0644','Err0645','Err0646','Err0647','Err0648','Err0649','Err0650','Err0651','Err0652','Err0653','Err0654','Err0655','Err0656','Err0657','Err0658','Err0659','Err0660','Err0661','Err0662','Err0663','Err0664','Err0665','Err0666','Err0667','Err0668','Err0669','Err0670','Err0671','Err0672','Err0673','Err0674','Err0675','Err0676','Err0677','Err0678','Err0679','Err0680','Err0681','Err0682','Err0683','Err0684','Err0685','Err0686','Err0687','Err0688','Err0689','Err0690','Err0691','Err0692','Err0693','Err0694','Err0695','Err0696','Err0697','Err0698','Err0699','Err0700','Err0701','Err0702','Err0703','Err0704','Err0705','Err0706','Err0707','Err0708','Err0709','Err0710','Err0711','Err0712','Err0713','Err0714','Err0715','Err0716','Err0717','Err0718','Err0719','Err0720','Err0721','Err0722','Err0723','Err0724','Err0725','Err0726','Err0727','Err0728','Err0729','Err0730','Err0731','Err0732','Err0733','Err0734','Err0735','Err0736','Err0737','Err0738','Err0739','Err0740','Err0741','Err0742','Err0743','Err0744','Err0745','Err0746','Err0747','Err0748','Err0749','Err0750','Err0751','Err0752','Err0753','Err0754','Err0755','Err0756','Err0757','Err0758','Err0759','Err0760','Err0761','Err0762','Err0763','Err0764','Err0765','Err0766','Err0767','Err0768','Err0769','Err0770','Err0771','Err0772','Err0773','Err0774','Err0775','Err0776','Err0777','Err0778','Err0779','Err0780','Err0781','Err0782','Err0783','Err0784','Err0785','Err0786','Err0787','Err0788','Err0789','Err0790','Err0791','Err0792','Err0793','Err0794','Err0795','Err0796','Err0797','Err0798','Err0799','Err0800','Err0801','Err0802','Err0803','Err0804','Err0805','Err0806','Err0807','Err0808','Err0809','Err0810','Err0811','Err0812','Err0813','Err0814','Err0815','Err0816','Err0817','Err0818','Err0819','Err0820','Err0821','Err0822','Err0823','Err0824','Err0825','Err0826','Err0827','Err0828','Err0829','Err0830','Err0831','Err0832','Err0833','Err0834','Err0835','Err0836','Err0837','Err0838','Err0839','Err0840','Err0841','Err0842','Err0843','Err0844','Err0845','Err0846','Err0847','Err0848','Err0849','Err0850','Err0851','Err0852','Err0853','Err0854','Err0855','Err0856','Err0857','Err0858','Err0859','Err0860','Err0861','Err0862','Err0863','Err0864','Err0865','Err0866','Err0867','Err0868','Err0869','Err0870','Err0871','Err0872','Err0873','Err0874','Err0875','Err0876','Err0877','Err0878','Err0879','Err0880','Err0881','Err0882','Err0883','Err0884','Err0885','Err0886','Err0887','Err0888','Err0889','Err0890','Err0891','Err0892','Err0893','Err0894','Err0895','Err0896','Err0897','Err0898','Err0899','Err0900','Err0901','Err0902','Err0903','Err0904','Err0905','Err0906','Err0907','Err0908','Err0909','Err0910','Err0911','Err0912','Err0913','Err0914','Err0915','Err0916','Err0917','Err0918','Err0919','Err0920','Err0921','Err0922','Err0923','Err0924','Err0925','Err0926','Err0927','Err0928','Err0929','Err0930','Err0931','Err0932','Err0933','Err0934','Err0935','Err0936','Err0937','Err0938','Err0939','Err0940','Err0941','Err0942','Err0943','Err0944','Err0945','Err0946','Err0947','Err0948','Err0949','Err0950','Err0951','Err0952','Err0953','Err0954','Err0955','Err0956','Err0957','Err0958','Err0959','Err0960','Err0961','Err0962','Err0963','Err0964','Err0965','Err0966','Err0967','Err0968','Err0969','Err0970','Err0971','Err0972','Err0973','Err0974','Err0975','Err0976','Err0977','Err0978','Err0979','Err0980','Err0981','Err0982','Err0983','Err0984','Err0985','Err0986','Err0987','Err0988','Err0989','Err0990','Err0991','Err0992','Err0993','Err0994','Err0995','Err0996','Err0997','Err0998','Err0999','Err1000','Err1001','Err1002','Err1003','Err1004','Err1005','Err1006','Err1007','Err1008','Err1009','Err1010','Err1011','Err1012','Err1013','Err1014','Err1015','Err1016','Err1017','Err1018','Err1019','Err1020','Err1021','Err1022','Err1023','Err1024']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy','Err0000','Err0001','Err0002','Err0003','Err0004','Err0005','Err0006','Err0007','Err0008','Err0009','Err0010','Err0011','Err0012','Err0013','Err0014','Err0015','Err0016','Err0017','Err0018','Err0019','Err0020','Err0021','Err0022','Err0023','Err0024','Err0025','Err0026','Err0027','Err0028','Err0029','Err0030','Err0031','Err0032','Err0033','Err0034','Err0035','Err0036','Err0037','Err0038','Err0039','Err0040','Err0041','Err0042','Err0043','Err0044','Err0045','Err0046','Err0047','Err0048','Err0049','Err0050','Err0051','Err0052','Err0053','Err0054','Err0055','Err0056','Err0057','Err0058','Err0059','Err0060','Err0061','Err0062','Err0063','Err0064','Err0065','Err0066','Err0067','Err0068','Err0069','Err0070','Err0071','Err0072','Err0073','Err0074','Err0075','Err0076','Err0077','Err0078','Err0079','Err0080','Err0081','Err0082','Err0083','Err0084','Err0085','Err0086','Err0087','Err0088','Err0089','Err0090','Err0091','Err0092','Err0093','Err0094','Err0095','Err0096','Err0097','Err0098','Err0099','Err0100','Err0101','Err0102','Err0103','Err0104','Err0105','Err0106','Err0107','Err0108','Err0109','Err0110','Err0111','Err0112','Err0113','Err0114','Err0115','Err0116','Err0117','Err0118','Err0119','Err0120','Err0121','Err0122','Err0123','Err0124','Err0125','Err0126','Err0127','Err0128','Err0129','Err0130','Err0131','Err0132','Err0133','Err0134','Err0135','Err0136','Err0137','Err0138','Err0139','Err0140','Err0141','Err0142','Err0143','Err0144','Err0145','Err0146','Err0147','Err0148','Err0149','Err0150','Err0151','Err0152','Err0153','Err0154','Err0155','Err0156','Err0157','Err0158','Err0159','Err0160','Err0161','Err0162','Err0163','Err0164','Err0165','Err0166','Err0167','Err0168','Err0169','Err0170','Err0171','Err0172','Err0173','Err0174','Err0175','Err0176','Err0177','Err0178','Err0179','Err0180','Err0181','Err0182','Err0183','Err0184','Err0185','Err0186','Err0187','Err0188','Err0189','Err0190','Err0191','Err0192','Err0193','Err0194','Err0195','Err0196','Err0197','Err0198','Err0199','Err0200','Err0201','Err0202','Err0203','Err0204','Err0205','Err0206','Err0207','Err0208','Err0209','Err0210','Err0211','Err0212','Err0213','Err0214','Err0215','Err0216','Err0217','Err0218','Err0219','Err0220','Err0221','Err0222','Err0223','Err0224','Err0225','Err0226','Err0227','Err0228','Err0229','Err0230','Err0231','Err0232','Err0233','Err0234','Err0235','Err0236','Err0237','Err0238','Err0239','Err0240','Err0241','Err0242','Err0243','Err0244','Err0245','Err0246','Err0247','Err0248','Err0249','Err0250','Err0251','Err0252','Err0253','Err0254','Err0255','Err0256','Err0257','Err0258','Err0259','Err0260','Err0261','Err0262','Err0263','Err0264','Err0265','Err0266','Err0267','Err0268','Err0269','Err0270','Err0271','Err0272','Err0273','Err0274','Err0275','Err0276','Err0277','Err0278','Err0279','Err0280','Err0281','Err0282','Err0283','Err0284','Err0285','Err0286','Err0287','Err0288','Err0289','Err0290','Err0291','Err0292','Err0293','Err0294','Err0295','Err0296','Err0297','Err0298','Err0299','Err0300','Err0301','Err0302','Err0303','Err0304','Err0305','Err0306','Err0307','Err0308','Err0309','Err0310','Err0311','Err0312','Err0313','Err0314','Err0315','Err0316','Err0317','Err0318','Err0319','Err0320','Err0321','Err0322','Err0323','Err0324','Err0325','Err0326','Err0327','Err0328','Err0329','Err0330','Err0331','Err0332','Err0333','Err0334','Err0335','Err0336','Err0337','Err0338','Err0339','Err0340','Err0341','Err0342','Err0343','Err0344','Err0345','Err0346','Err0347','Err0348','Err0349','Err0350','Err0351','Err0352','Err0353','Err0354','Err0355','Err0356','Err0357','Err0358','Err0359','Err0360','Err0361','Err0362','Err0363','Err0364','Err0365','Err0366','Err0367','Err0368','Err0369','Err0370','Err0371','Err0372','Err0373','Err0374','Err0375','Err0376','Err0377','Err0378','Err0379','Err0380','Err0381','Err0382','Err0383','Err0384','Err0385','Err0386','Err0387','Err0388','Err0389','Err0390','Err0391','Err0392','Err0393','Err0394','Err0395','Err0396','Err0397','Err0398','Err0399','Err0400','Err0401','Err0402','Err0403','Err0404','Err0405','Err0406','Err0407','Err0408','Err0409','Err0410','Err0411','Err0412','Err0413','Err0414','Err0415','Err0416','Err0417','Err0418','Err0419','Err0420','Err0421','Err0422','Err0423','Err0424','Err0425','Err0426','Err0427','Err0428','Err0429','Err0430','Err0431','Err0432','Err0433','Err0434','Err0435','Err0436','Err0437','Err0438','Err0439','Err0440','Err0441','Err0442','Err0443','Err0444','Err0445','Err0446','Err0447','Err0448','Err0449','Err0450','Err0451','Err0452','Err0453','Err0454','Err0455','Err0456','Err0457','Err0458','Err0459','Err0460','Err0461','Err0462','Err0463','Err0464','Err0465','Err0466','Err0467','Err0468','Err0469','Err0470','Err0471','Err0472','Err0473','Err0474','Err0475','Err0476','Err0477','Err0478','Err0479','Err0480','Err0481','Err0482','Err0483','Err0484','Err0485','Err0486','Err0487','Err0488','Err0489','Err0490','Err0491','Err0492','Err0493','Err0494','Err0495','Err0496','Err0497','Err0498','Err0499','Err0500','Err0501','Err0502','Err0503','Err0504','Err0505','Err0506','Err0507','Err0508','Err0509','Err0510','Err0511','Err0512','Err0513','Err0514','Err0515','Err0516','Err0517','Err0518','Err0519','Err0520','Err0521','Err0522','Err0523','Err0524','Err0525','Err0526','Err0527','Err0528','Err0529','Err0530','Err0531','Err0532','Err0533','Err0534','Err0535','Err0536','Err0537','Err0538','Err0539','Err0540','Err0541','Err0542','Err0543','Err0544','Err0545','Err0546','Err0547','Err0548','Err0549','Err0550','Err0551','Err0552','Err0553','Err0554','Err0555','Err0556','Err0557','Err0558','Err0559','Err0560','Err0561','Err0562','Err0563','Err0564','Err0565','Err0566','Err0567','Err0568','Err0569','Err0570','Err0571','Err0572','Err0573','Err0574','Err0575','Err0576','Err0577','Err0578','Err0579','Err0580','Err0581','Err0582','Err0583','Err0584','Err0585','Err0586','Err0587','Err0588','Err0589','Err0590','Err0591','Err0592','Err0593','Err0594','Err0595','Err0596','Err0597','Err0598','Err0599','Err0600','Err0601','Err0602','Err0603','Err0604','Err0605','Err0606','Err0607','Err0608','Err0609','Err0610','Err0611','Err0612','Err0613','Err0614','Err0615','Err0616','Err0617','Err0618','Err0619','Err0620','Err0621','Err0622','Err0623','Err0624','Err0625','Err0626','Err0627','Err0628','Err0629','Err0630','Err0631','Err0632','Err0633','Err0634','Err0635','Err0636','Err0637','Err0638','Err0639','Err0640','Err0641','Err0642','Err0643','Err0644','Err0645','Err0646','Err0647','Err0648','Err0649','Err0650','Err0651','Err0652','Err0653','Err0654','Err0655','Err0656','Err0657','Err0658','Err0659','Err0660','Err0661','Err0662','Err0663','Err0664','Err0665','Err0666','Err0667','Err0668','Err0669','Err0670','Err0671','Err0672','Err0673','Err0674','Err0675','Err0676','Err0677','Err0678','Err0679','Err0680','Err0681','Err0682','Err0683','Err0684','Err0685','Err0686','Err0687','Err0688','Err0689','Err0690','Err0691','Err0692','Err0693','Err0694','Err0695','Err0696','Err0697','Err0698','Err0699','Err0700','Err0701','Err0702','Err0703','Err0704','Err0705','Err0706','Err0707','Err0708','Err0709','Err0710','Err0711','Err0712','Err0713','Err0714','Err0715','Err0716','Err0717','Err0718','Err0719','Err0720','Err0721','Err0722','Err0723','Err0724','Err0725','Err0726','Err0727','Err0728','Err0729','Err0730','Err0731','Err0732','Err0733','Err0734','Err0735','Err0736','Err0737','Err0738','Err0739','Err0740','Err0741','Err0742','Err0743','Err0744','Err0745','Err0746','Err0747','Err0748','Err0749','Err0750','Err0751','Err0752','Err0753','Err0754','Err0755','Err0756','Err0757','Err0758','Err0759','Err0760','Err0761','Err0762','Err0763','Err0764','Err0765','Err0766','Err0767','Err0768','Err0769','Err0770','Err0771','Err0772','Err0773','Err0774','Err0775','Err0776','Err0777','Err0778','Err0779','Err0780','Err0781','Err0782','Err0783','Err0784','Err0785','Err0786','Err0787','Err0788','Err0789','Err0790','Err0791','Err0792','Err0793','Err0794','Err0795','Err0796','Err0797','Err0798','Err0799','Err0800','Err0801','Err0802','Err0803','Err0804','Err0805','Err0806','Err0807','Err0808','Err0809','Err0810','Err0811','Err0812','Err0813','Err0814','Err0815','Err0816','Err0817','Err0818','Err0819','Err0820','Err0821','Err0822','Err0823','Err0824','Err0825','Err0826','Err0827','Err0828','Err0829','Err0830','Err0831','Err0832','Err0833','Err0834','Err0835','Err0836','Err0837','Err0838','Err0839','Err0840','Err0841','Err0842','Err0843','Err0844','Err0845','Err0846','Err0847','Err0848','Err0849','Err0850','Err0851','Err0852','Err0853','Err0854','Err0855','Err0856','Err0857','Err0858','Err0859','Err0860','Err0861','Err0862','Err0863','Err0864','Err0865','Err0866','Err0867','Err0868','Err0869','Err0870','Err0871','Err0872','Err0873','Err0874','Err0875','Err0876','Err0877','Err0878','Err0879','Err0880','Err0881','Err0882','Err0883','Err0884','Err0885','Err0886','Err0887','Err0888','Err0889','Err0890','Err0891','Err0892','Err0893','Err0894','Err0895','Err0896','Err0897','Err0898','Err0899','Err0900','Err0901','Err0902','Err0903','Err0904','Err0905','Err0906','Err0907','Err0908','Err0909','Err0910','Err0911','Err0912','Err0913','Err0914','Err0915','Err0916','Err0917','Err0918','Err0919','Err0920','Err0921','Err0922','Err0923','Err0924','Err0925','Err0926','Err0927','Err0928','Err0929','Err0930','Err0931','Err0932','Err0933','Err0934','Err0935','Err0936','Err0937','Err0938','Err0939','Err0940','Err0941','Err0942','Err0943','Err0944','Err0945','Err0946','Err0947','Err0948','Err0949','Err0950','Err0951','Err0952','Err0953','Err0954','Err0955','Err0956','Err0957','Err0958','Err0959','Err0960','Err0961','Err0962','Err0963','Err0964','Err0965','Err0966','Err0967','Err0968','Err0969','Err0970','Err0971','Err0972','Err0973','Err0974','Err0975','Err0976','Err0977','Err0978','Err0979','Err0980','Err0981','Err0982','Err0983','Err0984','Err0985','Err0986','Err0987','Err0988','Err0989','Err0990','Err0991','Err0992','Err0993','Err0994','Err0995','Err0996','Err0997','Err0998','Err0999','Err1000','Err1001','Err1002','Err1003','Err1004','Err1005','Err1006','Err1007','Err1008','Err1009','Err1010','Err1011','Err1012','Err1013','Err1014','Err1015','Err1016','Err1017','Err1018','Err1019','Err1020','Err1021','Err1022','Err1023','Err1024']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy','Err0000','Err0001','Err0002','Err0003','Err0004','Err0005','Err0006','Err0007','Err0008','Err0009','Err0010','Err0011','Err0012','Err0013','Err0014','Err0015','Err0016','Err0017','Err0018','Err0019','Err0020','Err0021','Err0022','Err0023','Err0024','Err0025','Err0026','Err0027','Err0028','Err0029','Err0030','Err0031','Err0032','Err0033','Err0034','Err0035','Err0036','Err0037','Err0038','Err0039','Err0040','Err0041','Err0042','Err0043','Err0044','Err0045','Err0046','Err0047','Err0048','Err0049','Err0050','Err0051','Err0052','Err0053','Err0054','Err0055','Err0056','Err0057','Err0058','Err0059','Err0060','Err0061','Err0062','Err0063','Err0064','Err0065','Err0066','Err0067','Err0068','Err0069','Err0070','Err0071','Err0072','Err0073','Err0074','Err0075','Err0076','Err0077','Err0078','Err0079','Err0080','Err0081','Err0082','Err0083','Err0084','Err0085','Err0086','Err0087','Err0088','Err0089','Err0090','Err0091','Err0092','Err0093','Err0094','Err0095','Err0096','Err0097','Err0098','Err0099','Err0100','Err0101','Err0102','Err0103','Err0104','Err0105','Err0106','Err0107','Err0108','Err0109','Err0110','Err0111','Err0112','Err0113','Err0114','Err0115','Err0116','Err0117','Err0118','Err0119','Err0120','Err0121','Err0122','Err0123','Err0124','Err0125','Err0126','Err0127','Err0128','Err0129','Err0130','Err0131','Err0132','Err0133','Err0134','Err0135','Err0136','Err0137','Err0138','Err0139','Err0140','Err0141','Err0142','Err0143','Err0144','Err0145','Err0146','Err0147','Err0148','Err0149','Err0150','Err0151','Err0152','Err0153','Err0154','Err0155','Err0156','Err0157','Err0158','Err0159','Err0160','Err0161','Err0162','Err0163','Err0164','Err0165','Err0166','Err0167','Err0168','Err0169','Err0170','Err0171','Err0172','Err0173','Err0174','Err0175','Err0176','Err0177','Err0178','Err0179','Err0180','Err0181','Err0182','Err0183','Err0184','Err0185','Err0186','Err0187','Err0188','Err0189','Err0190','Err0191','Err0192','Err0193','Err0194','Err0195','Err0196','Err0197','Err0198','Err0199','Err0200','Err0201','Err0202','Err0203','Err0204','Err0205','Err0206','Err0207','Err0208','Err0209','Err0210','Err0211','Err0212','Err0213','Err0214','Err0215','Err0216','Err0217','Err0218','Err0219','Err0220','Err0221','Err0222','Err0223','Err0224','Err0225','Err0226','Err0227','Err0228','Err0229','Err0230','Err0231','Err0232','Err0233','Err0234','Err0235','Err0236','Err0237','Err0238','Err0239','Err0240','Err0241','Err0242','Err0243','Err0244','Err0245','Err0246','Err0247','Err0248','Err0249','Err0250','Err0251','Err0252','Err0253','Err0254','Err0255','Err0256','Err0257','Err0258','Err0259','Err0260','Err0261','Err0262','Err0263','Err0264','Err0265','Err0266','Err0267','Err0268','Err0269','Err0270','Err0271','Err0272','Err0273','Err0274','Err0275','Err0276','Err0277','Err0278','Err0279','Err0280','Err0281','Err0282','Err0283','Err0284','Err0285','Err0286','Err0287','Err0288','Err0289','Err0290','Err0291','Err0292','Err0293','Err0294','Err0295','Err0296','Err0297','Err0298','Err0299','Err0300','Err0301','Err0302','Err0303','Err0304','Err0305','Err0306','Err0307','Err0308','Err0309','Err0310','Err0311','Err0312','Err0313','Err0314','Err0315','Err0316','Err0317','Err0318','Err0319','Err0320','Err0321','Err0322','Err0323','Err0324','Err0325','Err0326','Err0327','Err0328','Err0329','Err0330','Err0331','Err0332','Err0333','Err0334','Err0335','Err0336','Err0337','Err0338','Err0339','Err0340','Err0341','Err0342','Err0343','Err0344','Err0345','Err0346','Err0347','Err0348','Err0349','Err0350','Err0351','Err0352','Err0353','Err0354','Err0355','Err0356','Err0357','Err0358','Err0359','Err0360','Err0361','Err0362','Err0363','Err0364','Err0365','Err0366','Err0367','Err0368','Err0369','Err0370','Err0371','Err0372','Err0373','Err0374','Err0375','Err0376','Err0377','Err0378','Err0379','Err0380','Err0381','Err0382','Err0383','Err0384','Err0385','Err0386','Err0387','Err0388','Err0389','Err0390','Err0391','Err0392','Err0393','Err0394','Err0395','Err0396','Err0397','Err0398','Err0399','Err0400','Err0401','Err0402','Err0403','Err0404','Err0405','Err0406','Err0407','Err0408','Err0409','Err0410','Err0411','Err0412','Err0413','Err0414','Err0415','Err0416','Err0417','Err0418','Err0419','Err0420','Err0421','Err0422','Err0423','Err0424','Err0425','Err0426','Err0427','Err0428','Err0429','Err0430','Err0431','Err0432','Err0433','Err0434','Err0435','Err0436','Err0437','Err0438','Err0439','Err0440','Err0441','Err0442','Err0443','Err0444','Err0445','Err0446','Err0447','Err0448','Err0449','Err0450','Err0451','Err0452','Err0453','Err0454','Err0455','Err0456','Err0457','Err0458','Err0459','Err0460','Err0461','Err0462','Err0463','Err0464','Err0465','Err0466','Err0467','Err0468','Err0469','Err0470','Err0471','Err0472','Err0473','Err0474','Err0475','Err0476','Err0477','Err0478','Err0479','Err0480','Err0481','Err0482','Err0483','Err0484','Err0485','Err0486','Err0487','Err0488','Err0489','Err0490','Err0491','Err0492','Err0493','Err0494','Err0495','Err0496','Err0497','Err0498','Err0499','Err0500','Err0501','Err0502','Err0503','Err0504','Err0505','Err0506','Err0507','Err0508','Err0509','Err0510','Err0511','Err0512','Err0513','Err0514','Err0515','Err0516','Err0517','Err0518','Err0519','Err0520','Err0521','Err0522','Err0523','Err0524','Err0525','Err0526','Err0527','Err0528','Err0529','Err0530','Err0531','Err0532','Err0533','Err0534','Err0535','Err0536','Err0537','Err0538','Err0539','Err0540','Err0541','Err0542','Err0543','Err0544','Err0545','Err0546','Err0547','Err0548','Err0549','Err0550','Err0551','Err0552','Err0553','Err0554','Err0555','Err0556','Err0557','Err0558','Err0559','Err0560','Err0561','Err0562','Err0563','Err0564','Err0565','Err0566','Err0567','Err0568','Err0569','Err0570','Err0571','Err0572','Err0573','Err0574','Err0575','Err0576','Err0577','Err0578','Err0579','Err0580','Err0581','Err0582','Err0583','Err0584','Err0585','Err0586','Err0587','Err0588','Err0589','Err0590','Err0591','Err0592','Err0593','Err0594','Err0595','Err0596','Err0597','Err0598','Err0599','Err0600','Err0601','Err0602','Err0603','Err0604','Err0605','Err0606','Err0607','Err0608','Err0609','Err0610','Err0611','Err0612','Err0613','Err0614','Err0615','Err0616','Err0617','Err0618','Err0619','Err0620','Err0621','Err0622','Err0623','Err0624','Err0625','Err0626','Err0627','Err0628','Err0629','Err0630','Err0631','Err0632','Err0633','Err0634','Err0635','Err0636','Err0637','Err0638','Err0639','Err0640','Err0641','Err0642','Err0643','Err0644','Err0645','Err0646','Err0647','Err0648','Err0649','Err0650','Err0651','Err0652','Err0653','Err0654','Err0655','Err0656','Err0657','Err0658','Err0659','Err0660','Err0661','Err0662','Err0663','Err0664','Err0665','Err0666','Err0667','Err0668','Err0669','Err0670','Err0671','Err0672','Err0673','Err0674','Err0675','Err0676','Err0677','Err0678','Err0679','Err0680','Err0681','Err0682','Err0683','Err0684','Err0685','Err0686','Err0687','Err0688','Err0689','Err0690','Err0691','Err0692','Err0693','Err0694','Err0695','Err0696','Err0697','Err0698','Err0699','Err0700','Err0701','Err0702','Err0703','Err0704','Err0705','Err0706','Err0707','Err0708','Err0709','Err0710','Err0711','Err0712','Err0713','Err0714','Err0715','Err0716','Err0717','Err0718','Err0719','Err0720','Err0721','Err0722','Err0723','Err0724','Err0725','Err0726','Err0727','Err0728','Err0729','Err0730','Err0731','Err0732','Err0733','Err0734','Err0735','Err0736','Err0737','Err0738','Err0739','Err0740','Err0741','Err0742','Err0743','Err0744','Err0745','Err0746','Err0747','Err0748','Err0749','Err0750','Err0751','Err0752','Err0753','Err0754','Err0755','Err0756','Err0757','Err0758','Err0759','Err0760','Err0761','Err0762','Err0763','Err0764','Err0765','Err0766','Err0767','Err0768','Err0769','Err0770','Err0771','Err0772','Err0773','Err0774','Err0775','Err0776','Err0777','Err0778','Err0779','Err0780','Err0781','Err0782','Err0783','Err0784','Err0785','Err0786','Err0787','Err0788','Err0789','Err0790','Err0791','Err0792','Err0793','Err0794','Err0795','Err0796','Err0797','Err0798','Err0799','Err0800','Err0801','Err0802','Err0803','Err0804','Err0805','Err0806','Err0807','Err0808','Err0809','Err0810','Err0811','Err0812','Err0813','Err0814','Err0815','Err0816','Err0817','Err0818','Err0819','Err0820','Err0821','Err0822','Err0823','Err0824','Err0825','Err0826','Err0827','Err0828','Err0829','Err0830','Err0831','Err0832','Err0833','Err0834','Err0835','Err0836','Err0837','Err0838','Err0839','Err0840','Err0841','Err0842','Err0843','Err0844','Err0845','Err0846','Err0847','Err0848','Err0849','Err0850','Err0851','Err0852','Err0853','Err0854','Err0855','Err0856','Err0857','Err0858','Err0859','Err0860','Err0861','Err0862','Err0863','Err0864','Err0865','Err0866','Err0867','Err0868','Err0869','Err0870','Err0871','Err0872','Err0873','Err0874','Err0875','Err0876','Err0877','Err0878','Err0879','Err0880','Err0881','Err0882','Err0883','Err0884','Err0885','Err0886','Err0887','Err0888','Err0889','Err0890','Err0891','Err0892','Err0893','Err0894','Err0895','Err0896','Err0897','Err0898','Err0899','Err0900','Err0901','Err0902','Err0903','Err0904','Err0905','Err0906','Err0907','Err0908','Err0909','Err0910','Err0911','Err0912','Err0913','Err0914','Err0915','Err0916','Err0917','Err0918','Err0919','Err0920','Err0921','Err0922','Err0923','Err0924','Err0925','Err0926','Err0927','Err0928','Err0929','Err0930','Err0931','Err0932','Err0933','Err0934','Err0935','Err0936','Err0937','Err0938','Err0939','Err0940','Err0941','Err0942','Err0943','Err0944','Err0945','Err0946','Err0947','Err0948','Err0949','Err0950','Err0951','Err0952','Err0953','Err0954','Err0955','Err0956','Err0957','Err0958','Err0959','Err0960','Err0961','Err0962','Err0963','Err0964','Err0965','Err0966','Err0967','Err0968','Err0969','Err0970','Err0971','Err0972','Err0973','Err0974','Err0975','Err0976','Err0977','Err0978','Err0979','Err0980','Err0981','Err0982','Err0983','Err0984','Err0985','Err0986','Err0987','Err0988','Err0989','Err0990','Err0991','Err0992','Err0993','Err0994','Err0995','Err0996','Err0997','Err0998','Err0999','Err1000','Err1001','Err1002','Err1003','Err1004','Err1005','Err1006','Err1007','Err1008','Err1009','Err1010','Err1011','Err1012','Err1013','Err1014','Err1015','Err1016','Err1017','Err1018','Err1019','Err1020','Err1021','Err1022','Err1023','Err1024']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      catch { 'Busy' | 'Err0000' | 'Err0001' | 'Err0002' | 'Err0003' | 'Err0004' | 'Err0005' | 'Err0006' | 'Err0007' | 'Err0008' | 'Err0009' | 'Err0010' | 'Err0011' | 'Err0012' | 'Err0013' | 'Err0014' | 'Err0015' | 'Err0016' | 'Err0017' | 'Err0018' | 'Err0019' | 'Err0020' | 'Err0021' | 'Err0022' | 'Err0023' | 'Err0024' | 'Err0025' | 'Err0026' | 'Err0027' | 'Err0028' | 'Err0029' | 'Err0030' | 'Err0031' | 'Err0032' | 'Err0033' | 'Err0034' | 'Err0035' | 'Err0036' | 'Err0037' | 'Err0038' | 'Err0039' | 'Err0040' | 'Err0041' | 'Err0042' | 'Err0043' | 'Err0044' | 'Err0045' | 'Err0046' | 'Err0047' | 'Err0048' | 'Err0049' | 'Err0050' | 'Err0051' | 'Err0052' | 'Err0053' | 'Err0054' | 'Err0055' | 'Err0056' | 'Err0057' | 'Err0058' | 'Err0059' | 'Err0060' | 'Err0061' | 'Err0062' | 'Err0063' | 'Err0064' | 'Err0065' | 'Err0066' | 'Err0067' | 'Err0068' | 'Err0069' | 'Err0070' | 'Err0071' | 'Err0072' | 'Err0073' | 'Err0074' | 'Err0075' | 'Err0076' | 'Err0077' | 'Err0078' | 'Err0079' | 'Err0080' | 'Err0081' | 'Err0082' | 'Err0083' | 'Err0084' | 'Err0085' | 'Err0086' | 'Err0087' | 'Err0088' | 'Err0089' | 'Err0090' | 'Err0091' | 'Err0092' | 'Err0093' | 'Err0094' | 'Err0095' | 'Err0096' | 'Err0097' | 'Err0098' | 'Err0099' | 'Err0100' | 'Err0101' | 'Err0102' | 'Err0103' | 'Err0104' | 'Err0105' | 'Err0106' | 'Err0107' | 'Err0108' | 'Err0109' | 'Err0110' | 'Err0111' | 'Err0112' | 'Err0113' | 'Err0114' | 'Err0115' | 'Err0116' | 'Err0117' | 'Err0118' | 'Err0119' | 'Err0120' | 'Err0121' | 'Err0122' | 'Err0123' | 'Err0124' | 'Err0125' | 'Err0126' | 'Err0127' | 'Err0128' | 'Err0129' | 'Err0130' | 'Err0131' | 'Err0132' | 'Err0133' | 'Err0134' | 'Err0135' | 'Err0136' | 'Err0137' | 'Err0138' | 'Err0139' | 'Err0140' | 'Err0141' | 'Err0142' | 'Err0143' | 'Err0144' | 'Err0145' | 'Err0146' | 'Err0147' | 'Err0148' | 'Err0149' | 'Err0150' | 'Err0151' | 'Err0152' | 'Err0153' | 'Err0154' | 'Err0155' | 'Err0156' | 'Err0157' | 'Err0158' | 'Err0159' | 'Err0160' | 'Err0161' | 'Err0162' | 'Err0163' | 'Err0164' | 'Err0165' | 'Err0166' | 'Err0167' | 'Err0168' | 'Err0169' | 'Err0170' | 'Err0171' | 'Err0172' | 'Err0173' | 'Err0174' | 'Err0175' | 'Err0176' | 'Err0177' | 'Err0178' | 'Err0179' | 'Err0180' | 'Err0181' | 'Err0182' | 'Err0183' | 'Err0184' | 'Err0185' | 'Err0186' | 'Err0187' | 'Err0188' | 'Err0189' | 'Err0190' | 'Err0191' | 'Err0192' | 'Err0193' | 'Err0194' | 'Err0195' | 'Err0196' | 'Err0197' | 'Err0198' | 'Err0199' | 'Err0200' | 'Err0201' | 'Err0202' | 'Err0203' | 'Err0204' | 'Err0205' | 'Err0206' | 'Err0207' | 'Err0208' | 'Err0209' | 'Err0210' | 'Err0211' | 'Err0212' | 'Err0213' | 'Err0214' | 'Err0215' | 'Err0216' | 'Err0217' | 'Err0218' | 'Err0219' | 'Err0220' | 'Err0221' | 'Err0222' | 'Err0223' | 'Err0224' | 'Err0225' | 'Err0226' | 'Err0227' | 'Err0228' | 'Err0229' | 'Err0230' | 'Err0231' | 'Err0232' | 'Err0233' | 'Err0234' | 'Err0235' | 'Err0236' | 'Err0237' | 'Err0238' | 'Err0239' | 'Err0240' | 'Err0241' | 'Err0242' | 'Err0243' | 'Err0244' | 'Err0245' | 'Err0246' | 'Err0247' | 'Err0248' | 'Err0249' | 'Err0250' | 'Err0251' | 'Err0252' | 'Err0253' | 'Err0254' | 'Err0255' | 'Err0256' | 'Err0257' | 'Err0258' | 'Err0259' | 'Err0260' | 'Err0261' | 'Err0262' | 'Err0263' | 'Err0264' | 'Err0265' | 'Err0266' | 'Err0267' | 'Err0268' | 'Err0269' | 'Err0270' | 'Err0271' | 'Err0272' | 'Err0273' | 'Err0274' | 'Err0275' | 'Err0276' | 'Err0277' | 'Err0278' | 'Err0279' | 'Err0280' | 'Err0281' | 'Err0282' | 'Err0283' | 'Err0284' | 'Err0285' | 'Err0286' | 'Err0287' | 'Err0288' | 'Err0289' | 'Err0290' | 'Err0291' | 'Err0292' | 'Err0293' | 'Err0294' | 'Err0295' | 'Err0296' | 'Err0297' | 'Err0298' | 'Err0299' | 'Err0300' | 'Err0301' | 'Err0302' | 'Err0303' | 'Err0304' | 'Err0305' | 'Err0306' | 'Err0307' | 'Err0308' | 'Err0309' | 'Err0310' | 'Err0311' | 'Err0312' | 'Err0313' | 'Err0314' | 'Err0315' | 'Err0316' | 'Err0317' | 'Err0318' | 'Err0319' | 'Err0320' | 'Err0321' | 'Err0322' | 'Err0323' | 'Err0324' | 'Err0325' | 'Err0326' | 'Err0327' | 'Err0328' | 'Err0329' | 'Err0330' | 'Err0331' | 'Err0332' | 'Err0333' | 'Err0334' | 'Err0335' | 'Err0336' | 'Err0337' | 'Err0338' | 'Err0339' | 'Err0340' | 'Err0341' | 'Err0342' | 'Err0343' | 'Err0344' | 'Err0345' | 'Err0346' | 'Err0347' | 'Err0348' | 'Err0349' | 'Err0350' | 'Err0351' | 'Err0352' | 'Err0353' | 'Err0354' | 'Err0355' | 'Err0356' | 'Err0357' | 'Err0358' | 'Err0359' | 'Err0360' | 'Err0361' | 'Err0362' | 'Err0363' | 'Err0364' | 'Err0365' | 'Err0366' | 'Err0367' | 'Err0368' | 'Err0369' | 'Err0370' | 'Err0371' | 'Err0372' | 'Err0373' | 'Err0374' | 'Err0375' | 'Err0376' | 'Err0377' | 'Err0378' | 'Err0379' | 'Err0380' | 'Err0381' | 'Err0382' | 'Err0383' | 'Err0384' | 'Err0385' | 'Err0386' | 'Err0387' | 'Err0388' | 'Err0389' | 'Err0390' | 'Err0391' | 'Err0392' | 'Err0393' | 'Err0394' | 'Err0395' | 'Err0396' | 'Err0397' | 'Err0398' | 'Err0399' | 'Err0400' | 'Err0401' | 'Err0402' | 'Err0403' | 'Err0404' | 'Err0405' | 'Err0406' | 'Err0407' | 'Err0408' | 'Err0409' | 'Err0410' | 'Err0411' | 'Err0412' | 'Err0413' | 'Err0414' | 'Err0415' | 'Err0416' | 'Err0417' | 'Err0418' | 'Err0419' | 'Err0420' | 'Err0421' | 'Err0422' | 'Err0423' | 'Err0424' | 'Err0425' | 'Err0426' | 'Err0427' | 'Err0428' | 'Err0429' | 'Err0430' | 'Err0431' | 'Err0432' | 'Err0433' | 'Err0434' | 'Err0435' | 'Err0436' | 'Err0437' | 'Err0438' | 'Err0439' | 'Err0440' | 'Err0441' | 'Err0442' | 'Err0443' | 'Err0444' | 'Err0445' | 'Err0446' | 'Err0447' | 'Err0448' | 'Err0449' | 'Err0450' | 'Err0451' | 'Err0452' | 'Err0453' | 'Err0454' | 'Err0455' | 'Err0456' | 'Err0457' | 'Err0458' | 'Err0459' | 'Err0460' | 'Err0461' | 'Err0462' | 'Err0463' | 'Err0464' | 'Err0465' | 'Err0466' | 'Err0467' | 'Err0468' | 'Err0469' | 'Err0470' | 'Err0471' | 'Err0472' | 'Err0473' | 'Err0474' | 'Err0475' | 'Err0476' | 'Err0477' | 'Err0478' | 'Err0479' | 'Err0480' | 'Err0481' | 'Err0482' | 'Err0483' | 'Err0484' | 'Err0485' | 'Err0486' | 'Err0487' | 'Err0488' | 'Err0489' | 'Err0490' | 'Err0491' | 'Err0492' | 'Err0493' | 'Err0494' | 'Err0495' | 'Err0496' | 'Err0497' | 'Err0498' | 'Err0499' | 'Err0500' | 'Err0501' | 'Err0502' | 'Err0503' | 'Err0504' | 'Err0505' | 'Err0506' | 'Err0507' | 'Err0508' | 'Err0509' | 'Err0510' | 'Err0511' | 'Err0512' | 'Err0513' | 'Err0514' | 'Err0515' | 'Err0516' | 'Err0517' | 'Err0518' | 'Err0519' | 'Err0520' | 'Err0521' | 'Err0522' | 'Err0523' | 'Err0524' | 'Err0525' | 'Err0526' | 'Err0527' | 'Err0528' | 'Err0529' | 'Err0530' | 'Err0531' | 'Err0532' | 'Err0533' | 'Err0534' | 'Err0535' | 'Err0536' | 'Err0537' | 'Err0538' | 'Err0539' | 'Err0540' | 'Err0541' | 'Err0542' | 'Err0543' | 'Err0544' | 'Err0545' | 'Err0546' | 'Err0547' | 'Err0548' | 'Err0549' | 'Err0550' | 'Err0551' | 'Err0552' | 'Err0553' | 'Err0554' | 'Err0555' | 'Err0556' | 'Err0557' | 'Err0558' | 'Err0559' | 'Err0560' | 'Err0561' | 'Err0562' | 'Err0563' | 'Err0564' | 'Err0565' | 'Err0566' | 'Err0567' | 'Err0568' | 'Err0569' | 'Err0570' | 'Err0571' | 'Err0572' | 'Err0573' | 'Err0574' | 'Err0575' | 'Err0576' | 'Err0577' | 'Err0578' | 'Err0579' | 'Err0580' | 'Err0581' | 'Err0582' | 'Err0583' | 'Err0584' | 'Err0585' | 'Err0586' | 'Err0587' | 'Err0588' | 'Err0589' | 'Err0590' | 'Err0591' | 'Err0592' | 'Err0593' | 'Err0594' | 'Err0595' | 'Err0596' | 'Err0597' | 'Err0598' | 'Err0599' | 'Err0600' | 'Err0601' | 'Err0602' | 'Err0603' | 'Err0604' | 'Err0605' | 'Err0606' | 'Err0607' | 'Err0608' | 'Err0609' | 'Err0610' | 'Err0611' | 'Err0612' | 'Err0613' | 'Err0614' | 'Err0615' | 'Err0616' | 'Err0617' | 'Err0618' | 'Err0619' | 'Err0620' | 'Err0621' | 'Err0622' | 'Err0623' | 'Err0624' | 'Err0625' | 'Err0626' | 'Err0627' | 'Err0628' | 'Err0629' | 'Err0630' | 'Err0631' | 'Err0632' | 'Err0633' | 'Err0634' | 'Err0635' | 'Err0636' | 'Err0637' | 'Err0638' | 'Err0639' | 'Err0640' | 'Err0641' | 'Err0642' | 'Err0643' | 'Err0644' | 'Err0645' | 'Err0646' | 'Err0647' | 'Err0648' | 'Err0649' | 'Err0650' | 'Err0651' | 'Err0652' | 'Err0653' | 'Err0654' | 'Err0655' | 'Err0656' | 'Err0657' | 'Err0658' | 'Err0659' | 'Err0660' | 'Err0661' | 'Err0662' | 'Err0663' | 'Err0664' | 'Err0665' | 'Err0666' | 'Err0667' | 'Err0668' | 'Err0669' | 'Err0670' | 'Err0671' | 'Err0672' | 'Err0673' | 'Err0674' | 'Err0675' | 'Err0676' | 'Err0677' | 'Err0678' | 'Err0679' | 'Err0680' | 'Err0681' | 'Err0682' | 'Err0683' | 'Err0684' | 'Err0685' | 'Err0686' | 'Err0687' | 'Err0688' | 'Err0689' | 'Err0690' | 'Err0691' | 'Err0692' | 'Err0693' | 'Err0694' | 'Err0695' | 'Err0696' | 'Err0697' | 'Err0698' | 'Err0699' | 'Err0700' | 'Err0701' | 'Err0702' | 'Err0703' | 'Err0704' | 'Err0705' | 'Err0706' | 'Err0707' | 'Err0708' | 'Err0709' | 'Err0710' | 'Err0711' | 'Err0712' | 'Err0713' | 'Err0714' | 'Err0715' | 'Err0716' | 'Err0717' | 'Err0718' | 'Err0719' | 'Err0720' | 'Err0721' | 'Err0722' | 'Err0723' | 'Err0724' | 'Err0725' | 'Err0726' | 'Err0727' | 'Err0728' | 'Err0729' | 'Err0730' | 'Err0731' | 'Err0732' | 'Err0733' | 'Err0734' | 'Err0735' | 'Err0736' | 'Err0737' | 'Err0738' | 'Err0739' | 'Err0740' | 'Err0741' | 'Err0742' | 'Err0743' | 'Err0744' | 'Err0745' | 'Err0746' | 'Err0747' | 'Err0748' | 'Err0749' | 'Err0750' | 'Err0751' | 'Err0752' | 'Err0753' | 'Err0754' | 'Err0755' | 'Err0756' | 'Err0757' | 'Err0758' | 'Err0759' | 'Err0760' | 'Err0761' | 'Err0762' | 'Err0763' | 'Err0764' | 'Err0765' | 'Err0766' | 'Err0767' | 'Err0768' | 'Err0769' | 'Err0770' | 'Err0771' | 'Err0772' | 'Err0773' | 'Err0774' | 'Err0775' | 'Err0776' | 'Err0777' | 'Err0778' | 'Err0779' | 'Err0780' | 'Err0781' | 'Err0782' | 'Err0783' | 'Err0784' | 'Err0785' | 'Err0786' | 'Err0787' | 'Err0788' | 'Err0789' | 'Err0790' | 'Err0791' | 'Err0792' | 'Err0793' | 'Err0794' | 'Err0795' | 'Err0796' | 'Err0797' | 'Err0798' | 'Err0799' | 'Err0800' | 'Err0801' | 'Err0802' | 'Err0803' | 'Err0804' | 'Err0805' | 'Err0806' | 'Err0807' | 'Err0808' | 'Err0809' | 'Err0810' | 'Err0811' | 'Err0812' | 'Err0813' | 'Err0814' | 'Err0815' | 'Err0816' | 'Err0817' | 'Err0818' | 'Err0819' | 'Err0820' | 'Err0821' | 'Err0822' | 'Err0823' | 'Err0824' | 'Err0825' | 'Err0826' | 'Err0827' | 'Err0828' | 'Err0829' | 'Err0830' | 'Err0831' | 'Err0832' | 'Err0833' | 'Err0834' | 'Err0835' | 'Err0836' | 'Err0837' | 'Err0838' | 'Err0839' | 'Err0840' | 'Err0841' | 'Err0842' | 'Err0843' | 'Err0844' | 'Err0845' | 'Err0846' | 'Err0847' | 'Err0848' | 'Err0849' | 'Err0850' | 'Err0851' | 'Err0852' | 'Err0853' | 'Err0854' | 'Err0855' | 'Err0856' | 'Err0857' | 'Err0858' | 'Err0859' | 'Err0860' | 'Err0861' | 'Err0862' | 'Err0863' | 'Err0864' | 'Err0865' | 'Err0866' | 'Err0867' | 'Err0868' | 'Err0869' | 'Err0870' | 'Err0871' | 'Err0872' | 'Err0873' | 'Err0874' | 'Err0875' | 'Err0876' | 'Err0877' | 'Err0878' | 'Err0879' | 'Err0880' | 'Err0881' | 'Err0882' | 'Err0883' | 'Err0884' | 'Err0885' | 'Err0886' | 'Err0887' | 'Err0888' | 'Err0889' | 'Err0890' | 'Err0891' | 'Err0892' | 'Err0893' | 'Err0894' | 'Err0895' | 'Err0896' | 'Err0897' | 'Err0898' | 'Err0899' | 'Err0900' | 'Err0901' | 'Err0902' | 'Err0903' | 'Err0904' | 'Err0905' | 'Err0906' | 'Err0907' | 'Err0908' | 'Err0909' | 'Err0910' | 'Err0911' | 'Err0912' | 'Err0913' | 'Err0914' | 'Err0915' | 'Err0916' | 'Err0917' | 'Err0918' | 'Err0919' | 'Err0920' | 'Err0921' | 'Err0922' | 'Err0923' | 'Err0924' | 'Err0925' | 'Err0926' | 'Err0927' | 'Err0928' | 'Err0929' | 'Err0930' | 'Err0931' | 'Err0932' | 'Err0933' | 'Err0934' | 'Err0935' | 'Err0936' | 'Err0937' | 'Err0938' | 'Err0939' | 'Err0940' | 'Err0941' | 'Err0942' | 'Err0943' | 'Err0944' | 'Err0945' | 'Err0946' | 'Err0947' | 'Err0948' | 'Err0949' | 'Err0950' | 'Err0951' | 'Err0952' | 'Err0953' | 'Err0954' | 'Err0955' | 'Err0956' | 'Err0957' | 'Err0958' | 'Err0959' | 'Err0960' | 'Err0961' | 'Err0962' | 'Err0963' | 'Err0964' | 'Err0965' | 'Err0966' | 'Err0967' | 'Err0968' | 'Err0969' | 'Err0970' | 'Err0971' | 'Err0972' | 'Err0973' | 'Err0974' | 'Err0975' | 'Err0976' | 'Err0977' | 'Err0978' | 'Err0979' | 'Err0980' | 'Err0981' | 'Err0982' | 'Err0983' | 'Err0984' | 'Err0985' | 'Err0986' | 'Err0987' | 'Err0988' | 'Err0989' | 'Err0990' | 'Err0991' | 'Err0992' | 'Err0993' | 'Err0994' | 'Err0995' | 'Err0996' | 'Err0997' | 'Err0998' | 'Err0999' | 'Err1000' | 'Err1001' | 'Err1002' | 'Err1003' | 'Err1004' | 'Err1005' | 'Err1006' | 'Err1007' | 'Err1008' | 'Err1009' | 'Err1010' | 'Err1011' | 'Err1012' | 'Err1013' | 'Err1014' | 'Err1015' | 'Err1016' | 'Err1017' | 'Err1018' | 'Err1019' | 'Err1020' | 'Err1021' | 'Err1022' | 'Err1023' | 'Err1024' => rethrow }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_18: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick()}\nflow f for c.enter {concurrency {conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_19: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done']] machine M {counter n:Int(0..127) = 126 'Open' -> 'Open' on tick {n += 1}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_20: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done']] machine M {counter n:Int(0..127) = 127 'Open' -> 'Open' on tick {n += 1}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_21: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    ...debit,\n    relaxed_by: [clock_ok, debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_22: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port get(){returns {ok:Bool}} port take(x:Bool)}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:let b=c.get() q:c.take(b) return ok()}}\n"}"#;

const SOURCE_23: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[rank:1] lock low [rank:2] lock high\ncomponent c {port enter() port other() port tick() [acquires:[low,high],releases:[high,low]] port both()}\nflow f for c.enter {concurrency {conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.both() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {lock(high){a:c.tick() b:c.tick()} return ok()}}\n"}"#;

const SOURCE_24: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:true] lock gate\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){a:c.tick() lock(gate){b:c.tick()} c1:c.tick()} lock(gate){d:c.tick()} return ok()}}\n"}"#;

const SOURCE_25: &str = r#"{"a.faro":"namespace A\nrelaxations { r:\"The second actor completes.\" }\n[allow_open_on_err:true] obligation O\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {\n port run() port peer() port tick()\n [stored_in:db.t.status,states:['Open','Done']] machine M {['Open','Done'] -> 'Done' on change}\n [writes:[db.t]] port change(){returns {ok:void creates [O]}}\n [reads:[db.t]] port read_it()\n port clean(){returns {ok:void discharges [O]}}\n}\n[check:on_flow_exit] invariant closed {!obligation.active(O)}\n[normative,enforces:[closed]] flow f for c.run {concurrency {conflicts:[g],without_relaxations:[r],crash_model:none(relaxed_by:r)}\n steps {t:transaction(db){w:c.change() q:c.read_it()} x:c.clean() return ok()}}\nflow g for c.peer {concurrency {conflicts:[f],crash_model:none(relaxed_by:r)} steps {a:c.tick() return ok()}}\n"}"#;

const SOURCE_26: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy','Other']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit(b:Bool) {\n    returns {\n      ok: void\n      env_err: ['Busy','Other']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      choose: store.read_row() if input.b {goto second} else {goto tail}\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      catch { 'Busy' => rethrow 'Other' => rethrow }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_27: &str = r#"{"a.faro":"namespace A\nrelaxations { r:\"First inhibitor.\" s:\"Second inhibitor.\" }\ncomponent c {port run() port other() port tick()\n [states:['Ready','Expired']] machine M {\n [unless_relaxed_by:[r,s]] expire:'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts:[g],relaxed_by:[r]} steps {a:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],relaxed_by:[s]} steps {b:c.tick() return ok()}}\n"}"#;

const SOURCE_28: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port try_once(){returns {ok:void,logic_err:['Busy']}} port next_one()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.try_once() catch {'Busy'=>goto b} b:c.next_one() if a.outcome == 'Busy' {return ok()} else {return ok()}}}\n"}"#;

const SOURCE_29: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_30: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:serializable(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:c.write_y() b:c.read_y()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_31: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port oversize(){returns {ok:Int(2..1)}} port tick() port partial(x:Int(1..1))}\nflow f for c.enter {concurrency {conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.partial(0) b:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:let n=c.oversize() b:c.tick() return ok()}}\n"}"#;

const SOURCE_32: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done']] machine M {counter n:Int(0..127) = 0 'Open' -> 'Open' on tick {n -= 1}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_33: &str = r#"{"a.faro":"namespace A\ncomponent c {port run()}\n"}"#;

const SOURCE_34: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick()}\nflow f for c.enter {concurrency {conflicts:[g],max_actors:170141183460469231731687303715884105728,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_35: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done'],instances:170141183460469231731687303715884105728] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_36: &str = r#"{"a.faro":"namespace A\nrelaxations { r:\"First inhibitor.\" s:\"Second inhibitor.\" }\ncomponent c {port run() port other() port tick()\n [states:['Ready','Expired'],instances:2] machine M {\n [unless_relaxed_by:[r,s]] expire:'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts:[g],relaxed_by:[]} steps {a:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],relaxed_by:[]} steps {b:c.tick() return ok()}}\n"}"#;

const SOURCE_37: &str = r#"{"app/z3probe.faro":"namespace App::Z3Probe\npub component math {\n  [pure]\n  pub port parity(x: Int(0..10)) {\n    returns {\n      ok: { a: Int(0..10), b: Int(0..10) },\n    }\n    ensures: result.a + result.b == input.x && result.a - result.b == 1\n  }\n}\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_38: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [writes:[db.t]] port tick(){returns {ok:void when true,logic_err:['No' when false],env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() catch {'No'=>return ok() 'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_39: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [writes:[db.t]] port tick(){returns {ok:void when false,logic_err:['No' when false],env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() catch {'No'=>return ok() 'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_40: &str = r#"{"a.faro":"namespace A\nextern fn flag() -> Bool\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run(x:Int(1..1)) [writes:[db.t]] port tick(x:Int){returns {ok:void when flag(),logic_err:['No' when false],env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick(input.x) catch {'No'=>return ok() 'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_41: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done']] machine M {counter n:Int(0..128) = 127 'Open' -> 'Open' on tick {n += 1}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_42: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() port take(x:Int(1..10))}\n[check:always] invariant safe {true} [enforces:[safe]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if false {goto b} else {return ok()} b:c.take(1) return ok()}}\n"}"#;

const SOURCE_43: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_44: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\nlock gate component c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.tick()} return ok()}}\n"}"#;

const SOURCE_45: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_46: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_47: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() machine M {'Open' -> 'Done' on timer(end_tick) ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_48: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done'],absent:'Unseen'] machine M { ['Unseen','Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_49: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done'],absent:'Unseen',initial:'Unseen'] machine M { ['Unseen','Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_50: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() port tick() [states:['Open','Done'],absent:5] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_51: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() port tick() [states:['Open','Done'],initial:'Lost'] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_52: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() port tick() [states:['Open']] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_53: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[commit_outcome:known_rollback,consistency:strong(relaxed_by:nc)] datastore db:kv {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [stored_in:db.t.status,states:['Open','Done']] machine M {'Open' -> 'Done' on update} [writes:[db.t],without_relaxations:[nc]] port update(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.update() catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_54: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[commit_outcome:known_rollback] datastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [stored_in:db.t.status,states:['Open','Done']] machine M {'Open' -> 'Done' on update} [writes:[db.t],without_relaxations:[nc]] port update(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.update() catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_55: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done'],absent:'Unseen',initial:'Done'] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_56: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done']] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_57: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [reads:[db.t]] port read_it(){returns {ok:Int(1..1)}} [reads:[db.t]] port next_one(){returns {ok:void,env_err:['Busy']}} port take(x:Int(1..1))}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:let v=c.read_it() b:c.next_one()} catch {'Busy'=>goto after} after:c.take(v) return ok()}}\n"}"#;

const SOURCE_58: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [stored_in:db.t.status,states:['Open','Done']] machine M {'Open' -> 'Done' on change} [writes:[db.t]] port change(){returns {ok:Int(1..1),env_err:['Busy']}} [reads:[db.t]] port tail() port take(x:Int(1..1))}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){a:let v=c.change() q:c.tail()} catch {'Busy'=>goto after} after:c.take(v) return ok()}}\n"}"#;

const SOURCE_59: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [writes:[db.t]] port tick() port tail() [states:['Open','Done'],stored_in:db.t.status] machine M { 'Open' -> 'Done' on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {t:transaction(db){s:c.tick() goto after}  after:c.tail() return ok()}}\n"}"#;

const SOURCE_60: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [writes:[db.t]] port tick() port tail() [states:['Open','Done'],stored_in:db.t.status] machine M { 'Open' -> 'Done' on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {t:transaction(db){s:c.tick() } goto after after:c.tail() return ok()}}\n"}"#;

const SOURCE_61: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_62: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done'],initial:'Done'] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_63: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => rethrow }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_64: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done'],instances:1] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_65: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done'],instances:170141183460469231731687303715884105727] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_66: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done'],instances:2] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_67: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done'],instances:3] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_68: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[commit_outcome:known_rollback(relaxed_by:nc),consistency:strong(relaxed_by:nc)] datastore db:kv {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [stored_in:db.t.status,states:['Open','Done']] machine M {'Open' -> 'Done' on update} [writes:[db.t]] port update(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.update() catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_69: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:kv {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [writes:[db.t]] port update()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){a:c.update() b:c.update()} return ok()}}\n"}"#;

const SOURCE_70: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:kv {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [stored_in:db.t.status,states:['Open','Done']] machine M {'Open' -> 'Done' on update} [writes:[db.t]] port update(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.update() catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_71: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[isolation:read_committed] datastore db:kv {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [stored_in:db.t.status,states:['Open','Done']] machine M {'Open' -> 'Done' on update} [writes:[db.t],without_relaxations:[nc]] port update(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.update() catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_72: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[commit_outcome:known_rollback(relaxed_by:nc),consistency:strong(relaxed_by:nc)] datastore db:kv {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [stored_in:db.t.status,states:['Open','Done']] machine M {'Open' -> 'Done' on update} [writes:[db.t],without_relaxations:[nc]] port update(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.update() catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_73: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() port tick() [states:['Open','Done'],stored_in:db.t.unknown] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_74: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() port tick() [states:['Open','Done'],per:db.t.unknown] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_75: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\nobligation O\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy' creates [O]]\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_76: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ndatastore other:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [writes:[db.t,other.t]] port change(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){w:c.change()} catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_77: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: []\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_78: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){transaction(db){s:c.tick()}} return ok()}}\n"}"#;

const SOURCE_79: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\nobligation O0\nobligation O1\nobligation O2\nobligation O3\nobligation O4\nobligation O5\nobligation O6\nobligation O7\nobligation O8\nobligation O9\nobligation O10\nobligation O11\nobligation O12\nobligation O13\nobligation O14\nobligation O15\nobligation O16\nobligation O17\nobligation O18\nobligation O19\nobligation O20\nobligation O21\nobligation O22\nobligation O23\nobligation O24\nobligation O25\nobligation O26\nobligation O27\nobligation O28\nobligation O29\nobligation O30\nobligation O31\nobligation O32\nobligation O33\nobligation O34\nobligation O35\nobligation O36\nobligation O37\nobligation O38\nobligation O39\nobligation O40\nobligation O41\nobligation O42\nobligation O43\nobligation O44\nobligation O45\nobligation O46\nobligation O47\nobligation O48\nobligation O49\nobligation O50\nobligation O51\nobligation O52\nobligation O53\nobligation O54\nobligation O55\nobligation O56\nobligation O57\nobligation O58\nobligation O59\nobligation O60\nobligation O61\nobligation O62\ncomponent c {port run() port tick(){returns {ok:void creates [O0,O1,O2,O3,O4,O5,O6,O7,O8,O9,O10,O11,O12,O13,O14,O15,O16,O17,O18,O19,O20,O21,O22,O23,O24,O25,O26,O27,O28,O29,O30,O31,O32,O33,O34,O35,O36,O37,O38,O39,O40,O41,O42,O43,O44,O45,O46,O47,O48,O49,O50,O51,O52,O53,O54,O55,O56,O57,O58,O59,O60,O61,O62]}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() return ok()}}\n"}"#;

const SOURCE_80: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\nobligation O0\nobligation O1\nobligation O2\nobligation O3\nobligation O4\nobligation O5\nobligation O6\nobligation O7\nobligation O8\nobligation O9\nobligation O10\nobligation O11\nobligation O12\nobligation O13\nobligation O14\nobligation O15\nobligation O16\nobligation O17\nobligation O18\nobligation O19\nobligation O20\nobligation O21\nobligation O22\nobligation O23\nobligation O24\nobligation O25\nobligation O26\nobligation O27\nobligation O28\nobligation O29\nobligation O30\nobligation O31\nobligation O32\nobligation O33\nobligation O34\nobligation O35\nobligation O36\nobligation O37\nobligation O38\nobligation O39\nobligation O40\nobligation O41\nobligation O42\nobligation O43\nobligation O44\nobligation O45\nobligation O46\nobligation O47\nobligation O48\nobligation O49\nobligation O50\nobligation O51\nobligation O52\nobligation O53\nobligation O54\nobligation O55\nobligation O56\nobligation O57\nobligation O58\nobligation O59\nobligation O60\nobligation O61\nobligation O62\nobligation O63\ncomponent c {port run() port tick(){returns {ok:void creates [O0,O1,O2,O3,O4,O5,O6,O7,O8,O9,O10,O11,O12,O13,O14,O15,O16,O17,O18,O19,O20,O21,O22,O23,O24,O25,O26,O27,O28,O29,O30,O31,O32,O33,O34,O35,O36,O37,O38,O39,O40,O41,O42,O43,O44,O45,O46,O47,O48,O49,O50,O51,O52,O53,O54,O55,O56,O57,O58,O59,O60,O61,O62,O63]}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() return ok()}}\n"}"#;

const SOURCE_81: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_82: &str = r#"{"a.faro":"namespace A\ncomponent c { machine M = fake::two_phase_lease(reserve: hold(empty_err: 'Oops')) }\n"}"#;

const SOURCE_83: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nobligation O\ncomponent c {port run() port create_before(){returns {ok:void creates [O]}} [writes:[db.t]] port change(){returns {ok:void discharges [O]}} [reads:[db.t]] port tail(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.create_before() transaction(db){b:c.change() q:c.tail()} catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_84: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[commit_outcome:known_rollback(relaxed_by:nc)] datastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [stored_in:db.t.status,states:['Open','Done']] machine M {'Open' -> 'Done' on update} [writes:[db.t]] port update(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.update() catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_85: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [stored_in:db.t.status,states:['Open','Done']] machine M {'Open' -> 'Done' on update} [writes:[db.t]] port update(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.update() catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_86: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[commit_outcome:known_rollback(relaxed_by:nc)] datastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [stored_in:db.t.status,states:['Open','Done']] machine M {'Open' -> 'Done' on update} [writes:[db.t],without_relaxations:[nc]] port update(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.update() catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_87: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Done','Open']] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_88: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [writes:[db.t]] port tick() [reads:[db.t]] port tail(){returns {ok:void,env_err:['Busy']}} [per:global,states:['Open','Done']] machine M {counter n:Int(0..1) = 0 'Open' -> 'Done' on tick {n += 1}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {t:transaction(db){w:c.tick() q:c.tail()} catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_89: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [writes:[db.t]] port tick() [reads:[db.t]] port tail(){returns {ok:void,env_err:['Busy']}} [per:db.t.id,states:['Open','Done']] machine M {counter n:Int(0..1) = 0 'Open' -> 'Done' on tick {n += 1}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {t:transaction(db){w:c.tick() q:c.tail()} catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_90: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [writes:[db.t]] port tick() [reads:[db.t]] port tail(){returns {ok:void,env_err:['Busy']}} [stored_in:db.t.status,states:['Open','Done']] machine M {counter n:Int(0..1) = 0 'Open' -> 'Done' on tick {n += 1}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {t:transaction(db){w:c.tick() q:c.tail()} catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_91: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['S0','S1','S2','S3','S4','S5','S6','S7','S8','S9','S10','S11','S12','S13','S14','S15','S16','S17','S18','S19','S20','S21','S22','S23','S24','S25','S26','S27','S28','S29','S30']] machine M { 'S0' -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_92: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['S0','S1','S2','S3','S4','S5','S6','S7','S8','S9','S10','S11','S12','S13','S14','S15','S16','S17','S18','S19','S20','S21','S22','S23','S24','S25','S26','S27','S28','S29','S30','S31']] machine M { 'S0' -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_93: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() [states:['Open','Done'],instances:0] machine M { ['Open','Done'] -> self on tick}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_94: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [account]]\n\ncomponent gateway {\n  [\n    ...debit,\n    relaxed_by: [clock_ok, debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_95: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    ...debit,\n    relaxed_by: [...local],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_96: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    ...debit,\n    relaxed_by: [clock_ok],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_97: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [backup], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    ...debit,\n    relaxed_by: [clock_ok, debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_98: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    external: [psp], idempotent_by: [id],\n    relaxed_by: [clock_ok, debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_99: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    external: [psp], idempotent_by: [id],\n    relaxed_by: [clock_ok, debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {without_relaxations:[debit_once],max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_100: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    external: [psp], idempotent_by: [id],\n    relaxed_by: [clock_ok, debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {relaxed_by:[clock_ok],max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_101: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    external: [psp], idempotent_by: [id],\n    relaxed_by: [clock_ok, debit_once],\n    without_relaxations:[debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_102: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    external: [psp], idempotent_by: [id],\n    relaxed_by: [clock_ok, debit_once],\n    \n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_103: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    external: [psp], idempotent_by: [id],\n    relaxed_by: [clock_ok],\n    \n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_104: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    ...debit,\n    relaxed_by: [clock_ok, debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {without_relaxations:[debit_once],max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_105: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    ...debit,\n    relaxed_by: [clock_ok, debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {relaxed_by:[clock_ok],max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_106: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    ...debit,\n    relaxed_by: [clock_ok, debit_once],\n    without_relaxations:[debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_107: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    ...debit,\n    relaxed_by: [clock_ok, debit_once],\n    \n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_108: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ncomponent gateway {\n  [\n    ...debit,\n    relaxed_by: [clock_ok],\n    \n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_109: &str = r#"{"a.faro":"namespace A\nrelaxations { clock_ok:\"The gateway clock is synchronized.\" }\nstruct Event {id:Uuid}\n[signature: ed25519, replay_window_ms: 300_000, relaxed_by:[clock_ok]]\n@std::http::webhook Hook {payload:Event}\ncomponent worker {port handle(msg: Hook::Payload){returns {ok:void,logic_err:['InvalidSignature','ReplayWindowExpired']}}}\nflow verify for worker.handle {concurrency {max_actors:1} steps {\n check_it:Hook.verify_signature(payload: input.msg)\n catch {'InvalidSignature'=>rethrow 'ReplayWindowExpired'=>rethrow}\n return ok()}}\n"}"#;

const SOURCE_110: &str = r#"{"a.faro":"namespace A\nrelaxations { clock_ok:\"The gateway clock is synchronized.\" }\nstruct Event {id:Uuid}\n[signature: ed25519, relaxed_by:[clock_ok]]\n@std::http::webhook Hook {payload:Event}\ncomponent worker {port handle(msg: Hook::Payload){returns {ok:void,logic_err:['InvalidSignature','ReplayWindowExpired']}}}\nflow verify for worker.handle {concurrency {max_actors:1} steps {\n check_it:Hook.verify_signature(payload: input.msg)\n catch {'InvalidSignature'=>rethrow}\n return ok()}}\n"}"#;

const SOURCE_111: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [reads:[db.t]] port work(){returns {ok:void,env_err:['Busy']}}}\n[check:always] invariant stable {true} [enforces:[stable]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work() retry(on:['Busy'],max_attempts:2)} catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_112: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy'],max_attempts:0) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_113: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy'],max_attempts:1) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_114: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy'],max_attempts:16) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_115: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy'],max_attempts:17) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_116: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy'],max_attempts:255) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_117: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy'],max_attempts:256) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_118: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy']) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_119: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy'],...budget(n:0)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_120: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy'],...budget(n:1)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_121: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy'],...budget(n:16)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_122: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy'],...budget(n:17)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_123: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy'],...budget(n:255)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_124: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy'],...budget(n:256)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_125: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.work() t:c.work()} retry(on:['Busy'],...budget()) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_126: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_127: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r],max_attempts:0] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_128: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r],max_attempts:1] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_129: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r],max_attempts:16] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_130: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r],max_attempts:17] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_131: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r],max_attempts:255] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_132: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r],max_attempts:256] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_133: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r]] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_134: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r],...budget(n:0)] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_135: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r],...budget(n:1)] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_136: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r],...budget(n:16)] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_137: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r],...budget(n:17)] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_138: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r],...budget(n:255)] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_139: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r],...budget(n:256)] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_140: &str = r#"{"a.faro":"namespace A\nrelaxations {r:\"Broker up.\"}\nattrs budget(n:Int = 3) = [max_attempts:n]\n[relaxed_by:[r],...budget()] @std::bus::message Mail {payload:Event}\nstruct Event {id:Uuid}\n"}"#;

const SOURCE_141: &str = r#"{"app/payments.faro":"namespace App::Payments\n\nrelaxations {\n  clock_ok: \"The gateway clock is synchronized.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n\nattrs debit = [external: [psp], idempotent_by: [id]]\n\ndatastore db:relational {[writable_by_components:[gateway]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent gateway {\n  [\n    ...debit, writes:[db.t],\n    relaxed_by: [clock_ok, debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void\n      env_err: ['Timeout']\n    }\n  }\n}\n\n[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)}\nflow debit_flow for worker.pay {concurrency {max_actors:1}\n steps {s:gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} return ok()}}\n"}"#;

const SOURCE_142: &str = r#"{"a.faro":"namespace A\nrelaxations { clock_ok:\"The gateway clock is synchronized.\" }\nstruct Event {id:Uuid}\n[signature: none, relaxed_by:[clock_ok]]\n@std::http::webhook Hook {payload:Event}\ncomponent worker {port handle(msg: Hook::Payload){returns {ok:void,logic_err:['InvalidSignature','ReplayWindowExpired']}}}\nflow verify for worker.handle {concurrency {max_actors:1} steps {\n check_it:Hook.verify_signature(payload: input.msg)\n catch {'InvalidSignature'=>rethrow}\n return ok()}}\n"}"#;

const SOURCE_143: &str = r#"{"a.faro":"namespace A\nrelaxations { clock_ok:\"The gateway clock is synchronized.\" }\nstruct Event {id:Uuid}\n[signature: none, relaxed_by:[clock_ok]]\n@std::http::webhook Hook {payload:Event}\n"}"#;

const SOURCE_144: &str = r#"{"a.faro":"namespace A\nrelaxations {mail_up:\"Mail responds.\"}\nattrs mail = [external:[smtp]]\ncomponent gateway {\n port first() port second()\n [external:[smtp],relaxed_by:[mail_up],external_failure:none(resources:[smtp],relaxed_by:mail_up)]\n port notify(){returns {ok:void,env_err:[]}}\n}\nflow f for gateway.first {concurrency {conflicts:[g],relaxed_by:[mail_up]} steps {a:gateway.notify() return ok()}}\nflow g for gateway.second {concurrency {conflicts:[f],without_relaxations:[mail_up]} steps {b:gateway.notify() return ok()}}\n"}"#;

const SOURCE_145: &str = r#"{"a.faro":"namespace A\nrelaxations {mail_up:\"Mail responds.\"}\nattrs mail = [external:[smtp]]\ncomponent gateway {\n port first() port second()\n [...mail,relaxed_by:[mail_up],external_failure:none(resources:[smtp],relaxed_by:mail_up)]\n port notify(){returns {ok:void,env_err:[]}}\n}\nflow f for gateway.first {concurrency {conflicts:[g],relaxed_by:[mail_up]} steps {a:gateway.notify() return ok()}}\nflow g for gateway.second {concurrency {conflicts:[f],without_relaxations:[mail_up]} steps {b:gateway.notify() return ok()}}\n"}"#;

const SOURCE_146: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 1), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload){returns {ok:void,env_err:['Busy']}}\n  port observe(){returns {ok:void,env_err:['Busy']}}\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe() catch {'Busy'=>rethrow}\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_147: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 2), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload){returns {ok:void,env_err:['Busy']}}\n  port observe(){returns {ok:void,env_err:['Busy']}}\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe() catch {'Busy'=>rethrow}\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_148: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  route_up: \"The dead-letter operation completes without environmental failure.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  ...target,\n  relaxed_by: [broker_durable, route_up],\n  dead_letter_failure: none(dlq: DeadLetters, relaxed_by: route_up),\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {port handle(msg: OrderCreated::Payload)}\nflow route_order for worker.handle {\n  concurrency { max_actors: 1 }\n  steps {\n    send: OrderCreated.publish(msg: input.msg)\n      catch { 'BrokerUnavailable' => return ok() }\n    take: let item = OrderCreated.consume()\n      catch { 'NoQueuedMessage' => return ok() }\n    forward: OrderCreated.dead_letter()\n    again: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n[terminal:true,relaxed_by:[broker_durable]] @message Other {payload:OrderCreatedEvent}\nattrs target = [dlq: Other]\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_149: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  route_up: \"The dead-letter operation completes without environmental failure.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  dlq: DeadLetters,\n  relaxed_by: [broker_durable, route_up],\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {port handle(msg: OrderCreated::Payload)}\nflow route_order for worker.handle {\n  concurrency { max_actors: 1 }\n  steps {\n    send: OrderCreated.publish(msg: input.msg)\n      catch { 'BrokerUnavailable' => return ok() }\n    take: let item = OrderCreated.consume()\n      catch { 'NoQueuedMessage' => return ok() }\n    forward: OrderCreated.dead_letter()\n    again: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_150: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  route_up: \"The dead-letter operation completes without environmental failure.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  dlq: DeadLetters,\n  relaxed_by: [broker_durable, route_up],\n  dead_letter_failure: none(dlq: DeadLetters, relaxed_by: route_up),\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {port handle(msg: OrderCreated::Payload)}\nflow route_order for worker.handle {\n  concurrency { max_actors: 1 }\n  steps {\n    send: OrderCreated.publish(msg: input.msg)\n      catch { 'BrokerUnavailable' => return ok() }\n    take: let item = OrderCreated.consume()\n      catch { 'NoQueuedMessage' => return ok() }\n    forward: OrderCreated.dead_letter()\n    again: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_151: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  route_up: \"The dead-letter operation completes without environmental failure.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  ...target,\n  relaxed_by: [broker_durable, route_up],\n  dead_letter_failure: none(dlq: DeadLetters, relaxed_by: route_up),\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {port handle(msg: OrderCreated::Payload)}\nflow route_order for worker.handle {\n  concurrency { max_actors: 1 }\n  steps {\n    send: OrderCreated.publish(msg: input.msg)\n      catch { 'BrokerUnavailable' => return ok() }\n    take: let item = OrderCreated.consume()\n      catch { 'NoQueuedMessage' => return ok() }\n    forward: OrderCreated.dead_letter()\n    again: OrderCreated.dead_letter()\n      return ok()\n  }\n}\nattrs target = [dlq: DeadLetters]\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_152: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  route_up: \"The dead-letter operation completes without environmental failure.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  dlq: DeadLetters,\n  relaxed_by: [broker_durable, route_up],\n  dead_letter_failure: none(dlq: DeadLetters, relaxed_by: route_up),\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {port handle(msg: OrderCreated::Payload)}\nflow route_order for worker.handle {\n  concurrency { max_actors: 1, without_relaxations:[route_up] }\n  steps {\n    send: OrderCreated.publish(msg: input.msg)\n      catch { 'BrokerUnavailable' => return ok() }\n    take: let item = OrderCreated.consume()\n      catch { 'NoQueuedMessage' => return ok() }\n    forward: OrderCreated.dead_letter()\n    again: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_153: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  ordering:partition_fifo(relaxed_by:broker_durable),\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_154: &str = r#"{"a.faro":"namespace A\nrelaxations { clock_ok:\"The gateway clock is synchronized.\" }\nstruct Event {id:Uuid}\n[signature: ed25519, relaxed_by:[clock_ok]]\n@std::http::webhook Hook {payload:Event}\ncomponent worker {port handle(msg: Hook::Payload){returns {ok:void,logic_err:['InvalidSignature','ReplayWindowExpired']}}}\nflow verify for worker.handle {concurrency {max_actors:1} steps {\n check_it:Hook.verify_signature(payload: input.msg)\n catch {'InvalidSignature'=>rethrow 'ReplayWindowExpired'=>rethrow}\n return ok()}}\n"}"#;

const SOURCE_155: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy'],max_attempts:0) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_156: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy'],max_attempts:1) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_157: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy'],max_attempts:16) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_158: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy'],max_attempts:17) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_159: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy'],max_attempts:255) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_160: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy'],max_attempts:256) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_161: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy']) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_162: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy'],...budget(n:0)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_163: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy'],...budget(n:1)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_164: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy'],...budget(n:16)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_165: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy'],...budget(n:17)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_166: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy'],...budget(n:255)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_167: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy'],...budget(n:256)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_168: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.work() retry(on:['Busy'],...budget()) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_169: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal:true,...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {port handle(msg:OrderCreated::Payload)} flow f for worker.handle {steps {s:OrderCreated.dead_letter() return ok()}}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_170: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal:true,...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_171: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy'],max_attempts:0) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_172: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy'],max_attempts:1) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_173: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy'],max_attempts:16) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_174: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy'],max_attempts:17) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_175: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy'],max_attempts:255) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_176: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy'],max_attempts:256) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_177: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy']) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_178: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy'],...budget(n:0)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_179: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy'],...budget(n:1)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_180: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy'],...budget(n:16)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_181: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy'],...budget(n:17)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_182: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy'],...budget(n:255)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_183: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy'],...budget(n:256)) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_184: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\nattrs budget(n:Int = 3) = [max_attempts:n]\ncomponent c {port run() port work(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.work()} retry(on:['Busy'],...budget()) catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_185: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: unordered, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_186: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run(x:Int(0..1),b:Bool) port tick() port take(x:Int(1..1))}\nflow f for c.run {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.b {goto s} else {return ok()} s:c.take(input.x) return ok()}}\n"}"#;

const SOURCE_187: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other(){requires:false} port tick()}\nflow f for c.enter {concurrency {conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_188: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter(id:Uuid) port other() port tick()}\nflow f for c.enter {concurrency {per:input.missing,conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_189: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick()}\nflow f for c.enter {concurrency {conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\nflow g for c.other {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_190: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter(id:Uuid) port other() port tick()}\nflow f for c.enter {concurrency {per:input.id,conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_191: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick()}\nflow f for c.enter {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\nflow g for c.other {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_192: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick()}\nflow f for c.enter {concurrency {conflicts:[g],max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_193: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2, conflicts:[side],\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n\ncomponent tester {port main() port ping()}\nflow side for tester.main {concurrency {conflicts:[process_order]} steps {s:tester.ping() return ok()}}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_194: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource extra\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;

const SOURCE_195: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick() port never(){requires:false}}\nflow f for c.enter {concurrency {conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.never() b:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_196: &str = r#"{"a.faro":"namespace A\nextern fn flag() -> Bool\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other(){requires:flag()} port tick()}\nflow f for c.enter {concurrency {conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_197: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick()}\nflow f for c.enter {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_198: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick()}\nflow f for c.enter {concurrency {max_actors:170141183460469231731687303715884105727,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_199: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick()}\nflow f for c.enter {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_200: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick()}\nflow f for c.enter {concurrency {max_actors:3,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_201: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick()}\nflow f for c.enter {concurrency {max_actors:0,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n"}"#;

const SOURCE_202: &str = r#"{"a.faro":"namespace A\nrelaxations { r:\"First inhibitor.\" s:\"Second inhibitor.\" }\ncomponent c {port run() port other() port tick()\n [states:['Ready','Expired']] machine M {\n [unless_relaxed_by:[r,s]] expire:'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts:[g],relaxed_by:[r,s]} steps {a:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],relaxed_by:[r,s]} steps {b:c.tick() return ok()}}\n"}"#;

const SOURCE_203: &str = r#"{"a.faro":"namespace A\nrelaxations { r:\"The second actor completes.\" }\n[allow_open_on_err:true] obligation O\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {\n port run() port peer() port tick()\n [stored_in:db.t.status,states:['Open','Done']] machine M {['Open','Done'] -> 'Done' on change}\n [writes:[db.t]] port change(){returns {ok:void creates [O]}}\n [reads:[db.t]] port read_it()\n port clean(){returns {ok:void discharges [O]}}\n}\n[check:on_flow_exit] invariant closed {!obligation.active(O)}\n[enforces:[closed]] flow f for c.run {concurrency {conflicts:[g],without_relaxations:[r],crash_model:none(relaxed_by:r)}\n steps {t:transaction(db){w:c.change() q:c.read_it()} x:c.clean() return ok()}}\nflow g for c.peer {concurrency {conflicts:[f],crash_model:none(relaxed_by:r)} steps {a:c.tick() return ok()}}\n"}"#;

const SOURCE_204: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[allow_open_on_err:true] obligation O\ncomponent c {port run(){returns {ok:void,env_err:['Denied']}} port open_it(){returns {ok:void creates [O]}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {x:c.open_it() return env_err('Denied')}}\n"}"#;

const SOURCE_205: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[allow_open_on_err:true] obligation O\ncomponent c {port run(){returns {ok:void,logic_err:['Denied']}} port open_it(){returns {ok:void creates [O]}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {x:c.open_it() return logic_err('Denied')}}\n"}"#;

const SOURCE_206: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[allow_open_on_err:true] obligation O\ncomponent c {port run() port open_it(){returns {ok:void creates [O]}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {x:c.open_it() return ok()}}\n"}"#;

const SOURCE_207: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() port disconnected() [states:['Ready','Lost','Expired']] machine M {counter n:Int(0..1) = 0 lost:'Ready' -> 'Lost' on timer(lose) when n == 0 } machine N {'Fixed' -> self on disconnected}}\n[check:always] invariant no_lost {c.M.state != 'Lost'} [check:always] invariant stable {c.N.state == 'Fixed'} [enforces:[no_lost,stable]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() return ok()}}\n"}"#;

const SOURCE_208: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() port disconnected() [states:['Ready','Lost','Expired']] machine M {counter n:Int(0..1) = 0 lost:'Ready' -> 'Lost' on timer(lose) when n == 0 expire:'Ready' -> 'Expired' on timer(close)} machine N {'Fixed' -> self on disconnected}}\n[check:always] invariant no_lost {c.M.state != 'Lost'} [check:always] invariant stable {c.N.state == 'Fixed'} [check:always] invariant no_expiry {c.M.state != 'Expired'} [enforces:[no_lost,stable,no_expiry]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() return ok()}}\n"}"#;

const SOURCE_209: &str = r#"{"a.faro":"namespace A\nrelaxations { r:\"First inhibitor.\" s:\"Second inhibitor.\" }\ncomponent c {port run() port other() port tick()\n [states:['Ready','Expired']] machine M {\n [unless_relaxed_by:[r,s]] expire:'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts:[g],relaxed_by:[]} steps {a:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],relaxed_by:[]} steps {b:c.tick() return ok()}}\n"}"#;

const SOURCE_210: &str = r#"{"a.faro":"namespace A\nrelaxations { r:\"The second actor completes.\" }\n[allow_open_on_err:true] obligation O\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {\n port run() port peer() port tick()\n [stored_in:db.t.status,states:['Open','Done']] machine M {['Open','Done'] -> 'Done' on change}\n [writes:[db.t]] port change(){returns {ok:void creates [O]}}\n [reads:[db.t]] port read_it()\n port clean(){returns {ok:void discharges [O]}}\n}\n[check:on_flow_exit] invariant closed {!obligation.active(O)}\n[normative] flow f for c.run {concurrency {conflicts:[g],without_relaxations:[r],crash_model:none(relaxed_by:r)}\n steps {t:transaction(db){w:c.change() q:c.read_it()} x:c.clean() return ok()}}\nflow g for c.peer {concurrency {conflicts:[f],crash_model:none(relaxed_by:r)} steps {a:c.tick() return ok()}}\n"}"#;

const SOURCE_211: &str = r#"{"a.faro":"namespace A\nrelaxations { r:\"First inhibitor.\" s:\"Second inhibitor.\" }\ncomponent c {port run() port other() port tick()\n [states:['Ready','Expired']] machine M {\n [unless_relaxed_by:[r,s]] expire:'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts:[g],relaxed_by:[r,s]} steps {a:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],relaxed_by:[s]} steps {b:c.tick() return ok()}}\n"}"#;

const SOURCE_212: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() port disconnected() [states:['Ready','Lost','Expired']] machine M {counter n:Int(0..1) = 0 lost:'Ready' -> 'Lost' on timer(lose) {n += 1} } machine N {'Fixed' -> self on disconnected}}\n[check:always] invariant no_lost {c.M.state != 'Lost'} [check:always] invariant stable {c.N.state == 'Fixed'} [check:always] invariant count {c.M.n == 0} [enforces:[no_lost,stable,count]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() return ok()}}\n"}"#;

const SOURCE_213: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick() port disconnected() [states:['Ready','Lost','Expired']] machine M {counter n:Int(0..1) = 0 lost:'Ready' -> 'Lost' on timer(lose) {n += 1} expire:'Ready' -> 'Expired' on timer(close)} machine N {'Fixed' -> self on disconnected}}\n[check:always] invariant no_lost {c.M.state != 'Lost'} [check:always] invariant stable {c.N.state == 'Fixed'} [check:always] invariant no_expiry {c.M.state != 'Expired'} [check:always] invariant count {c.M.n == 0} [enforces:[no_lost,stable,no_expiry,count]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.tick() return ok()}}\n"}"#;

const SOURCE_214: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:serializable(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() w:c.write_y()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} t2:transaction(db){v:c.undo_x()} return ok()}}\n"}"#;

const SOURCE_215: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_216: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:serializable(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() w:c.write_y() q:c.read_y()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_217: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:serializable(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() w:c.write_y()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.bump()} return ok()}}\n"}"#;

const SOURCE_218: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\nlock gate\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    lock(gate){ change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_219: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: []\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_220: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_221: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: lost)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_222: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializabl]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_223: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  t: \"Another premise.\"\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: [r,t])]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_224: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:serializable(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){w:c.write_y() q:c.read_y()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.read_y()} return ok()}}\n"}"#;

const SOURCE_225: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_226: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_227: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\nattrs levels = [isolation: read_committed]\n[...levels]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_228: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:read_committed] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() r2:c.read_x()}  return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_229: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:read_committed] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() w:c.write_x()}  return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_230: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:read_committed] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() w:c.write_y()}  return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_231: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:repeatable_read(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() r2:c.read_x()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_232: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:repeatable_read(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() w:c.write_x()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_233: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:repeatable_read(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() w:c.write_y()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_234: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      retry(on:['SerializationConflict'],max_attempts:2)\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;

const SOURCE_235: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:serializable(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() r2:c.read_x()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_236: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:serializable(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() w:c.write_x()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_237: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:serializable(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() w:c.write_y()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_238: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:snapshot(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() r2:c.read_x()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_239: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:snapshot(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() w:c.write_x()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_240: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:snapshot(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() w:c.write_y()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_241: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:serializable(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_y() w:c.write_y()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_242: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:serializable(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() port observe(){requires:c.X.state == 'Open' || c.X.state == 'Done' returns {ok:Int(1..1)}} [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){begin:c.read_y() get:let answer=c.observe() if answer == 1 {goto w} else {return ok()} w:c.write_y()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_243: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:serializable(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() port observe(){returns {ok:Int(1..1) when c.X.state == 'Open',logic_err:['Closed' when c.X.state == 'Done']}} [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){begin:c.read_y() get:let answer=c.observe() catch {'Closed'=>return ok()} if answer == 1 {goto w} else {return ok()} w:c.write_y()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n"}"#;

const SOURCE_244: &str = r#"{"app/caller.faro":"namespace App::Caller\nimport App::Locks as A\nimport App::Locks as B\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() [acquires:[A::gate,B::gate]] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n","app/locks.faro":"namespace App::Locks\npub lock gate\n"}"#;

const SOURCE_245: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:true] lock gate\ncomponent c {port run() [acquires:[gate,gate]] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_246: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:true] lock gate\ncomponent c {port run() [acquires:[gate],atomic:lock(gate)] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_247: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:true] lock gate\nattrs effects = [acquires:[gate]]\ncomponent c {port run() [acquires:[gate],...effects] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_248: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:true] lock gate\ncomponent c {port run() [atomic:lock(gate),acquires:[gate]] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_249: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:true] lock gate\nattrs effects = [acquires:[gate]]\ncomponent c {port run() [atomic:lock(gate),...effects] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_250: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\n[rank:1] lock gate [rank:2] lock other\ncomponent c {port run() [atomic:lock(gate)] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_251: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\n[per:db.t.missing] lock gate\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){x:c.tick()} return ok()}}\n"}"#;

const SOURCE_252: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[rank:1] lock low [rank:2] lock high\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(low){lock(high){x:c.tick()}} lock(high){lock(low){y:c.tick()}} return ok()}}\n"}"#;

const SOURCE_253: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\n[per:db.t.id] lock gate\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){x:c.tick()} return ok()}}\n"}"#;

const SOURCE_254: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\ncomponent c {port run() [stored_in:db.t.status,states:['Open','Done']] machine M {'Open' -> 'Done' on tick} [atomic:db_txn(db),writes:[db.t]] port tick(){returns {ok:void,env_err:['Busy']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() catch {'Busy'=>return ok()} return ok()}}\n"}"#;

const SOURCE_255: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\n[rank:1] lock gate [rank:2] lock other\ncomponent c {port run() @std::patterns::tx_rw(db.t, lock: gate) port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_256: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[d]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\n[rank:1] lock gate [rank:2] lock other\ncomponent c {port run() [reads:[db.t],atomic:single_writer(db.t)] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\ncomponent d {}\n"}"#;

const SOURCE_257: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:true] lock gate\ncomponent c {port run() port tick() [atomic:lock(gate)] port inner()}\nflow f for c.run {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {lock(gate){a:c.tick() b:c.inner() c1:c.tick()} return ok()}}\n"}"#;

const SOURCE_258: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\n[rank:1] lock gate [rank:2] lock other\ncomponent c {port run() [acquires:[gate],releases:[gate]] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_259: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\nlock gate\ncomponent c {port run() [atomic:lock(gate,gate)] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_260: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\n[per:global] lock gate\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){x:c.tick()} return ok()}}\n"}"#;

const SOURCE_261: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:serializable(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:c.write_x()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:c.write_x() b:c.read_x()} return ok()}}\n"}"#;

const SOURCE_262: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[rank:1] lock high [rank:2] lock low\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(high){lock(low){x:c.tick()}} return ok()}}\n"}"#;

const SOURCE_263: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\nlock gate\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {lock(gate){read:store.read_row() write:store.finish()}}\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    lock(gate){start:store.read_row() change:transaction(db){read:store.read_row() write:store.finish()} release:store.read_row()}\n      return ok()\n  }\n}\n"}"#;

const SOURCE_264: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\ncomponent c {port run() [external:[smtp]] port send(){returns {ok:void,env_err:['Down']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){s:c.send()} catch {'Down'=>return ok()} return ok()}}\n"}"#;

const SOURCE_265: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\nlock gate\ncomponent c {port run() [external:[smtp]] port send(){returns {ok:void,env_err:['Down']}}}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {transaction(db){s:c.send()} catch {'Down'=>return ok()} return ok()}}\n"}"#;

const SOURCE_266: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\nlock gate\ncomponent c {port run() [releases:[lost]] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_267: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:read_committed] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g]} steps {t:transaction(db){a:c.write_x() b:c.write_y()}  return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r]} steps {t:transaction(db){a:c.write_y() b:c.write_x()} return ok()}}\n"}"#;

const SOURCE_268: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:read_committed] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:c.write_x() b:c.write_y()}  return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:c.write_y() b:c.write_x()} return ok()}}\n"}"#;

const SOURCE_269: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:read_committed] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:c.write_x() b:c.write_y()}  return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:c.write_x() b:c.write_y()} return ok()}}\n"}"#;

const SOURCE_270: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:read_committed] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:c.write_x() b:c.write_y()}  return ok()}}\nflow g for c.second {concurrency {without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:c.write_x() b:c.write_y()} return ok()}}\n"}"#;

const SOURCE_271: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\nlock gate\ncomponent c {port run() [atomic:lock()] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_272: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\n[rank:1] lock gate [rank:2] lock other\ncomponent c {port run() [atomic:none] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_273: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\nlock gate\ncomponent c {port run() [acquires:[c]] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_274: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\n[rank:1] lock gate [rank:2] lock other\ncomponent c {port run() [acquires:[gate,other],releases:[other,gate]] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_275: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\nlock gate\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    lock(gate){change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    } catch { 'SerializationConflict' => rethrow }}\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    lock(gate){start:store.read_row() change:transaction(db){read:store.read_row() write:store.finish()} release:store.read_row()}\n      return ok()\n  }\n}\n"}"#;

const SOURCE_276: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\nlock gate\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    check_gate: ['Open','Done'] -> self on gated\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n  [acquires:[gate],releases:[gate],reads:[db.rows]] port gated()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {read:store.gated() write:store.finish()}\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    lock(gate){start:store.read_row() change:transaction(db){read:store.read_row() write:store.finish()} release:store.read_row()}\n      return ok()\n  }\n}\n"}"#;

const SOURCE_277: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[rank:2] lock high [rank:2] lock low\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(high){lock(low){x:c.tick()}} return ok()}}\n"}"#;

const SOURCE_278: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[rank:3] lock high [rank:2] lock low\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(high){lock(low){x:c.tick()}} return ok()}}\n"}"#;

const SOURCE_279: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\nlock gate\ncomponent c {port run() port start() port work(){returns {ok:void,env_err:['Busy']}} port finish()}\nflow f for c.run {concurrency {max_actors:1} steps {lock(gate){a:c.start() b:c.work()} catch {'Busy'=>return ok()} after:c.finish() return ok()}}\n"}"#;

const SOURCE_280: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\nlock gate\ncomponent c {port run() port start() port work(){returns {ok:void,env_err:['Busy']}} port finish()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){a:c.start() b:c.work()} catch {'Busy'=>goto after} after:c.finish() return ok()}}\n"}"#;

const SOURCE_281: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\nlock gate\ncomponent c {port run(){returns {ok:void,env_err:['Busy']}} port start() port work(){returns {ok:void,env_err:['Busy']}} port finish()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){a:c.start() b:c.work()} catch {'Busy'=>rethrow} after:c.finish() return ok()}}\n"}"#;

const SOURCE_282: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\nlock gate\ncomponent c {port run() port start() port work(){returns {ok:void,env_err:['Busy']}} port finish()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){a:c.start() b:c.work()} catch {'Busy'=>return ok()} after:c.finish() return ok()}}\n"}"#;

const SOURCE_283: &str = r#"{"app/caller.faro":"namespace App::Caller\nimport App::Locks as A\nimport App::Locks as B\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() [releases:[A::gate,B::gate]] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n","app/locks.faro":"namespace App::Locks\npub lock gate\n"}"#;

const SOURCE_284: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:true] lock gate\ncomponent c {port run() [releases:[gate,gate]] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_285: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:true] lock gate\ncomponent c {port run() [releases:[gate],atomic:lock(gate)] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_286: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:true] lock gate\nattrs effects = [releases:[gate]]\ncomponent c {port run() [releases:[gate],...effects] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_287: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:true] lock gate\ncomponent c {port run() [atomic:lock(gate),releases:[gate]] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_288: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:true] lock gate\nattrs effects = [releases:[gate]]\ncomponent c {port run() [atomic:lock(gate),...effects] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

const SOURCE_289: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\n[reentrant:false] lock gate\ncomponent c {port run() port tick() [atomic:lock(gate)] port inner()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {lock(gate){a:c.tick() b:c.inner() c1:c.tick()} return ok()}}\n"}"#;

const SOURCE_290: &str = r#"{"a.faro":"namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ndatastore db:relational {[writable_by_components:[c]] schema t {[pk] id:Uuid status:Enum['Open','Done']}}\n[rank:1] lock gate [rank:2] lock other\ncomponent c {port run() [reads:[db.t],atomic:single_writer(db.t)] port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n"}"#;

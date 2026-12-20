//! Independent source and request inputs. No observations or expected outcomes.
use super::super::m10_tests::fixtures::Fixture;
use crate::{
    catalog::snapshot::{Change, Snapshot, Source},
    json::parse_json,
};
type Case = (&'static str, &'static str, &'static str);

/// Construct each managed revision without preserving an earlier case's files.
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
        super::corruptions::revisions(id, &snapshot);
        super::records::observe(id, source, request, snapshot);
    }
}
fn cases(group: &str) -> &'static [Case] {
    match group {
        "bounds" => BOUNDS,
        "consent" => CONSENT,
        "effects" => EFFECTS,
        "fields" => FIELDS,
        "obligations" => OBLIGATIONS,
        "retries" => RETRIES,
        "sources" => SOURCES,
        "transport" => TRANSPORT,
        _ => unreachable!(),
    }
}
const BOUNDS: &[Case] = &[
    (
        "bounds.delivery_0",
        S0,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.delivery_4093",
        S1,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.delivery_4094",
        S2,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.instances_direct_0",
        S3,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.instances_direct_1",
        S4,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.instances_direct_170141183460469231731687303715884105727",
        S5,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.instances_direct_170141183460469231731687303715884105728",
        S6,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.instances_direct_2",
        S7,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.instances_direct_3",
        S8,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.instances_direct_neg170141183460469231731687303715884105728",
        S9,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.instances_direct_neg170141183460469231731687303715884105729",
        S10,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.instances_fixed_0",
        S11,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.instances_fixed_1",
        S12,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.instances_fixed_170141183460469231731687303715884105727",
        S13,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.instances_fixed_170141183460469231731687303715884105728",
        S14,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.instances_fixed_2",
        S15,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.instances_fixed_3",
        S16,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.instances_fixed_neg170141183460469231731687303715884105728",
        S17,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.instances_fixed_neg170141183460469231731687303715884105729",
        S18,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.instances_parameter_0",
        S19,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.instances_parameter_1",
        S20,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.instances_parameter_170141183460469231731687303715884105727",
        S21,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.instances_parameter_170141183460469231731687303715884105728",
        S22,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.instances_parameter_2",
        S23,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.instances_parameter_3",
        S24,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.instances_parameter_neg170141183460469231731687303715884105728",
        S25,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.instances_parameter_neg170141183460469231731687303715884105729",
        S26,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.max_actors_direct_0",
        S27,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.max_actors_direct_1",
        S4,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.max_actors_direct_170141183460469231731687303715884105727",
        S28,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.max_actors_direct_170141183460469231731687303715884105728",
        S29,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.max_actors_direct_2",
        S30,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.max_actors_direct_3",
        S31,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.max_actors_direct_neg170141183460469231731687303715884105728",
        S32,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.max_actors_direct_neg170141183460469231731687303715884105729",
        S33,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.max_actors_fixed_0",
        S34,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.max_actors_fixed_1",
        S35,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.max_actors_fixed_170141183460469231731687303715884105727",
        S36,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.max_actors_fixed_170141183460469231731687303715884105728",
        S37,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.max_actors_fixed_2",
        S38,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.max_actors_fixed_3",
        S39,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.max_actors_fixed_neg170141183460469231731687303715884105728",
        S40,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.max_actors_fixed_neg170141183460469231731687303715884105729",
        S41,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.max_actors_parameter_0",
        S42,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.max_actors_parameter_1",
        S43,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.max_actors_parameter_170141183460469231731687303715884105727",
        S44,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.max_actors_parameter_170141183460469231731687303715884105728",
        S45,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.max_actors_parameter_2",
        S46,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.max_actors_parameter_3",
        S47,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.max_actors_parameter_neg170141183460469231731687303715884105728",
        S48,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.max_actors_parameter_neg170141183460469231731687303715884105729",
        S49,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "bounds.obligations_63",
        S50,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.obligations_64",
        S51,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.simultaneous",
        S52,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.states_31",
        S53,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.states_32",
        S54,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "bounds.wide_remote",
        S55,
        r#"{"capability":"Effects","focus":"All","kind":"proof","max_states":3}"#,
    ),
];
const CONSENT: &[Case] = &[
    (
        "consent.absent_grant",
        S56,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.alias",
        S57,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.changed",
        S58,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.clock_only",
        S59,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.distinct",
        S60,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.dlq_active",
        S61,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.dlq_excluded",
        S62,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.dlq_no_gate",
        S63,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.dlq_no_route",
        S64,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.dlq_redirect",
        S65,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.dlq_terminal",
        S66,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.dlq_unknown",
        S67,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.dlq_unrelated",
        S68,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.duplicate_input",
        S69,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.empty_input",
        S70,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.env_guard",
        S71,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.flow_veto",
        S72,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.fresh",
        S73,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.inactive",
        S74,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.inline_third",
        S75,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.inline_two_resources",
        S76,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.local",
        S77,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.malformed",
        S78,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.missing_input",
        S79,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.no_grant",
        S80,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.notify_direct_channel",
        S81,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.notify_direct_empty",
        S82,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.notify_direct_missing",
        S83,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.notify_direct_ordinary",
        S84,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.notify_direct_swap",
        S85,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.notify_directa",
        S86,
        r#"{"capability":"Effects","focus":"A::a","kind":"proof"}"#,
    ),
    (
        "consent.notify_directb",
        S86,
        r#"{"capability":"Effects","focus":"A::b","kind":"proof"}"#,
    ),
    (
        "consent.notify_local",
        S87,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.notify_shared_channel",
        S88,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.notify_shared_empty",
        S89,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.notify_shared_missing",
        S90,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.notify_shared_ordinary",
        S91,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.notify_shared_swap",
        S92,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.notify_shareda",
        S93,
        r#"{"capability":"Effects","focus":"A::a","kind":"proof"}"#,
    ),
    (
        "consent.notify_sharedb",
        S93,
        r#"{"capability":"Effects","focus":"A::b","kind":"proof"}"#,
    ),
    (
        "consent.other_port",
        S94,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.pay",
        S95,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.pay_composed",
        S96,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.port_veto",
        S97,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.reserved",
        S98,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.shared_third",
        S99,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.shared_two_resources",
        S100,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.swapped",
        S101,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.tuple",
        S102,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.unknown_commit",
        S103,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "consent.wrong_key",
        S104,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "consent.wrong_label",
        S105,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
];
const EFFECTS: &[Case] = &[
    (
        "effects.cold",
        S106,
        r#"{"capability":"Effects","discovery":"cold","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.contention",
        S107,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.decor_auth",
        S108,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.decor_bad_store",
        S109,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.decor_collision",
        S110,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.decor_created",
        S111,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.decor_decor",
        S112,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.decor_from",
        S113,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.decor_key_absent",
        S114,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.decor_key_alias",
        S115,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.decor_missing_psp",
        S116,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.decor_no_gate",
        S117,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.decor_no_handler",
        S118,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.decor_old_from",
        S119,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.decor_old_grant",
        S120,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.decor_old_id",
        S121,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.decor_tag",
        S122,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.default",
        S106,
        r#"{"capability":"Effects","focus":"All","kind":"proof","options":"default"}"#,
    ),
    (
        "effects.denied",
        S106,
        r#"{"capability":"Effects","focus":"All","kind":"proof","max_states":0}"#,
    ),
    (
        "effects.denied_rollback",
        S123,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.denied_unknown",
        S124,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.denied_writer",
        S125,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.edition_actors",
        S106,
        r#"{"capability":"Actors","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.edition_effects",
        S106,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.edition_operational",
        S106,
        r#"{"capability":"Operational","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.edition_reference",
        S106,
        r#"{"capability":"Reference","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.external",
        S106,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.external_duplicate",
        S126,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.external_shared",
        S127,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.focus",
        S106,
        r#"{"capability":"Effects","focus":"App::Payments::checkout","kind":"proof"}"#,
    ),
    (
        "effects.from",
        S128,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.from_duplicate",
        S129,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.from_shared",
        S130,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.full",
        S106,
        r#"{"capability":"Effects","focus":"All","kind":"proof","max_states":5}"#,
    ),
    (
        "effects.guarded_logic",
        S131,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.id",
        S106,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.id_duplicate",
        S132,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.id_shared",
        S133,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.lock",
        S134,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.lock_kind_rollback",
        S135,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.lock_kind_unknown",
        S136,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.nondet",
        S137,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.nondet_duplicate",
        S138,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.nondet_shared",
        S139,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.not_found",
        S106,
        r#"{"capability":"Effects","focus":"App::Payments::missing","kind":"proof"}"#,
    ),
    (
        "effects.ok_disabled",
        S140,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.ordinary_error",
        S141,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.pay",
        S106,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.pay_composed",
        S142,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.product_fwd_db",
        S143,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.product_fwd_db_other",
        S144,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.product_fwd_none",
        S145,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.product_fwd_other",
        S146,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.product_rev_db",
        S147,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.product_rev_db_other",
        S148,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.product_rev_none",
        S149,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.product_rev_other",
        S150,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.public",
        S106,
        r#"{"capability":"Effects","focus":"App::Payments::checkout","kind":"proof","scope":"Public"}"#,
    ),
    (
        "effects.pure",
        S151,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.pure_duplicate",
        S152,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.pure_shared",
        S153,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.reads",
        S154,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.reads_duplicate",
        S155,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.reads_shared",
        S156,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.reverse",
        S106,
        r#"{"capability":"Effects","discovery":"reverse","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.reversed_vectors",
        S106,
        r#"{"capability":"Effects","discovery":"reverse_vectors","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.ro_rollback_call",
        S157,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.ro_rollback_collision",
        S158,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.ro_rollback_disabled",
        S159,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.ro_rollback_kind",
        S160,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.ro_rollback_lock",
        S161,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.ro_rollback_omit",
        S162,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.ro_rollback_unhandled",
        S163,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.ro_rollback_unknown",
        S164,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.ro_rollback_wrong_tag",
        S165,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.ro_unknown_call",
        S166,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.ro_unknown_collision",
        S167,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.ro_unknown_disabled",
        S168,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.ro_unknown_kind",
        S169,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.ro_unknown_lock",
        S170,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.ro_unknown_omit",
        S171,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.ro_unknown_unhandled",
        S172,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.ro_unknown_unknown",
        S173,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.ro_unknown_wrong_tag",
        S174,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.rw_rollback_call",
        S175,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.rw_rollback_collision",
        S176,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.rw_rollback_disabled",
        S177,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.rw_rollback_kind",
        S178,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.rw_rollback_lock",
        S179,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.rw_rollback_omit",
        S180,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.rw_rollback_unhandled",
        S181,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.rw_rollback_unknown",
        S182,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.rw_rollback_wrong_tag",
        S183,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.rw_unknown_call",
        S184,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.rw_unknown_collision",
        S185,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.rw_unknown_disabled",
        S186,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.rw_unknown_kind",
        S187,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.rw_unknown_lock",
        S188,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.rw_unknown_omit",
        S189,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.rw_unknown_unhandled",
        S190,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.rw_unknown_unknown",
        S191,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.rw_unknown_wrong_tag",
        S192,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.state_one",
        S106,
        r#"{"capability":"Effects","focus":"All","kind":"proof","max_states":1}"#,
    ),
    (
        "effects.state_two",
        S106,
        r#"{"capability":"Effects","focus":"All","kind":"proof","max_states":2}"#,
    ),
    (
        "effects.tail_ro_rollback_busy",
        S193,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.tail_ro_rollback_down",
        S194,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.tail_ro_unknown_busy",
        S195,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.tail_ro_unknown_down",
        S196,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.tail_rw_rollback_busy",
        S197,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.tail_rw_rollback_down",
        S198,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.tail_rw_unknown_busy",
        S199,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.tail_rw_unknown_down",
        S200,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.tx",
        S201,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.tx_crash",
        S202,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.tx_known",
        S203,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.tx_logic_known",
        MIXED_ROLLBACK,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.tx_unknown",
        S204,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.uncertain",
        S205,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.unicode",
        S206,
        r#"{"capability":"Effects","discovery":"unicode","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.unknown_commit",
        S207,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.unknown_read",
        S208,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.warm",
        S106,
        r#"{"capability":"Effects","discovery":"refreshed","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.writes",
        S106,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "effects.writes_duplicate",
        S209,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "effects.writes_shared",
        S210,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
];
const FIELDS: &[Case] = &[
    (
        "fields.arity",
        S211,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_lock_0_direct",
        S212,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_lock_0_fixed",
        S213,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_lock_0_parameter",
        S214,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_lock_16_direct",
        S215,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_16_fixed",
        S216,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_16_parameter",
        S217,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_17_direct",
        S218,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_17_fixed",
        S219,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_17_parameter",
        S220,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_1_direct",
        S221,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_1_fixed",
        S222,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_1_parameter",
        S223,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_255_direct",
        S224,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_255_fixed",
        S225,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_255_parameter",
        S226,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_256_direct",
        S227,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_lock_256_fixed",
        S228,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_lock_256_parameter",
        S229,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_lock_3_default",
        S230,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_3_direct",
        S231,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_3_fixed",
        S232,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_3_parameter",
        S233,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_lock_None_omitted",
        S234,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_message_0_direct",
        S235,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_message_0_fixed",
        S236,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_message_0_parameter",
        S237,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_message_16_direct",
        S238,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_message_16_fixed",
        S239,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_message_16_parameter",
        S240,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_message_17_direct",
        S241,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_message_17_fixed",
        S242,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_message_17_parameter",
        S243,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_message_1_direct",
        S244,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_message_1_fixed",
        S245,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_message_1_parameter",
        S246,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_message_255_direct",
        S247,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_message_255_fixed",
        S248,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_message_255_parameter",
        S249,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_message_256_direct",
        S250,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_message_256_fixed",
        S251,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_message_256_parameter",
        S252,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_message_3_default",
        S253,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_message_3_direct",
        S715,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_message_3_fixed",
        S255,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_message_3_parameter",
        S256,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_message_None_omitted",
        S257,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_0_direct",
        S258,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_step_0_fixed",
        S259,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_step_0_parameter",
        S260,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_step_16_direct",
        S261,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_16_fixed",
        S262,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_16_parameter",
        S263,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_17_direct",
        S264,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_17_fixed",
        S265,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_17_parameter",
        S266,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_1_direct",
        S267,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_1_fixed",
        S268,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_1_parameter",
        S269,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_255_direct",
        S270,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_255_fixed",
        S271,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_255_parameter",
        S272,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_256_direct",
        S273,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_step_256_fixed",
        S274,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_step_256_parameter",
        S275,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_step_3_default",
        S276,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_3_direct",
        S277,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_3_fixed",
        S278,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_3_parameter",
        S279,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_step_None_omitted",
        S280,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_0_direct",
        S281,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_transaction_0_fixed",
        S282,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_transaction_0_parameter",
        S283,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_transaction_16_direct",
        S284,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_16_fixed",
        S285,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_16_parameter",
        S286,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_17_direct",
        S287,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_17_fixed",
        S288,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_17_parameter",
        S289,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_1_direct",
        S290,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_1_fixed",
        S291,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_1_parameter",
        S292,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_255_direct",
        S293,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_255_fixed",
        S294,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_255_parameter",
        S295,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_256_direct",
        S296,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_transaction_256_fixed",
        S297,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_transaction_256_parameter",
        S298,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.attempt_transaction_3_default",
        S299,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_3_direct",
        S300,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_3_fixed",
        S301,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_3_parameter",
        S302,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.attempt_transaction_None_omitted",
        S303,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.canonical",
        S304,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_abortRefund_legacy",
        S305,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.cleanup_abortRefund_real",
        S306,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_abortRefund_removed",
        S307,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_abortRefund_retired",
        S308,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.cleanup_discardScratch_legacy",
        S309,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.cleanup_discardScratch_real",
        S310,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_discardScratch_removed",
        S311,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_discardScratch_retired",
        S312,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.cleanup_popFrame_legacy",
        S313,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.cleanup_popFrame_real",
        S314,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_popFrame_removed",
        S315,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_popFrame_retired",
        S316,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.cleanup_recordReplayIncident_legacy",
        S317,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.cleanup_recordReplayIncident_real",
        S318,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_recordReplayIncident_removed",
        S319,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_recordReplayIncident_retired",
        S320,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.cleanup_refundPayment_legacy",
        S321,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.cleanup_refundPayment_real",
        S322,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_refundPayment_removed",
        S323,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_refundPayment_retired",
        S324,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.cleanup_releaseStock_legacy",
        S325,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.cleanup_releaseStock_real",
        S326,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_releaseStock_removed",
        S327,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_releaseStock_retired",
        S328,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.cleanup_revokeCompromisedFamily_legacy",
        S329,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.cleanup_revokeCompromisedFamily_real",
        S330,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_revokeCompromisedFamily_removed",
        S331,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.cleanup_revokeCompromisedFamily_retired",
        S332,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.collision_Committed",
        S333,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.collision_Committed_duplicate",
        S334,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.collision_Committed_shared",
        S335,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.collision_Expired",
        S336,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.collision_Expired_duplicate",
        S337,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.collision_Expired_shared",
        S338,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.collision_Held",
        S339,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.collision_Held_duplicate",
        S340,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.collision_Held_shared",
        S341,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.collision_Released",
        S342,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.collision_Released_duplicate",
        S343,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.collision_Released_shared",
        S344,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.column",
        S345,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.compensate",
        S346,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.crosswalk",
        S347,
        r#"{"capability":"Effects","focus":"All","kind":"proof","sites":[{"line":41,"path":"examples/acme-platform/.faro/app/commerce/checkout.faro","sha256":"c004dd6ac3b517db8b24fa4692933e372caecd5e978c44232e22ba94f614071f","text":"    [uk] order_id: Id<commerce_db.orders>"},{"line":68,"path":"examples/acme-platform/.faro/app/commerce/checkout.faro","sha256":"c004dd6ac3b517db8b24fa4692933e372caecd5e978c44232e22ba94f614071f","text":"    [uk] order_id: Id<commerce_db.orders>"},{"line":80,"path":"examples/acme-platform/.faro/app/commerce/checkout.faro","sha256":"c004dd6ac3b517db8b24fa4692933e372caecd5e978c44232e22ba94f614071f","text":"[cleanup_via: inventory.releaseStock]"},{"line":83,"path":"examples/acme-platform/.faro/app/commerce/checkout.faro","sha256":"c004dd6ac3b517db8b24fa4692933e372caecd5e978c44232e22ba94f614071f","text":"[cleanup_via: payment.refundPayment]"},{"line":86,"path":"examples/acme-platform/.faro/app/commerce/checkout.faro","sha256":"c004dd6ac3b517db8b24fa4692933e372caecd5e978c44232e22ba94f614071f","text":"[cleanup_via: order_ledger.abortRefund]"},{"line":33,"path":"examples/acme-platform/.faro/app/security/audit.faro","sha256":"bf74e41207e7b9b92671e478755c6eb8115818707fe76d7c899948fd213ee5d6","text":"[cleanup_via: audit_sink.recordReplayIncident]"},{"line":36,"path":"examples/acme-platform/.faro/app/security/tokens.faro","sha256":"144a28882463d758a34bdd82bb36ebdd783c8667c1797baa7394f8bd8e58bc6a","text":"    [uk] family_ref: Text(1..128, bytes)"},{"line":68,"path":"examples/acme-platform/.faro/app/security/tokens.faro","sha256":"144a28882463d758a34bdd82bb36ebdd783c8667c1797baa7394f8bd8e58bc6a","text":"[cleanup_via: token_store.revokeCompromisedFamily]"},{"line":28,"path":"examples/faro-self/.faro/faro/engine.faro","sha256":"d8780ad7918f476c7259f64e75bd819482aa3471f60aee7f34cf2f2fdebdb573","text":"[cleanup_via: smt_adapter.popFrame]"},{"line":55,"path":"examples/faro-self/.faro/faro/query.faro","sha256":"1217000c637f1fc72f0143d03fbe4d17ca6f6a846a1c3891c780fbccbdb11bd6","text":"[cleanup_via: query_engine.discardScratch]"},{"line":106,"path":"examples/iam-showcase/.faro/app/security/iam.faro","sha256":"b08fcd702d51946780ae3d4f15268fc149dff29c03f53f5fefd8d37052a67d77","text":"  [effects: [pure]]"},{"line":183,"path":"examples/iam-showcase/.faro/app/security/iam.faro","sha256":"b08fcd702d51946780ae3d4f15268fc149dff29c03f53f5fefd8d37052a67d77","text":"  [effects: [external(smtp_provider)], idempotent: [user_id]]"}]}"#,
    ),
    (
        "fields.doc_docs",
        S348,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.doc_internal",
        S349,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.doc_omitted",
        S350,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.doc_orphan",
        S351,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.fn",
        S352,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.iam_explicit",
        S347,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.iam_pure_conflict",
        S353,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.iam_retired",
        S354,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.iam_shipping",
        S354,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.lease_926",
        S355,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_926_duplicate",
        S356,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_926_shared",
        S357,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_927",
        S355,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_927_duplicate",
        S358,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_927_shared",
        S359,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_928",
        S355,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_928_duplicate",
        S360,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_928_shared",
        S361,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_bad_tag",
        S362,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_dup",
        S363,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_dup_commit",
        S364,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_empty",
        S365,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_expired",
        S367,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_finish",
        S368,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_hold",
        S369,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_inactive",
        S370,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_initial",
        S371,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_other",
        S372,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_per",
        S373,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_run_929",
        S355,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_run_930",
        S374,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_run_931",
        S374,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_run_932",
        S355,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_run_933",
        S375,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_run_935",
        S375,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_run_936",
        S355,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_status",
        S377,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_ttl",
        S378,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.lease_undo",
        S379,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.legacy_lock_0",
        S212,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_lock_1",
        S221,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_lock_16",
        S215,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_lock_17",
        S218,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_lock_255",
        S224,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_lock_256",
        S227,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_lock_3",
        S231,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_lock_None",
        S234,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_message_0",
        S380,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_message_1",
        S381,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_message_16",
        S382,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_message_17",
        S383,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_message_255",
        S384,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_message_256",
        S385,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_message_3",
        S386,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_message_None",
        S387,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_step_0",
        S258,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_step_1",
        S267,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_step_16",
        S261,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_step_17",
        S264,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_step_255",
        S270,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_step_256",
        S273,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_step_3",
        S277,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_step_None",
        S280,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_transaction_0",
        S281,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_transaction_1",
        S290,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_transaction_16",
        S284,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_transaction_17",
        S287,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_transaction_255",
        S293,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_transaction_256",
        S296,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_transaction_3",
        S300,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.legacy_transaction_None",
        S303,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.order",
        S388,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.splice",
        S389,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.timer",
        S390,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.types",
        S391,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.uk_ordinary",
        S392,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.uk_retired",
        S393,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "fields.uk_shipping",
        S393,
        r#"{"capability":"Effects","focus":"All","kind":"legacy"}"#,
    ),
    (
        "fields.uk_unique",
        S394,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_expire",
        S716,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "fields.lease_run_934",
        S376,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
];
const OBLIGATIONS: &[Case] = &[
    (
        "obligations.always",
        S395,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.annotation",
        S396,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.async",
        S397,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.async_exemption",
        S398,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.cleanup",
        S399,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.crash",
        S400,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.default_scope",
        S401,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.env_err_false",
        S402,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.env_err_false_duplicate",
        S403,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.env_err_false_shared",
        S404,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.env_err_true",
        S405,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.env_err_true_duplicate",
        S406,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.env_err_true_shared",
        S407,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.error_transform",
        S408,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.exit_check",
        S106,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.exit_check_duplicate",
        S409,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.exit_check_shared",
        S410,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.explicit_scope",
        S106,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.explicit_scope_duplicate",
        S411,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.explicit_scope_shared",
        S412,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.logic_err_false",
        S413,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.logic_err_false_duplicate",
        S414,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.logic_err_false_shared",
        S415,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.logic_err_true",
        S416,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.logic_err_true_duplicate",
        S417,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.logic_err_true_shared",
        S418,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.ok_false",
        S419,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.ok_false_duplicate",
        S420,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.ok_false_shared",
        S421,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.ok_true",
        S422,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.ok_true_duplicate",
        S423,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.ok_true_shared",
        S424,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.outbox_bad_dest",
        S425,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.outbox_bad_lock",
        S426,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.outbox_bad_table",
        S427,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.outbox_cleanup",
        S428,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.outbox_direct",
        S429,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.outbox_empty",
        S430,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.outbox_env",
        S431,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.outbox_manual",
        S432,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.outbox_marked",
        S433,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.outbox_missing",
        S434,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.outbox_no_arrow",
        S435,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.outbox_no_grant",
        S436,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.outbox_old",
        S437,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.outbox_plain",
        S438,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.outbox_unlocked",
        S439,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.outbox_unmarked",
        S440,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.partition",
        S441,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.quiescence",
        S442,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.retired",
        S443,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.temporary",
        S444,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.timer_absent",
        S445,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.timer_common",
        S446,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.timer_disjoint",
        S447,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.timer_excluded",
        S448,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.timer_guarded",
        S449,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.timer_single",
        S450,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.timer_spread",
        S451,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.timer_wrong",
        S452,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "obligations.transform_both",
        S453,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.transform_none",
        S454,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.transform_one",
        S455,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.transform_target",
        S456,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "obligations.trigger",
        S457,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
];
const RETRIES: &[Case] = &[
    (
        "retries.conflict_once_ordinary_flow",
        S458,
        r#"{"capability":"Effects","focus":"App::Ledger::ordinary_flow","kind":"proof"}"#,
    ),
    (
        "retries.conflict_once_strict_flow",
        S458,
        r#"{"capability":"Effects","focus":"App::Ledger::strict_flow","kind":"proof"}"#,
    ),
    (
        "retries.conflict_twice_ordinary_flow",
        S459,
        r#"{"capability":"Effects","focus":"App::Ledger::ordinary_flow","kind":"proof"}"#,
    ),
    (
        "retries.conflict_twice_strict_flow",
        S459,
        r#"{"capability":"Effects","focus":"App::Ledger::strict_flow","kind":"proof"}"#,
    ),
    (
        "retries.goto_rollback",
        S460,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.goto_unknown",
        S461,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.inner",
        S462,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.ledger_bare",
        S463,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.ledger_deleted",
        S464,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.ledger_omitted",
        S465,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.ledger_rc",
        S466,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.ledger_rethrow",
        S467,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.ledger_spread",
        S468,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.ledger_strict",
        S469,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.ledger_three",
        S470,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.ledger_typo",
        S471,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.ledger_unhandled",
        S472,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.ledger_unknown",
        S473,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.ledger_unused",
        S474,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.lock_duplicate",
        S475,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.lock_logic",
        S476,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.lock_max",
        S231,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.lock_max_duplicate",
        S477,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.lock_max_shared",
        S478,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.lock_none",
        S479,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.lock_on",
        S231,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.lock_on_duplicate",
        S480,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.lock_on_shared",
        S481,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.lock_tx",
        S482,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.lock_unknown",
        S483,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.missing",
        S484,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.missing_entry",
        S485,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.nested",
        S486,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.noentry_rollback",
        S487,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.noentry_unknown",
        S488,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.override",
        S489,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.rethrow_rollback",
        S490,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.rethrow_unknown",
        S491,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.retry_rollback",
        S492,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.retry_unknown",
        S493,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.step_duplicate",
        S494,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.step_in_tx",
        S495,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.step_logic",
        S496,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.step_max",
        S277,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.step_max_duplicate",
        S497,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.step_max_shared",
        S498,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.step_none",
        S499,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.step_on",
        S277,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.step_on_duplicate",
        S500,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.step_on_shared",
        S501,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.step_unknown",
        S502,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.transaction_duplicate",
        S503,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.transaction_max",
        S493,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.transaction_max_duplicate",
        S504,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.transaction_max_shared",
        S505,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.transaction_none",
        S506,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.transaction_on",
        S493,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.transaction_on_duplicate",
        S507,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "retries.transaction_on_shared",
        S508,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "retries.transaction_unknown",
        S509,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
];
const SOURCES: &[Case] = &[
    (
        "sources.after_done",
        S510,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.ambiguous_slots",
        S511,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.ambiguous_transition",
        S512,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.bad_key",
        S513,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.bad_pending",
        S514,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.bare",
        S515,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.before_replay",
        S516,
        r#"{"capability":"Effects","focus":"All","kind":"proof","max_states":4}"#,
    ),
    (
        "sources.bool_checked",
        S517,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.bool_either",
        S518,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.bool_impossible",
        S519,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.bool_read_again",
        S520,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.closed",
        S516,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.closed_cutoff",
        S516,
        r#"{"capability":"Effects","focus":"All","kind":"proof","max_states":2}"#,
    ),
    (
        "sources.coincident",
        S521,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.crash_escape",
        S522,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.default",
        S523,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.defaults",
        S524,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.dispatch",
        S4,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.dispatch_duplicate",
        S525,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.dispatch_locks",
        S526,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.dispatch_shared",
        S527,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.dispatch_transforms",
        S528,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.dispatch_writes",
        S529,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.duplicates",
        S4,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.duplicates_duplicate",
        S530,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.duplicates_shared",
        S531,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.escape",
        S532,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.events",
        S4,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.events_duplicate",
        S533,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.events_shared",
        S534,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.extra_machine",
        S535,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.fifo_active",
        S536,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.fifo_inactive",
        S537,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.flow",
        S538,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.goto_env",
        S539,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.goto_logic",
        S540,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.goto_ok",
        S541,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.guard",
        S542,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.guard_open",
        S543,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.invokes",
        S4,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.invokes_duplicate",
        S544,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.invokes_shared",
        S545,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.local",
        S546,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.message_1",
        S547,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.message_2",
        S548,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.mixed",
        S549,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.mixed_crash",
        S550,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.multiple",
        S551,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.named",
        S552,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.negative",
        S553,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.no_counter",
        S554,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.no_obligation",
        S555,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.no_pending",
        S556,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.on_error",
        S557,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.one_actor",
        S558,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.ordering",
        S559,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.ordering_duplicate",
        S560,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.ordering_shared",
        S561,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.ordinary",
        S562,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.other_slots",
        S563,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.over",
        S564,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.over_both",
        S565,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.over_duplicate",
        S566,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.overflow",
        S567,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.peer_peer",
        S568,
        r#"{"capability":"Effects","focus":"A::peer","kind":"proof"}"#,
    ),
    (
        "sources.peer_process",
        S568,
        r#"{"capability":"Effects","focus":"A::process","kind":"proof"}"#,
    ),
    (
        "sources.pending_ack",
        S569,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.pending_ordinary",
        S562,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.pending_transient",
        S4,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.per",
        S570,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.per_duplicate",
        S571,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.per_shared",
        S572,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.precondition",
        S573,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.recurring",
        S4,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.recurring_duplicate",
        S574,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.recurring_shared",
        S575,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.replay",
        S576,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.retry_forced",
        S577,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.slot_ack",
        S578,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.slot_ordinary",
        S579,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.slot_transient",
        S580,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.slots",
        S4,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.slots_duplicate",
        S581,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.slots_shared",
        S582,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.transition",
        S583,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.two_disabled",
        S30,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.uncovered",
        S7,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.wave_caught",
        S584,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.wave_direct",
        S585,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.wave_forced",
        S586,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.wave_pendingless",
        S587,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.wave_retry",
        S588,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.web_false1",
        S589,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.web_false2",
        S590,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.web_true1",
        S591,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.web_true2",
        S592,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "sources.word",
        S593,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.wrong_dispatch",
        S594,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.wrong_slot",
        S595,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.wrong_target",
        S596,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "sources.zero",
        S597,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
];
const TRANSPORT: &[Case] = &[
    (
        "transport.ack",
        S598,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.assumed",
        S599,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.dead_letter",
        S600,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.dispatched",
        S601,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.dispatched_shared",
        S602,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.dlq",
        S603,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.dlq_duplicate",
        S604,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.dlq_spread",
        S605,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.fifo",
        S601,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.fifo_duplicate",
        S606,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.fifo_spread",
        S607,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.global",
        S608,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.global_duplicate",
        S609,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.global_spread",
        S610,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.grant_702_buried",
        S611,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.grant_702_empty",
        S612,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.grant_702_local",
        S613,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.grant_702_missing",
        S614,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.grant_702_named",
        S615,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.grant_702_private",
        S616,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.grant_702_scalar",
        S617,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.grant_702_unknown",
        S618,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.grant_708_buried",
        S619,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.grant_708_empty",
        S620,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.grant_708_local",
        S621,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.grant_708_missing",
        S622,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.grant_708_named",
        S589,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.grant_708_private",
        S623,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.grant_708_scalar",
        S624,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.grant_708_unknown",
        S625,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.least",
        S601,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.least_duplicate",
        S626,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.least_spread",
        S627,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.most",
        S628,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.most_duplicate",
        S629,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.most_spread",
        S630,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.nack",
        S631,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.nack_three",
        S632,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.no_delivery",
        S633,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.no_enforce",
        S634,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.no_order",
        S635,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.no_source",
        S636,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.nonterminal",
        S637,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.nonterminal_duplicate",
        S638,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.nonterminal_spread",
        S639,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.payload_alias",
        S640,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.payload_assigned",
        S641,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.payload_projection",
        S642,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.payload_void",
        S643,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.per",
        S601,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.per_duplicate",
        S644,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.per_key",
        S645,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.per_key_duplicate",
        S646,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.per_key_spread",
        S647,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.per_missing",
        S648,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.per_missing_duplicate",
        S649,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.per_missing_spread",
        S650,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.per_spread",
        S651,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.publish",
        S652,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.publish_retry",
        S653,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.removed",
        S654,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.signed",
        S655,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.stale_ack",
        S656,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.stale_dead_letter",
        S657,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.stale_nack",
        S658,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.terminal",
        S659,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.terminal_ack",
        S660,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.terminal_duplicate",
        S661,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.terminal_spread",
        S662,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.three",
        S254,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.three_duplicate",
        S663,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.three_spread",
        S664,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.unordered",
        S665,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.unordered_duplicate",
        S666,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.unordered_spread",
        S667,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_dedup",
        S668,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_dedup_duplicate",
        S669,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_dedup_shared",
        S670,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_ed",
        S671,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_ed_duplicate",
        S672,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_ed_shared",
        S673,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_gate",
        S674,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_global",
        S675,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_global_duplicate",
        S676,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_global_shared",
        S677,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_hmac",
        S668,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_hmac_duplicate",
        S678,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_hmac_shared",
        S679,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_missing_dedup",
        S680,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_missing_dedup_duplicate",
        S681,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_missing_dedup_shared",
        S682,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_missing_per",
        S683,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_missing_per_duplicate",
        S684,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_missing_per_shared",
        S685,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_no_dedup",
        S686,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_no_signature",
        S687,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_no_verifier",
        S688,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_no_window",
        S689,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_none",
        S690,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_none_duplicate",
        S691,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_none_shared",
        S692,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_order",
        S668,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_order_duplicate",
        S693,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_order_shared",
        S694,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_payload_alias",
        S695,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.web_payload_assigned",
        S696,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_payload_double",
        S697,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_payload_missing",
        S698,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.web_payload_typed",
        S699,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.window_0",
        S700,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.window_0_duplicate",
        S701,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.window_0_shared",
        S702,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.window_1",
        S703,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.window_1_duplicate",
        S704,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.window_1_shared",
        S705,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.window_300000",
        S706,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.window_300000_duplicate",
        S707,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.window_300000_shared",
        S708,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.window_86400000",
        S709,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.window_86400000_duplicate",
        S710,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.window_86400000_shared",
        S711,
        r#"{"capability":"Effects","focus":"All","kind":"proof"}"#,
    ),
    (
        "transport.window_86400001",
        S712,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.window_86400001_duplicate",
        S713,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
    (
        "transport.window_86400001_shared",
        S714,
        r#"{"capability":"Effects","focus":"All","kind":"analyze"}"#,
    ),
];
const S0: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: Int(0..0) creates [Pending] } }\n  port handle(msg: Int(0..0)) { requires: input.msg == 0 returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: false, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S1: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: Int(0..4093) creates [Pending] } }\n  port handle(msg: Int(0..4093)) { requires: input.msg == 0 returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: false, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S2: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: Int(0..4094) creates [Pending] } }\n  port handle(msg: Int(0..4094)) { requires: input.msg == 0 returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: false, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S3: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 0]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S4: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S5: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 170141183460469231731687303715884105727]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S6: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 170141183460469231731687303715884105728]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S7: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 2]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S8: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 3]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S9: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: -170141183460469231731687303715884105728]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S10: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: -170141183460469231731687303715884105729]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S11: &str = r#"{"a.faro":"namespace A\nattrs limit = [instances: 0]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S12: &str = r#"{"a.faro":"namespace A\nattrs limit = [instances: 1]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S13: &str = r#"{"a.faro":"namespace A\nattrs limit = [instances: 170141183460469231731687303715884105727]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S14: &str = r#"{"a.faro":"namespace A\nattrs limit = [instances: 170141183460469231731687303715884105728]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S15: &str = r#"{"a.faro":"namespace A\nattrs limit = [instances: 2]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S16: &str = r#"{"a.faro":"namespace A\nattrs limit = [instances: 3]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S17: &str = r#"{"a.faro":"namespace A\nattrs limit = [instances: -170141183460469231731687303715884105728]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S18: &str = r#"{"a.faro":"namespace A\nattrs limit = [instances: -170141183460469231731687303715884105729]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S19: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [instances: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit(n: 0)]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S20: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [instances: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit(n: 1)]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S21: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [instances: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit(n: 170141183460469231731687303715884105727)]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S22: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [instances: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit(n: 170141183460469231731687303715884105728)]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S23: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [instances: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit(n: 2)]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S24: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [instances: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit(n: 3)]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S25: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [instances: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit(n: -170141183460469231731687303715884105728)]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S26: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [instances: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', ...limit(n: -170141183460469231731687303715884105729)]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S27: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 0, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S28: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 170141183460469231731687303715884105727, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S29: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 170141183460469231731687303715884105728, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S30: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S31: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 3, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S32: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: -170141183460469231731687303715884105728, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S33: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: -170141183460469231731687303715884105729, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S34: &str = r#"{"a.faro":"namespace A\nattrs limit = [max_actors: 0]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S35: &str = r#"{"a.faro":"namespace A\nattrs limit = [max_actors: 1]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S36: &str = r#"{"a.faro":"namespace A\nattrs limit = [max_actors: 170141183460469231731687303715884105727]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S37: &str = r#"{"a.faro":"namespace A\nattrs limit = [max_actors: 170141183460469231731687303715884105728]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S38: &str = r#"{"a.faro":"namespace A\nattrs limit = [max_actors: 2]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S39: &str = r#"{"a.faro":"namespace A\nattrs limit = [max_actors: 3]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S40: &str = r#"{"a.faro":"namespace A\nattrs limit = [max_actors: -170141183460469231731687303715884105728]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S41: &str = r#"{"a.faro":"namespace A\nattrs limit = [max_actors: -170141183460469231731687303715884105729]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S42: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [max_actors: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit(n: 0), relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S43: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [max_actors: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit(n: 1), relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S44: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [max_actors: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit(n: 170141183460469231731687303715884105727), relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S45: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [max_actors: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit(n: 170141183460469231731687303715884105728), relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S46: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [max_actors: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit(n: 2), relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S47: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [max_actors: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit(n: 3), relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S48: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [max_actors: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit(n: -170141183460469231731687303715884105728), relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S49: &str = r#"{"a.faro":"namespace A\nattrs limit(n: Int) = [max_actors: n]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { ...limit(n: -170141183460469231731687303715884105729), relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S50: &str = r#"{"a.faro":"namespace A\nobligation O0\nobligation O1\nobligation O2\nobligation O3\nobligation O4\nobligation O5\nobligation O6\nobligation O7\nobligation O8\nobligation O9\nobligation O10\nobligation O11\nobligation O12\nobligation O13\nobligation O14\nobligation O15\nobligation O16\nobligation O17\nobligation O18\nobligation O19\nobligation O20\nobligation O21\nobligation O22\nobligation O23\nobligation O24\nobligation O25\nobligation O26\nobligation O27\nobligation O28\nobligation O29\nobligation O30\nobligation O31\nobligation O32\nobligation O33\nobligation O34\nobligation O35\nobligation O36\nobligation O37\nobligation O38\nobligation O39\nobligation O40\nobligation O41\nobligation O42\nobligation O43\nobligation O44\nobligation O45\nobligation O46\nobligation O47\nobligation O48\nobligation O49\nobligation O50\nobligation O51\nobligation O52\nobligation O53\nobligation O54\nobligation O55\nobligation O56\nobligation O57\nobligation O58\nobligation O59\nobligation O60\nobligation O61\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void creates [O0, O1, O2, O3, O4, O5, O6, O7, O8, O9, O10, O11, O12, O13, O14, O15, O16, O17, O18, O19, O20, O21, O22, O23, O24, O25, O26, O27, O28, O29, O30, O31, O32, O33, O34, O35, O36, O37, O38, O39, O40, O41, O42, O43, O44, O45, O46, O47, O48, O49, O50, O51, O52, O53, O54, O55, O56, O57, O58, O59, O60, O61], env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S51: &str = r#"{"a.faro":"namespace A\nobligation O0\nobligation O1\nobligation O2\nobligation O3\nobligation O4\nobligation O5\nobligation O6\nobligation O7\nobligation O8\nobligation O9\nobligation O10\nobligation O11\nobligation O12\nobligation O13\nobligation O14\nobligation O15\nobligation O16\nobligation O17\nobligation O18\nobligation O19\nobligation O20\nobligation O21\nobligation O22\nobligation O23\nobligation O24\nobligation O25\nobligation O26\nobligation O27\nobligation O28\nobligation O29\nobligation O30\nobligation O31\nobligation O32\nobligation O33\nobligation O34\nobligation O35\nobligation O36\nobligation O37\nobligation O38\nobligation O39\nobligation O40\nobligation O41\nobligation O42\nobligation O43\nobligation O44\nobligation O45\nobligation O46\nobligation O47\nobligation O48\nobligation O49\nobligation O50\nobligation O51\nobligation O52\nobligation O53\nobligation O54\nobligation O55\nobligation O56\nobligation O57\nobligation O58\nobligation O59\nobligation O60\nobligation O61\nobligation O62\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void creates [O0, O1, O2, O3, O4, O5, O6, O7, O8, O9, O10, O11, O12, O13, O14, O15, O16, O17, O18, O19, O20, O21, O22, O23, O24, O25, O26, O27, O28, O29, O30, O31, O32, O33, O34, O35, O36, O37, O38, O39, O40, O41, O42, O43, O44, O45, O46, O47, O48, O49, O50, O51, O52, O53, O54, O55, O56, O57, O58, O59, O60, O61, O62], env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S52: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 3]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 3, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S53: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active', 'S0', 'S1', 'S2', 'S3', 'S4', 'S5', 'S6', 'S7', 'S8', 'S9', 'S10', 'S11', 'S12', 'S13', 'S14', 'S15', 'S16', 'S17', 'S18', 'S19', 'S20', 'S21', 'S22', 'S23', 'S24', 'S25', 'S26', 'S27'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S54: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active', 'S0', 'S1', 'S2', 'S3', 'S4', 'S5', 'S6', 'S7', 'S8', 'S9', 'S10', 'S11', 'S12', 'S13', 'S14', 'S15', 'S16', 'S17', 'S18', 'S19', 'S20', 'S21', 'S22', 'S23', 'S24', 'S25', 'S26', 'S27', 'S28'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S55: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [remote0, remote1, remote2, remote3, remote4, remote5, remote6, remote7, remote8, remote9, remote10, remote11, remote12, remote13, remote14, remote15, remote16, remote17, remote18, remote19, remote20, remote21, remote22, remote23, remote24, remote25, remote26, remote27, remote28, remote29, remote30, remote31, remote32, remote33, remote34, remote35, remote36, remote37, remote38, remote39, remote40, remote41, remote42, remote43, remote44, remote45, remote46, remote47, remote48, remote49, remote50, remote51, remote52, remote53, remote54, remote55, remote56, remote57, remote58, remote59, remote60, remote61, remote62, remote63, remote64, remote65, remote66, remote67, remote68, remote69, remote70, remote71, remote72, remote73, remote74, remote75, remote76, remote77, remote78, remote79, remote80, remote81, remote82, remote83, remote84, remote85, remote86, remote87, remote88, remote89, remote90, remote91, remote92, remote93, remote94, remote95, remote96, remote97, remote98, remote99, remote100, remote101, remote102, remote103, remote104, remote105, remote106, remote107, remote108, remote109, remote110, remote111, remote112, remote113, remote114, remote115, remote116, remote117, remote118, remote119, remote120, remote121, remote122, remote123, remote124, remote125, remote126, remote127], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S56: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    \n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S57: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [input.id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S58: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n    again: gateway.charge(id: input.account, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S59: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  clock_ok: \"Clock is synchronized.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [clock_ok, debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S60: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 2, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S61: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  route_up: \"The route responds.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  dlq: DeadLetters,\n  relaxed_by: [broker_durable, route_up],\n  dead_letter_failure: none(dlq: DeadLetters, relaxed_by: route_up),\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1, relaxed_by: [route_up],\n  }\n  steps {\n    route: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S62: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  route_up: \"The route responds.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  dlq: DeadLetters,\n  relaxed_by: [broker_durable, route_up],\n  dead_letter_failure: none(dlq: DeadLetters, relaxed_by: route_up),\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1, without_relaxations: [route_up],\n  }\n  steps {\n    route: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S63: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  route_up: \"The route responds.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  dlq: DeadLetters,\n  relaxed_by: [broker_durable, route_up],\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    route: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S64: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  route_up: \"The route responds.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  relaxed_by: [broker_durable, route_up],\n  dead_letter_failure: none(dlq: DeadLetters, relaxed_by: route_up),\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    route: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S65: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs redirect = [dlq: Backup]\nrelaxations {\n  route_up: \"The route responds.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  ...redirect,\n  relaxed_by: [broker_durable, route_up],\n  dead_letter_failure: none(dlq: DeadLetters, relaxed_by: route_up),\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    route: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n\n[terminal: true, relaxed_by: [broker_durable]] @message Backup {payload: OrderCreatedEvent}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S66: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  route_up: \"The route responds.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  terminal: true,\n  dlq: DeadLetters,\n  relaxed_by: [broker_durable, route_up],\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S67: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  route_up: \"The route responds.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  dlq: Missing,\n  relaxed_by: [broker_durable, route_up],\n  dead_letter_failure: none(dlq: Missing, relaxed_by: route_up),\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    route: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S68: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  route_up: \"The route responds.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable, route_up]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  dlq: DeadLetters,\n  relaxed_by: [broker_durable],\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    route: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S69: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id, input.id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S70: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S71: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' when true creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S72: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, without_relaxations: [debit_once], relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S73: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n    again: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S74: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S75: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 3)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S76: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp, bank], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp, bank], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 3)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S77: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [...local],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S78: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S79: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [missing],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S80: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    \n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S81: &str = r#"{"a.faro":"namespace A\nrelaxations { mail_up: \"Mail service responds.\" }\ncomponent gateway {\n [external: [smtp], relaxed_by: [mail_up], external_failure: none(resources: [smtp], relaxed_by: mail_up)]\n port notify() { returns {ok: void, env_err: ['Down']} }\n port sender()\n port other()\n}\nflow a for gateway.sender {\n concurrency {conflicts: [b], relaxed_by: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\nflow b for gateway.other {\n concurrency {conflicts: [a], without_relaxations: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\n"}"#;
const S82: &str = r#"{"a.faro":"namespace A\nrelaxations { mail_up: \"Mail service responds.\" }\ncomponent gateway {\n [external: [smtp], relaxed_by: [mail_up]]\n port notify() { returns {ok: void, env_err: []} }\n port sender()\n port other()\n}\nflow a for gateway.sender {\n concurrency {conflicts: [b], relaxed_by: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\nflow b for gateway.other {\n concurrency {conflicts: [a], without_relaxations: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\n"}"#;
const S83: &str = r#"{"a.faro":"namespace A\nrelaxations { mail_up: \"Mail service responds.\" }\ncomponent gateway {\n [external: [smtp], relaxed_by: [mail_up]]\n port notify() { returns {ok: void} }\n port sender()\n port other()\n}\nflow a for gateway.sender {\n concurrency {conflicts: [b], relaxed_by: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\nflow b for gateway.other {\n concurrency {conflicts: [a], without_relaxations: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\n"}"#;
const S84: &str = r#"{"a.faro":"namespace A\nrelaxations { mail_up: \"Mail service responds.\" }\ncomponent gateway {\n [external: [smtp], relaxed_by: [mail_up]]\n port notify() { returns {ok: void, env_err: ['Down']} }\n port sender()\n port other()\n}\nflow a for gateway.sender {\n concurrency {conflicts: [b], relaxed_by: [mail_up]}\n steps { send: gateway.notify() catch { 'Down' => return ok() } return ok() }\n}\nflow b for gateway.other {\n concurrency {conflicts: [a], without_relaxations: [mail_up]}\n steps { send: gateway.notify() catch { 'Down' => return ok() } return ok() }\n}\n"}"#;
const S85: &str = r#"{"a.faro":"namespace A\nrelaxations { mail_up: \"Mail service responds.\" }\ncomponent gateway {\n [external: [smtp], relaxed_by: [mail_up], external_failure: none(resources: [other], relaxed_by: mail_up)]\n port notify() { returns {ok: void, env_err: []} }\n port sender()\n port other()\n}\nflow a for gateway.sender {\n concurrency {conflicts: [b], relaxed_by: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\nflow b for gateway.other {\n concurrency {conflicts: [a], without_relaxations: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\n"}"#;
const S86: &str = r#"{"a.faro":"namespace A\nrelaxations { mail_up: \"Mail service responds.\" }\ncomponent gateway {\n [external: [smtp], relaxed_by: [mail_up], external_failure: none(resources: [smtp], relaxed_by: mail_up)]\n port notify() { returns {ok: void, env_err: []} }\n port sender()\n port other()\n}\nflow a for gateway.sender {\n concurrency {conflicts: [b], relaxed_by: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\nflow b for gateway.other {\n concurrency {conflicts: [a], without_relaxations: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\n"}"#;
const S87: &str = r#"{"a.faro":"namespace A\nrelaxations { mail_up: \"Mail service responds.\" }\ncomponent gateway {\n [relaxed_by: [mail_up], external_failure: none(resources: [smtp], relaxed_by: mail_up)]\n port notify() { returns {ok: void, env_err: []} }\n port sender()\n port other()\n}\nflow a for gateway.sender {\n concurrency {conflicts: [b], relaxed_by: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\nflow b for gateway.other {\n concurrency {conflicts: [a], without_relaxations: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\n"}"#;
const S88: &str = r#"{"a.faro":"namespace A\nattrs mail = [external: [smtp]]\nrelaxations { mail_up: \"Mail service responds.\" }\ncomponent gateway {\n [...mail, relaxed_by: [mail_up], external_failure: none(resources: [smtp], relaxed_by: mail_up)]\n port notify() { returns {ok: void, env_err: ['Down']} }\n port sender()\n port other()\n}\nflow a for gateway.sender {\n concurrency {conflicts: [b], relaxed_by: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\nflow b for gateway.other {\n concurrency {conflicts: [a], without_relaxations: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\n"}"#;
const S89: &str = r#"{"a.faro":"namespace A\nattrs mail = [external: [smtp]]\nrelaxations { mail_up: \"Mail service responds.\" }\ncomponent gateway {\n [...mail, relaxed_by: [mail_up]]\n port notify() { returns {ok: void, env_err: []} }\n port sender()\n port other()\n}\nflow a for gateway.sender {\n concurrency {conflicts: [b], relaxed_by: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\nflow b for gateway.other {\n concurrency {conflicts: [a], without_relaxations: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\n"}"#;
const S90: &str = r#"{"a.faro":"namespace A\nattrs mail = [external: [smtp]]\nrelaxations { mail_up: \"Mail service responds.\" }\ncomponent gateway {\n [...mail, relaxed_by: [mail_up]]\n port notify() { returns {ok: void} }\n port sender()\n port other()\n}\nflow a for gateway.sender {\n concurrency {conflicts: [b], relaxed_by: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\nflow b for gateway.other {\n concurrency {conflicts: [a], without_relaxations: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\n"}"#;
const S91: &str = r#"{"a.faro":"namespace A\nattrs mail = [external: [smtp]]\nrelaxations { mail_up: \"Mail service responds.\" }\ncomponent gateway {\n [...mail, relaxed_by: [mail_up]]\n port notify() { returns {ok: void, env_err: ['Down']} }\n port sender()\n port other()\n}\nflow a for gateway.sender {\n concurrency {conflicts: [b], relaxed_by: [mail_up]}\n steps { send: gateway.notify() catch { 'Down' => return ok() } return ok() }\n}\nflow b for gateway.other {\n concurrency {conflicts: [a], without_relaxations: [mail_up]}\n steps { send: gateway.notify() catch { 'Down' => return ok() } return ok() }\n}\n"}"#;
const S92: &str = r#"{"a.faro":"namespace A\nattrs mail = [external: [smtp]]\nrelaxations { mail_up: \"Mail service responds.\" }\ncomponent gateway {\n [...mail, relaxed_by: [mail_up], external_failure: none(resources: [other], relaxed_by: mail_up)]\n port notify() { returns {ok: void, env_err: []} }\n port sender()\n port other()\n}\nflow a for gateway.sender {\n concurrency {conflicts: [b], relaxed_by: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\nflow b for gateway.other {\n concurrency {conflicts: [a], without_relaxations: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\n"}"#;
const S93: &str = r#"{"a.faro":"namespace A\nattrs mail = [external: [smtp]]\nrelaxations { mail_up: \"Mail service responds.\" }\ncomponent gateway {\n [...mail, relaxed_by: [mail_up], external_failure: none(resources: [smtp], relaxed_by: mail_up)]\n port notify() { returns {ok: void, env_err: []} }\n port sender()\n port other()\n}\nflow a for gateway.sender {\n concurrency {conflicts: [b], relaxed_by: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\nflow b for gateway.other {\n concurrency {conflicts: [a], without_relaxations: [mail_up]}\n steps { send: gateway.notify() return ok() }\n}\n"}"#;
const S94: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port recharge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n    again: gateway.recharge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S95: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S96: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs debit = [external: [psp], idempotent_by: [id]]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    ...debit, writes: [db.payments],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S97: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    without_relaxations: [debit_once], retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S98: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [input.on],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [input.on], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(on: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(on: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(on: input.on, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S99: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs debit = [external: [psp], idempotent_by: [id]]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    ...debit, writes: [db.payments],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 3)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S100: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs debit = [external: [psp, bank], idempotent_by: [id]]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    ...debit, writes: [db.payments],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp, bank], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 3)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S101: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [account, id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [account, id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S102: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id, account],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id, account], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S103: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: unknown_on_err]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S104: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [account],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S105: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [backup], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S106: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S107: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 2, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S108: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [service]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(psp: psp, writes: db.payments, env_err: 'Timeout')\n  [\n    idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S109: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(psp: psp, writes: gateway, env_err: 'Timeout')\n  [\n    idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S110: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(psp: psp, writes: db.payments, env_err: 'CardDeclined')\n  [\n    idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S111: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(psp: psp, writes: db.payments, env_err: 'Timeout')\n  [\n    idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S112: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(psp: psp, writes: db.payments, env_err: 'Timeout')\n  [\n    idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S113: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(psp: psp, writes: db.payments, env_err: 'Timeout')\n  [\n    env_from: ['Captured'], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S114: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(psp: psp, writes: db.payments, env_err: 'Timeout')\n  [\n    \n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S115: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(psp: psp, writes: db.payments, env_err: 'Timeout')\n  [\n    idempotent_by: [input.id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S116: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(writes: db.payments, env_err: 'Timeout')\n  [\n    idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S117: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(psp: psp, writes: db.payments, env_err: 'Timeout')\n  [\n    idempotent_by: [id],\n    relaxed_by: [debit_once],\n\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S118: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(psp: psp, writes: db.payments, env_err: 'Timeout')\n  [\n    idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S119: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(env_from: ['Captured'], psp: psp, writes: db.payments, env_err: 'Timeout')\n  [\n    idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S120: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(relaxed_by: [debit_once], psp: psp, writes: db.payments, env_err: 'Timeout')\n  [\n    idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S121: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(idem_key: id, psp: psp, writes: db.payments, env_err: 'Timeout')\n  [\n    idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S122: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::patterns::idempotent_external\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  @idempotent_external(psp: psp, writes: db.payments, env_err: Timeout)\n  [\n    idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S123: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: []] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S124: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: []] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S125: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [service]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S126: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [external: [psp]]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], ...probe, writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S127: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [external: [psp]]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    ...probe, writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S128: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    env_from: ['Captured'], external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S129: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [env_from: ['Captured']]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    env_from: ['Captured'], ...probe, external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S130: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [env_from: ['Captured']]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    ...probe, external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S131: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined' when false],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S132: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [idempotent_by: [id]]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id], ...probe,\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S133: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [idempotent_by: [id]]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], ...probe,\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S134: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nlock gate\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    guard: lock(gate) {\n    pay: gateway.charge(id: input.id, account: input.account)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n    }\n      return ok()\n  }\n}\n"}"#;
const S135: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, lock: db, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S136: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, lock: db, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S137: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], nondet, writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S138: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [nondet]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], nondet, ...probe, writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S139: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [nondet]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], ...probe, writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S140: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void when false creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S141: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    ambig: 'Uncharged' -> self on charge.env_err('Timeout')\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S142: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs debit = [external: [psp], idempotent_by: [id]]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    ...debit, writes: [db.payments],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S143: &str = r#"{"a.faro":"namespace A\nrelaxations { rb: \"Rollback.\" }\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational { schema t { [pk] id: Uuid } }\ndatastore other: relational { schema t { [pk] id: Uuid } }\ncomponent c {\n port run()\n [writes: [db.t, other.t], external: [bank, psp]]\n port send() {returns {ok: void, env_err: ['Timeout']}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb]} steps { pay: c.send() catch {'Timeout' => return ok()} return ok() }}\n"}"#;
const S144: &str = r#"{"a.faro":"namespace A\nrelaxations { rb: \"Rollback.\" }\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational { schema t { [pk] id: Uuid } }\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore other: relational { schema t { [pk] id: Uuid } }\ncomponent c {\n port run()\n [writes: [db.t, other.t], external: [bank, psp]]\n port send() {returns {ok: void, env_err: ['Timeout']}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb]} steps { pay: c.send() catch {'Timeout' => return ok()} return ok() }}\n"}"#;
const S145: &str = r#"{"a.faro":"namespace A\nrelaxations { rb: \"Rollback.\" }\ndatastore db: relational { schema t { [pk] id: Uuid } }\ndatastore other: relational { schema t { [pk] id: Uuid } }\ncomponent c {\n port run()\n [writes: [db.t, other.t], external: [bank, psp]]\n port send() {returns {ok: void, env_err: ['Timeout']}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb]} steps { pay: c.send() catch {'Timeout' => return ok()} return ok() }}\n"}"#;
const S146: &str = r#"{"a.faro":"namespace A\nrelaxations { rb: \"Rollback.\" }\ndatastore db: relational { schema t { [pk] id: Uuid } }\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore other: relational { schema t { [pk] id: Uuid } }\ncomponent c {\n port run()\n [writes: [db.t, other.t], external: [bank, psp]]\n port send() {returns {ok: void, env_err: ['Timeout']}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb]} steps { pay: c.send() catch {'Timeout' => return ok()} return ok() }}\n"}"#;
const S147: &str = r#"{"a.faro":"namespace A\nrelaxations { rb: \"Rollback.\" }\ndatastore other: relational { schema t { [pk] id: Uuid } }\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational { schema t { [pk] id: Uuid } }\ncomponent c {\n port run()\n [writes: [other.t, db.t], external: [psp, bank]]\n port send() {returns {ok: void, env_err: ['Timeout']}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb]} steps { pay: c.send() catch {'Timeout' => return ok()} return ok() }}\n"}"#;
const S148: &str = r#"{"a.faro":"namespace A\nrelaxations { rb: \"Rollback.\" }\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore other: relational { schema t { [pk] id: Uuid } }\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational { schema t { [pk] id: Uuid } }\ncomponent c {\n port run()\n [writes: [other.t, db.t], external: [psp, bank]]\n port send() {returns {ok: void, env_err: ['Timeout']}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb]} steps { pay: c.send() catch {'Timeout' => return ok()} return ok() }}\n"}"#;
const S149: &str = r#"{"a.faro":"namespace A\nrelaxations { rb: \"Rollback.\" }\ndatastore other: relational { schema t { [pk] id: Uuid } }\ndatastore db: relational { schema t { [pk] id: Uuid } }\ncomponent c {\n port run()\n [writes: [other.t, db.t], external: [psp, bank]]\n port send() {returns {ok: void, env_err: ['Timeout']}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb]} steps { pay: c.send() catch {'Timeout' => return ok()} return ok() }}\n"}"#;
const S150: &str = r#"{"a.faro":"namespace A\nrelaxations { rb: \"Rollback.\" }\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore other: relational { schema t { [pk] id: Uuid } }\ndatastore db: relational { schema t { [pk] id: Uuid } }\ncomponent c {\n port run()\n [writes: [other.t, db.t], external: [psp, bank]]\n port send() {returns {ok: void, env_err: ['Timeout']}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb]} steps { pay: c.send() catch {'Timeout' => return ok()} return ok() }}\n"}"#;
const S151: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], pure, writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S152: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [pure]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], pure, ...probe, writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S153: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [pure]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], ...probe, writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S154: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], reads: [db.payments], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S155: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [reads: [db.payments]]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], reads: [db.payments], ...probe, writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S156: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [reads: [db.payments]]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], ...probe, writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S157: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S158: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t, env_err: 'Down') [reads: [db.t]]\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S159: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t, env_err: 'Down')\n port touch() {returns {ok: void when false}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S160: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(gate, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S161: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t, lock: gate, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S162: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t)\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() return ok()} }\n"}"#;
const S163: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() return ok()} }\n"}"#;
const S164: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.missing, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S165: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t, env_err: Down)\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S166: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S167: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t, env_err: 'Down') [reads: [db.t]]\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S168: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t, env_err: 'Down')\n port touch() {returns {ok: void when false}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S169: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(gate, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S170: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t, lock: gate, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S171: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t)\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() return ok()} }\n"}"#;
const S172: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() return ok()} }\n"}"#;
const S173: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.missing, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S174: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_ro(db.t, env_err: Down)\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S175: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S176: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, env_err: 'Down') [reads: [db.t]]\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S177: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, env_err: 'Down')\n port touch() {returns {ok: void when false}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S178: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(gate, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S179: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, lock: gate, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S180: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t)\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() return ok()} }\n"}"#;
const S181: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() return ok()} }\n"}"#;
const S182: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.missing, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S183: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, env_err: Down)\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S184: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S185: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, env_err: 'Down') [reads: [db.t]]\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S186: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, env_err: 'Down')\n port touch() {returns {ok: void when false}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S187: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(gate, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S188: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, lock: gate, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S189: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t)\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() return ok()} }\n"}"#;
const S190: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() return ok()} }\n"}"#;
const S191: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.missing, env_err: 'Down')\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S192: &str = r#"{"a.faro":"namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: unknown_on_err]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, env_err: Down)\n port touch() {returns {ok: void}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n"}"#;
const S193: &str = r#"{"app/ledger.faro":"namespace App::Ledger\nuse std::patterns::{tx_ro,tx_rw}\n\nrelaxations { rb: \"Writes roll back.\" }\n[isolation: read_committed, commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    inspect_two: ['Open','Done'] -> self on tail_port\n  }\n  [writes: [db.rows_one]]\n  port write_one() {returns {ok: void, env_err: ['Busy']}}\n  @tx_ro(db.rows_two, env_err: 'Busy')\n  port tail_port()\n\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [rb] }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n      tail: store.tail_port()\n    }\n      \n      catch { 'Busy' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S194: &str = r#"{"app/ledger.faro":"namespace App::Ledger\nuse std::patterns::{tx_ro,tx_rw}\n\nrelaxations { rb: \"Writes roll back.\" }\n[isolation: read_committed, commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    inspect_two: ['Open','Done'] -> self on tail_port\n  }\n  [writes: [db.rows_one]]\n  port write_one() {returns {ok: void, env_err: ['Busy']}}\n  @tx_ro(db.rows_two, env_err: 'Down')\n  port tail_port()\n\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [rb] }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n      tail: store.tail_port()\n    }\n      \n      catch { 'Busy' => return ok() 'Down' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S195: &str = r#"{"app/ledger.faro":"namespace App::Ledger\nuse std::patterns::{tx_ro,tx_rw}\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    inspect_two: ['Open','Done'] -> self on tail_port\n  }\n  [writes: [db.rows_one]]\n  port write_one() {returns {ok: void, env_err: ['Busy']}}\n  @tx_ro(db.rows_two, env_err: 'Busy')\n  port tail_port()\n\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n      tail: store.tail_port()\n    }\n      \n      catch { 'Busy' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S196: &str = r#"{"app/ledger.faro":"namespace App::Ledger\nuse std::patterns::{tx_ro,tx_rw}\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    inspect_two: ['Open','Done'] -> self on tail_port\n  }\n  [writes: [db.rows_one]]\n  port write_one() {returns {ok: void, env_err: ['Busy']}}\n  @tx_ro(db.rows_two, env_err: 'Down')\n  port tail_port()\n\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n      tail: store.tail_port()\n    }\n      \n      catch { 'Busy' => return ok() 'Down' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S197: &str = r#"{"app/ledger.faro":"namespace App::Ledger\nuse std::patterns::{tx_ro,tx_rw}\n\nrelaxations { rb: \"Writes roll back.\" }\n[isolation: read_committed, commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on tail_port\n  }\n  [writes: [db.rows_one]]\n  port write_one() {returns {ok: void, env_err: ['Busy']}}\n  @tx_rw(db.rows_two, env_err: 'Busy')\n  port tail_port()\n\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [rb] }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n      tail: store.tail_port()\n    }\n      \n      catch { 'Busy' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S198: &str = r#"{"app/ledger.faro":"namespace App::Ledger\nuse std::patterns::{tx_ro,tx_rw}\n\nrelaxations { rb: \"Writes roll back.\" }\n[isolation: read_committed, commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on tail_port\n  }\n  [writes: [db.rows_one]]\n  port write_one() {returns {ok: void, env_err: ['Busy']}}\n  @tx_rw(db.rows_two, env_err: 'Down')\n  port tail_port()\n\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [rb] }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n      tail: store.tail_port()\n    }\n      \n      catch { 'Busy' => return ok() 'Down' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S199: &str = r#"{"app/ledger.faro":"namespace App::Ledger\nuse std::patterns::{tx_ro,tx_rw}\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on tail_port\n  }\n  [writes: [db.rows_one]]\n  port write_one() {returns {ok: void, env_err: ['Busy']}}\n  @tx_rw(db.rows_two, env_err: 'Busy')\n  port tail_port()\n\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n      tail: store.tail_port()\n    }\n      \n      catch { 'Busy' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S200: &str = r#"{"app/ledger.faro":"namespace App::Ledger\nuse std::patterns::{tx_ro,tx_rw}\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on tail_port\n  }\n  [writes: [db.rows_one]]\n  port write_one() {returns {ok: void, env_err: ['Busy']}}\n  @tx_rw(db.rows_two, env_err: 'Down')\n  port tail_port()\n\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n      tail: store.tail_port()\n    }\n      \n      catch { 'Busy' => return ok() 'Down' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S201: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nlock gate\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [reads: [db.payments]] port read_row()\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    guard: transaction(db) {\n    check_row: gateway.read_row()\n    pay: gateway.charge(id: input.id, account: input.account)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n    }\n      return ok()\n  }\n}\n"}"#;
const S202: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nlock gate\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: unknown_on_err]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [writes: [db.payments]] port confirm() {returns {ok: void, env_err: ['Busy']}}\n  [reads: [db.payments]] port read_row()\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    batch: ['Uncharged', 'Captured'] -> self on confirm { net_captures += 1 }\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    guard: transaction(db) {\n    check_row: gateway.read_row()\n    pay: gateway.charge(id: input.id, account: input.account)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      confirm_order: gateway.confirm()\n    } catch { 'Busy' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const MIXED_ROLLBACK: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nlock gate\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [writes: [db.payments]] port confirm() {returns {ok: void, env_err: ['Busy']}}\n  [reads: [db.payments]] port read_row()\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    batch: ['Uncharged', 'Captured'] -> self on confirm { net_captures += 1 }\n    decline: 'Uncharged' -> 'Captured' on charge.logic_err('CardDeclined') { net_captures += 1 }\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    guard: transaction(db) {\n    check_row: gateway.read_row()\n    pay: gateway.charge(id: input.id, account: input.account)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      confirm_order: gateway.confirm()\n    } catch { 'Busy' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S203: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nlock gate\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [writes: [db.payments]] port confirm() {returns {ok: void, env_err: ['Busy']}}\n  [reads: [db.payments]] port read_row()\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    batch: ['Uncharged', 'Captured'] -> self on confirm { net_captures += 1 }\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    guard: transaction(db) {\n    check_row: gateway.read_row()\n    pay: gateway.charge(id: input.id, account: input.account)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      confirm_order: gateway.confirm()\n    } catch { 'Busy' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S204: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nlock gate\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: unknown_on_err]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [writes: [db.payments]] port confirm() {returns {ok: void, env_err: ['Busy']}}\n  [reads: [db.payments]] port read_row()\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    batch: ['Uncharged', 'Captured'] -> self on confirm { net_captures += 1 }\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    guard: transaction(db) {\n    check_row: gateway.read_row()\n    pay: gateway.charge(id: input.id, account: input.account)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      confirm_order: gateway.confirm()\n    } catch { 'Busy' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S205: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    ambig: ['Uncharged', 'Captured'] -> uncertain[not_applied, applied] on charge.env_err('Timeout')\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S206: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"Żółć 🚦 No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S207: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: unknown_on_err]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S208: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], reads: [db.missing], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S209: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [writes: [db.payments]]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], ...probe, idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S210: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [writes: [db.payments]]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], ...probe, idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S211: &str = r#"{"a.faro":"namespace A\ntype Flag = Bool\nstruct Boxed {value: Option<Flag>}\ndatastore db: relational {\n schema parent { a: Uuid b: Uuid pk(a,b) }\n schema child { x: Uuid y: Uuid unique(x,y) fk(x) -> db.parent(a,b) }\n}\ncomponent c {port read_row() {returns {ok: Pick<db.parent, [a,b]>}}}\n"}"#;
const S212: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], max_attempts: 0)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S213: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 0]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S214: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...budget(n: 0))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S215: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], max_attempts: 16)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S216: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 16]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S217: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...budget(n: 16))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S218: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], max_attempts: 17)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S219: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 17]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S220: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...budget(n: 17))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S221: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], max_attempts: 1)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S222: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 1]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S223: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...budget(n: 1))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S224: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], max_attempts: 255)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S225: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 255]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S226: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...budget(n: 255))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S227: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], max_attempts: 256)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S228: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 256]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S229: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...budget(n: 256))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S230: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...budget())\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S231: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S232: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 3]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S233: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...budget(n: 3))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S234: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'])\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S235: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 0, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S236: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs fixed = [max_attempts: 0]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...fixed, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S237: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs budget(n: Int = 3) = [max_attempts: n]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...budget(n: 0), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S238: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 16, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 2,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack() catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S239: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs fixed = [max_attempts: 16]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...fixed, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 2,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack() catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S240: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs budget(n: Int = 3) = [max_attempts: n]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...budget(n: 16), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 2,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack() catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S241: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 17, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S242: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs fixed = [max_attempts: 17]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...fixed, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S243: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs budget(n: Int = 3) = [max_attempts: n]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...budget(n: 17), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S244: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 1, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 2,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack() catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S245: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs fixed = [max_attempts: 1]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...fixed, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 2,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack() catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S246: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs budget(n: Int = 3) = [max_attempts: n]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...budget(n: 1), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 2,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack() catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S247: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 255, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S248: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs fixed = [max_attempts: 255]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...fixed, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S249: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs budget(n: Int = 3) = [max_attempts: n]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...budget(n: 255), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S250: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 256, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S251: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs fixed = [max_attempts: 256]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...fixed, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S252: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs budget(n: Int = 3) = [max_attempts: n]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...budget(n: 256), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S253: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs budget(n: Int = 3) = [max_attempts: n]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...budget(), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 2,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack() catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S254: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S255: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs fixed = [max_attempts: 3]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...fixed, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 2,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack() catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S256: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs budget(n: Int = 3) = [max_attempts: n]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...budget(n: 3), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 2,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack() catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S257: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 2,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack() catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S258: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], max_attempts: 0)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S259: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 0]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S260: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...budget(n: 0))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S261: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], max_attempts: 16)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S262: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 16]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S263: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...budget(n: 16))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S264: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], max_attempts: 17)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S265: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 17]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S266: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...budget(n: 17))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S267: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], max_attempts: 1)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S268: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 1]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S269: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...budget(n: 1))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S270: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], max_attempts: 255)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S271: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 255]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S272: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...budget(n: 255))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S273: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], max_attempts: 256)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S274: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 256]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S275: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...budget(n: 256))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S276: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...budget())\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S277: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S278: &str = r#"{"a.faro":"namespace A\nattrs fixed = [max_attempts: 3]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...fixed)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S279: &str = r#"{"a.faro":"namespace A\nattrs budget(n: Int = 3) = [max_attempts: n]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...budget(n: 3))\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S280: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'])\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S281: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 0)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S282: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs fixed = [max_attempts: 0]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...fixed)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S283: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs budget(n: Int = 3) = [max_attempts: n]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...budget(n: 0))\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S284: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 16)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S285: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs fixed = [max_attempts: 16]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...fixed)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S286: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs budget(n: Int = 3) = [max_attempts: n]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...budget(n: 16))\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S287: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 17)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S288: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs fixed = [max_attempts: 17]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...fixed)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S289: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs budget(n: Int = 3) = [max_attempts: n]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...budget(n: 17))\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S290: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 1)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S291: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs fixed = [max_attempts: 1]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...fixed)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S292: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs budget(n: Int = 3) = [max_attempts: n]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...budget(n: 1))\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S293: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 255)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S294: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs fixed = [max_attempts: 255]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...fixed)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S295: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs budget(n: Int = 3) = [max_attempts: n]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...budget(n: 255))\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S296: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 256)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S297: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs fixed = [max_attempts: 256]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...fixed)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S298: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs budget(n: Int = 3) = [max_attempts: n]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...budget(n: 256))\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S299: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs budget(n: Int = 3) = [max_attempts: n]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...budget())\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S300: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 3)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S301: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs fixed = [max_attempts: 3]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...fixed)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S302: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs budget(n: Int = 3) = [max_attempts: n]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...budget(n: 3))\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S303: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'])\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S304: &str = r#"{"a.faro":"namespace A\ntype Flag = Bool\nstruct Boxed {value: Flag?}\ndatastore db: relational {\n schema parent { a: Uuid b: Uuid pk(a,b) }\n schema child { x: Uuid y: Uuid unique(x,y) fk(x,y) -> db.parent(a,b) }\n}\ncomponent c {port read_row() {returns {ok: Pick<db.parent, [a,b]>}}}\n"}"#;
const S305: &str = r#"{"a.faro":"namespace A\n[cleanup_via: order_ledger.abortRefund] obligation O\ncomponent order_ledger {\n port run()\n port start() {returns {ok: void creates [O]}}\n port abortRefund() {returns {ok: void}}\n}\nflow f for order_ledger.run {steps {a: order_ledger.start() b: order_ledger.abortRefund() return ok()}}\n"}"#;
const S306: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent order_ledger {\n port run()\n port start() {returns {ok: void creates [O]}}\n port abortRefund() {returns {ok: void discharges [O]}}\n}\nflow f for order_ledger.run {steps {a: order_ledger.start() b: order_ledger.abortRefund() return ok()}}\n"}"#;
const S307: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent order_ledger {\n port run()\n port start() {returns {ok: void creates [O]}}\n port abortRefund() {returns {ok: void discharges [O]}}\n}\nflow f for order_ledger.run {steps {a: order_ledger.start() return ok()}}\n"}"#;
const S308: &str = r#"{"a.faro":"namespace A\n[cleanup_via: order_ledger.abortRefund] obligation O\ncomponent order_ledger {\n port run()\n port start() {returns {ok: void creates [O]}}\n port abortRefund() {returns {ok: void discharges [O]}}\n}\nflow f for order_ledger.run {steps {a: order_ledger.start() b: order_ledger.abortRefund() return ok()}}\n"}"#;
const S309: &str = r#"{"a.faro":"namespace A\n[cleanup_via: query_engine.discardScratch] obligation O\ncomponent query_engine {\n port run()\n port start() {returns {ok: void creates [O]}}\n port discardScratch() {returns {ok: void}}\n}\nflow f for query_engine.run {steps {a: query_engine.start() b: query_engine.discardScratch() return ok()}}\n"}"#;
const S310: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent query_engine {\n port run()\n port start() {returns {ok: void creates [O]}}\n port discardScratch() {returns {ok: void discharges [O]}}\n}\nflow f for query_engine.run {steps {a: query_engine.start() b: query_engine.discardScratch() return ok()}}\n"}"#;
const S311: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent query_engine {\n port run()\n port start() {returns {ok: void creates [O]}}\n port discardScratch() {returns {ok: void discharges [O]}}\n}\nflow f for query_engine.run {steps {a: query_engine.start() return ok()}}\n"}"#;
const S312: &str = r#"{"a.faro":"namespace A\n[cleanup_via: query_engine.discardScratch] obligation O\ncomponent query_engine {\n port run()\n port start() {returns {ok: void creates [O]}}\n port discardScratch() {returns {ok: void discharges [O]}}\n}\nflow f for query_engine.run {steps {a: query_engine.start() b: query_engine.discardScratch() return ok()}}\n"}"#;
const S313: &str = r#"{"a.faro":"namespace A\n[cleanup_via: smt_adapter.popFrame] obligation O\ncomponent smt_adapter {\n port run()\n port start() {returns {ok: void creates [O]}}\n port popFrame() {returns {ok: void}}\n}\nflow f for smt_adapter.run {steps {a: smt_adapter.start() b: smt_adapter.popFrame() return ok()}}\n"}"#;
const S314: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent smt_adapter {\n port run()\n port start() {returns {ok: void creates [O]}}\n port popFrame() {returns {ok: void discharges [O]}}\n}\nflow f for smt_adapter.run {steps {a: smt_adapter.start() b: smt_adapter.popFrame() return ok()}}\n"}"#;
const S315: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent smt_adapter {\n port run()\n port start() {returns {ok: void creates [O]}}\n port popFrame() {returns {ok: void discharges [O]}}\n}\nflow f for smt_adapter.run {steps {a: smt_adapter.start() return ok()}}\n"}"#;
const S316: &str = r#"{"a.faro":"namespace A\n[cleanup_via: smt_adapter.popFrame] obligation O\ncomponent smt_adapter {\n port run()\n port start() {returns {ok: void creates [O]}}\n port popFrame() {returns {ok: void discharges [O]}}\n}\nflow f for smt_adapter.run {steps {a: smt_adapter.start() b: smt_adapter.popFrame() return ok()}}\n"}"#;
const S317: &str = r#"{"a.faro":"namespace A\n[cleanup_via: audit_sink.recordReplayIncident] obligation O\ncomponent audit_sink {\n port run()\n port start() {returns {ok: void creates [O]}}\n port recordReplayIncident() {returns {ok: void}}\n}\nflow f for audit_sink.run {steps {a: audit_sink.start() b: audit_sink.recordReplayIncident() return ok()}}\n"}"#;
const S318: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent audit_sink {\n port run()\n port start() {returns {ok: void creates [O]}}\n port recordReplayIncident() {returns {ok: void discharges [O]}}\n}\nflow f for audit_sink.run {steps {a: audit_sink.start() b: audit_sink.recordReplayIncident() return ok()}}\n"}"#;
const S319: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent audit_sink {\n port run()\n port start() {returns {ok: void creates [O]}}\n port recordReplayIncident() {returns {ok: void discharges [O]}}\n}\nflow f for audit_sink.run {steps {a: audit_sink.start() return ok()}}\n"}"#;
const S320: &str = r#"{"a.faro":"namespace A\n[cleanup_via: audit_sink.recordReplayIncident] obligation O\ncomponent audit_sink {\n port run()\n port start() {returns {ok: void creates [O]}}\n port recordReplayIncident() {returns {ok: void discharges [O]}}\n}\nflow f for audit_sink.run {steps {a: audit_sink.start() b: audit_sink.recordReplayIncident() return ok()}}\n"}"#;
const S321: &str = r#"{"a.faro":"namespace A\n[cleanup_via: payment.refundPayment] obligation O\ncomponent payment {\n port run()\n port start() {returns {ok: void creates [O]}}\n port refundPayment() {returns {ok: void}}\n}\nflow f for payment.run {steps {a: payment.start() b: payment.refundPayment() return ok()}}\n"}"#;
const S322: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent payment {\n port run()\n port start() {returns {ok: void creates [O]}}\n port refundPayment() {returns {ok: void discharges [O]}}\n}\nflow f for payment.run {steps {a: payment.start() b: payment.refundPayment() return ok()}}\n"}"#;
const S323: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent payment {\n port run()\n port start() {returns {ok: void creates [O]}}\n port refundPayment() {returns {ok: void discharges [O]}}\n}\nflow f for payment.run {steps {a: payment.start() return ok()}}\n"}"#;
const S324: &str = r#"{"a.faro":"namespace A\n[cleanup_via: payment.refundPayment] obligation O\ncomponent payment {\n port run()\n port start() {returns {ok: void creates [O]}}\n port refundPayment() {returns {ok: void discharges [O]}}\n}\nflow f for payment.run {steps {a: payment.start() b: payment.refundPayment() return ok()}}\n"}"#;
const S325: &str = r#"{"a.faro":"namespace A\n[cleanup_via: inventory.releaseStock] obligation O\ncomponent inventory {\n port run()\n port start() {returns {ok: void creates [O]}}\n port releaseStock() {returns {ok: void}}\n}\nflow f for inventory.run {steps {a: inventory.start() b: inventory.releaseStock() return ok()}}\n"}"#;
const S326: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent inventory {\n port run()\n port start() {returns {ok: void creates [O]}}\n port releaseStock() {returns {ok: void discharges [O]}}\n}\nflow f for inventory.run {steps {a: inventory.start() b: inventory.releaseStock() return ok()}}\n"}"#;
const S327: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent inventory {\n port run()\n port start() {returns {ok: void creates [O]}}\n port releaseStock() {returns {ok: void discharges [O]}}\n}\nflow f for inventory.run {steps {a: inventory.start() return ok()}}\n"}"#;
const S328: &str = r#"{"a.faro":"namespace A\n[cleanup_via: inventory.releaseStock] obligation O\ncomponent inventory {\n port run()\n port start() {returns {ok: void creates [O]}}\n port releaseStock() {returns {ok: void discharges [O]}}\n}\nflow f for inventory.run {steps {a: inventory.start() b: inventory.releaseStock() return ok()}}\n"}"#;
const S329: &str = r#"{"a.faro":"namespace A\n[cleanup_via: token_store.revokeCompromisedFamily] obligation O\ncomponent token_store {\n port run()\n port start() {returns {ok: void creates [O]}}\n port revokeCompromisedFamily() {returns {ok: void}}\n}\nflow f for token_store.run {steps {a: token_store.start() b: token_store.revokeCompromisedFamily() return ok()}}\n"}"#;
const S330: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent token_store {\n port run()\n port start() {returns {ok: void creates [O]}}\n port revokeCompromisedFamily() {returns {ok: void discharges [O]}}\n}\nflow f for token_store.run {steps {a: token_store.start() b: token_store.revokeCompromisedFamily() return ok()}}\n"}"#;
const S331: &str = r#"{"a.faro":"namespace A\nobligation O\ncomponent token_store {\n port run()\n port start() {returns {ok: void creates [O]}}\n port revokeCompromisedFamily() {returns {ok: void discharges [O]}}\n}\nflow f for token_store.run {steps {a: token_store.start() return ok()}}\n"}"#;
const S332: &str = r#"{"a.faro":"namespace A\n[cleanup_via: token_store.revokeCompromisedFamily] obligation O\ncomponent token_store {\n port run()\n port start() {returns {ok: void creates [O]}}\n port revokeCompromisedFamily() {returns {ok: void discharges [O]}}\n}\nflow f for token_store.run {steps {a: token_store.start() b: token_store.revokeCompromisedFamily() return ok()}}\n"}"#;
const S333: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Committed', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S334: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [absent: 'Committed']\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Committed', ...probe, unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S335: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [absent: 'Committed']\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, ...probe, unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S336: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Expired', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S337: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [absent: 'Expired']\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Expired', ...probe, unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S338: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [absent: 'Expired']\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, ...probe, unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S339: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Held', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S340: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [absent: 'Held']\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Held', ...probe, unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S341: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [absent: 'Held']\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, ...probe, unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S342: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Released', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S343: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [absent: 'Released']\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Released', ...probe, unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S344: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [absent: 'Released']\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, ...probe, unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S345: &str = r#"{"a.faro":"namespace A\ntype Flag = Bool\nstruct Boxed {value: Option<Flag>}\ndatastore db: relational {\n schema parent { a: Uuid b: Uuid pk(a,b) }\n schema child { x: Uuid y: Uuid unique(x,z) fk(x,y) -> db.parent(a,b) }\n}\ncomponent c {port read_row() {returns {ok: Pick<db.parent, [a,b]>}}}\n"}"#;
const S346: &str = r#"{"a.faro":"namespace A\n/// A named condition.\nrelaxations { r: \"Only a description.\" }\npub component c {\n port run(x: Bool)\n port check(x: Bool) { returns {ok: Bool} ensures: result == input.x }\n}\nflow f for c.run {steps {a: let y = c.check(input.x) b: let _ = c.check(x: y) return ok()} compensate = missing()}\n"}"#;
const S347: &str = r#"{"a.faro":"namespace A\ncomponent c {\n port run(user_id: Uuid)\n [pure] port check()\n [external: [smtp_provider], idempotent_by: [user_id]]\n port send(user_id: Uuid) {returns {ok: void, env_err: ['Down']}}\n}\nflow f for c.run {steps {x: c.check() y: c.send(user_id: input.user_id) retry(on: ['Down'], max_attempts: 2) catch {'Down' => return ok()} return ok()}}\n"}"#;
const S348: &str = r#"{"a.faro":"namespace A\n/// A named condition.\nrelaxations { r: \"Only a description.\" }\npub component c {\n port run(x: Bool)\n port check(x: Bool) { returns {ok: Bool} ensures: result == input.x }\n}\nflow f for c.run {steps {a: let y = c.check(input.x) b: let _ = c.check(x: y) return ok()}}\n"}"#;
const S349: &str = r#"{"a.faro":"namespace A\n/// A named condition.\nrelaxations { r: \"Only a description.\" }\ninternal component c {\n port run(x: Bool)\n port check(x: Bool) { returns {ok: Bool} ensures: result == input.x }\n}\nflow f for c.run {steps {a: let y = c.check(input.x) b: let _ = c.check(x: y) return ok()}}\n"}"#;
const S350: &str = r#"{"a.faro":"namespace A\nrelaxations { r: \"Only a description.\" }\npub component c {\n port run(x: Bool)\n port check(x: Bool) { returns {ok: Bool} ensures: result == input.x }\n}\nflow f for c.run {steps {a: let y = c.check(input.x) b: let _ = c.check(x: y) return ok()}}\n"}"#;
const S351: &str = r#"{"a.faro":"namespace A\n/// A named condition.\nrelaxations { r: \"Only a description.\" }\npub component c {\n port run(x: Bool)\n port check(x: Bool) { returns {ok: Bool} ensures: result == input.x }\n}\nflow f for c.run {steps {a: let y = c.check(input.x) b: let _ = c.check(x: y) return ok()}}\n/// orphan\n"}"#;
const S352: &str = r#"{"a.faro":"namespace A\nextern fn test(x: Bool) -> Bool\n/// A named condition.\nrelaxations { r: \"Only a description.\" }\npub component c {\n port run(x: Bool)\n port check(x: Bool) { returns {ok: Bool} ensures: result == input.x }\n}\nflow f for c.run {steps {a: let y = c.check(input.x) b: let _ = c.check(x: y) return ok()}}\n"}"#;
const S353: &str = r#"{"a.faro":"namespace A\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run(user_id: Uuid)\n [pure, writes: [db.t]] port check()\n [external: [smtp_provider], idempotent_by: [user_id]]\n port send(user_id: Uuid) {returns {ok: void, env_err: ['Down']}}\n}\nflow f for c.run {steps {x: c.check() y: c.send(user_id: input.user_id) retry(on: ['Down'], max_attempts: 2) catch {'Down' => return ok()} return ok()}}\n"}"#;
const S354: &str = r#"{"a.faro":"namespace A\ncomponent c {\n port run(user_id: Uuid)\n [effects: [pure]] port check()\n [effects: [external(smtp_provider)], idempotent: [user_id]]\n port send(user_id: Uuid) {returns {ok: void, env_err: ['Down']}}\n}\nflow f for c.run {steps {x: c.check() y: c.send(user_id: input.user_id) retry(on: ['Down'], max_attempts: 2) catch {'Down' => return ok()} return ok()}}\n"}"#;
const S355: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S356: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [per: db.t.id]\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, ...probe, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S357: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [per: db.t.id]\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [...probe, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S358: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [stored_in: db.t.status]\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, ...probe, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S359: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [stored_in: db.t.status]\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, ...probe, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S360: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [absent: 'Unseen']\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', ...probe, unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S361: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nattrs probe = [absent: 'Unseen']\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, ...probe, unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S362: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: Unseen, unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S363: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Missing'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S364: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(dup_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S365: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(expired_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S367: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(empty_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S368: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S369: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: missing(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S370: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, without_relaxations: [r]}\n steps {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => goto release_it}\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S371: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', initial: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S372: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n [states: ['A','B'], unless_relaxed_by: [r]] machine Another {'A' -> 'B' on undo}\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S373: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.other, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S374: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S375: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen']\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => goto release_it}\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S376: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  once_more: c.undo()\n  return ok()\n }\n}\n"}"#;
const S377: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.other, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S378: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: 'expires',\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S379: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen', unless_relaxed_by: [r]]\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo(),\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n  change: transaction(db) {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => return ok()}\n  }\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  return ok()\n }\n}\n"}"#;
const S380: &str = r#"{"a.faro":"namespace A\nuse std::bus::message\nrelaxations {r: \"Broker premise.\"}\n@message Item(max_attempts: 0, relaxed_by: [r]) {payload: Bool}\n"}"#;
const S381: &str = r#"{"a.faro":"namespace A\nuse std::bus::message\nrelaxations {r: \"Broker premise.\"}\n@message Item(max_attempts: 1, relaxed_by: [r]) {payload: Bool}\n"}"#;
const S382: &str = r#"{"a.faro":"namespace A\nuse std::bus::message\nrelaxations {r: \"Broker premise.\"}\n@message Item(max_attempts: 16, relaxed_by: [r]) {payload: Bool}\n"}"#;
const S383: &str = r#"{"a.faro":"namespace A\nuse std::bus::message\nrelaxations {r: \"Broker premise.\"}\n@message Item(max_attempts: 17, relaxed_by: [r]) {payload: Bool}\n"}"#;
const S384: &str = r#"{"a.faro":"namespace A\nuse std::bus::message\nrelaxations {r: \"Broker premise.\"}\n@message Item(max_attempts: 255, relaxed_by: [r]) {payload: Bool}\n"}"#;
const S385: &str = r#"{"a.faro":"namespace A\nuse std::bus::message\nrelaxations {r: \"Broker premise.\"}\n@message Item(max_attempts: 256, relaxed_by: [r]) {payload: Bool}\n"}"#;
const S386: &str = r#"{"a.faro":"namespace A\nuse std::bus::message\nrelaxations {r: \"Broker premise.\"}\n@message Item(max_attempts: 3, relaxed_by: [r]) {payload: Bool}\n"}"#;
const S387: &str = r#"{"a.faro":"namespace A\nuse std::bus::message\nrelaxations {r: \"Broker premise.\"}\n@message Item(relaxed_by: [r]) {payload: Bool}\n"}"#;
const S388: &str = r#"{"a.faro":"namespace A\ntype Flag = Bool\nstruct Boxed {value: Option<Flag>}\ndatastore db: relational {\n schema parent { a: Uuid b: Uuid pk(a,b) }\n schema child { x: Uuid y: Uuid unique(y,x) fk(x,y) -> db.parent(a,b) }\n}\ncomponent c {port read_row() {returns {ok: Pick<db.parent, [a,b]>}}}\n"}"#;
const S389: &str = r#"{"a.faro":"namespace A\nattrs policy = [pure]\n/// A named condition.\nrelaxations { r: \"Only a description.\" }\npub component c {\n port run(x: Bool)\n port check(x: Bool) { returns {ok: Bool} ensures: result == input.x }\n}\nflow f for c.run {steps {a: let y = c.check(...policy) b: let _ = c.check(x: y) return ok()}}\n"}"#;
const S390: &str = r#"{"a.faro":"namespace A\nrelaxations {r: \"First.\" s: \"Second.\"}\ncomponent c {port run() port other() port tick()\n [states: ['Ready','Expired']] machine M {counter n: Int(0..1) = 0\n [unless_relaxed_by: [r, s]] expire: 'Ready' -> 'Expired' on timer(close) { n += 1 }\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts: [g], relaxed_by: [r]} steps {a: c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts: [f], relaxed_by: [s]} steps {b: c.tick() return ok()}}\n"}"#;
const S391: &str = r#"{"a.faro":"namespace A\ntype Flag = Bool\nstruct Boxed {value: Option<Flag>}\ndatastore db: relational {\n schema parent { a: Uuid b: Uuid pk(a,b) }\n schema child { x: Uuid y: Uuid unique(x,y) fk(x,y) -> db.parent(a,b) }\n}\ncomponent c {port read_row() {returns {ok: Pick<db.parent, [a,b]>}}}\n"}"#;
const S392: &str = r#"{"a.faro":"namespace A\ndatastore db: relational {\n schema orders {[pk] id: Uuid}\n schema holds {[pk] id: Uuid  order_id: Fk<db.orders(id)>}\n}\n"}"#;
const S393: &str = r#"{"a.faro":"namespace A\ndatastore db: relational {\n schema orders {[pk] id: Uuid}\n schema holds {[pk] id: Uuid [uk] order_id: Fk<db.orders(id)>}\n}\n"}"#;
const S394: &str = r#"{"a.faro":"namespace A\ndatastore db: relational {\n schema orders {[pk] id: Uuid}\n schema holds {[pk] id: Uuid [unique] order_id: Fk<db.orders(id)>}\n}\n"}"#;
const S395: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S396: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, cleanup_via: gateway.refund] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [compensation] port refund() { returns {ok: void discharges_if_active [ChargeObligation], env_err: ['Down']} }\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => goto undo\n        'Timeout' => goto undo\n      }\n    undo: gateway.refund() catch { 'Down' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S397: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: async] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S398: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: async, allow_open_on_err: true] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S399: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [compensation] port refund() { returns {ok: void discharges_if_active [ChargeObligation], env_err: ['Down']} }\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => goto undo\n        'Timeout' => goto undo\n      }\n    undo: gateway.refund() catch { 'Down' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S400: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [compensation] port refund() { returns {ok: void discharges_if_active [ChargeObligation], env_err: ['Down']} }\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => goto undo\n        'Timeout' => goto undo\n      }\n    undo: gateway.refund() catch { 'Down' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S401: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\nobligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S402: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, allow_open_on_err: false] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return env_err('Timeout')\n        'Timeout' => return env_err('Timeout')\n      }\n      return ok()\n  }\n}\n"}"#;
const S403: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [allow_open_on_err: false]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, allow_open_on_err: false, ...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return env_err('Timeout')\n        'Timeout' => return env_err('Timeout')\n      }\n      return ok()\n  }\n}\n"}"#;
const S404: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [allow_open_on_err: false]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, ...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return env_err('Timeout')\n        'Timeout' => return env_err('Timeout')\n      }\n      return ok()\n  }\n}\n"}"#;
const S405: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, allow_open_on_err: true] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return env_err('Timeout')\n        'Timeout' => return env_err('Timeout')\n      }\n      return ok()\n  }\n}\n"}"#;
const S406: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [allow_open_on_err: true]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, allow_open_on_err: true, ...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return env_err('Timeout')\n        'Timeout' => return env_err('Timeout')\n      }\n      return ok()\n  }\n}\n"}"#;
const S407: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [allow_open_on_err: true]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, ...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return env_err('Timeout')\n        'Timeout' => return env_err('Timeout')\n      }\n      return ok()\n  }\n}\n"}"#;
const S408: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, env_err: ['Bad' transforms [O] => P]}}\n @reconcile_outbox(table: db.t, lock: gate, transforms: [O] => P)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S409: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [check: on_flow_exit]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit, ...probe]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S410: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [check: on_flow_exit]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[...probe]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S411: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [scope: flow]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, ...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S412: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [scope: flow]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S413: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, allow_open_on_err: false] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return logic_err('Declined')\n        'Timeout' => return logic_err('Declined')\n      }\n      return ok()\n  }\n}\n"}"#;
const S414: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [allow_open_on_err: false]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, allow_open_on_err: false, ...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return logic_err('Declined')\n        'Timeout' => return logic_err('Declined')\n      }\n      return ok()\n  }\n}\n"}"#;
const S415: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [allow_open_on_err: false]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, ...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return logic_err('Declined')\n        'Timeout' => return logic_err('Declined')\n      }\n      return ok()\n  }\n}\n"}"#;
const S416: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, allow_open_on_err: true] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return logic_err('Declined')\n        'Timeout' => return logic_err('Declined')\n      }\n      return ok()\n  }\n}\n"}"#;
const S417: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [allow_open_on_err: true]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, allow_open_on_err: true, ...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return logic_err('Declined')\n        'Timeout' => return logic_err('Declined')\n      }\n      return ok()\n  }\n}\n"}"#;
const S418: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [allow_open_on_err: true]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, ...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return logic_err('Declined')\n        'Timeout' => return logic_err('Declined')\n      }\n      return ok()\n  }\n}\n"}"#;
const S419: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, allow_open_on_err: false] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S420: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [allow_open_on_err: false]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, allow_open_on_err: false, ...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S421: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [allow_open_on_err: false]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, ...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S422: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, allow_open_on_err: true] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S423: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [allow_open_on_err: true]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, allow_open_on_err: true, ...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S424: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nattrs probe = [allow_open_on_err: true]\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, ...probe] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid) { returns { ok: void, logic_err: ['Declined'], env_err: ['Timeout'] } }\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once] }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S425: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n @reconcile_outbox(table: db.t, lock: gate, transforms: [O] => Missing)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S426: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n @reconcile_outbox(table: db.t, lock: missing, transforms: [O] => P)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S427: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n @reconcile_outbox(table: gate, lock: gate, transforms: [O] => P)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S428: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n \n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S429: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n @reconcile_outbox(table: db.t, lock: gate, transforms: [O] => P)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S430: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n @reconcile_outbox(table: db.t, lock: gate, transforms: [] => P)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S431: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, env_err: ['Bad']}}\n @reconcile_outbox(table: db.t, lock: gate, transforms: [O] => P)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S432: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n [relaxed_by: [wal], compensation] port clean() {returns {ok: void transforms [O] => P}}\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S433: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n [relaxed_by: [wal], compensation]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S434: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n @reconcile_outbox(lock: gate, transforms: [O] => P)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S435: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n @reconcile_outbox(table: db.t, lock: gate, transforms: [O])\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S436: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n @reconcile_outbox(table: db.t, lock: gate, transforms: [O] => P)\n \n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S437: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n @reconcile_outbox(table: db.t, relaxed_by: [wal], lock: gate, transforms: [O] => P)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S438: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n @reconcile_outbox(table: db.t, lock: gate)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S439: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n @reconcile_outbox(table: db.t, transforms: [O] => P)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S440: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, logic_err: ['Bad']}}\n [relaxed_by: [wal]] port clean() {returns {ok: void transforms [O] => P}}\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S441: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: partition] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S442: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_quiescence]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S443: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow, cleanup_via: gateway.charge] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S444: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [compensation] port refund() { returns {ok: void discharges_if_active [ChargeObligation], env_err: ['Down']} }\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => goto undo\n        'Timeout' => goto undo\n      }\n    undo: gateway.refund() catch { 'Down' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S445: &str = r#"{"a.faro":"namespace A\nrelaxations {r: \"First.\" s: \"Second.\"}\ncomponent c {port run() port other() port tick()\n [states: ['Ready','Expired']] machine M {\n  expire: 'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts: [g], relaxed_by: [r]} steps {a: c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts: [f], relaxed_by: [s]} steps {b: c.tick() return ok()}}\n"}"#;
const S446: &str = r#"{"a.faro":"namespace A\nrelaxations {r: \"First.\" s: \"Second.\"}\ncomponent c {port run() port other() port tick()\n [states: ['Ready','Expired']] machine M {\n [unless_relaxed_by: [r, s]] expire: 'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts: [g], relaxed_by: [s]} steps {a: c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts: [f], relaxed_by: [s]} steps {b: c.tick() return ok()}}\n"}"#;
const S447: &str = r#"{"a.faro":"namespace A\nrelaxations {r: \"First.\" s: \"Second.\"}\ncomponent c {port run() port other() port tick()\n [states: ['Ready','Expired']] machine M {\n [unless_relaxed_by: [r, s]] expire: 'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts: [g], relaxed_by: [r]} steps {a: c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts: [f], relaxed_by: [s]} steps {b: c.tick() return ok()}}\n"}"#;
const S448: &str = r#"{"a.faro":"namespace A\nrelaxations {r: \"First.\" s: \"Second.\"}\ncomponent c {port run() port other() port tick()\n [states: ['Ready','Expired']] machine M {\n [unless_relaxed_by: [r, s]] expire: 'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts: [g], without_relaxations: [r]} steps {a: c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts: [f], without_relaxations: [s]} steps {b: c.tick() return ok()}}\n"}"#;
const S449: &str = r#"{"a.faro":"namespace A\nrelaxations {r: \"First.\" s: \"Second.\"}\ncomponent c {port run() port other() port tick()\n [states: ['Ready','Expired']] machine M {\n [unless_relaxed_by: [r, s]] expire: 'Ready' -> 'Expired' on timer(close) when false\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts: [g], relaxed_by: [r]} steps {a: c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts: [f], relaxed_by: [s]} steps {b: c.tick() return ok()}}\n"}"#;
const S450: &str = r#"{"a.faro":"namespace A\nrelaxations {r: \"First.\" s: \"Second.\"}\ncomponent c {port run() port other() port tick()\n [states: ['Ready','Expired']] machine M {\n [unless_relaxed_by: [r, s]] expire: 'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {max_actors: 1, relaxed_by: [r]} steps {a: c.tick() return ok()}}\n"}"#;
const S451: &str = r#"{"a.faro":"namespace A\nattrs hidden = [unless_relaxed_by: [r, s]]\nrelaxations {r: \"First.\" s: \"Second.\"}\ncomponent c {port run() port other() port tick()\n [states: ['Ready','Expired']] machine M {\n [...hidden] expire: 'Ready' -> 'Expired' on timer(close)\n ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts: [g], relaxed_by: [r]} steps {a: c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts: [f], relaxed_by: [s]} steps {b: c.tick() return ok()}}\n"}"#;
const S452: &str = r#"{"a.faro":"namespace A\nrelaxations {r: \"First.\" s: \"Second.\"}\ncomponent c {port run() port other() port tick()\n [states: ['Ready','Expired']] machine M {\n  expire: 'Ready' -> 'Expired' on timer(close)\n[unless_relaxed_by: [r, s]] ['Ready','Expired'] -> self on tick\n }}\nflow f for c.run {concurrency {conflicts: [g], relaxed_by: [r]} steps {a: c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts: [f], relaxed_by: [s]} steps {b: c.tick() return ok()}}\n"}"#;
const S453: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nobligation Q\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O, Q]}}\n port work() {returns {ok: void, env_err: ['Bad']}}\n @reconcile_outbox(table: db.t, lock: gate, transforms: [O, Q] => P)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S454: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nobligation Q\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void }}\n port work() {returns {ok: void, env_err: ['Bad']}}\n @reconcile_outbox(table: db.t, lock: gate, transforms: [O, Q] => P)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S455: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nobligation Q\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O]}}\n port work() {returns {ok: void, env_err: ['Bad']}}\n @reconcile_outbox(table: db.t, lock: gate, transforms: [O, Q] => P)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S456: &str = r#"{"a.faro":"namespace A\nuse std::patterns::reconcile_outbox\nrelaxations {wal: \"Writer persists.\"}\nobligation O\nobligation P\nobligation Q\nlock gate\ndatastore db: relational {schema t {[pk] id: Uuid}}\ncomponent c {\n port run()\n port start() {returns {ok: void creates [O, P]}}\n port work() {returns {ok: void, env_err: ['Bad']}}\n @reconcile_outbox(table: db.t, lock: gate, transforms: [O, Q] => P)\n [relaxed_by: [wal]]\n port clean()\n}\nflow f for c.run { concurrency {max_actors: 2}\n steps { x: c.start() y: c.work() catch {'Bad' => goto recover} return ok() }\n compensate { recover: c.clean() return ok() }\n}\n"}"#;
const S457: &str = r#"{"app/payments.faro":"namespace App::Payments\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exitt]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n"}"#;
const S458: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      retry(on: ['SerializationConflict'], max_attempts: 2)\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S459: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Middle', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Middle', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Middle', 'Done'] -> self on read_row\n    finish_status: 'Open' -> 'Middle' on finish\n    next_status: ['Middle', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      retry(on: ['SerializationConflict'], max_attempts: 2)\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n    change_again: transaction(db) {\n      read_again: store.read_row()\n      write_again: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S460: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations { rb: \"Writes roll back.\" }\n[isolation: read_committed, commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [rb] }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => goto cleanup }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 2)\n      catch { 'Busy' => rethrow }\n    cleanup: store.read_row()\n      return ok()\n  }\n}\n"}"#;
const S461: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => goto cleanup }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 2)\n      catch { 'Busy' => rethrow }\n    cleanup: store.read_row()\n      return ok()\n  }\n}\n"}"#;
const S462: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work() catch {'Other' => return ok()}\n   second: c.work()\n  } retry(on: ['Busy'], max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S463: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S464: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S465: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S466: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S467: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: []\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S468: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs policy = [isolation: read_committed]\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[...policy]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S469: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S470: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    max_actors: 3, conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S471: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializabl]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S472: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      retry(on: ['SerializationConflict'])\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S473: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: missing)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S474: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs unused = [isolation: serializable]\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: serializable(relaxed_by: r)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      catch { 'SerializationConflict' => rethrow }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n"}"#;
const S475: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy', 'Busy'], max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S476: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Denied'], max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S477: &str = r#"{"a.faro":"namespace A\nattrs probe = [max_attempts: 3]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], max_attempts: 3, ...probe)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S478: &str = r#"{"a.faro":"namespace A\nattrs probe = [max_attempts: 3]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...probe)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S479: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } \n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S480: &str = r#"{"a.faro":"namespace A\nattrs probe = [on: ['Busy']]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Busy'], ...probe, max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S481: &str = r#"{"a.faro":"namespace A\nattrs probe = [on: ['Busy']]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(...probe, max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S482: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nlock gate\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    outer: lock(gate) {change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      \n      catch { 'Busy' => rethrow }\n    } retry(on: ['Busy'], max_attempts: 3)\n      return ok()\n  }\n}\n"}"#;
const S483: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work()\n   second: c.work()\n  } retry(on: ['Never'], max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S484: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], max_attempts: 3)\n   \n  return ok()\n }\n}\n"}"#;
const S485: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run()\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S486: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   inner: lock(inside) { first: c.work() } retry(on: ['Other'], max_attempts: 2)\n   second: c.work()\n  } retry(on: ['Busy'], max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S487: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations { rb: \"Writes roll back.\" }\n[isolation: read_committed, commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: []\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [rb] }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 2)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S488: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: []\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 2)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S489: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  block: lock(gate) {\n   first: c.work() retry(on: ['Other'], max_attempts: 2)\n   second: c.work()\n  } retry(on: ['Busy'], max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S490: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations { rb: \"Writes roll back.\" }\n[isolation: read_committed, commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [rb] }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => rethrow }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 2)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S491: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => rethrow }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 2)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S492: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nrelaxations { rb: \"Writes roll back.\" }\n[isolation: read_committed, commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [rb] }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 2)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S493: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 2)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S494: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy', 'Busy'], max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S495: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one() retry(on: ['Busy'], max_attempts: 3)\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 2)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S496: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Denied'], max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S497: &str = r#"{"a.faro":"namespace A\nattrs probe = [max_attempts: 3]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], max_attempts: 3, ...probe)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S498: &str = r#"{"a.faro":"namespace A\nattrs probe = [max_attempts: 3]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...probe)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S499: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() \n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S500: &str = r#"{"a.faro":"namespace A\nattrs probe = [on: ['Busy']]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Busy'], ...probe, max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S501: &str = r#"{"a.faro":"namespace A\nattrs probe = [on: ['Busy']]\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(...probe, max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S502: &str = r#"{"a.faro":"namespace A\n[rank: 1] lock gate\n[rank: 2] lock inside\n[rank: 3] lock call_gate\ncomponent c {\n port run() {returns {ok: void, env_err: ['Busy']}}\n [acquires: [call_gate], releases: [call_gate]]\n port work() {returns {ok: void, logic_err: ['Denied' when true], env_err: ['Busy', 'Other']}}\n}\nflow f for c.run {concurrency {max_actors: 1}\n steps {\n  first: c.work() retry(on: ['Never'], max_attempts: 3)\n   catch { 'Busy' => rethrow 'Other' | 'Denied' => return ok() }\n  return ok()\n }\n}\n"}"#;
const S503: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy', 'Busy'], max_attempts: 2)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S504: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs probe = [max_attempts: 2]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], max_attempts: 2, ...probe)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S505: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs probe = [max_attempts: 2]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...probe)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S506: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      \n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S507: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs probe = [on: ['Busy']]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Busy'], ...probe, max_attempts: 2)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S508: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\nattrs probe = [on: ['Busy']]\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(...probe, max_attempts: 2)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S509: &str = r#"{"app/ledger.faro":"namespace App::Ledger\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows_one {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n  [writable_by_components: [store]]\n  schema rows_two {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows_one.status, states: ['Open', 'Done']]\n  machine StatusOne {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_one: 'Open' -> 'Done' on write_one\n  }\n  [stored_in: db.rows_two.status, states: ['Open', 'Done']]\n  machine StatusTwo {\n    finish_two: 'Open' -> 'Done' on write_two\n  }\n  [reads: [db.rows_one]]\n  port read_row()\n  [writes: [db.rows_one]]\n  port write_one() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n  [writes: [db.rows_two]]\n  port write_two() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\n[deps: [store]]\ncomponent service {\n  port submit() {\n    returns {\n      ok: void\n      env_err: ['Busy']\n    }\n  }\n}\n\nflow submit_flow for service.submit {\n  concurrency { max_actors: 1 }\n  steps {\n    change: transaction(db) {\n      first: store.write_one()\n        catch { 'Busy' => return ok() }\n      second: store.write_two()\n      tail: store.read_row()\n    }\n      retry(on: ['Never'], max_attempts: 2)\n      catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S510: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: false, max_events: 1, max_duplicates: 1]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S511: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: ['Ready','Idle'] -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S512: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> self on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S513: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n per: worker.Slot.missing, recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S514: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: flow] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S515: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n ordering: partition_fifo, recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S516: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      goto inspect\n  }\n}\n"}"#;
const S517: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: Bool creates [Pending] } }\n  port handle(msg: Bool) { requires: input.msg && worker.Slot.state == 'Active' returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S518: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: Bool creates [Pending] } }\n  port handle(msg: Bool) { requires: true returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S519: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: Bool creates [Pending] } }\n  port handle(msg: Bool) { requires: false returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S520: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: Bool creates [Pending] } }\n  port handle(msg: Bool) { requires: input.msg returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S521: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Ready', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S522: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc] }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      goto inspect\n  }\n}\n"}"#;
const S523: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S524: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: false]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S525: &str = r#"{"a.faro":"namespace A\nattrs probe = [dispatch: worker.deliver]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver, ...probe,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S526: &str = r#"{"a.faro":"namespace A\nlock gate\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  [acquires: [gate], releases: [gate]] port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S527: &str = r#"{"a.faro":"namespace A\nattrs probe = [dispatch: worker.deliver]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, ...probe,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S528: &str = r#"{"a.faro":"namespace A\n[scope: async] obligation Other\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n   port deliver() { returns { ok: void transforms [Other] => Pending } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S529: &str = r#"{"a.faro":"namespace A\ndatastore db: relational {schema t {[pk] id: Uuid}}\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  [writes: [db.t]] port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S530: &str = r#"{"a.faro":"namespace A\nattrs probe = [max_duplicates: 0]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0, ...probe]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S531: &str = r#"{"a.faro":"namespace A\nattrs probe = [max_duplicates: 0]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, ...probe]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S532: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port clear() {returns {ok: void discharges [Pending]}}\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      goto clean\n    clean: worker.clear() return ok()\n  }\n}\n"}"#;
const S533: &str = r#"{"a.faro":"namespace A\nattrs probe = [max_events: 1]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, ...probe, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S534: &str = r#"{"a.faro":"namespace A\nattrs probe = [max_events: 1]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, ...probe, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S535: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  [states: ['Idle','Active']] machine Other { 'Idle' -> 'Active' on deliver }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S536: &str = r#"{"a.faro":"namespace A\nrelaxations { fifo: \"Ordering.\" nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n relaxed_by: [nc, fifo], ordering: partition_fifo(relaxed_by: fifo), recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S537: &str = r#"{"a.faro":"namespace A\nrelaxations { fifo: \"Ordering.\" nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n relaxed_by: [nc], ordering: partition_fifo(relaxed_by: fifo), recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S538: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: process, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S539: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, logic_err: ['Bad'], env_err: ['Busy'] } }\n  port clean()\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => goto undo }\n      return ok()\n    undo: worker.clean() return env_err('Busy')\n  }\n}\n"}"#;
const S540: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, logic_err: ['Bad'], env_err: ['Busy'] } }\n  port clean()\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => goto undo }\n      return ok()\n    undo: worker.clean() return logic_err('Bad')\n  }\n}\n"}"#;
const S541: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, logic_err: ['Bad'], env_err: ['Busy'] } }\n  port clean()\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => goto undo }\n      return ok()\n    undo: worker.clean() return ok()\n  }\n}\n"}"#;
const S542: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when false { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S543: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S544: &str = r#"{"a.faro":"namespace A\nattrs probe = [invokes: worker.handle]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, ...probe, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S545: &str = r#"{"a.faro":"namespace A\nattrs probe = [invokes: worker.handle]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[...probe, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S546: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n relaxed_by: [...local], recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S547: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 1, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload) {returns {ok: void, env_err: ['Busy']}}\n  port observe() {returns {ok: void, env_err: ['Busy']}}\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe() catch {'Busy' => rethrow}\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S548: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 2, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload) {returns {ok: void, env_err: ['Busy']}}\n  port observe() {returns {ok: void, env_err: ['Busy']}}\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe() catch {'Busy' => rethrow}\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S549: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 1]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S550: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 1]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 2, relaxed_by: [nc] }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S551: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource other\n"}"#;
const S552: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n relaxed_by: [nc], recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S553: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: -1]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S554: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    take: 'Ready' -> 'Active' on deliver\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S555: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 1]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S556: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S557: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n on_error: drop, recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S558: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 1]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S559: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n ordering: unordered, recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S560: &str = r#"{"a.faro":"namespace A\nattrs probe = [ordering: unordered]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n ordering: unordered, ...probe, recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S561: &str = r#"{"a.faro":"namespace A\nattrs probe = [ordering: unordered]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n ...probe, recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S562: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..2) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 2 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S563: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  [states: ['Idle','Active']] machine Other { 'Idle' -> 'Active' on observe }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Other, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S564: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 3, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S565: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 3, max_duplicates: 2]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S566: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 2]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S567: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 1\n    take: 'Ready' -> 'Active' on deliver { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S568: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port other()\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 2, conflicts: [peer], relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\nflow peer for worker.other { concurrency {conflicts: [process]} steps { tick: worker.observe() catch {'Busy' => return ok()} return ok() }}\n"}"#;
const S569: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active', 'Done'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n    complete: 'Active' -> 'Done' on ack\n  }\n  port ack() {returns {ok: void discharges_if_active [Pending]}}\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n    finish: worker.ack() return ok()\n  }\n}\n"}"#;
const S570: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n per: global, recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S571: &str = r#"{"a.faro":"namespace A\nattrs probe = [per: global]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n per: global, ...probe, recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S572: &str = r#"{"a.faro":"namespace A\nattrs probe = [per: global]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n ...probe, recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S573: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { requires: false  returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S574: &str = r#"{"a.faro":"namespace A\nattrs probe = [recurring: true]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, ...probe, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S575: &str = r#"{"a.faro":"namespace A\nattrs probe = [recurring: true]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n ...probe, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S576: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  [states: ['Open','Done']] machine Flag { 'Open' -> 'Done' on mark }\n  port mark()\n  port deliver() { requires: worker.Flag.state == 'Open'  returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    change: worker.mark()\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S577: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void when false, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() retry(on: ['Busy'], max_attempts: 2) catch { 'Busy' => rethrow }\n      goto inspect\n  }\n}\n"}"#;
const S578: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active', 'Done'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n    complete: 'Active' -> 'Done' on ack\n  }\n  port ack() {returns {ok: void}}\n  port deliver() { returns { ok: void } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n    finish: worker.ack() return ok()\n  }\n}\n"}"#;
const S579: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..2) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 2 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S580: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S581: &str = r#"{"a.faro":"namespace A\nattrs probe = [slots: worker.Slot]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, ...probe, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S582: &str = r#"{"a.faro":"namespace A\nattrs probe = [slots: worker.Slot]\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, ...probe, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S583: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.observe,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S584: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => return ok() }\n      return ok()\n  }\n}\n"}"#;
const S585: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => return ok() }\n      return env_err('Busy')\n  }\n}\n"}"#;
const S586: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void when false, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      goto inspect\n  }\n}\n"}"#;
const S587: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      goto inspect\n  }\n}\n"}"#;
const S588: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() retry(on: ['Busy'], max_attempts: 2) catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S589: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S590: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 2,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S591: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S592: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 2,\n  max_duplicates: 1,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S593: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: yes, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S594: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.Slot,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S595: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.handle, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S596: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.Slot, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S597: &str = r#"{"a.faro":"namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 0, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n"}"#;
const S598: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.ack() catch { 'BrokerUnavailable' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S599: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  ordering: partition_fifo(relaxed_by: broker_durable), relaxed_by: [broker_durable], invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S600: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S601: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S602: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S603: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  route_up: \"The route responds.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  dlq: DeadLetters,\n  relaxed_by: [broker_durable, route_up],\n  dead_letter_failure: none(dlq: DeadLetters, relaxed_by: route_up),\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    route: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S604: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [dlq: DeadLetters]\nrelaxations {\n  route_up: \"The route responds.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  dlq: DeadLetters, ...probe,\n  relaxed_by: [broker_durable, route_up],\n  dead_letter_failure: none(dlq: DeadLetters, relaxed_by: route_up),\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    route: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S605: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [dlq: DeadLetters]\nrelaxations {\n  route_up: \"The route responds.\"\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[terminal: true, relaxed_by: [broker_durable]]\n@message DeadLetters {\n  payload: OrderCreatedEvent\n}\n\n[\n  ...events(attempts: 5),\n  ...probe,\n  relaxed_by: [broker_durable, route_up],\n  dead_letter_failure: none(dlq: DeadLetters, relaxed_by: route_up),\n]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    route: OrderCreated.dead_letter()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S606: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [ordering: partition_fifo]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, ...probe, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S607: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [ordering: partition_fifo]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...probe, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S608: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: global, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S609: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [per: global]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: global, ...probe, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S610: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [per: global]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, ...probe, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S611: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs hidden = [relaxed_by: [broker_durable]]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, ...hidden]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S612: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: []]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S613: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [...local]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S614: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, ]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S615: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S616: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [Other::secret]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n","other.faro":"namespace Other\nrelaxations { secret: \"Private.\" }\n"}"#;
const S617: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: broker_durable]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S618: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [missing]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S619: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs hidden = [relaxed_by: [clock_ok]]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  ...hidden,\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S620: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S621: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [...local],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S622: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  \n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S623: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [Other::secret],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","other.faro":"namespace Other\nrelaxations { secret: \"Private.\" }\n"}"#;
const S624: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: clock_ok,\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S625: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [missing],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S626: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [delivery: at_least_once]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...probe, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S627: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [delivery: at_least_once]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, ...probe, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S628: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_most_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S629: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [delivery: at_most_once]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_most_once, ...probe, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S630: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [delivery: at_most_once]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, ...probe, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S631: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack() catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S632: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 2,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack() catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S633: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S634: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S635: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S636: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S637: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, terminal: false, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S638: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [terminal: false]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, terminal: false, ...probe, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S639: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [terminal: false]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...probe, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S640: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\ntype Event = OrderCreatedEvent\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: Event\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S641: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload = OrderCreatedEvent\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S642: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  \n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S643: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  \n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S644: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [per: payload.order_id]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, ...probe, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S645: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: per_key_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S646: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [ordering: per_key_fifo]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: per_key_fifo, ...probe, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S647: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [ordering: per_key_fifo]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...probe, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S648: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.missing, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S649: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [per: payload.missing]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.missing, ...probe, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S650: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [per: payload.missing]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, ...probe, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S651: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [per: payload.order_id]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, ...probe, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S652: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\ncomponent publisher {port send(msg: OrderCreated::Payload)}\nflow send_order for publisher.send {\n concurrency {max_actors: 1}\n steps {\n   a: OrderCreated.publish(msg: input.msg) catch { 'BrokerUnavailable' => return ok() }\n   b: OrderCreated.publish(msg: input.msg) catch { 'BrokerUnavailable' => return ok() }\n   return ok()\n }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S653: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\ncomponent publisher {port send(msg: OrderCreated::Payload)}\nflow send_order for publisher.send {\n concurrency {max_actors: 1}\n steps {\n   a: OrderCreated.publish(msg: input.msg) retry(on: ['BrokerUnavailable'], max_attempts: 2) catch { 'BrokerUnavailable' => return ok() }\n   b: OrderCreated.publish(msg: input.msg) retry(on: ['BrokerUnavailable'], max_attempts: 2) catch { 'BrokerUnavailable' => return ok() }\n   return ok()\n }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S654: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, terminal: true, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S655: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  ...signed,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S656: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.ack(msg: input.msg) catch { 'BrokerUnavailable' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S657: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.dead_letter(msg: input.msg)\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S658: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack(msg: input.msg) catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S659: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, terminal: true, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S660: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, terminal: true, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.ack() catch { 'BrokerUnavailable' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S661: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [terminal: true]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, terminal: true, ...probe, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S662: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [terminal: true]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...probe, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S663: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [max_attempts: 3]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, ...probe, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S664: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [max_attempts: 3]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, ...probe, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S665: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: unordered, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S666: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [ordering: unordered]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: unordered, ...probe, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S667: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nattrs probe = [ordering: unordered]\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...probe, per: payload.order_id, delivery: at_least_once, max_attempts: 5, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S668: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S669: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [dedup_key: payload.delivery_id]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id, ...probe,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S670: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [dedup_key: payload.delivery_id]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  ...probe,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S671: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: ed25519, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S672: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [signature: ed25519]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: ed25519, ...probe, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S673: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [signature: ed25519]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  ...probe, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S674: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n[terminal: true, relaxed_by: [clock_ok]] @std::bus::message DeadLetters { payload: Settlement }\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  dead_letter_failure: none(dlq: DeadLetters, relaxed_by: clock_ok),\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S675: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: global,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S676: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [per: global]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: global, ...probe,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S677: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [per: global]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  ...probe,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S678: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [signature: hmac_sha256]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, ...probe, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S679: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [signature: hmac_sha256]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  ...probe, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S680: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.missing,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S681: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [dedup_key: payload.missing]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.missing, ...probe,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S682: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [dedup_key: payload.missing]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  ...probe,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S683: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.missing,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S684: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [per: payload.missing]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.missing, ...probe,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S685: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [per: payload.missing]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  ...probe,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S686: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S687: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [replay_window_ms: 300_000]\n\n[\n  replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S688: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: none]\n\n[\n  signature: none,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S689: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256]\n\n[\n  signature: hmac_sha256,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S690: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: none, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S691: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [signature: none]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: none, ...probe, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S692: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [signature: none]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  ...probe, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S693: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [per: payload.order_id]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id, ...probe,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S694: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [per: payload.order_id]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  ...probe,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S695: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\ntype Alias = Settlement\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Alias\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S696: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload = Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S697: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement, payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S698: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  \n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S699: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Bool\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  signature: hmac_sha256, replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S700: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 0,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S701: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [replay_window_ms: 0]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 0, ...probe,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S702: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [replay_window_ms: 0]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, ...probe,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S703: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 1,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S704: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [replay_window_ms: 1]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 1, ...probe,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S705: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [replay_window_ms: 1]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, ...probe,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S706: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S707: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [replay_window_ms: 300000]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 300000, ...probe,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S708: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [replay_window_ms: 300000]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, ...probe,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S709: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 86400000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S710: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [replay_window_ms: 86400000]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 86400000, ...probe,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S711: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [replay_window_ms: 86400000]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, ...probe,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S712: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 86400001,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S713: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [replay_window_ms: 86400001]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, replay_window_ms: 86400001, ...probe,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S714: &str = r#"{"a.faro":"namespace A\nuse std::http::webhook\n\nattrs probe = [replay_window_ms: 86400001]\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\n\n[\n  signature: hmac_sha256, ...probe,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n"}"#;
const S715: &str = r#"{"app/orders.faro":"namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 2,\n  max_duplicates: 0,\n  recurring: true,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.nack() catch { 'BrokerUnavailable' | 'MaxRetriesExhausted' => return ok() }\n      return ok()\n  }\n}\n","app/platform/policies.faro":"namespace App::Platform::Policies\n\npub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\n\npub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]\n\npub attrs reliable_events(attempts: Int = 3) = [\n  ...ordered_events,\n  delivery: at_least_once,\n  max_attempts: attempts,\n]\n"}"#;
const S716: &str = r#"{"a.faro":"namespace A\nuse std::patterns::two_phase_lease\nrelaxations { r: \"Lease lasts.\" }\ndatastore db: relational {\n schema t { [pk] id: Uuid status: Enum['Unseen','Held','Committed','Released','Expired'] }\n}\ncomponent c {\n [per: db.t.id, stored_in: db.t.status, absent: 'Unseen']\n machine Lease = two_phase_lease(\n  reserve: hold(empty_err: 'Empty', dup_err: 'Dup'),\n  commit: finish(expired_err: 'Expired'),\n  release: undo,\n  ttl_event: expires,\n )\n port run()\n [writes: [db.t]] port hold() {returns {ok: void, logic_err: ['Empty','Dup']}}\n [writes: [db.t]] port finish() {returns {ok: void, logic_err: ['Expired']}}\n [writes: [db.t]] port undo()\n}\nflow f for c.run {\n concurrency {max_actors: 1, relaxed_by: [r]}\n steps {\n   a: c.hold() catch {'Empty' | 'Dup' => return ok()}\n   b: c.finish() catch {'Expired' => goto again}\n  again: c.hold() catch {'Empty' => return ok() 'Dup' => goto release_it}\n  release_it: c.undo()\n  released_probe: c.hold() catch {'Empty' | 'Dup' => return ok()}\n  return ok()\n }\n}\n"}"#;

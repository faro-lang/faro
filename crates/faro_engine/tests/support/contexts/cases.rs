use engine::{
    candidate::{Stage, Status},
    catalog::snapshot::{Snapshot, Source},
    json::{JsonValue, parse_json},
};
use std::{fs::File, io::Write, path::PathBuf, sync::OnceLock};
const REF: &str = include_str!("../../../../../tools/faro_ref/m9_cases.json");
const MATRIX: &str = include_str!("../../../../../tools/faro_ref/m9_fields.json");
const SPEC: &str = include_str!("../../../../../docs/lang/04-faro-v0.3-syntax-spec.md");
const DB: &str =
    "datastore db: relational { schema t { [pk] id: Uuid } schema u { [pk] id: Uuid } }";
const EXTERNAL: &str = "@std::patterns::idempotent_external(psp: payment_psp, writes: db.t, env_err: 'Timeout') [idempotent_by: [id]]";
const DLQ: &str = "[relaxed_by: [r], terminal: true] @std::bus::message DeadLetters";
const HEAD: &str = r#"namespace App
// Łódź 🔭
relaxations { r: "Right." s: "Separate." broker_durable: "Broker." clock_ok: "Clock." }
"#;
#[derive(Clone)]
struct Case {
    id: &'static str,
    group: &'static str,
    label: &'static str,
    code: &'static str,
    stage: Stage,
    files: Vec<Source>,
    item: String,
    spread: bool,
}
impl Case {
    fn status(&self) -> Status {
        if self.code.starts_with("E_") {
            Status::Invalid(self.stage)
        } else {
            Status::Checked
        }
    }
    fn set(&mut self, src: &str) {
        self.files = vec![source(&format!("{HEAD}{src}"))];
    }
    fn run(&self) {
        assert!(!self.files.is_empty());
        inspect(self, Snapshot::synthetic(&self.files).unwrap());
        if self.files.len() > 1 {
            let rev: Vec<_> = self.files.iter().rev().cloned().collect();
            inspect(self, Snapshot::synthetic(&rev).unwrap());
        }
    }
}
fn source(text: &str) -> Source {
    Source {
        path: format!(
            "{}.faro",
            text.split_whitespace()
                .nth(1)
                .unwrap()
                .to_lowercase()
                .replace("::", "/")
        ),
        text: text.to_owned(),
    }
}
fn row(group: &str, k: &str) -> &'static str {
    static TABLE: OnceLock<JsonValue> = OnceLock::new();
    TABLE
        .get_or_init(|| parse_json(MATRIX).unwrap())
        .get(group)
        .unwrap()
        .get(k)
        .unwrap()
        .as_str()
        .unwrap()
}
fn scheduled(owner: &str) -> Vec<(&'static str, &'static str, &'static str)> {
    static REGISTRY: OnceLock<JsonValue> = OnceLock::new();
    REGISTRY
        .get_or_init(|| parse_json(REF).unwrap())
        .get("assertions")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| {
            let r = v.as_array().unwrap();
            let at = |i: usize| r[i].as_str().unwrap();
            (at(1) == "h" && at(2) == format!("{SUITE}::{owner}")).then(|| (at(0), at(3), at(4)))
        })
        .collect()
}
fn suite(owner: &str) {
    let cases = scheduled(owner);
    assert!(!cases.is_empty());
    for (id, group, want) in cases {
        let label = id.splitn(3, '.').nth(2).unwrap();
        let mut c = Case {
            id,
            group,
            label,
            code: want,
            stage: Stage::Static,
            files: vec![],
            item: String::new(),
            spread: false,
        };
        configure(&mut c);
        c.run();
        if group.starts_with("field-")
            && label == "effective"
            && row(group, "placement") == "shareable"
        {
            c.label = "spread";
            field(&mut c, true);
            c.run();
        }
        if matches!(group, "retry-activation" | "external-activation") {
            if label == "active" {
                no_gate(&c);
            }
            c.spread = true;
            activation_case(&mut c);
            c.run();
            if label == "active" {
                no_gate(&c);
            }
        }
        if group == "generated" {
            let variant = match label {
                "property" => Some(("properties", "all-wildcard")),
                "webhook" => Some(("products", "webhook-none")),
                "lease" => Some(("lease-inline", "distinct")),
                "idempotent-external" => Some(("generators", "same-channel")),
                _ => None,
            };
            if let Some((group, label)) = variant {
                c.group = group;
                c.label = label;
                fixture(&mut c);
                c.run();
            }
        }
        // Repeat the same property operands with only the invariant prefix changed.
        if c.group == "properties"
            || matches!(
                group,
                "field-944"
                    | "field-945"
                    | "field-946"
                    | "field-947"
                    | "field-948"
                    | "field-949"
                    | "field-950"
            )
        {
            assert!(c.files[0].text.contains("[check: always]"));
            c.files[0].text = c.files[0].text.replace(
                "[check: always]",
                "attrs trigger = [check: always] [...trigger]",
            );
            c.run();
        }
        if let Some(dir) = std::env::var_os(REPORT) {
            let mut f = File::create_new(PathBuf::from(dir).join(owner).join(id)).unwrap();
            writeln!(f, "{id}\t{want}").unwrap();
        }
    }
}
macro_rules! owners {($($owner:ident,)*)=>{$(#[test] fn $owner(){suite(stringify!($owner));})*};}
fn render(template: &str, item: &str) -> String {
    if item.is_empty() {
        template
            .replace("[$]", "")
            .replace(", $", "")
            .replace("$, ", "")
            .replace('$', "")
    } else {
        template.replace('$', item)
    }
}
fn field(c: &mut Case, spread: bool) {
    let g = c.group;
    let n = g[6..].parse::<usize>().unwrap();
    let item = match c.label {
        "omitted" => "",
        _ => row(g, "item"),
    };
    c.item = item.into();
    c.spread = spread;
    c.code = row(g, c.label);
    c.stage = Stage::Destination;
    let template = row(g, "template");
    let body = if c.spread {
        format!("attrs probe = [{item}]\n{}", render(template, "...probe"))
    } else {
        render(template, item)
    };
    c.set(&body);
    if (845..=854).contains(&n) {
        let body=body.replace("a: Webhooks::PspSettlementWebhook.receive()", "a: let _ = Webhooks::PspSettlementWebhook.receive() catch { 'NoPendingWebhook' => return ok() }");
        let receiver = HEAD.replace(
            "namespace App",
            "namespace App::Payments::Settlement\nimport App::Payments::Webhooks as Webhooks",
        );
        c.files = vec![
            source(&format!("{receiver}{body}")),
            source(
                r#"namespace App::Payments::Webhooks
relaxations { pub clock_ok: "Clock." }
[signature: hmac_sha256, replay_window_ms: 300_000, dedup_key: payload.delivery_id, per: payload.order_id, relaxed_by: [clock_ok]]
pub @std::http::webhook PspSettlementWebhook { payload: { delivery_id: Uuid, order_id: Uuid } }"#,
            ),
        ];
    }
    if n == 862 {
        c.files.push(source(
            r#"namespace Other relaxations { pub s: "Separate." }"#,
        ));
    }
}
include!("../destination/fixtures.rs");
include!("fixtures.rs");
#[test]
fn r#static() {
    suite("static");
}
owners! {

    billing,
    dead_letter_activation,
    external_activation,
    field_394,
    field_395,
    field_396,
    field_696,
    field_697,
    field_698,
    field_699,
    field_700,
    field_701,
    field_702,
    field_703,
    field_704,
    field_705,
    field_706,
    field_707,
    field_708,
    field_709,
    field_758,
    field_759,
    field_760,
    field_761,
    field_771,
    field_772,
    field_773,
    field_774,
    field_775,
    field_776,
    field_787,
    field_788,
    field_789,
    field_790,
    field_791,
    field_792,
    field_793,
    field_794,
    field_795,
    field_796,
    field_797,
    field_798,
    field_799,
    field_800,
    field_802,
    field_810,
    field_811,
    field_812,
    field_813,
    field_814,
    field_815,
    field_816,
    field_817,
    field_818,
    field_819,
    field_820,
    field_821,
    field_822,
    field_845,
    field_846,
    field_847,
    field_848,
    field_849,
    field_850,
    field_851,
    field_852,
    field_853,
    field_855,
    field_856,
    field_857,
    field_858,
    field_859,
    field_860,
    field_861,
    field_862,
    field_863,
    field_877,
    field_878,
    field_879,
    field_880,
    field_881,
    field_882,
    field_904,
    field_905,
    field_906,
    field_907,
    field_908,
    field_909,
    field_910,
    field_911,
    field_912,
    field_913,
    field_914,
    field_915,
    field_916,
    field_917,
    field_918,
    field_926,
    field_927,
    field_928,
    field_929,
    field_930,
    field_931,
    field_932,
    field_933,
    field_934,
    field_935,
    field_936,
    field_944,
    field_945,
    field_946,
    field_947,
    field_948,
    field_949,
    field_950,
    field_958,
    field_959,
    field_960,
    field_961,
    field_962,
    generated,
    imports,
    lock_inline,
    lock_spread,
    message_inline,
    message_spread,
    peers,
    retry,
    retry_activation,
    step_inline,
    step_spread,
    transaction_inline,
    transaction_spread,
}

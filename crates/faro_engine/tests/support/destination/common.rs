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
    // These destination-only controls deliberately omit a later obligation.
    fn later(&self) -> &'static [(&'static str, &'static str)] {
        if self.code.starts_with("E_") {
            return &[];
        }
        match (self.group, self.label) {
            ("effects", "reentry") => &[("E_LOCK_RANK_INVERSION", "second")],
            ("generators" | "worker", "publish") => {
                &[("E_UNHANDLED_PORT_OUTCOME", "Topic.publish")]
            }
            (
                "field-845" | "field-846" | "field-847" | "field-848" | "field-849" | "field-850"
                | "field-851" | "field-852" | "field-853" | "field-854",
                _,
            ) => &[
                (
                    "E_UNBOUND_STEP_OUTPUT",
                    "Webhooks::PspSettlementWebhook.receive",
                ),
                (
                    "E_UNHANDLED_PORT_OUTCOME",
                    "Webhooks::PspSettlementWebhook.receive",
                ),
            ],
            _ => &[],
        }
    }
    fn status(&self) -> Status {
        if self.code.starts_with("E_") {
            Status::Invalid(self.stage)
        } else if !self.later().is_empty() {
            Status::Invalid(Stage::Static)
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
            (at(1) == "g" && at(2) == format!("{SUITE}::{owner}")).then(|| (at(0), at(3), at(4)))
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
            stage: Stage::Destination,
            files: vec![],
            item: String::new(),
            spread: false,
        };
        if group.starts_with("field-") {
            field(&mut c, false);
            c.run();
            if label == "invalid" && row(group, "placement") == "shareable" {
                field(&mut c, true);
                c.run();
            }
        } else {
            fixture(&mut c);
            c.run();
        }
        // Repeat the same property operands with only the invariant prefix changed.
        if group == "properties"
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
        if id == "T4.products.webhook-none" {
            c.label = "webhook-window-only";
            c.files[1].text = c.files[1].text.replace(
                "signature: none,",
                "signature: none, replay_window_ms: 300_000,",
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
fn field(c: &mut Case, invalid_spread: bool) {
    let g = c.group;
    let n = g[6..].parse::<usize>().unwrap();
    let item = match c.label {
        "invalid" => row(g, "invalid_item"),
        "omitted" => "",
        _ => row(g, "item"),
    };
    c.item = item.into();
    c.spread = invalid_spread || c.label == "spread";
    c.code = row(
        g,
        if invalid_spread {
            "invalid_spread"
        } else {
            c.label
        },
    );
    c.stage = if invalid_spread && row(g, "invalid_spread_stage") == "Binding"
        || c.code == "E_UNKNOWN_PATTERN"
    {
        Stage::Binding
    } else if c.code == "E_UNATTACHED_DOC_COMMENT" {
        Stage::Syntax
    } else {
        Stage::Destination
    };
    let template = row(
        g,
        if n == 958 && c.label == "invalid" {
            "invalid_template"
        } else {
            "template"
        },
    );
    let body = if c.spread {
        format!("attrs probe = [{item}]\n{}", render(template, "...probe"))
    } else {
        render(template, item)
    };
    c.set(&body);
    if (845..=854).contains(&n) {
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
include!("fixtures.rs");

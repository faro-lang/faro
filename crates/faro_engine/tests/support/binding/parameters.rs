const OVERFLOW: &str = "170141183460469231731687303715884105728";

fn boundary_cases(owner: &str) -> Vec<Case> {
    if owner == "union" {
        return vec![
            Case::new(
                "T9.union.typo",
                "E_UNKNOWN_ATTR",
                &["namespace A\nattrs «bpolicy» = [«amax_atempts»: 1]"],
            ),
            Case::new(
                "T9.union.zero",
                "E_ATTR_RANGE",
                &["namespace A\nattrs «cpolicy» = [«bmax_attempts»: «a0»]"],
            ),
            Case::new(
                "T9.union.seventeen",
                "accept",
                &["namespace A\nattrs policy = [max_attempts: 17]"],
            )
            .facts(&["step retry", "max_attempts: 17"]),
        ];
    }
    let key = if owner.starts_with("actors") {
        "max_actors"
    } else {
        "instances"
    };
    let root = owner.replace('_', "-");
    let overflow = format!("T9.{root}.overflow");
    if owner.ends_with("_parameter") {
        return vec![Case::new(
            &overflow,
            "E_INTEGER_OVERFLOW",
            &[&format!(
                "namespace A\nattrs policy(«bn: Int») = [{key}: n]\nattrs call = [...policy(n: «a{OVERFLOW}»)]"
            )],
        )];
    }
    let fixed = |literal: &str| format!("namespace A\nattrs «cpolicy» = [«b{key}»: «a{literal}»]");
    vec![
        Case::new(&overflow, "E_INTEGER_OVERFLOW", &[&fixed(OVERFLOW)]),
        Case::new(&format!("T9.{root}.zero"), "E_ATTR_RANGE", &[&fixed("0")]),
    ]
}

fn parameter_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for (name, formals, call, expected) in [
        (
            "min",
            "n: Int",
            "n: -170141183460469231731687303715884105728",
            "-170141183460469231731687303715884105728",
        ),
        (
            "max",
            "n: Int",
            "n: 170141183460469231731687303715884105727",
            "170141183460469231731687303715884105727",
        ),
        (
            "separated-negative",
            "n: Int(-1_000..0)",
            "n: -1_000",
            "-1000",
        ),
        ("separated-positive", "n: Int(1..9_999)", "n: 9_999", "9999"),
        ("bool", "n: Bool", "n: true", "true"),
        ("singleton", "n: Int(3..3)", "n: 3", "3"),
        (
            "required-after-default",
            "n: Int = 2, flag: Bool",
            "flag: false",
            "default,false",
        ),
        (
            "named-reverse",
            "n: Int, flag: Bool",
            "flag: true, n: 9",
            "9,true",
        ),
        ("literal", "n: Int", "n: 2", "2"),
        ("forwarded-kind", "n: Int", "n: x", "x"),
        ("unselected-zero", "n: Int = 0", "n: 5", "5"),
    ] {
        let key = match name {
            "bool" => "reentrant",
            "unselected-zero" => "max_attempts",
            _ => "rank",
        };
        let outer = if expected == "x" { "(x: Int)" } else { "" };
        let text = format!(
            "namespace A\nattrs inner({formals}) = [{key}: n]\nattrs outer{outer} = [...inner({call})]"
        );
        cases.push(
            Case::new(&format!("T5.parameters.{name}"), "accept", &[&text])
                .facts(&[formals, call, expected, key]),
        );
    }
    cases.extend(invalid_parameters());
    cases
}
fn invalid_parameters() -> Vec<Case> {
    let mut cases = Vec::new();
    for (name, code, source) in [
        (
            "empty-range",
            "E_POLICY_TYPE",
            "attrs inner(«bn: «aInt(5..1)»») = [rank: n]",
        ),
        (
            "missing-parentheses",
            "E_POLICY_CALL",
            "attrs «binner»(n: Int = 1) = [rank: n] attrs outer = [«a...inner»]",
        ),
        (
            "extra-parentheses",
            "E_POLICY_CALL",
            "attrs «binner» = [rank: 1] attrs outer = [«a...inner()»]",
        ),
        (
            "min-minus-one",
            "E_INTEGER_OVERFLOW",
            "attrs inner(«bn: Int») = [rank: n] attrs outer = [...inner(n: «a-170141183460469231731687303715884105729»)]",
        ),
        (
            "max-plus-one",
            "E_INTEGER_OVERFLOW",
            "attrs inner(«bn: Int») = [rank: n] attrs outer = [...inner(n: «a170141183460469231731687303715884105728»)]",
        ),
        (
            "default-overflow",
            "E_INTEGER_OVERFLOW",
            "attrs inner(«bn: Int = «a170141183460469231731687303715884105728»») = [rank: n]",
        ),
        (
            "bound-overflow",
            "E_INTEGER_OVERFLOW",
            "attrs inner(«bn: Int(0..«a170141183460469231731687303715884105728»)») = [rank: n]",
        ),
        (
            "empty",
            "E_ARGUMENT_MISSING",
            "attrs inner(«bn: Int») = [rank: n] attrs outer = [«a...inner()»]",
        ),
        (
            "required-after-optional",
            "E_ARGUMENT_MISSING",
            "attrs inner(flag: Bool = false, «bn: Int») = [rank: n] attrs outer = [«a...inner(flag: true)»]",
        ),
        (
            "unknown",
            "E_ARGUMENT_UNKNOWN",
            "attrs «binner»(n: Int) = [rank: n] attrs outer = [...inner(n: 2, «aother»: true)]",
        ),
        (
            "repeated",
            "E_ARGUMENT_DUPLICATE",
            "attrs «cinner»(n: Int) = [rank: n] attrs outer = [...inner(«bn»: 2, «an»: 2)]",
        ),
        (
            "int-as-bool",
            "E_ARGUMENT_TYPE",
            "attrs inner(«bn: Bool») = [reentrant: n] attrs outer = [...inner(n: «a1»)]",
        ),
        (
            "bool-as-int",
            "E_ARGUMENT_TYPE",
            "attrs inner(«bn: Int») = [rank: n] attrs outer = [...inner(n: «atrue»)]",
        ),
        (
            "forwarded-wrong",
            "E_ARGUMENT_TYPE",
            "attrs inner(«bn: Int») = [rank: n] attrs outer(«cx: Bool») = [...inner(n: «ax»)]",
        ),
        (
            "bad-unselected-default",
            "E_ARGUMENT_TYPE",
            "attrs inner(«bn: Bool = «a0»») = [reentrant: n] attrs outer = [«c...inner(n: true)»]",
        ),
        (
            "below",
            "E_ARGUMENT_RANGE",
            "attrs inner(«bn: Int(1..9)») = [rank: n] attrs outer = [...inner(n: «a0»)]",
        ),
        (
            "above",
            "E_ARGUMENT_RANGE",
            "attrs inner(«bn: Int(1..9)») = [rank: n] attrs outer = [...inner(n: «a10»)]",
        ),
        (
            "bad-default",
            "E_ARGUMENT_RANGE",
            "attrs inner(«bn: Int(1..9) = «a10»») = [rank: n]",
        ),
    ] {
        cases.push(Case::new(
            &format!("T5.parameters.{name}"),
            code,
            &[&format!("namespace A\n{source}")],
        ));
    }
    cases
}

fn ownership_cases(owner: &str) -> Vec<Case> {
    if owner != "hidden" {
        let hook = if owner == "message_grants" {
            "std::bus::message"
        } else {
            "std::http::webhook"
        };
        let root = owner.replace('_', "-");
        return vec![
            Case::new(
                &format!("T11.{root}.hidden"),
                "E_HIDDEN_CONSENT",
                &[&format!(
                    "namespace A\nattrs «bpolicy» = [«arelaxed_by»: [r]]\n[«c...policy»] @{hook} Event"
                )],
            ),
            Case::new(
                &format!("T11.{root}.unknown"),
                "E_UNRESOLVED_SYMBOL",
                &[&format!(
                    "namespace A\n[relaxed_by: [«amissing»]] @{hook} Event"
                )],
            ),
        ];
    }
    let mut cases = vec![Case::new(
        "T11.hidden.private-premise",
        "E_VISIBILITY_VIOLATION",
        &[
            "namespace B\nrelaxations { «br»: \"private\" }",
            "namespace A\n[relaxed_by: [«aB::r»]] lock gate",
        ],
    )];
    for (name, code, body) in [
        (
            "nested-gate",
            "E_HIDDEN_CONSENT",
            "attrs «bpolicy» = [isolation: serializable(«arelaxed_by»: r)]",
        ),
        (
            "nested-exclusion",
            "E_HIDDEN_CONSENT",
            "attrs «bpolicy» = [unknown: f(x: g(«awithout_relaxations»: [r]))]",
        ),
        (
            "direct",
            "E_HIDDEN_CONSENT",
            "attrs «bpolicy» = [«arelaxed_by»: [r]]",
        ),
        (
            "helper",
            "E_HIDDEN_CONSENT",
            "attrs «bhelper» = [«arelaxed_by»: [r]] attrs wrapper = [«c...helper»] [«d...wrapper»] lock gate",
        ),
        (
            "timer",
            "E_HIDDEN_CONSENT",
            "attrs «bpolicy» = [«aunless_relaxed_by»: [r]]",
        ),
        (
            "caller-value",
            "E_HIDDEN_CONSENT",
            "attrs «bpolicy»(x: Bool) = [«aretry_effect»: x] attrs wrapper = [«c...policy(x: true)»]",
        ),
        (
            "unknown-premise",
            "E_UNRESOLVED_SYMBOL",
            "[isolation: serializable(relaxed_by: «amissing»)] datastore db: relational {}",
        ),
        (
            "unknown-exclusion",
            "E_UNRESOLVED_SYMBOL",
            "[without_relaxations: [«amissing»]] lock gate",
        ),
        (
            "unused-serializable",
            "E_GATE_REQUIRED",
            "attrs «cpolicy» = [«bisolation»: «aserializable»]",
        ),
    ] {
        cases.push(Case::new(
            &format!("T11.hidden.{name}"),
            code,
            &[&format!("namespace A\n{body}")],
        ));
    }
    cases
}

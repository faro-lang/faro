const AMBIGUOUS: &str = "E_AMBIGUOUS_ROUTE";
const SHAPE: &str = "E_SHAPE_CYCLE";
const SET: &str = "namespace Topic\npub attrs Pending(stop: Bool) = [terminal: stop]";
const GENERATOR: &str = "namespace App\npub @std::bus::message Topic";
const NESTED: &str = "namespace App::Topic\npub obligation Pending";
const READER: &str = "namespace Reader\ninvariant i { obligation.active(App::Topic::Pending) }";
const HIDDEN_SET: &str = "namespace App::Topic\npub attrs Pending = [rank: 1]";
const GATE: &str = "namespace Reader\n[...App::Topic::Pending] lock gate";

fn conditional_cases() -> Vec<Case> {
    let mut rows = vec![];
    let mut add = |name: &str, code, files: &[&str]| {
        let mut c = Case::new(
            &format!("T4.conditional.{name}"),
            "only unique accessible actual routes bind",
            files,
        );
        c.code = code;
        rows.push(c);
    };
    add("accessible", "", &[GENERATOR, READER]);
    add(
        "hidden",
        "",
        &[&GENERATOR.replace("pub ", ""), NESTED, READER],
    );
    add(
        "absent",
        "",
        &[
            &GENERATOR.replace("pub ", "[terminal: true] pub "),
            NESTED,
            READER,
        ],
    );
    add("ambiguous", AMBIGUOUS, &[GENERATOR, NESTED, READER]);
    add(
        "same-display",
        "",
        &[
            GENERATOR,
            NESTED,
            "namespace Reader\nimport App as Owner\nimport App::Topic as Nested\ninvariant i { obligation.active(Owner::Topic::Pending) }\ninvariant j { obligation.active(Nested::Pending) }",
        ],
    );
    rows
}

fn selector_cases() -> Vec<Case> {
    let mut rows = vec![];
    let mut add = |name: &str, outcome, files: &[&str]| {
        rows.push(Case::new(&format!("T6.selectors.{name}"), outcome, files));
    };
    shape_cycles(&mut add);
    add(
        "independent-nonterminal",
        AMBIGUOUS,
        &[
            SET,
            "namespace App\n[terminal: false] @std::bus::message Topic\n[...Topic::Pending(stop: true)] @std::bus::message Other",
        ],
    );
    add(
        "missing-child",
        "E_UNRESOLVED_SYMBOL",
        &[&GENERATOR.replace("pub ", "[terminal: true] pub "), READER],
    );
    add(
        "demanded-before-budget",
        "E_DUPLICATE_ATTR",
        &[&format!(
            "{}attrs ends = [terminal: true]\n[terminal: false, ...ends] @std::bus::message Topic\ninvariant i {{ obligation.active(Topic::Pending) }}",
            repeated(11)
        )],
    );
    add(
        "independent-terminal",
        "accept",
        &[
            SET,
            "namespace App\nuse Topic::Pending as choose\n[terminal: true] @std::bus::message Topic\nattrs helper(n: Bool = false) = [...choose(stop: n)]\n[...helper()] @std::bus::message Other\ninvariant i { obligation.active(Other::Pending) }",
        ],
    );
    add(
        "independent-namespace",
        "accept",
        &[
            SET,
            "namespace App\nimport Topic as Policies\n[...Policies::Pending(stop: false)] @std::bus::message Topic\ninvariant i { obligation.active(App::Topic::Pending) }",
        ],
    );
    add(
        "inaccessible-no-charge",
        "accept",
        &[
            "namespace App\n[terminal: true, terminal: false] @std::bus::message Topic",
            HIDDEN_SET,
            GATE,
        ],
    );
    for (name, settings) in [
        ("signature", "signature: hmac_sha256"),
        ("window", "signature: none, replay_window_ms: 20"),
    ] {
        add(
            &format!("webhook-{name}"),
            "accept",
            &[&format!(
                "namespace App\nattrs opts = [{settings}]\n[...opts] @std::http::webhook Hook\nattrs dispatch_it = [dispatch: Hook.verify_signature]"
            )],
        );
    }
    add(
        "webhook-none",
        "accept",
        &[
            "namespace App\n[signature: none] pub @std::http::webhook Hook",
            "namespace Alt\npub component Hook { pub port verify_signature() }",
            "namespace Reader\nimport App as Alt\nattrs dispatch_it = [dispatch: Alt::Hook.verify_signature]",
        ],
    );
    rows
}

fn wrappers(diamond: bool, levels: usize) -> String {
    let mut text = String::from("namespace A\npub attrs api = [...p0]\n");
    for i in 0..levels {
        let next = i + 1;
        if diamond {
            writeln!(text,"attrs p{i} = [...l{i}, ...r{i}] attrs l{i} = [...p{next}] attrs r{i} = [...p{next}]").unwrap();
        } else {
            writeln!(text, "attrs p{i} = [...p{next}]").unwrap();
        }
    }
    let cycle = if diamond { "" } else { "...p0, " };
    write!(
        text,
        "attrs p{levels} = [{cycle}atomic: lock(gate)] pub lock gate"
    )
    .unwrap();
    text
}

const CYCLE: &str = "E_POLICY_CYCLE";
const WORK: &str = "E_POLICY_ROOT_WORK";
fn export_cases() -> Vec<Case> {
    let private = "namespace A\n[signature: ed25519] @std::http::webhook Hook\npub attrs api = [...helper]\nattrs helper = [dispatch: Hook.verify_signature]";
    vec![
        Case::new(
            "T4.exports.deep-cycle-public",
            CYCLE,
            &[&wrappers(false, 64)],
        ),
        Case::new(
            "T4.exports.repeated-diamond-public",
            WORK,
            &[&wrappers(true, 10)],
        ),
        Case::new(
            "T4.exports.deferred-private",
            "E_PRIVATE_IN_PUBLIC_SIGNATURE",
            &[private],
        ),
        Case::new(
            "T4.exports.deferred-public",
            "accept",
            &[&private.replace("] @", "] pub @")],
        ),
    ]
}

fn cycle_cases() -> Vec<Case> {
    let mut rows = vec![];
    let mut add = |name: &str, texts: &[&str]| {
        rows.push(Case::new(&format!("T7.cycles.{name}"), CYCLE, texts));
    };
    add(
        "unused",
        &["namespace A\nattrs a = [...b] attrs b = [...a]"],
    );
    add("self", &["namespace A\n// 🚦\nattrs a = [...a]"]);
    add(
        "shortest-min",
        &[
            "namespace A\nattrs a = [...d, ...c, ...b] attrs b = [...a] attrs c = [...c, ...a] attrs d = [...c]",
        ],
    );
    add(
        "parallel",
        &["namespace A\nattrs a = [pure, ...b, ...b] attrs b = [...a, ...a]"],
    );
    add(
        "repeated-destination",
        &["namespace A\nattrs a = [...b(n: true), ...b(n: false)] attrs b(n: Bool) = [...a]"],
    );
    add(
        "multiple-components",
        &["namespace A\nattrs z = [...z] attrs a = [...b] attrs b = [...a]"],
    );
    add(
        "reversed-files",
        &[
            "namespace B\nuse A::a as aa\npub attrs b = [...aa]",
            "namespace A\nuse B::b as bb\npub attrs a = [...bb]",
        ],
    );
    rows
}

fn shape_cycles(add: &mut impl FnMut(&str, &'static str, &[&str])) {
    for stop in ["true", "false"] {
        add(
            &format!("self-{stop}"),
            SHAPE,
            &[
                SET,
                &format!(
                    "namespace App\n[...Topic::Pending(stop: {stop})] @std::bus::message Topic"
                ),
            ],
        );
    }
    add(
        "mutual",
        SHAPE,
        &[
            SET,
            &SET.replace("Topic", "Other"),
            "namespace App\n[...Other::Pending(stop: true)] @std::bus::message Topic\n[...Topic::Pending(stop: true)] @std::bus::message Other",
        ],
    );
    add(
        "item-import",
        SHAPE,
        &[
            SET,
            "namespace App\nuse Topic::Pending\n[...Pending(stop: true)] @std::bus::message Topic",
        ],
    );
    add(
        "alias",
        SHAPE,
        &[
            SET,
            "namespace App\nuse Topic::Pending as choose\n[...choose(stop: true)] @std::bus::message Topic",
        ],
    );
    add(
        "nested-call",
        SHAPE,
        &[
            SET,
            "namespace App\nattrs wrapper(n: Bool) = [...Topic::Pending(stop: n)]\n[...wrapper(n: false)] @std::bus::message Topic",
        ],
    );
}

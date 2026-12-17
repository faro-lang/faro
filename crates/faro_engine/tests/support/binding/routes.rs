const ROUTES: [(&str, &str, &str, &str); 15] = [
    ("local", "", "standard_database", ""),
    (
        "absolute",
        "",
        "App::Platform::Policies::standard_database",
        "",
    ),
    (
        "item",
        "use App::Platform::Policies::standard_database",
        "standard_database",
        "standard_database",
    ),
    (
        "renamed-item",
        "use App::Platform::Policies::standard_database as db_policy",
        "db_policy",
        "db_policy",
    ),
    (
        "group",
        "use App::Platform::Policies::{standard_database as db_policy, ordered_events}",
        "db_policy",
        "db_policy",
    ),
    (
        "namespace",
        "import App::Platform::Policies",
        "Policies::standard_database",
        "Policies",
    ),
    (
        "renamed-namespace",
        "import App::Platform::Policies as P",
        "P::standard_database",
        "P",
    ),
    (
        "reexport-item",
        "import App::Platform::Api as F",
        "F::database",
        "F database",
    ),
    (
        "facade-group",
        "import App::Platform::Api as F\nuse F::{database as db_policy}",
        "db_policy",
        "db_policy F database",
    ),
    (
        "reexport-namespace",
        "import App::Platform::Api as F\nuse F::Defaults::standard_database as d",
        "d",
        "d F Defaults",
    ),
    (
        "forward",
        "use App::Platform::Policies::standard_database as settings",
        "settings",
        "settings",
    ),
    ("reference-before-declaration", "", "standard_database", ""),
    (
        "hidden-competitor",
        "import App::Platform::Policies as P",
        "P::standard_database",
        "P",
    ),
    (
        "no-competitor",
        "import App::Platform::Policies as P",
        "P::standard_database",
        "P",
    ),
    (
        "reversed-files",
        "import App::Platform::Api as F",
        "F::Defaults::standard_database",
        "F Defaults",
    ),
];

fn route_cases() -> Vec<Case> {
    let defs = "pub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]\npub attrs ordered_events = [ordering: partition_fifo]";
    let api = "namespace App::Platform::Api\npub import App::Platform::Policies as Defaults\npub import App::Platform::Policies::{standard_database as database}";
    let mut cases = Vec::new();
    for (name, header, path, hops) in ROUTES {
        let target = format!("[...{path}] datastore orders_db: relational {{}}");
        let a = "namespace App::Platform::Policies";
        let source = match name {
            "local" => format!("{a}\n{defs}\n{target}"),
            "reference-before-declaration" => format!("{a}\n{target}\n{defs}"),
            _ => format!("{a}\n{defs}"),
        };
        let b = format!("namespace App::Orders\n{header}\n{target}");
        let mut files = vec![source.as_str()];
        if !matches!(name, "local" | "reference-before-declaration") {
            files.push(&b);
        }
        if header.contains("Api") {
            files.push(api);
        }
        if name == "hidden-competitor" {
            files.push("namespace P\nattrs standard_database = [rank: 1]");
        }
        if matches!(name, "forward" | "reversed-files") {
            files.reverse();
        }
        cases.push(
            Case::new(
                &format!("T4.routes.{name}"),
                "same definition and effective fields",
                &files,
            )
            .facts(&[path, hops]),
        );
    }
    cases
}

fn negative_cases() -> Vec<Case> {
    let mut cases = vec![];
    let mut add = |name: &str, code, files: &[&str]| {
        cases.push(Case::new(&format!("T4.negative.{name}"), code, files));
    };
    collisions(&mut add);
    missing_and_wrong(&mut add);
    competing_and_private(&mut add);
    let unknown = "E_UNKNOWN_MACRO";
    add(
        "decorator-suffix",
        unknown,
        &["namespace A\ncomponent c { «a@fake::tx_ro»() port send() }"],
    );
    add(
        "generator-suffix",
        unknown,
        &["namespace A\n«a@fake::message» Event"],
    );
    add(
        "unbound-macro",
        unknown,
        &["namespace A\nuse std::bus::message as emit «a@message» Event"],
    );
    let pattern = "E_UNKNOWN_PATTERN";
    add(
        "property-suffix",
        pattern,
        &["namespace A\ninvariant safe { «afake::require_states»() }"],
    );
    add(
        "lease-suffix",
        pattern,
        &["namespace A\ncomponent c { machine M = «afake::two_phase_lease»() }"],
    );
    add(
        "unbound-pattern",
        pattern,
        &["namespace A\ninvariant safe { «arequire_states»() }"],
    );
    add(
        "mutual-facades",
        "E_FACADE_CYCLE",
        &[
            "namespace A\npub import B::{«bmissing»}",
            "namespace B\npub import A::{«amissing»}",
        ],
    );
    // The absolute and alias paths both end at the same written declaration.
    let same = cases
        .iter_mut()
        .find(|c| c.id.ends_with("equal-target"))
        .unwrap();
    same.sites.insert('d', same.sites[&'b'].clone());
    cases
}

fn audience_cases() -> Vec<Case> {
    let mut cases = vec![];
    let mut add = |name: &str, files: &[&str], code| {
        cases.push(
            Case::new(
                &format!("T4.audiences.{name}"),
                "same permitted audience, bounded graph work, no partial aliases",
                files,
            )
            .reject(code),
        );
    };
    add(
        "parent-subtree",
        &[
            "namespace App::Platform::Policies\npub(parent) component c { pub(in App::Platform) port send() }",
        ],
        "",
    );
    add(
        "subtree-parent",
        &[
            "namespace App::Platform::Policies\npub(in App::Platform) component c { pub(parent) port send() }",
        ],
        "",
    );
    add(
        "reexport-equal",
        &[
            "namespace App::Platform::Policies\npub(parent) attrs p = [pure]",
            "namespace App::Platform::Api\npub(in App::Platform) import App::Platform::Policies::{p}",
            "namespace App::Platform::Reader\n[...App::Platform::Api::p] lock gate",
        ],
        "",
    );
    add(
        "private-helper",
        &[
            "namespace A\npub attrs api = [...helper] attrs helper = [atomic: lock(gate)] pub lock gate",
        ],
        "",
    );
    add(
        "opaque-id",
        &[
            "namespace A\ndatastore db: relational { schema rows { id: Uuid } } pub struct T { id: Id<db.rows> }",
        ],
        "",
    );
    add(
        "explicit-std",
        &["namespace A\n@std::bus::message Event"],
        "",
    );
    add(
        "hook-alias",
        &["namespace A\nuse std::bus::message as emit @emit Event"],
        "",
    );
    add(
        "grouped-rollback",
        &[
            "namespace A\npub attrs p = [rank: 1]",
            "namespace B\nuse A::{p, «amissing»} [...p] lock gate",
        ],
        "E_UNRESOLVED_SYMBOL",
    );
    cases
}

fn export_cases() -> Vec<Case> {
    vec![export_case(false), export_case(true)]
}

fn export_case(diamond: bool) -> Case {
    use std::fmt::Write as _;
    let name = if diamond {
        "repeated-diamond-private"
    } else {
        "deep-cycle-private"
    };
    let mut text = String::from("namespace A\npub attrs «aapi» = [...«bp0»]\n");
    // Consecutive marker pairs encode the leftmost predecessor at each
    // diamond. χ and ψ sort after all 128 generated helper sites.
    for i in 0..64 {
        let tag = char::from_u32(0x100 + 2 * i + 1).unwrap();
        let next = i + 1;
        if diamond {
            let left = char::from_u32(0x100 + 2 * i).unwrap();
            writeln!(text,"attrs p{i} = [...«{left}l{i}», ...r{i}] attrs l{i} = [...«{tag}p{next}»] attrs r{i} = [...p{next}]").unwrap();
        } else {
            writeln!(text, "attrs p{i} = [...«{tag}p{next}»]").unwrap();
        }
    }
    let cycle = if diamond { "" } else { "...p0, " };
    write!(
        text,
        "attrs p64 = [{cycle}atomic: lock(«χgate»)] lock «ψgate»"
    )
    .unwrap();
    Case::new(
        &format!("T4.exports.{name}"),
        "E_PRIVATE_IN_PUBLIC_SIGNATURE",
        &[&text],
    )
}

fn collisions(mut add: impl FnMut(&str, &'static str, &[&str])) {
    let dup = "E_DUPLICATE_NAME";
    let origin = "namespace A\npub attrs p = [rank: 1]";
    add(
        "duplicate-namespace",
        dup,
        &["namespace «aA»", "namespace «bA»"],
    );
    for (name, body) in [
        (
            "duplicate-alias",
            "import A as «aevents» import A as «bevents»",
        ),
        (
            "duplicate-declaration",
            "lock «aevents» attrs «bevents» = [rank: 1]",
        ),
        (
            "group-and-simple",
            "use A::{p as «aevents»} use A::p as «bevents»",
        ),
        (
            "repeated-group",
            "use A::{p as «aevents», p as «bevents», p as «cevents»}",
        ),
        (
            "component-and-group",
            "component «aevents» {} use A::{p as «bevents»}",
        ),
        ("message-lock", "use std::bus::«amessage» lock «bmessage»"),
        (
            "message-attrs",
            "attrs «amessage» = [pure] use std::bus::«bmessage»",
        ),
        ("intrinsic", "use std::props::require_states as «ais_some»"),
        (
            "formal-shadow",
            "lock «agate» attrs policy(«bgate»: Int) = [rank: gate]",
        ),
        (
            "facade-collision",
            "pub import A::{p as «aevents»} lock «bevents»",
        ),
        (
            "relaxation",
            "relaxations { «ar»: \"ok\" } attrs «br» = [pure]",
        ),
    ] {
        add(name, dup, &[origin, &format!("namespace B\n{body}")]);
    }
}
fn missing_and_wrong(mut add: impl FnMut(&str, &'static str, &[&str])) {
    let origin = "namespace A\npub attrs p = [rank: 1]";
    add(
        "selective-import",
        "E_BARE_ITEM_IMPORT",
        &[origin, "namespace B\n«aimport» A::{«bp»}"],
    );
    let unresolved = "E_UNRESOLVED_SYMBOL";
    add(
        "group-missing",
        unresolved,
        &[origin, "namespace B\nuse A::{p, «amissing»}"],
    );
    add(
        "missing-qualified",
        unresolved,
        &[origin, "namespace B\n[...«aA::missing»] lock gate"],
    );
    add(
        "missing-forward",
        unresolved,
        &[origin, "namespace B\npub import A::{«amissing»}"],
    );
    let wrong = "E_WRONG_KIND";
    add(
        "use-lock",
        wrong,
        &[
            "namespace A\npub lock «bgate»",
            "namespace B\nuse «aA::gate»",
        ],
    );
    add(
        "use-type",
        wrong,
        &[
            "namespace A\npub type «bT» = Int",
            "namespace B\nuse «aA::T»",
        ],
    );
    add(
        "spread-hook",
        wrong,
        &["namespace B\nuse std::bus::«bmessage» [...«amessage»] lock gate"],
    );
    add(
        "spread-namespace",
        wrong,
        &[origin, "namespace B\nimport A as «bF» [...«aF»] lock gate"],
    );
}
fn competing_and_private(mut add: impl FnMut(&str, &'static str, &[&str])) {
    let ambiguous = "E_AMBIGUOUS_ROUTE";
    let alias = "namespace B\nimport A as «cP» [...«aP::p»] lock gate";
    let policy = "namespace A\npub attrs «dp» = [rank: 1]";
    add(
        "absolute-alias",
        ambiguous,
        &[policy, alias, "namespace P\npub attrs «bp» = [rank: 2]"],
    );
    add(
        "visible-competitor",
        ambiguous,
        &[policy, alias, "namespace P\npub lock «bp»"],
    );
    add(
        "equal-target",
        ambiguous,
        &[
            "namespace A\npub attrs «bp» = [rank: 1]",
            "namespace B\nimport «cA» [...«aA::p»] lock gate",
        ],
    );
    let private = "namespace A\nattrs «bp» = [rank: 1]";
    let visibility = "E_VISIBILITY_VIOLATION";
    add(
        "private-alias",
        visibility,
        &[
            "namespace A\nattrs «cp» = [rank: 1]",
            "namespace B\nimport A as «bF» [...«aF::p»] lock gate",
        ],
    );
    add(
        "private-absolute",
        visibility,
        &[private, "namespace B\n[...«aA::p»] lock gate"],
    );
    add(
        "private-forward",
        visibility,
        &[private, "namespace B\npub import A::{«ap»}"],
    );
    let leak = "E_PRIVATE_IN_PUBLIC_SIGNATURE";
    add(
        "private-dependency",
        leak,
        &[
            "namespace A\npub attrs «aapi» = [...«bhelper»] attrs helper = [atomic: lock(«cgate»)] lock «dgate»",
        ],
    );
    add(
        "nested-widening",
        leak,
        &["namespace App::Platform::Policies\npub(parent) component «bc» { pub port «asend»() }"],
    );
    add(
        "reexport-widening",
        leak,
        &[
            "namespace App::Platform::Policies\npub(parent) attrs «bp» = [pure]",
            "namespace App::Platform::Api\npub import App::Platform::Policies::{«ap»}",
        ],
    );
}

use engine::{
    candidate::{Stage, Status},
    catalog::snapshot::{Snapshot, Source},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs::File,
    io::Write,
    path::PathBuf,
};

struct Case {
    id: String,
    expected: &'static str,
    files: Vec<Source>,
    code: &'static str,
    sites: BTreeMap<char, (String, usize, usize)>,
    facts: Vec<String>,
}

impl Case {
    // «a…» is primary and b, c, … are related sites in semantic order.
    // Nesting permits a formal and its default to overlap.
    fn new(id: &str, expected: &'static str, sources: &[&str]) -> Self {
        let mut sites = BTreeMap::new();
        let mut files = Vec::<Source>::new();
        for src in sources {
            let mut chars = src.chars();
            let mut text = String::new();
            let mut stack = vec![];
            let mut marks = vec![];
            while let Some(c) = chars.next() {
                match c {
                    '«' => stack.push((chars.next().unwrap(), text.len())),
                    '»' => {
                        let (tag, start) = stack.pop().unwrap();
                        marks.push((tag, start, text.len()));
                    }
                    _ => text.push(c),
                }
            }
            assert!(stack.is_empty());
            let ns = text
                .split_whitespace()
                .nth(1)
                .unwrap()
                .to_lowercase()
                .replace("::", "/");
            let mut path = format!("{ns}.faro");
            if files.iter().any(|f| f.path == path) {
                path = format!("{ns}/mod.faro");
            }
            for (tag, start, end) in marks {
                assert!(sites.insert(tag, (path.clone(), start, end)).is_none());
            }
            files.push(Source { path, text });
        }
        let code = if expected.starts_with("E_") {
            expected
        } else {
            ""
        };
        Self {
            id: id.into(),
            expected,
            files,
            code,
            sites,
            facts: vec![],
        }
    }

    fn facts(mut self, names: &[&str]) -> Self {
        self.facts = names.iter().map(|s| (*s).into()).collect();
        self
    }

    fn destination(&self) -> Vec<&'static str> {
        if !self.code.is_empty() {
            return vec![];
        }
        match self.id.as_str() {
            "T8.origins.ordered-list" => vec!["E_ATTR_CONFLICT"],
            "T8.origins.direct-value" | "T9.substitutions.seventeen" => vec!["E_ATTR_TARGET"],
            "T9.field-699.substituted" => vec!["E_LIB_HIDDEN_ASSUMPTION", "E_ATTR_TARGET"],
            "T9.field-700.substituted" | "T9.field-857.substituted" => vec!["E_INVALID_PER_PATH"],
            id if id.ends_with("catalog1000000") => vec!["E_INVALID_PROJECTION"; 243],
            id if id.starts_with("T9.field-")
                && !matches!(
                    id.get(9..12).unwrap_or_default(),
                    "707"
                        | "788"
                        | "789"
                        | "790"
                        | "791"
                        | "792"
                        | "845"
                        | "846"
                        | "847"
                        | "848"
                        | "926"
                ) =>
            {
                vec!["E_ATTR_TARGET"]
            }
            _ => vec![],
        }
    }
    fn status(&self) -> Status {
        if !self.destination().is_empty() {
            Status::Invalid(Stage::Destination)
        } else if self.code.is_empty() {
            Status::Incomplete(Stage::Destination)
        } else {
            Status::Invalid(Stage::Expansion)
        }
    }
}

fn suite(owner: &str, count: usize, cases: Vec<Case>) {
    let mut ids = BTreeSet::new();
    for case in cases {
        assert!(ids.insert(case.id.clone()));
        assert_eq!(case.code.is_empty(), case.sites.is_empty(), "{}", case.id);

        for reverse in [false, true] {
            let mut files = case.files.clone();
            if reverse {
                files.reverse();
            }
            inspect(&case, Snapshot::synthetic(&files).unwrap());
            if files.len() == 1 {
                break;
            }
        }
        if let Some(dir) = std::env::var_os(REPORT) {
            let mut out = File::create_new(PathBuf::from(dir).join(owner).join(&case.id)).unwrap();
            writeln!(out, "{}\t{}", case.id, case.expected).unwrap();
        }
    }
    assert_eq!(ids.len(), count);
}

include!("fields.rs");
const WORK: &str = "E_POLICY_ROOT_WORK";
include!("../preflight/cost.rs");

const DUP: &str = "E_DUPLICATE_ATTR";
const RANGE: &str = "E_ATTR_RANGE";
const BIND: &str = "E_ARGUMENT_RANGE";
const HISTORY: &str = "exact selected and skipped default chains and value";
const ORIGIN: &str = "ordered distinct chains with supplying and receiving sites";
const BUDGET: &str = "attrs budget(n: Int = 0) = [max_attempts: n]";

fn variant(name: &str) -> Case {
    let spec = include_str!("../../../../../docs/lang/04-faro-v0.3-syntax-spec.md");
    let mut examples = spec
        .split("```faro\n")
        .skip(1)
        .map(|s| s.split_once("```").unwrap().0);
    let prefix = examples
        .next()
        .unwrap()
        .split_once("pub attrs reliable_events")
        .unwrap()
        .0;
    let receiver = examples.next().unwrap();
    let nested = examples
        .find(|s| s.starts_with("pub attrs retry_budget"))
        .unwrap();
    let mut policy = format!("{prefix}{nested}");
    if name == "inner-edited4" {
        policy = policy.replace("Int = 3", "Int = 4");
    }
    if name == "inner-omitted3" {
        policy = policy.replace("retry_budget(attempts: attempts)", "retry_budget()");
    }
    let actual = match name {
        "explicit5" => "attempts: 5",
        "explicit2" => "attempts: 2",
        _ => "",
    };
    Case::new(
        &format!("T5.forward.{name}"),
        HISTORY,
        &[&policy, &receiver.replace("attempts: 5", actual)],
    )
}
#[test]
fn forward() {
    suite(
        "forward",
        5,
        [
            "default5",
            "explicit5",
            "explicit2",
            "inner-edited4",
            "inner-omitted3",
        ]
        .map(variant)
        .into(),
    );
}
fn costs(owner: &str) {
    let mut cases = cost_cases(&owner.replace('_', "-"));
    let nested = cases
        .iter_mut()
        .find(|c| c.id.ends_with("forwarded45"))
        .unwrap();
    nested.files = variant("explicit5").files;
    suite(owner, 9, cases);
}
#[test]
fn cost_cold_f() {
    costs("cost_cold_f");
}
#[test]
fn cost_warm_f() {
    costs("cost_warm_f");
}

fn single(id: &str, outcome: &'static str, body: &str, key: &str) -> Case {
    Case::new(id, outcome, &[&format!("namespace A\n/* 🚦 */ {body}")]).facts(&[key])
}
#[test]
fn narrow() {
    let add = |name: &str, outcome, body: &str| {
        single(
            &format!("T5.narrow.{name}"),
            outcome,
            body,
            if outcome == BIND {
                "attempts"
            } else {
                "max_attempts"
            },
        )
    };
    let inner = "attrs retry_budget(«battempts: Int(1..16)») = [max_attempts: attempts]\nattrs forward(«em: Int») = [«d...retry_budget(«cattempts»: «am»)»]";
    let budget = "attrs budget(«dn: Int = 0») = [«bmax_attempts»: «cn»]";
    suite(
        "narrow",
        7,
        vec![
            add(
                "nested17",
                BIND,
                &format!("{inner}\nattrs «ibroken» = [«h...forward(«fm»: «g17»)»]"),
            ),
            add(
                "narrowed-forward",
                BIND,
                &format!(
                    "{inner}\nattrs outer(«ix: Int = «j17»») = [«h...forward(«fm»: «gx»)»]\n[«k...outer()»] lock «ltarget»"
                ),
            ),
            add(
                "unused-zero",
                RANGE,
                &format!("{budget}\nattrs «gbroken» = [«f...budget(«en»: «a0»)»]"),
            ),
            add(
                "unused-zero-default",
                RANGE,
                "attrs budget(«dn: Int = «a0»») = [«bmax_attempts»: «cn»]\nattrs «fchosen» = [«e...budget()»]",
            ),
            add(
                "unused-forward-zero",
                RANGE,
                &format!(
                    "{budget}\nattrs forward(«hm: Int») = [«g...budget(«en»: «fm»)»]\nattrs «kbroken» = [«j...forward(«im»: «a0»)»]"
                ),
            ),
            add(
                "unused-explicit5",
                "accept",
                &format!("{BUDGET}\nattrs override_zero = [...budget(n: 5)]"),
            ),
            add(
                "unused17",
                "accept",
                &format!("{BUDGET}\nattrs later = [...budget(n: 17)]"),
            ),
        ],
    );
}
fn zero(owner: &str, key: &str) -> Case {
    single(
        &format!("T9.{owner}.zero"),
        RANGE,
        &format!(
            "attrs policy(«dn: Int») = [«b{key}»: «cn»]\n[«f...policy(«en»: «a0»)»] lock «gtarget»"
        ),
        key,
    )
}
#[test]
fn substitutions() {
    suite(
        "substitutions",
        2,
        vec![
            zero("substitutions", "max_attempts"),
            single(
                "T9.substitutions.seventeen",
                "accept",
                "attrs policy(n: Int) = [max_attempts: n]\n[...policy(n: 17)] lock target",
                "max_attempts",
            ),
        ],
    );
}
#[test]
fn actors_parameter() {
    suite(
        "actors_parameter",
        1,
        vec![zero("actors-parameter", "max_actors")],
    );
}
#[test]
fn instances_parameter() {
    suite(
        "instances_parameter",
        1,
        vec![zero("instances-parameter", "instances")],
    );
}
#[test]
fn ordinary() {
    suite(
        "ordinary",
        1,
        vec![single(
            "T6.ordinary.after-preflight",
            DUP,
            "attrs p = [«cterminal»: true]\n[«bterminal»: false, «a...p»] @std::bus::message Topic",
            "terminal",
        )],
    );
}
fn collision_cases() -> Vec<Case> {
    let add = |name: &str, body: &str, key: &str| {
        single(&format!("T8.collisions.{name}"), DUP, body, key)
    };
    vec![
        add(
            "diamond",
            "attrs base = [«d«fmax_attempts»»: 3]\nattrs left = [«c...base»]\nattrs right = [«e...base»]\nattrs diamond = [«b...left», «a...right»]",
            "max_attempts",
        ),
        add(
            "equal-list",
            "attrs p = [«bon»: ['Busy'], «aon»: ['Busy']]",
            "on",
        ),
        add("equal-flag", "attrs p = [«bpure», «apure»]", "pure"),
        add(
            "repeated-spread",
            "attrs p = [«c«drank»»: 1]\n[«b...p», «a...p»] lock gate",
            "rank",
        ),
        add(
            "symbolic",
            "attrs p(n: Int) = [«brank»: n, «arank»: n]",
            "rank",
        ),
        add(
            "written-first",
            "attrs p = [«crank»: 1]\n[«brank»: 2, «a...p»] lock gate",
            "rank",
        ),
        add(
            "written-last",
            "attrs p = [«crank»: 1]\n[«b...p», «arank»: 2] lock gate",
            "rank",
        ),
        Case::new(
            "T8.collisions.same-value",
            DUP,
            &[
                "namespace A\npub attrs p = [«c«drank»»: 1]",
                "namespace B\nuse A::p as other\n[«b...A::p», «a...other»] lock gate",
            ],
        )
        .facts(&["rank"]),
        add(
            "local-key",
            "[«brelaxed_by»: [], «arelaxed_by»: []] lock gate",
            "relaxed_by",
        ),
    ]
}
#[test]
fn collisions() {
    suite("collisions", 9, collision_cases());
}
fn origin_cases() -> Vec<Case> {
    let add = |name: &str, body: &str| single(&format!("T8.origins.{name}"), ORIGIN, body, "rank");
    let mut nested = variant("default5");
    nested.id = "T8.origins.nested-forward".into();
    nested.expected = ORIGIN;
    vec![
        Case::new(
            "T8.origins.two-routes",
            ORIGIN,
            &[
                "namespace A\npub lock gate\npub attrs p = [atomic: lock(gate)]",
                "namespace B\nuse A::p as other\nlock gate\ncomponent c { [...A::p] port first() [...other] port second() }",
            ],
        ),
        add(
            "explicit-equal-default",
            "attrs p(n: Int = 5) = [rank: n]\n[...p(n: 5)] lock gate",
        ),
        add(
            "selected-default",
            "attrs p(n: Int = 5) = [rank: n]\n[...p()] lock gate",
        ),
        add(
            "skipped-default",
            "attrs p(n: Int = 5, again: Bool) = [rank: n, reentrant: again]\n[...p(again: false, n: 0_2)] lock gate",
        ),
        add(
            "ordered-list",
            "lock first lock second\nattrs p = [acquires: [first, second, first]]\ncomponent c { [...p] port send() }",
        ),
        nested,
        add(
            "direct-value",
            "[rank: 5, reentrant: false, relaxed_by: []] lock gate",
        ),
    ]
}
#[test]
fn origins() {
    suite("origins", 7, origin_cases());
}

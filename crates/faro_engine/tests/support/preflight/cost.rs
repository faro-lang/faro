fn repeated(n: usize) -> String {
    let mut t = String::from("namespace A\nattrs w0 = [pure]\n");
    for i in 1..=n {
        writeln!(t, "attrs w{i} = [...w{0}, ...w{0}]", i - 1).unwrap();
    }
    t
}

fn chain(n: usize) -> String {
    let mut t = String::from("namespace A\nattrs p1 = [pure]\n");
    for i in 2..=n {
        writeln!(t, "attrs p{i} = [...p{}]", i - 1).unwrap();
    }
    t
}

fn names(n: usize, suffix: &str) -> String {
    (1..=n)
        .map(|i| format!("a{i}{suffix}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn list(n: usize) -> String {
    format!(
        "namespace A\nattrs batch = [idempotent_by: [{}]]\n",
        names(n, "")
    )
}

// The ordinary preflight run isolates the root budget. The supplemental
// full-width input also supplies all 994,599 matching port parameters.
fn catalog(n: usize, matching: bool) -> String {
    let mut t = list(4093);
    let params = if matching {
        names(4093, ": Uuid")
    } else {
        String::new()
    };
    writeln!(
        t,
        "attrs z = [idempotent_by: [{}]]\ncomponent c {{",
        names(n, "")
    )
    .unwrap();
    for i in 0..243 {
        writeln!(t, "[...batch] port send{i}({params})").unwrap();
    }
    t.push_str("}\n");
    t
}

const DEPTH: &str = "E_POLICY_DEPTH";
const CATALOG: &str = "E_POLICY_CATALOG_WORK";
const COST: &str = "exact logical cost, selected chains and crossings";
fn cost_cases(owner: &str) -> Vec<Case> {
    let mut rows = vec![];
    let mut add = |name: &str, outcome, files: &[&str]| {
        rows.push(Case::new(&format!("T7.{owner}.{name}"), outcome, files));
    };
    if owner.starts_with("limits") {
        add("depth33", DEPTH, &[&chain(33)]);
        add("deep-chain", DEPTH, &[&chain(2048)]);
        add(
            "depth-before-work",
            DEPTH,
            &[
                &chain(33),
                &repeated(11).replace("namespace A", "namespace B"),
            ],
        );
        add("work4097", WORK, &[&list(4094)]);
        add("w11-6143", WORK, &[&repeated(11)]);
        add(
            "work-before-catalog",
            WORK,
            &[
                &catalog(574, false),
                &repeated(11).replace("namespace A", "namespace B"),
            ],
        );
        add("catalog1000001", CATALOG, &[&catalog(574, false)]);
        add(
            "crossing-root",
            CATALOG,
            &[
                &catalog(573, false),
                "namespace B\nattrs z = [pure] attrs a = [pure]",
            ],
        );
    } else if owner.starts_with("summary") {
        add(
            "w10",
            "3071 units before duplicate, reuse summaries",
            &[&repeated(10)],
        );
    } else {
        let spec = include_str!("../../../../../docs/lang/04-faro-v0.3-syntax-spec.md");
        let mut examples = spec
            .split("```faro\n")
            .skip(1)
            .map(|s| s.split_once("```").unwrap().0);
        let a = examples.next().unwrap();
        let b = examples.next().unwrap();
        add("original37", COST, &[a, b]);
        let forwarded = a.replace("max_attempts: attempts", "...retry_budget(n: attempts)")
            + "\nattrs retry_budget(n: Int) = [max_attempts: n]";
        add("forwarded45", COST, &[&forwarded, b]);
        for bytes in [64, 65] {
            let ns = "A".repeat(bytes - "::gate".len());
            let alias = "P".repeat(if bytes == 64 { 90 } else { 1 });
            add(
                &format!("alias{bytes}"),
                COST,
                &[
                    &format!("namespace {ns}\npub lock gate"),
                    &format!(
                        "namespace B\nimport {ns} as {alias}\nattrs group = [atomic: lock({alias}::gate)]"
                    ),
                ],
            );
            let scalar = format!("{}1", "0".repeat(64));
            let literal = &scalar[65 - bytes..];
            add(
                &format!("scalar{bytes}"),
                COST,
                &[&format!(
                    "namespace A\nattrs group = [rank: {literal}, idempotent_by: [{}]]",
                    "x".repeat(bytes)
                )],
            );
        }
        add("depth32", COST, &[&chain(32)]);
        add("work4096", COST, &[&list(4093)]);
        add("catalog1000000", COST, &[&catalog(573, false)]);
    }
    rows
}

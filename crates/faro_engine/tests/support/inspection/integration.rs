// Consume the current driver's completed predecessor records, never a saved run.
// Syntax, op-lines and isolation have no model rights. Replay the parser corpus
// under each viewer, and project every file (including rejected inputs).
use std::{collections::BTreeMap, path::Path};
fn inventory() -> BTreeMap<String, (String, String)> {
    let data =
        engine::json::parse_json(include_str!("../../../../../tools/faro_ref/m9_cases.json"))
            .unwrap();
    let mut cases = BTreeMap::new();
    for row in data.get("assertions").unwrap().as_array().unwrap() {
        let r = row.as_array().unwrap();
        let id = r[0].as_str().unwrap();
        if r[1].as_str() != Some("i") || id.starts_with("T3.resident.") {
            assert!(
                cases
                    .insert(
                        id.into(),
                        (r[2].as_str().unwrap().into(), r[4].as_str().unwrap().into())
                    )
                    .is_none()
            );
        }
    }
    assert_eq!(cases.len(), 2153);
    cases
}
fn oracle(root: &Path, scope: &Scope, id: &str, kind: &str, outcome: &str) {
    use faro_syntax::syntax::authored::{parse_document, parse_operation};
    let text = fs::read_to_string(root.join("inputs").join(id)).unwrap();
    if kind == "op" {
        let op = parse_operation(&text);
        assert_eq!(op.is_ok(), outcome == "accept");
        if !op.is_ok() {
            // Shared rows pin shipping op-lines to E_PARSE. The authored
            // operation parser retains that exact site under E_OP_PARSE.
            assert_eq!(op.diagnostics[0].code, "E_OP_PARSE");
            if outcome == "E_PARSE" {
                let shipping = faro_syntax::parse_opline(&text);
                assert_eq!(shipping.diagnostics[0].code, outcome);
                assert_eq!(shipping.diagnostics[0].span, op.diagnostics[0].span);
            } else {
                assert_eq!(op.diagnostics[0].code, outcome);
            }
        }
        return;
    }
    assert_eq!(kind, "file");
    let parsed = parse_document(&text).result;
    assert_eq!(parsed.is_ok(), outcome == "accept", "{id}");
    let ns = parsed
        .value
        .as_ref()
        .map_or_else(|| "App".into(), |d| d.namespace.segments.join("::"));
    let input = catalog(&[file(&ns, &text)]);
    let result = view(&input, scope);
    assert!(result.verdict.is_none());
    if !parsed.is_ok() {
        assert_eq!(parsed.diagnostics[0].code, outcome);
        assert!(matches!(result.status, Validation::Invalid(_)));
    }
    if scope == &Scope::Public {
        assert!(
            result
                .details
                .diagnostics
                .iter()
                .all(|d| d.primary.is_none() && d.related.is_empty())
        );
        assert!(result.details.declarations.iter().all(|d| d.site.is_none()));
    }
    check_file(id, &input, &result);
}
fn compare_record(root: &Path, scope: &Scope, id: &str, suite: &str) {
    let read = |run: &str| {
        fs::read(
            root.join(suite)
                .join(format!("{run}_views"))
                .join(format!("{id}.{scope:?}")),
        )
        .unwrap()
    };
    let public = read("M9_RECORDS");
    assert!(
        !public.is_empty() && public == read("M9_PRIVATE_RECORDS"),
        "{id} {scope:?}"
    );
}
fn completed(root: &Path, prior: &BTreeMap<String, (String, String)>) -> BTreeMap<String, String> {
    let mut pending = prior.clone();
    for line in fs::read_to_string(root.join("completed")).unwrap().lines() {
        let mut fields = line.split('\t');
        let id = fields.next().unwrap();
        let (owner, outcome) = pending.remove(id).unwrap();
        assert_eq!(fields.next(), Some(owner.as_str()));
        assert_eq!(fields.next(), Some(outcome.as_str()));
        assert_eq!(fields.next(), None);
    }
    assert!(pending.is_empty());
    let mut kinds = BTreeMap::new();
    for line in fs::read_to_string(root.join("inputs/index"))
        .unwrap()
        .lines()
    {
        let row: Vec<_> = line.split('\t').collect();
        assert!(kinds.insert(row[1].to_owned(), row[2].to_owned()).is_none());
    }
    assert_eq!(kinds.len(), 240);
    kinds
}
#[test]
fn integration() {
    let prior = inventory();
    // Like m9_oracle, only the dedicated driver can attest the completed
    // sibling binaries. A standalone Cargo run must never emit those records.
    let Some(dir) = std::env::var_os("M9_INTEGRATION") else {
        assert!(std::env::var_os(REPORT).is_none());
        let a = catalog(&[file("B", FLOW)]);
        let full = proof(&a, ProofOptions::default());
        let public = a
            .assess(&Scope::Full, &ClaimRequest::All, ProofOptions::default())
            .unwrap()
            .inspect(&Scope::Public, &Selection::All, usize::MAX)
            .unwrap();
        assert_eq!(full.verdict, Some(Verdict::Violated));
        assert_eq!(full.verdict, public.verdict);
        assert!(public.restricted && public.details.claims.is_empty());
        return;
    };
    let root = PathBuf::from(dir);
    let kinds = completed(&root, &prior);
    for (n, count) in [208, 156, 137, 76, 58, 16, 61, 57, 1012, 64, 80, 50, 125, 53]
        .into_iter()
        .enumerate()
    {
        let prefix = format!("T{}.", n + 1);
        for (label, scope) in [
            ("full-authority", Scope::Full),
            ("restricted", Scope::Public),
        ] {
            let mut seen = 0;
            for (id, (owner, outcome)) in prior.iter().filter(|(id, _)| id.starts_with(&prefix)) {
                match owner.split_once("::").unwrap().0 {
                    "m9_oracle" => oracle(&root, &scope, id, &kinds[id], outcome),
                    "m9_syntax" | "driver" | "m9_isolation" | "m9_shipping" => {
                        // These remain original-owner observations only. An
                        // authored operation cannot be used to acquire access.
                        assert!(matches!(prefix.as_str(), "T1." | "T2."));
                        assert!(!kinds.contains_key(id));
                    }
                    suite => compare_record(&root, &scope, id, suite),
                }
                seen += 1;
            }
            assert_eq!(seen, count);
            observe(
                "integration",
                &format!("{prefix}integration.{label}"),
                "public outcomes match internal observations",
            );
        }
    }
}

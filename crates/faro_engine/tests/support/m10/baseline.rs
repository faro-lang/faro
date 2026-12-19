//! Preserve old proof data. Diagnostic snapshots remain opaque bytes.
use crate::fixtures::Fixture;
use faro_engine::{
    catalog::Catalog,
    check::e3::{ProofOptions, VerdictStatus, model::compile_catalog_models},
    query::{
        OutputFormat, packet::build_postgres_ddl_for_catalog,
        sensitivity::run_assumption_sensitivity, what_if::WhatIfDepth,
    },
};
use std::{collections::BTreeMap, io::Write, path::PathBuf, process::Command};

/// Emit an exclusive run-bound record when invoked by the evidence driver.
pub fn record(name: &str, data: impl IntoIterator<Item = (String, String)>) {
    let Some(dir) = std::env::var_os("M10_REPORT") else {
        return;
    };
    let mut file = std::fs::File::create_new(PathBuf::from(dir).join(name)).unwrap();
    let run = std::env::var("M10_RUN").unwrap();
    for pair in [
        ("run".to_owned(), run),
        ("case".to_owned(), name.to_owned()),
    ]
    .into_iter()
    .chain(data)
    {
        for field in <[String; 2]>::from(pair) {
            file.write_all(&field.len().to_le_bytes()).unwrap();
            file.write_all(field.as_bytes()).unwrap();
        }
    }
}

/// Verify the historical proof and capture otherwise unavailable engine evidence.
pub fn historical(name: &str, entries: usize, claims: usize, queries: usize) {
    let fixture = Fixture::new(name);
    let catalog = Catalog::load(&fixture.0).unwrap();
    let checked = faro_engine::check_catalog(&catalog);
    assert!(checked.is_ok());
    let options = ProofOptions {
        check_vacuity: true,
        ..ProofOptions::default()
    };
    let proof = faro_engine::prove_catalog(&catalog, options);
    assert!(proof.is_ok());
    assert_eq!(proof.semantic_digest, checked.semantic_digest);
    let live = Command::new("z3")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    assert_eq!(proof.smt.solver, if live { "z3" } else { "none" });
    let models = compile_catalog_models(&checked.expanded.catalog, &checked.resolved);
    assert_eq!(models.len(), entries);
    assert_eq!(proof.e3.flow_verdicts.len(), entries);
    assert_eq!(
        models.iter().map(|m| m.invariants.len()).sum::<usize>(),
        claims
    );
    assert!(proof.e3.vacuity.iter().all(|v| v.killed_by.is_some()));
    assert_eq!(
        proof.e3.vacuity.len(),
        match name {
            "acme-platform" => 9,
            "faro-self" => 8,
            "iam-showcase" => 3,
            "webhook-showcase" => 2,
            _ => unreachable!(),
        }
    );
    if live {
        assert_eq!(proof.smt.queries.len(), queries);
    }
    let ddl = build_postgres_ddl_for_catalog(&catalog, None);
    let sensitivity = run_assumption_sensitivity(
        &catalog,
        None,
        WhatIfDepth::Prove,
        options.max_states,
        OutputFormat::Json,
    );
    assert_eq!(sensitivity.base_digest, proof.semantic_digest);
    let mut rows = BTreeMap::new();
    for (ns, source) in &checked.expanded.catalog.files {
        rows.insert(format!("ast/{ns}"), format!("{:?}", source.file));
        rows.insert(
            format!("text/{ns}"),
            faro_engine::fmt::format_file(&source.file),
        );
    }
    for model in &models {
        let flow = &model.flow_fqn;
        let verdict = &proof.e3.flow_verdicts[flow];
        assert_eq!(verdict.status, VerdictStatus::Proved);
        rows.insert(format!("model/{flow}"), format!("{model:?}"));
        rows.insert(
            format!("states/{flow}"),
            verdict.states_explored.to_string(),
        );
        for inv in &model.invariants {
            rows.insert(
                format!("claim/{flow}/{}", inv.fqn),
                format!("{:?}", inv.trigger),
            );
        }
    }
    port_evidence(name, &proof, &mut rows);
    for v in &proof.e3.vacuity {
        rows.insert(
            format!("kill/{}", v.invariant_fqn),
            v.killed_by.clone().unwrap(),
        );
    }
    rows.extend([
        ("digest".to_owned(), proof.semantic_digest),
        (
            "origins".to_owned(),
            format!("{:?}", checked.expanded.origins),
        ),
        ("resolution".to_owned(), format!("{:?}", checked.resolved)),
        ("intervals".to_owned(), format!("{:?}", checked.e2)),
        ("options".to_owned(), format!("{options:?}")),
        ("diagnostics".to_owned(), format!("{:?}", proof.diagnostics)),
        ("proof".to_owned(), format!("{:?}", proof.e3)),
        ("solver".to_owned(), proof.smt.solver),
        ("sensitivity".to_owned(), sensitivity.rendered),
        ("sql".to_owned(), ddl.sql),
        ("caveats".to_owned(), format!("{:?}", ddl.extra_unknowns)),
    ]);
    record(name, rows);
}

fn port_evidence(
    name: &str,
    proof: &faro_engine::check::FullProofReport,
    rows: &mut BTreeMap<String, String>,
) {
    assert_eq!(proof.bindings.is_some(), name == "faro-self");
    if let Some(report) = &proof.bindings {
        let c = &report.coverage;
        let counts = [
            c.bound_invariants,
            c.total_invariants,
            c.bound_ports,
            c.total_ports,
            c.bound_tests,
            c.design_only_invariants,
        ];
        assert_eq!(report.files, ["rust.yaml"]);
        assert_eq!(counts, [8, 8, 5, 37, 8, 0]);
        rows.insert(
            "bindings".to_owned(),
            format!("{:?} {counts:?}", report.files),
        );
    }
    for (i, query) in proof.smt.queries.iter().enumerate() {
        rows.insert(
            format!("query/{i}"),
            format!(
                "{}\t{}\t{}\t{}",
                query.port_fqn, query.rel_path, query.span.start, query.span.end
            ),
        );
        rows.insert(format!("script/{i}"), query.script.clone());
        rows.insert(format!("answer/{i}"), format!("{:?}", query.result));
    }
}

//! Exercise both views on the same input in each half of a paired suite.
//! Reversed file order and managed loads must reproduce the entire view.
use super::engine::candidate::*;
use std::{fs, io::Write, path::PathBuf};

/// Preserve each ordered subcase (including invalid inline/spread pairs)
/// under its original owner. Managed replays must equal the preceding subcase.
pub fn save(id: &str, scope: &Scope, text: &str, disk: bool) {
    if let Some(dir) = std::env::var_os("M9_VIEWS") {
        let path = PathBuf::from(dir).join(format!("{id}.{scope:?}"));
        let record = format!("{}\t{text}\n", text.len());
        if disk {
            assert!(fs::read_to_string(path).unwrap().ends_with(&record), "{id}");
        } else {
            fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .unwrap()
                .write_all(record.as_bytes())
                .unwrap();
        }
    }
}

/// Exercise projection and invoke the owning suite’s internal checks.
pub fn observe(
    id: &str,
    analysis: &Analysis,
    disk: bool,
    check: impl FnOnce(&Inspection, &Inspection, Option<&Assessment<'_>>),
) -> Validation {
    let get = |scope| {
        analysis
            .inspect(scope, &Selection::All, usize::MAX)
            .unwrap()
    };
    let full = get(&Scope::Full);
    let public = get(&Scope::Public);
    assert_eq!(full.verdict, None);
    assert_eq!(full.proof, "not checked");
    let options = ProofOptions {
        max_states: match id.rsplit('.').next().unwrap() {
            "state-cap" => 1,
            "stopped-after-witness" => 5,
            _ => 10000,
        },
        ..ProofOptions::default()
    };
    let proof = analysis.assess(&Scope::Full, &ClaimRequest::All, options);
    let proof = match full.status {
        Validation::Checked => {
            assert_eq!(public.status, Validation::Checked);
            Some(proof.unwrap())
        }
        Validation::Invalid(Some(_)) => {
            assert!(!full.details.diagnostics.is_empty(), "{id}");
            assert_eq!(public.status, Validation::Invalid(None));
            assert_eq!(proof.err().unwrap().code, "E_INVALID_REQUEST");
            None
        }
        Validation::Invalid(None) => panic!("{id}"),
    };
    assert_eq!(full.synthetic_versions, public.synthetic_versions);
    if disk {
        assert!(!full.synthetic_versions);
    } else if !id.starts_with("T3.") {
        assert!(full.synthetic_versions, "{id}");
    }
    let views = [full, public];
    let reports = views.each_ref().map(|view| {
        assert!(!view.truncated);
        assert!(view.details.claims.iter().all(|c| c.verdict.is_none()));
        let report = proof
            .as_ref()
            .map(|p| p.inspect(&view.scope, &Selection::All, usize::MAX).unwrap());
        if let Some(r) = &report {
            assert_eq!(r.proof, "all");
            assert_eq!(r.synthetic_versions, view.synthetic_versions);
            assert!(r.verdict.is_some() && !r.truncated);
            assert_eq!(r.details.settings, view.details.settings);
            assert_eq!(r.details.dependencies, view.details.dependencies);
            assert_eq!(r.details.activation, view.details.activation);
            assert_eq!(r.details.premises, view.details.premises);
            assert_eq!(r.details.declarations, view.details.declarations);
            assert_eq!(r.details.claims.len(), view.details.claims.len());
        }
        report
    });
    let full = reports[0].as_ref().unwrap_or(&views[0]);
    let public = reports[1].as_ref().unwrap_or(&views[1]);
    assert_eq!(full.verdict, public.verdict);
    assert_eq!(full.presence, public.presence);
    assert_eq!(full.reasons, public.reasons);
    assert!(public.details.expansion.is_none() && public.details.configuration.is_none());
    assert!(public.details.coverage.iter().all(|r| r.search.is_none()));
    assert!(public.details.declarations.iter().all(|r| r.site.is_none()));
    assert!(
        public
            .details
            .diagnostics
            .iter()
            .all(|d| d.primary.is_none() && d.related.is_empty())
    );
    assert!(
        public
            .details
            .settings
            .iter()
            .flat_map(|s| &s.chain)
            .all(|o| o.site.is_none())
    );
    for c in &public.details.claims {
        assert!(c.site.is_none());
        assert!(full.details.claims.iter().any(|f| (
            f.kind, &f.owner, &f.entry, f.verdict, f.trigger
        ) == (
            c.kind, &c.owner, &c.entry, c.verdict, c.trigger
        )));
    }
    check(full, public, proof.as_ref());
    if std::env::var_os("M9_VIEWS").is_some() {
        for (v, r) in views.iter().zip(&reports) {
            save_pair(id, disk, v, r.as_ref());
        }
    }
    full.status
}

fn save_pair(id: &str, disk: bool, view: &Inspection, report: Option<&Inspection>) {
    if disk {
        // Check the source of the pair separately above. Compare
        // everything else, including costs, to the synthetic run.
        let mut v = view.clone();
        let mut r = report.cloned();
        v.synthetic_versions = true;
        if let Some(record) = &mut r {
            record.synthetic_versions = true;
        }
        save(id, &v.scope, &format!("{v:?}\n{r:?}"), true);
    } else {
        save(id, &view.scope, &format!("{view:?}\n{report:?}"), false);
    }
}

//! Check claims against the run log and actual kernel transition causes.
use super::*;
use crate::check::e3::explore::StepProvenance as Cause;
use evidence::{Assessment as Raw, Reason, Trigger, Vacuity};
use std::collections::BTreeSet;

fn reason(r: &Reason, full: bool) -> Limitation {
    let mut row = Limitation {
        category: "",
        dimension: None,
        bounds: None,
    };
    row.category = match r {
        Reason::MissingEvidence(_) => "missing_evidence",
        Reason::Unsupported(_) => "unsupported_semantics",
        Reason::ProofBudget(..) => "proof_budget",
        Reason::Vacuity(_) => "vacuity",
        Reason::NoClaims => "no_claims",
    };
    if full {
        match r {
            Reason::ProofBudget(key, actual, max) => {
                row.dimension = Some(key);
                row.bounds = Some((*actual, *max));
            }
            Reason::Unsupported(key) | Reason::MissingEvidence(key) => row.dimension = Some(key),
            _ => {}
        }
    }
    row
}

fn trace(raw: &Raw<'_>, key: &claims::Claim, w: &evidence::Witness, full: bool) -> Vec<Step> {
    let Some(i) = w.runtime else { return vec![] };
    let run = &raw.runs[key.entry().unwrap()];
    let model = run.admission.as_ref().unwrap();
    let runtime = &run.traces[i];
    assert_eq!(runtime.code, w.code);
    let mut result = vec![];
    for (n, cause) in run.audit.hits[i].provenance.iter().enumerate() {
        let mut ids = vec![];
        let mut attempted = None;
        let kind = match *cause {
            Cause::Deadlock if !full => continue,
            Cause::Deadlock => "deadlock",
            Cause::Source => {
                ids.push(raw.reverse[&model.source.as_ref().unwrap().fqn]);
                "source"
            }
            Cause::Timer { machine_idx } => {
                ids.push(raw.reverse[&model.machines[machine_idx].fqn]);
                "timer"
            }
            Cause::FlowCrash { flow_idx } => {
                ids.push(raw.reverse[&model.flows[flow_idx].fqn]);
                "crash"
            }
            Cause::FlowPort { flow_idx, port_idx }
            | Cause::Counter {
                flow_idx, port_idx, ..
            } => {
                ids.push(raw.reverse[&model.flows[flow_idx].fqn]);
                ids.push(raw.reverse[&model.ports[port_idx].fqn]);
                if let Cause::Counter {
                    machine_idx,
                    counter_idx,
                    attempted: value,
                    ..
                } = *cause
                {
                    let machine = &model.machines[machine_idx];
                    let owner = raw.reverse[&machine.fqn];
                    ids.push(owner);
                    ids.push(
                        &raw.input.graph.source.table.names[owner]
                            [&machine.counters[counter_idx].name],
                    );
                    attempted = full.then_some(value);
                    "counter"
                } else {
                    "port"
                }
            }
        };
        if !full && ids.iter().any(|id| !accessible(raw.input, id)) {
            continue;
        }
        let mut machines = vec![];
        if full && let Some(s) = &runtime.steps[n].snapshot {
            for state in &s.machines {
                machines.push(MachineState {
                    machine: raw.reverse[&state.fqn].into(),
                    state: state.state.clone(),
                    counters: state.counters.clone(),
                });
            }
        }
        result.push(Step {
            kind,
            owners: ids.into_iter().map(Identity::from).collect(),
            attempted,
            machines,
        });
    }
    result
}

pub(super) fn claims_match(raw: &Raw<'_>, v: &Inspection) -> bool {
    let full = v.scope == Scope::Full;
    let visible = |id: &DeclId| full || accessible(raw.input, id);
    let mut rows = v.details.claims.iter();
    for key in &raw.inventory.requested {
        if !visible(key.operation()) || key.entry().is_some_and(|id| !visible(id)) {
            continue;
        }
        let Some(row) = rows.next() else {
            return false;
        };
        let o = &raw.outcomes[key];
        let trigger = match o.trigger {
            Trigger::Reached => "reached",
            Trigger::Skipped => "not checked",
            Trigger::Unreachable => "unreachable",
            Trigger::Undetermined => "undetermined",
        };
        let vacuity = raw.vacuity.get(key).map(|probe| match probe {
            Vacuity::Killed(_) => "killed",
            Vacuity::NoMutants => "no mutants",
            Vacuity::Survived => "survived",
            Vacuity::Unavailable => "unavailable",
        });
        let reasons = o
            .reasons
            .iter()
            .map(|r| reason(r, full))
            .collect::<BTreeSet<_>>();
        if row.trigger != trigger || row.vacuity != vacuity || !row.reasons.iter().eq(&reasons) {
            return false;
        }
        let mark = raw.input.graph.source.table.mark(key.operation());
        let at = o
            .contract
            .as_ref()
            .map(|contract| &contract.site)
            .or(mark.as_ref());
        match (at.filter(|_| full), &row.site) {
            (Some(source), Some(s)) if site(s, &source.location) => {}
            (None, None) => {}
            _ => return false,
        }
        let mut seen = vec![];
        for source in &o.witnesses {
            let steps = trace(raw, key, source, full);
            if !full && seen.contains(&(source.code, steps.clone())) {
                continue;
            }
            let Some(w) = row.witnesses.get(seen.len()) else {
                return false;
            };
            if w.code != source.code || w.trace != steps || w.restricted == full {
                return false;
            }
            if !full && (w.primary.is_some() || !w.related.is_empty()) {
                return false;
            }
            seen.push((source.code, steps));
        }
        if row.witnesses.len() != seen.len() {
            return false;
        }
    }
    for (kind, ids) in [
        ("unenforced", &raw.inventory.unenforced),
        ("conformance", &raw.inventory.conformance),
    ] {
        // A public viewer cannot infer the absence of private enforcers.
        if !full && kind == "unenforced" {
            continue;
        }
        for id in ids.iter().filter(|id| visible(id)) {
            let Some(c) = rows.next() else { return false };
            if c.owner != id.into()
                || c.kind != kind
                || c.verdict.is_some()
                || c.trigger != "not checked"
                || !c.witnesses.is_empty()
                || !c.reasons.is_empty()
            {
                return false;
            }
        }
    }
    rows.next().is_none()
}
pub(super) fn summary(proof: &Assessment<'_>, v: &Inspection) {
    let raw = &proof.raw;
    let categories = raw
        .warnings
        .iter()
        .map(|w| reason(&w.reason, false).category)
        .filter(|c| *c != "vacuity")
        .collect::<BTreeSet<_>>();
    assert!(v.reasons.iter().eq(&categories));
    assert_eq!(v.presence.unknowns, !categories.is_empty());
    assert_eq!(
        v.presence.violations,
        raw.status == evidence::Status::Violated
    );
    if v.scope == Scope::Full {
        let config = v.details.configuration.as_ref().unwrap();
        assert_eq!(config.effective, raw.effective);
        assert_eq!(config.solver, proof.solver);
        assert_eq!(
            (config.kernel, config.solver_version.as_deref()),
            proof.inputs.versions()
        );
        assert_eq!(config.inputs_complete, proof.inputs.complete());
        let issues = &v.details.diagnostics[raw.input.facts.warnings.len()..];
        for (d, w) in issues.iter().zip(&raw.warnings) {
            assert_eq!(d.code, w.code);
            let span = |s: &Site| (s.path.as_str().to_owned(), s.start, s.end);
            assert_eq!(
                d.primary.as_ref().map(span),
                w.site.as_ref().map(|(p, a, b)| (p.to_string(), *a, *b))
            );
            assert!(
                d.related
                    .iter()
                    .map(span)
                    .eq(w.related.iter().map(|(p, a, b)| (p.to_string(), *a, *b)))
            );
        }
    }
}

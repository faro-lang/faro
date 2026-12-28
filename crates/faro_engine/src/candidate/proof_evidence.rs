//! Real checked-model controls paired with the public validity suite.
use crate as engine;
const REPORT: &str = "M9_PRIVATE_RECORDS";
include!("../../tests/support/proof/cases.rs");
use super::{
    claims::{Claim, Guarantee},
    evidence::{Assessment, Reason, Status, Trigger, assess},
};
use crate::check::{
    e3::{
        ProofOptions,
        explore::{ActorPc, ExitKind, StepProvenance},
    },
    smt_solver::NullSolver,
};

fn inspect(c: &Case, input: Snapshot) {
    let a = super::analyze(input);
    super::view_tests::observe(c.id, &a);
    let model = a.result.unwrap_or_else(|d| {
        let d = d.language();
        panic!(
            "{} {:?}",
            c.id,
            d.issues
                .iter()
                .map(|i| (i.code, i.primary.span))
                .collect::<Vec<_>>()
        )
    });
    let assessment = assess(&model, None, options(c.label), &mut NullSolver);
    compare(c, &assessment);
    if c.label.starts_with("missing-") {
        let mut damaged = assessment;
        let run = damaged.runs.values_mut().next().unwrap();
        let m = run.admission.as_ref().unwrap();
        let s = m.source.as_ref().unwrap();
        let root = *run
            .audit
            .roots
            .iter()
            .find(|i| {
                (run.audit.nodes[i].machines[s.slot_machine_idx][0] == s.ready_state)
                    == c.label.contains("queued")
            })
            .unwrap();
        run.audit.roots.remove(&root);
        run.audit.nodes.remove(&root);
        assert_eq!(damaged.status, Status::Violated);
        assert!(!matches_case(c, &damaged));
    }
}
fn options(label: &str) -> ProofOptions {
    ProofOptions {
        max_states: match label {
            "state-cap" => 1,
            "stopped-after-witness" => 5,
            _ => 10000,
        },
        ..ProofOptions::default()
    }
}
use super::evidence::{Outcome, Run};
use crate::check::{
    e2_interval::checked::{Method, Path},
    e3::{
        explore::audit::Visit,
        model::{CmpOp, SigmaPred},
    },
};
use std::collections::BTreeSet;

fn invariant<'a>(a: &'a Assessment<'_>) -> &'a Outcome {
    a.outcomes
        .iter()
        .find(|(c, _)| matches!(c, Claim::Invariant(..)))
        .unwrap()
        .1
}
fn code(a: &Assessment<'_>, expected: &str) -> bool {
    a.outcomes
        .values()
        .flat_map(|o| &o.witnesses)
        .any(|w| w.code == expected)
}
fn only<'a>(a: &'a Assessment<'_>) -> &'a Run {
    assert_eq!(a.runs.len(), 1);
    a.runs.values().next().unwrap()
}
fn chain(run: &Run, mut index: usize) -> Vec<&Visit> {
    let mut path = vec![];
    while path.len() <= run.audit.nodes.len() {
        let node = &run.audit.nodes[&index];
        path.push(node);
        let Some((parent, ..)) = &node.parent else {
            break;
        };
        index = *parent;
    }
    path.reverse();
    path
}
fn reached(o: &Outcome) -> bool {
    o.trigger == Trigger::Reached && o.reasons.is_empty()
}
fn complete_inventory(a: &Assessment<'_>) -> bool {
    if !a.not_checked.is_empty() || !a.vacuity.is_empty() {
        return false;
    }
    for entry in a.input.facts.actors.keys() {
        if !a.outcomes.contains_key(&Claim::Safety(entry.clone()))
            || !a.outcomes.contains_key(&Claim::Escalation(entry.clone()))
            || !a.runs.contains_key(entry)
        {
            return false;
        }
        if a.input.enforced(entry).iter().any(|id| {
            !a.outcomes
                .contains_key(&Claim::Invariant(entry.clone(), id.clone()))
        }) {
            return false;
        }
    }
    if a.warnings.iter().any(|w| {
        w.claim.as_ref().is_some_and(|c| {
            a.outcomes
                .get(c)
                .is_none_or(|o| !o.reasons.contains(&w.reason))
        })
    }) {
        return false;
    }
    true
}
fn consistent(a: &Assessment<'_>) -> bool {
    if !complete_inventory(a) {
        return false;
    }
    let mut unknown = false;
    let mut violated = false;
    for (claim, o) in &a.outcomes {
        unknown |= !o.reasons.is_empty();
        violated |= !o.witnesses.is_empty();
        if o.status
            != (if !o.witnesses.is_empty() {
                Status::Violated
            } else if !o.reasons.is_empty() {
                Status::Unknown
            } else {
                Status::Proved
            })
        {
            return false;
        }
        if o.reasons.iter().any(|r| {
            !a.warnings.iter().any(|w| {
                w.claim.as_ref() == Some(claim)
                    && w.reason == *r
                    && w.code == "W_UNKNOWN_VERDICT"
                    && w.site.is_some()
            })
        }) {
            return false;
        }
        if let Some(entry) = claim.entry() {
            let run = &a.runs[entry];
            if run.admission.is_ok()
                && o.trigger == Trigger::Reached
                && !run.audit.nodes.values().any(|v| v.visited)
            {
                return false;
            }
            for witness in &o.witnesses {
                let Some(i) = witness.runtime else {
                    return false;
                };
                let Some(trace) = run.traces.get(i) else {
                    return false;
                };
                let Some(hit) = run.audit.hits.get(i) else {
                    return false;
                };
                if trace.code != witness.code
                    || witness.related.is_empty()
                    || trace.truncated
                    || trace.dropped_prefix_steps != 0
                    || trace.steps.len() != hit.provenance.len()
                    || !run.audit.nodes.get(&hit.node).is_some_and(|n| {
                        (n.visited || hit.predecessor.is_some_and(|p| run.audit.nodes[&p].visited))
                            && run.audit.roots.contains(&n.root)
                    })
                {
                    return false;
                }
                if hit.invariant
                    != match claim {
                        Claim::Invariant(_, id) => Some(id.kernel_key()),
                        _ => None,
                    }
                {
                    return false;
                }
            }
        }
    }
    let expected = if violated {
        Status::Violated
    } else if unknown || a.outcomes.is_empty() {
        Status::Unknown
    } else {
        Status::Proved
    };
    a.status == expected
        && a.inventory.requested == a.outcomes.keys().chain(&a.not_checked).cloned().collect()
        && a.runs.values().all(|r| {
            r.traces.len() == r.audit.hits.len()
                && r.audit.roots
                    == r.audit
                        .nodes
                        .iter()
                        .filter_map(|(&k, v)| v.parent.is_none().then_some(k))
                        .collect()
        })
}
include!("../../tests/support/proof/dispatch.rs");
fn contract_result<'a>(a: &'a Assessment<'_>) -> Option<&'a Outcome> {
    a.outcomes
        .iter()
        .find(|(k, _)| matches!(k, Claim::Call(_) | Claim::Realizability(_)))
        .map(|(_, o)| o)
}
fn feasibility_ok(c: &Case, a: &Assessment<'_>) -> bool {
    let Some(o) = contract_result(a) else {
        return false;
    };
    let Some(contract) = &o.contract else {
        return false;
    };
    if contract.signature.name() != "take" || contract.constraints.is_empty() {
        return false;
    }
    match c.label {
        "impossible2" => {
            matches!(&contract.method,Method::Contradiction{declared,refined} if declared.int_range.is_some_and(|iv|iv.lo==Some(0)&&iv.hi==Some(1))&&refined.int_range.is_some_and(crate::check::interval::Interval::is_empty))
                && o.status == Status::Violated
                && o.witnesses.len() == 1
                && o.witnesses[0].code == "E_CONTRACT_MISMATCH"
                && o.witnesses[0].primary == contract.site
                && o.witnesses[0].related == contract.constraints
        }
        "inconclusive-realizability" => {
            matches!(contract.method, Method::Unsupported)
                && o.status == Status::Unknown
                && o.trigger == Trigger::Undetermined
                && o.reasons == BTreeSet::from([Reason::MissingEvidence("feasibility")])
                && o.witnesses.is_empty()
        }
        "solver-missing" => {
            matches!(&contract.method,Method::Query{backend:"none",script,response:crate::check::smt_solver::SmtResult::Unknown(s)} if !script.is_empty()&&s=="no_solver")
                && o.status == Status::Unknown
                && o.reasons.contains(&Reason::MissingEvidence("solver"))
        }
        label => {
            let Method::Call {
                path,
                arguments,
                predicates,
                ..
            } = &contract.method
            else {
                return false;
            };
            if arguments.len() != contract.arguments.len() || arguments.is_empty() {
                return false;
            }
            let bounds = |i: usize, low, high| {
                arguments[i]
                    .0
                    .int_range
                    .is_some_and(|iv| iv.lo == Some(low) && iv.hi == Some(high))
            };
            match label {
                "reachable0" => {
                    *path == Path::Admitted
                        && bounds(0, 0, 0)
                        && arguments[0]
                            .1
                            .int_range
                            .is_some_and(|iv| iv.lo == Some(1) && iv.hi == Some(10))
                        && o.status == Status::Violated
                        && o.witnesses.len() == 1
                        && o.witnesses[0].code == "E_REQUIRES_VIOLATED"
                        && o.witnesses[0].primary == contract.arguments[0]
                        && o.witnesses[0].related == contract.constraints
                }
                "unreachable" => {
                    *path == Path::Unreachable
                        && o.trigger == Trigger::Unreachable
                        && o.witnesses.is_empty()
                        && !contract.guards.is_empty()
                        && bounds(0, 0, 0)
                }
                _ => {
                    let facts = match label {
                        "interval0-10" => {
                            bounds(0, 0, 10)
                                && arguments[0]
                                    .1
                                    .int_range
                                    .is_some_and(|iv| iv.lo == Some(1) && iv.hi == Some(10))
                        }
                        "overlap" | "equality" => {
                            bounds(0, 0, 8)
                                && bounds(1, 3, 10)
                                && matches!(predicates.as_slice(), [(_, None)])
                        }
                        "bool" => {
                            arguments[0].0.is_bool
                                && arguments[0].0.bool_const.is_none()
                                && matches!(predicates.as_slice(), [(_, None)])
                        }
                        _ => false,
                    };
                    facts
                        && *path == Path::Unsettled
                        && o.witnesses.is_empty()
                        && o.status == Status::Unknown
                        && o.reasons.contains(&Reason::MissingEvidence("feasibility"))
                }
            }
        }
    }
}
fn counter_ok(a: &Assessment<'_>, twice: bool) -> bool {
    let result = invariant(a);
    let Some((_, run)) = a.runs.iter().find(|(id, _)| id.name() == "count") else {
        return false;
    };
    let Ok(m) = &run.admission else { return false };
    let Some(inv) = m.invariants.first() else {
        return false;
    };
    let SigmaPred::CounterInRange {
        machine_idx,
        counter_idx,
        lo: 0,
        hi: 1,
    } = inv.pred
    else {
        return false;
    };
    let peak = run
        .audit
        .nodes
        .values()
        .filter(|v| v.visited)
        .map(|v| v.counters[machine_idx][0][counter_idx])
        .max();
    if peak != Some(if twice { 2 } else { 1 })
        || !run.audit.triggers.contains(&inv.fqn)
        || result.trigger != Trigger::Reached
    {
        return false;
    }
    if !twice {
        return result.status == Status::Proved && !run.audit.capped && !run.audit.stopped;
    }
    let Some(witness) = result.witnesses.first() else {
        return false;
    };
    let Some(i) = witness.runtime else {
        return false;
    };
    let path = chain(run, run.audit.hits[i].node);
    result.status == Status::Violated
        && witness.code == "E_INVARIANT_VIOLATED"
        && path.len() == 3
        && path
            .iter()
            .enumerate()
            .all(|(n, v)| usize::try_from(v.counters[machine_idx][0][counter_idx]) == Ok(n))
        && run.traces[i]
            .steps
            .iter()
            .map(|s| s.step.as_str())
            .eq(["first", "second"])
}
fn escalation_ok(c: &Case, a: &Assessment<'_>) -> bool {
    let Some((_, result)) = a
        .outcomes
        .iter()
        .find(|(k, _)| matches!(k, Claim::Escalation(_)))
    else {
        return false;
    };
    let capped = c.group == "cap" || c.label.ends_with('3');
    let expected = !c.label.starts_with("ordinary") && !c.label.starts_with("no-transform");
    if capped != budget_ok(a, "max_actors", 3)
        || only(a)
            .traces
            .iter()
            .any(|t| t.code == "E_DETERMINISTIC_ESCALATION")
    {
        return false;
    }
    if !expected {
        return result.status == Status::Proved
            && result.witnesses.is_empty()
            && a.status
                == if capped {
                    Status::Unknown
                } else {
                    Status::Proved
                };
    }
    let [witness] = result.witnesses.as_slice() else {
        return false;
    };
    let text = &c.files[0].text;
    let at = |mark: &super::identity::Mark| {
        let s = mark.location.span;
        text.get(s.start..s.end).unwrap_or_default()
    };
    let [tag, source, destination, marker, transform] = witness.related.as_slice() else {
        return false;
    };
    a.status == Status::Violated
        && witness.code == "E_DETERMINISTIC_ESCALATION"
        && witness.runtime.is_none()
        && at(&witness.primary).contains("goto recover")
        && tag.location.span.start == text.rfind("'Bad'").unwrap()
        && source.location.span.start == text.find("'Bad'").unwrap()
        && at(tag) == "'Bad'"
        && at(source).contains("'Bad'")
        && at(destination).contains("recover")
        && at(marker).contains("compensation")
        && at(transform) == "transforms"
}
fn budget_ok(a: &Assessment<'_>, dimension: &'static str, request: i128) -> bool {
    let Some((_, o)) = a
        .outcomes
        .iter()
        .find(|(k, _)| matches!(k, Claim::Safety(_)))
    else {
        return false;
    };
    o.status == Status::Unknown
        && o.trigger == Trigger::Undetermined
        && o.reasons == BTreeSet::from([Reason::ProofBudget(dimension, request, 2)])
        && only(a).audit.nodes.is_empty()
}

fn waits_ok(a: &Assessment<'_>) -> bool {
    use crate::check::e3::explore::BlockedBy;
    let r = only(a);
    if a.status != Status::Proved
        || r.audit.capped
        || r.audit.stopped
        || r.admission
            .as_ref()
            .ok()
            .is_none_or(|m| m.crash_between_steps)
    {
        return false;
    }
    let held = |v: &Visit, depth| {
        v.locks == [Some((0, 0, depth))] && v.waits.get(&1) == Some(&BlockedBy::ExplicitLock(0))
    };
    r.audit.nodes.keys().any(|&i|{
        let path=chain(r,i);
        matches!(path.as_slice(),[_,outer,nested,release,still,free,peer] if held(outer,1)&&held(nested,2)&&held(release,1)&&held(still,1)&&free.locks==[None]&&free.waits.is_empty()&&peer.locks==[Some((1,0,1))])
    }) && r.audit.nodes.values().any(|n|n.quiescent && n.locks==[None]&&n.actors.iter().all(|(_,pc,..)|*pc==ActorPc::Done(ExitKind::Ok)))
}
fn reciprocal(a: &Assessment<'_>) -> bool {
    use crate::check::e3::explore::BlockedBy;
    a.status==Status::Violated && a.runs.len()==2 && a.runs.iter().all(|(entry,r)|{
        let Some(i)=r.traces.iter().position(|t|t.code=="E_DEADLOCK")else{return false};
        let n=&r.audit.nodes[&r.audit.hits[i].node];
        r.explored==r.available && r.omitted.is_empty() && r.selected.contains(entry) && r.selected.len()==2 &&
        n.waits.len()==2 && n.waits.iter().all(|(actor,lock)|matches!(lock,BlockedBy::RowLock(slot) if n.rows[*slot].is_some_and(|owner|usize::from(owner)!=*actor)))
    })
}
fn slots_ok(c: &Case, a: &Assessment<'_>) -> bool {
    let r = only(a);
    let Ok(m) = &r.admission else { return false };
    let generated = !matches!(c.label, "authored-only" | "terminal");
    let authored = c.label != "generated-only";
    let size = usize::from(generated) + usize::from(authored);
    if m.obligations.len() != size || m.invariants.len() != size || r.audit.triggers.len() != size {
        return false;
    }
    let mut keys = BTreeSet::new();
    for inv in &m.invariants {
        let SigmaPred::Not(inner) = &inv.pred else {
            return false;
        };
        let SigmaPred::ObligationActive {
            obligation_idx,
            any_actor: false,
        } = **inner
        else {
            return false;
        };
        let obl = &m.obligations[obligation_idx];
        let id = a.reverse[&obl.fqn];
        let from_generator = inv.name == "NoSilentDrop";
        if !keys.insert(&obl.fqn)
            || obl.partition_scope != (from_generator || c.label == "async")
            || obl.name != "Pending"
            || from_generator != (id.namespace == ["App"])
            || (!from_generator && id.namespace != ["App", "Topic"])
        {
            return false;
        }
        if !r
            .audit
            .hits
            .iter()
            .any(|h| h.obligation == Some(obligation_idx))
            || !r.audit.hits.iter().any(|h| {
                h.invariant.as_ref() == Some(&inv.fqn) && {
                    let node = &r.audit.nodes[&h.node];
                    let actor = node
                        .snapshot
                        .actor_obligations
                        .values()
                        .flatten()
                        .any(|k| k == &obl.fqn);
                    let partition = node.snapshot.partition_obligations.contains(&obl.fqn);
                    actor != obl.partition_scope
                        && partition == obl.partition_scope
                        && if partition {
                            node.quiescent
                        } else {
                            h.predecessor.is_some() && matches!(node.actors[0].1, ActorPc::Done(_))
                        }
                }
            })
        {
            return false;
        }
        let (open, close) = if from_generator {
            ("consume", "ack")
        } else {
            ("open", "close")
        };
        if !m
            .ports
            .iter()
            .any(|p| p.name == open && p.creates_on_ok == [obligation_idx])
            || !m.ports.iter().any(|p| {
                p.name == close
                    && if from_generator {
                        p.discharges_if_active_on_ok == [obligation_idx]
                    } else {
                        p.discharges_on_ok == [obligation_idx]
                    }
            })
        {
            return false;
        }
    }
    balanced(r, c.label, size)
}

fn balanced(r: &Run, label: &str, size: usize) -> bool {
    let complete = r.audit.nodes.iter().any(|(&i, n)| {
        if !n.quiescent || !matches!(n.actors.as_slice(), [(_, ActorPc::Done(ExitKind::Ok), ..)]) {
            return false;
        }
        let path = chain(r, i);
        let counts = path
            .iter()
            .map(|v| {
                v.snapshot.partition_obligations.len()
                    + v.snapshot
                        .actor_obligations
                        .values()
                        .map(Vec::len)
                        .sum::<usize>()
            })
            .collect::<Vec<_>>();
        let expected: &[usize] = match label {
            "authored-only" | "generated-only" => &[0, 1, 0],
            "terminal" => &[0, 0, 1, 1, 0],
            _ => &[0, 1, 2, 1, 0],
        };
        counts == expected
            && (size != 2
                || path[1].snapshot.partition_obligations != path[3].snapshot.partition_obligations)
    });
    complete
        && r.traces
            .iter()
            .filter(|t| t.code == "E_OBLIGATION_LEAK")
            .count()
            == size
}
fn attempts_ok(c: &Case, a: &Assessment<'_>) -> bool {
    let run = only(a);
    let Ok(model) = &run.admission else {
        return false;
    };
    let program = &model.flows[0];
    if c.label == "third-failure-catch" {
        return program.steps[0].max_attempts == 3
            && program.steps[0].retry_env.contains("'Busy'")
            && run.audit.nodes.keys().any(|&i| {
                let path = chain(run, i);
                path.iter().map(|v| (&v.actors[0].1, v.actors[0].2)).eq([
                    (&ActorPc::Step(0), 1),
                    (&ActorPc::Step(0), 2),
                    (&ActorPc::Step(0), 3),
                    (&ActorPc::Step(1), 1),
                ])
            });
    }
    let Some(source_def) = model.source.as_ref() else {
        return false;
    };
    let slot = source_def.slot_machine_idx;
    let machine = &model.machines[slot];
    let five = c.label == "nack3-of5-requeued";
    let mut requeue = false;
    let mut exhausted = false;
    for (&i, n) in &run.audit.nodes {
        if n.counters[slot][0][0] != 3
            || !matches!(&n.parent,Some((_,StepProvenance::FlowPort{port_idx,..},step)) if model.ports[*port_idx].name=="nack"&&step.step=="e")
        {
            continue;
        }
        let path = chain(run, i);
        if !path
            .iter()
            .map(|v| v.counters[slot][0][0])
            .eq([0, 1, 1, 2, 2, 3, 3])
        {
            return false;
        }
        requeue |= n.machines[slot][0] == source_def.ready_state
            && n.actors[0].1 == ActorPc::Done(ExitKind::Ok);
        exhausted |=
            n.machines[slot][0] == source_def.active_state && n.actors[0].1 == ActorPc::Step(5);
    }
    machine.counters[0].hi == if five { 5 } else { 3 } && requeue == five && exhausted != five
}
fn matches_case(c: &Case, a: &Assessment<'_>) -> bool {
    if !consistent(a)
        || a.effective.max_trace_steps != usize::MAX
        || !a.effective.exhaustive_reachability
        || a.requested != options(c.label)
    {
        return false;
    }
    match c.group {
        "feasibility" => return feasibility_ok(c, a),
        "independent" => {
            return feasibility_ok(c, a) && counter_ok(a, true) && a.status == Status::Violated;
        }
        "attempts" => return attempts_ok(c, a),
        "slots" => return slots_ok(c, a),
        "structural" | "escalation" | "cap" | "cleanup" => return escalation_ok(c, a),
        "messages" | "dispatch" => return message_ok(a, !c.label.ends_with("no-source")),
        _ if c.group.starts_with("actors-") || c.group.starts_with("instances-") => {
            let dim = if c.group.starts_with("actors-") {
                "max_actors"
            } else {
                "instances"
            };
            return budget_ok(a, dim, if c.label == "3" { 3 } else { i128::MAX })
                && a.status == Status::Unknown;
        }
        _ => {}
    }
    match c.label {
        "dispatch" | "dispatch-leak" | "dispatch-violated" => message_ok(a, true),
        "no-source-unknown" => message_ok(a, false),
        "unsupported-plus-proved" => {
            let Some(owner) = a.input.lowered.products.keys().next() else {
                return false;
            };
            counter_ok(a, false)
                && a.status == Status::Unknown
                && a.warnings.len() == 2
                && [Guarantee::Delivery, Guarantee::Fifo].iter().all(|&g| {
                    a.outcomes
                        .get(&Claim::Requirement(owner.clone(), g))
                        .is_some_and(|o| {
                            o.status == Status::Unknown
                                && o.trigger == Trigger::Undetermined
                                && o.reasons
                                    == BTreeSet::from([Reason::Unsupported("declared_requirement")])
                        })
                })
        }
        "counter-once" => counter_ok(a, false) && a.status == Status::Proved,
        "counter-twice" => counter_ok(a, true) && a.status == Status::Violated,
        "stopped-after-witness" => {
            counter_ok(a, true)
                && a.status == Status::Violated
                && only(a).audit.capped
                && a.warnings.len() == 2
                && a.outcomes
                    .iter()
                    .any(|(k, o)| matches!(k, Claim::Safety(_)) && o.status == Status::Unknown)
        }
        "reentrant-release"
        | "distinct-owner-wait"
        | "reentrant-depth"
        | "peer-waits-until-final-release" => waits_ok(a),
        "nonreentrant" => code(a, "E_SELF_DEADLOCK") && a.status == Status::Violated,
        "reciprocal-wait" => reciprocal(a),
        "solver-missing" => feasibility_ok(c, a) && a.status == Status::Unknown,
        "state-cap" => {
            only(a).audit.capped
                && a.status == Status::Unknown
                && invariant(a)
                    .reasons
                    .contains(&Reason::ProofBudget("states", 2, 1))
        }
        "no-trigger" => {
            invariant(a).trigger == Trigger::Unreachable
                && invariant(a)
                    .reasons
                    .contains(&Reason::MissingEvidence("trigger"))
                && a.status == Status::Unknown
        }
        "empty" => {
            a.status == Status::Unknown
                && a.outcomes.is_empty()
                && a.warnings
                    .iter()
                    .any(|w| w.reason == Reason::NoClaims && w.claim.is_none())
        }
        _ => false,
    }
}

fn compare(c: &Case, a: &Assessment<'_>) {
    assert!(
        matches_case(c, a),
        "{} {:?} {:?}",
        c.id,
        a.status,
        a.warnings
    );
}

fn fault(group: &'static str, label: &'static str, mut break_it: impl FnMut(&mut Assessment<'_>)) {
    let c = Case {
        id: "mutation",
        group,
        label,
        want: "",
        files: fixture(group, label),
    };
    let model = super::analyze(Snapshot::synthetic(&c.files).unwrap())
        .result
        .unwrap();
    let mut a = assess(&model, None, options(label), &mut NullSolver);
    assert!(matches_case(&c, &a));
    let before = a.status;
    break_it(&mut a);
    assert_eq!(before, a.status);
    assert!(!matches_case(&c, &a), "{group} {label}");
}

#[test]
fn comparator_faults() {
    corrections::mutations();
    fault("dispatch", "observe", |a| {
        a.runs.values_mut().next().unwrap().traces[0].truncated = true;
    });
    fault("dispatch", "observe", |a| {
        let run = a.runs.values_mut().next().unwrap();
        run.traces[0].steps.clear();
        run.audit.hits[0].provenance.clear();
    });
    fault("dispatch", "invariant-and-leak", |a| {
        a.outcomes
            .iter_mut()
            .find(|(k, _)| matches!(k, Claim::Safety(_)))
            .unwrap()
            .1
            .witnesses
            .clear();
    });
    fault("messages", "delivery-dispatched", |a| a.warnings.clear());
    fault("execution", "counter-once", |a| {
        a.outcomes
            .iter_mut()
            .find(|(k, _)| matches!(k, Claim::Invariant(..)))
            .unwrap()
            .1
            .trigger = Trigger::Skipped;
    });
    fault("actors-direct", "max", |a| {
        let wrong = Reason::ProofBudget("max_actors", 3, 2);
        a.outcomes
            .iter_mut()
            .find(|(k, _)| matches!(k, Claim::Safety(_)))
            .unwrap()
            .1
            .reasons = BTreeSet::from([wrong.clone()]);
        let mut w = a.warnings.pop_first().unwrap();
        w.reason = wrong;
        a.warnings.insert(w);
    });
    fault("slots", "forward", |a| {
        let m = a
            .runs
            .values_mut()
            .next()
            .unwrap()
            .admission
            .as_mut()
            .unwrap();
        m.obligations.swap(0, 1);
    });
    fault("escalation", "actors3", |a| {
        let w = &mut a
            .outcomes
            .values_mut()
            .find(|o| !o.witnesses.is_empty())
            .unwrap()
            .witnesses[0];
        w.related.swap(0, 4);
    });
    fault("feasibility", "reachable0", |a| {
        let w = &mut a
            .outcomes
            .values_mut()
            .find(|o| !o.witnesses.is_empty())
            .unwrap()
            .witnesses[0];
        w.code = "E_CONTRACT_MISMATCH";
    });
    fault("attempts", "third-failure-catch", |a| {
        a.runs
            .values_mut()
            .next()
            .unwrap()
            .admission
            .as_mut()
            .unwrap()
            .flows[0]
            .steps[0]
            .max_attempts = 2;
    });
    fault("aggregate", "reentrant-depth", |a| {
        for n in a.runs.values_mut().next().unwrap().audit.nodes.values_mut() {
            n.waits.clear();
        }
    });
}

#[test]
fn focused_scope() {
    corrections::scope();
    corrections::predicates();
    corrections::provenance();
    let files = example(true);
    let m = super::analyze(Snapshot::synthetic(&files).unwrap())
        .result
        .unwrap();
    let inv = super::claims::inventory(&m);
    let selected = inv
        .requested
        .iter()
        .filter(|k| matches!(k, Claim::Requirement(..)))
        .cloned()
        .collect();
    let a = assess(
        &m,
        Some(&selected),
        ProofOptions::default(),
        &mut NullSolver,
    );
    assert_eq!(a.status, Status::Unknown);
    assert!(a.runs.is_empty());
    assert!(
        a.not_checked
            .iter()
            .all(|c| a.trigger(c) == Some(Trigger::Skipped))
    );
    assert_eq!(a.outcomes.len(), 2);
    broker_lift(&files, &m);

    let mut files = bounds("instances-direct", "3");
    files.push(source(&format!("namespace Other\n{}", counter(false))));
    let m = super::analyze(Snapshot::synthetic(&files).unwrap())
        .result
        .unwrap();
    let a = assess(&m, None, ProofOptions::default(), &mut NullSolver);
    assert_eq!(a.status, Status::Unknown);
    assert!(counter_ok(&a, false));
    assert!(
        a.warnings
            .iter()
            .any(|w| w.reason == Reason::ProofBudget("instances", 3, 2))
    );
}

#[test]
fn solver_evidence() {
    use crate::check::smt_solver::{SmtResult, Z3SubprocessSolver};
    corrections::bounds();
    verify_call_provenance();
    let files = local(&feasibility_fixture("solver-missing"));
    let m = super::analyze(Snapshot::synthetic(&files).unwrap())
        .result
        .unwrap();
    let a = assess(
        &m,
        None,
        ProofOptions::default(),
        &mut Z3SubprocessSolver::try_spawn(),
    );
    let o = a.outcomes.values().next().unwrap();
    let Method::Query { response, .. } = &o.contract.as_ref().unwrap().method else {
        panic!("missing query")
    };
    match response {
        SmtResult::Unsat { .. } => assert_eq!(o.status, Status::Proved),
        SmtResult::Unknown(_) => assert_eq!(o.status, Status::Unknown),
        SmtResult::Sat => panic!("identity is realizable"),
    }
}

fn verify_call_provenance() {
    fn excerpt(mark: &super::identity::Mark) -> &str {
        let at = &mark.location;
        &at.revision.files[at.path.as_ref()].text[at.span.start..at.span.end]
    }
    for (signature, actuals, expected, condition) in [
        ("(a:Int(0..10),b:Int(1..10))", "0,0", "0", "b:Int(1..10)"),
        (
            "(a:Int(1..10),b:Int(0..10))",
            "b:0,a:0",
            "a:0",
            "a:Int(1..10)",
        ),
        (
            "(a:Int,b:Int) {requires: input.a >= 0 && input.b > 0}",
            "0,0",
            "0",
            "input.a >= 0 && input.b > 0",
        ),
        (
            "(a:Int,b:Int) {requires: input.a < input.b}",
            "b:2,a:3",
            "a:3",
            "input.a < input.b",
        ),
        (
            "(a:Int,b:Int) {requires: input.a > 0}",
            "b:0,a:0",
            "a:0",
            "input.a > 0",
        ),
    ] {
        let files = local(&format!(
            "component svc {{port start() port take{signature}}} flow f for svc.start {{steps {{s:svc.take({actuals})}}}}"
        ));
        let m = super::analyze(Snapshot::synthetic(&files).unwrap())
            .result
            .unwrap();
        let a = assess(&m, None, ProofOptions::default(), &mut NullSolver);
        let outcome = &a.outcomes[&Claim::Call(m.lowered.calls[0].step.clone())];
        let contract = outcome.contract.as_ref().unwrap();
        assert_eq!(outcome.status, Status::Violated);
        assert_eq!(outcome.trigger, Trigger::Reached);
        let witness = &outcome.witnesses[0];
        assert_eq!(witness.primary, contract.arguments[1]);
        assert_eq!(excerpt(&witness.primary), expected);
        assert_eq!(excerpt(&witness.related[0]), condition);
        assert_eq!(
            witness.related.contains(&contract.arguments[0]),
            condition == "input.a < input.b"
        );
    }

    for (hi, status) in [(1, Status::Proved), (2, Status::Unknown)] {
        let files = local(&format!(
            "component svc {{port start(x:Int(0..{hi})) port take(a:Int,b:Int(0..1))}} flow f for svc.start {{steps {{s:svc.take(0,input.x)}}}}"
        ));
        let m = super::analyze(Snapshot::synthetic(&files).unwrap())
            .result
            .unwrap();
        let a = assess(&m, None, ProofOptions::default(), &mut NullSolver);
        let claim = Claim::Call(m.lowered.calls[0].step.clone());
        let outcome = &a.outcomes[&claim];
        assert_eq!(outcome.status, status);
        assert_eq!(outcome.trigger, Trigger::Undetermined);
        assert!(outcome.witnesses.is_empty());
        if status == Status::Unknown {
            let warning = a
                .warnings
                .iter()
                .find(|w| w.claim.as_ref() == Some(&claim))
                .unwrap();
            let at = &outcome.contract.as_ref().unwrap().arguments[1].location;
            assert_eq!(
                warning.site,
                Some((at.path.clone(), at.span.start, at.span.end))
            );
        }
    }
}

mod corrections;

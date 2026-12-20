//! Rejections observed before the first invalid incoming edge can enter search.
use super::*;
use crate::check::e3::{
    explore::{BlockedBy, event_checks},
    model::operational::Channel,
};
use operational::events::{Cause, Edge};
fn route(report: &Report, m: &FlowModel, e: &Edge) -> Vec<String> {
    let mut path = vec![];
    let mut node = e.parent;
    while let Some(incoming) = report
        .events
        .edges
        .iter()
        .find(|edge| edge.family == e.family && edge.destination == Some(node) && !edge.merged)
    {
        let actor = incoming.actor;
        let before = &report.events.states[&(e.family.clone(), incoming.parent)];
        let flow = &m.flows[usize::from(before.actors[actor].flow_idx)];
        let i = pc(m, before, actor).unwrap();
        let step = &flow.steps[i];
        assert_eq!(incoming.cause, Cause::Call(Channel::Ok));
        let next = pc(m, &incoming.after, actor).unwrap();
        let action = if next == i + 1 {
            "ok"
        } else {
            &flow.steps[next].name
        };
        path.push(array([actor.to_string(), q(&step.name), q(action)]));
        node = incoming.parent;
    }
    path.reverse();
    path
}
#[allow(clippy::too_many_lines)]
pub(in crate::candidate::m10d_tests) fn reject(
    r: &J,
    a: &crate::candidate::Analysis,
    fields: &mut Fields,
    raw: &mut String,
) {
    use operational::events::Probe;
    let input = a.result.as_ref().unwrap();
    let probe = match string(r, "replace").unwrap() {
        "owner" => Probe::Owner(count(r, "preimage"), count(r, "replacement")),
        "participant" => {
            let old = r.get("preimage").unwrap().as_array().unwrap();
            let new = r.get("replacement").unwrap().as_array().unwrap();
            Probe::Participant(
                old[0].as_usize().unwrap(),
                old[1].as_str().unwrap().into(),
                new[1].as_str().unwrap().into(),
            )
        }
        "skipped" => {
            let size = r.get("preimage").unwrap().as_array().unwrap().len();
            let new = r.get("replacement").unwrap().as_array().unwrap();
            Probe::Writer(
                size,
                new[size].as_array().unwrap()[0].as_str().unwrap().into(),
            )
        }
        _ => unreachable!(),
    };
    let (report, reason) = exercise_probe(a, probe);
    let failure = report.events.rejected.as_ref().unwrap();
    let original = &failure.original;
    let edited = &failure.candidate;
    let family = &original.family;
    let policies = &report.directions.policies[family];
    let model = report.runs[family].admission.as_ref().unwrap();
    let parent = &report.events.states[&(family.clone(), original.parent)];
    let valid = event_checks::incoming(model, policies, parent, original).is_ok();
    assert!(valid);
    let mut path = route(&report, model, original);
    let mut at = Fields::from([
        ("family", array([q(&name(&family.0)), q(&name(&family.1))])),
        (
            "pc",
            array(parent.actors.iter().enumerate().map(|(i, a)| {
                q(&model.flows[usize::from(a.flow_idx)].steps[pc(model, parent, i).unwrap()].name)
            })),
        ),
    ]);
    let rejected = match &original.cause {
        Cause::Acquire(w) => {
            let mut held = original
                .after
                .locks
                .iter()
                .enumerate()
                .filter_map(|(i, l)| {
                    l.map(|(owner, ports, scopes)| {
                        let lock = q(&model.locks[i].name);
                        if parent.locks[i] != *l {
                            path.push(array([owner.to_string(), lock.clone(), q("grant")]));
                        }
                        (owner, format!("[{lock},{owner},{ports},{scopes}]"))
                    })
                })
                .collect::<Vec<_>>();
            let BlockedBy::ExplicitLock(index) = w.resource else {
                panic!()
            };
            held.sort();
            at.insert("held", array(held.into_iter().map(|(_, record)| record)));
            at.insert(
                "wait",
                array([
                    w.actor.to_string(),
                    q(&model.locks[index].name),
                    w.owner.to_string(),
                ]),
            );
            let Cause::Acquire(changed) = &edited.cause else {
                panic!()
            };
            assert_eq!(w.owner, count(r, "preimage"));
            assert_eq!(changed.owner, count(r, "replacement"));
            "owner"
        }
        Cause::Timer(i, slot) => {
            let timer = &policies.timers[*i];
            let machine = &model.machines[timer.machine];
            let state = |s: &State| {
                tag(&machine.states[usize::from(s.machine_states[timer.machine][*slot])])
            };
            at.insert(
                "member",
                array([
                    q(&machine.name),
                    timer.member.to_string(),
                    timer.transition.unwrap().to_string(),
                    slot.to_string(),
                    state(parent),
                    state(&original.after),
                ]),
            );
            let participants = parent.actors.iter().enumerate().map(|(slot, a)| {
                let actor = &policies.actors[usize::from(a.flow_idx)];
                array([
                    slot.to_string(),
                    q(&name(&actor.flow)),
                    array(actor.active.iter().map(|id| q(&name(id)))),
                ])
            });
            at.insert("participants", array(participants));
            let replacement = r.get("replacement").unwrap().as_array().unwrap();
            let index = replacement[0].as_usize().unwrap();
            let before = r.get("preimage").unwrap().as_array().unwrap();
            assert_eq!(before[0], replacement[0]);
            assert_eq!(
                Some(
                    model.flows[usize::from(parent.actors[index].flow_idx)]
                        .name
                        .as_str()
                ),
                before[1].as_str()
            );
            let flow = u8::try_from(
                model
                    .flows
                    .iter()
                    .position(|f| Some(f.name.as_str()) == replacement[1].as_str())
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(edited.timer_slots[index], flow);
            "participant"
        }
        Cause::Commit(..) => {
            let tx = original.staged.as_ref().unwrap();
            let origins = writer_sites(input, model, policies, tx);
            assert_eq!(&parse_json(&origins).unwrap(), r.get("preimage").unwrap());
            at.insert("origins", origins);
            assert_eq!(
                &parse_json(&writer_sites(
                    input,
                    model,
                    policies,
                    edited.staged.as_ref().unwrap()
                ))
                .unwrap(),
                r.get("replacement").unwrap()
            );
            let seed = &report.states[&(family.clone(), original.parent)];
            at.insert(
                "seed",
                array(seed.iter().map(|space| {
                    let mut args = Fields::new();
                    let Value::Bool(v) = space[0].inputs["b"] else {
                        panic!()
                    };
                    args.insert("b", v.to_string());
                    object(&args)
                })),
            );
            let active = parent.actors[original.actor].active_tx.as_ref().unwrap();
            at.insert(
                "staged",
                array(model.machines.iter().enumerate().map(|(m, machine)| {
                    let value = active
                        .staged_states
                        .iter()
                        .find(|s| usize::from(s.0) == m)
                        .map_or(parent.machine_states[m][0], |s| s.2);
                    tag(&machine.states[usize::from(value)])
                })),
            );
            "writer_origin"
        }
        _ => unreachable!(),
    };
    at.insert("path", array(path));
    writeln!(
        raw,
        "prepublication {parent:?} {failure:?} result={reason:?} prefix {report:?}"
    )
    .unwrap();
    fields.insert("published", (!report.results.is_empty()).to_string());
    fields.insert(
        "accepted_edges",
        (report.events.edges.len() - failure.edges).to_string(),
    );
    fields.insert(
        "accepted_hits",
        (report.runs[family].audit.hits.len() - failure.hits).to_string(),
    );
    fields.insert("rejected_at", q(reason));
    fields.insert("rejected_field", q(rejected));
    fields.insert("original_valid", valid.to_string());
    fields.insert("predecessor", object(&at));
}

pub(in crate::candidate::m10d_tests) fn exercise_probe(
    a: &crate::candidate::Analysis,
    probe: operational::events::Probe,
) -> (Box<Report>, &'static str) {
    use crate::candidate::{
        ClaimRequest, ProofOptions, Scope, evidence::Inputs, inspection::Capability,
    };
    let rejected = Rc::new(std::cell::RefCell::new(None));
    let err = a
        .assess_with(
            &Scope::Full,
            &ClaimRequest::All,
            ProofOptions::default(),
            Capability::Actors,
            Inputs {
                probe: Some(probe),
                rejected: Some(rejected.clone()),
                ..Inputs::default()
            },
        )
        .err()
        .expect("invalid incoming edge supplied a verdict");
    let report = rejected.take().unwrap();
    let failure = report.events.rejected.as_ref().unwrap();
    assert_eq!(failure.reason, err.code);
    assert_eq!(report.events.edges.len(), failure.edges);
    assert_eq!(
        report.runs[&failure.original.family].audit.hits.len(),
        failure.hits
    );
    assert!(report.results.is_empty());
    (report, err.code)
}

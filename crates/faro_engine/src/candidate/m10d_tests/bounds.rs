//! Direct cap cursors, isolated future equality and negative incoming edges.
use super::records::{Fields, array, name, object, origin, site, string};
use crate::{
    candidate::{
        CheckedModel,
        calls::domains::Domain,
        evidence::{Assessment, Reason},
        operational::{
            self, Edition,
            limits::{self, EntryLedger},
            report::Report,
            values::{Value, World},
        },
    },
    check::e3::{
        explore::{
            operational::{Key, commit_probe, probe_keys, probe_source, timer_probe},
            policies::Policies,
        },
        model::FlowModel,
    },
    json::{JsonValue as J, parse_json},
    query::json_str as q,
};
use std::{fmt::Write as _, rc::Rc};
fn count(r: &J, key: &str) -> usize {
    r.get(key).unwrap().as_usize().unwrap()
}
fn checked(input: &CheckedModel) -> (FlowModel, Rc<Policies>) {
    let entry = input.facts.actors.keys().next().unwrap();
    let model = input
        .compile_family(
            entry,
            &[],
            &mut std::collections::BTreeSet::new(),
            &mut std::collections::BTreeMap::new(),
            Some(entry),
            Edition::Actors,
        )
        .unwrap();
    let table = operational::actors::bind(input, entry, entry, &model).unwrap();
    (model, Rc::new(table))
}
fn format_budget(r: &Reason, suffix: Option<&str>) -> String {
    let Reason::ProofBudget(d, n, cap) = r else {
        panic!("{r:?}")
    };
    let d = if *d == "lock_depth" { "depth" } else { *d };
    array(
        [q("proof_budget"), q(d), n.to_string(), cap.to_string()]
            .into_iter()
            .chain(suffix.map(str::to_owned)),
    )
}
fn exercise(r: &J, dimension: &str) -> (usize, Option<Reason>, usize) {
    let n = count(r, "requested");
    let mut entry = EntryLedger::new(2);
    let mut built = 0;
    let mut local = 0;
    let mut depth = 0;
    let mut accepted = 0;
    let seq = r
        .get("sequence")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let [kind, n] = row.as_array().unwrap() else {
                panic!()
            };
            (kind.as_str().unwrap(), n.as_usize().unwrap())
        });
    assert_eq!(seq.clone().map(|(_, n)| n).sum::<usize>(), n);
    let result = match dimension {
        "formula_nodes" => formula(n, &mut built).map(|()| accepted = n),
        "live_slots" => {
            let [
                ("world", world),
                ("key", key),
                ("cursor", cursor),
                ("origins", origins),
                ("staged", staged),
                ("snapshot", snapshot),
            ]: [(&str, usize); 6] = seq.collect::<Vec<_>>().try_into().unwrap()
            else {
                panic!("slot plan")
            };
            let plan = limits::Width {
                world,
                key,
                cursor,
                origins,
                staged,
                snapshot,
            };
            assert_eq!(plan.total(), n);
            plan.preflight().map(|reserved| {
                assert_eq!(reserved, n);
                built = reserved;
                accepted = reserved;
            })
        }
        _ => seq
            .flat_map(|(kind, n)| std::iter::repeat_n(kind, n))
            .try_for_each(|kind| {
                if dimension == "entry" && local == limits::EXPANSION {
                    local = 0;
                }
                match kind {
                    "typed" => entry.typed(&mut local)?,
                    "seed" => entry.seed(&mut local)?,
                    "descriptor" | "preflight_rejection" => entry.descriptor()?,
                    "queries" => crate::check::e2_smt::paths::charge_query(&mut entry.remaining)
                        .map_err(operational::values::backend)?,
                    "depth" => limits::grant(&mut depth)?,
                    "visited" | "queued" => {
                        entry.room()?;
                        entry.states += 1;
                    }
                    "acquire" | "crash" | "channel" | "timer" | "commit_rollback"
                    | "commit_apply" => entry.charge(&mut local)?,
                    _ => panic!("{kind}"),
                }
                built += 1;
                accepted = match dimension {
                    "queries" => limits::QUERIES - entry.remaining,
                    "depth" => usize::from(depth),
                    "max_states" => entry.states,
                    _ => entry.total(),
                };
                Ok(())
            }),
    };
    (accepted, result.err(), built)
}
fn formula(n: usize, built: &mut usize) -> Result<(), Reason> {
    use crate::check::e3::model::SigmaPred;
    use faro_syntax::syntax::ast::{Expr, Literal, UnaryOp};
    use operational::properties::{expression, size};
    let mut root = Expr::Literal(Literal::Bool(true));
    for _ in 1..n {
        root = Expr::Unary {
            op: UnaryOp::Not,
            expr: Box::new(root),
        };
    }
    let result =
        size(&root, std::iter::empty()).and_then(|_| expression(&root, |_| Ok(SigmaPred::True)));
    while let Expr::Unary { expr, .. } = root {
        root = *expr;
    }
    let SigmaPred::Program(code) = result.map_err(|g| Reason::from(&g))? else {
        panic!()
    };
    *built = code.len();
    Ok(())
}
fn limit(r: &J, dimension: &str, f: &mut Fields, raw: &mut String) {
    let (n, reason, built) = exercise(r, dimension);
    let repeat = exercise(r, dimension);
    writeln!(raw, "limit {dimension}: {n} {reason:?} {built} {repeat:?}").unwrap();
    let suffix = if let Some(Reason::ProofBudget(_, next, cap)) = &reason {
        format!("[{cap},{next}]")
    } else {
        "[]".into()
    };
    let omission = |e: &Option<Reason>| {
        e.as_ref()
            .map_or_else(|| "[]".into(), |r| format_budget(r, Some(&suffix)))
    };
    f.insert("omission", omission(&reason));
    f.insert("replay", array([repeat.0.to_string(), omission(&repeat.1)]));
    f.insert(
        "replay_equal",
        (repeat == (n, reason.clone(), built)).to_string(),
    );
    f.insert("suffix", suffix);
    f.insert("accepted", reason.is_none().to_string());
    f.insert(
        "absence_allowed",
        (reason.is_none() && n == count(r, "requested")).to_string(),
    );
    f.insert("constructed_suffix", built.abs_diff(n).to_string());
    f.insert("consumed", n.to_string());
}
fn fanout(id: &str, r: &J, input: &CheckedModel, f: &mut Fields, raw: &mut String) {
    let prefix = count(r, "local");
    let run = || match id {
        "bounds.commit_fanout" => {
            let (model, policies) = checked(input);
            let (local, debits, built, writer, reason) = commit_probe(&model, &policies);
            let port = &model.ports[writer.port];
            let tag = port.env_err[writer.channel].trim_matches('\'');
            let origins = model.flows[0]
                .steps
                .iter()
                .map(|step| model.ports[step.callee_port].env_err.len())
                .sum::<usize>();
            assert_eq!(origins, count(r, "origins"));
            let rejected = array([
                q(&port.name),
                q(tag),
                q(if debits % 2 == 0 { "rollback" } else { "apply" }),
            ]);
            (local, built, origins * 2, rejected, reason)
        }
        "bounds.timer_fanout" => {
            let (model, policies) = checked(input);
            let (local, built, index, slot, reason) = timer_probe(&model, &policies, prefix);
            let timer = &policies.timers[index];
            let machine = &model.machines[timer.machine];
            assert_eq!(machine.instances, count(r, "slots"));
            (
                local,
                built,
                machine.instances,
                array([q(&machine.name), timer.member.to_string(), slot.to_string()]),
                reason,
            )
        }
        "bounds.simultaneous" => {
            let mut work = EntryLedger::new(usize::MAX);
            for _ in prefix..count(r, "entry") {
                work.charge(&mut 0).unwrap();
            }
            let mut local = 0;
            for _ in 0..prefix {
                work.charge(&mut local).unwrap();
            }
            assert_eq!(work.total(), count(r, "entry"));
            let reason = work.charge(&mut local).unwrap_err();
            (
                local,
                work.combinations - count(r, "entry"),
                1,
                array([q("acquire"), (local - prefix).to_string()]),
                reason,
            )
        }
        _ => panic!("{id}"),
    };
    let observed = run();
    let replay = run();
    writeln!(raw, "fanout {observed:?} {replay:?}").unwrap();
    assert_eq!(observed, replay);
    let (local, built, total, rejected, reason) = observed;
    let cursor = |used, r| {
        let Reason::ProofBudget(_, attempt, _) = r else {
            panic!()
        };
        format!("[{used},{attempt}]")
    };
    let charged = local - prefix;
    f.insert(
        "charges",
        format!("[{charged},{}]", built.abs_diff(charged)),
    );
    f.insert("suffix", format!("[{charged},{total}]"));
    f.insert("first_rejected", rejected);
    f.insert("omission", format_budget(&reason, None));
    f.insert("cursor", cursor(local, reason));
    f.insert("replay", cursor(replay.0, replay.4));
    f.insert("absence_allowed", (charged == total).to_string());
    f.insert("constructed_suffix", built.abs_diff(charged).to_string());
}

pub(super) fn project(
    id: &str,
    r: &J,
    input: &CheckedModel,
    p: Option<&Assessment<'_>>,
    f: &mut Fields,
    raw: &mut String,
) {
    match string(r, "kind").unwrap() {
        "limit" => {
            if let Some(d) = string(r, "dimension") {
                limit(r, d, f, raw);
            } else {
                fanout(id, r, input, f, raw);
            }
        }
        "proof" => proof(id, p.unwrap(), f),
        "key" => key(r, input, p, f, raw),
        _ => {}
    }
}

use crate::check::e3::explore::{ActiveTx, ActorPc, State};
fn tag(value: &str) -> String {
    q(value.trim_matches('\''))
}
pub(super) fn writers(
    p: &Assessment<'_>,
    model: &FlowModel,
    table: &Policies,
    tx: &ActiveTx,
) -> String {
    writer_sites(p.input, model, table, tx)
}
fn writer_sites(
    input: &CheckedModel,
    model: &FlowModel,
    table: &Policies,
    tx: &ActiveTx,
) -> String {
    array(tx.origins.iter().map(|w| {
        let step = &table.actors[0].steps[w.pc];
        let port = &model.ports[w.port];
        let schema = input
            .graph
            .source
            .table
            .declarations
            .keys()
            .find(|id| id.kernel_key() == model.schemas[w.schema].fqn)
            .unwrap();
        let channel = &port.env_err[w.channel];
        let token = &input.facts.signatures[&step.call.owner].env[channel];
        let mut call = step.call.site.clone();
        let text = &input.graph.catalog.0.files[call.0.as_ref()].text;
        assert!(text[call.2..].starts_with("()"));
        call.2 += 2;
        array([
            q(step.step.name()),
            q(&port.name),
            q(schema.name()),
            tag(channel),
            origin(input, &call),
            site(&token.location),
        ])
    }))
}
fn pc(model: &FlowModel, state: &State, slot: usize) -> Option<usize> {
    let a = &state.actors[slot];
    let ActorPc::Step(pc) = a.pc else { return None };
    let index = usize::from(pc);
    assert!(index < model.flows[usize::from(a.flow_idx)].steps.len());
    Some(index)
}
fn compare(
    pair: [Key; 2],
    parents: [usize; 2],
    values: [String; 2],
    same_pc: bool,
    r: &J,
    f: &mut Fields,
    raw: &mut String,
) {
    let coordinate = string(r, "coordinate").unwrap();
    for (item, v) in ["left", "right"].iter().zip(&values) {
        assert_eq!(
            &parse_json(v).unwrap(),
            r.get(item).unwrap(),
            "probe {coordinate}"
        );
    }
    writeln!(raw, "keys={pair:?} parents={parents:?}").unwrap();
    let (parent_equal, parent_merged) = probe_keys([pair[0].clone(), pair[0].clone()], [0, 1]);
    let (equal, merged) = probe_keys(pair, parents);
    f.insert(
        "operands",
        array(std::iter::once(q(coordinate)).chain(values)),
    );
    f.insert("same_pc", same_pc.to_string());
    f.insert(
        "parent_in_key",
        (!(parent_equal && parent_merged)).to_string(),
    );
    f.insert("equal", equal.to_string());
    f.insert("merged", merged.to_string());
    f.insert("different_fields", array((!equal).then(|| q(coordinate))));
}
#[allow(clippy::too_many_lines)]
fn key(
    r: &J,
    input: &CheckedModel,
    assessment: Option<&Assessment<'_>>,
    f: &mut Fields,
    raw: &mut String,
) {
    let diff = string(r, "difference").unwrap();
    let actor = count(r, "actor");
    let step = string(r, "pc").unwrap();
    let flow = string(r, "flow").unwrap();
    let args = [r.get("left").unwrap(), r.get("right").unwrap()];
    if diff == "source" {
        let (machine, _) = checked(input);
        let base = probe_source(&machine);
        assert_eq!(machine.flows[0].name, flow);
        let same_pc = machine.flows[0].steps[pc(&machine, &base, actor).unwrap()].name == step;
        let mut operands = Vec::new();
        let pair = args.map(|arg| {
            let mut state = base.clone();
            let source = state.source.as_mut().unwrap();
            source.events_spawned = u16::try_from(arg.as_usize().unwrap()).unwrap();
            operands.push(source.events_spawned.to_string());
            Key::new(state, vec![vec![World::default()]])
        });
        return compare(
            pair,
            [0, 0],
            operands.try_into().unwrap(),
            same_pc,
            r,
            f,
            raw,
        );
    }
    let proof = assessment.unwrap();
    let report = proof.operational.as_ref().unwrap();
    let ((family, node), state) = report
        .events
        .states
        .iter()
        .find(|((family, node), state)| {
            if family.0.name() != flow || (family.0 != family.1) != (diff == "participant") {
                return false;
            }
            let model = report.runs[family].admission.as_ref().unwrap();
            pc(model, state, actor).is_some_and(|i| model.flows[0].steps[i].name == step)
                && (!matches!(diff, "history" | "attempt")
                    || report
                        .events
                        .histories
                        .contains_key(&(family.clone(), *node)))
        })
        .unwrap_or_else(|| panic!("no reached pc {diff}"));
    let model = report.runs[family].admission.as_ref().unwrap();
    let table = &report.directions.policies[family];
    let mut operands = vec![];
    let mut parents = [0; 2];
    let mut pcs = vec![];
    let pair = [0, 1].map(|index| {
        let arg = args[index];
        let mut next = state.clone();
        let mut spaces = report.states[&(family.clone(), *node)].clone();
        let mut history = report
            .events
            .histories
            .get(&(family.clone(), *node))
            .cloned()
            .unwrap_or_default();
        let active = &mut next.actors[actor];
        let projected = match diff {
            "equivalent" => {
                parents[index] = arg.as_usize().unwrap();
                parents[index].to_string()
            }
            "participant" => {
                let other = &mut next.actors[1];
                other.flow_idx = u8::try_from(
                    model
                        .flows
                        .iter()
                        .position(|v| Some(v.name.as_str()) == arg.as_str())
                        .unwrap(),
                )
                .unwrap();
                q(&model.flows[usize::from(other.flow_idx)].name)
            }
            "depth" => {
                let lock = next
                    .locks
                    .iter_mut()
                    .flatten()
                    .find(|v| usize::from(v.0) == actor)
                    .unwrap();
                lock.2 = u8::try_from(arg.as_usize().unwrap()).unwrap();
                lock.2.to_string()
            }
            "cursor" => {
                let cursor = arg.as_usize().unwrap();
                assert!(cursor < table.actors[0].steps[0].actions.len());
                active.cursor = Some(cursor);
                active.cursor.unwrap().to_string()
            }
            "obligation" => {
                let slot = model
                    .obligations
                    .iter()
                    .position(|v| {
                        v.name == string(r, "coordinate").unwrap().split('.').next().unwrap()
                    })
                    .unwrap();
                let bit = 1u64 << slot;
                if arg.as_bool().unwrap() {
                    active.obligations |= bit;
                } else {
                    active.obligations &= !bit;
                }
                (active.obligations & bit != 0).to_string()
            }
            "origin" => {
                let seen = report
                    .events
                    .states
                    .iter()
                    .filter(|((other, _), s)| other == family && s.actors[actor].pc == active.pc)
                    .filter_map(|(_, s)| s.actors[actor].active_tx.as_ref())
                    .find(|t| t.origins.len() == arg.as_array().unwrap().len())
                    .unwrap();
                let tx = active.active_tx.as_mut().unwrap();
                tx.origins.clone_from(&seen.origins);
                writers(proof, model, table, tx)
            }
            "snapshot" | "write" => {
                let tx = active.active_tx.as_mut().unwrap();
                let states = if diff == "snapshot" {
                    &mut tx.read_snapshot.as_mut().unwrap().states
                } else {
                    &mut tx.staged_states
                };
                let (machine, _, value) = states
                    .iter_mut()
                    .find(|(machine, _, _)| {
                        string(r, "coordinate")
                            .unwrap()
                            .contains(&model.machines[usize::from(*machine)].name)
                    })
                    .unwrap();
                let values = &model.machines[usize::from(*machine)].states;
                *value = u8::try_from(
                    values
                        .iter()
                        .position(|t| t.trim_matches('\'') == arg.as_str().unwrap())
                        .unwrap(),
                )
                .unwrap();
                tag(&values[usize::from(*value)])
            }
            "bindings" => {
                let field = string(r, "coordinate").unwrap().split_once('.').unwrap().1;
                spaces[actor].retain(|v| v.locals[field] == Value::Bool(arg.as_bool().unwrap()));
                let Value::Bool(value) = spaces[actor][0].locals[field] else {
                    panic!()
                };
                value.to_string()
            }
            "prior" => {
                let field = string(r, "coordinate").unwrap().split_once('.').unwrap().1;
                let slot = spaces[actor][0].history.get_mut(field).unwrap();
                *slot = Value::Tag(format!("'{}'", arg.as_str().unwrap()));
                let Value::Tag(value) = slot else { panic!() };
                tag(value)
            }
            "history" | "attempt" => {
                let h = history.get_mut(&actor).unwrap();
                let call = &h.call;
                let keys = array(call.key.iter().map(|v| {
                    let Value::Opaque(Domain::Opaque(None), n) = v else {
                        panic!()
                    };
                    array([q("Uuid"), n.to_string()])
                }));
                let resource = call
                    .resource
                    .0
                    .iter()
                    .chain(&call.resource.1)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(".");
                f.insert(
                    "chain",
                    array([
                        q(&name(&call.step.parent().unwrap())),
                        call.actor.to_string(),
                        q(call.step.name()),
                        q(&name(&call.operation)),
                        q(&resource),
                        keys,
                    ]),
                );
                if diff == "history" {
                    h.applied = arg.as_bool().unwrap();
                    h.applied.to_string()
                } else {
                    active.attempt = u8::try_from(arg.as_usize().unwrap()).unwrap();
                    active.attempt.to_string()
                }
            }
            _ => panic!("{diff}"),
        };
        operands.push(projected);
        pcs.push(next.actors[actor].pc.clone());
        let mut result = Key::new(next, spaces);
        result.history = history;
        result
    });
    compare(
        pair,
        parents,
        operands.try_into().unwrap(),
        pcs[0] == pcs[1],
        r,
        f,
        raw,
    );
}

mod probes;
use crate::check::e3::model::operational::Channel;
use operational::events::Cause;
pub(super) use probes::{exercise_probe, reject};

fn counter(p: &Assessment<'_>, r: &Report, fields: &mut Fields) {
    use crate::{
        candidate::{destination::Context, graph::Index, identity::File},
        check::e3::explore::StepProvenance,
    };
    use faro_syntax::syntax::ast::{MachineMember, MachineTail};
    let files = File::all(&p.input.graph.catalog);
    let ctx = Context::new(
        Index::new(&p.input.graph.source, &files),
        &p.input.lowered.expansion,
    );
    let machine = ctx.declarations.machines.values().next().unwrap();
    let MachineTail::Inline { members, .. } = &machine.body.tail else {
        panic!()
    };
    let [MachineMember::Counter(def), MachineMember::Transition(rule)] = members.as_slice() else {
        panic!()
    };
    fields.insert("declaration", site(&machine.file.mark(def.span).location));
    let mut witness = "null".to_owned();
    let mut attempted = "null".to_owned();
    for (family, run) in &r.runs {
        for (i, (hit, trace)) in run.audit.hits.iter().zip(&run.traces).enumerate() {
            if let Some(StepProvenance::Counter {
                attempted: value,
                machine_idx,
                counter_idx,
                ..
            }) = hit.provenance.last()
            {
                let model = run.admission.as_ref().unwrap();
                assert_eq!(
                    model.machines[*machine_idx].counters[*counter_idx].name,
                    def.name
                );
                let overflow = &r.events.overflows[&(family.clone(), i)];
                assert_eq!(*value, overflow.attempted);
                let (update, counter) = &r.directions.policies[family].updates
                    [&(*machine_idx, overflow.transition, *counter_idx)];
                assert_eq!(
                    site(&machine.file.mark(rule.span).location),
                    origin(p.input, &update.site)
                );
                assert_eq!(fields["declaration"], origin(p.input, &counter.site));
                attempted = overflow.attempted.to_string();
                witness = array([q(trace.code), origin(p.input, &update.site)]);
            }
        }
        if run.audit.hits.is_empty() {
            let edge = r
                .events
                .edges
                .iter()
                .find(|e| matches!(e.cause, Cause::Call(Channel::Ok)))
                .unwrap();
            attempted = edge.after.machine_counters[0][0][0].to_string();
        }
    }
    fields.insert("attempted", attempted);
    fields.insert("witness", witness);
    fields.insert(
        "reasons",
        array(p.warnings.iter().map(|w| format_budget(&w.reason, None))),
    );
}
fn totality(p: &Assessment<'_>, r: &Report, fields: &mut Fields) {
    use crate::{
        candidate::{destination::Context, graph::Index, identity::File},
        check::e0_resolve::collect::returns,
    };
    use faro_syntax::syntax::authored::Role;
    let files = File::all(&p.input.graph.catalog);
    let ctx = Context::new(
        Index::new(&p.input.graph.source, &files),
        &p.input.lowered.expansion,
    );
    let channels = r
        .conditions
        .iter()
        .filter(|(_, kind, ..)| *kind == "channel")
        .collect::<Vec<_>>();
    let (at, ..) = channels[0];
    let port = &ctx.declarations.ports[&p.input.facts.callees[at.step.as_ref().unwrap()]];
    let span = returns(port.body).unwrap().ok.as_ref().unwrap().span;
    let expr = port
        .file
        .doc
        .source
        .nodes
        .iter()
        .find(|node| {
            node.role == Role::Expression
                && node.span.start >= span.start
                && node.span.end <= span.end
        })
        .unwrap();
    fields.insert("condition", site(&port.file.mark(expr.span).location));
    fields.insert(
        "channels",
        array(channels.iter().map(|v| (v.4 == Ok(true)).to_string())),
    );
    let witness = p
        .outcomes
        .values()
        .flat_map(|o| &o.witnesses)
        .find(|w| w.code == "E_PORT_NON_TOTAL");
    fields.insert(
        "witness",
        witness.map_or_else(
            || "null".to_owned(),
            |w| array([q(w.code), site(&w.primary.location)]),
        ),
    );
}
fn proof(id: &str, p: &Assessment<'_>, f: &mut Fields) {
    let r = p.operational.as_ref().unwrap();
    match id {
        "bounds.no_claims" | "bounds.vacuity" => {
            f.insert("warnings", array(p.warnings.iter().map(|w| q(w.code))));
            if p.outcomes.is_empty() {
                f.insert(
                    "reasons",
                    array(
                        p.warnings
                            .iter()
                            .filter(|w| w.reason == Reason::NoClaims)
                            .map(|_| q("no_claims")),
                    ),
                );
            }
        }
        "bounds.solver" => {
            let missing = p
                .warnings
                .iter()
                .find(|w| w.reason == Reason::MissingEvidence("solver"));
            let witness = r.checks.iter().find(|c| c.2 == "impossible").map(|c| {
                array(c.3.values().map(|v| match v {
                    Value::Int(i) => i.to_string(),
                    _ => panic!(),
                }))
            });
            f.insert("witness", witness.unwrap_or_else(|| "null".to_owned()));
            f.insert(
                "reason",
                array(missing.map(|_| array([q("missing_evidence"), q("solver")]))),
            );
            f.insert(
                "cause",
                if missing.is_some() && r.backend().0 == "none" {
                    q("solver_absent")
                } else {
                    "null".into()
                },
            );
        }
        "bounds.late_family" => {
            let (_, at, Reason::Unsupported(reason)) = r.omissions.first().unwrap() else {
                panic!()
            };
            f.insert(
                "omission",
                array([
                    q(&name(&at.family.as_ref().unwrap().1)),
                    q("unsupported_semantics"),
                    q(reason),
                    site(&at.mark.location),
                ]),
            );
            let (claim, w) = p
                .outcomes
                .iter()
                .find_map(|(claim, o)| o.witnesses.first().map(|w| (claim, w)))
                .unwrap();
            f.insert("witness", array([q(w.code), q(&name(claim.operation()))]));
            f.insert(
                "preflight",
                r.ledgers
                    .values()
                    .map(|l| l.preflight)
                    .sum::<usize>()
                    .to_string(),
            );
        }
        "bounds.high" | "bounds.low" | "bounds.good" | "bounds.unrepresentable" => counter(p, r, f),
        _ if id.starts_with("bounds.totality_") => totality(p, r, f),
        _ => {}
    }
}

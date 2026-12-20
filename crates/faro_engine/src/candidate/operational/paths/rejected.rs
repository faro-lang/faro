//! A negative witness need not produce an edge. Verify it against the
//! original typed operand and every paid exclusion before recording a hit.
use super::super::{
    effects::declarations,
    events::Probe,
    relational::{self, ProjectionEnd, ProjectionRecord},
    values::World,
};
use super::{
    Channel, Cursor, Domain, Engine, Eval, Frame, Partition, TopEntryKind, Tuple, Value,
    collect_flat_flow, limits,
};
use crate::check::e3::explore::event_checks;
use faro_syntax::syntax::ast::{BaseType, TypeExpr};

#[derive(Clone)]
pub(super) struct Trial {
    pub channel: Channel,
    pub guard: bool,
    pub permission: bool,
    pub values: Vec<Value>,
    pub end: Option<ProjectionEnd>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Failure {
    Argument,
    Precondition,
    Impossible,
    NonTotal,
}
use super::{Claim, DeclId, Reason, Site};
impl Engine<'_> {
    pub(super) fn impossible_call(
        &mut self,
        flow: &DeclId,
        site: &Site,
        call: &crate::candidate::calls::Call,
        tuple: Tuple,
    ) {
        let c = if self.report.owners.ports.contains(&call.target) {
            Claim::Realizability(call.target.clone())
        } else {
            Claim::Safety(flow.clone())
        };
        self.report
            .check(&c, site, "impossible_invocation", tuple, None);
        let witness = self.standalone_site(&call.target);
        let mut origin = site.clone();
        origin.mark = witness.related.first().unwrap_or(&witness.mark).clone();
        let mut related = vec![witness.mark, call.site.clone()];
        related.extend(self.prior(site));
        self.report
            .fail(&c, &origin, "E_CONTRACT_MISMATCH", related);
        if matches!(c, Claim::Realizability(_)) {
            self.report
                .owner(&c)
                .reasons
                .remove(&Reason::MissingEvidence("state"));
            self.report
                .omissions
                .retain(|(claim, _, r)| claim != &c || r != &Reason::MissingEvidence("state"));
        }
    }
    pub(super) fn verify_failure(
        &mut self,
        frame: &Frame<'_>,
        world: &World,
        tuple: &Tuple,
        (rows, record): (&[Trial], Option<&ProjectionRecord>),
        kind: Failure,
        paid: usize,
    ) -> bool {
        assert!(paid > 0 && paid <= limits::EXPANSION);
        let valid = |input, trials, failure| {
            self.excludes(frame, world, input, (trials, record), failure, paid)
        };
        let mut proposed = kind;
        let mut args = tuple.clone();
        let mut trials = rows.to_vec();
        let rejection = match (&self.report.events.probe, kind) {
            (Some(Probe::Argument), Failure::Argument) => {
                if let Some(v) = args.values_mut().next() {
                    *v = Value::Void;
                } else {
                    args.insert("unexpected".into(), Value::Void);
                }
                "rejected_tuple"
            }
            (Some(Probe::Precondition), Failure::Precondition) => {
                proposed = Failure::Argument;
                "wrong_precondition"
            }
            (Some(Probe::DropRepresentative), _) if record.is_some() => {
                trials[0].values.pop().unwrap();
                "missing_representative"
            }
            (Some(Probe::ChangeRepresentative), _) if record.is_some() => {
                let Value::Int(value) = &mut trials[0].values[0] else {
                    unreachable!()
                };
                *value += 1;
                "wrong_representative"
            }
            (Some(Probe::ChangeCompletion), _) if record.is_some() => {
                let end = trials[0].end.unwrap();
                trials[0].end = Some(match end {
                    ProjectionEnd::Exhausted => ProjectionEnd::ObserverFree,
                    ProjectionEnd::ObserverFree => ProjectionEnd::Exhausted,
                });
                match end {
                    ProjectionEnd::Exhausted => "wrong_exhaustion",
                    ProjectionEnd::ObserverFree => "wrong_observer_free",
                }
            }
            (Some(Probe::Impossible), Failure::Impossible) => {
                trials.pop().unwrap();
                "missing_channel"
            }
            (Some(Probe::NonTotal), Failure::NonTotal) => {
                trials[0].permission = !trials[0].permission;
                "wrong_permission"
            }
            _ => {
                assert!(valid(tuple, rows, kind), "unconfirmed rejected invocation");
                return true;
            }
        };
        assert!(
            !valid(&args, &trials, proposed),
            "corrupt exclusion accepted"
        );
        assert!(valid(tuple, rows, kind), "invalid original witness");
        self.report.events.invalid = Some(rejection);
        false
    }

    #[allow(clippy::too_many_lines)]
    fn excludes(
        &self,
        frame: &Frame<'_>,
        world: &World,
        tuple: &Tuple,
        (rows, record): (&[Trial], Option<&ProjectionRecord>),
        kind: Failure,
        paid: usize,
    ) -> bool {
        let TopEntryKind::Flow(body) = &self.ctx.declarations.entries[frame.flow].body.kind else {
            unreachable!()
        };
        let step = collect_flat_flow(body).steps[frame.pc].step;
        let site = frame.site.step.as_ref().unwrap();
        let call = self
            .input
            .lowered
            .calls
            .iter()
            .find(|c| &c.step == site)
            .unwrap();
        let target = &call.target;
        let actor = frame.site.actor.unwrap();
        let model = frame.model;
        let flow = &model.flows[usize::from(frame.prepared.actors[actor].flow_idx)];
        assert_eq!(flow.fqn, frame.flow.kernel_key());
        let index = flow.steps[frame.pc].callee_port;
        let port = &model.ports[index];
        assert_eq!(port.fqn, target.kernel_key());
        let (signature, output) = self.interface(target).unwrap();
        let params = if let [param] = signature.params.as_slice()
            && matches!(
                &param.ty,
                Some(TypeExpr {
                    base: BaseType::Int(None),
                    optional: false,
                    ..
                })
            ) {
            vec![(param.name.clone(), Domain::Int(i64::MIN, i64::MAX))]
        } else {
            limits::measured(0, self.parameters(target, limits::SLOTS))
                .unwrap()
                .0
        };
        let caller = self.scoped(frame.flow, frame.machines);
        let parent = Eval {
            input: &world.inputs,
            world,
            result: None,
            machines: &caller,
        };
        let mut args = Tuple::new();
        let mut rejected = false;
        for ((i, _), arg) in call.actuals.iter().zip(&step.args) {
            let (name, domain) = &params[*i];
            let raw = parent.eval(&arg.value).unwrap();
            let valid = raw.fits(domain);
            rejected |= !valid;
            args.insert(
                name.clone(),
                if valid { raw.normalized(domain) } else { raw },
            );
        }
        if &args != tuple {
            return false;
        }
        let port_view = self.scoped(target, frame.machines);
        let invoked = Eval {
            input: &args,
            machines: &port_view,
            ..parent
        };
        let contract = signature.body.as_ref();
        if kind == Failure::Argument || rejected {
            return rejected && kind == Failure::Argument;
        }
        let failed_requirement = if port.requires_preds.is_empty() {
            !invoked
                .holds(contract.and_then(|b| b.requires.as_ref()))
                .unwrap()
        } else {
            !event_checks::requires(model, frame.prepared, actor, index)
        };
        if kind == Failure::Precondition {
            return failed_requirement;
        }
        if failed_requirement || kind == Failure::NonTotal && !port.has_writes {
            return false;
        }
        let mut expected = declarations(
            self.input,
            self.report.directions.edition,
            target,
            signature,
        )
        .take_while(|(c, _)| {
            kind != Failure::NonTotal || !matches!(c, super::super::OutcomeRef::Environment(_))
        });
        let partition = Partition::new(self.ctx);
        let mut remaining = paid;
        for row in rows {
            let Some((decl, guard)) = expected.next() else {
                return false;
            };
            let channel = decl.channel();
            let permission = event_checks::allowed(model, frame.prepared, actor, index, &channel);
            let enabled = invoked.holds(guard).unwrap();
            if row.channel != channel || row.guard != enabled || row.permission != permission {
                return false;
            }
            let Some(rest) = remaining.checked_sub(row.values.len().max(1)) else {
                return false;
            };
            remaining = rest;
            if !enabled {
                if !row.values.is_empty() || row.end.is_some() {
                    return false;
                }
                continue;
            }
            let domain = if channel == Channel::Ok {
                &output.as_ref().unwrap().as_ref().unwrap().0
            } else {
                &Domain::Void
            };
            let finite = relational::size(domain).is_some_and(|n| n <= limits::EXPANSION);
            if !finite && !record.is_some_and(|r| r.confirms(domain, &row.values, row.end)) {
                return false;
            }
            let mut cursor = Cursor::default();
            for v in &row.values {
                if !v.fits(domain)
                    || finite && cursor.next(&partition, domain, world).as_ref() != Ok(v)
                {
                    return false;
                }
                let valid = channel != Channel::Ok
                    || Eval {
                        result: Some(v),
                        ..invoked
                    }
                    .holds(contract.and_then(|b| b.ensures.as_ref()))
                    .unwrap();
                if valid && (kind == Failure::Impossible || permission) {
                    return false;
                }
            }
            if finite && (cursor.more() || row.end.is_some()) {
                return false;
            }
        }
        expected.next().is_none()
    }
}

//! Single-resource retry state and evidence. A history exists only between
//! attempts of one call. A fresh entry to the same PC cannot reuse it.
use super::{
    ActorPc, FlowModel, State,
    policies::{Policies, StepPolicy},
};
use crate::{
    candidate::{CheckedModel, DeclId, operational::values::Value},
    check::e3::model::operational::Channel,
};

type Resource = (Vec<String>, Vec<String>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contract {
    pub resource: Resource,
    pub names: Vec<String>,
}

/// A machine application cannot be folded into a pure remote effect.
pub fn driven(model: &FlowModel, port: usize) -> bool {
    !super::eval_pred::find_driving_machines(model, port).is_empty()
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Invocation {
    pub actor: usize,
    pub step: DeclId,
    pub operation: DeclId,
    pub resource: Resource,
    pub key: Vec<Value>,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct History {
    pub call: Invocation,
    pub applied: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub call: Invocation,
    pub previous: Option<History>,
    pub suppressed: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effect {
    pub attempt: Attempt,
    pub applied: bool,
    pub applications: u8,
    pub retained: Option<History>,
}

impl Invocation {
    /// A second attempt can use its own first application only. Other
    /// identity, application or equality evidence never removes a repeat.
    pub(crate) fn same(&self, first: &Self, retry: bool) -> bool {
        retry
            && self.actor == first.actor
            && self.step == first.step
            && self.operation == first.operation
            && self.resource == first.resource
    }

    fn new(policy: &StepPolicy, actor: usize, key: &[Value]) -> Self {
        let contract = policy.retry.as_ref().expect("checked retry");
        assert_eq!(contract.names.len(), key.len());
        Self {
            actor,
            step: policy.step.clone(),
            operation: policy.call.owner.clone(),
            resource: contract.resource.clone(),
            key: key.to_vec(),
        }
    }
}

impl Attempt {
    pub(super) fn start(
        input: &CheckedModel,
        policy: &StepPolicy,
        state: &State,
        actor: usize,
        tuple: Option<&[Value]>,
        previous: Option<&History>,
    ) -> Option<Self> {
        assert_eq!(tuple.is_some(), policy.retry.is_some());
        let call = Invocation::new(policy, actor, tuple?);
        let retry = state.actors[actor].attempt == 2;
        assert_eq!(retry, previous.is_some());
        let same = previous.is_some_and(|h| call.same(&h.call, retry));
        let applied = previous.map(|h| h.applied);
        let equal = previous.map(|h| h.call.key == call.key);
        let suppressed = input.suppresses(policy, same, applied, equal);
        Some(Self {
            call,
            previous: previous.cloned(),
            suppressed,
        })
    }

    pub(super) fn finish(&self, channel: &Channel, applied: Option<bool>, after: &State) -> Effect {
        let applied = match channel {
            Channel::Environment(_) => applied.expect("timeout disposition"),
            Channel::Ok => !self.suppressed,
            Channel::Logic(_) => unreachable!("checked external channel"),
        };
        let actor = &after.actors[self.call.actor];
        let retained =
            (matches!(actor.pc, ActorPc::Step(_)) && actor.attempt == 2).then(|| History {
                call: self.call.clone(),
                applied,
            });
        let applications =
            u8::from(self.previous.as_ref().is_some_and(|h| h.applied)) + u8::from(applied);
        Effect {
            attempt: self.clone(),
            applied,
            applications,
            retained,
        }
    }
}

/// Check the actual routing and remote effect before a successor may merge.
pub(super) fn check(
    input: &CheckedModel,
    policies: &Policies,
    parent: &State,
    actor: usize,
    channel: &Channel,
    effect: &Effect,
    next: &State,
) {
    let prior = &parent.actors[actor];
    let ActorPc::Step(pc) = prior.pc else {
        unreachable!("live invocation")
    };
    let policy = policies
        .at(parent, actor, usize::from(pc))
        .expect("bound step");
    let invocation = &effect.attempt.call;
    assert_eq!(invocation.actor, actor);
    assert_eq!(invocation.step, policy.step);
    assert_eq!(invocation.operation, policy.call.owner);
    assert_eq!(
        invocation.resource,
        policy.retry.as_ref().expect("checked retry").resource
    );
    let previous = effect.attempt.previous.as_ref();
    let repeat = previous.is_some_and(|h| prior.attempt == 2 && h.call == *invocation && h.applied);
    assert_eq!(
        effect.attempt.suppressed,
        repeat && input.suppresses(policy, true, Some(true), Some(true))
    );
    assert!(!effect.applied || !effect.attempt.suppressed);
    let again = matches!(channel, Channel::Environment(_)) && prior.attempt == 1;
    assert_eq!(again, effect.retained.is_some());
    if let Some(h) = &effect.retained {
        assert_eq!(h.applied, effect.applied);
        assert_eq!(h.call, *invocation);
        assert_eq!(next.actors[actor].pc, prior.pc);
    }
    assert_eq!(
        effect.applications,
        u8::from(effect.applied) + u8::from(previous.is_some_and(|h| h.applied))
    );
}

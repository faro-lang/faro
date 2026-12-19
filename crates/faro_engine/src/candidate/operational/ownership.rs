//! Bind operations to the complete inventory before any focus is applied.
use super::{BTreeMap, BTreeSet, CheckedModel, Claim, DeclId};

#[derive(Debug)]
pub struct Owners {
    pub(in crate::candidate) calls: BTreeMap<DeclId, Claim>,
    pub(in crate::candidate) returns: BTreeMap<(DeclId, usize), Claim>,
    pub ports: BTreeSet<DeclId>,
}
impl Owners {
    pub(super) fn bind(input: &CheckedModel, all: &BTreeSet<Claim>) -> Self {
        let mut calls = BTreeMap::new();
        for call in &input.lowered.calls {
            let flow = call.step.parent().expect("checked step owner");
            let exact = Claim::Call(call.step.clone());
            let owner = if all.contains(&exact) {
                exact
            } else {
                Claim::Safety(flow)
            };
            assert!(
                all.contains(&owner) && input.facts.callees.get(&call.step) == Some(&call.target)
            );
            assert!(calls.insert(call.step.clone(), owner).is_none());
        }
        let mut ports = BTreeSet::new();
        let mut returns = BTreeMap::new();
        for claim in all {
            match claim {
                Claim::Realizability(id) => {
                    ports.insert(id.clone());
                }
                Claim::Return(id, exit) => {
                    returns.insert((id.clone(), *exit), claim.clone());
                }
                Claim::Call(id) => assert_eq!(calls.get(id), Some(claim)),
                _ => {}
            }
        }
        Self {
            calls,
            returns,
            ports,
        }
    }
}
pub(super) fn direction(claim: &Claim) -> Option<DeclId> {
    match claim {
        Claim::Call(step) => step.parent(),
        Claim::Return(flow, _) => Some(flow.clone()),
        _ => claim.entry().cloned(),
    }
}

//! Root operands are checked against the descriptor before discovery.
//! Only the charged seed prefix is replayed. A symbolic input retains
//! the solver's committed tuple and never asks for a second answer.
use super::{
    Domain, Engine, Eval, Tuple, Value, World,
    events::Probe,
    limits,
    partition::{Cursor, Partition},
    relational,
    report::Family,
    values::Space,
};
use crate::check::e3::model::FlowModel;
impl Engine<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn verify_seed(
        &mut self,
        model: &FlowModel,
        machines: &[u8],
        actors: &[u8],
        family: &Family,
        assignment: usize,
        charged: &[usize],
        paid: &[Vec<Tuple>],
        proposed: &mut [Space],
    ) -> bool {
        assert_eq!(charged.len(), actors.len());
        assert_eq!(machines.len(), model.machines.len());
        let mut corrupted = false;
        match &self.report.events.probe {
            Some(Probe::SeedBool) if !actors.is_empty() => {
                if let Some(Value::Bool(v)) = proposed[0][0].inputs.values_mut().next() {
                    *v = !*v;
                    corrupted = true;
                }
            }
            Some(Probe::SwappedPins) if actors.len() == 2 => {
                proposed.swap(0, 1);
                corrupted = true;
            }
            _ => {}
        }
        let facts = model
            .machines
            .iter()
            .zip(machines)
            .map(|(m, s)| (m.fqn.clone(), Value::Tag(m.states[usize::from(*s)].clone())))
            .collect();
        let pinned = self.report.directions.assignment(assignment);
        for (slot, &actor) in actors.iter().enumerate() {
            let flow = if actor == 0 { &family.0 } else { &family.1 };
            assert_eq!(model.flows[usize::from(actor)].fqn, flow.kernel_key());
            let target = &self.input.facts.actors[flow].target;
            let fields = limits::measured(0, self.parameters(target, limits::SLOTS))
                .unwrap()
                .0;
            let domain = Domain::Record(fields);
            let invocation = self.scoped(target, &facts);
            let requires = self.ctx.declarations.ports[target]
                .body
                .body
                .as_ref()
                .and_then(|b| b.requires.as_ref());
            let partition = Partition::new(self.ctx);
            let finite = relational::size(&domain).is_some_and(|n| n <= limits::EXPANSION);
            let mut cursor = Cursor::default();
            let mut next = proposed[slot].iter();
            assert!(paid[slot].len() <= charged[slot] && charged[slot] <= limits::EXPANSION);
            for row in &paid[slot] {
                let value = Value::Record(row.clone());
                assert!(value.accepts(&domain));
                if let Some(pin) = pinned {
                    assert_eq!(paid[slot].len(), 1);
                    assert_eq!(row, &pin[slot]);
                } else if finite {
                    assert_eq!(
                        cursor.next(&partition, &domain, &World::default()).unwrap(),
                        value
                    );
                }
                let candidate = World {
                    inputs: row.clone(),
                    invocation: invocation.clone(),
                    ..World::default()
                };
                let eval = Eval {
                    input: row,
                    world: &candidate,
                    machines: &invocation,
                    result: None,
                };
                if eval.holds(requires) != Ok(true) {
                    continue;
                }
                let world = next.next().expect("missing charged root");
                if world.inputs != *row || world.invocation != invocation {
                    assert!(corrupted, "invalid root bindings");
                    self.report.events.invalid = Some(if pinned.is_some() {
                        "root_pin"
                    } else {
                        "root_input"
                    });
                    return false;
                }
            }
            assert!(next.next().is_none());
        }
        assert!(!corrupted, "corrupt root accepted");
        true
    }
}

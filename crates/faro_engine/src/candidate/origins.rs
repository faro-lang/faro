//! Revision-local links into the checked source graph. The original setting
//! and its complete operands live once at (site, ordinal) on the parser tape.
//! A parent edge points to the exact spread and its settled reference there.

use super::{identity::SiteId, parameters::Scalar};

/// One list in the arena's structural site table.
pub(super) type Site = usize;
/// A fresh invocation or a root, indexed in the frame arena.
pub(super) type FrameId = usize;
/// One output occurrence, indexed in the field arena.
pub(super) type OriginId = usize;

/// A particular invocation's formal, in declaration order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Slot {
    /// Invocation selecting this formal.
    pub frame: FrameId,
    /// Position in the checked signature and corresponding spread arguments.
    pub position: usize,
}

/// Bound value, preserving a placeholder's original identity through forwarding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Bound {
    Symbol(Slot),
    Concrete(Scalar),
}

/// Source of one binding. The immediate spread's argument records label,
/// operand and written ordinal. The signature owns even a skipped default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Supplier {
    Symbolic,
    Default,
    Literal,
    Forward(Slot),
}

/// Immediate supplier and value after all preceding forwarding steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Binding {
    /// Source in the immediately enclosing invocation or declaration.
    pub supplier: Supplier,
    /// Value as seen by this body.
    pub value: Bound,
}

/// A written edge in a particular expansion, never a deduplicated route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Edge {
    /// Frame containing the spread.
    pub caller: FrameId,
    /// Spread's position among all settings in the caller's body.
    pub ordinal: usize,
}

/// One list instance. Its incoming edge and site retain the written and
/// resolved identities separately without cloning a source or prefix.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Frame {
    /// Applied definition or receiving list.
    pub site: Site,
    /// Absent for a symbolic definition root or concrete receiver.
    pub parent: Option<Edge>,
    /// Slots in formal order, including unused bindings.
    pub bindings: Vec<Binding>,
}

/// A field occurrence. The defining syntax and classified operands are
/// shared. Substitution changes only a whole scalar.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Origin {
    /// Instance containing this field.
    pub frame: FrameId,
    /// Body item in the instance's authored settings list.
    pub ordinal: usize,
    /// Immediate slot supplying a substituted scalar, if any.
    pub slot: Option<Slot>,
}

/// All occurrence identities in this one checked revision.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Arena {
    /// Dense-to-structural mapping, shared by every invocation.
    pub sites: Vec<SiteId>,
    /// Frames in root and depth-first application order.
    pub frames: Vec<Frame>,
    /// Field origins in emission order.
    pub fields: Vec<Origin>,
}

impl Arena {
    /// Retrieve the exact binding of an occurrence.
    pub fn binding(&self, slot: Slot) -> Option<Binding> {
        self.frames
            .get(slot.frame)?
            .bindings
            .get(slot.position)
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        candidate::substitute::Value,
        catalog::snapshot::{Snapshot, Source},
    };

    #[test]
    fn changed_default_reaches_both_calls_but_supplies_only_one() {
        for n in [3, 4] {
            let source = Source {
                path: "a.faro".into(),
                text: format!(
                    "namespace A
attrs inner(n: Int = {n}) = [max_attempts: n]
attrs wrapper(x: Int = 3) = [...inner(n: x)]
[...inner()] lock selected
[...inner(n: 3)] lock fixed
[...wrapper()] lock forwarded"
                ),
            };
            let input = Snapshot::synthetic(&[source]).unwrap();
            crate::candidate::check_destination(&input, &["E_ATTR_TARGET"; 3]);
            let (graph, expanded) = crate::candidate::expanded(&input).unwrap();
            let arena = &expanded.arena;
            let reverse = &expanded.dependencies;
            let inner = arena
                .sites
                .iter()
                .position(|site| site.owner.name() == "inner")
                .unwrap();
            assert_eq!(reverse.selected[&(inner, 0)].len(), 1);
            // One explicit override plus forwarding in the symbolic and concrete wrapper.
            assert_eq!(reverse.skipped[&(inner, 0)].len(), 3);
            for (site, target) in &expanded.targets {
                let field = &target.ordered[0];
                let slot = arena.fields[field.origin].slot.unwrap();
                assert_eq!(reverse.outputs[&slot], [field.origin]);
                let frame = &arena.frames[slot.frame];
                assert_eq!(frame.site, inner);
                let binding = arena.binding(slot).unwrap();
                assert_eq!(field.value, Value::Scalar(binding.value));
                let Some(edge) = frame.parent else {
                    assert_eq!(binding.supplier, Supplier::Symbolic);
                    continue;
                };
                let source = &arena.sites[arena.frames[edge.caller].site];
                let argument = &graph.source.spreads[&(source.clone(), edge.ordinal)].args[0];
                let selected = site.owner.name() == "selected";
                assert_eq!(selected, reverse.selected[&(inner, 0)].contains(&slot));
                assert_eq!(!selected, reverse.skipped[&(inner, 0)].contains(&slot));
                assert_eq!(selected, argument.label.is_none());
                assert_eq!(selected, argument.order.is_none());
                if site.owner.name() == "wrapper" {
                    assert!(matches!(binding.value, Bound::Symbol(_)));
                } else {
                    assert_eq!(
                        binding.value,
                        Bound::Concrete(Scalar::Int(if selected { n } else { 3 }))
                    );
                }
                match site.owner.name() {
                    "selected" => assert_eq!(binding.supplier, Supplier::Default),
                    "fixed" => assert_eq!(binding.supplier, Supplier::Literal),
                    "wrapper" | "forwarded" => {
                        let Supplier::Forward(parent) = binding.supplier else {
                            panic!()
                        };
                        assert_eq!(reverse.forwarded[&parent], [slot]);
                        assert_eq!(parent.frame, edge.caller);
                    }
                    _ => panic!(),
                }
            }
        }
    }
}

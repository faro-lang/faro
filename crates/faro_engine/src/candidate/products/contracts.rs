//! Reconcile the synthesized signatures and machine against the selected
//! standard interface before exposing either to dependent steps.
use super::{DeclId, MachineDecl, Mark, Port, Shape};
use crate::{
    M9_PAIR,
    candidate::{
        destination::{Data, Input, Settings, Source},
        library::Origin,
        parameters::{Scalar, integer},
        properties::{Predicate, Test},
    },
    expand::{
        Hook,
        patterns::{attr_val_as_tag, find_named},
    },
};
use faro_syntax::syntax::ast::{
    AttrItem, AttrVal, BaseType, Expr, Literal, OblMod, OutcomeSpec, TypeExpr,
};

#[derive(Debug, PartialEq, Eq)]
pub(in crate::candidate) enum Scope {
    Async,
}
#[derive(Debug, PartialEq, Eq)]
pub(in crate::candidate) enum Trigger {
    OnQuiescence,
}

/// The generated check belongs to this instance's own obligation.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::candidate) struct Pending {
    pub obligation: DeclId,
    pub scope: Scope,
    pub origin: Origin,
    pub check: Predicate,
    pub trigger: Trigger,
}
/// Exact generated field authority at the original invocation.
pub(in crate::candidate) fn origin(id: &DeclId, rule: &'static str, at: &Mark) -> Origin {
    Origin {
        owner: id.clone(),
        rule: Hook::Generator(rule),
        version: M9_PAIR.1,
        invocation: at.clone(),
        operand: at.clone(),
    }
}
pub(super) fn pending(obligation: &DeclId, check: &DeclId, origin: Origin) -> Pending {
    Pending {
        obligation: obligation.clone(),
        scope: Scope::Async,
        origin: origin.clone(),
        trigger: Trigger::OnQuiescence,
        check: Predicate {
            owner: check.clone(),
            origin,
            test: Test::Inactive(vec![obligation.clone()]),
        },
    }
}

/// Interpret generated values only, never raw authored brackets.
pub(super) fn lifecycle(
    machine: &MachineDecl,
    attrs: &[AttrItem],
    fields: &Settings,
    origin: &Origin,
) -> Option<Settings> {
    if machine.name != "Lifecycle" || attrs.len() != 4 {
        return None;
    }
    let AttrVal::List {
        items,
        fat_arrow: None,
    } = find_named(attrs, "states")?
    else {
        return None;
    };
    let states = items
        .iter()
        .map(attr_val_as_tag)
        .collect::<Option<Vec<_>>>()?;
    let initial = attr_val_as_tag(find_named(attrs, "initial")?)?;
    let AttrVal::Expr(Expr::Literal(Literal::Int(instances))) = find_named(attrs, "instances")?
    else {
        return None;
    };
    let count = integer(instances)?;
    if count != 2 || states.first() != Some(&initial) {
        return None;
    }
    let mut settings = Settings::default();
    let per = fields
        .get("per")
        .cloned()
        .unwrap_or_else(|| Data::Word("global".into()));
    find_named(attrs, "per")?;
    for (key, data) in [
        ("per", per),
        ("states", Data::Tags(states)),
        ("initial", Data::Tags(vec![initial])),
        ("instances", Data::Scalar(Scalar::Int(count))),
    ] {
        let input = fields.field(key).cloned().unwrap_or_else(|| Input {
            key,
            data,
            source: Source::Generated(Box::new(origin.clone())),
            operands: vec![origin.invocation.clone()],
        });
        settings.push(input);
    }
    Some(settings)
}

fn tags(channel: Option<&[OutcomeSpec]>, expected: Option<&[&str]>) -> bool {
    match (channel, expected) {
        (Some(items), Some(names)) => {
            items.len() == names.len()
                && items.iter().zip(names).all(|(item, name)| {
                    item.tag == *name && item.guard.is_none() && item.obl_mods.is_empty()
                })
        }
        (None, None) => true,
        _ => false,
    }
}

/// A checked port must have the registry's channel presence, order and
/// arity, including the deliberately empty dead-letter environment.
pub(super) fn signature(port: &Port, owner: &DeclId, shape: &Shape) -> bool {
    let p = &port.signature;
    let Some(ret) = crate::check::e0_resolve::collect::returns(p) else {
        return false;
    };
    let Some(ok) = &ret.ok else { return false };
    let payload = |ty: &TypeExpr| {
        !ty.optional
            && matches!(&ty.base,BaseType::Named(path) if path.path.segments==[owner.name(),"Payload"]&&path.fields.is_empty())
    };
    let name = p.name.as_str();
    let mut verify = vec![];
    if let Shape::Webhook { signature, window } = shape {
        if signature != "none" {
            verify.push("'InvalidSignature'");
        }
        if *window {
            verify.push("'ReplayWindowExpired'");
        }
    }
    let broker = &["'BrokerUnavailable'"][..];
    let client = &["'ClientDisconnected'"][..];
    let (param, logic, env): (Option<&str>, Option<&[&str]>, Option<&[&str]>) = match (shape, name)
    {
        (Shape::Message { .. }, "publish") => (Some("msg"), None, Some(broker)),
        (Shape::Message { .. }, "consume") => (None, Some(&["'NoQueuedMessage'"]), None),
        (Shape::Message { .. }, "ack") => (None, None, Some(broker)),
        (Shape::Message { terminal: false }, "nack") => {
            (None, Some(&["'MaxRetriesExhausted'"]), Some(broker))
        }
        (Shape::Message { terminal: false }, "dead_letter") => (None, None, Some(&[])),
        (Shape::Webhook { .. }, "receive") => (None, Some(&["'NoPendingWebhook'"]), None),
        (Shape::Webhook { .. }, "verify_signature") if !verify.is_empty() => {
            (Some("payload"), Some(&verify), None)
        }
        (Shape::Webhook { .. }, "ack" | "reject") => (None, None, Some(client)),
        _ => return false,
    };
    if !tags(ret.logic_err.as_deref(), logic)
        || !tags(ret.env_err.as_deref(), env)
        || !p.params.iter().map(|p| p.name.as_str()).eq(param)
        || !p.params.iter().all(|p| p.ty.as_ref().is_some_and(payload))
    {
        return false;
    }
    if port.receive.is_some() {
        if !payload(&ok.ty) {
            return false;
        }
    } else if ok.ty.base != BaseType::Void || ok.ty.optional {
        return false;
    }
    match (&port.pending, ok.obl_mods.as_slice()) {
        (None, []) => true,
        (Some(id), [action]) => {
            let paths = match action {
                OblMod::Creates(paths) if port.receive.is_some() => paths,
                OblMod::DischargesIfActive(paths) if port.receive.is_none() => paths,
                _ => return false,
            };
            matches!(paths.as_slice(),[path] if path.segments==[owner.name(),id.name()])
        }
        _ => false,
    }
}

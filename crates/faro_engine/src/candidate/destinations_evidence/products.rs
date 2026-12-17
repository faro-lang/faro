use super::{products::Product, selectors::Shape};
use faro_syntax::syntax::ast::{OutcomeSpec, Visibility};
fn product(case: &Case, graph: &CheckedGraph, lowered: &Lowered, id: &DeclId, p: &Product) -> bool {
    let name = id.name();
    let hook = matches!(name, "Paid" | "PspSettlementWebhook");
    let terminal = name == "DeadLetters"
        || case.label == "terminal"
        || case.group == "field-701" && case.label != "omitted";
    let public = matches!(name, "PspSettlementWebhook" | "RawTelemetry") || case.group == "owners";
    let rule = if hook {
        "std::http::webhook"
    } else {
        "std::bus::message"
    };
    let settings = &lowered.sites[lowered.brackets[id]].1;
    let shape = if hook {
        let algorithm = if matches!(case.label, "webhook-none" | "webhook-window-only") {
            "none"
        } else if case.group == "generators" {
            "ed25519"
        } else {
            "hmac_sha256"
        };
        let window = name == "PspSettlementWebhook"
            || case.label == "webhook-signed"
            || case.label.starts_with("webhook-window")
            || case.group == "field-705" && case.label != "omitted";
        if settings.get("signature") != Some(&Data::Word(algorithm.into())) {
            return false;
        }
        let ms = if case.label == "webhook-window1" {
            1
        } else if case.label == "webhook-window86400000" {
            86_400_000
        } else {
            300_000
        };
        if settings.get("replay_window_ms")
            != window.then_some(Data::Scalar(Scalar::Int(ms))).as_ref()
        {
            return false;
        }
        Shape::Webhook {
            signature: algorithm.into(),
            window,
        }
    } else {
        Shape::Message { terminal }
    };
    let attempts = if hook {
        2
    } else if case.group == "products" {
        5
    } else if case.group == "field-698" && case.label != "omitted" {
        3
    } else if case.group.starts_with("message-")
        && case.group != "message-consent"
        && case.label != "omitted"
    {
        if case.label == "default3" {
            3
        } else {
            case.label.parse().unwrap()
        }
    } else {
        1
    };
    if p.shape != shape
        || p.rule != rule
        || p.version != "0.3"
        || p.visibility != public.then_some(Visibility::Pub)
        || p.attempts != attempts
        || p.payload.optional
        || !source_at(&p.invocation.location).contains(name)
    {
        return false;
    }
    payload_ok(case, p, name, hook) && members_ok(graph, id, p, settings, hook, terminal)
}
fn payload_ok(case: &Case, p: &Product, name: &str, hook: bool) -> bool {
    let payload = match name {
        "OrderCreated" if case.group != "field-703" || case.label != "omitted" => {
            "OrderCreatedEvent"
        }
        "Paid" if case.group != "generators" => "Settlement",
        "Topic" if case.label == "publish" => "Event",
        "Topic" if case.label == "payload-context" => "Alias",
        "RawTelemetry" => "Frame",
        _ => "",
    };
    if !match &p.payload.base {
        BaseType::Named(path) => path.path.segments == [payload] && path.fields.is_empty(),
        BaseType::Void => payload.is_empty() && !hook,
        BaseType::Uuid => hook && case.group == "generators",
        BaseType::Record { fields, .. } => {
            name == "PspSettlementWebhook"
                && fields
                    .iter()
                    .map(|f| f.name.as_str())
                    .eq(["delivery_id", "order_id"])
                && fields.iter().all(|f| f.ty.base == BaseType::Uuid)
        }
        _ => false,
    } {
        return false;
    }
    true
}
fn members_ok(
    graph: &CheckedGraph,
    id: &DeclId,
    p: &Product,
    settings: &super::destination::Settings,
    hook: bool,
    terminal: bool,
) -> bool {
    if !lifecycle(id, p, settings, hook, terminal) || !membership(graph, id, p) {
        return false;
    }
    let attempts = p.attempts;
    let rule = p.rule;
    let shape = &p.shape;
    let MachineTail::Inline { members, .. } = &p.lifecycle.tail else {
        return false;
    };
    if !matches!(members.first(),Some(MachineMember::Counter(number)) if number.name=="delivery_attempts"&&number.init=="0"&&matches!(&number.ty.base,BaseType::Int(Some(r)) if r.lo.as_deref()==Some("0")&&r.hi==Some(attempts.to_string())))
    {
        return false;
    }
    let mut names = if hook {
        vec!["ack", "receive", "reject"]
    } else if terminal {
        vec!["ack", "consume", "publish"]
    } else {
        vec!["ack", "consume", "dead_letter", "nack", "publish"]
    };
    if matches!(&shape,Shape::Webhook{signature,window} if signature!="none"||*window) {
        names.push("verify_signature");
    }
    if !p.ports.keys().map(DeclId::name).eq(names.iter().copied())
        || !p.ports.iter().all(|(port, details)| {
            port.parent().as_ref() == Some(id)
                && p.members.contains(port)
                && port_signature(id, p, port, details, hook)
        })
    {
        return false;
    }
    if p.pending.as_ref().map(DeclId::name) != (!terminal).then_some("Pending")
        || p.no_silent_drop.as_ref().map(DeclId::name) != (!terminal).then_some("NoSilentDrop")
    {
        return false;
    }
    let mut expected = vec![&p.lifecycle_id, &p.payload_id, &p.counter];
    expected.extend(p.pending.iter().chain(&p.no_silent_drop));
    if p.members.len() != expected.len() + names.len()
        || p.payload_id.name() != "Payload"
        || p.lifecycle_id.name() != "Lifecycle"
        || p.counter.name() != "delivery_attempts"
        || p.counter.parent() != Some(p.lifecycle_id.clone())
    {
        return false;
    }
    let table = &graph.source.table;
    let complete = expected.into_iter().all(|x| p.members.contains(x));
    let consistent=p.members.iter().all(|member|{
 let parent=if member==&p.counter{&p.lifecycle_id}else{id};
 let owner=member.owners.last().unwrap();
 let structural=matches!(owner.origin,Origin::Product{rule:r,version:"0.3",role} if r==rule&&role==member.name());
 member.parent().as_ref()==Some(parent)&&structural&&table.declarations[member].audience==table.declarations[id].audience
 });
    let operands = settings
        .ordered
        .iter()
        .map(|input| (input.key, input.source.clone()))
        .collect();
    complete && consistent && p.operands == operands
}
fn tags(list: Option<&[OutcomeSpec]>) -> Option<Vec<&str>> {
    let xs = list?;
    assert!(xs.iter().all(|o| o.guard.is_none()));
    Some(xs.iter().map(|x| x.tag.as_str()).collect())
}
fn port_signature(
    owner: &DeclId,
    p: &Product,
    id: &DeclId,
    d: &super::products::Port,
    hook: bool,
) -> bool {
    let number = id.name();
    let sig = &d.signature;
    let ret = sig.body.as_ref().unwrap().returns.as_ref().unwrap();
    let ok = ret.ok.as_ref().unwrap();
    if ok.guard.is_some()
        || ret
            .env_err
            .iter()
            .chain(&ret.logic_err)
            .flatten()
            .any(|o| o.guard.is_some() || !o.obl_mods.is_empty())
    {
        return false;
    }
    let receive = matches!(number, "consume" | "receive");
    let discharge = matches!(number, "ack" | "dead_letter" | "reject");
    let arg = match number {
        "publish" => Some("msg"),
        "verify_signature" => Some("payload"),
        _ => None,
    };
    let check_ty = |ty: &faro_syntax::syntax::ast::TypeExpr| {
        !ty.optional
            && matches!(&ty.base,BaseType::Named(path) if path.path.segments==[owner.name(),"Payload"]&&path.fields.is_empty())
    };
    if sig.name != number
        || !sig.params.iter().map(|p| p.name.as_str()).eq(arg)
        || !sig
            .params
            .iter()
            .all(|p| p.ty.as_ref().is_some_and(check_ty))
    {
        return false;
    }
    if (if receive {
        !check_ty(&ok.ty)
    } else {
        ok.ty.base != BaseType::Void || ok.ty.optional
    }) || d.payload.as_ref() != (receive || arg.is_some()).then_some(&p.payload_id)
        || d.receive.as_ref() != receive.then_some(owner)
    {
        return false;
    }
    let pending = if receive || discharge {
        p.pending.as_ref()
    } else {
        None
    };
    if d.pending.as_ref() != pending {
        return false;
    }
    if pending.is_some() {
        let paths = match ok.obl_mods.as_slice() {
            [OblMod::Creates(paths)] if receive => paths,
            [OblMod::DischargesIfActive(paths)] if discharge => paths,
            _ => return false,
        };
        if paths.len() != 1 || paths[0].segments != [owner.name(), "Pending"] {
            return false;
        }
    } else if !ok.obl_mods.is_empty() {
        return false;
    }
    let env = match number {
        "ack" | "reject" if hook => Some(vec!["'ClientDisconnected'"]),
        "ack" | "nack" | "publish" => Some(vec!["'BrokerUnavailable'"]),
        "dead_letter" => Some(vec![]),
        _ => None,
    };
    let logic = match number {
        "consume" => Some(vec!["'NoQueuedMessage'"]),
        "receive" => Some(vec!["'NoPendingWebhook'"]),
        "nack" => Some(vec!["'MaxRetriesExhausted'"]),
        "verify_signature" => {
            let Shape::Webhook { signature, window } = &p.shape else {
                return false;
            };
            let mut errors = vec![];
            if signature != "none" {
                errors.push("'InvalidSignature'");
            }
            if *window {
                errors.push("'ReplayWindowExpired'");
            }
            Some(errors)
        }
        _ => None,
    };
    let external = match number {
        "dead_letter" => Some("message_dlq"),
        "ack" | "reject" if hook => Some("http_response"),
        "publish" | "ack" | "nack" => Some("message_broker"),
        _ => None,
    };
    tags(ret.logic_err.as_deref()) == logic
        && tags(ret.env_err.as_deref()) == env
        && d.external == external
        && d.pure == (number == "verify_signature")
        && d.compensation == (number == "dead_letter")
        && d.failure_gap == d.compensation
}

fn membership(graph: &CheckedGraph, id: &DeclId, p: &Product) -> bool {
    let table = &graph.source.table;
    let actual = table
        .declarations
        .keys()
        .filter(|member| {
            member.parent().as_ref() == Some(id)
                || member.parent().as_ref() == Some(&p.lifecycle_id)
        })
        .collect::<std::collections::BTreeSet<_>>();
    let expected = p.members.iter().collect::<std::collections::BTreeSet<_>>();
    actual == expected
        && [id, &p.lifecycle_id].into_iter().all(|owner| {
            let Some(names) = table.names.get(owner) else {
                return false;
            };
            names.len()
                == expected
                    .iter()
                    .filter(|m| m.parent().as_ref() == Some(owner))
                    .count()
                && names.iter().all(|(name, child)| {
                    child.name() == name
                        && child.parent().as_ref() == Some(owner)
                        && expected.contains(child)
                        && !table.declarations[child].conditional
                })
        })
}
fn lifecycle(
    id: &DeclId,
    p: &Product,
    fields: &super::destination::Settings,
    hook: bool,
    terminal: bool,
) -> bool {
    use super::products::contracts::{Scope, Trigger};
    let (states, links): (&[&str], &[&str]) = if hook {
        (
            &["'Pending'", "'Received'", "'Processed'"],
            &["receive", "ack", "reject"],
        )
    } else if terminal {
        (
            &["'Idle'", "'Queued'", "'Delivering'", "'Acked'"],
            &["publish", "publish", "consume", "ack"],
        )
    } else {
        (
            &[
                "'Idle'",
                "'Queued'",
                "'Delivering'",
                "'Acked'",
                "'DeadLettered'",
            ],
            &[
                "publish",
                "publish",
                "consume",
                "ack",
                "nack",
                "nack",
                "dead_letter",
            ],
        )
    };
    let settings = &p.settings;
    let global = Data::Word("global".into());
    if settings.ordered.len() != 4
        || p.lifecycle.name != "Lifecycle"
        || settings.get("instances") != Some(&Data::Scalar(Scalar::Int(2)))
        || settings.get("initial") != Some(&Data::Tags(vec![states[0].into()]))
        || !matches!(settings.get("states"),Some(Data::Tags(tags)) if tags==states)
        || settings.get("per") != Some(fields.get("per").unwrap_or(&global))
        || names(&p.triggers) != links
        || !p.triggers.iter().all(|t| p.ports.contains_key(t))
    {
        return false;
    }
    let MachineTail::Inline { members, .. } = &p.lifecycle.tail else {
        return false;
    };
    if members.len() != links.len() + 1
        || !members[1..].iter().zip(links).all(|(member, name)| {
            let MachineMember::Transition(t) = member else {
                return false;
            };
            let (TransitionRhs::Normal {
                trigger: TransitionTrigger::Port { port, .. },
                ..
            }
            | TransitionRhs::Uncertain { port, .. }) = &t.rhs
            else {
                return false;
            };
            port.path.segments == [*name] && port.fields.is_empty()
        })
    {
        return false;
    }
    for input in &settings.ordered {
        if input.key == "per" && fields.field("per").is_some() {
            if Some(input) != fields.field("per") {
                return false;
            }
            continue;
        }
        if !matches!(&input.source,Producer::Generated(o) if &o.owner==id&&o.version=="0.3"&&o.invocation==p.invocation&&o.rule==crate::expand::Hook::Generator(p.rule))
        {
            return false;
        }
    }
    let Some(o) = &p.obligation else {
        return terminal;
    };
    !terminal
        && o.scope == Scope::Async
        && o.trigger == Trigger::OnQuiescence
        && o.origin.owner == *id
        && o.origin.invocation == p.invocation
        && o.origin == o.check.origin
        && Some(&o.obligation) == p.pending.as_ref()
        && Some(&o.check.owner) == p.no_silent_drop.as_ref()
        && o.check.test == Test::Inactive(vec![o.obligation.clone()])
}

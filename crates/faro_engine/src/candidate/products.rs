//! Build the actual standard interface, then reconcile every reserved or
//! referenced product against structural member identities, including the
//! ones never demanded by an earlier lookup.
pub(super) mod contracts;
use super::{
    consent,
    destination::{Context, Data},
    identity::{DeclId, Kind, Mark, Origin, Top},
    parameters::Scalar,
    receivers::{Decl, Inputs},
    selectors::Shape,
};
use crate::{
    M9_PAIR,
    expand::{Hook, macro_validate, macros, macros_bus},
};
use faro_syntax::syntax::{
    ast::{
        AttrItem, AttrKey, AttrVal, BaseType, CompMemberKind, Expr, FieldPath, MachineDecl,
        MachineMember, MachineTail, MacroBodyKind, Path, PortDecl, TopEntry, TopEntryKind,
        TransitionRhs, TransitionTrigger, TypeExpr, Visibility,
    },
    authored::Role,
};
use std::collections::{BTreeMap, BTreeSet};

/// A checked constructor. Settings link into the same expansion as the
/// receiver. Internal references never depend on generated display names.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Product {
    pub rule: &'static str,
    pub version: &'static str,
    pub invocation: Mark,
    pub visibility: Option<Visibility>,
    pub payload: TypeExpr,
    pub payload_id: DeclId,
    pub lifecycle: MachineDecl,
    pub settings: super::destination::Settings,
    pub obligation: Option<contracts::Pending>,
    pub lifecycle_id: DeclId,
    pub counter: DeclId,
    pub triggers: Vec<DeclId>,
    pub pending: Option<DeclId>,
    pub no_silent_drop: Option<DeclId>,
    pub members: BTreeSet<DeclId>,
    pub ports: BTreeMap<DeclId, Port>,
    pub shape: Shape,
    pub attempts: i128,
    pub operands: BTreeMap<&'static str, super::destination::Source>,
}

/// Final signature with typed links to the generating declaration's children.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Port {
    pub signature: PortDecl,
    pub payload: Option<DeclId>,
    pub receive: Option<DeclId>,
    pub pending: Option<DeclId>,
    pub external: Option<&'static str>,
    pub compensation: bool,
    pub failure_gap: bool,
    pub pure: bool,
}

/// Check actual generator bodies and declarations in every namespace.
pub fn construct(ctx: &mut Context<'_>, inputs: &Inputs<'_>) -> BTreeMap<DeclId, Product> {
    let mut products = BTreeMap::new();
    let table = &ctx.index.source.table;
    for (id, hook) in &table.generators {
        let Hook::Generator(rule) = hook else {
            continue;
        };
        let Some(d) = ctx.declarations.entries.get(id) else {
            continue;
        };
        let d = Decl {
            file: d.file,
            node: d.node,
            body: d.body,
        };
        // The dead-letter route and consent are fully determined by the
        // header, even if the body cannot yield a payload or a product.
        let fields = inputs.get(id);
        if *rule == "std::bus::message"
            && !ctx.invalid(id, "terminal")
            && fields.get("terminal") != Some(&Data::Scalar(Scalar::Bool(true)))
        {
            consent::validate(ctx, id, fields, None, true);
        }
        if let Some(product) = build(ctx, inputs, id, rule, &d) {
            products.insert(id.clone(), product);
        }
    }
    for reference in ctx.index.source.references.values() {
        if let Some(route) = reference.lookup.settled() {
            for (id, present) in std::iter::once((&route.target, true))
                .chain(route.absent.iter().map(|id| (id, false)))
            {
                if matches!(
                    id.owners.last().map(|o| o.origin),
                    Some(Origin::Product { .. })
                ) && let Some(parent) = id.parent()
                    && let Some(product) = products.get(&parent)
                    && product.members.contains(id) != present
                {
                    ctx.error(
                        &reference.mark,
                        "E_UNRESOLVED_SYMBOL",
                        [product.invocation.clone()],
                    );
                }
            }
        }
    }
    products
}

fn body(ctx: &mut Context<'_>, d: &Decl<'_, TopEntry>, rule: &str) -> Option<TypeExpr> {
    let TopEntryKind::Macro(mac) = &d.body.kind else {
        return None;
    };
    let message = rule == "std::bus::message";
    let at = d.file.mark(mac.span);
    let node = d.file.child(d.node, Role::Generator);
    let pair = d.file.child(node, Role::Arguments);
    let mut args = d.file.children(pair, Role::Argument);
    let before = ctx.errors.len();
    for arg in &mac.args {
        let code = if matches!(arg,AttrItem::Named{key:AttrKey::Word(name),..} if crate::expand::known_macro_attrs(rule).is_some_and(|a|a.contains(&name.as_str())))
        {
            "E_RETIRED_FIELD"
        } else {
            "E_LIBRARY_SIGNATURE"
        };
        ctx.error(&d.file.key(args.next().unwrap_or(pair)), code, [at.clone()]);
    }
    let mut payload = None;
    for item in mac.body.iter().flatten() {
        if macro_validate::payload_member(&item.name)
            && payload.is_none()
            && let MacroBodyKind::Field(ty) = &item.kind
        {
            payload = Some(ty.clone());
        } else {
            ctx.error(&d.file.mark(item.span), "E_LIBRARY_SIGNATURE", [at.clone()]);
        }
    }
    if before != ctx.errors.len() {
        return None;
    }
    if payload.is_none() && !message {
        ctx.error(&at, "E_LIBRARY_SIGNATURE", []);
        return None;
    }
    Some(payload.unwrap_or(TypeExpr {
        base: BaseType::Void,
        optional: false,
    }))
}

fn build(
    ctx: &mut Context<'_>,
    inputs: &Inputs<'_>,
    id: &DeclId,
    rule: &'static str,
    d: &Decl<'_, TopEntry>,
) -> Option<Product> {
    let payload = body(ctx, d, rule)?;
    let fields = inputs.get(id);
    let table = &ctx.index.source.table;
    let at = d.file.node(d.file.child(d.node, Role::Generator));
    let vis = d.body.vis.clone();
    let (shape, members, attempts) = members(fields, id, rule, vis.as_ref(), &at)?;
    if let Some(Some(decision)) = table.shapes.get(id)
        && decision.shape != shape
    {
        ctx.error(&at, "E_LIBRARY_SIGNATURE", decision.sites.clone());
        return None;
    }
    let child = |kind, role: &'static str| {
        id.child(
            kind,
            role,
            Origin::Product {
                rule,
                version: M9_PAIR.1,
                role,
            },
        )
    };
    let lifecycle_id = child(Kind::Top(Top::Machine), "Lifecycle");
    let payload_id = child(Kind::Top(Top::Type), "Payload");
    let counter = lifecycle_id.child(
        Kind::Counter,
        "delivery_attempts",
        Origin::Product {
            rule,
            version: M9_PAIR.1,
            role: "delivery_attempts",
        },
    );
    let pending = (!matches!(shape, Shape::Message { terminal: true }))
        .then(|| child(Kind::Top(Top::Obligation), "Pending"));
    let no_silent_drop = pending
        .as_ref()
        .map(|_| child(Kind::Top(Top::Invariant), "NoSilentDrop"));
    let mut actual = BTreeSet::from([payload_id.clone(), lifecycle_id.clone(), counter.clone()]);
    actual.extend(pending.iter().chain(&no_silent_drop).cloned());
    let mut ports = BTreeMap::new();
    let (lifecycle, attrs) = link_members(
        ctx,
        &at,
        id,
        rule,
        members,
        Links {
            actual: &mut actual,
            ports: &mut ports,
            pending: &pending,
            payload_id: &payload_id,
        },
    )?;
    let origin = contracts::origin(id, rule, &at);
    let Some(settings) = contracts::lifecycle(&lifecycle, &attrs, fields, &origin) else {
        ctx.error(&at, "E_LIBRARY_SIGNATURE", []);
        return None;
    };
    let obligation = pending
        .as_ref()
        .zip(no_silent_drop.as_ref())
        .map(|(o, c)| contracts::pending(o, c, origin));
    verify_membership(ctx, id, &at, &actual, &ports, &shape)?;
    let triggers = triggers(&lifecycle, &ports).or_else(|| {
        ctx.error(&at, "E_LIBRARY_SIGNATURE", []);
        None
    })?;
    Some(Product {
        settings,
        obligation,
        triggers,
        rule,
        version: M9_PAIR.1,
        invocation: at,
        visibility: vis,
        payload,
        payload_id,
        lifecycle,
        lifecycle_id,
        counter,
        pending,
        no_silent_drop,
        members: actual,
        ports,
        shape,
        attempts,
        operands: fields
            .ordered
            .iter()
            .map(|i| (i.key, i.source.clone()))
            .collect(),
    })
}

fn members(
    fields: &super::destination::Settings,
    id: &DeclId,
    rule: &str,
    vis: Option<&Visibility>,
    at: &Mark,
) -> Option<(Shape, Vec<faro_syntax::syntax::ast::CompMember>, i128)> {
    let attempts = if let Some(Data::Scalar(Scalar::Int(n))) = fields.get("max_attempts") {
        *n
    } else if rule == "std::bus::message" {
        1
    } else {
        2
    };
    let per = if let Some(Data::Projection(p)) = fields.get("per") {
        AttrVal::Expr(Expr::FieldPath(FieldPath {
            path: Path {
                segments: vec![id.name().to_owned(), "Payload".into()],
            },
            fields: p.fields.iter().map(|f| f.name().to_owned()).collect(),
        }))
    } else {
        AttrVal::Expr(Expr::FieldPath(crate::expand::patterns::simple_field_path(
            "global",
        )))
    };
    let (shape, members) = if rule == "std::bus::message" {
        let terminal = matches!(
            fields.get("terminal"),
            Some(Data::Scalar(Scalar::Bool(true)))
        );
        (
            Shape::Message { terminal },
            macros_bus::bus_members(
                id.name(),
                vis,
                &per,
                &[],
                terminal,
                &attempts.to_string(),
                at.location.span,
            ),
        )
    } else {
        let Data::Word(signature) = fields.get("signature")? else {
            return None;
        };
        let window = fields.get("replay_window_ms").is_some();
        (
            Shape::Webhook {
                signature: signature.clone(),
                window,
            },
            macros::webhook_members(
                id.name(),
                vis,
                &per,
                &[],
                signature != "none",
                window,
                at.location.span,
            ),
        )
    };
    Some((shape, members, attempts))
}

struct Links<'a> {
    actual: &'a mut BTreeSet<DeclId>,
    ports: &'a mut BTreeMap<DeclId, Port>,
    pending: &'a Option<DeclId>,
    payload_id: &'a DeclId,
}
fn link_members(
    ctx: &mut Context<'_>,
    at: &Mark,
    id: &DeclId,
    rule: &'static str,
    members: Vec<faro_syntax::syntax::ast::CompMember>,
    links: Links<'_>,
) -> Option<(MachineDecl, Vec<AttrItem>)> {
    let Links {
        actual,
        ports,
        pending,
        payload_id,
    } = links;
    let mut lifecycle = None;
    for member in members {
        match member.kind {
            CompMemberKind::Machine(m) => {
                if lifecycle.replace((m, member.bracket_attrs)).is_some() {
                    ctx.error(at, "E_LIBRARY_SIGNATURE", []);
                    return None;
                }
            }
            CompMemberKind::Port(signature) => {
                let Some(member_name) = [
                    "ack",
                    "publish",
                    "consume",
                    "nack",
                    "dead_letter",
                    "receive",
                    "verify_signature",
                    "reject",
                ]
                .into_iter()
                .find(|r| *r == signature.name) else {
                    ctx.error(at, "E_LIBRARY_SIGNATURE", []);
                    return None;
                };
                let key = id.child(
                    Kind::Port,
                    member_name,
                    Origin::Product {
                        rule,
                        version: M9_PAIR.1,
                        role: member_name,
                    },
                );
                if !actual.insert(key.clone()) {
                    ctx.error(at, "E_LIBRARY_SIGNATURE", []);
                    return None;
                }
                let receive = matches!(member_name, "receive" | "consume");
                ports.insert(
                    key,
                    Port {
                        payload: (receive || matches!(member_name, "publish" | "verify_signature"))
                            .then(|| payload_id.clone()),
                        pending: if receive
                            || matches!(member_name, "ack" | "reject" | "dead_letter")
                        {
                            pending.clone()
                        } else {
                            None
                        },
                        receive: receive.then(|| id.clone()),
                        external: match member_name {
                            "publish" | "nack" => Some("message_broker"),
                            "dead_letter" => Some("message_dlq"),
                            "ack" | "reject" => Some(if rule == "std::bus::message" {
                                "message_broker"
                            } else {
                                "http_response"
                            }),
                            _ => None,
                        },
                        compensation: member_name == "dead_letter",
                        failure_gap: member_name == "dead_letter",
                        pure: member_name == "verify_signature",
                        signature: *signature,
                    },
                );
            }
            CompMemberKind::Macro(_) => {
                ctx.error(at, "E_LIBRARY_SIGNATURE", []);
                return None;
            }
        }
    }

    lifecycle
}

/// Keep each transition bound to its own sibling even under a competing
/// namespace or a local import with the same spelling.
fn triggers(machine: &MachineDecl, ports: &BTreeMap<DeclId, Port>) -> Option<Vec<DeclId>> {
    let MachineTail::Inline { members, .. } = &machine.tail else {
        return None;
    };
    let mut links = vec![];
    for m in members {
        let MachineMember::Transition(t) = m else {
            continue;
        };
        let path = match &t.rhs {
            TransitionRhs::Normal {
                trigger: TransitionTrigger::Port { port, .. },
                ..
            }
            | TransitionRhs::Uncertain { port, .. } => port,
            TransitionRhs::Normal {
                trigger: TransitionTrigger::Timer(_),
                ..
            } => continue,
        };
        let [name] = path.path.segments.as_slice() else {
            return None;
        };
        links.push(ports.keys().find(|id| id.name() == name)?.clone());
    }
    Some(links)
}

/// Discard undemanded alternatives only after all checked products agree.
pub fn settle(graph: &mut super::graph::CheckedGraph, products: &BTreeMap<DeclId, Product>) {
    let table = &mut graph.source.table;
    for (owner, product) in products {
        if let Some(row) = table.names.get_mut(owner) {
            row.retain(|_, id| {
                if product.members.contains(id) {
                    if let Some(decl) = table.declarations.get_mut(id) {
                        decl.conditional = false;
                    }
                    true
                } else {
                    table.declarations.remove(id);
                    false
                }
            });
        }
    }
}

fn verify_membership(
    ctx: &mut Context<'_>,
    id: &DeclId,
    at: &Mark,
    actual: &BTreeSet<DeclId>,
    ports: &BTreeMap<DeclId, Port>,
    shape: &Shape,
) -> Option<()> {
    for port in ports.values() {
        if !contracts::signature(port, id, shape) {
            ctx.error(at, "E_LIBRARY_SIGNATURE", []);
            return None;
        }
    }
    let conditional = match shape {
        Shape::Message { terminal } => !*terminal,
        Shape::Webhook { signature, window } => signature != "none" || *window,
    };
    let table = &ctx.index.source.table;
    let audience = &table.declarations.get(id)?.audience;
    for member in actual {
        if !table
            .declarations
            .get(member)
            .is_some_and(|d| d.audience == *audience)
        {
            ctx.error(at, "E_LIBRARY_SIGNATURE", table.mark(member));
        }
    }
    for member in table.names.get(id).into_iter().flat_map(|m| m.values()) {
        if table
            .declarations
            .get(member)
            .is_some_and(|d| (!d.conditional || conditional) != actual.contains(member))
        {
            ctx.error(at, "E_LIBRARY_SIGNATURE", table.mark(member));
        }
    }
    Some(())
}

//! Macro signature validation and `std::bus::message!` / `std::http::webhook!` expansion builders.

use crate::diag::Span;
use crate::syntax::ast::{
    AssumesSpec, AtomicSpec, AttrItem, AttrKey, AttrVal, BaseType, BinaryOp, CompMember,
    CompMemberKind, DeltaItem, Effect, EnvBranch, Expr, InvariantBody, InvariantDecl, Literal,
    MachineDecl, MachineKind, MachineMember, MacroBodyItem, MacroCall, OutcomeSpec, Param, Path,
    PortBodyItem, PortClause, PortDecl, PortTail, RangeSpec, Ref, TopEntry, TopEntryKind,
    TransitionKind, TransitionRule, TransitionTarget, TypeExpr, UnaryOp, ViaKind, Visibility,
};

use super::patterns::{attr_val_as_paths, find_named, simple_path, simple_ref, with_tag};

pub(super) const fn synth_entry(
    vis: Option<Visibility>,
    kind: TopEntryKind,
    span: Span,
) -> TopEntry {
    TopEntry {
        comments: Vec::new(),
        attrs: Vec::new(),
        vis,
        kind,
        span,
    }
}

pub(super) fn build_no_silent_drop_entry(
    vis: Option<Visibility>,
    topic_name: &str,
    inv_name: String,
    span: Span,
) -> TopEntry {
    synth_entry(
        vis,
        TopEntryKind::Invariant(InvariantDecl {
            name: inv_name,
            by: vec![simple_path(topic_name)],
            scope: crate::syntax::ast::InvScope::OnQuiescence,
            description: None,
            body: InvariantBody::Expr(Expr::Unary {
                op: UnaryOp::Not,
                expr: Box::new(Expr::Obligation {
                    any_active: false,
                    target: Path {
                        segments: vec![topic_name.to_owned(), "Pending".to_owned()],
                    },
                }),
            }),
        }),
        span,
    )
}

pub(super) struct BusMessageConfig {
    pub(super) caller_assumes: Vec<Path>,
    pub(super) partition: AttrVal,
    pub(super) terminal: bool,
    pub(super) max_attempts: String,
    pub(super) payload_ty: TypeExpr,
    pub(super) desc: Option<String>,
}

pub(super) struct HttpWebhookConfig {
    pub(super) caller_assumes: Vec<Path>,
    pub(super) partition: AttrVal,
    pub(super) has_signature_check: bool,
    pub(super) has_replay_window: bool,
    pub(super) payload_ty: TypeExpr,
    pub(super) desc: Option<String>,
}

#[allow(clippy::too_many_lines)]
pub(super) fn extract_http_webhook_config(mac: &MacroCall) -> HttpWebhookConfig {
    let caller_assumes: Vec<Path> = find_named(&mac.attrs, "assumes")
        .map(attr_val_as_paths)
        .unwrap_or_default();
    let partition = find_named(&mac.attrs, "partition")
        .cloned()
        .unwrap_or_else(|| AttrVal::Expr(Expr::Ref(simple_ref("id"))));
    let has_signature_check = find_named(&mac.attrs, "signature")
        .and_then(attr_val_simple_word)
        .is_some_and(|w| w != "none");
    let has_replay_window = find_named(&mac.attrs, "replay_window_ms").is_some();

    let mut payload_ty = TypeExpr {
        base: BaseType::Unit,
        optional: false,
    };
    let mut desc = None;
    if let Some(items) = &mac.body {
        for item in items {
            match item {
                MacroBodyItem::Description(d) => desc = Some(d.clone()),
                MacroBodyItem::Field { name, ty } if name == "payload" => {
                    payload_ty = ty.clone();
                }
                _ => {}
            }
        }
    }
    HttpWebhookConfig {
        caller_assumes,
        partition,
        has_signature_check,
        has_replay_window,
        payload_ty,
        desc,
    }
}

pub(super) fn build_webhook_lifecycle(name: &str, partition: &AttrVal) -> MachineDecl {
    let attempts_lt_max = Expr::Binary {
        op: BinaryOp::Lt,
        left: Box::new(Expr::Ref(simple_ref("delivery_attempts"))),
        right: Box::new(Expr::Literal(Literal::Int("2".to_owned()))),
    };
    let members = vec![
        MachineMember::GhostCounter {
            name: "delivery_attempts".to_owned(),
            ty: TypeExpr {
                base: BaseType::Int(Some(RangeSpec {
                    lo: Some("0".to_owned()),
                    hi: Some("2".to_owned()),
                })),
                optional: false,
            },
            init: "0".to_owned(),
        },
        MachineMember::Transition(TransitionRule {
            name: Some("t_receive".to_owned()),
            from: vec!["'Pending'".to_owned()],
            kind: TransitionKind::Normal {
                to: TransitionTarget::Tag("'Received'".to_owned()),
                via_kind: ViaKind::Normal,
                via: simple_ref("receive"),
                guard: Some(attempts_lt_max),
                deltas: vec![DeltaItem {
                    counter: "delivery_attempts".to_owned(),
                    sign: '+',
                    amount: "1".to_owned(),
                }],
                inhibited_under: Vec::new(),
            },
        }),
        simple_transition(
            "t_ack",
            &["'Received'", "'Processed'"],
            TransitionTarget::Tag("'Processed'".to_owned()),
            ViaKind::Normal,
            simple_ref("ack"),
        ),
        simple_transition(
            "t_reject",
            &["'Received'", "'Processed'"],
            TransitionTarget::Tag("'Processed'".to_owned()),
            ViaKind::Normal,
            simple_ref("reject"),
        ),
    ];

    MachineDecl {
        name: name.to_owned(),
        kind: MachineKind::Inline {
            attrs: vec![
                named_attr("partition", partition.clone()),
                named_attr(
                    "states",
                    AttrVal::List {
                        items: ["'Pending'", "'Received'", "'Processed'"]
                            .into_iter()
                            .map(|t| AttrVal::Expr(Expr::Literal(Literal::Tag(t.to_owned()))))
                            .collect(),
                        suffix: None,
                    },
                ),
                named_attr(
                    "initial",
                    AttrVal::Expr(Expr::Literal(Literal::Tag("'Pending'".to_owned()))),
                ),
                named_attr(
                    "instances",
                    AttrVal::Expr(Expr::Literal(Literal::Int("2".to_owned()))),
                ),
            ],
            members,
        },
    }
}

pub(super) fn build_webhook_ports(
    name: &str,
    vis: Option<&Visibility>,
    caller_assumes: &[Path],
    has_signature_check: bool,
    has_replay_window: bool,
) -> Vec<CompMember> {
    let payload_ref_ty = TypeExpr {
        base: BaseType::Named {
            path: Path {
                segments: vec![name.to_owned(), "Payload".to_owned()],
            },
            projection: None,
        },
        optional: false,
    };
    let unit_ty = Some(TypeExpr {
        base: BaseType::Unit,
        optional: false,
    });
    let pending_path = || Path {
        segments: vec![name.to_owned(), "Pending".to_owned()],
    };
    let assumes_item = PortBodyItem::Assumes(AssumesSpec::List(caller_assumes.to_vec()));

    let mut ports = vec![make_bus_port(BusPortSpec {
        vis: vis.cloned(),
        compensation: false,
        name: "receive",
        params: vec![],
        ret: Some(payload_ref_ty.clone()),
        fails: vec!["'NoPendingWebhook'"],
        env: None,
        effects: vec![Effect::Reads(simple_path(name))],
        body: vec![
            assumes_item.clone(),
            PortBodyItem::CreatesOnOk(vec![pending_path()]),
        ],
    })];

    if has_signature_check || has_replay_window {
        let mut verify_fails = Vec::new();
        if has_signature_check {
            verify_fails.push("'InvalidSignature'");
        }
        if has_replay_window {
            verify_fails.push("'ReplayWindowExpired'");
        }
        ports.push(make_bus_port(BusPortSpec {
            vis: vis.cloned(),
            compensation: false,
            name: "verify_signature",
            params: vec![Param::Named {
                name: "payload".to_owned(),
                ty: Some(payload_ref_ty),
            }],
            ret: unit_ty.clone(),
            fails: verify_fails,
            env: None,
            effects: vec![Effect::Pure],
            body: vec![assumes_item.clone()],
        }));
    }

    ports.push(make_bus_port(BusPortSpec {
        vis: vis.cloned(),
        compensation: false,
        name: "ack",
        params: vec![],
        ret: unit_ty.clone(),
        fails: vec![],
        env: Some(vec!["'ClientDisconnected'".to_owned()]),
        effects: vec![Effect::External(simple_path("http_response"))],
        body: vec![
            assumes_item.clone(),
            PortBodyItem::DischargesIfActiveOnOk(vec![pending_path()]),
        ],
    }));
    ports.push(make_bus_port(BusPortSpec {
        vis: vis.cloned(),
        compensation: false,
        name: "reject",
        params: vec![],
        ret: unit_ty,
        fails: vec![],
        env: Some(vec!["'ClientDisconnected'".to_owned()]),
        effects: vec![Effect::External(simple_path("http_response"))],
        body: vec![
            assumes_item,
            PortBodyItem::DischargesIfActiveOnOk(vec![pending_path()]),
        ],
    }));

    ports
}

pub(super) fn attr_val_simple_word(val: &AttrVal) -> Option<&str> {
    if let AttrVal::Expr(Expr::Ref(r)) = val
        && r.tag.is_none()
        && r.field_path.fields.is_empty()
        && r.field_path.path.segments.len() == 1
    {
        return Some(r.field_path.path.segments[0].as_str());
    }
    None
}

pub(super) fn extract_bus_message_config(mac: &MacroCall) -> BusMessageConfig {
    let caller_assumes: Vec<Path> = find_named(&mac.attrs, "assumes")
        .map(attr_val_as_paths)
        .unwrap_or_default();
    let partition = find_named(&mac.attrs, "partition")
        .cloned()
        .unwrap_or_else(|| AttrVal::Expr(Expr::Ref(simple_ref("id"))));
    let terminal = find_named(&mac.attrs, "terminal")
        .and_then(|v| match v {
            AttrVal::Expr(Expr::Literal(Literal::Bool(b))) => Some(*b),
            _ => None,
        })
        .unwrap_or(false);
    let max_attempts = find_named(&mac.attrs, "max_attempts")
        .and_then(|v| match v {
            AttrVal::Expr(Expr::Literal(Literal::Int(s))) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_else(|| "1".to_owned());

    let mut payload_ty = TypeExpr {
        base: BaseType::Unit,
        optional: false,
    };
    let mut desc = None;
    if let Some(items) = &mac.body {
        for item in items {
            match item {
                MacroBodyItem::Description(d) => desc = Some(d.clone()),
                MacroBodyItem::Field { name, ty } if name == "payload" => {
                    payload_ty = ty.clone();
                }
                _ => {}
            }
        }
    }
    BusMessageConfig {
        caller_assumes,
        partition,
        terminal,
        max_attempts,
        payload_ty,
        desc,
    }
}

pub(super) fn named_attr(key: &str, value: AttrVal) -> AttrItem {
    AttrItem::Named {
        key: AttrKey::Word(key.to_owned()),
        value,
    }
}

pub(super) fn build_bus_ports(
    name: &str,
    vis: Option<&Visibility>,
    caller_assumes: &[Path],
    terminal: bool,
) -> Vec<CompMember> {
    let payload_ref_ty = TypeExpr {
        base: BaseType::Named {
            path: Path {
                segments: vec![name.to_owned(), "Payload".to_owned()],
            },
            projection: None,
        },
        optional: false,
    };
    let unit_ty = Some(TypeExpr {
        base: BaseType::Unit,
        optional: false,
    });
    let pending_path = || Path {
        segments: vec![name.to_owned(), "Pending".to_owned()],
    };
    let assumes_item = PortBodyItem::Assumes(AssumesSpec::List(caller_assumes.to_vec()));

    let mut consume_body = vec![assumes_item.clone()];
    if !terminal {
        consume_body.push(PortBodyItem::CreatesOnOk(vec![pending_path()]));
    }
    let mut ack_body = vec![assumes_item.clone()];
    if !terminal {
        ack_body.push(PortBodyItem::DischargesIfActiveOnOk(vec![pending_path()]));
    }

    let mut ports = vec![
        make_bus_port(BusPortSpec {
            vis: vis.cloned(),
            compensation: false,
            name: "publish",
            params: vec![Param::Named {
                name: "msg".to_owned(),
                ty: Some(payload_ref_ty.clone()),
            }],
            ret: unit_ty.clone(),
            fails: vec![],
            env: Some(vec!["'BrokerUnavailable'".to_owned()]),
            effects: vec![Effect::External(simple_path("message_broker"))],
            body: vec![assumes_item.clone()],
        }),
        make_bus_port(BusPortSpec {
            vis: vis.cloned(),
            compensation: false,
            name: "consume",
            params: vec![],
            ret: Some(payload_ref_ty),
            fails: vec!["'NoQueuedMessage'"],
            env: None,
            effects: vec![Effect::Reads(simple_path(name))],
            body: consume_body,
        }),
        make_bus_port(BusPortSpec {
            vis: vis.cloned(),
            compensation: false,
            name: "ack",
            params: vec![],
            ret: unit_ty.clone(),
            fails: vec![],
            env: Some(vec!["'BrokerUnavailable'".to_owned()]),
            effects: vec![Effect::External(simple_path("message_broker"))],
            body: ack_body,
        }),
    ];

    if !terminal {
        ports.push(make_bus_port(BusPortSpec {
            vis: vis.cloned(),
            compensation: false,
            name: "nack",
            params: vec![],
            ret: unit_ty.clone(),
            fails: vec!["'MaxRetriesExhausted'"],
            env: Some(vec!["'BrokerUnavailable'".to_owned()]),
            effects: vec![Effect::External(simple_path("message_broker"))],
            body: vec![assumes_item.clone()],
        }));
        ports.push(make_bus_port(BusPortSpec {
            vis: vis.cloned(),
            compensation: true,
            name: "dead_letter",
            params: vec![],
            ret: unit_ty,
            fails: vec![],
            env: Some(vec![]),
            effects: vec![Effect::External(simple_path("message_dlq"))],
            body: vec![
                assumes_item,
                PortBodyItem::DischargesIfActiveOnOk(vec![pending_path()]),
            ],
        }));
    }
    ports
}

pub(super) fn simple_transition(
    name: &str,
    from: &[&str],
    to: TransitionTarget,
    via_kind: ViaKind,
    via: Ref,
) -> MachineMember {
    MachineMember::Transition(TransitionRule {
        name: Some(name.to_owned()),
        from: from.iter().map(|s| (*s).to_owned()).collect(),
        kind: TransitionKind::Normal {
            to,
            via_kind,
            via,
            guard: None,
            deltas: Vec::new(),
            inhibited_under: Vec::new(),
        },
    })
}

pub(super) fn build_bus_lifecycle(
    name: &str,
    partition: &AttrVal,
    max_attempts: &str,
    terminal: bool,
) -> MachineDecl {
    let states = if terminal {
        vec!["'Idle'", "'Queued'", "'Delivering'", "'Acked'"]
    } else {
        vec![
            "'Idle'",
            "'Queued'",
            "'Delivering'",
            "'Acked'",
            "'DeadLettered'",
        ]
    };
    let mut members = vec![MachineMember::GhostCounter {
        name: "delivery_attempts".to_owned(),
        ty: TypeExpr {
            base: BaseType::Int(Some(RangeSpec {
                lo: Some("0".to_owned()),
                hi: Some(max_attempts.to_owned()),
            })),
            optional: false,
        },
        init: "0".to_owned(),
    }];
    members.extend(build_bus_transitions(max_attempts, terminal));

    MachineDecl {
        name: name.to_owned(),
        kind: MachineKind::Inline {
            attrs: vec![
                named_attr("partition", partition.clone()),
                named_attr(
                    "states",
                    AttrVal::List {
                        items: states
                            .into_iter()
                            .map(|t| AttrVal::Expr(Expr::Literal(Literal::Tag(t.to_owned()))))
                            .collect(),
                        suffix: None,
                    },
                ),
                named_attr(
                    "initial",
                    AttrVal::Expr(Expr::Literal(Literal::Tag("'Idle'".to_owned()))),
                ),
                named_attr(
                    "instances",
                    AttrVal::Expr(Expr::Literal(Literal::Int("2".to_owned()))),
                ),
            ],
            members,
        },
    }
}

pub(super) fn build_bus_transitions(max_attempts: &str, terminal: bool) -> Vec<MachineMember> {
    let attempts_lt_max = Expr::Binary {
        op: BinaryOp::Lt,
        left: Box::new(Expr::Ref(simple_ref("delivery_attempts"))),
        right: Box::new(Expr::Literal(Literal::Int(max_attempts.to_owned()))),
    };
    let attempts_eq_max = Expr::Binary {
        op: BinaryOp::Eq,
        left: Box::new(Expr::Ref(simple_ref("delivery_attempts"))),
        right: Box::new(Expr::Literal(Literal::Int(max_attempts.to_owned()))),
    };
    let mut members = vec![
        simple_transition(
            "t_publish",
            &["'Idle'", "'Queued'"],
            TransitionTarget::Tag("'Queued'".to_owned()),
            ViaKind::Normal,
            simple_ref("publish"),
        ),
        MachineMember::Transition(TransitionRule {
            name: Some("t_publish_env".to_owned()),
            from: vec!["'Idle'".to_owned(), "'Queued'".to_owned()],
            kind: TransitionKind::Env {
                branches: vec![
                    EnvBranch {
                        name: "not_applied".to_owned(),
                        observable: Some(false),
                    },
                    EnvBranch {
                        name: "applied".to_owned(),
                        observable: Some(false),
                    },
                ],
                via: with_tag(&simple_ref("publish"), "'BrokerUnavailable'"),
            },
        }),
        MachineMember::Transition(TransitionRule {
            name: Some("t_consume".to_owned()),
            from: vec!["'Queued'".to_owned()],
            kind: TransitionKind::Normal {
                to: TransitionTarget::Tag("'Delivering'".to_owned()),
                via_kind: ViaKind::Normal,
                via: simple_ref("consume"),
                guard: Some(attempts_lt_max.clone()),
                deltas: vec![DeltaItem {
                    counter: "delivery_attempts".to_owned(),
                    sign: '+',
                    amount: "1".to_owned(),
                }],
                inhibited_under: Vec::new(),
            },
        }),
        simple_transition(
            "t_ack",
            &["'Delivering'", "'Acked'"],
            TransitionTarget::Tag("'Acked'".to_owned()),
            ViaKind::Normal,
            simple_ref("ack"),
        ),
    ];
    if !terminal {
        members.push(MachineMember::Transition(TransitionRule {
            name: Some("t_nack".to_owned()),
            from: vec!["'Delivering'".to_owned()],
            kind: TransitionKind::Normal {
                to: TransitionTarget::Tag("'Queued'".to_owned()),
                via_kind: ViaKind::Normal,
                via: simple_ref("nack"),
                guard: Some(attempts_lt_max),
                deltas: Vec::new(),
                inhibited_under: Vec::new(),
            },
        }));
        members.push(MachineMember::Transition(TransitionRule {
            name: Some("t_nack_cap".to_owned()),
            from: vec!["'Delivering'".to_owned()],
            kind: TransitionKind::Normal {
                to: TransitionTarget::SelfState,
                via_kind: ViaKind::Err,
                via: with_tag(&simple_ref("nack"), "'MaxRetriesExhausted'"),
                guard: Some(attempts_eq_max),
                deltas: Vec::new(),
                inhibited_under: Vec::new(),
            },
        }));
        members.push(simple_transition(
            "t_dead_letter",
            &["'Delivering'", "'DeadLettered'"],
            TransitionTarget::Tag("'DeadLettered'".to_owned()),
            ViaKind::Normal,
            simple_ref("dead_letter"),
        ));
    }
    members
}

pub(super) struct BusPortSpec<'a> {
    vis: Option<Visibility>,
    compensation: bool,
    name: &'a str,
    params: Vec<Param>,
    ret: Option<TypeExpr>,
    fails: Vec<&'a str>,
    env: Option<Vec<String>>,
    effects: Vec<Effect>,
    body: Vec<PortBodyItem>,
}

pub(super) fn make_bus_port(spec: BusPortSpec<'_>) -> CompMember {
    let mut clauses = Vec::new();
    if !spec.fails.is_empty() {
        clauses.push(PortClause::Fails(
            spec.fails
                .into_iter()
                .map(|t| OutcomeSpec {
                    tag: t.to_owned(),
                    guard: None,
                })
                .collect(),
        ));
    }
    if let Some(env) = spec.env {
        clauses.push(PortClause::Env(env));
    }
    clauses.push(PortClause::Effects(spec.effects));
    clauses.push(PortClause::Atomic(AtomicSpec::None));
    CompMember {
        comments: Vec::new(),
        attrs: Vec::new(),
        vis: spec.vis,
        kind: CompMemberKind::Port(PortDecl {
            compensation: spec.compensation,
            name: spec.name.to_owned(),
            tail: PortTail {
                params: spec.params,
                ret: spec.ret,
                clauses,
                body: Some(spec.body),
            },
        }),
        span: crate::diag::Span::default(),
    }
}

//! Core Kernel AST synthesis builders for `v0.2` `@message` (`std::bus::message`) macros.

use faro_syntax::diag::Span;
use faro_syntax::syntax::ast::{
    AttrVal, BaseType, BinaryOp, CompMember, CompMemberKind, CounterDecl, CounterOp, CounterUpdate,
    ErrChannel, Expr, FieldPath, Literal, MachineDecl, MachineMember, MachineTail, MacroBodyKind,
    MacroDecl, OblMod, Param, Path, RangeSpec, TransitionRhs, TransitionRule, TransitionTarget,
    TransitionTrigger, TypeExpr, Visibility,
};

use super::macros::{MacroPortSpec, make_macro_port, rewrite_macro_per_attr, simple_transition};
use super::patterns::{attr_val_as_paths, find_named, named_attr, simple_field_path, simple_path};

/// Extracted configuration for a `@message` macro call.
#[derive(Debug, Clone)]
pub struct BusMessageConfig {
    /// Explicit caller-supplied relaxations (`relaxed_by: [...]`).
    pub relaxed_by: Vec<Path>,
    /// Rewritten concurrency `per:` path (`Name::Payload.f` or `global`).
    pub per: AttrVal,
    /// Whether this topic is terminal (no `Pending` obligation / `NoSilentDrop` / `nack` / `dlq`).
    pub terminal: bool,
    /// Maximum delivery attempts (`"1"` default).
    pub max_attempts: String,
    /// Payload type from `{ payload: Type }` (defaults to `void`).
    pub payload_ty: TypeExpr,
}

/// Extracts [`BusMessageConfig`] from a `@message` [`MacroDecl`].
#[must_use]
pub fn extract_bus_message_config(mac: &MacroDecl) -> BusMessageConfig {
    let relaxed_by = find_named(&mac.args, "relaxed_by")
        .map(attr_val_as_paths)
        .unwrap_or_default();
    let per = rewrite_macro_per_attr(&mac.name, find_named(&mac.args, "per"));
    let terminal = find_named(&mac.args, "terminal")
        .and_then(|v| match v {
            AttrVal::Expr(Expr::Literal(Literal::Bool(b))) => Some(*b),
            _ => None,
        })
        .unwrap_or(false);
    let max_attempts = find_named(&mac.args, "max_attempts")
        .and_then(|v| match v {
            AttrVal::Expr(Expr::Literal(Literal::Int(s))) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_else(|| "1".to_owned());

    let mut payload_ty = TypeExpr {
        base: BaseType::Void,
        optional: false,
    };
    if let Some(items) = &mac.body {
        for item in items {
            if item.name == "payload"
                && let MacroBodyKind::Field(ty) = &item.kind
            {
                payload_ty = ty.clone();
            }
        }
    }
    BusMessageConfig {
        relaxed_by,
        per,
        terminal,
        max_attempts,
        payload_ty,
    }
}

/// Builds the synthesized `machine Lifecycle` member inside a `@message` component (`Name.Lifecycle`).
#[must_use]
pub fn build_bus_lifecycle_member(
    vis: Option<Visibility>,
    per: &AttrVal,
    max_attempts: &str,
    terminal: bool,
    span: Span,
) -> CompMember {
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
    let mut members = vec![MachineMember::Counter(CounterDecl {
        comments: Vec::new(),
        description: None,
        name: "delivery_attempts".to_owned(),
        ty: TypeExpr {
            base: BaseType::Int(Some(RangeSpec {
                lo: Some("0".to_owned()),
                hi: Some(max_attempts.to_owned()),
            })),
            optional: false,
        },
        init: "0".to_owned(),
        span,
    })];
    members.extend(build_bus_transitions(max_attempts, terminal, span));

    CompMember {
        comments: Vec::new(),
        description: None,
        macro_attrs: Vec::new(),
        bracket_attrs: vec![
            named_attr("per", per.clone()),
            named_attr(
                "states",
                AttrVal::List {
                    items: states
                        .into_iter()
                        .map(|t| AttrVal::Expr(Expr::Literal(Literal::Tag(t.to_owned()))))
                        .collect(),
                    fat_arrow: None,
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
        vis,
        kind: CompMemberKind::Machine(MachineDecl {
            name: "Lifecycle".to_owned(),
            tail: MachineTail::Inline {
                members,
                trailing_comments: Vec::new(),
            },
            span,
        }),
        span,
    }
}

/// Builds the synthesized transitions of a `@message` lifecycle machine.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn build_bus_transitions(max_attempts: &str, terminal: bool, span: Span) -> Vec<MachineMember> {
    let attempts_lt_max = Expr::Binary {
        op: BinaryOp::Lt,
        left: Box::new(Expr::FieldPath(simple_field_path("delivery_attempts"))),
        right: Box::new(Expr::Literal(Literal::Int(max_attempts.to_owned()))),
    };
    let attempts_eq_max = Expr::Binary {
        op: BinaryOp::Eq,
        left: Box::new(Expr::FieldPath(simple_field_path("delivery_attempts"))),
        right: Box::new(Expr::Literal(Literal::Int(max_attempts.to_owned()))),
    };
    let mut members = vec![
        simple_transition(
            "t_publish",
            &["'Idle'", "'Queued'"],
            TransitionTarget::Tag("'Queued'".to_owned()),
            TransitionTrigger::Port {
                port: simple_field_path("publish"),
                err: None,
            },
            span,
        ),
        MachineMember::Transition(TransitionRule {
            comments: Vec::new(),
            description: None,
            bracket_attrs: Vec::new(),
            name: Some("t_publish_env".to_owned()),
            from: vec!["'Idle'".to_owned(), "'Queued'".to_owned()],
            rhs: TransitionRhs::Uncertain {
                outcomes: vec!["not_applied".to_owned(), "applied".to_owned()],
                port: simple_field_path("publish"),
                env_tag: "'BrokerUnavailable'".to_owned(),
            },
            span,
        }),
        MachineMember::Transition(TransitionRule {
            comments: Vec::new(),
            description: None,
            bracket_attrs: Vec::new(),
            name: Some("t_consume".to_owned()),
            from: vec!["'Queued'".to_owned()],
            rhs: TransitionRhs::Normal {
                to: TransitionTarget::Tag("'Delivering'".to_owned()),
                trigger: TransitionTrigger::Port {
                    port: simple_field_path("consume"),
                    err: None,
                },
                guard: Some(attempts_lt_max.clone()),
                updates: vec![CounterUpdate {
                    counter: "delivery_attempts".to_owned(),
                    op: CounterOp::AddAssign,
                    amount: "1".to_owned(),
                }],
            },
            span,
        }),
        simple_transition(
            "t_ack",
            &["'Delivering'", "'Acked'"],
            TransitionTarget::Tag("'Acked'".to_owned()),
            TransitionTrigger::Port {
                port: simple_field_path("ack"),
                err: None,
            },
            span,
        ),
    ];
    if !terminal {
        members.push(MachineMember::Transition(TransitionRule {
            comments: Vec::new(),
            description: None,
            bracket_attrs: Vec::new(),
            name: Some("t_nack".to_owned()),
            from: vec!["'Delivering'".to_owned()],
            rhs: TransitionRhs::Normal {
                to: TransitionTarget::Tag("'Queued'".to_owned()),
                trigger: TransitionTrigger::Port {
                    port: simple_field_path("nack"),
                    err: None,
                },
                guard: Some(attempts_lt_max),
                updates: Vec::new(),
            },
            span,
        }));
        members.push(MachineMember::Transition(TransitionRule {
            comments: Vec::new(),
            description: None,
            bracket_attrs: Vec::new(),
            name: Some("t_nack_cap".to_owned()),
            from: vec!["'Delivering'".to_owned()],
            rhs: TransitionRhs::Normal {
                to: TransitionTarget::SelfState,
                trigger: TransitionTrigger::Port {
                    port: simple_field_path("nack"),
                    err: Some((ErrChannel::LogicErr, "'MaxRetriesExhausted'".to_owned())),
                },
                guard: Some(attempts_eq_max),
                updates: Vec::new(),
            },
            span,
        }));
        members.push(simple_transition(
            "t_dead_letter",
            &["'Delivering'", "'DeadLettered'"],
            TransitionTarget::Tag("'DeadLettered'".to_owned()),
            TransitionTrigger::Port {
                port: simple_field_path("dead_letter"),
                err: None,
            },
            span,
        ));
    }
    members
}

/// Builds the synthesized ports of a `@message` component.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn build_bus_ports(
    name: &str,
    vis: Option<&Visibility>,
    relaxed_by: &[Path],
    terminal: bool,
    span: Span,
) -> Vec<CompMember> {
    let payload_ref_ty = TypeExpr {
        base: BaseType::Named(FieldPath {
            path: Path {
                segments: vec![name.to_owned(), "Payload".to_owned()],
            },
            fields: Vec::new(),
        }),
        optional: false,
    };
    let void_ty = TypeExpr {
        base: BaseType::Void,
        optional: false,
    };
    let pending_path = || Path {
        segments: vec![name.to_owned(), "Pending".to_owned()],
    };

    let consume_mods = if terminal {
        Vec::new()
    } else {
        vec![OblMod::Creates(vec![pending_path()])]
    };
    let ack_mods = if terminal {
        Vec::new()
    } else {
        vec![OblMod::DischargesIfActive(vec![pending_path()])]
    };

    let mut ports = vec![
        make_macro_port(MacroPortSpec {
            vis: vis.cloned(),
            compensation: false,
            pure: false,
            reads: Vec::new(),
            external: vec![simple_path("message_broker")],
            relaxed_by: relaxed_by.to_vec(),
            name: "publish",
            params: vec![Param {
                name: "msg".to_owned(),
                ty: Some(payload_ref_ty.clone()),
                span,
            }],
            ok_ty: void_ty.clone(),
            ok_mods: Vec::new(),
            logic_err: Vec::new(),
            env_err: Some(vec!["'BrokerUnavailable'"]),
            span,
        }),
        make_macro_port(MacroPortSpec {
            vis: vis.cloned(),
            compensation: false,
            pure: false,
            reads: vec![simple_field_path(name)],
            external: Vec::new(),
            relaxed_by: relaxed_by.to_vec(),
            name: "consume",
            params: Vec::new(),
            ok_ty: payload_ref_ty,
            ok_mods: consume_mods,
            logic_err: vec!["'NoQueuedMessage'"],
            env_err: None,
            span,
        }),
        make_macro_port(MacroPortSpec {
            vis: vis.cloned(),
            compensation: false,
            pure: false,
            reads: Vec::new(),
            external: vec![simple_path("message_broker")],
            relaxed_by: relaxed_by.to_vec(),
            name: "ack",
            params: Vec::new(),
            ok_ty: void_ty.clone(),
            ok_mods: ack_mods,
            logic_err: Vec::new(),
            env_err: Some(vec!["'BrokerUnavailable'"]),
            span,
        }),
    ];

    if !terminal {
        ports.push(make_macro_port(MacroPortSpec {
            vis: vis.cloned(),
            compensation: false,
            pure: false,
            reads: Vec::new(),
            external: vec![simple_path("message_broker")],
            relaxed_by: relaxed_by.to_vec(),
            name: "nack",
            params: Vec::new(),
            ok_ty: void_ty.clone(),
            ok_mods: Vec::new(),
            logic_err: vec!["'MaxRetriesExhausted'"],
            env_err: Some(vec!["'BrokerUnavailable'"]),
            span,
        }));
        ports.push(make_macro_port(MacroPortSpec {
            vis: vis.cloned(),
            compensation: true,
            pure: false,
            reads: Vec::new(),
            external: vec![simple_path("message_dlq")],
            relaxed_by: relaxed_by.to_vec(),
            name: "dead_letter",
            params: Vec::new(),
            ok_ty: void_ty,
            ok_mods: vec![OblMod::DischargesIfActive(vec![pending_path()])],
            logic_err: Vec::new(),
            env_err: Some(Vec::new()),
            span,
        }));
    }
    ports
}

/// Construct the lifecycle and port signatures from validated, explicit inputs.
pub(crate) fn bus_members(
    name: &str,
    vis: Option<&Visibility>,
    per: &AttrVal,
    relaxations: &[Path],
    terminal: bool,
    max_attempts: &str,
    span: Span,
) -> Vec<CompMember> {
    let mut comp_members = vec![build_bus_lifecycle_member(
        vis.cloned(),
        per,
        max_attempts,
        terminal,
        span,
    )];
    comp_members.extend(build_bus_ports(name, vis, relaxations, terminal, span));

    comp_members
}

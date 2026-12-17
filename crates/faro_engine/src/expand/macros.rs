//! Core Kernel AST synthesis builders for `v0.2` `@webhook` (`std::http::webhook`) and
//! `@message` (`std::bus::message`) generator macros (`03` §7.1).

use faro_syntax::diag::Span;
use faro_syntax::syntax::ast::{
    AttrItem, AttrVal, BaseType, BinaryOp, CompMember, CompMemberKind, CounterDecl, CounterOp,
    CounterUpdate, Expr, FieldPath, InvariantBody, InvariantDecl, Literal, MachineDecl,
    MachineMember, MachineTail, MacroBodyKind, MacroDecl, OblMod, OkChannel, OutcomeSpec, Param,
    Path, PortBody, PortDecl, RangeSpec, ReturnsBlock, TopEntry, TopEntryKind, TransitionRhs,
    TransitionRule, TransitionTarget, TransitionTrigger, TypeExpr, UnaryOp, Visibility,
};

use super::patterns::{
    add_bracket_flag_attr, attr_val_as_field_path, attr_val_as_paths, attr_val_simple_word,
    find_named, named_attr, simple_field_path, simple_path,
};

/// Extracted configuration for a `@webhook` macro call.
#[derive(Debug, Clone)]
pub struct HttpWebhookConfig {
    /// Explicit caller-supplied relaxations (`relaxed_by: [...]`).
    pub relaxed_by: Vec<Path>,
    /// Rewritten concurrency `per:` path (`Name::Payload.f` or `global`).
    pub per: AttrVal,
    /// Whether `signature` is not `none`.
    pub has_signature_check: bool,
    /// Whether `replay_window_ms` is present.
    pub has_replay_window: bool,
    /// Payload type from `{ payload: Type }`.
    pub payload_ty: TypeExpr,
}

/// Constructs a synthetic [`TopEntry`] with no comments or macro attributes.
#[must_use]
pub const fn synth_entry(
    bracket_attrs: Vec<AttrItem>,
    vis: Option<Visibility>,
    kind: TopEntryKind,
    span: Span,
) -> TopEntry {
    TopEntry {
        comments: Vec::new(),
        description: None,
        macro_attrs: Vec::new(),
        bracket_attrs,
        vis,
        kind,
        span,
    }
}

/// Builds the synthesized `Name::NoSilentDrop` invariant (`[check: on_quiescence]`).
#[must_use]
pub fn build_no_silent_drop_entry(
    vis: Option<Visibility>,
    topic_name: &str,
    inv_name: String,
    span: Span,
) -> TopEntry {
    synth_entry(
        vec![named_attr(
            "check",
            AttrVal::Expr(Expr::FieldPath(simple_field_path("on_quiescence"))),
        )],
        vis,
        TopEntryKind::Invariant(InvariantDecl {
            name: inv_name,
            body_comments: Vec::new(),
            body: InvariantBody::Expr(Expr::Unary {
                op: UnaryOp::Not,
                expr: Box::new(Expr::Obligation {
                    any_active: false,
                    target: Path {
                        segments: vec![topic_name.to_owned(), "Pending".to_owned()],
                    },
                }),
            }),
            trailing_comments: Vec::new(),
            span,
        }),
        span,
    )
}

/// Rewrites `payload.<field>` inside a macro header's `per:` attribute into `Name::Payload.<field>`.
#[must_use]
pub fn rewrite_macro_per_attr(mac_name: &str, raw_per: Option<&AttrVal>) -> AttrVal {
    let Some(val) = raw_per else {
        return AttrVal::Expr(Expr::FieldPath(simple_field_path("global")));
    };
    if let Some(fp) = attr_val_as_field_path(val)
        && fp.path.segments.len() == 1
        && fp.path.segments[0] == "payload"
        && !fp.fields.is_empty()
    {
        return AttrVal::Expr(Expr::FieldPath(FieldPath {
            path: Path {
                segments: vec![mac_name.to_owned(), "Payload".to_owned()],
            },
            fields: fp.fields,
        }));
    }
    val.clone()
}

/// Extracts [`HttpWebhookConfig`] from a `@webhook` [`MacroDecl`].
#[must_use]
pub fn extract_http_webhook_config(mac: &MacroDecl) -> HttpWebhookConfig {
    let relaxed_by = find_named(&mac.args, "relaxed_by")
        .map(attr_val_as_paths)
        .unwrap_or_default();
    let per = rewrite_macro_per_attr(&mac.name, find_named(&mac.args, "per"));
    let has_signature_check = find_named(&mac.args, "signature")
        .and_then(attr_val_simple_word)
        .is_some_and(|w| w != "none");
    let has_replay_window = find_named(&mac.args, "replay_window_ms").is_some();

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
    HttpWebhookConfig {
        relaxed_by,
        per,
        has_signature_check,
        has_replay_window,
        payload_ty,
    }
}

/// Builds the synthesized `machine Lifecycle` member inside a `@webhook` component (`Name.Lifecycle`).
#[must_use]
pub fn build_webhook_lifecycle_member(
    vis: Option<Visibility>,
    per: &AttrVal,
    span: Span,
) -> CompMember {
    let attempts_lt_max = Expr::Binary {
        op: BinaryOp::Lt,
        left: Box::new(Expr::FieldPath(simple_field_path("delivery_attempts"))),
        right: Box::new(Expr::Literal(Literal::Int("2".to_owned()))),
    };
    let members = vec![
        MachineMember::Counter(CounterDecl {
            comments: Vec::new(),
            description: None,
            name: "delivery_attempts".to_owned(),
            ty: TypeExpr {
                base: BaseType::Int(Some(RangeSpec {
                    lo: Some("0".to_owned()),
                    hi: Some("2".to_owned()),
                })),
                optional: false,
            },
            init: "0".to_owned(),
            span,
        }),
        MachineMember::Transition(TransitionRule {
            comments: Vec::new(),
            description: None,
            bracket_attrs: Vec::new(),
            name: Some("t_receive".to_owned()),
            from: vec!["'Pending'".to_owned()],
            rhs: TransitionRhs::Normal {
                to: TransitionTarget::Tag("'Received'".to_owned()),
                trigger: TransitionTrigger::Port {
                    port: simple_field_path("receive"),
                    err: None,
                },
                guard: Some(attempts_lt_max),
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
            &["'Received'", "'Processed'"],
            TransitionTarget::Tag("'Processed'".to_owned()),
            TransitionTrigger::Port {
                port: simple_field_path("ack"),
                err: None,
            },
            span,
        ),
        simple_transition(
            "t_reject",
            &["'Received'", "'Processed'"],
            TransitionTarget::Tag("'Processed'".to_owned()),
            TransitionTrigger::Port {
                port: simple_field_path("reject"),
                err: None,
            },
            span,
        ),
    ];

    CompMember {
        comments: Vec::new(),
        description: None,
        macro_attrs: Vec::new(),
        bracket_attrs: vec![
            named_attr("per", per.clone()),
            named_attr(
                "states",
                AttrVal::List {
                    items: ["'Pending'", "'Received'", "'Processed'"]
                        .into_iter()
                        .map(|t| AttrVal::Expr(Expr::Literal(Literal::Tag(t.to_owned()))))
                        .collect(),
                    fat_arrow: None,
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

/// Builds the synthesized ports of a `@webhook` component (`receive`, `verify_signature`, `ack`, `reject`).
#[must_use]
pub fn build_webhook_ports(
    name: &str,
    vis: Option<&Visibility>,
    relaxed_by: &[Path],
    has_signature_check: bool,
    has_replay_window: bool,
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

    let mut ports = vec![make_macro_port(MacroPortSpec {
        vis: vis.cloned(),
        compensation: false,
        pure: false,
        reads: vec![simple_field_path(name)],
        external: Vec::new(),
        relaxed_by: relaxed_by.to_vec(),
        name: "receive",
        params: Vec::new(),
        ok_ty: payload_ref_ty.clone(),
        ok_mods: vec![OblMod::Creates(vec![pending_path()])],
        logic_err: vec!["'NoPendingWebhook'"],
        env_err: None,
        span,
    })];

    if has_signature_check || has_replay_window {
        let mut verify_errs = Vec::new();
        if has_signature_check {
            verify_errs.push("'InvalidSignature'");
        }
        if has_replay_window {
            verify_errs.push("'ReplayWindowExpired'");
        }
        ports.push(make_macro_port(MacroPortSpec {
            vis: vis.cloned(),
            compensation: false,
            pure: true,
            reads: Vec::new(),
            external: Vec::new(),
            relaxed_by: relaxed_by.to_vec(),
            name: "verify_signature",
            params: vec![Param {
                name: "payload".to_owned(),
                ty: Some(payload_ref_ty),
                span,
            }],
            ok_ty: void_ty.clone(),
            ok_mods: Vec::new(),
            logic_err: verify_errs,
            env_err: None,
            span,
        }));
    }

    for port_name in ["ack", "reject"] {
        ports.push(make_macro_port(MacroPortSpec {
            vis: vis.cloned(),
            compensation: false,
            pure: false,
            reads: Vec::new(),
            external: vec![simple_path("http_response")],
            relaxed_by: relaxed_by.to_vec(),
            name: port_name,
            params: Vec::new(),
            ok_ty: void_ty.clone(),
            ok_mods: vec![OblMod::DischargesIfActive(vec![pending_path()])],
            logic_err: Vec::new(),
            env_err: Some(vec!["'ClientDisconnected'"]),
            span,
        }));
    }

    ports
}

/// Builds a simple unguarded [`MachineMember::Transition`] with no counter updates.
#[must_use]
pub fn simple_transition(
    name: &str,
    from: &[&str],
    to: TransitionTarget,
    trigger: TransitionTrigger,
    span: Span,
) -> MachineMember {
    MachineMember::Transition(TransitionRule {
        comments: Vec::new(),
        description: None,
        bracket_attrs: Vec::new(),
        name: Some(name.to_owned()),
        from: from.iter().map(|s| (*s).to_owned()).collect(),
        rhs: TransitionRhs::Normal {
            to,
            trigger,
            guard: None,
            updates: Vec::new(),
        },
        span,
    })
}

pub(super) struct MacroPortSpec<'a> {
    pub(super) vis: Option<Visibility>,
    pub(super) compensation: bool,
    pub(super) pure: bool,
    pub(super) reads: Vec<FieldPath>,
    pub(super) external: Vec<Path>,
    pub(super) relaxed_by: Vec<Path>,
    pub(super) name: &'a str,
    pub(super) params: Vec<Param>,
    pub(super) ok_ty: TypeExpr,
    pub(super) ok_mods: Vec<OblMod>,
    pub(super) logic_err: Vec<&'a str>,
    pub(super) env_err: Option<Vec<&'a str>>,
    pub(super) span: Span,
}

#[allow(clippy::too_many_lines)]
pub(super) fn make_macro_port(spec: MacroPortSpec<'_>) -> CompMember {
    let mut bracket_attrs = Vec::new();
    if spec.compensation {
        add_bracket_flag_attr(&mut bracket_attrs, "compensation");
    }
    if spec.pure {
        add_bracket_flag_attr(&mut bracket_attrs, "pure");
    }
    if !spec.reads.is_empty() {
        bracket_attrs.push(named_attr(
            "reads",
            AttrVal::List {
                items: spec
                    .reads
                    .into_iter()
                    .map(|fp| AttrVal::Expr(Expr::FieldPath(fp)))
                    .collect(),
                fat_arrow: None,
            },
        ));
    }
    if !spec.external.is_empty() {
        bracket_attrs.push(named_attr(
            "external",
            AttrVal::List {
                items: spec
                    .external
                    .into_iter()
                    .map(|p| {
                        AttrVal::Expr(Expr::FieldPath(FieldPath {
                            path: p,
                            fields: Vec::new(),
                        }))
                    })
                    .collect(),
                fat_arrow: None,
            },
        ));
    }
    if !spec.relaxed_by.is_empty() {
        bracket_attrs.push(named_attr(
            "relaxed_by",
            AttrVal::List {
                items: spec
                    .relaxed_by
                    .into_iter()
                    .map(|p| {
                        AttrVal::Expr(Expr::FieldPath(FieldPath {
                            path: p,
                            fields: Vec::new(),
                        }))
                    })
                    .collect(),
                fat_arrow: None,
            },
        ));
    }
    let span = spec.span;
    let logic_err = if spec.logic_err.is_empty() {
        None
    } else {
        Some(
            spec.logic_err
                .into_iter()
                .map(|t| OutcomeSpec {
                    tag: t.to_owned(),
                    guard: None,
                    obl_mods: Vec::new(),
                    span,
                })
                .collect(),
        )
    };
    let env_err = spec.env_err.map(|tags| {
        tags.into_iter()
            .map(|t| OutcomeSpec {
                tag: t.to_owned(),
                guard: None,
                obl_mods: Vec::new(),
                span,
            })
            .collect()
    });

    CompMember {
        comments: Vec::new(),
        description: None,
        macro_attrs: Vec::new(),
        bracket_attrs,
        vis: spec.vis,
        kind: CompMemberKind::Port(Box::new(PortDecl {
            name: spec.name.to_owned(),
            params: spec.params,
            body: Some(PortBody {
                requires_comments: Vec::new(),
                requires: None,
                returns_comments: Vec::new(),
                returns: Some(ReturnsBlock {
                    ok_comments: Vec::new(),
                    ok: Some(OkChannel {
                        ty: spec.ok_ty,
                        guard: None,
                        obl_mods: spec.ok_mods,
                        span,
                    }),
                    logic_err_comments: Vec::new(),
                    logic_err,
                    env_err_comments: Vec::new(),
                    env_err,
                    trailing_comments: Vec::new(),
                    span,
                }),
                ensures_comments: Vec::new(),
                ensures: None,
                trailing_comments: Vec::new(),
                span,
            }),
            span,
        })),
        span,
    }
}

/// Construct the lifecycle and port signatures from validated, explicit inputs.
pub(crate) fn webhook_members(
    name: &str,
    vis: Option<&Visibility>,
    per: &AttrVal,
    relaxations: &[Path],
    signed: bool,
    window: bool,
    span: Span,
) -> Vec<CompMember> {
    let mut comp_members = vec![build_webhook_lifecycle_member(vis.cloned(), per, span)];
    comp_members.extend(build_webhook_ports(
        name,
        vis,
        relaxations,
        signed,
        window,
        span,
    ));

    comp_members
}

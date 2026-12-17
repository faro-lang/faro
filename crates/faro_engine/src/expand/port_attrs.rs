//! Port decorator (`@tx_ro`, `@tx_rw`, `@idempotent_external`, `@reconcile_outbox`) and
//! `two_phase_lease` machine expansion helpers for `v0.2`.

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{
    AttrItem, AttrVal, ErrChannel, Expr, FieldPath, MachineMember, MacroAttr, OblMod, Path,
    PatternCall, PortDecl, TransitionRhs, TransitionRule, TransitionTarget, TransitionTrigger,
};

use super::file::FileExpander;
use super::macros::simple_transition;
use super::patterns::{
    add_bracket_flag_attr, add_port_env_err, add_port_ok_obl_mod, append_bracket_list_attr,
    attr_val_as_field_path, attr_val_as_path, attr_val_as_tag, attr_val_simple_word,
    extract_lease_op, find_named, named_attr, positional_field_path, set_bracket_named_attr,
    simple_field_path,
};

impl FileExpander<'_> {
    #[allow(clippy::too_many_lines)]
    pub(super) fn expand_two_phase_lease(
        &mut self,
        pat: &PatternCall,
        machine_name: &str,
        span: Span,
    ) -> Option<(Vec<AttrItem>, Vec<MachineMember>)> {
        let per = find_named(&pat.args, "per")?;
        let stored_in = find_named(&pat.args, "stored_in")?;
        let absent = find_named(&pat.args, "absent")?;
        let reserve = find_named(&pat.args, "reserve")?;
        let commit = find_named(&pat.args, "commit")?;
        let release = find_named(&pat.args, "release")?;
        let ttl_event = find_named(&pat.args, "ttl_event")?;
        let unless_relaxed_by = find_named(&pat.args, "unless_relaxed_by");

        let (reserve_fp, empty_err, dup_err) = extract_lease_op(reserve)?;
        let (commit_fp, expired_err, _) = extract_lease_op(commit)?;
        let release_fp = attr_val_as_field_path(release)?;
        let ttl_ident = attr_val_simple_word(ttl_event)?.to_owned();

        self.record_origin_rule(machine_name, span, "std::patterns::two_phase_lease");

        let absent_tag = attr_val_as_tag(absent).unwrap_or_else(|| "'None'".to_owned());
        let ttl_bracket_attrs = match unless_relaxed_by {
            Some(AttrVal::List { items, .. }) if items.is_empty() => Vec::new(),
            Some(val) => vec![named_attr("unless_relaxed_by", val.clone())],
            None => Vec::new(),
        };
        let transitions = lease_transitions(
            &absent_tag,
            LeaseOperations {
                reserve_fp,
                commit_fp,
                release_fp,
                empty_err,
                dup_err,
                expired_err,
                ttl_ident,
            },
            ttl_bracket_attrs,
            span,
        );
        let attrs = vec![
            named_attr("per", per.clone()),
            named_attr("stored_in", stored_in.clone()),
            named_attr("absent", absent.clone()),
            named_attr("initial", absent.clone()),
        ];
        Some((attrs, transitions))
    }

    pub(super) fn apply_port_macro_attr(
        &mut self,
        comp_name: &str,
        attr: &MacroAttr,
        bracket_attrs: &mut Vec<AttrItem>,
        port: &mut PortDecl,
        span: Span,
    ) {
        let resolved = self.resolve_macro_path(&attr.path);
        let segs: Vec<&str> = resolved.iter().map(String::as_str).collect();
        let args = attr.args.as_deref().unwrap_or(&[]);
        match segs.as_slice() {
            ["tx_ro"] | ["std", "patterns", "tx_ro"] => {
                self.apply_tx_attr(comp_name, args, bracket_attrs, port, span, false);
            }
            ["tx_rw"] | ["std", "patterns", "tx_rw"] => {
                self.apply_tx_attr(comp_name, args, bracket_attrs, port, span, true);
            }
            ["idempotent_external"] | ["std", "patterns", "idempotent_external"] => {
                self.apply_idempotent_external_attr(comp_name, args, bracket_attrs, port, span);
            }
            ["reconcile_outbox"] | ["std", "patterns", "reconcile_outbox"] => {
                self.apply_reconcile_outbox_attr(comp_name, args, bracket_attrs, port, span);
            }
            _ => {
                let code = if self.is_user_macro_path(&attr.path, &resolved) {
                    "E_UNSUPPORTED_USER_MACRO"
                } else {
                    "E_UNKNOWN_MACRO"
                };
                self.diagnostics.push(Diagnostic::error(
                    code,
                    attr.span,
                    format!(
                        "unsupported port decorator macro `@{}` on `{comp_name}.{}`",
                        attr.path.join("::"),
                        port.name
                    ),
                ));
            }
        }
    }

    fn apply_tx_attr(
        &mut self,
        comp_name: &str,
        args: &[AttrItem],
        bracket_attrs: &mut Vec<AttrItem>,
        port: &mut PortDecl,
        span: Span,
        writable: bool,
    ) {
        let (attr_name, rule) = if writable {
            ("@tx_rw", "std::patterns::tx_rw")
        } else {
            ("@tx_ro", "std::patterns::tx_ro")
        };
        let Some(schema_fp) = args.first().and_then(positional_field_path) else {
            self.diagnostics.push(Diagnostic::error(
                "E_ATTR_TYPE",
                span,
                format!(
                    "`{attr_name}` on `{comp_name}.{}` requires a `db.schema` path",
                    port.name
                ),
            ));
            return;
        };
        if let Some(env_tag) = find_named(args, "env_err").and_then(attr_val_as_tag) {
            add_port_env_err(port, env_tag, span);
        }
        let schema_val = AttrVal::Expr(Expr::FieldPath(schema_fp.clone()));
        append_bracket_list_attr(bracket_attrs, "reads", vec![schema_val.clone()]);
        if writable {
            append_bracket_list_attr(bracket_attrs, "writes", vec![schema_val]);
            if let Some(lock_path) = find_named(args, "lock").and_then(attr_val_as_path) {
                let lock_val = AttrVal::Expr(Expr::FieldPath(FieldPath {
                    path: lock_path,
                    fields: Vec::new(),
                }));
                append_bracket_list_attr(bracket_attrs, "acquires", vec![lock_val.clone()]);
                append_bracket_list_attr(bracket_attrs, "releases", vec![lock_val]);
            }
        }
        if let Some(ds_path) = self.resolve_schema_ds(&schema_fp) {
            set_bracket_named_attr(
                bracket_attrs,
                "atomic",
                AttrVal::Expr(Expr::Call {
                    callee: simple_field_path("db_txn"),
                    args: vec![AttrItem::Positional(AttrVal::Expr(Expr::FieldPath(
                        FieldPath {
                            path: ds_path,
                            fields: Vec::new(),
                        },
                    )))],
                }),
            );
        }
        self.record_port_origin(comp_name, &port.name, span, rule);
    }

    fn apply_idempotent_external_attr(
        &mut self,
        comp_name: &str,
        args: &[AttrItem],
        bracket_attrs: &mut Vec<AttrItem>,
        port: &mut PortDecl,
        span: Span,
    ) {
        if let Some(env_tag) = find_named(args, "env_err").and_then(attr_val_as_tag) {
            add_port_env_err(port, env_tag, span);
        }
        if let Some(psp) = find_named(args, "psp").and_then(attr_val_as_path) {
            append_bracket_list_attr(
                bracket_attrs,
                "external",
                vec![AttrVal::Expr(Expr::FieldPath(FieldPath {
                    path: psp,
                    fields: Vec::new(),
                }))],
            );
        }
        if let Some(writes) = find_named(args, "writes").and_then(attr_val_as_field_path) {
            append_bracket_list_attr(
                bracket_attrs,
                "writes",
                vec![AttrVal::Expr(Expr::FieldPath(writes))],
            );
        }
        set_bracket_named_attr(
            bracket_attrs,
            "atomic",
            AttrVal::Expr(Expr::FieldPath(simple_field_path("none"))),
        );
        if let Some(idem_key) = find_named(args, "idem_key") {
            set_bracket_named_attr(bracket_attrs, "idempotent_by", idem_key.clone());
        }
        if let Some(env_from) = find_named(args, "env_from") {
            set_bracket_named_attr(bracket_attrs, "env_from", env_from.clone());
        }
        if let Some(relaxed_by) = find_named(args, "relaxed_by") {
            let items = match relaxed_by {
                AttrVal::List { items, .. } => items.clone(),
                other => vec![other.clone()],
            };
            append_bracket_list_attr(bracket_attrs, "relaxed_by", items);
        }
        self.record_port_origin(
            comp_name,
            &port.name,
            span,
            "std::patterns::idempotent_external",
        );
    }

    fn apply_reconcile_outbox_attr(
        &mut self,
        comp_name: &str,
        args: &[AttrItem],
        bracket_attrs: &mut Vec<AttrItem>,
        port: &mut PortDecl,
        span: Span,
    ) {
        add_bracket_flag_attr(bracket_attrs, "compensation");
        if let Some(table) = find_named(args, "table").and_then(attr_val_as_field_path) {
            append_bracket_list_attr(
                bracket_attrs,
                "writes",
                vec![AttrVal::Expr(Expr::FieldPath(table.clone()))],
            );
            if let Some(ds_path) = self.resolve_schema_ds(&table) {
                set_bracket_named_attr(
                    bracket_attrs,
                    "atomic",
                    AttrVal::Expr(Expr::Call {
                        callee: simple_field_path("db_txn"),
                        args: vec![AttrItem::Positional(AttrVal::Expr(Expr::FieldPath(
                            FieldPath {
                                path: ds_path,
                                fields: Vec::new(),
                            },
                        )))],
                    }),
                );
            }
        } else {
            self.diagnostics.push(Diagnostic::error(
                "E_ATTR_TYPE",
                span,
                format!(
                    "`@reconcile_outbox` on `{comp_name}.{}` requires `table:`",
                    port.name
                ),
            ));
        }
        if let Some(lock_path) = find_named(args, "lock").and_then(attr_val_as_path) {
            let lock_val = AttrVal::Expr(Expr::FieldPath(FieldPath {
                path: lock_path,
                fields: Vec::new(),
            }));
            append_bracket_list_attr(bracket_attrs, "acquires", vec![lock_val.clone()]);
            append_bracket_list_attr(bracket_attrs, "releases", vec![lock_val]);
        }
        if let Some(relaxed_by) = find_named(args, "relaxed_by") {
            let items = match relaxed_by {
                AttrVal::List { items, .. } => items.clone(),
                other => vec![other.clone()],
            };
            append_bracket_list_attr(bracket_attrs, "relaxed_by", items);
        }
        if let Some(AttrVal::List {
            items,
            fat_arrow: Some(to),
        }) = find_named(args, "transforms")
        {
            let from: Vec<Path> = items.iter().filter_map(attr_val_as_path).collect();
            add_port_ok_obl_mod(
                port,
                OblMod::Transforms {
                    from,
                    to: to.clone(),
                },
                span,
            );
        }
        self.record_port_origin(
            comp_name,
            &port.name,
            span,
            "std::patterns::reconcile_outbox",
        );
    }
}

/// Fully selected operation operands for a lease machine.
pub(crate) struct LeaseOperations {
    /// Reservation operation.
    pub reserve_fp: FieldPath,
    /// Commit operation.
    pub commit_fp: FieldPath,
    /// Release operation.
    pub release_fp: FieldPath,
    /// Empty-reservation logic error.
    pub empty_err: Option<String>,
    /// Duplicate-reservation logic error.
    pub dup_err: Option<String>,
    /// Expired-commit logic error.
    pub expired_err: Option<String>,
    /// Expiration timer.
    pub ttl_ident: String,
}
/// Build lease transitions independently from the invocation grammar.
pub(crate) fn lease_transitions(
    absent_tag: &str,
    ops: LeaseOperations,
    ttl_bracket_attrs: Vec<AttrItem>,
    span: Span,
) -> Vec<MachineMember> {
    let LeaseOperations {
        reserve_fp,
        commit_fp,
        release_fp,
        empty_err,
        dup_err,
        expired_err,
        ttl_ident,
    } = ops;
    let active_states = ["'Held'", "'Committed'", "'Released'", "'Expired'"];
    let mut transitions = vec![simple_transition(
        "t_reserve",
        &[absent_tag],
        TransitionTarget::Tag("'Held'".to_owned()),
        TransitionTrigger::Port {
            port: reserve_fp.clone(),
            err: None,
        },
        span,
    )];
    if let Some(empty_tag) = empty_err {
        transitions.push(simple_transition(
            "t_reserve_empty",
            &[absent_tag],
            TransitionTarget::SelfState,
            TransitionTrigger::Port {
                port: reserve_fp.clone(),
                err: Some((ErrChannel::LogicErr, empty_tag)),
            },
            span,
        ));
    }
    if let Some(dup_tag) = dup_err {
        transitions.push(simple_transition(
            "t_reserve_dup",
            &active_states,
            TransitionTarget::SelfState,
            TransitionTrigger::Port {
                port: reserve_fp,
                err: Some((ErrChannel::LogicErr, dup_tag)),
            },
            span,
        ));
    }
    transitions.push(simple_transition(
        "t_commit",
        &["'Held'"],
        TransitionTarget::Tag("'Committed'".to_owned()),
        TransitionTrigger::Port {
            port: commit_fp.clone(),
            err: None,
        },
        span,
    ));
    if let Some(exp_tag) = expired_err {
        transitions.push(simple_transition(
            "t_commit_expired",
            &["'Held'"],
            TransitionTarget::Tag("'Expired'".to_owned()),
            TransitionTrigger::Port {
                port: commit_fp,
                err: Some((ErrChannel::LogicErr, exp_tag)),
            },
            span,
        ));
    }
    transitions.push(MachineMember::Transition(TransitionRule {
        comments: Vec::new(),
        description: None,
        bracket_attrs: ttl_bracket_attrs,
        name: Some("t_ttl_expire".to_owned()),
        from: vec!["'Held'".to_owned()],
        rhs: TransitionRhs::Normal {
            to: TransitionTarget::Tag("'Expired'".to_owned()),
            trigger: TransitionTrigger::Timer(ttl_ident),
            guard: None,
            updates: Vec::new(),
        },
        span,
    }));
    transitions.push(simple_transition(
        "t_release",
        &active_states,
        TransitionTarget::Tag("'Released'".to_owned()),
        TransitionTrigger::Port {
            port: release_fp,
            err: None,
        },
        span,
    ));

    transitions
}

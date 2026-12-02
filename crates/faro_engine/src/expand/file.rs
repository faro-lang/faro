//! Per-file expansion walker for invariants, components, machines, ports, and macros.

use std::collections::BTreeMap;

use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{
    AssumesSpec, AtomicSpec, Attr, AttrItem, AttrKey, AttrVal, CompMember, CompMemberKind,
    ComponentDecl, Effect, Expr, File, ImportTail, InvariantBody, InvariantDecl, ListValSuffix,
    MachineDecl, MachineKind, MachineMember, MacroCall, NamedAttrDecl, Path, PatternCall,
    PortBodyItem, PortClause, PortDecl, TopEntry, TopEntryKind, TransitionKind, TransitionRule,
    TransitionTarget, TypeDecl, TypeRhs, ViaKind,
};

use super::macro_validate::{validate_m1_assumptions, validate_macro_signature};
use super::macros::{
    build_bus_lifecycle, build_bus_ports, build_no_silent_drop_entry, build_webhook_lifecycle,
    build_webhook_ports, extract_bus_message_config, extract_http_webhook_config, named_attr,
    simple_transition, synth_entry,
};
use super::patterns::{
    add_effects, add_env_tag, attr_val_as_path, attr_val_as_paths, attr_val_as_ref,
    attr_val_as_tag, expand_bounded_counter, expand_conservation_table,
    expand_no_active_obligations, expand_require_states, expand_stutter_on_err, extract_lease_op,
    find_named, positional_path, set_atomic, simple_ref, with_tag,
};
use super::{BUS_MESSAGE_SIG, HTTP_WEBHOOK_SIG, OriginSpan, macro_library_rule};

pub(super) struct FileExpander<'a> {
    namespace: &'a str,
    rel_path: &'a str,
    all_schema_datastores: &'a BTreeMap<(String, String), Path>,
    ns_aliases: BTreeMap<String, String>,
    imported_schemas: BTreeMap<String, (String, String)>,
    pub(super) origins: BTreeMap<String, OriginSpan>,
    pub(super) diagnostics: Vec<Diagnostic>,
}

impl<'a> FileExpander<'a> {
    pub(super) fn new(
        namespace: &'a str,
        rel_path: &'a str,
        file: &File,
        all_schema_datastores: &'a BTreeMap<(String, String), Path>,
    ) -> Self {
        let mut ns_aliases = BTreeMap::new();
        let mut imported_schemas = BTreeMap::new();
        for entry in &file.entries {
            if let TopEntryKind::Import(imp) = &entry.kind {
                let target_ns = imp.path.segments.join("::");
                match &imp.tail {
                    ImportTail::Plain => {
                        if let Some(last) = imp.path.segments.last() {
                            ns_aliases.insert(last.clone(), target_ns);
                        }
                    }
                    ImportTail::Alias(alias) => {
                        ns_aliases.insert(alias.clone(), target_ns);
                    }
                    ImportTail::Group(items) => {
                        for item in items {
                            let local = item.alias.as_ref().unwrap_or(&item.name);
                            imported_schemas
                                .insert(local.clone(), (target_ns.clone(), item.name.clone()));
                        }
                    }
                }
            }
        }
        Self {
            namespace,
            rel_path,
            all_schema_datastores,
            ns_aliases,
            imported_schemas,
            origins: BTreeMap::new(),
            diagnostics: Vec::new(),
        }
    }

    pub(super) fn expand_file(&mut self, file: &File) -> File {
        let mut out = file.clone();
        let mut new_entries = Vec::new();
        for entry in &file.entries {
            match &entry.kind {
                TopEntryKind::Invariant(inv) => {
                    let mut cloned = entry.clone();
                    cloned.kind = TopEntryKind::Invariant(self.expand_invariant(inv, entry.span));
                    new_entries.push(cloned);
                }
                TopEntryKind::Component(comp) => {
                    let mut cloned = entry.clone();
                    cloned.kind = TopEntryKind::Component(self.expand_component(comp, entry.span));
                    new_entries.push(cloned);
                }
                TopEntryKind::Macro(mac) => {
                    new_entries.extend(self.expand_top_macro(entry, mac));
                }
                _ => new_entries.push(entry.clone()),
            }
        }
        out.entries = new_entries;
        out
    }

    fn expand_invariant(&mut self, inv: &InvariantDecl, span: Span) -> InvariantDecl {
        let mut out = inv.clone();
        if let InvariantBody::Pattern(pat) = &inv.body
            && let Some((expr, rule)) = self.expand_prop_pattern(pat, span)
        {
            self.origins.insert(
                format!("{}::{}", self.namespace, inv.name),
                OriginSpan {
                    namespace: self.namespace.to_owned(),
                    rel_path: self.rel_path.to_owned(),
                    callsite_name: inv.name.clone(),
                    callsite_span: span,
                    library_rule: rule,
                },
            );
            out.body = InvariantBody::Expr(expr);
        }
        out
    }

    fn expand_prop_pattern(
        &mut self,
        pat: &PatternCall,
        span: Span,
    ) -> Option<(Expr, &'static str)> {
        let name = pat.path.segments.last()?.as_str();
        let (expanded, rule) = match name {
            "bounded_counter" => (expand_bounded_counter(pat), "std::props::bounded_counter"),
            "no_active_obligations" => (
                expand_no_active_obligations(pat),
                "std::props::no_active_obligations",
            ),
            "require_states" => (expand_require_states(pat), "std::props::require_states"),
            "conservation_table" => (
                expand_conservation_table(pat),
                "std::props::conservation_table",
            ),
            other => {
                self.diagnostics.push(Diagnostic::error(
                    "E_UNKNOWN_PATTERN",
                    span,
                    format!("unknown invariant property pattern `{other}`"),
                ));
                return None;
            }
        };
        if let Some(expr) = expanded {
            Some((expr, rule))
        } else {
            self.diagnostics.push(Diagnostic::error(
                "E_ATTR_TYPE",
                span,
                format!("malformed arguments for property pattern `{name}`"),
            ));
            None
        }
    }

    fn expand_component(&mut self, comp: &ComponentDecl, span: Span) -> ComponentDecl {
        let mut out = comp.clone();
        let mut new_members = Vec::new();
        for member in &comp.members {
            let mut m = member.clone();
            match &mut m.kind {
                CompMemberKind::Machine(machine) => {
                    self.expand_machine(machine, span);
                }
                CompMemberKind::Port(port) => {
                    let attrs = std::mem::take(&mut m.attrs);
                    for attr in attrs {
                        if !self.apply_port_attr(&comp.name, &attr, port, span) {
                            m.attrs.push(attr);
                        }
                    }
                }
                CompMemberKind::Macro(mac) => {
                    self.diagnostics.push(Diagnostic::error(
                        "UNKNOWN_LIB",
                        span,
                        format!(
                            "unimplemented component macro `{}! {}`",
                            mac.path.segments.join("::"),
                            mac.name
                        ),
                    ));
                }
            }
            new_members.push(m);
        }
        out.members = new_members;
        out
    }

    fn expand_machine(&mut self, machine: &mut MachineDecl, span: Span) {
        match &mut machine.kind {
            MachineKind::Pattern(pat) => {
                let name = pat.path.segments.last().map_or("", String::as_str);
                if name == "two_phase_lease" {
                    if let Some(inline) = self.expand_two_phase_lease(pat, &machine.name, span) {
                        machine.kind = inline;
                    } else {
                        self.diagnostics.push(Diagnostic::error(
                            "E_ATTR_TYPE",
                            span,
                            format!(
                                "malformed arguments for machine pattern `two_phase_lease` on `{}`",
                                machine.name
                            ),
                        ));
                    }
                } else {
                    self.diagnostics.push(Diagnostic::error(
                        "E_UNKNOWN_PATTERN",
                        span,
                        format!("unknown machine pattern `{name}`"),
                    ));
                }
            }
            MachineKind::Inline { members, .. } => {
                let mut expanded = Vec::new();
                for member in members.drain(..) {
                    if let MachineMember::Attr(attr) = &member
                        && attr.path.last().is_some_and(|s| s == "stutter_on_err")
                    {
                        self.origins.insert(
                            format!("{}::{}::stutter_on_err", self.namespace, machine.name),
                            OriginSpan {
                                namespace: self.namespace.to_owned(),
                                rel_path: self.rel_path.to_owned(),
                                callsite_name: machine.name.clone(),
                                callsite_span: span,
                                library_rule: "std::patterns::stutter_on_err",
                            },
                        );
                        expanded.extend(expand_stutter_on_err(attr));
                    } else {
                        expanded.push(member);
                    }
                }
                *members = expanded;
            }
        }
    }

    fn expand_two_phase_lease(
        &mut self,
        pat: &PatternCall,
        machine_name: &str,
        span: Span,
    ) -> Option<MachineKind> {
        let partition = find_named(&pat.args, "partition")?;
        let stored_in = find_named(&pat.args, "stored_in")?;
        let absent = find_named(&pat.args, "absent")?;
        let reserve = find_named(&pat.args, "reserve")?;
        let commit = find_named(&pat.args, "commit")?;
        let release = find_named(&pat.args, "release")?;
        let ttl_event = find_named(&pat.args, "ttl_event")?;
        let inhibited_under = find_named(&pat.args, "inhibited_under")?;

        let (reserve_ref, empty_err, dup_err) = extract_lease_op(reserve)?;
        let (commit_ref, expired_err, _) = extract_lease_op(commit)?;
        let release_ref = attr_val_as_ref(release)?;
        let ttl_ref = attr_val_as_ref(ttl_event)?;
        let inhib_paths = attr_val_as_paths(inhibited_under);

        self.origins.insert(
            format!("{}::{machine_name}", self.namespace),
            OriginSpan {
                namespace: self.namespace.to_owned(),
                rel_path: self.rel_path.to_owned(),
                callsite_name: machine_name.to_owned(),
                callsite_span: span,
                library_rule: "std::patterns::two_phase_lease",
            },
        );

        let absent_tag = attr_val_as_tag(absent).unwrap_or_else(|| "'None'".to_owned());
        let active_states = ["'Held'", "'Committed'", "'Released'", "'Expired'"];
        let mut transitions = vec![simple_transition(
            "t_reserve",
            &[absent_tag.as_str()],
            TransitionTarget::Tag("'Held'".to_owned()),
            ViaKind::Normal,
            reserve_ref.clone(),
        )];
        if let Some(empty_tag) = empty_err {
            transitions.push(simple_transition(
                "t_reserve_empty",
                &[absent_tag.as_str()],
                TransitionTarget::SelfState,
                ViaKind::Err,
                with_tag(&reserve_ref, &empty_tag),
            ));
        }
        if let Some(dup_tag) = dup_err {
            transitions.push(simple_transition(
                "t_reserve_dup",
                &active_states,
                TransitionTarget::SelfState,
                ViaKind::Err,
                with_tag(&reserve_ref, &dup_tag),
            ));
        }
        transitions.push(simple_transition(
            "t_commit",
            &["'Held'"],
            TransitionTarget::Tag("'Committed'".to_owned()),
            ViaKind::Normal,
            commit_ref.clone(),
        ));
        if let Some(exp_tag) = expired_err {
            transitions.push(simple_transition(
                "t_commit_expired",
                &["'Held'"],
                TransitionTarget::Tag("'Expired'".to_owned()),
                ViaKind::Err,
                with_tag(&commit_ref, &exp_tag),
            ));
        }
        transitions.push(MachineMember::Transition(TransitionRule {
            name: Some("t_ttl_expire".to_owned()),
            from: vec!["'Held'".to_owned()],
            kind: TransitionKind::Normal {
                to: TransitionTarget::Tag("'Expired'".to_owned()),
                via_kind: ViaKind::AutoEnv,
                via: ttl_ref,
                guard: None,
                deltas: Vec::new(),
                inhibited_under: inhib_paths,
            },
        }));
        transitions.push(simple_transition(
            "t_release",
            &active_states,
            TransitionTarget::Tag("'Released'".to_owned()),
            ViaKind::Normal,
            release_ref,
        ));

        Some(MachineKind::Inline {
            attrs: vec![
                named_attr("partition", partition.clone()),
                named_attr("stored_in", stored_in.clone()),
                named_attr("absent", absent.clone()),
                named_attr("initial", absent.clone()),
            ],
            members: transitions,
        })
    }

    fn record_port_origin(
        &mut self,
        comp_name: &str,
        port_name: &str,
        span: Span,
        library_rule: &'static str,
    ) {
        self.origins.insert(
            format!("{}::{comp_name}.{port_name}", self.namespace),
            OriginSpan {
                namespace: self.namespace.to_owned(),
                rel_path: self.rel_path.to_owned(),
                callsite_name: format!("{comp_name}.{port_name}"),
                callsite_span: span,
                library_rule,
            },
        );
    }

    fn apply_port_attr(
        &mut self,
        comp_name: &str,
        attr: &Attr,
        port: &mut PortDecl,
        span: Span,
    ) -> bool {
        let name = attr.path.last().map_or("", String::as_str);
        let args = attr.args.as_deref().unwrap_or(&[]);
        match name {
            "tx_ro" => {
                self.apply_tx_attr(comp_name, args, port, span, false);
                true
            }
            "tx_rw" => {
                self.apply_tx_attr(comp_name, args, port, span, true);
                true
            }
            "idempotent_external" => {
                self.apply_idempotent_external_attr(comp_name, args, port, span);
                true
            }
            "reconcile_outbox" => {
                self.apply_reconcile_outbox_attr(comp_name, args, port, span);
                true
            }
            _ => false,
        }
    }

    fn apply_tx_attr(
        &mut self,
        comp_name: &str,
        args: &[AttrItem],
        port: &mut PortDecl,
        span: Span,
        writable: bool,
    ) {
        let (attr_name, rule) = if writable {
            ("@tx_rw", "std::patterns::tx_rw")
        } else {
            ("@tx_ro", "std::patterns::tx_ro")
        };
        let Some(schema) = args.first().and_then(positional_path) else {
            self.diagnostics.push(Diagnostic::error(
                "E_ATTR_TYPE",
                span,
                format!(
                    "`{attr_name}` on `{comp_name}.{}` requires a schema path",
                    port.name
                ),
            ));
            return;
        };
        if let Some(env_tag) = find_named(args, "env").and_then(attr_val_as_tag) {
            add_env_tag(&mut port.tail.clauses, env_tag);
        }
        let mut effs = vec![Effect::Reads(schema.clone())];
        if writable {
            effs.push(Effect::Writes(schema.clone()));
            if let Some(lock) = find_named(args, "lock").and_then(attr_val_as_path) {
                effs.push(Effect::Acquires(lock.clone()));
                effs.push(Effect::Releases(lock));
            }
        }
        add_effects(&mut port.tail.clauses, effs);
        if let Some(ds) = self.resolve_schema_ds(&schema) {
            set_atomic(&mut port.tail.clauses, AtomicSpec::DbTxn(ds));
        }
        self.record_port_origin(comp_name, &port.name, span, rule);
    }

    fn apply_idempotent_external_attr(
        &mut self,
        comp_name: &str,
        args: &[AttrItem],
        port: &mut PortDecl,
        span: Span,
    ) {
        if let Some(env_tag) = find_named(args, "env").and_then(attr_val_as_tag) {
            add_env_tag(&mut port.tail.clauses, env_tag);
        }
        let mut effs = Vec::new();
        if let Some(psp) = find_named(args, "psp").and_then(attr_val_as_path) {
            effs.push(Effect::External(psp));
        }
        if let Some(writes) = find_named(args, "writes").and_then(attr_val_as_path) {
            effs.push(Effect::Writes(writes));
        }
        add_effects(&mut port.tail.clauses, effs);
        set_atomic(&mut port.tail.clauses, AtomicSpec::None);
        let mut idem_attrs = Vec::new();
        if let Some(key) = find_named(args, "idem_key") {
            idem_attrs.push(AttrItem::Named {
                key: AttrKey::Word("key".to_owned()),
                value: key.clone(),
            });
        }
        if let Some(assumes) = find_named(args, "assumes") {
            idem_attrs.push(AttrItem::Named {
                key: AttrKey::Word("assumes".to_owned()),
                value: assumes.clone(),
            });
        }
        port.tail.clauses.push(PortClause::Idempotent(idem_attrs));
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
        port: &mut PortDecl,
        span: Span,
    ) {
        port.compensation = true;
        let mut effs = Vec::new();
        if let Some(table) = find_named(args, "table").and_then(attr_val_as_path) {
            effs.push(Effect::Writes(table.clone()));
            if let Some(ds) = self.resolve_schema_ds(&table) {
                set_atomic(&mut port.tail.clauses, AtomicSpec::DbTxn(ds));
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
        if let Some(lock) = find_named(args, "lock").and_then(attr_val_as_path) {
            effs.push(Effect::Acquires(lock.clone()));
            effs.push(Effect::Releases(lock));
        }
        add_effects(&mut port.tail.clauses, effs);
        let body = port.tail.body.get_or_insert_with(Vec::new);
        if let Some(assumes) = find_named(args, "assumes") {
            body.push(PortBodyItem::Assumes(AssumesSpec::List(attr_val_as_paths(
                assumes,
            ))));
        }
        if let Some(AttrVal::List {
            items,
            suffix: Some(ListValSuffix::FatArrow(to)),
        }) = find_named(args, "transforms")
        {
            let from: Vec<Path> = items.iter().filter_map(attr_val_as_path).collect();
            body.push(PortBodyItem::TransformsOnOk {
                from,
                to: to.clone(),
            });
        }
        self.record_port_origin(
            comp_name,
            &port.name,
            span,
            "std::patterns::reconcile_outbox",
        );
    }

    fn resolve_schema_ds(&self, schema: &Path) -> Option<Path> {
        let (target_ns, schema_name) = if schema.segments.len() == 1 {
            let name = &schema.segments[0];
            if self
                .all_schema_datastores
                .contains_key(&(self.namespace.to_owned(), name.clone()))
            {
                (self.namespace.to_owned(), name.clone())
            } else if let Some((ins, iname)) = self.imported_schemas.get(name) {
                (ins.clone(), iname.clone())
            } else {
                return None;
            }
        } else {
            let prefix = schema.segments[..schema.segments.len() - 1].join("::");
            let name = schema.segments.last()?.clone();
            let ns = self.ns_aliases.get(&prefix).cloned().unwrap_or(prefix);
            (ns, name)
        };
        let ds = self
            .all_schema_datastores
            .get(&(target_ns.clone(), schema_name))?;
        if target_ns == self.namespace || ds.segments.len() > 1 {
            Some(ds.clone())
        } else {
            let mut segments: Vec<String> = target_ns.split("::").map(str::to_owned).collect();
            segments.extend(ds.segments.iter().cloned());
            Some(Path { segments })
        }
    }

    fn expand_top_macro(&mut self, entry: &TopEntry, mac: &MacroCall) -> Vec<TopEntry> {
        match macro_library_rule(&mac.path) {
            Some("std::bus::message") => return self.expand_bus_message(entry, mac),
            Some("std::http::webhook") => return self.expand_http_webhook(entry, mac),
            _ => {}
        }
        let segs: Vec<&str> = mac.path.segments.iter().map(String::as_str).collect();
        if matches!(
            segs.as_slice(),
            ["schedule" | "ttl_cache"]
                | ["std", "cron", "schedule"]
                | ["std", "cache", "ttl_cache"]
        ) {
            self.diagnostics.push(Diagnostic::error(
                "UNKNOWN_LIB",
                entry.span,
                format!(
                    "UNKNOWN(lib_unimplemented): `{}` is not implemented in v0.1",
                    mac.path.segments.join("::")
                ),
            ));
            return vec![entry.clone()];
        }
        self.diagnostics.push(Diagnostic::error(
            "E_UNKNOWN_MACRO",
            entry.span,
            format!("unknown macro `{}`", mac.path.segments.join("::")),
        ));
        vec![entry.clone()]
    }

    fn expand_bus_message(&mut self, entry: &TopEntry, mac: &MacroCall) -> Vec<TopEntry> {
        validate_macro_signature(&BUS_MESSAGE_SIG, mac, entry.span, &mut self.diagnostics);
        let cfg = extract_bus_message_config(mac);

        let vis = entry.vis.clone();
        let origin = OriginSpan {
            namespace: self.namespace.to_owned(),
            rel_path: self.rel_path.to_owned(),
            callsite_name: mac.name.clone(),
            callsite_span: entry.span,
            library_rule: "std::bus::message",
        };
        let mut out = Vec::new();

        let payload_name = format!("{}::Payload", mac.name);
        self.record_origin(&payload_name, &origin);
        out.push(synth_entry(
            vis.clone(),
            TopEntryKind::Type(TypeDecl {
                name: payload_name,
                rhs: TypeRhs::Alias(cfg.payload_ty),
                description: None,
            }),
            entry.span,
        ));

        let pending_name = format!("{}::Pending", mac.name);
        if !cfg.terminal {
            self.record_origin(&pending_name, &origin);
            out.push(synth_entry(
                vis.clone(),
                TopEntryKind::Obligation(NamedAttrDecl {
                    name: pending_name,
                    attrs: vec![named_attr(
                        "scope",
                        AttrVal::Expr(Expr::Ref(simple_ref("partition"))),
                    )],
                    description: None,
                }),
                entry.span,
            ));

            let no_drop_name = format!("{}::NoSilentDrop", mac.name);
            self.record_origin(&no_drop_name, &origin);
            out.push(build_no_silent_drop_entry(
                vis.clone(),
                &mac.name,
                no_drop_name,
                entry.span,
            ));
        }

        let lifecycle_name = format!("{}::Lifecycle", mac.name);
        self.record_origin(&lifecycle_name, &origin);
        self.record_origin(&mac.name, &origin);

        let mut comp_members = vec![CompMember {
            comments: Vec::new(),
            attrs: Vec::new(),
            vis: vis.clone(),
            kind: CompMemberKind::Machine(build_bus_lifecycle(
                &lifecycle_name,
                &cfg.partition,
                &cfg.max_attempts,
                cfg.terminal,
            )),
            span: entry.span,
        }];
        comp_members.extend(build_bus_ports(
            &mac.name,
            vis.as_ref(),
            &cfg.caller_assumes,
            cfg.terminal,
        ));

        validate_m1_assumptions(
            &cfg.caller_assumes,
            &comp_members,
            entry.span,
            &mut self.diagnostics,
        );

        out.push(TopEntry {
            comments: entry.comments.clone(),
            attrs: Vec::new(),
            vis,
            kind: TopEntryKind::Component(ComponentDecl {
                name: mac.name.clone(),
                deps: Vec::new(),
                async_deps: Vec::new(),
                modifies: Vec::new(),
                description: cfg.desc,
                members: comp_members,
            }),
            span: entry.span,
        });
        out
    }

    fn expand_http_webhook(&mut self, entry: &TopEntry, mac: &MacroCall) -> Vec<TopEntry> {
        validate_macro_signature(&HTTP_WEBHOOK_SIG, mac, entry.span, &mut self.diagnostics);
        let cfg = extract_http_webhook_config(mac);

        let vis = entry.vis.clone();
        let origin = OriginSpan {
            namespace: self.namespace.to_owned(),
            rel_path: self.rel_path.to_owned(),
            callsite_name: mac.name.clone(),
            callsite_span: entry.span,
            library_rule: "std::http::webhook",
        };
        let mut out = Vec::new();

        let payload_name = format!("{}::Payload", mac.name);
        self.record_origin(&payload_name, &origin);
        out.push(synth_entry(
            vis.clone(),
            TopEntryKind::Type(TypeDecl {
                name: payload_name,
                rhs: TypeRhs::Alias(cfg.payload_ty),
                description: None,
            }),
            entry.span,
        ));

        let pending_name = format!("{}::Pending", mac.name);
        self.record_origin(&pending_name, &origin);
        out.push(synth_entry(
            vis.clone(),
            TopEntryKind::Obligation(NamedAttrDecl {
                name: pending_name,
                attrs: vec![named_attr(
                    "scope",
                    AttrVal::Expr(Expr::Ref(simple_ref("partition"))),
                )],
                description: None,
            }),
            entry.span,
        ));

        let no_drop_name = format!("{}::NoSilentDrop", mac.name);
        self.record_origin(&no_drop_name, &origin);
        out.push(build_no_silent_drop_entry(
            vis.clone(),
            &mac.name,
            no_drop_name,
            entry.span,
        ));

        let lifecycle_name = format!("{}::Lifecycle", mac.name);
        self.record_origin(&lifecycle_name, &origin);
        self.record_origin(&mac.name, &origin);

        let mut comp_members = vec![CompMember {
            comments: Vec::new(),
            attrs: Vec::new(),
            vis: vis.clone(),
            kind: CompMemberKind::Machine(build_webhook_lifecycle(&lifecycle_name, &cfg.partition)),
            span: entry.span,
        }];
        comp_members.extend(build_webhook_ports(
            &mac.name,
            vis.as_ref(),
            &cfg.caller_assumes,
            cfg.has_signature_check,
            cfg.has_replay_window,
        ));

        validate_m1_assumptions(
            &cfg.caller_assumes,
            &comp_members,
            entry.span,
            &mut self.diagnostics,
        );

        out.push(TopEntry {
            comments: entry.comments.clone(),
            attrs: Vec::new(),
            vis,
            kind: TopEntryKind::Component(ComponentDecl {
                name: mac.name.clone(),
                deps: Vec::new(),
                async_deps: Vec::new(),
                modifies: Vec::new(),
                description: cfg.desc,
                members: comp_members,
            }),
            span: entry.span,
        });
        out
    }

    fn record_origin(&mut self, sym: &str, origin: &OriginSpan) {
        self.origins
            .insert(format!("{}::{sym}", self.namespace), origin.clone());
    }
}

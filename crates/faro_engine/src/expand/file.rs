//! Per-file `.faro` v0.2 expansion walker for invariants, components, machines, ports, and
//! generic `@Path` decorator / generator macros (`03` §7).

use std::collections::BTreeMap;

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{
    AttrItem, AttrVal, CompMemberKind, ComponentDecl, Expr, FieldPath, File, ImportTail,
    InvariantBody, InvariantDecl, MachineDecl, MachineTail, MacroDecl, NamedDecl, Path,
    PatternCall, TopEntry, TopEntryKind, TypeDecl, TypeRhs,
};

use super::macro_validate::{validate_m1_relaxations, validate_macro_signature};
use super::macros::{
    build_no_silent_drop_entry, build_webhook_lifecycle_member, build_webhook_ports,
    extract_http_webhook_config, synth_entry,
};
use super::macros_bus::{build_bus_lifecycle_member, build_bus_ports, extract_bus_message_config};
use super::patterns::{
    expand_bounded_counter, expand_conservation_table, expand_no_active_obligations,
    expand_require_states_args, named_attr, simple_field_path,
};
use super::{BUS_MESSAGE_SIG, HTTP_WEBHOOK_SIG, OriginSpan, macro_library_rule};

/// Per-file expansion state for lowering built-in `v0.2` library constructs onto Core Kernel AST.
pub struct FileExpander<'a> {
    namespace: &'a str,
    rel_path: &'a str,
    all_schema_datastores: &'a BTreeMap<(String, String), Path>,
    ns_aliases: BTreeMap<String, String>,
    use_bindings: BTreeMap<String, Vec<String>>,
    /// Synthesized provenance records keyed by `"Namespace::Target"`.
    pub origins: BTreeMap<String, OriginSpan>,
    /// Diagnostics emitted during expansion of this file.
    pub diagnostics: Vec<Diagnostic>,
}

impl<'a> FileExpander<'a> {
    /// Initializes a [`FileExpander`] by collecting `import` aliases and `use` bindings in `file`.
    #[must_use]
    pub fn new(
        namespace: &'a str,
        rel_path: &'a str,
        file: &File,
        all_schema_datastores: &'a BTreeMap<(String, String), Path>,
    ) -> Self {
        let mut ns_aliases = BTreeMap::new();
        let mut use_bindings = BTreeMap::new();
        for entry in &file.entries {
            match &entry.kind {
                TopEntryKind::Import(imp) => {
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
                        ImportTail::Group(_) => {}
                    }
                }
                TopEntryKind::Use(spec) => match &spec.tail {
                    ImportTail::Plain => {
                        if let Some(last) = spec.path.segments.last() {
                            use_bindings.insert(last.clone(), spec.path.segments.clone());
                        }
                    }
                    ImportTail::Alias(alias) => {
                        use_bindings.insert(alias.clone(), spec.path.segments.clone());
                    }
                    ImportTail::Group(items) => {
                        for item in items {
                            let local = item.alias.as_ref().unwrap_or(&item.name);
                            let mut full = spec.path.segments.clone();
                            full.push(item.name.clone());
                            use_bindings.insert(local.clone(), full);
                        }
                    }
                },
                _ => {}
            }
        }
        Self {
            namespace,
            rel_path,
            all_schema_datastores,
            ns_aliases,
            use_bindings,
            origins: BTreeMap::new(),
            diagnostics: Vec::new(),
        }
    }

    /// Expands all invariants, top-level/component machines, ports, and generator macros in `file`.
    #[must_use]
    pub fn expand_file(&mut self, file: &File) -> File {
        let mut out = file.clone();
        let mut new_entries = Vec::new();
        for entry in &file.entries {
            match &entry.kind {
                TopEntryKind::Invariant(inv) => {
                    let mut cloned = entry.clone();
                    cloned.kind = TopEntryKind::Invariant(self.expand_invariant(inv, entry.span));
                    new_entries.push(cloned);
                }
                TopEntryKind::Machine(machine) => {
                    let mut cloned = entry.clone();
                    let mut m = machine.clone();
                    self.expand_machine(&mut m, &mut cloned.bracket_attrs, entry.span);
                    cloned.kind = TopEntryKind::Machine(m);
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

    pub(super) fn resolve_macro_path(&self, raw: &[String]) -> Vec<String> {
        let Some((head, tail)) = raw.split_first() else {
            return Vec::new();
        };
        if let Some(bound) = self.use_bindings.get(head) {
            let mut full = bound.clone();
            full.extend(tail.iter().cloned());
            return full;
        }
        raw.to_vec()
    }

    pub(super) fn is_user_macro_path(&self, raw: &[String], resolved: &[String]) -> bool {
        if resolved.first().map(String::as_str) == Some("std") {
            return false;
        }
        let bound_via_use = raw
            .first()
            .is_some_and(|head| self.use_bindings.contains_key(head));
        bound_via_use || resolved.len() > 1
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
                    library_rule: rule.to_owned(),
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
        let resolved = self.resolve_macro_path(&pat.path.segments);
        let name = resolved.last()?.as_str();
        let (expanded, rule) = match name {
            "bounded_counter" => (expand_bounded_counter(pat), "std::props::bounded_counter"),
            "no_active_obligations" => (
                expand_no_active_obligations(pat),
                "std::props::no_active_obligations",
            ),
            "require_states" => (
                expand_require_states_args(&pat.args),
                "std::props::require_states",
            ),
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

    fn expand_component(&mut self, comp: &ComponentDecl, comp_span: Span) -> ComponentDecl {
        let mut out = comp.clone();
        let mut new_members = Vec::new();
        for member in &comp.members {
            let mut m = member.clone();
            let mspan = m.span;
            match &mut m.kind {
                CompMemberKind::Machine(machine) => {
                    self.expand_machine(machine, &mut m.bracket_attrs, mspan);
                }
                CompMemberKind::Port(port) => {
                    let macro_attrs = std::mem::take(&mut m.macro_attrs);
                    for attr in macro_attrs {
                        self.apply_port_macro_attr(
                            &comp.name,
                            &attr,
                            &mut m.bracket_attrs,
                            port,
                            mspan,
                        );
                    }
                    if let Some(body) = &mut port.body
                        && let Some(req) = &mut body.requires
                    {
                        let mut expanded_any = false;
                        *req = self.expand_requires_expr(req, mspan, &mut expanded_any);
                        if expanded_any {
                            self.origins.insert(
                                format!("{}::{}.{}.requires", self.namespace, comp.name, port.name),
                                OriginSpan {
                                    namespace: self.namespace.to_owned(),
                                    rel_path: self.rel_path.to_owned(),
                                    callsite_name: format!("{}.{}", comp.name, port.name),
                                    callsite_span: mspan,
                                    library_rule: "std::props::require_states".to_owned(),
                                },
                            );
                        }
                    }
                }
                CompMemberKind::Macro(mac) => {
                    let resolved = self.resolve_macro_path(&mac.path);
                    let code = if self.is_user_macro_path(&mac.path, &resolved) {
                        "E_UNSUPPORTED_USER_MACRO"
                    } else {
                        "E_UNKNOWN_MACRO"
                    };
                    self.diagnostics.push(Diagnostic::error(
                        code,
                        if mspan.end > mspan.start {
                            mspan
                        } else {
                            comp_span
                        },
                        format!(
                            "unsupported component macro `@{} {}`",
                            mac.path.join("::"),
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

    fn expand_requires_expr(&mut self, expr: &Expr, span: Span, expanded_any: &mut bool) -> Expr {
        match expr {
            Expr::Call { callee, args } if callee.fields.is_empty() => {
                let resolved = self.resolve_macro_path(&callee.path.segments);
                if resolved.last().map(String::as_str) == Some("require_states") {
                    if let Some(expanded) = expand_require_states_args(args) {
                        *expanded_any = true;
                        return expanded;
                    }
                    self.diagnostics.push(Diagnostic::error(
                        "E_ATTR_TYPE",
                        span,
                        "malformed arguments for `require_states(...)` inside `requires`",
                    ));
                }
                expr.clone()
            }
            Expr::Binary { op, left, right } => Expr::Binary {
                op: *op,
                left: Box::new(self.expand_requires_expr(left, span, expanded_any)),
                right: Box::new(self.expand_requires_expr(right, span, expanded_any)),
            },
            Expr::Unary { op, expr: inner } => Expr::Unary {
                op: *op,
                expr: Box::new(self.expand_requires_expr(inner, span, expanded_any)),
            },
            Expr::Paren(inner) => Expr::Paren(Box::new(self.expand_requires_expr(
                inner,
                span,
                expanded_any,
            ))),
            _ => expr.clone(),
        }
    }

    fn expand_machine(
        &mut self,
        machine: &mut MachineDecl,
        bracket_attrs: &mut Vec<AttrItem>,
        span: Span,
    ) {
        if let MachineTail::Pattern(pat) = &machine.tail {
            let resolved = self.resolve_macro_path(&pat.path.segments);
            let name = resolved.last().map_or("", String::as_str);
            if name == "two_phase_lease" {
                if let Some((attrs, members)) =
                    self.expand_two_phase_lease(pat, &machine.name, span)
                {
                    bracket_attrs.extend(attrs);
                    machine.tail = MachineTail::Inline {
                        members,
                        trailing_comments: Vec::new(),
                    };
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
    }

    pub(super) fn resolve_schema_ds(&self, schema_fp: &FieldPath) -> Option<Path> {
        if schema_fp.fields.len() != 1 {
            return None;
        }
        let schema_name = &schema_fp.fields[0];
        let (target_ns, ds_name) = if schema_fp.path.segments.len() == 1 {
            (
                self.namespace.to_owned(),
                schema_fp.path.segments[0].clone(),
            )
        } else {
            let prefix = schema_fp.path.segments[..schema_fp.path.segments.len() - 1].join("::");
            let ds = schema_fp.path.segments.last()?.clone();
            let ns = self.ns_aliases.get(&prefix).cloned().unwrap_or(prefix);
            (ns, ds)
        };
        let key = (target_ns, format!("{ds_name}.{schema_name}"));
        if self.all_schema_datastores.contains_key(&key) {
            Some(schema_fp.path.clone())
        } else {
            None
        }
    }

    fn expand_top_macro(&mut self, entry: &TopEntry, mac: &MacroDecl) -> Vec<TopEntry> {
        let resolved = self.resolve_macro_path(&mac.path);
        match macro_library_rule(&resolved) {
            Some("std::bus::message") => return self.expand_bus_message(entry, mac),
            Some("std::http::webhook") => return self.expand_http_webhook(entry, mac),
            _ => {}
        }
        let segs: Vec<&str> = resolved.iter().map(String::as_str).collect();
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
                    "UNKNOWN(lib_unimplemented): `@{}` is not implemented in v0.2",
                    mac.path.join("::")
                ),
            ));
            return vec![entry.clone()];
        }
        let code = if self.is_user_macro_path(&mac.path, &resolved) {
            "E_UNSUPPORTED_USER_MACRO"
        } else {
            "E_UNKNOWN_MACRO"
        };
        self.diagnostics.push(Diagnostic::error(
            code,
            entry.span,
            format!("unsupported top-level macro `@{}`", mac.path.join("::")),
        ));
        vec![entry.clone()]
    }

    fn expand_bus_message(&mut self, entry: &TopEntry, mac: &MacroDecl) -> Vec<TopEntry> {
        validate_macro_signature(&BUS_MESSAGE_SIG, mac, entry.span, &mut self.diagnostics);
        let cfg = extract_bus_message_config(mac);
        let vis = entry.vis.clone();
        let origin = OriginSpan {
            namespace: self.namespace.to_owned(),
            rel_path: self.rel_path.to_owned(),
            callsite_name: mac.name.clone(),
            callsite_span: entry.span,
            library_rule: "std::bus::message".to_owned(),
        };
        let mut out = Vec::new();

        let payload_name = format!("{}::Payload", mac.name);
        self.record_origin(&payload_name, &origin);
        out.push(synth_entry(
            Vec::new(),
            vis.clone(),
            TopEntryKind::Type(TypeDecl {
                name: payload_name,
                rhs: TypeRhs::Alias(cfg.payload_ty),
                span: entry.span,
            }),
            entry.span,
        ));

        if !cfg.terminal {
            let pending_name = format!("{}::Pending", mac.name);
            self.record_origin(&pending_name, &origin);
            out.push(synth_entry(
                vec![named_attr(
                    "scope",
                    AttrVal::Expr(Expr::FieldPath(simple_field_path("async"))),
                )],
                vis.clone(),
                TopEntryKind::Obligation(NamedDecl {
                    name: pending_name,
                    span: entry.span,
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

        self.record_origin(&format!("{}.Lifecycle", mac.name), &origin);
        self.record_origin(&mac.name, &origin);

        let mut comp_members = vec![build_bus_lifecycle_member(
            vis.clone(),
            &cfg.per,
            &cfg.max_attempts,
            cfg.terminal,
            entry.span,
        )];
        comp_members.extend(build_bus_ports(
            &mac.name,
            vis.as_ref(),
            &cfg.relaxed_by,
            cfg.terminal,
            entry.span,
        ));
        validate_m1_relaxations(
            &cfg.relaxed_by,
            &comp_members,
            entry.span,
            &mut self.diagnostics,
        );

        out.push(TopEntry {
            comments: entry.comments.clone(),
            description: entry.description.clone(),
            macro_attrs: Vec::new(),
            bracket_attrs: Vec::new(),
            vis,
            kind: TopEntryKind::Component(ComponentDecl {
                name: mac.name.clone(),
                members: comp_members,
                trailing_comments: Vec::new(),
                span: entry.span,
            }),
            span: entry.span,
        });
        out
    }

    fn expand_http_webhook(&mut self, entry: &TopEntry, mac: &MacroDecl) -> Vec<TopEntry> {
        validate_macro_signature(&HTTP_WEBHOOK_SIG, mac, entry.span, &mut self.diagnostics);
        let cfg = extract_http_webhook_config(mac);
        let vis = entry.vis.clone();
        let origin = OriginSpan {
            namespace: self.namespace.to_owned(),
            rel_path: self.rel_path.to_owned(),
            callsite_name: mac.name.clone(),
            callsite_span: entry.span,
            library_rule: "std::http::webhook".to_owned(),
        };
        let mut out = Vec::new();

        let payload_name = format!("{}::Payload", mac.name);
        self.record_origin(&payload_name, &origin);
        out.push(synth_entry(
            Vec::new(),
            vis.clone(),
            TopEntryKind::Type(TypeDecl {
                name: payload_name,
                rhs: TypeRhs::Alias(cfg.payload_ty),
                span: entry.span,
            }),
            entry.span,
        ));

        let pending_name = format!("{}::Pending", mac.name);
        self.record_origin(&pending_name, &origin);
        out.push(synth_entry(
            vec![named_attr(
                "scope",
                AttrVal::Expr(Expr::FieldPath(simple_field_path("async"))),
            )],
            vis.clone(),
            TopEntryKind::Obligation(NamedDecl {
                name: pending_name,
                span: entry.span,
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

        self.record_origin(&format!("{}.Lifecycle", mac.name), &origin);
        self.record_origin(&mac.name, &origin);

        let mut comp_members = vec![build_webhook_lifecycle_member(
            vis.clone(),
            &cfg.per,
            entry.span,
        )];
        comp_members.extend(build_webhook_ports(
            &mac.name,
            vis.as_ref(),
            &cfg.relaxed_by,
            cfg.has_signature_check,
            cfg.has_replay_window,
            entry.span,
        ));
        validate_m1_relaxations(
            &cfg.relaxed_by,
            &comp_members,
            entry.span,
            &mut self.diagnostics,
        );

        out.push(TopEntry {
            comments: entry.comments.clone(),
            description: entry.description.clone(),
            macro_attrs: Vec::new(),
            bracket_attrs: Vec::new(),
            vis,
            kind: TopEntryKind::Component(ComponentDecl {
                name: mac.name.clone(),
                members: comp_members,
                trailing_comments: Vec::new(),
                span: entry.span,
            }),
            span: entry.span,
        });
        out
    }

    pub(super) fn record_port_origin(
        &mut self,
        comp_name: &str,
        port_name: &str,
        span: Span,
        library_rule: &str,
    ) {
        self.origins.insert(
            format!("{}::{comp_name}.{port_name}", self.namespace),
            OriginSpan {
                namespace: self.namespace.to_owned(),
                rel_path: self.rel_path.to_owned(),
                callsite_name: format!("{comp_name}.{port_name}"),
                callsite_span: span,
                library_rule: library_rule.to_owned(),
            },
        );
    }

    pub(super) fn record_origin_rule(&mut self, sym: &str, span: Span, library_rule: &str) {
        self.origins.insert(
            format!("{}::{sym}", self.namespace),
            OriginSpan {
                namespace: self.namespace.to_owned(),
                rel_path: self.rel_path.to_owned(),
                callsite_name: sym.to_owned(),
                callsite_span: span,
                library_rule: library_rule.to_owned(),
            },
        );
    }

    fn record_origin(&mut self, sym: &str, origin: &OriginSpan) {
        self.origins
            .insert(format!("{}::{sym}", self.namespace), origin.clone());
    }
}

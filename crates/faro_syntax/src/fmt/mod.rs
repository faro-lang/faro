//! Canonical, deterministic, idempotent formatter for `.faro` v0.1 (`docs/lang/01-faro-language-spec.md` §2.3).

use std::fmt::Write as _;

use crate::syntax::ast::{
    AssumesSpec, AssumptionEntry, AttrItem, ColAttr, CompMember, CompMemberKind, CompensateSection,
    ComponentDecl, DatastoreDecl, File, FlowBody, FlowDecl, FlowMode, InvariantBody, InvariantDecl,
    MachineDecl, MachineKind, MachineMember, MacroBodyItem, MacroCall, NamedAttrDecl, PortBodyItem,
    PortClause, PortDecl, SchemaDecl, SchemaMember, SpecFnDecl, StepDecl, TableKeyKind, TopEntry,
    TopEntryKind, TypeDecl, TypeRhs,
};
use crate::syntax::token::Comment;

mod render;

use render::{
    port_clause_rank, render_attr, render_attr_item, render_attr_val, render_call_arg,
    render_field_path, render_import_spec, render_inv_scope, render_literal, render_lock_span,
    render_param, render_params, render_paths, render_pattern_call, render_port_clause,
    render_step_outcome, render_step_target, render_variant_obls, render_vis_prefix,
    render_wildcard,
};
pub use render::{
    render_attr_items, render_expr, render_inv_scope as render_inv_scope_summary, render_path,
    render_ref, render_transition, render_type_expr,
};

const MAX_WIDTH: usize = 100;

/// Formats a parsed [`File`] into canonical `.faro` source text.
#[must_use]
pub fn format_file(file: &File) -> String {
    let mut f = Formatter::new();
    f.emit_file(file);
    f.finish()
}

struct Formatter {
    out: String,
    indent: usize,
}

impl Formatter {
    const fn new() -> Self {
        Self {
            out: String::new(),
            indent: 0,
        }
    }

    fn finish(mut self) -> String {
        while self.out.ends_with("\n\n") {
            self.out.pop();
        }
        if !self.out.ends_with('\n') {
            self.out.push('\n');
        }
        self.out
    }

    fn write_indent(&mut self) {
        for _ in 0..self.indent {
            self.out.push_str("  ");
        }
    }

    fn line(&mut self, text: &str) {
        self.write_indent();
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn blank(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with("\n\n") {
            self.out.push('\n');
        }
    }

    fn emit_comments(&mut self, comments: &[Comment]) {
        for comment in comments {
            for raw_line in comment.text.lines() {
                self.line(raw_line.trim_end());
            }
        }
    }

    fn emit_file(&mut self, file: &File) {
        if let Some(version) = &file.version {
            self.line(&format!("faro {version}"));
        }
        self.line(&format!("namespace {}", render_path(&file.namespace)));
        if let Some(desc) = &file.description {
            self.line(&format!("description {desc}"));
        }

        let mut prev_is_header = false;
        for (idx, entry) in file.entries.iter().enumerate() {
            let is_header = matches!(entry.kind, TopEntryKind::Use(_) | TopEntryKind::Import(_));
            if idx == 0 || !is_header || !prev_is_header {
                self.blank();
            }
            self.emit_top_entry(entry);
            prev_is_header = is_header;
        }

        if !file.trailing_comments.is_empty() {
            self.blank();
            self.emit_comments(&file.trailing_comments);
        }
    }

    fn emit_top_entry(&mut self, entry: &TopEntry) {
        self.emit_comments(&entry.comments);
        for attr in &entry.attrs {
            self.line(&render_attr(attr));
        }
        let vis = render_vis_prefix(entry.vis.as_ref());
        match &entry.kind {
            TopEntryKind::Use(spec) => {
                self.line(&format!("use {}", render_import_spec(spec)));
            }
            TopEntryKind::Import(spec) => {
                self.line(&format!("{vis}import {}", render_import_spec(spec)));
            }
            TopEntryKind::Assumptions(items) => {
                self.emit_assumptions_block(items);
            }
            TopEntryKind::Datastore(ds) => self.emit_datastore(&vis, ds),
            TopEntryKind::Assumption(a) => {
                self.line(&format!("{vis}assumption {}: {}", a.name, a.text));
            }
            TopEntryKind::Schema(schema) => self.emit_schema(&vis, schema),
            TopEntryKind::Type(ty) => self.emit_type(&vis, ty),
            TopEntryKind::SpecFn(sf) => self.emit_spec_fn(&vis, sf),
            TopEntryKind::Lock(decl) => self.emit_named_attr(&vis, "lock", decl),
            TopEntryKind::Obligation(decl) => self.emit_named_attr(&vis, "obligation", decl),
            TopEntryKind::Source(decl) => self.emit_named_attr(&vis, "source", decl),
            TopEntryKind::Invariant(inv) => self.emit_invariant(&vis, inv),
            TopEntryKind::Component(comp) => self.emit_component(&vis, comp),
            TopEntryKind::Flow(flow) => self.emit_flow(&vis, flow),
            TopEntryKind::Macro(mac) => self.emit_macro(&vis, mac),
        }
    }

    fn emit_assumptions_block(&mut self, items: &[AssumptionEntry]) {
        self.line("assumptions {");
        self.indent += 1;
        for item in items {
            let vis = render_vis_prefix(item.vis.as_ref());
            let single = format!("{vis}{}: {}", item.name, item.text);
            if self.indent * 2 + single.len() <= MAX_WIDTH {
                self.line(&single);
            } else {
                self.line(&format!("{vis}{}:", item.name));
                self.indent += 1;
                self.line(&item.text);
                self.indent -= 1;
            }
        }
        self.indent -= 1;
        self.line("}");
    }

    fn emit_datastore(&mut self, vis: &str, ds: &DatastoreDecl) {
        let head = format!("{vis}datastore {}: {}", ds.name, ds.kind);
        self.emit_attr_call_with_desc(&head, &ds.attrs, ds.description.as_deref());
    }

    fn emit_named_attr(&mut self, vis: &str, keyword: &str, decl: &NamedAttrDecl) {
        let head = format!("{vis}{keyword} {}", decl.name);
        self.emit_attr_call_with_desc(&head, &decl.attrs, decl.description.as_deref());
    }

    fn emit_attr_call_with_desc(&mut self, head: &str, attrs: &[AttrItem], desc: Option<&str>) {
        let inline_args = render_attr_items(attrs);
        let inline = format!("{head}({inline_args})");
        let desc_suffix = desc.map_or_else(String::new, |d| format!(" {{ description {d} }}"));
        if self.indent * 2 + inline.len() + desc_suffix.len() <= MAX_WIDTH {
            self.line(&format!("{inline}{desc_suffix}"));
            return;
        }
        if self.indent * 2 + inline.len() <= MAX_WIDTH {
            if let Some(d) = desc {
                self.line(&format!("{inline} {{"));
                self.indent += 1;
                self.line(&format!("description {d}"));
                self.indent -= 1;
                self.line("}");
            } else {
                self.line(&inline);
            }
            return;
        }
        self.line(&format!("{head}("));
        self.indent += 1;
        for (i, item) in attrs.iter().enumerate() {
            let comma = if i + 1 < attrs.len() { "," } else { "" };
            self.line(&format!("{}{comma}", render_attr_item(item)));
        }
        self.indent -= 1;
        if let Some(d) = desc {
            self.line(") {");
            self.indent += 1;
            self.line(&format!("description {d}"));
            self.indent -= 1;
            self.line("}");
        } else {
            self.line(")");
        }
    }

    fn emit_schema(&mut self, vis: &str, schema: &SchemaDecl) {
        let mut head = format!("{vis}schema {}", schema.name);
        if let Some(ds) = &schema.datastore {
            let _ = write!(head, " @ {}", render_path(ds));
        }
        if !schema.attrs.is_empty() {
            let _ = write!(head, " ({})", render_attr_items(&schema.attrs));
        }
        self.line(&format!("{head} {{"));
        self.indent += 1;
        if let Some(desc) = &schema.description {
            self.line(&format!("description {desc}"));
        }
        for member in &schema.members {
            match member {
                SchemaMember::TableKey { kind, columns } => {
                    let tag = match kind {
                        TableKeyKind::Pk => "@pk",
                        TableKeyKind::Uk => "@uk",
                    };
                    self.line(&format!("{tag}({})", columns.join(", ")));
                }
                SchemaMember::Column(col) => {
                    let mut line = format!("{}: {}", col.name, render_type_expr(&col.ty));
                    if let Some(default) = &col.default {
                        let _ = write!(line, " = {}", render_literal(default));
                    }
                    for attr in &col.attrs {
                        match attr {
                            ColAttr::Pk => line.push_str(" @pk"),
                            ColAttr::Uk => line.push_str(" @uk"),
                            ColAttr::Fk { target, deferrable } => {
                                let suffix = if *deferrable { ", deferrable" } else { "" };
                                let _ = write!(line, " @fk({}{suffix})", render_field_path(target));
                            }
                        }
                    }
                    self.line(&line);
                }
            }
        }
        self.indent -= 1;
        self.line("}");
    }

    fn emit_type(&mut self, vis: &str, ty: &TypeDecl) {
        let rhs = match &ty.rhs {
            TypeRhs::Opaque => "opaque".to_owned(),
            TypeRhs::Distinct(inner) => format!("distinct {}", render_type_expr(inner)),
            TypeRhs::Alias(inner) => render_type_expr(inner),
        };
        let base = format!("{vis}type {} = {rhs}", ty.name);
        if let Some(desc) = &ty.description {
            let one = format!("{base} {{ description {desc} }}");
            if self.indent * 2 + one.len() <= MAX_WIDTH {
                self.line(&one);
            } else {
                self.line(&format!("{base} {{"));
                self.indent += 1;
                self.line(&format!("description {desc}"));
                self.indent -= 1;
                self.line("}");
            }
        } else {
            self.line(&base);
        }
    }

    fn emit_spec_fn(&mut self, vis: &str, sf: &SpecFnDecl) {
        let params = render_params(&sf.params);
        let base = format!(
            "{vis}spec fn {}({params}) -> {}",
            sf.name,
            render_type_expr(&sf.ret)
        );
        if let Some(desc) = &sf.description {
            let one = format!("{base} {{ description {desc} }}");
            if self.indent * 2 + one.len() <= MAX_WIDTH {
                self.line(&one);
            } else {
                self.line(&format!("{base} {{"));
                self.indent += 1;
                self.line(&format!("description {desc}"));
                self.indent -= 1;
                self.line("}");
            }
        } else {
            self.line(&base);
        }
    }

    fn emit_invariant(&mut self, vis: &str, inv: &InvariantDecl) {
        let head = format!(
            "{vis}invariant {} by [{}] {}",
            inv.name,
            render_paths(&inv.by),
            render_inv_scope(&inv.scope)
        );
        if let Some(desc) = &inv.description {
            self.line(&format!("{head} {{"));
            self.indent += 1;
            self.line(&format!("description {desc}"));
            match &inv.body {
                InvariantBody::Expr(expr) => {
                    self.line(&format!("assert: {}", render_expr(expr)));
                }
                InvariantBody::Pattern(pat) => {
                    self.line(&format!("= {}", render_pattern_call(pat)));
                }
            }
            self.indent -= 1;
            self.line("}");
            return;
        }
        match &inv.body {
            InvariantBody::Expr(expr) => {
                let expr_str = render_expr(expr);
                let one = format!("{head}: {expr_str}");
                if self.indent * 2 + one.len() <= MAX_WIDTH {
                    self.line(&one);
                } else {
                    self.line(&format!("{head}:"));
                    self.indent += 1;
                    self.line(&expr_str);
                    self.indent -= 1;
                }
            }
            InvariantBody::Pattern(pat) => {
                let pat_str = render_pattern_call(pat);
                let one = format!("{head} = {pat_str}");
                if self.indent * 2 + one.len() <= MAX_WIDTH {
                    self.line(&one);
                } else {
                    self.line(&format!("{head} ="));
                    self.indent += 1;
                    self.line(&pat_str);
                    self.indent -= 1;
                }
            }
        }
    }

    fn emit_component(&mut self, vis: &str, comp: &ComponentDecl) {
        let mut head = format!("{vis}component {}", comp.name);
        if !comp.deps.is_empty() {
            let _ = write!(head, " deps [{}]", render_paths(&comp.deps));
        }
        if !comp.async_deps.is_empty() {
            let _ = write!(head, " async_deps [{}]", render_paths(&comp.async_deps));
        }
        if !comp.modifies.is_empty() {
            let _ = write!(head, " modifies [{}]", render_paths(&comp.modifies));
        }
        self.line(&format!("{head} {{"));
        self.indent += 1;
        if let Some(desc) = &comp.description {
            self.line(&format!("description {desc}"));
        }
        for (idx, member) in comp.members.iter().enumerate() {
            if idx > 0 || comp.description.is_some() {
                self.blank();
            }
            self.emit_comp_member(member);
        }
        self.indent -= 1;
        self.line("}");
    }

    fn emit_comp_member(&mut self, member: &CompMember) {
        self.emit_comments(&member.comments);
        for attr in &member.attrs {
            self.line(&render_attr(attr));
        }
        let vis = render_vis_prefix(member.vis.as_ref());
        match &member.kind {
            CompMemberKind::Machine(m) => self.emit_machine(&vis, m),
            CompMemberKind::Port(p) => self.emit_port(&vis, p),
            CompMemberKind::Macro(mac) => self.emit_macro(&vis, mac),
        }
    }

    fn emit_machine(&mut self, vis: &str, machine: &MachineDecl) {
        match &machine.kind {
            MachineKind::Pattern(pat) => {
                let single = format!(
                    "{vis}machine {} = {}",
                    machine.name,
                    render_pattern_call(pat)
                );
                if self.indent * 2 + single.len() <= MAX_WIDTH {
                    self.line(&single);
                } else {
                    self.line(&format!(
                        "{vis}machine {} = {}(",
                        machine.name,
                        render_path(&pat.path)
                    ));
                    self.indent += 1;
                    for (i, arg) in pat.args.iter().enumerate() {
                        let comma = if i + 1 < pat.args.len() { "," } else { "" };
                        self.line(&format!("{}{comma}", render_attr_item(arg)));
                    }
                    self.indent -= 1;
                    self.line(")");
                }
            }
            MachineKind::Inline { attrs, members } => {
                let inline_attrs = render_attr_items(attrs);
                let head = format!("{vis}machine {}({inline_attrs}) {{", machine.name);
                if self.indent * 2 + head.len() <= MAX_WIDTH {
                    self.line(&head);
                } else {
                    self.line(&format!("{vis}machine {}(", machine.name));
                    self.indent += 1;
                    for (i, attr) in attrs.iter().enumerate() {
                        let comma = if i + 1 < attrs.len() { "," } else { "" };
                        self.line(&format!("{}{comma}", render_attr_item(attr)));
                    }
                    self.indent -= 1;
                    self.line(") {");
                }
                self.indent += 1;
                for member in members {
                    match member {
                        MachineMember::Description(d) => self.line(&format!("description {d}")),
                        MachineMember::GhostCounter { name, ty, init } => {
                            self.line(&format!(
                                "ghost counter {name}: {} = {init}",
                                render_type_expr(ty)
                            ));
                        }
                        MachineMember::Attr(attr) => self.line(&render_attr(attr)),
                        MachineMember::Transition(tr) => self.line(&render_transition(tr)),
                    }
                }
                self.indent -= 1;
                self.line("}");
            }
        }
    }

    fn emit_port(&mut self, vis: &str, port: &PortDecl) {
        let comp = if port.compensation {
            "compensation "
        } else {
            ""
        };
        let params_inline = render_params(&port.tail.params);
        let ret = port
            .tail
            .ret
            .as_ref()
            .map_or_else(String::new, |t| format!(" -> {}", render_type_expr(t)));
        let sig_inline = format!("{vis}{comp}port {}({params_inline}){ret}", port.name);

        let mut ordered_clauses: Vec<&PortClause> = port.tail.clauses.iter().collect();
        ordered_clauses.sort_by_key(|c| port_clause_rank(c));

        let has_body = port.tail.body.is_some();
        if ordered_clauses.is_empty() && self.indent * 2 + sig_inline.len() + 2 <= MAX_WIDTH {
            if let Some(body) = &port.tail.body {
                self.line(&format!("{sig_inline} {{"));
                self.emit_port_body_items(body);
                self.line("}");
            } else {
                self.line(&sig_inline);
            }
            return;
        }

        if self.indent * 2 + sig_inline.len() <= MAX_WIDTH {
            self.line(&sig_inline);
        } else {
            self.line(&format!("{vis}{comp}port {}(", port.name));
            self.indent += 1;
            for (i, param) in port.tail.params.iter().enumerate() {
                let comma = if i + 1 < port.tail.params.len() {
                    ","
                } else {
                    ""
                };
                self.line(&format!("{}{comma}", render_param(param)));
            }
            self.indent -= 1;
            self.line(&format!("){ret}"));
        }

        self.indent += 1;
        for clause in ordered_clauses {
            self.line(&render_port_clause(clause));
        }
        self.indent -= 1;

        if has_body && let Some(body) = &port.tail.body {
            self.line("{");
            self.emit_port_body_items(body);
            self.line("}");
        }
    }

    fn emit_port_body_items(&mut self, items: &[PortBodyItem]) {
        self.indent += 1;
        for item in items {
            match item {
                PortBodyItem::Description(d) => self.line(&format!("description {d}")),
                PortBodyItem::Requires(e) => self.line(&format!("requires: {}", render_expr(e))),
                PortBodyItem::OkWhen(e) => self.line(&format!("ok_when: {}", render_expr(e))),
                PortBodyItem::EnsuresOk(e) => {
                    self.line(&format!("ensures_ok: {}", render_expr(e)));
                }
                PortBodyItem::Assumes(spec) => {
                    let rhs = match spec {
                        AssumesSpec::List(paths) => format!("[{}]", render_paths(paths)),
                        AssumesSpec::Wildcard(ws) => render_wildcard(ws),
                    };
                    self.line(&format!("assumes: {rhs}"));
                }
                PortBodyItem::CreatesOnOk(paths) => {
                    self.line(&format!("creates_on_ok: [{}]", render_paths(paths)));
                }
                PortBodyItem::CreatesOnFail(arms) => {
                    self.line(&format!(
                        "creates_on_fail: {{ {} }}",
                        render_variant_obls(arms)
                    ));
                }
                PortBodyItem::CreatesOnEnv(arms) => {
                    self.line(&format!(
                        "creates_on_env: {{ {} }}",
                        render_variant_obls(arms)
                    ));
                }
                PortBodyItem::DischargesOnOk(paths) => {
                    self.line(&format!("discharges_on_ok: [{}]", render_paths(paths)));
                }
                PortBodyItem::DischargesOnFail(arms) => {
                    self.line(&format!(
                        "discharges_on_fail: {{ {} }}",
                        render_variant_obls(arms)
                    ));
                }
                PortBodyItem::DischargesIfActiveOnOk(paths) => {
                    self.line(&format!(
                        "discharges_if_active_on_ok: [{}]",
                        render_paths(paths)
                    ));
                }
                PortBodyItem::TransformsOnOk { from, to } => {
                    self.line(&format!(
                        "transforms_on_ok: [{}] => {}",
                        render_paths(from),
                        render_path(to)
                    ));
                }
            }
        }
        self.indent -= 1;
    }

    fn emit_flow(&mut self, vis: &str, flow: &FlowDecl) {
        let mode = match flow.mode {
            FlowMode::Exemplary => "exemplary",
            FlowMode::Normative => "normative",
        };
        let mut head = format!(
            "{vis}flow {}: {mode} for {}",
            flow.name,
            render_ref(&flow.target)
        );
        if !flow.attrs.is_empty() {
            let _ = write!(head, " ({})", render_attr_items(&flow.attrs));
        }
        self.line(&format!("{head} {{"));
        self.indent += 1;
        if let Some(desc) = &flow.description {
            self.line(&format!("description {desc}"));
        }
        if let Some(conc) = &flow.concurrency {
            let one = format!("concurrency({})", render_attr_items(conc));
            if self.indent * 2 + one.len() <= MAX_WIDTH {
                self.line(&one);
            } else {
                self.line("concurrency(");
                self.indent += 1;
                for (i, item) in conc.iter().enumerate() {
                    let comma = if i + 1 < conc.len() { "," } else { "" };
                    self.line(&format!("{}{comma}", render_attr_item(item)));
                }
                self.indent -= 1;
                self.line(")");
            }
        }
        if !flow.hold_locks.is_empty() {
            let spans: Vec<String> = flow.hold_locks.iter().map(render_lock_span).collect();
            self.line(&format!("hold_locks {}", spans.join(", ")));
        }
        if let Some(enforces) = &flow.enforces {
            self.line(&format!("enforces [{}]", render_paths(enforces)));
        }

        match &flow.body {
            FlowBody::Explicit(items) => {
                for item in items {
                    let kw = if item.is_compensate {
                        "compensate"
                    } else {
                        "step"
                    };
                    self.emit_step(Some(kw), &item.step);
                }
            }
            FlowBody::Sectioned { steps, compensate } => {
                self.line("steps {");
                self.indent += 1;
                for step in steps {
                    self.emit_step(None, step);
                }
                self.indent -= 1;
                self.line("}");
                if let Some(comp) = compensate {
                    match comp {
                        CompensateSection::Pattern(pat) => {
                            self.line(&format!("compensate = {}", render_pattern_call(pat)));
                        }
                        CompensateSection::Steps(comp_steps) => {
                            self.line("compensate {");
                            self.indent += 1;
                            for step in comp_steps {
                                self.emit_step(None, step);
                            }
                            self.indent -= 1;
                            self.line("}");
                        }
                    }
                }
            }
        }
        self.indent -= 1;
        self.line("}");
    }

    fn emit_step(&mut self, prefix: Option<&str>, step: &StepDecl) {
        self.emit_comments(&step.comments);
        let head_prefix = prefix.map_or_else(String::new, |kw| format!("{kw} "));
        let bind = step
            .tail
            .bind
            .as_ref()
            .map_or_else(String::new, |b| format!("{b} = "));
        let args = step
            .tail
            .args
            .iter()
            .map(render_call_arg)
            .collect::<Vec<_>>()
            .join(", ");
        let mut line = format!(
            "{head_prefix}{}: {bind}{}({args})",
            step.name,
            render_ref(&step.tail.callee)
        );
        if let Some(retry) = &step.tail.retry {
            let _ = write!(line, " retry({})", render_attr_items(retry));
        }
        if let Some(next) = &step.tail.next {
            let _ = write!(line, " -> {}", render_step_target(next));
        }
        for outcome in &step.tail.outcomes {
            let _ = write!(line, " {}", render_step_outcome(outcome));
        }
        self.line(&line);
    }

    fn emit_macro(&mut self, vis: &str, mac: &MacroCall) {
        let head = format!("{vis}{}! {}", render_path(&mac.path), mac.name);
        let inline_args = render_attr_items(&mac.attrs);
        let open = format!("{head}({inline_args})");
        if self.indent * 2 + open.len() + 2 <= MAX_WIDTH {
            if let Some(body) = &mac.body {
                self.line(&format!("{open} {{"));
                self.emit_macro_body(body);
                self.line("}");
            } else {
                self.line(&open);
            }
            return;
        }
        self.line(&format!("{head}("));
        self.indent += 1;
        for (i, attr) in mac.attrs.iter().enumerate() {
            let comma = if i + 1 < mac.attrs.len() { "," } else { "" };
            self.line(&format!("{}{comma}", render_attr_item(attr)));
        }
        self.indent -= 1;
        if let Some(body) = &mac.body {
            self.line(") {");
            self.emit_macro_body(body);
            self.line("}");
        } else {
            self.line(")");
        }
    }

    fn emit_macro_body(&mut self, items: &[MacroBodyItem]) {
        self.indent += 1;
        for item in items {
            match item {
                MacroBodyItem::Description(d) => self.line(&format!("description {d}")),
                MacroBodyItem::Field { name, ty } => {
                    self.line(&format!("{name}: {}", render_type_expr(ty)));
                }
                MacroBodyItem::Assign { name, val } => {
                    self.line(&format!("{name} = {}", render_attr_val(val)));
                }
            }
        }
        self.indent -= 1;
    }
}

//! Declaration formatting (`relaxations`, `datastore`/`schema`, `struct`, `type`, `extern fn`,
//! `invariant`, `component`, `machine`, `port`, and generic `MacroDecl`) for `.faro` v0.2.

use std::fmt::Write as _;

use crate::fmt::{
    Formatter, MAX_WIDTH, render_attr_item, render_attr_items, render_attr_val, render_expr,
    render_field_path, render_literal, render_obl_mod, render_param, render_params, render_path,
    render_pattern_call, render_transition, render_type_expr, render_vis_prefix,
};
use crate::syntax::ast::{
    BaseType, CompMember, CompMemberKind, ComponentDecl, DatastoreDecl, ExternFnDecl, FieldDecl,
    InvariantBody, InvariantDecl, MachineDecl, MachineMember, MachineTail, MacroBodyItem,
    MacroBodyKind, MacroDecl, OkChannel, OutcomeSpec, PortBody, PortDecl, RelaxationsDecl,
    ReturnsBlock, SchemaDecl, SchemaMember, SchemaMemberKind, StructDecl, TypeDecl, TypeExpr,
    TypeRhs,
};
use crate::syntax::lexer::escape_str_lit;

impl Formatter {
    fn rationale(&self, entry: &crate::syntax::ast::RelaxationEntry) -> String {
        #[cfg(feature = "m9-stage")]
        if let Some(raw) = self
            .layout
            .as_ref()
            .and_then(|l| l.rationales.get(&entry.span.start))
        {
            return raw.clone();
        }
        #[cfg(not(feature = "m9-stage"))]
        let _ = self;
        escape_str_lit(&entry.text)
    }

    pub(super) fn emit_relaxations(&mut self, rel: &RelaxationsDecl) {
        self.line("relaxations {");
        self.indent += 1;
        let wrap_all = rel.entries.iter().any(|e| {
            let vis = render_vis_prefix(e.vis.as_ref());
            let single = format!("{vis}{}: {}", e.name, self.rationale(e));
            self.indent * 2 + single.len() > MAX_WIDTH
        });
        for entry in &rel.entries {
            self.emit_comments(&entry.comments);
            self.emit_doc(entry.description.as_deref());
            let vis = render_vis_prefix(entry.vis.as_ref());
            let quoted = self.rationale(entry);
            if wrap_all {
                self.line(&format!("{vis}{}:", entry.name));
                self.indent += 1;
                self.line(&quoted);
                self.indent -= 1;
            } else {
                self.line(&format!("{vis}{}: {quoted}", entry.name));
            }
        }
        self.emit_comments(&rel.trailing_comments);
        self.indent -= 1;
        self.line("}");
    }

    pub(super) fn emit_datastore(&mut self, vis: &str, ds: &DatastoreDecl) {
        let head = format!("{vis}datastore {}: {}", ds.name, ds.kind);
        if !ds.has_body && ds.schemas.is_empty() && ds.trailing_comments.is_empty() {
            self.line(&head);
            return;
        }
        self.line(&format!("{head} {{"));
        self.indent += 1;
        for (idx, schema) in ds.schemas.iter().enumerate() {
            if idx > 0 {
                self.blank();
            }
            self.emit_schema(schema);
        }
        self.emit_comments(&ds.trailing_comments);
        self.indent -= 1;
        self.line("}");
    }

    fn emit_schema(&mut self, schema: &SchemaDecl) {
        self.emit_comments(&schema.comments);
        self.emit_doc(schema.description.as_deref());
        self.emit_bracket_attrs(
            &schema.bracket_attrs,
            #[cfg(feature = "m9-stage")]
            schema.span.start,
        );
        let vis = render_vis_prefix(schema.vis.as_ref());
        self.line(&format!("{vis}schema {} {{", schema.name));
        self.indent += 1;
        let mut prev_was_column = false;
        for (idx, member) in schema.members.iter().enumerate() {
            let is_constraint = !matches!(member.kind, SchemaMemberKind::Column(_));
            if idx > 0 && is_constraint && prev_was_column {
                self.blank();
            }
            self.emit_schema_member(member);
            prev_was_column = !is_constraint;
        }
        self.emit_comments(&schema.trailing_comments);
        self.indent -= 1;
        self.line("}");
    }

    fn emit_schema_member(&mut self, member: &SchemaMember) {
        self.emit_comments(&member.comments);
        self.emit_doc(member.description.as_deref());
        let attr_prefix = if member.bracket_attrs.is_empty() {
            String::new()
        } else {
            format!("[{}] ", render_attr_items(&member.bracket_attrs))
        };
        #[cfg(feature = "m9-stage")]
        let attr_prefix = if self.layout.is_some() {
            self.authored_prefix(member.span.start, true)
        } else {
            attr_prefix
        };
        match &member.kind {
            SchemaMemberKind::Pk(cols) => {
                self.line(&format!("{attr_prefix}pk({})", cols.join(", ")));
            }
            SchemaMemberKind::Unique(cols) => {
                self.line(&format!("{attr_prefix}unique({})", cols.join(", ")));
            }
            SchemaMemberKind::Fk(fk) => {
                self.line(&format!(
                    "{attr_prefix}fk({}) -> {}({})",
                    fk.columns.join(", "),
                    render_field_path(&fk.target_schema),
                    fk.target_columns.join(", ")
                ));
            }
            SchemaMemberKind::Column(col) => {
                let default_suffix = col
                    .default
                    .as_ref()
                    .map_or_else(String::new, |d| format!(" = {}", render_literal(d)));
                self.emit_typed_decl(
                    &format!("{attr_prefix}{}: ", col.name),
                    &col.ty,
                    &default_suffix,
                );
            }
        }
    }

    pub(super) fn emit_struct(&mut self, vis: &str, st: &StructDecl) {
        self.line(&format!("{vis}struct {} {{", st.name));
        self.indent += 1;
        for field in &st.fields {
            self.emit_field_decl(field, false);
        }
        self.emit_comments(&st.trailing_comments);
        self.indent -= 1;
        self.line("}");
    }

    pub(super) fn emit_field_decl(&mut self, field: &FieldDecl, trailing_comma: bool) {
        self.emit_comments(&field.comments);
        self.emit_doc(field.description.as_deref());
        let suffix = if trailing_comma { "," } else { "" };
        self.emit_typed_decl(&format!("{}: ", field.name), &field.ty, suffix);
    }

    /// Emits `<prefix><TypeExpr><suffix>`, expanding inline `BaseType::Record` onto multiple lines
    /// whenever any field has comments/docs, `trailing_comments` is non-empty, or the single line
    /// exceeds `MAX_WIDTH` (`#7`). Also unwraps `Option<{ ... }>` into `{ ... }?` losslessly.
    fn emit_typed_decl(&mut self, prefix: &str, ty: &TypeExpr, suffix: &str) {
        #[cfg(feature = "m9-stage")]
        if let Some(text) = self
            .layout
            .as_ref()
            .and_then(|l| l.type_layout(ty, self.indent))
        {
            self.line(&format!("{prefix}{text}{suffix}"));
            return;
        }
        let mut unwrapped = ty;
        let mut is_optional = ty.optional;
        while let BaseType::Option(inner) = &unwrapped.base {
            is_optional = true;
            unwrapped = inner.as_ref();
            is_optional |= unwrapped.optional;
        }
        if let BaseType::Record {
            fields,
            trailing_comments,
        } = &unwrapped.base
        {
            let opt_suffix = if is_optional { "?" } else { "" };
            let full_suffix = format!("{opt_suffix}{suffix}");
            let has_meta = !trailing_comments.is_empty()
                || fields.iter().any(|f| {
                    !f.comments.is_empty() || f.description.is_some() || has_record_meta(&f.ty)
                });
            if fields.is_empty() && trailing_comments.is_empty() {
                self.line(&format!("{prefix}{{}}{full_suffix}"));
                return;
            }
            let inline = format!("{prefix}{}{suffix}", render_type_expr(ty));
            if !has_meta && self.indent * 2 + inline.len() <= MAX_WIDTH {
                self.line(&inline);
            } else {
                self.line(&format!("{prefix}{{"));
                self.indent += 1;
                for f in fields {
                    self.emit_field_decl(f, true);
                }
                self.emit_comments(trailing_comments);
                self.indent -= 1;
                self.line(&format!("}}{full_suffix}"));
            }
            return;
        }
        self.line(&format!("{prefix}{}{suffix}", render_type_expr(ty)));
    }

    pub(super) fn emit_type(&mut self, vis: &str, ty: &TypeDecl) {
        match &ty.rhs {
            TypeRhs::Opaque => self.line(&format!("{vis}type {} = opaque", ty.name)),
            TypeRhs::Distinct(inner) => {
                self.emit_typed_decl(&format!("{vis}type {} = distinct ", ty.name), inner, "");
            }
            TypeRhs::Alias(inner) => {
                self.emit_typed_decl(&format!("{vis}type {} = ", ty.name), inner, "");
            }
        }
    }

    fn signature_type(&self, ty: &TypeExpr, depth: usize) -> String {
        #[cfg(feature = "m9-stage")]
        if let Some(text) = self.layout.as_ref().and_then(|l| l.type_layout(ty, depth)) {
            return text;
        }
        #[cfg(not(feature = "m9-stage"))]
        let _ = (self, depth);
        render_type_expr(ty)
    }

    fn signature_param(&self, param: &crate::syntax::ast::Param) -> String {
        param.ty.as_ref().map_or_else(
            || render_param(param),
            |ty| format!("{}: {}", param.name, self.signature_type(ty, self.indent)),
        )
    }

    fn signature_params(&self, params: &[crate::syntax::ast::Param]) -> String {
        #[cfg(feature = "m9-stage")]
        if self.layout.is_some() {
            return params
                .iter()
                .map(|p| self.signature_param(p))
                .collect::<Vec<_>>()
                .join(", ");
        }
        #[cfg(not(feature = "m9-stage"))]
        let _ = self;
        render_params(params)
    }

    pub(super) fn emit_extern_fn(&mut self, vis: &str, ef: &ExternFnDecl) {
        let params_inline = self.signature_params(&ef.params);
        let ret = self.signature_type(&ef.ret, self.indent);
        let single = format!("{vis}extern fn {}({params_inline}) -> {ret}", ef.name);
        if self.indent * 2 + single.len() <= MAX_WIDTH {
            self.line(&single);
        } else {
            self.line(&format!("{vis}extern fn {}(", ef.name));
            self.indent += 1;
            for param in &ef.params {
                self.line(&format!("{},", self.signature_param(param)));
            }
            self.indent -= 1;
            self.line(&format!(") -> {ret}"));
        }
    }

    pub(super) fn emit_invariant(&mut self, vis: &str, inv: &InvariantDecl) {
        self.line(&format!("{vis}invariant {} {{", inv.name));
        self.indent += 1;
        self.emit_comments(&inv.body_comments);
        match &inv.body {
            InvariantBody::Expr(expr) => self.line(&render_expr(expr)),
            InvariantBody::Pattern(pat) => {
                let single = render_pattern_call(pat);
                if self.indent * 2 + single.len() <= MAX_WIDTH {
                    self.line(&single);
                } else {
                    self.line(&format!("{}(", render_path(&pat.path)));
                    self.indent += 1;
                    for arg in &pat.args {
                        self.line(&format!("{},", render_attr_item(arg)));
                    }
                    self.indent -= 1;
                    self.line(")");
                }
            }
        }
        self.emit_comments(&inv.trailing_comments);
        self.indent -= 1;
        self.line("}");
    }

    pub(super) fn emit_component(&mut self, vis: &str, comp: &ComponentDecl) {
        self.line(&format!("{vis}component {} {{", comp.name));
        self.indent += 1;
        for (idx, member) in comp.members.iter().enumerate() {
            if idx > 0 {
                self.blank();
            }
            self.emit_comp_member(member);
        }
        self.emit_comments(&comp.trailing_comments);
        self.indent -= 1;
        self.line("}");
    }

    fn emit_comp_member(&mut self, member: &CompMember) {
        self.emit_comments(&member.comments);
        self.emit_doc(member.description.as_deref());
        self.emit_macro_attrs(&member.macro_attrs);
        self.emit_bracket_attrs(
            &member.bracket_attrs,
            #[cfg(feature = "m9-stage")]
            member.span.start,
        );
        let vis = render_vis_prefix(member.vis.as_ref());
        match &member.kind {
            CompMemberKind::Machine(m) => self.emit_machine(&vis, m),
            CompMemberKind::Port(p) => self.emit_port(&vis, p),
            CompMemberKind::Macro(mac) => self.emit_macro_decl(&vis, mac),
        }
    }

    pub(super) fn emit_machine(&mut self, vis: &str, machine: &MachineDecl) {
        match &machine.tail {
            MachineTail::Pattern(pat) => {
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
                    for arg in &pat.args {
                        self.line(&format!("{},", render_attr_item(arg)));
                    }
                    self.indent -= 1;
                    self.line(")");
                }
            }
            MachineTail::Inline {
                members,
                trailing_comments,
            } => {
                self.line(&format!("{vis}machine {} {{", machine.name));
                self.indent += 1;
                for member in members {
                    match member {
                        MachineMember::Counter(c) => {
                            self.emit_comments(&c.comments);
                            self.emit_doc(c.description.as_deref());
                            self.line(&format!(
                                "counter {}: {} = {}",
                                c.name,
                                self.signature_type(&c.ty, self.indent),
                                c.init
                            ));
                        }
                        MachineMember::Transition(tr) => {
                            self.emit_comments(&tr.comments);
                            self.emit_doc(tr.description.as_deref());
                            self.emit_bracket_attrs(
                                &tr.bracket_attrs,
                                #[cfg(feature = "m9-stage")]
                                tr.span.start,
                            );
                            #[cfg(feature = "m9-stage")]
                            if self
                                .layout
                                .as_ref()
                                .is_some_and(|l| l.state_sets.contains(&tr.span.start))
                            {
                                self.line(&super::transition_text(tr, true));
                                continue;
                            }
                            self.line(&render_transition(tr));
                        }
                    }
                }
                self.emit_comments(trailing_comments);
                self.indent -= 1;
                self.line("}");
            }
        }
    }

    fn emit_port(&mut self, vis: &str, port: &PortDecl) {
        let body = port.body.as_ref().filter(|b| {
            #[cfg(feature = "m9-stage")]
            if let Some(layout) = &self.layout {
                return !layout.plain_void.contains(&b.span.start);
            }
            !is_plain_void_body(b)
        });
        let params_inline = self.signature_params(&port.params);
        let sig_inline = format!("{vis}port {}({params_inline})", port.name);
        let brace_suffix = if body.is_some() { " {" } else { "" };

        if self.indent * 2 + sig_inline.len() + brace_suffix.len() <= MAX_WIDTH {
            self.line(&format!("{sig_inline}{brace_suffix}"));
        } else {
            self.line(&format!("{vis}port {}(", port.name));
            self.indent += 1;
            for param in &port.params {
                self.line(&format!("{},", self.signature_param(param)));
            }
            self.indent -= 1;
            self.line(&format!("){brace_suffix}"));
        }

        if let Some(body) = body {
            self.emit_port_body(body);
            self.line("}");
        }
    }

    fn emit_port_body(&mut self, body: &PortBody) {
        self.indent += 1;
        self.emit_comments(&body.requires_comments);
        if let Some(req) = &body.requires {
            self.line(&format!("requires: {}", render_expr(req)));
        }
        self.emit_comments(&body.returns_comments);
        if let Some(returns) = &body.returns {
            self.emit_returns_block(returns);
        }
        self.emit_comments(&body.ensures_comments);
        if let Some(ens) = &body.ensures {
            self.line(&format!("ensures: {}", render_expr(ens)));
        }
        self.emit_comments(&body.trailing_comments);
        self.indent -= 1;
    }

    fn emit_returns_block(&mut self, returns: &ReturnsBlock) {
        self.line("returns {");
        self.indent += 1;
        #[cfg(feature = "m9-stage")]
        if let Some(channels) = self
            .layout
            .as_ref()
            .and_then(|l| l.channels.get(&returns.span.start))
            .cloned()
        {
            for channel in channels {
                match channel.as_str() {
                    "ok" => {
                        if let Some(ok) = &returns.ok {
                            self.emit_ok_channel(ok);
                        }
                    }
                    "logic_err" => {
                        if let Some(specs) = &returns.logic_err {
                            self.emit_err_channel("logic_err", specs);
                        }
                    }
                    _ => {
                        if let Some(specs) = &returns.env_err {
                            self.emit_err_channel("env_err", specs);
                        }
                    }
                }
            }
        } else {
            self.emit_channels(returns);
        }
        #[cfg(not(feature = "m9-stage"))]
        self.emit_channels(returns);
        self.emit_comments(&returns.trailing_comments);
        self.indent -= 1;
        self.line("}");
    }

    fn emit_channels(&mut self, returns: &ReturnsBlock) {
        self.emit_comments(&returns.ok_comments);
        if let Some(ok) = &returns.ok {
            self.emit_ok_channel(ok);
        }
        self.emit_comments(&returns.logic_err_comments);
        if let Some(specs) = &returns.logic_err {
            self.emit_err_channel("logic_err", specs);
        }
        self.emit_comments(&returns.env_err_comments);
        if let Some(specs) = &returns.env_err {
            self.emit_err_channel("env_err", specs);
        }
    }

    fn emit_ok_channel(&mut self, ok: &OkChannel) {
        let ty = self.signature_type(&ok.ty, self.indent);
        if ok.guard.is_none() && ok.obl_mods.is_empty() {
            self.line(&format!("ok: {ty},"));
            return;
        }
        self.line(&format!("ok: {ty}"));
        self.indent += 1;
        let mut extras = Vec::new();
        if let Some(g) = &ok.guard {
            extras.push(format!("when {}", render_expr(g)));
        }
        for obl in &ok.obl_mods {
            extras.push(render_obl_mod(obl));
        }
        for (idx, line) in extras.iter().enumerate() {
            let comma = if idx + 1 == extras.len() { "," } else { "" };
            self.line(&format!("{line}{comma}"));
        }
        self.indent -= 1;
    }

    fn emit_err_channel(&mut self, channel: &str, specs: &[OutcomeSpec]) {
        if specs.is_empty() {
            self.line(&format!("{channel}: [],"));
            return;
        }
        let all_simple = specs
            .iter()
            .all(|s| s.guard.is_none() && s.obl_mods.is_empty());
        if all_simple {
            let tags: Vec<&str> = specs.iter().map(|s| s.tag.as_str()).collect();
            let single = format!("{channel}: [{}],", tags.join(", "));
            if self.indent * 2 + single.len() <= MAX_WIDTH {
                self.line(&single);
                return;
            }
        }
        self.line(&format!("{channel}: ["));
        self.indent += 1;
        for spec in specs {
            self.emit_outcome_spec(spec);
        }
        self.indent -= 1;
        self.line("],");
    }

    fn emit_outcome_spec(&mut self, spec: &OutcomeSpec) {
        let mut inline = spec.tag.clone();
        if let Some(g) = &spec.guard {
            let _ = write!(inline, " when {}", render_expr(g));
        }
        for obl in &spec.obl_mods {
            let _ = write!(inline, " {}", render_obl_mod(obl));
        }
        inline.push(',');
        if (spec.guard.is_none() && spec.obl_mods.is_empty())
            || (spec.guard.is_none() && self.indent * 2 + inline.len() <= MAX_WIDTH)
        {
            self.line(&inline);
            return;
        }
        self.line(&spec.tag);
        self.indent += 1;
        let mut extras = Vec::new();
        if let Some(g) = &spec.guard {
            extras.push(format!("when {}", render_expr(g)));
        }
        for obl in &spec.obl_mods {
            extras.push(render_obl_mod(obl));
        }
        for (idx, line) in extras.iter().enumerate() {
            let comma = if idx + 1 == extras.len() { "," } else { "" };
            self.line(&format!("{line}{comma}"));
        }
        self.indent -= 1;
    }

    pub(super) fn emit_macro_decl(&mut self, vis: &str, mac: &MacroDecl) {
        let head = format!("{vis}@{} {}", mac.path.join("::"), mac.name);
        #[cfg(feature = "m9-stage")]
        if mac.args.is_empty()
            && self
                .layout
                .as_ref()
                .is_some_and(|l| !l.keep_pair.contains(&mac.span.start))
        {
            if let Some(body) = &mac.body {
                self.line(&format!("{head} {{"));
                self.emit_macro_body(body, &mac.trailing_comments);
                self.line("}");
            } else {
                self.line(&head);
            }
            return;
        }
        let inline_args = render_attr_items(&mac.args);
        let open = format!("{head}({inline_args})");
        let brace_suffix = if mac.body.is_some() { " {" } else { "" };

        if self.indent * 2 + open.len() + brace_suffix.len() <= MAX_WIDTH {
            self.line(&format!("{open}{brace_suffix}"));
        } else {
            self.line(&format!("{head}("));
            self.indent += 1;
            for arg in &mac.args {
                self.line(&format!("{},", render_attr_item(arg)));
            }
            self.indent -= 1;
            self.line(&format!("){brace_suffix}"));
        }

        if let Some(body) = &mac.body {
            self.emit_macro_body(body, &mac.trailing_comments);
            self.line("}");
        }
    }

    fn emit_macro_body(
        &mut self,
        items: &[MacroBodyItem],
        trailing: &[crate::syntax::token::Comment],
    ) {
        self.indent += 1;
        for item in items {
            self.emit_comments(&item.comments);
            self.emit_doc(item.description.as_deref());
            match &item.kind {
                MacroBodyKind::Field(ty) => {
                    self.emit_typed_decl(&format!("{}: ", item.name), ty, "");
                }
                MacroBodyKind::Assign(val) => {
                    self.line(&format!("{} = {}", item.name, render_attr_val(val)));
                }
            }
        }
        self.emit_comments(trailing);
        self.indent -= 1;
    }
}

fn has_record_meta(ty: &TypeExpr) -> bool {
    match &ty.base {
        BaseType::Record {
            fields,
            trailing_comments,
        } => {
            !trailing_comments.is_empty()
                || fields.iter().any(|f| {
                    !f.comments.is_empty() || f.description.is_some() || has_record_meta(&f.ty)
                })
        }
        BaseType::Option(inner) => has_record_meta(inner),
        _ => false,
    }
}

fn is_plain_void_body(body: &PortBody) -> bool {
    if body.requires.is_some()
        || body.ensures.is_some()
        || !body.requires_comments.is_empty()
        || !body.returns_comments.is_empty()
        || !body.ensures_comments.is_empty()
        || !body.trailing_comments.is_empty()
    {
        return false;
    }
    let Some(ret) = &body.returns else {
        return true;
    };
    if !ret.ok_comments.is_empty()
        || !ret.logic_err_comments.is_empty()
        || !ret.env_err_comments.is_empty()
        || !ret.trailing_comments.is_empty()
    {
        return false;
    }
    if ret.logic_err.as_ref().is_some_and(|v| !v.is_empty())
        || ret.env_err.as_ref().is_some_and(|v| !v.is_empty())
    {
        return false;
    }
    ret.ok.as_ref().is_none_or(|ok| {
        matches!(
            ok.ty,
            TypeExpr {
                base: BaseType::Void,
                optional: false
            }
        ) && ok.guard.is_none()
            && ok.obl_mods.is_empty()
    })
}

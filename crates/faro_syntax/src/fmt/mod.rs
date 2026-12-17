//! Canonical, deterministic, lossless, idempotent formatter for `.faro` v0.2
//! (`docs/lang/03-faro-v0.2-syntax-spec.md`, `m1.md` Slice 3).

#[cfg(feature = "m9-stage")]
pub mod authored;
mod decls;
mod flows;

use std::fmt::Write as _;

use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, BinaryOp, CounterOp, ErrChannel, Expr, FieldPath, File,
    ImportSpec, ImportTail, InstantUnit, Literal, MacroAttr, OblMod, Param, Path, PatternCall,
    RangeSpec, TextUnit, TopEntry, TopEntryKind, TransitionRhs, TransitionRule, TransitionTarget,
    TransitionTrigger, TypeExpr, UnaryOp, Visibility,
};
use crate::syntax::ast_flow::{CallArg, TerminalTransfer};
use crate::syntax::token::Comment;

pub(super) const MAX_WIDTH: usize = 100;
/// Single-line cap for short `[...]` prefix attribute lists (up to 3 items).
const BRACKET_INLINE_MAX_WIDTH: usize = 112;
const BRACKET_INLINE_MAX_ITEMS: usize = 3;

/// Formats a parsed `.faro` v0.2 [`File`] into canonical `.faro` source text.
#[must_use]
pub fn format_file(file: &File) -> String {
    let mut f = Formatter::new();
    f.emit_file(file);
    f.finish()
}

pub(super) struct Formatter {
    #[cfg(feature = "m9-stage")]
    layout: Option<authored::Layout>,
    pub(super) out: String,
    pub(super) indent: usize,
}

impl Formatter {
    const fn new() -> Self {
        Self {
            #[cfg(feature = "m9-stage")]
            layout: None,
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

    pub(super) fn write_indent(&mut self) {
        for _ in 0..self.indent {
            self.out.push_str("  ");
        }
    }

    pub(super) fn line(&mut self, text: &str) {
        self.write_indent();
        self.out.push_str(text);
        self.out.push('\n');
    }

    pub(super) fn blank(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with("\n\n") {
            self.out.push('\n');
        }
    }

    pub(super) fn emit_comments(&mut self, comments: &[Comment]) {
        #[cfg(feature = "m9-stage")]
        if self.layout.is_some() {
            // The authored path inserts trivia at its exact token gap.
            return;
        }
        for comment in comments {
            if comment.is_block {
                for (idx, raw_line) in comment.text.lines().enumerate() {
                    let trimmed = raw_line.trim_end();
                    if idx == 0 {
                        self.line(trimmed);
                    } else if trimmed.is_empty() {
                        self.out.push('\n');
                    } else {
                        self.out.push_str(trimmed);
                        self.out.push('\n');
                    }
                }
            } else {
                for raw_line in comment.text.lines() {
                    self.line(raw_line.trim_end());
                }
            }
        }
    }

    pub(super) fn emit_doc(&mut self, description: Option<&str>) {
        if let Some(desc) = description {
            for raw_line in desc.split('\n') {
                if raw_line.is_empty() {
                    self.line("///");
                } else {
                    self.line(&format!("/// {raw_line}"));
                }
            }
        }
    }

    pub(super) fn emit_macro_attrs(&mut self, attrs: &[MacroAttr]) {
        for attr in attrs {
            let inline = render_macro_attr(attr);
            if self.indent * 2 + inline.len() <= MAX_WIDTH {
                self.line(&inline);
            } else if let Some(args) = &attr.args {
                self.line(&format!("@{}(", attr.path.join("::")));
                self.indent += 1;
                for arg in args {
                    self.line(&format!("{},", render_attr_item(arg)));
                }
                self.indent -= 1;
                self.line(")");
            } else {
                self.line(&inline);
            }
        }
    }

    pub(super) fn emit_bracket_attrs(
        &mut self,
        attrs: &[AttrItem],
        #[cfg(feature = "m9-stage")] owner: usize,
    ) {
        #[cfg(feature = "m9-stage")]
        if self.layout.is_some() {
            self.authored_prefix(owner, false);
            return;
        }
        if attrs.is_empty() {
            return;
        }
        let inline = format!("[{}]", render_attr_items(attrs));
        if attrs.len() <= BRACKET_INLINE_MAX_ITEMS
            && self.indent * 2 + inline.len() <= BRACKET_INLINE_MAX_WIDTH
        {
            self.line(&inline);
        } else {
            self.line("[");
            self.indent += 1;
            for item in attrs {
                self.line(&format!("{},", render_attr_item(item)));
            }
            self.indent -= 1;
            self.line("]");
        }
    }

    fn emit_file(&mut self, file: &File) {
        self.emit_comments(&file.header_comments);
        if let Some(version) = &file.version {
            self.line(&format!("faro {version}"));
            self.blank();
        }
        self.emit_comments(&file.namespace_comments);
        self.emit_doc(file.description.as_deref());
        self.line(&format!("namespace {}", render_path(&file.namespace)));

        let mut prev_is_header = false;
        for (idx, entry) in file.entries.iter().enumerate() {
            let is_header = matches!(entry.kind, TopEntryKind::Import(_) | TopEntryKind::Use(_));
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
        self.emit_doc(entry.description.as_deref());
        self.emit_macro_attrs(&entry.macro_attrs);
        self.emit_bracket_attrs(
            &entry.bracket_attrs,
            #[cfg(feature = "m9-stage")]
            entry.span.start,
        );
        let vis = render_vis_prefix(entry.vis.as_ref());
        match &entry.kind {
            TopEntryKind::Import(spec) => {
                self.line(&format!("{vis}import {}", render_import_spec(spec)));
            }
            TopEntryKind::Use(spec) => {
                self.line(&format!("use {}", render_import_spec(spec)));
            }
            TopEntryKind::Relaxations(rel) => self.emit_relaxations(rel),
            TopEntryKind::Datastore(ds) => self.emit_datastore(&vis, ds),
            TopEntryKind::Struct(st) => self.emit_struct(&vis, st),
            TopEntryKind::Type(ty) => self.emit_type(&vis, ty),
            TopEntryKind::ExternFn(ef) => self.emit_extern_fn(&vis, ef),
            TopEntryKind::Lock(decl) => self.line(&format!("{vis}lock {}", decl.name)),
            TopEntryKind::Obligation(decl) => {
                self.line(&format!("{vis}obligation {}", decl.name));
            }
            TopEntryKind::Source(decl) => self.line(&format!("{vis}source {}", decl.name)),
            TopEntryKind::Invariant(inv) => self.emit_invariant(&vis, inv),
            TopEntryKind::Machine(m) => self.emit_machine(&vis, m),
            TopEntryKind::Component(comp) => self.emit_component(&vis, comp),
            TopEntryKind::Flow(flow) => self.emit_flow(&vis, flow),
            TopEntryKind::Macro(mac) => self.emit_macro_decl(&vis, mac),
        }
    }
}

/// Renders a canonical visibility prefix, stripping redundant `internal`.
#[must_use]
pub fn render_vis_prefix(vis: Option<&Visibility>) -> String {
    match vis {
        None | Some(Visibility::Internal) => String::new(),
        Some(Visibility::Pub) => "pub ".to_owned(),
        Some(Visibility::PubParent) => "pub(parent) ".to_owned(),
        Some(Visibility::PubIn(path)) => format!("pub(in {}) ", render_path(path)),
    }
}

/// Renders a `::`-separated [`Path`].
#[must_use]
pub fn render_path(path: &Path) -> String {
    path.segments.join("::")
}

/// Renders a comma-separated list of [`Path`]s.
#[must_use]
pub fn render_paths(paths: &[Path]) -> String {
    paths.iter().map(render_path).collect::<Vec<_>>().join(", ")
}

/// Renders a [`FieldPath`] (`Path` followed by `.field` projections).
#[must_use]
pub fn render_field_path(fp: &FieldPath) -> String {
    let mut out = render_path(&fp.path);
    for field in &fp.fields {
        out.push('.');
        out.push_str(field);
    }
    out
}

/// Renders an `import` / `use` specification.
#[must_use]
pub fn render_import_spec(spec: &ImportSpec) -> String {
    let base = render_path(&spec.path);
    match &spec.tail {
        ImportTail::Plain => base,
        ImportTail::Alias(alias) => format!("{base} as {alias}"),
        ImportTail::Group(items) => {
            let rendered: Vec<String> = items
                .iter()
                .map(|it| {
                    it.alias
                        .as_ref()
                        .map_or_else(|| it.name.clone(), |a| format!("{} as {a}", it.name))
                })
                .collect();
            format!("{base}::{{{}}}", rendered.join(", "))
        }
    }
}

/// Renders a canonical [`TypeExpr`], normalizing `Option<T>` to `T?`.
#[must_use]
pub fn render_type_expr(ty: &TypeExpr) -> String {
    if let BaseType::Option(inner) = &ty.base {
        let mut unwrapped = inner.as_ref();
        while let BaseType::Option(next) = &unwrapped.base {
            unwrapped = next.as_ref();
        }
        return format!("{}?", render_base_type(&unwrapped.base));
    }
    let base = render_base_type(&ty.base);
    if ty.optional {
        format!("{base}?")
    } else {
        base
    }
}

fn render_base_type(base: &BaseType) -> String {
    match base {
        BaseType::Void => "void".to_owned(),
        BaseType::Bool => "Bool".to_owned(),
        BaseType::Uuid => "Uuid".to_owned(),
        BaseType::Int(None) => "Int".to_owned(),
        BaseType::Int(Some(r)) => format!("Int({})", render_range(r)),
        BaseType::Decimal {
            precision,
            scale,
            rounding,
        } => format!("Decimal({precision}, {scale}, rounding: {rounding})"),
        BaseType::Text { range, unit } => {
            let u = match unit {
                TextUnit::Bytes => "bytes",
                TextUnit::Codepoints => "codepoints",
            };
            format!("Text({}, {u})", render_range(range))
        }
        BaseType::Bytes(r) => format!("Bytes({})", render_range(r)),
        BaseType::Instant(unit) => match unit {
            InstantUnit::Ms => "Instant(ms)".to_owned(),
            InstantUnit::Us => "Instant(us)".to_owned(),
        },
        BaseType::Enum(tags) => format!("Enum[{}]", tags.join(", ")),
        BaseType::Id(fp) => format!("Id<{}>", render_field_path(fp)),
        BaseType::Row(fp) => format!("Row<{}>", render_field_path(fp)),
        BaseType::Pick { schema, fields } => {
            format!(
                "Pick<{}, [{}]>",
                render_field_path(schema),
                fields.join(", ")
            )
        }
        BaseType::Fk { schema, column } => {
            format!("Fk<{}({column})>", render_field_path(schema))
        }
        BaseType::List { elem, range } => {
            let mut s = format!("List<{}>", render_type_expr(elem));
            if let Some(r) = range {
                let _ = write!(s, "({})", render_range(r));
            }
            s
        }
        BaseType::Map { key, value, range } => {
            let mut s = format!(
                "Map<{}, {}>",
                render_type_expr(key),
                render_type_expr(value)
            );
            if let Some(r) = range {
                let _ = write!(s, "({})", render_range(r));
            }
            s
        }
        BaseType::Option(inner) => format!("{}?", render_type_expr(inner)),
        BaseType::Record { fields, .. } => {
            if fields.is_empty() {
                "{}".to_owned()
            } else {
                let rendered: Vec<String> = fields
                    .iter()
                    .map(|f| format!("{}: {}", f.name, render_type_expr(&f.ty)))
                    .collect();
                format!("{{ {} }}", rendered.join(", "))
            }
        }
        BaseType::Named(fp) => render_field_path(fp),
    }
}

/// Renders a [`RangeSpec`].
#[must_use]
pub fn render_range(range: &RangeSpec) -> String {
    let lo = range.lo.as_deref().unwrap_or("");
    let hi = range.hi.as_deref().unwrap_or("");
    format!("{lo}..{hi}")
}

/// Renders a [`Literal`].
#[must_use]
pub fn render_literal(lit: &Literal) -> String {
    match lit {
        Literal::Int(s) | Literal::Dec(s) | Literal::Str(s) | Literal::Tag(s) => s.clone(),
        Literal::Bool(true) => "true".to_owned(),
        Literal::Bool(false) => "false".to_owned(),
        Literal::None => "None".to_owned(),
    }
}

/// Renders a single [`Param`].
#[must_use]
pub fn render_param(param: &Param) -> String {
    param.ty.as_ref().map_or_else(
        || param.name.clone(),
        |ty| format!("{}: {}", param.name, render_type_expr(ty)),
    )
}

/// Renders a comma-separated parameter list.
#[must_use]
pub fn render_params(params: &[Param]) -> String {
    params
        .iter()
        .map(render_param)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Renders a generic decorator [`MacroAttr`].
#[must_use]
pub fn render_macro_attr(attr: &MacroAttr) -> String {
    let name = attr.path.join("::");
    attr.args.as_ref().map_or_else(
        || format!("@{name}"),
        |args| format!("@{name}({})", render_attr_items(args)),
    )
}

/// Renders a [`PatternCall`].
#[must_use]
pub fn render_pattern_call(pat: &PatternCall) -> String {
    format!(
        "{}({})",
        render_path(&pat.path),
        render_attr_items(&pat.args)
    )
}

/// Renders a comma-separated list of [`AttrItem`]s.
#[must_use]
pub fn render_attr_items(items: &[AttrItem]) -> String {
    items
        .iter()
        .map(render_attr_item)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Renders a single [`AttrItem`].
#[must_use]
pub fn render_attr_item(item: &AttrItem) -> String {
    match item {
        AttrItem::Positional(v) => render_attr_val(v),
        AttrItem::Named { key, value } => {
            let k = match key {
                AttrKey::Word(w) => w.clone(),
                AttrKey::FieldPath(fp) => render_field_path(fp),
            };
            format!("{k}: {}", render_attr_val(value))
        }
    }
}

/// Renders an [`AttrVal`].
#[must_use]
pub fn render_attr_val(val: &AttrVal) -> String {
    match val {
        AttrVal::List { items, fat_arrow } => {
            let inner: Vec<String> = items.iter().map(render_attr_val).collect();
            let mut s = format!("[{}]", inner.join(", "));
            if let Some(target) = fat_arrow {
                let _ = write!(s, " => {}", render_path(target));
            }
            s
        }
        AttrVal::Spread(fp) => format!("...{}", render_field_path(fp)),
        AttrVal::Wildcard => "*".to_owned(),
        AttrVal::Record(fields) => {
            if fields.is_empty() {
                "{}".to_owned()
            } else {
                let rendered: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{k}: {}", render_attr_val(v)))
                    .collect();
                format!("{{ {} }}", rendered.join(", "))
            }
        }
        AttrVal::Range(r) => render_range(r),
        AttrVal::Expr(e) => render_expr(e),
    }
}

/// Renders a [`FaroExpr`](Expr).
#[must_use]
pub fn render_expr(expr: &Expr) -> String {
    match expr {
        Expr::Literal(lit) => render_literal(lit),
        Expr::Some(inner) => format!("Some({})", render_expr(inner)),
        Expr::Obligation { any_active, target } => {
            let kind = if *any_active { "any_active" } else { "active" };
            format!("obligation.{kind}({})", render_path(target))
        }
        Expr::Record(fields) => {
            if fields.is_empty() {
                "{}".to_owned()
            } else {
                let rendered: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{k}: {}", render_expr(v)))
                    .collect();
                format!("{{ {} }}", rendered.join(", "))
            }
        }
        Expr::FieldPath(fp) => render_field_path(fp),
        Expr::Call { callee, args } => {
            format!("{}({})", render_field_path(callee), render_attr_items(args))
        }
        Expr::Paren(inner) => format!("({})", render_expr(inner)),
        Expr::Unary { op, expr } => {
            let sym = match op {
                UnaryOp::Not => "!",
                UnaryOp::Neg => "-",
            };
            format!("{sym}{}", render_expr(expr))
        }
        Expr::Binary { op, left, right } => {
            let sym = match op {
                BinaryOp::Implies => "implies",
                BinaryOp::Or => "||",
                BinaryOp::And => "&&",
                BinaryOp::Eq => "==",
                BinaryOp::Ne => "!=",
                BinaryOp::Lt => "<",
                BinaryOp::Le => "<=",
                BinaryOp::Gt => ">",
                BinaryOp::Ge => ">=",
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
            };
            format!("{} {sym} {}", render_expr(left), render_expr(right))
        }
        Expr::InList { expr, items } => {
            let list: Vec<String> = items.iter().map(render_literal).collect();
            format!("{} in [{}]", render_expr(expr), list.join(", "))
        }
        Expr::InRange { expr, range } => {
            format!("{} in {}", render_expr(expr), render_range(range))
        }
    }
}

/// Renders an inline [`OblMod`] clause.
#[must_use]
pub fn render_obl_mod(obl: &OblMod) -> String {
    match obl {
        OblMod::Creates(paths) => format!("creates [{}]", render_paths(paths)),
        OblMod::Discharges(paths) => format!("discharges [{}]", render_paths(paths)),
        OblMod::DischargesIfActive(paths) => {
            format!("discharges_if_active [{}]", render_paths(paths))
        }
        OblMod::Transforms { from, to } => {
            format!("transforms [{}] => {}", render_paths(from), render_path(to))
        }
    }
}

/// Renders a single [`TransitionRule`] (excluding its leading comments, doc, and prefix attrs).
#[must_use]
pub fn render_transition(rule: &TransitionRule) -> String {
    transition_text(rule, false)
}

fn transition_text(rule: &TransitionRule, bracketed: bool) -> String {
    let mut out = String::new();
    if let Some(name) = &rule.name {
        let _ = write!(out, "{name}: ");
    }
    if rule.from.len() == 1 && !bracketed {
        out.push_str(&rule.from[0]);
    } else {
        let _ = write!(out, "[{}]", rule.from.join(", "));
    }
    out.push_str(" -> ");
    match &rule.rhs {
        TransitionRhs::Normal {
            to,
            trigger,
            guard,
            updates,
        } => {
            match to {
                TransitionTarget::Tag(t) => out.push_str(t),
                TransitionTarget::SelfState => out.push_str("self"),
            }
            out.push_str(" on ");
            match trigger {
                TransitionTrigger::Timer(ev) => {
                    let _ = write!(out, "timer({ev})");
                }
                TransitionTrigger::Port { port, err } => {
                    out.push_str(&render_field_path(port));
                    if let Some((ch, tag)) = err {
                        let ch_name = match ch {
                            ErrChannel::LogicErr => "logic_err",
                            ErrChannel::EnvErr => "env_err",
                        };
                        let _ = write!(out, ".{ch_name}({tag})");
                    }
                }
            }
            if let Some(g) = guard {
                let _ = write!(out, " when {}", render_expr(g));
            }
            if !updates.is_empty() {
                let parts: Vec<String> = updates
                    .iter()
                    .map(|u| {
                        let sym = match u.op {
                            CounterOp::AddAssign => "+=",
                            CounterOp::SubAssign => "-=",
                        };
                        format!("{} {sym} {}", u.counter, u.amount)
                    })
                    .collect();
                let _ = write!(out, " {{ {} }}", parts.join(", "));
            }
        }
        TransitionRhs::Uncertain {
            outcomes,
            port,
            env_tag,
        } => {
            let _ = write!(
                out,
                "uncertain[{}] on {}.env_err({env_tag})",
                outcomes.join(", "),
                render_field_path(port)
            );
        }
    }
    out
}

/// Renders a single [`CallArg`].
#[must_use]
pub fn render_call_arg(arg: &CallArg) -> String {
    arg.name.as_ref().map_or_else(
        || render_expr(&arg.value),
        |n| format!("{n}: {}", render_expr(&arg.value)),
    )
}

/// Renders a [`TerminalTransfer`].
#[must_use]
pub fn render_terminal_transfer(transfer: &TerminalTransfer) -> String {
    match transfer {
        TerminalTransfer::Goto(step) => format!("goto {step}"),
        TerminalTransfer::ReturnOk(None) => "return ok()".to_owned(),
        TerminalTransfer::ReturnOk(Some(e)) => format!("return ok({})", render_expr(e)),
        TerminalTransfer::ReturnLogicErr(tag) => format!("return logic_err({tag})"),
        TerminalTransfer::ReturnEnvErr(tag) => format!("return env_err({tag})"),
    }
}

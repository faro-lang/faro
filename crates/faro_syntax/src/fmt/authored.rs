//! Candidate formatting uses the ordinary declaration emitters. Source metadata
//! supplies each unexpanded settings list, section order and comment gap.
use super::{
    BRACKET_INLINE_MAX_ITEMS, BRACKET_INLINE_MAX_WIDTH, Formatter, MAX_WIDTH, render_attr_val,
    render_path, render_vis_prefix,
};
use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{BaseType, TopEntryKind, TypeExpr};
use crate::syntax::authored::{
    AttrsDecl, Document, Entry, Formal, Node, Operand, PolicyLiteral, PolicyType, Role, Setting,
    SiteRole, Source,
};
use crate::syntax::{
    lexer,
    token::{Token, TokenKind as K},
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Format a complete candidate document in authored order.
///
/// # Errors
/// Returns original diagnostics for recovered syntax. Fails closed if a
/// production or trivia gap cannot be associated with the emitted layout.
pub fn format(document: &Document) -> Result<String, Vec<Diagnostic>> {
    if !document.errors.is_empty() {
        return Err(document.errors.clone());
    }
    let source = &document.source;
    let mut normalization = BTreeMap::new();
    let mut f = Formatter::new();
    f.layout = Some(Layout::new(source, &mut normalization));
    if let Some(version) = &document.version {
        f.line(&format!("faro {version}"));
        f.blank();
    }
    f.emit_doc(document.description.as_deref());
    f.line(&format!("namespace {}", render_path(&document.namespace)));
    let mut previous_import = false;
    for entry in &document.entries {
        let import = matches!(entry,Entry::Ordinary{declaration,..} if matches!(declaration.kind,TopEntryKind::Import(_)|TopEntryKind::Use(_)));
        if !previous_import || !import {
            f.blank();
        }
        previous_import = import;
        match entry {
            Entry::Ordinary { declaration, .. } => f.emit_top_entry(declaration),
            Entry::Attrs(decl) => {
                let Some(site) = source.sites.get(decl.site) else {
                    return Err(failure(Span::default()));
                };
                let start = source
                    .nodes
                    .get(decl.node.0)
                    .ok_or_else(|| failure(Span::default()))?
                    .span
                    .start;
                f.emit_definition(start, decl, &site.items);
            }
        }
    }
    restore(source, &normalization, &f.finish())
}

fn failure(span: Span) -> Vec<Diagnostic> {
    vec![Diagnostic::error(
        "E_PARSE",
        span,
        "authored production does not match formatted source",
    )]
}

/// Layout decisions keyed by the exact span start of a recorded owner.
/// No lookup by name or by token spelling, including for anonymous blocks.
#[derive(Default)]
pub(super) struct Layout {
    notes: BTreeSet<usize>,
    inline_notes: BTreeMap<(usize, SiteRole), Vec<InlineNote>>,
    pub(super) rationales: BTreeMap<usize, String>,
    pub(super) sites: BTreeMap<(usize, SiteRole), Vec<String>>,
    pub(super) channels: BTreeMap<usize, Vec<String>>,
    pub(super) sections: BTreeMap<usize, Vec<String>>,
    pub(super) state_sets: BTreeSet<usize>,
    pub(super) keep_pair: BTreeSet<usize>,
    pub(super) plain_void: BTreeSet<usize>,
}

#[derive(Clone, Copy)]
enum Rewrite {
    Elide,
    Optional,
}

impl Layout {
    fn new(source: &Source, edits: &mut BTreeMap<usize, Rewrite>) -> Self {
        let mut layout = Self::default();
        for site in &source.sites {
            if let Some(owner) = source.nodes.get(site.owner.0) {
                if let Some(node) = source.nodes.get(site.node.0) {
                    let from = match site.role {
                        SiteRole::Definition => owner.tokens.start,
                        SiteRole::Retry => node.tokens.start.saturating_sub(1),
                        _ => node.tokens.start,
                    };
                    if let Some(tokens) = source.tokens.get(from..node.tokens.end)
                        && has_comments(tokens)
                    {
                        layout
                            .inline_notes
                            .insert((owner.span.start, site.role), inline_notes(tokens));
                    }
                }
                layout.sites.insert(
                    (owner.span.start, site.role),
                    site.items.iter().map(setting_text).collect(),
                );
            }
        }
        for node in &source.nodes {
            let Some(parent) = node.parent.and_then(|id| source.nodes.get(id.0)) else {
                continue;
            };
            let Some(tokens) = source.tokens.get(node.tokens.clone()) else {
                continue;
            };
            let Some(first) = tokens.first() else {
                continue;
            };
            let owner = parent.span.start;
            match node.role {
                Role::Field if has_comments(tokens) || first.kind == K::DocComment => {
                    layout.notes.insert(node.span.start);
                }
                Role::Relaxation => {
                    if let Some(raw) = tokens.iter().find(|t| t.kind == K::StrLit) {
                        layout.rationales.insert(node.span.start, raw.text.clone());
                    }
                }
                Role::Channel => layout
                    .channels
                    .entry(owner)
                    .or_default()
                    .push(first.text.clone()),
                Role::Section => layout
                    .sections
                    .entry(owner)
                    .or_default()
                    .push(first.text.clone()),
                Role::StateSet if first.kind == K::LBracket => {
                    layout.state_sets.insert(owner);
                }
                Role::Arguments if parent.role == Role::Generator && tokens.len() == 2 => {
                    if has_comments(tokens) {
                        layout.keep_pair.insert(owner);
                    } else {
                        elide(node, edits);
                    }
                }
                Role::PortBody if !has_comments(tokens) && plain_void(tokens) => {
                    layout.plain_void.insert(node.span.start);
                    elide(node, edits);
                }
                Role::Visibility if first.kind == K::KwInternal => elide(node, edits),
                Role::Type => type_edits(source, node, parent, edits),
                _ => {}
            }
        }
        layout
    }
}

struct InlineNote {
    ordinal: usize,
    text: String,
    block: bool,
}

// Attach comments to normalized gaps before measuring. Leading trivia on
// the first surviving token is emitted above the prefix. A removed comma
// merges the comments on either side into the same gap before the closer.
fn inline_notes(tokens: &[Token]) -> Vec<InlineNote> {
    let mut notes = Vec::new();
    let mut ordinal = 0;
    for (i, t) in tokens.iter().enumerate() {
        if ordinal == 0 && matches!(t.kind, K::DocComment | K::KwInternal) {
            continue;
        }
        if ordinal != 0 {
            notes.extend(t.leading_comments.iter().map(|c| InlineNote {
                ordinal,
                text: c.text.clone(),
                block: c.is_block,
            }));
        }
        if t.kind != K::Comma || !tokens.get(i + 1).is_some_and(|n| closing(n.kind)) {
            ordinal += 1;
        }
    }
    notes
}

fn push_inline(out: &mut String, text: &str, next: K) {
    if !out.ends_with([' ', '\n']) {
        out.push(' ');
    }
    out.push_str(text);
    if !separator(next) {
        out.push(' ');
    }
}

// Use the actual inline layout and the same spacing rule as final emission.
// No punctuation-specific estimate is needed even for multiple comments.
fn measured(inline: &str, notes: &[InlineNote]) -> usize {
    let canonical = lexer::lex(inline);
    let mut output = String::new();
    let mut offset = 0;
    for note in notes {
        if !note.block || note.text.contains('\n') {
            return usize::MAX;
        }
        let Some(token) = canonical.tokens.get(note.ordinal) else {
            return usize::MAX;
        };
        let Some(prefix) = inline.get(offset..token.span.start) else {
            return usize::MAX;
        };
        output.push_str(prefix);
        push_inline(&mut output, &note.text, token.kind);
        offset = token.span.start;
    }
    output
        .len()
        .saturating_add(inline.len().saturating_sub(offset))
}

fn has_comments(tokens: &[Token]) -> bool {
    tokens.iter().any(|t| !t.leading_comments.is_empty())
}

fn plain_void(tokens: &[Token]) -> bool {
    let words = tokens
        .iter()
        .filter(|t| !separator(t.kind))
        .map(|t| t.text.as_str())
        .collect::<Vec<_>>();
    matches!(
        words.as_slice(),
        ["{", "}"]
            | ["{", "returns", "{", "}", "}"]
            | ["{", "returns", "{", "ok", ":", "void", "}", "}"]
    )
}

fn elide(node: &Node, edits: &mut BTreeMap<usize, Rewrite>) {
    edits.extend(node.tokens.clone().map(|i| (i, Rewrite::Elide)));
}

fn is_wrapper(source: &Source, node: &Node) -> bool {
    node.role == Role::Type
        && source
            .tokens
            .get(node.tokens.clone())
            .is_some_and(|tokens| {
                tokens.first().is_some_and(|t| t.text == "Option")
                    && tokens.get(1).is_some_and(|t| t.kind == K::Lt)
            })
}

fn type_edits(source: &Source, node: &Node, parent: &Node, edits: &mut BTreeMap<usize, Rewrite>) {
    let nested = is_wrapper(source, parent);
    let wrapper = is_wrapper(source, node);
    if !wrapper && !nested {
        return;
    }
    let mut end = node.tokens.end.saturating_sub(1);
    if source
        .tokens
        .get(end)
        .is_some_and(|t| t.kind == K::Question)
    {
        edits.insert(end, Rewrite::Elide);
        end = end.saturating_sub(1);
    }
    if wrapper {
        edits.insert(node.tokens.start, Rewrite::Elide);
        edits.insert(node.tokens.start.saturating_add(1), Rewrite::Elide);
        edits.insert(
            end,
            if nested {
                Rewrite::Elide
            } else {
                Rewrite::Optional
            },
        );
    }
}

impl Formatter {
    fn width(&self, owner: usize, role: SiteRole, inline: &str) -> usize {
        let width = self
            .layout
            .as_ref()
            .and_then(|l| l.inline_notes.get(&(owner, role)))
            .filter(|notes| !notes.is_empty())
            .map_or_else(|| inline.len(), |notes| measured(inline, notes));
        (self.indent * 2).saturating_add(width)
    }

    fn emit_definition(&mut self, start: usize, decl: &AttrsDecl, items: &[Setting]) {
        self.emit_doc(decl.description.as_deref());
        let mut head = format!(
            "{}attrs {}",
            render_vis_prefix(decl.vis.as_ref()),
            decl.name
        );
        if !decl.formals.is_empty() {
            let formals = decl.formals.iter().map(formal_text).collect::<Vec<_>>();
            let _ = write!(head, "({})", formals.join(", "));
        }
        let items = items.iter().map(setting_text).collect::<Vec<_>>();
        let inline = format!("{head} = [{}]", items.join(", "));
        if self.width(start, SiteRole::Definition, &inline) <= MAX_WIDTH {
            self.line(&inline);
        } else {
            self.multiline_settings(&format!("{head} = ["), &items, "]");
        }
    }

    fn multiline_settings(&mut self, head: &str, items: &[String], close: &str) {
        self.line(head);
        self.indent += 1;
        for item in items {
            self.line(&format!("{item},"));
        }
        self.indent -= 1;
        self.line(close);
    }

    fn site_items(&self, owner: usize, role: SiteRole) -> Option<Vec<String>> {
        self.layout.as_ref()?.sites.get(&(owner, role)).cloned()
    }

    /// The schema member emitter can share the short prefix line.
    pub(super) fn authored_prefix(&mut self, owner: usize, member: bool) -> String {
        let Some(items) = self.site_items(owner, SiteRole::Bracket) else {
            return String::new();
        };
        let inline = format!("[{}]", items.join(", "));
        if items.len() <= BRACKET_INLINE_MAX_ITEMS
            && self.width(owner, SiteRole::Bracket, &inline) <= BRACKET_INLINE_MAX_WIDTH
        {
            if member {
                return format!("{inline} ");
            }
            self.line(&inline);
        } else {
            self.multiline_settings("[", &items, "]");
        }
        String::new()
    }

    /// Emit an ordered retry or concurrency list.
    pub(super) fn authored_clause(&mut self, owner: usize, role: SiteRole) {
        let Some(items) = self.site_items(owner, role) else {
            return;
        };
        if role == SiteRole::Concurrency {
            self.multiline_settings("concurrency {", &items, "}");
        } else {
            let inline = format!("retry({})", items.join(", "));
            if self.width(owner, role, &inline) <= MAX_WIDTH {
                self.line(&inline);
            } else {
                self.multiline_settings("retry(", &items, ")");
            }
        }
    }
}

fn literal_text(value: &PolicyLiteral) -> String {
    match value {
        PolicyLiteral::Bool(b) => b.to_string(),
        PolicyLiteral::Int(i) => i.clone(),
    }
}

fn formal_text(formal: &Formal) -> String {
    let ty = match &formal.ty {
        PolicyType::Bool => "Bool".to_owned(),
        PolicyType::Int(None) => "Int".to_owned(),
        PolicyType::Int(Some((lo, hi))) => format!("Int({lo}..{hi})"),
    };
    let mut result = format!("{}: {ty}", formal.name);
    if let Some(default) = &formal.default {
        let _ = write!(result, " = {}", literal_text(default));
    }
    result
}

fn setting_text(setting: &Setting) -> String {
    match setting {
        Setting::Flag { name, .. } => name.clone(),
        Setting::Named { key, value, .. } => format!("{key}: {}", render_attr_val(value)),
        Setting::Spread { path, actuals, .. } => {
            let mut spread = format!("...{}", render_path(path));
            if let Some(actuals) = actuals {
                let args = actuals
                    .args
                    .iter()
                    .map(|arg| {
                        let value = match &arg.value {
                            Operand::Forward(name) => name.clone(),
                            Operand::Literal(value) => literal_text(value),
                        };
                        format!("{}: {value}", arg.label)
                    })
                    .collect::<Vec<_>>();
                let _ = write!(spread, "({})", args.join(", "));
            }
            spread
        }
    }
}

const fn closing(kind: K) -> bool {
    matches!(kind, K::RBrace | K::RBracket | K::RParen)
}

const fn separator(kind: K) -> bool {
    matches!(kind, K::Comma | K::Semi)
}

// Align the two tapes monotonically. A gap never searches forward for a
// matching name, so repeated equal tokens cannot cause comment drift.
// Optional separators are the only tokens that can be inserted or removed
// outside the explicit production-specific normalizations above.
fn restore(
    source: &Source,
    edits: &BTreeMap<usize, Rewrite>,
    layout: &str,
) -> Result<String, Vec<Diagnostic>> {
    let lexed = lexer::lex(layout);
    if !lexed.diagnostics.is_empty() {
        return Err(lexed.diagnostics);
    }
    let mut output = Output::default();
    let terminators = source
        .nodes
        .iter()
        .filter(|n| n.role == Role::OptionalSeparator)
        .map(|n| n.tokens.start)
        .collect::<BTreeSet<_>>();
    let member_ends = source
        .nodes
        .iter()
        .filter(|n| matches!(n.role, Role::Field | Role::Channel))
        .map(|n| n.tokens.end)
        .collect::<BTreeSet<_>>();
    let mut generated = lexed.tokens.iter().peekable();
    let mut pending = Vec::new();
    for (index, token) in source.tokens.iter().enumerate() {
        for c in &token.leading_comments {
            pending.push(Trivia {
                text: c.text.clone(),
                block: c.is_block,
                span: c.span,
            });
        }
        let (kind, text) = match edits.get(&index) {
            Some(Rewrite::Elide) => continue,
            Some(Rewrite::Optional) => (K::Question, "?"),
            None => (token.kind, token.text.as_str()),
        };
        let optional = terminators.contains(&index)
            || (kind == K::Comma
                && source
                    .tokens
                    .get(index + 1)
                    .is_some_and(|n| closing(n.kind)));
        if optional && !generated.peek().is_some_and(|n| separator(n.kind)) {
            if terminators.contains(&index) && !pending.is_empty() {
                // Keep a commented member terminator. Dropping it would
                // transfer this trivia to the next member or closing brace.
                output.terminator(&pending, token);
                pending.clear();
            }
            continue;
        }
        if !separator(kind) && generated.peek().is_some_and(|n| separator(n.kind)) {
            let inserted = generated.next().ok_or_else(|| failure(token.span))?;
            if !member_ends.contains(&index) && !generated.peek().is_some_and(|n| closing(n.kind)) {
                return Err(failure(token.span));
            }
            output.emit(layout, inserted, &[], source)?;
        }
        // The compact type renderer omits field docs in nested record types.
        // Restore these as Markdown at their original gap.
        if kind == K::DocComment && generated.peek().is_some_and(|n| n.kind != K::DocComment) {
            pending.push(Trivia {
                text: if text.is_empty() {
                    "///".to_owned()
                } else {
                    format!("/// {text}")
                },
                block: false,
                span: token.span,
            });
            continue;
        }
        let next = generated.next().ok_or_else(|| failure(token.span))?;
        if !(optional && separator(next.kind)) && (kind != next.kind || text != next.text) {
            return Err(failure(token.span));
        }
        output.emit(layout, next, &pending, source)?;
        pending.clear();
    }
    if generated.next().is_some() || !pending.is_empty() {
        return Err(failure(Span::default()));
    }
    Ok(output.text)
}

struct Trivia {
    text: String,
    block: bool,
    span: Span,
}

#[derive(Default)]
struct Output {
    text: String,
    offset: usize,
}

impl Output {
    fn terminator(&mut self, trivia: &[Trivia], token: &Token) {
        let indent = self
            .text
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .chars()
            .take_while(|c| *c == ' ')
            .count();
        for c in trivia {
            self.text.push(' ');
            self.text.push_str(&c.text);
            if !c.block {
                self.text.push('\n');
                self.text.push_str(&" ".repeat(indent));
            }
        }
        self.text.push_str(&token.text);
    }

    fn emit(
        &mut self,
        layout: &str,
        t: &Token,
        trivia: &[Trivia],
        source: &Source,
    ) -> Result<(), Vec<Diagnostic>> {
        let gap = layout
            .get(self.offset..t.span.start)
            .ok_or_else(|| failure(t.span))?;
        self.text.push_str(gap);
        self.offset = t.span.end;
        if !trivia.is_empty() {
            let indent = layout
                .get(..t.span.start)
                .unwrap_or_default()
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .chars()
                .take_while(|c| *c == ' ')
                .count();
            let standalone = gap.contains('\n') || self.text.is_empty();
            let closer = matches!(t.kind, K::RBrace | K::RBracket | K::RParen);
            let extra = if standalone && closer { "  " } else { "" };
            for c in trivia {
                if source.text.get(c.span.start..c.span.end).is_none() {
                    return Err(failure(c.span));
                }
                if !standalone && c.block {
                    push_inline(&mut self.text, &c.text, t.kind);
                    continue;
                }
                self.text.push_str(extra);
                if !standalone && !self.text.ends_with([' ', '\n']) {
                    self.text.push(' ');
                }
                self.text.push_str(&c.text);
                self.text.push('\n');
                self.text.push_str(&" ".repeat(indent));
            }
        }
        self.text.push_str(
            layout
                .get(t.span.start..t.span.end)
                .ok_or_else(|| failure(t.span))?,
        );
        Ok(())
    }
}

impl Layout {
    // Recursively expand record owners hidden inside a generic/parameter. A
    // comment before a removed separator remains on the preceding member.
    fn has_notes(&self, ty: &TypeExpr) -> bool {
        match &ty.base {
            BaseType::Record {
                fields,
                trailing_comments,
            } => {
                !trailing_comments.is_empty()
                    || fields
                        .iter()
                        .any(|f| self.notes.contains(&f.span.start) || self.has_notes(&f.ty))
            }
            BaseType::List { elem, .. } | BaseType::Option(elem) => self.has_notes(elem),
            BaseType::Map { key, value, .. } => self.has_notes(key) || self.has_notes(value),
            _ => false,
        }
    }

    fn annotated_type(&self, ty: &TypeExpr, depth: usize) -> String {
        let mut inner = ty;
        let mut optional = ty.optional;
        while let BaseType::Option(next) = &inner.base {
            inner = next;
            optional = true;
        }
        let mut rendered = match &inner.base {
            BaseType::Record { fields, .. } if self.has_notes(inner) => {
                let mut out = String::from("{\n");
                let indent = "  ".repeat(depth + 1);
                for field in fields {
                    if let Some(doc) = &field.description {
                        for line in doc.split('\n') {
                            let gap = if line.is_empty() { "" } else { " " };
                            let _ = writeln!(out, "{indent}///{gap}{line}");
                        }
                    }
                    let field_type = self.annotated_type(&field.ty, depth + 1);
                    let _ = writeln!(out, "{indent}{}: {field_type},", field.name);
                }
                let _ = write!(out, "{}}}", "  ".repeat(depth));
                out
            }
            BaseType::List { elem, range } => {
                let mut text = format!("List<{}>", self.annotated_type(elem, depth));
                if let Some(r) = range {
                    let _ = write!(text, "({})", super::render_range(r));
                }
                text
            }
            BaseType::Map { key, value, range } => {
                let mut text = format!(
                    "Map<{}, {}>",
                    self.annotated_type(key, depth),
                    self.annotated_type(value, depth)
                );
                if let Some(r) = range {
                    let _ = write!(text, "({})", super::render_range(r));
                }
                text
            }
            _ => return super::render_type_expr(ty),
        };
        if optional {
            rendered.push('?');
        }
        rendered
    }

    /// Keep nested docs and ordinary trivia at the field owning them.
    pub(super) fn type_layout(&self, ty: &TypeExpr, depth: usize) -> Option<String> {
        self.has_notes(ty).then(|| self.annotated_type(ty, depth))
    }
}

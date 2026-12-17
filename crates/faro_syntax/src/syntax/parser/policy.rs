//! Candidate production boundaries, transactional ownership and diagnostic recovery.

use super::{PResult, Parser, is_top_entry_sync};
use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::File;
use crate::syntax::authored::{
    Brackets, Entry, Node, NodeId, PolicyRole, RecoverySite, Role, Source,
};
use crate::syntax::{
    lexer,
    token::{Token, TokenKind as K},
};

impl Parser {
    /// Record one committed production. Failed productions cannot leave bindings
    /// in a partial document. Unlike speculative rollback they retain evidence.
    ///
    /// # Errors
    /// Propagates grammar failures and rejects excessive recursive nesting.
    pub(in crate::syntax) fn tracked<T>(
        &mut self,
        role: Role,
        read: impl FnOnce(&mut Self) -> PResult<T>,
    ) -> PResult<T> {
        let start = self.pos;
        let span = self.peek(0).span;
        let Some(r) = &mut self.recorder else {
            return read(self);
        };
        if r.depth >= 64 {
            return Err(self.error_here("syntax nesting limit exceeded"));
        }
        let id = NodeId(r.nodes.len());
        let parent = r.parent.replace(id);
        let sites = r.sites.len();
        let previous_height = std::mem::take(&mut r.binary_height);
        r.depth += 1;
        r.nodes.push(Node {
            parent,
            role,
            tokens: start..start,
            span,
        });
        let result = read(self);
        let end = self.prev_end(span.start).max(span.start);
        if let Some(r) = &mut self.recorder {
            r.depth -= 1;
            r.parent = parent;
            if result.is_err() {
                r.binary_height = previous_height;
                r.nodes.truncate(id.0);
                r.sites.truncate(sites);
            } else if let Some(node) = r.nodes.get_mut(id.0) {
                r.binary_height = previous_height.max(r.binary_height);
                node.tokens.end = self.pos;
                node.span.end = end;
            }
        }
        result
    }

    /// Compute one folded binary height after independently reading the
    /// right-hand subtree. Siblings at other precedence levels are not added.
    ///
    /// # Errors
    /// Reject excessive recursive height before constructing another box.
    pub(in crate::syntax) fn binary_rhs<T>(
        &mut self,
        read: fn(&mut Self) -> PResult<T>,
    ) -> PResult<T> {
        let left = self
            .recorder
            .as_mut()
            .map_or(0, |r| std::mem::take(&mut r.binary_height));
        let span = self.peek(0).span;
        let result = read(self)?;
        if let Some(record) = &mut self.recorder {
            let height = left.max(record.binary_height);
            if height >= 128 {
                return Err(Diagnostic::error(
                    "E_PARSE",
                    span,
                    "binary expression nesting limit exceeded",
                ));
            }
            record.binary_height = height + 1;
        }
        Ok(result)
    }

    /// The currently open production owns any settings immediately inside it.
    ///
    /// # Errors
    /// Fails if used outside a recorded parse.
    pub(super) fn owner(&self) -> PResult<NodeId> {
        self.recorder
            .as_ref()
            .and_then(|r| r.parent)
            .ok_or_else(|| self.error_here("missing syntax owner"))
    }

    /// Number of complete settings sites.
    pub(super) fn site_count(&self) -> usize {
        self.recorder.as_ref().map_or(0, |r| r.sites.len())
    }

    /// Freeze the tape without rewriting or consuming its trivia.
    pub(in crate::syntax) fn finish_recording(
        self,
        text: &str,
    ) -> (Source, Vec<RecoverySite>, Vec<Diagnostic>) {
        let r = self.recorder.unwrap_or_default();
        let gaps = lexer::gaps(&self.tokens);
        (
            Source {
                text: text.to_owned(),
                tokens: self.tokens,
                gaps,
                nodes: r.nodes,
                sites: r.sites,
            },
            r.recovery,
            self.diagnostics,
        )
    }

    /// Read the shared file grammar with a candidate entry reader. If the
    /// header fails, still visit recognizable declarations for diagnostics.
    pub(in crate::syntax) fn read_document(&mut self) -> Option<(File, Vec<Entry>)> {
        match self.tracked(Role::Document, |p| p.read_file(Self::read_entry)) {
            Ok((_, entries)) if entries.is_empty() && !self.diagnostics.is_empty() => None,
            Ok(doc) => Some(doc),
            Err(error) => {
                self.diagnostics.push(error);
                self.parse_recovered_list(&[K::Eof], Self::read_entry, is_top_entry_sync, |p| {
                    p.at(K::Eof)
                });
                None
            }
        }
    }

    fn read_entry(&mut self) -> PResult<Entry> {
        self.tracked(Role::Entry, |p| {
            let node = p.owner()?;
            let saved = p.checkpoint();
            let (mut comments, description, _) = p.take_doc_and_comments();
            let vis = p.parse_opt_vis(&mut comments)?;
            if p.at_ctx("attrs") {
                return Ok(Entry::Attrs(p.parse_attrs_decl(description, vis)?));
            }
            p.rollback(saved);
            let start = p.site_count();
            let declaration = Box::new(p.parse_top_entry()?);
            Ok(Entry::Ordinary {
                node,
                declaration,
                sites: start..p.site_count(),
            })
        })
    }

    /// Save a missing punctuation site separately from the unexpected
    /// token in the parser diagnostic.
    pub(super) fn record_missing(&mut self, expected: K) {
        let found = self.peek(0);
        let anchor = found.span;
        let insert = match expected {
            _ if found.kind == K::Eof => anchor.start,
            K::Eq if found.kind == K::LBracket => self.prev_end(anchor.start),
            K::Colon | K::Eq if found.kind.is_word() => self.prev_end(anchor.start),
            K::RBrace | K::RParen | K::RBracket
                if found.at_bol || matches!(found.kind, K::RBrace | K::RParen | K::RBracket) =>
            {
                anchor.start
            }
            _ => return,
        };
        if let Some(r) = &mut self.recorder {
            r.missing = Some((anchor, Span::new(insert, insert)));
        }
    }

    /// Retain the enclosing failed item even when no document survives.
    pub(super) fn record_repair(&mut self, start: usize) {
        let Some(error) = self.diagnostics.last() else {
            return;
        };
        if error.code != "E_PARSE" {
            return;
        }
        let Some(token) = self.tokens.get(start) else {
            return;
        };
        let end = self.prev_end(token.span.end).max(token.span.end);
        if let Some(r) = &mut self.recorder {
            let primary = r
                .missing
                .take()
                .filter(|(anchor, _)| *anchor == error.span)
                .map_or(error.span, |(_, gap)| gap);
            let mut steps = None;
            let mut parent = r.parent;
            while let Some(node) = parent.and_then(|id| r.nodes.get(id.0)) {
                if node.role == Role::Section {
                    steps = self
                        .tokens
                        .get(node.tokens.start)
                        .filter(|t| t.kind == K::KwSteps)
                        .map(|t| t.span.start);
                    break;
                }
                parent = node.parent;
            }
            r.repairs.push(crate::syntax::authored::SyntaxRepair {
                steps,
                diagnostic: self.diagnostics.len() - 1,
                primary,
                enclosing: Span::new(token.span.start, end),
            });
        }
    }

    /// Synchronize at a balanced boundary or a fresh declaration, including
    /// after a missing delimiter. Never revisit the failed start token.
    pub(super) fn recover_entry(&mut self, start: usize, sync: impl Fn(&[Token], usize) -> bool) {
        let Some(record) = &mut self.recorder else {
            return;
        };
        let brackets = &mut record.brackets;
        brackets.prepare(&self.tokens);
        let detached = record
            .failed_prefix
            .take()
            .and_then(|opener| brackets.after(opener));
        let mut depth = 0usize;
        for (i, t) in self.tokens.iter().enumerate().skip(start) {
            if i > start && i >= self.pos {
                let previous = self.tokens.get(i - 1).map(|p| p.kind);
                let boundary = depth == 0
                    && (i == self.pos
                        || matches!(previous, Some(K::RBrace | K::RBracket | K::RParen)));
                if t.kind == K::Eof
                    || (detached != Some(i)
                        && (((t.at_bol || boundary) && fresh_entry(&self.tokens, brackets, i))
                            || (depth == 0 && t.at_bol && sync(&self.tokens, i))))
                {
                    self.pos = i;
                    return;
                }
            }
            if closing(t.kind).is_some() {
                depth += 1;
            }
            if matches!(t.kind, K::RBrace | K::RParen | K::RBracket) {
                if depth == 0 && i != start {
                    self.pos = i;
                    return;
                }
                depth = depth.saturating_sub(1);
            }
        }
        self.pos = self.tokens.len().saturating_sub(1);
    }

    /// Capture only subsequent direct spreads after a failed setting. Stop at
    /// this list's closer or a new declaration. Skip balanced nested operands.
    pub(super) fn remaining_spreads(&mut self, start: usize) {
        let Some(record) = &mut self.recorder else {
            return;
        };
        record.brackets.prepare(&self.tokens);
        let mut evidence = Evidence {
            brackets: &record.brackets,
            tokens: &self.tokens,
            sites: &mut record.recovery,
        };
        let mut stack = Vec::new();
        let mut next = false;
        for (i, t) in self.tokens.iter().enumerate().skip(start) {
            if t.kind == K::Eof
                || (i > start && t.at_bol && fresh_entry(&self.tokens, &record.brackets, i))
            {
                break;
            }
            if next && t.kind == K::Ellipsis {
                evidence.capture(i, PolicyRole::Spread);
            }
            next = stack.is_empty() && t.kind == K::Comma;
            if let Some(close) = closing(t.kind) {
                stack.push(close);
            } else if matches!(t.kind, K::RBrace | K::RParen | K::RBracket)
                && stack.pop() != Some(t.kind)
            {
                break;
            }
        }
    }

    /// Capture bounded policy evidence before discarding a failed production.
    /// This token walk is diagnostic only. It never constructs syntax or names.
    pub(super) fn policy_evidence(&mut self, role: PolicyRole, start: usize) {
        let Some(record) = &mut self.recorder else {
            return;
        };
        record.brackets.prepare(&self.tokens);
        let mut evidence = Evidence {
            brackets: &record.brackets,
            tokens: &self.tokens,
            sites: &mut record.recovery,
        };
        evidence.capture(start, role);
    }
}

impl Brackets {
    // One forward pass for the entire parse, even when many malformed
    // policy sites reach the same suffix of unmatched opening brackets.
    fn prepare(&mut self, tokens: &[Token]) {
        if !self.ends.is_empty() {
            return;
        }
        let mut opens = Vec::new();
        for (i, t) in tokens.iter().enumerate() {
            #[cfg(test)]
            {
                self.work.set(self.work.get() + 1);
            }
            self.ends.push(0);
            match t.kind {
                K::LBracket => opens.push(i),
                K::RBracket => {
                    if let Some(start) = opens.pop()
                        && let Some(end) = self.ends.get_mut(start)
                    {
                        *end = i + 1;
                    }
                }
                _ => {}
            }
        }
    }

    fn after(&self, open: usize) -> Option<usize> {
        #[cfg(test)]
        {
            self.work.set(self.work.get() + 1);
        }
        self.ends.get(open).copied().filter(|end| *end != 0)
    }
}

// Recovery can cross unclosed delimiters only at an actual declaration
// prefix. In particular reserved words followed by a colon are operand labels.
fn fresh_entry(tokens: &[Token], brackets: &Brackets, mut i: usize) -> bool {
    let Some(token) = tokens.get(i) else {
        return false;
    };
    if token.kind == K::DocComment || token.kind == K::AtIdent {
        return true;
    }
    if token.kind == K::LBracket {
        // A definition's RHS is part of the current declaration.
        if i > 0 && tokens.get(i - 1).is_some_and(|t| t.kind == K::Eq) {
            return false;
        }
        let Some(after) = brackets.after(i) else {
            return false;
        };
        i = after;
    }
    let Some(t) = tokens.get(i) else {
        return false;
    };
    if matches!(
        t.kind,
        K::KwPub | K::KwInternal | K::AtIdent | K::KwRelaxations
    ) {
        return tokens.get(i + 1).is_some_and(|n| n.kind != K::Colon);
    }
    (matches!(
        t.kind,
        K::KwImport
            | K::KwUse
            | K::KwDatastore
            | K::KwStruct
            | K::KwType
            | K::KwExtern
            | K::KwObligation
            | K::KwSource
            | K::KwInvariant
            | K::KwComponent
            | K::KwMachine
            | K::KwLock
            | K::KwFlow
    ) || t.kind == K::Ident && t.text == "attrs")
        && tokens.get(i + 1).is_some_and(|n| n.kind == K::Ident)
}

const fn closing(kind: K) -> Option<K> {
    match kind {
        K::LParen => Some(K::RParen),
        K::LBracket => Some(K::RBracket),
        K::LBrace => Some(K::RBrace),
        _ => None,
    }
}

struct Evidence<'a> {
    brackets: &'a Brackets,
    tokens: &'a [Token],
    sites: &'a mut Vec<RecoverySite>,
}

struct Frame {
    close: K,
    owner: usize,
    list: Option<PolicyRole>,
    item: Option<usize>,
    default: Option<usize>,
}

impl Evidence<'_> {
    fn open(&mut self, i: usize, parent: Option<usize>, role: PolicyRole) -> usize {
        let start = self.tokens.get(i).map_or_else(
            || self.tokens.last().map_or(0, |t| t.span.end),
            |t| t.span.start,
        );
        let id = self.sites.len();
        self.sites.push(RecoverySite {
            parent,
            role,
            tokens: i..i,
            span: Span::new(start, start),
        });
        id
    }

    fn finish(&mut self, id: usize, end: usize) {
        if let Some(site) = self.sites.get_mut(id) {
            site.tokens.end = end.max(site.tokens.start);
            if let Some(last) = end.checked_sub(1).and_then(|i| self.tokens.get(i)) {
                site.span.end = last.span.end.max(site.span.start);
            }
        }
    }

    fn end_item(&mut self, frame: &mut Frame, end: usize) {
        if let Some(id) = frame.default.take() {
            self.finish(id, end);
        }
        if let Some(id) = frame.item.take() {
            self.finish(id, end);
        }
    }

    fn call_start(&self, i: usize) -> (usize, PolicyRole) {
        let Some(mut head) = i
            .checked_sub(1)
            .filter(|n| self.tokens.get(*n).is_some_and(|t| t.kind.is_word()))
        else {
            return (i, PolicyRole::Group);
        };
        while head >= 2
            && self
                .tokens
                .get(head - 1)
                .is_some_and(|t| matches!(t.kind, K::ColonColon | K::Dot))
            && self.tokens.get(head - 2).is_some_and(|t| t.kind.is_word())
        {
            head -= 2;
        }
        if head > 0
            && self
                .tokens
                .get(head - 1)
                .is_some_and(|t| t.kind == K::Ellipsis)
        {
            (head - 1, PolicyRole::Spread)
        } else {
            (head, PolicyRole::Call)
        }
    }

    // One pass over bounded tokens. Each list frame owns a single current
    // argument or formal. A nested call cannot consume its parent's comma.
    fn capture(&mut self, start: usize, role: PolicyRole) {
        let root = self.open(start, None, role);
        let mut stack = vec![Frame::new(K::Eof, root, None)];
        let mut i = start;
        while let Some(t) = self.tokens.get(i) {
            let outer = stack.len() == 1;
            let Some(frame) = stack.last_mut() else {
                break;
            };
            if t.kind == K::Eof
                || (i > start && t.at_bol && fresh_entry(self.tokens, self.brackets, i))
            {
                break;
            }
            if matches!(t.kind, K::RBrace | K::RBracket | K::RParen | K::Comma) {
                self.end_item(frame, i);
                if outer {
                    break;
                }
                if t.kind != K::Comma {
                    if t.kind != frame.close {
                        break;
                    }
                    if frame.owner != root {
                        self.finish(frame.owner, i + 1);
                    }
                    stack.pop();
                    if stack.len() == 1 && (role == PolicyRole::Spread || t.kind == K::RBracket) {
                        i += 1;
                        break;
                    }
                }
            } else {
                if let Some(item) = frame.list
                    && frame.item.is_none()
                {
                    frame.item = Some(self.open(i, Some(frame.owner), item));
                }
                let parent = frame.default.or(frame.item).unwrap_or(frame.owner);
                if t.kind == K::Eq
                    && frame.list == Some(PolicyRole::Formal)
                    && frame.default.is_none()
                {
                    frame.default = Some(self.open(i + 1, Some(parent), PolicyRole::Default));
                } else if t.kind.is_word()
                    && self.tokens.get(i + 1).is_some_and(|n| n.kind == K::Colon)
                {
                    let label = self.open(i, Some(parent), PolicyRole::Label);
                    self.finish(label, i + 1);
                } else if let Some(close) = closing(t.kind) {
                    let next = if outer && t.kind == K::LParen {
                        let list = if role == PolicyRole::Declaration {
                            PolicyRole::Formal
                        } else {
                            PolicyRole::Actual
                        };
                        Frame::new(close, root, Some(list))
                    } else {
                        let (from, kind) = if t.kind == K::LParen {
                            self.call_start(i)
                        } else {
                            (i, PolicyRole::Group)
                        };
                        let owner = self.open(from, Some(parent), kind);
                        Frame::new(
                            close,
                            owner,
                            (kind == PolicyRole::Spread).then_some(PolicyRole::Actual),
                        )
                    };
                    stack.push(next);
                }
            }
            i += 1;
        }
        for mut frame in stack {
            self.end_item(&mut frame, i);
            self.finish(frame.owner, i);
        }
    }
}

impl Frame {
    const fn new(close: K, owner: usize, list: Option<PolicyRole>) -> Self {
        Self {
            close,
            owner,
            list,
            item: None,
            default: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Parser, lexer};
    use crate::syntax::authored::Recorder;

    #[test]
    fn unmatched_bracket_work_is_linear() {
        for n in [64, 4096, 16384] {
            let text = format!(
                "namespace A\nattrs p(n:Int=bad(\n{}lock good",
                "[\n".repeat(n)
            );
            let lexed = lexer::lex_authored(&text);
            let tokens = lexed.tokens.len();
            let mut parser = Parser::new(lexed.tokens, lexed.diagnostics);
            parser.recorder = Some(Recorder::default());
            let (_, entries) = parser.read_document().unwrap();
            assert_eq!(entries.len(), 1);
            let record = parser.recorder.unwrap();
            // One indexing pass, one lookup per opener in each of the
            // diagnostic and synchronization scans. No timing threshold.
            assert_eq!(record.brackets.work.get(), tokens + 2 * n);
            assert_eq!(record.brackets.ends.len(), tokens);
        }
    }
}

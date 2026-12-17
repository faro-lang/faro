//! Candidate op-line intake only. There is deliberately no conversion to or
//! public accessor for a shipping operation.
use super::{
    ParseResult,
    ast::{AttrItem, FieldPath, MacroAttr, MacroBodyItem, Path, Visibility},
    authored::{AttrsDecl, PolicyLiteral, Role, SiteRole, Source},
    lexer,
    opline::{OpInlineBody, OpKind, OpLine, OpValue, SetOp, parse_opline_inner},
    parser::{PResult, Parser},
    token::TokenKind as K,
};
use crate::diag::{Diagnostic, Span};

/// An indexed op-line, with spans relative to the original untrimmed line.
#[derive(Debug, Clone)]
pub struct Operation {
    pub index: usize,
    pub span: Span,
    pub kind: OperationKind,
    pub source: Source,
}

/// The three syntactically distinct owners of a direct spread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selector {
    Plain(FieldPath),
    Retry(FieldPath),
    Concurrency(Path),
}

/// Unresolved edits. Settings belong to the operation node, including
/// whole retry replacement. Ordinary payload trees retain legacy grammar.
#[derive(Debug, Clone)]
pub enum OperationKind {
    AddAttrs(AttrsDecl),
    DeleteAttrs(Path),
    Argument {
        owner: Selector,
        spread: Path,
        formal: String,
        value: PolicyLiteral,
    },
    Default {
        owner: Path,
        formal: String,
        value: PolicyLiteral,
    },
    Definition {
        owner: Path,
        site: usize,
    },
    Add {
        decorators: Vec<MacroAttr>,
        vis: Option<Visibility>,
        kind: OpKind,
        target: FieldPath,
        like: Option<FieldPath>,
        body: Option<Box<OpInlineBody>>,
    },
    Generate {
        decorators: Vec<MacroAttr>,
        vis: Option<Visibility>,
        path: Vec<String>,
        target: FieldPath,
        args: Option<Vec<AttrItem>>,
        body: Option<Vec<MacroBodyItem>>,
    },
    Set {
        target: FieldPath,
        field: String,
        op: SetOp,
        value: Box<OpValue>,
    },
    Delete(FieldPath),
}

/// Parse a single operation at index zero.
#[must_use]
pub fn parse_operation(line: &str) -> ParseResult<Operation> {
    parse_operation_at(0, line)
}

/// Record the batch index at intake without interpreting edit authority.
#[must_use]
pub fn parse_operation_at(index: usize, line: &str) -> ParseResult<Operation> {
    let lexed = lexer::lex_authored(line);
    let mut p = Parser::new(lexed.tokens, Vec::new());
    p.recorder = Some(super::authored::Recorder::default());
    let mut diagnostics = lexed.diagnostics;
    let parsed = p.tracked(Role::Operation, |p| read(p, line));
    let kind = match parsed {
        Ok((kind, cutoff)) => {
            if let Some(cutoff) = cutoff {
                diagnostics.retain(|d| d.span.start < cutoff);
            }
            Some(kind)
        }
        Err(error) => {
            diagnostics.push(error);
            None
        }
    };
    if let Some(pos) = line.find(['\n', '\r']) {
        diagnostics.push(Diagnostic::error(
            "E_OP_PARSE",
            Span::new(pos, pos + 1),
            "expected a single line",
        ));
    }
    let (source, _, more) = p.finish_recording(line);
    diagnostics.extend(more);
    for d in &mut diagnostics {
        d.code = "E_OP_PARSE";
    }
    let value = kind
        .filter(|_| diagnostics.is_empty())
        .map(|kind| Operation {
            index,
            span: Span::new(0, line.len()),
            source,
            kind,
        });
    ParseResult { value, diagnostics }
}

fn read(p: &mut Parser, line: &str) -> PResult<(OperationKind, Option<usize>)> {
    let saved = p.checkpoint();
    if p.at_ctx("add") {
        p.bump();
        let vis = p.parse_opt_vis(&mut Vec::new())?;
        if p.at_ctx("attrs") && p.at_offset(1, K::Ident) {
            let declaration = p.parse_attrs_decl(None, vis)?;
            p.expect_eof()?;
            return Ok((OperationKind::AddAttrs(declaration), None));
        }
    } else if p.at_ctx("del") {
        p.bump();
        if p.at_ctx("attrs") && p.at_offset(1, K::Ident) {
            p.bump();
            let owner = p.parse_path()?;
            p.expect_eof()?;
            return Ok((OperationKind::DeleteAttrs(owner), None));
        }
    } else if p.at_ctx("set") {
        p.bump();
        if (p.at_ctx("argument") && p.at_offset(1, K::KwConcurrency))
            || ((p.at_ctx("argument") || p.at_ctx("default") || p.at_ctx("definition"))
                && p.at_offset(1, K::Ident))
        {
            let kind = selector(p)?;
            p.expect_eof()?;
            return Ok((kind, None));
        }
    }
    p.rollback(saved);
    let (legacy, cutoff) = parse_opline_inner(p, line)?;
    let kind = match legacy {
        OpLine::Add {
            macro_attrs,
            vis,
            kind,
            target,
            like,
            body,
            ..
        } => OperationKind::Add {
            decorators: macro_attrs,
            vis,
            kind,
            target,
            like,
            body,
        },
        OpLine::AddMacro {
            macro_attrs,
            vis,
            path,
            target,
            args,
            body,
            ..
        } => {
            let pair = p
                .recorder
                .as_ref()
                .is_some_and(|r| r.nodes.iter().any(|n| n.role == Role::Arguments));
            OperationKind::Generate {
                decorators: macro_attrs,
                vis,
                path,
                target,
                args: pair.then_some(args),
                body,
            }
        }
        OpLine::Set {
            target,
            field,
            op,
            value,
        } => OperationKind::Set {
            target,
            field,
            op,
            value: Box::new(value),
        },
        OpLine::Del { target } => OperationKind::Delete(target),
    };
    Ok((kind, cutoff))
}

fn selector(p: &mut Parser) -> PResult<OperationKind> {
    if p.at_ctx("definition") {
        p.bump();
        let owner = p.parse_path()?;
        p.expect(K::Eq, "`=`")?;
        return Ok(OperationKind::Definition {
            owner,
            site: p.settings(SiteRole::Definition)?,
        });
    }
    let default = p.at_ctx("default");
    p.bump();
    if default {
        let owner = p.parse_path()?;
        let (formal, value) = assignment(p)?;
        return Ok(OperationKind::Default {
            owner,
            formal,
            value,
        });
    }
    let owner = if p.eat(K::KwConcurrency) {
        Selector::Concurrency(p.parse_path()?)
    } else if p.at_ctx("retry") && p.at_offset(1, K::Ident) {
        p.bump();
        Selector::Retry(p.parse_field_path()?)
    } else {
        Selector::Plain(p.parse_field_path()?)
    };
    p.expect(K::LBracket, "`[`")?;
    let spread = p.parse_path()?;
    p.expect(K::RBracket, "`]`")?;
    let (formal, value) = assignment(p)?;
    Ok(OperationKind::Argument {
        owner,
        spread,
        formal,
        value,
    })
}

fn assignment(p: &mut Parser) -> PResult<(String, PolicyLiteral)> {
    p.expect(K::Dot, "`.`")?;
    let formal = p.expect_ident()?;
    p.expect(K::Eq, "`=`")?;
    Ok((formal, p.tracked(Role::Operand, Parser::policy_literal)?))
}

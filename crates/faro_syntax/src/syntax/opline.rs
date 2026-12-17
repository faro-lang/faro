//! Single-line MCP `faro_what_if` op-line parser for `.faro` v0.2
//! (`docs/lang/03-faro-v0.2-syntax-spec.md` §6, `m1.md` R6).

use crate::diag::{Diagnostic, Span};
use crate::syntax::ParseResult;
use crate::syntax::ast::{
    AttrItem, AttrVal, BaseType, Expr, FieldPath, InvariantBody, Literal, MacroAttr, MacroBodyItem,
    OutcomeSpec, Param, Path, PatternCall, PortBody, TransitionRule, TypeExpr, TypeRhs, Visibility,
};
use crate::syntax::ast_flow::{CatchArm, StepDecl, StepTransfer};
use crate::syntax::lexer::{lex, unescape_str_lit};
use crate::syntax::parser::{PResult, Parser};
use crate::syntax::token::{Token, TokenKind};

/// Parsed MCP `faro_what_if` op-line (`add`, `set`, `del`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpLine {
    Add {
        macro_attrs: Vec<MacroAttr>,
        bracket_attrs: Vec<AttrItem>,
        vis: Option<Visibility>,
        kind: OpKind,
        target: FieldPath,
        like: Option<FieldPath>,
        body: Option<Box<OpInlineBody>>,
    },
    AddMacro {
        macro_attrs: Vec<MacroAttr>,
        bracket_attrs: Vec<AttrItem>,
        vis: Option<Visibility>,
        path: Vec<String>,
        target: FieldPath,
        args: Vec<AttrItem>,
        body: Option<Vec<MacroBodyItem>>,
    },
    Set {
        target: FieldPath,
        field: String,
        op: SetOp,
        value: OpValue,
    },
    Del {
        target: FieldPath,
    },
}

/// Target declaration or member kind for an `add` op-line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    Datastore,
    Relaxation,
    Schema,
    Column,
    Struct,
    Field,
    Type,
    ExternFn,
    Lock,
    Obligation,
    Source,
    Invariant,
    Component,
    Machine,
    Counter,
    Transition,
    Port,
    Flow,
    Step,
    Transaction,
    LockScope,
}

/// Assignment / delta operator in a `set` op-line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetOp {
    Assign,
    AddAssign,
    SubAssign,
}

/// Optional inline definition payload on an `add` op-line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpInlineBody {
    DatastoreKind(String),
    Relaxation(String),
    Column {
        ty: TypeExpr,
        default: Option<Literal>,
    },
    Field(TypeExpr),
    Type(TypeRhs),
    ExternFn {
        params: Vec<Param>,
        ret: TypeExpr,
    },
    Invariant(InvariantBody),
    MachinePattern(PatternCall),
    Counter {
        ty: TypeExpr,
        init: String,
    },
    Transition(Box<TransitionRule>),
    Port {
        params: Vec<Param>,
        body: Option<Box<PortBody>>,
    },
    FlowFor(FieldPath),
    Step(Box<StepDecl>),
    ScopedWrap {
        resource: FieldPath,
        step_ids: Vec<String>,
    },
}

/// Typed right-hand side value for a `set` op-line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpValue {
    RawText(String),
    Param(Param),
    Word(String),
    Type(TypeExpr),
    OutcomeSpecs(Vec<OutcomeSpec>),
    OutcomeSpec(OutcomeSpec),
    Paths(Vec<Path>),
    Transforms { from: Vec<Path>, to: Path },
    CatchArms(Vec<CatchArm>),
    StepTransfer(StepTransfer),
    Attrs(Vec<AttrItem>),
    Expr(Expr),
    AttrVal(AttrVal),
}

/// Parses a single MCP `faro_what_if` op-line (`add`, `set`, `del`).
#[must_use]
pub fn parse_line(line: &str) -> ParseResult<OpLine> {
    if let Some(pos) = line.find(['\n', '\r']) {
        return ParseResult {
            value: None,
            diagnostics: vec![Diagnostic::error(
                "E_PARSE",
                Span::new(pos, pos + 1),
                "op-line must be a single line (unexpected newline)",
            )],
        };
    }
    let lexed = lex(line);
    let mut parser = Parser::new(lexed.tokens, Vec::new());
    match parse_opline_inner(&mut parser, line) {
        Ok((op, raw_desc_cutoff)) => {
            let mut diags: Vec<Diagnostic> = lexed
                .diagnostics
                .into_iter()
                .filter(|d| raw_desc_cutoff.is_none_or(|cut| d.span.start < cut))
                .collect();
            diags.extend(parser.diagnostics);
            if diags.is_empty() {
                ParseResult {
                    value: Some(op),
                    diagnostics: Vec::new(),
                }
            } else {
                ParseResult {
                    value: None,
                    diagnostics: diags,
                }
            }
        }
        Err(diag) => {
            let mut diags = lexed.diagnostics;
            diags.extend(parser.diagnostics);
            diags.push(diag);
            ParseResult {
                value: None,
                diagnostics: diags,
            }
        }
    }
}

/// Read a legacy operation, retaining the raw-description cutoff.
///
/// # Errors
/// Returns the first invalid operation token.
pub(super) fn parse_opline_inner(
    p: &mut Parser,
    raw_line: &str,
) -> PResult<(OpLine, Option<usize>)> {
    if p.at_ctx("del") {
        p.bump();
        let target = p.parse_field_path()?;
        p.expect_eof()?;
        return Ok((OpLine::Del { target }, None));
    }
    if p.at_ctx("set") {
        return parse_set_op(p, raw_line);
    }
    if p.at_ctx("add") {
        return Ok((parse_add_op(p)?, None));
    }
    Err(p.error_here("expected op-line verb `add`, `set`, or `del`"))
}

fn parse_add_op(p: &mut Parser) -> PResult<OpLine> {
    p.bump(); // `add`
    let mut comments = Vec::new();
    let mut macro_attrs = Vec::new();
    while p.at(TokenKind::AtIdent) && !p.is_macro_decl_ahead() {
        macro_attrs.push(p.parse_macro_attr()?);
    }
    let bracket_attrs = p.parse_opt_bracket_attrs(&mut comments)?;
    let vis = p.parse_opt_vis(&mut comments)?;

    if p.at(TokenKind::AtIdent) {
        let (path, _) = p.parse_at_path()?;
        let target = p.parse_field_path()?;
        let args = p.generator_args()?;
        let body = if p.eat(TokenKind::LBrace) {
            let mut items = Vec::new();
            while !p.at(TokenKind::RBrace) && !p.at(TokenKind::Eof) {
                items.push(p.parse_macro_body_item()?);
            }
            p.expect(TokenKind::RBrace, "`}`")?;
            Some(items)
        } else {
            None
        };
        p.expect_eof()?;
        return Ok(OpLine::AddMacro {
            macro_attrs,
            bracket_attrs,
            vis,
            path,
            target,
            args,
            body,
        });
    }

    let kind = parse_op_kind(p)?;
    let target = p.parse_field_path()?;
    let like = if p.at_ctx("like") {
        p.bump();
        Some(p.parse_field_path()?)
    } else {
        None
    };
    let body = if p.at(TokenKind::Eof) {
        None
    } else {
        Some(Box::new(parse_inline_body(p, kind, &target)?))
    };
    p.expect_eof()?;
    Ok(OpLine::Add {
        macro_attrs,
        bracket_attrs,
        vis,
        kind,
        target,
        like,
        body,
    })
}

fn parse_op_kind(p: &mut Parser) -> PResult<OpKind> {
    if p.at(TokenKind::KwExtern) && p.peek(1).kind == TokenKind::Ident && p.peek(1).text == "fn" {
        p.bump();
        p.bump();
        return Ok(OpKind::ExternFn);
    }
    let Some(kind) = op_kind_from_token(p.peek(0)) else {
        return Err(p.error_here(format!(
            "expected declaration kind after `add`, found `{}`",
            p.current_label()
        )));
    };
    p.bump();
    Ok(kind)
}

fn parse_inline_body(p: &mut Parser, kind: OpKind, target: &FieldPath) -> PResult<OpInlineBody> {
    match kind {
        OpKind::Datastore => {
            p.expect(TokenKind::Colon, "`:`")?;
            Ok(OpInlineBody::DatastoreKind(p.expect_ident()?))
        }
        OpKind::Relaxation => {
            p.expect(TokenKind::Colon, "`:`")?;
            Ok(OpInlineBody::Relaxation(unescape_str_lit(&p.expect_str()?)))
        }
        OpKind::Column => {
            p.eat(TokenKind::Colon);
            let ty = p.parse_type_expr()?;
            let default = if p.eat(TokenKind::Eq) {
                Some(p.parse_literal()?)
            } else {
                None
            };
            Ok(OpInlineBody::Column { ty, default })
        }
        OpKind::Field => {
            p.expect(TokenKind::Colon, "`:`")?;
            Ok(OpInlineBody::Field(p.parse_type_expr()?))
        }
        OpKind::Type => {
            p.expect(TokenKind::Eq, "`=`")?;
            Ok(OpInlineBody::Type(p.parse_type_rhs()?))
        }
        OpKind::ExternFn => {
            p.expect(TokenKind::LParen, "`(`")?;
            let params = if p.at(TokenKind::RParen) {
                Vec::new()
            } else {
                p.parse_param_list()?
            };
            p.expect(TokenKind::RParen, "`)`")?;
            p.expect(TokenKind::Arrow, "`->`")?;
            let ret = p.parse_type_expr()?;
            Ok(OpInlineBody::ExternFn { params, ret })
        }
        OpKind::Invariant => {
            let (_, body, _, _) = p.parse_invariant_body_block()?;
            Ok(OpInlineBody::Invariant(body))
        }
        OpKind::Machine => {
            p.expect(TokenKind::Eq, "`=`")?;
            Ok(OpInlineBody::MachinePattern(p.parse_pattern_call()?))
        }
        OpKind::Counter => {
            p.expect(TokenKind::Colon, "`:`")?;
            let ty = p.parse_type_expr()?;
            p.expect(TokenKind::Eq, "`=`")?;
            let init = p.parse_signed_int()?;
            Ok(OpInlineBody::Counter { ty, init })
        }
        OpKind::Transition => {
            let start = p.peek(0).span.start;
            let rule = p.parse_transition_rule_with_prefix(Vec::new(), None, Vec::new(), start)?;
            Ok(OpInlineBody::Transition(Box::new(rule)))
        }
        OpKind::Port => parse_port_inline_body(p),
        OpKind::Flow => {
            p.expect(TokenKind::KwFor, "`for`")?;
            Ok(OpInlineBody::FlowFor(p.parse_field_path()?))
        }
        OpKind::Step => parse_step_inline_body(p, target),
        OpKind::Transaction | OpKind::LockScope => parse_scoped_wrap_body(p),
        OpKind::Schema
        | OpKind::Struct
        | OpKind::Lock
        | OpKind::Obligation
        | OpKind::Source
        | OpKind::Component => Err(p.error_here("inline body is not valid for this `add` kind")),
    }
}

fn parse_port_inline_body(p: &mut Parser) -> PResult<OpInlineBody> {
    p.expect(TokenKind::LParen, "`(`")?;
    let params = if p.at(TokenKind::RParen) {
        Vec::new()
    } else {
        p.parse_param_list()?
    };
    p.expect(TokenKind::RParen, "`)`")?;
    let body = if p.at(TokenKind::LBrace) {
        Some(Box::new(p.parse_port_body()?))
    } else {
        None
    };
    Ok(OpInlineBody::Port { params, body })
}

fn parse_step_inline_body(p: &mut Parser, target: &FieldPath) -> PResult<OpInlineBody> {
    let start = p.peek(0).span.start;
    p.expect(TokenKind::Colon, "`:`")?;
    let step_name = target
        .fields
        .last()
        .cloned()
        .unwrap_or_else(|| target.path.segments.last().cloned().unwrap_or_default());
    let step = p.parse_step_after_colon(Vec::new(), None, step_name, start)?;
    Ok(OpInlineBody::Step(Box::new(step)))
}

fn parse_scoped_wrap_body(p: &mut Parser) -> PResult<OpInlineBody> {
    p.expect(TokenKind::LParen, "`(`")?;
    let resource = p.parse_field_path()?;
    p.expect(TokenKind::RParen, "`)`")?;
    p.expect(TokenKind::LBrace, "`{`")?;
    let step_ids = p.parse_ident_list()?;
    p.expect(TokenKind::RBrace, "`}`")?;
    Ok(OpInlineBody::ScopedWrap { resource, step_ids })
}

fn parse_set_op(p: &mut Parser, raw_line: &str) -> PResult<(OpLine, Option<usize>)> {
    p.bump(); // `set`
    let mut target = p.parse_field_path()?;
    let Some(last_field) = target.fields.pop() else {
        return Err(p.error_here("`set` target must end with `.<field>`"));
    };
    // Combine compound `ok.<sub_field>` (`ok.when`, `ok.creates`, `ok.discharges`, etc.) onto `field`.
    let field = if target.fields.last().map(String::as_str) == Some("ok")
        && matches!(
            last_field.as_str(),
            "when" | "creates" | "discharges" | "discharges_if_active" | "transforms"
        ) {
        target.fields.pop();
        format!("ok.{last_field}")
    } else {
        last_field
    };

    let op_tok = p.peek(0).clone();
    let op = match op_tok.kind {
        TokenKind::Eq => SetOp::Assign,
        TokenKind::PlusEq => SetOp::AddAssign,
        TokenKind::MinusEq => SetOp::SubAssign,
        _ => return Err(p.error_here("expected `=`, `+=`, or `-=` in `set` op-line")),
    };
    p.bump();

    if field == "description" {
        require_assign(&field, op, op_tok.span)?;
        let rest = raw_line[op_tok.span.end..].trim().to_owned();
        return Ok((
            OpLine::Set {
                target,
                field,
                op,
                value: OpValue::RawText(rest),
            },
            Some(op_tok.span.end),
        ));
    }

    let value = parse_set_value(p, &field, op, op_tok.span)?;
    p.expect_eof()?;
    Ok((
        OpLine::Set {
            target,
            field,
            op,
            value,
        },
        None,
    ))
}

fn parse_set_value(p: &mut Parser, field: &str, op: SetOp, op_span: Span) -> PResult<OpValue> {
    match field {
        "params" | "in" => match op {
            SetOp::AddAssign => Ok(OpValue::Param(p.parse_param()?)),
            SetOp::SubAssign => Ok(OpValue::Word(p.expect_word()?)),
            SetOp::Assign => Err(Diagnostic::error(
                "E_PARSE",
                op_span,
                format!("`.{field}` only supports `+=` or `-=`"),
            )),
        },
        "ok" => {
            require_assign(field, op, op_span)?;
            Ok(OpValue::Type(p.parse_type_expr()?))
        }
        "ok.when" | "requires" | "ensures" => {
            require_assign(field, op, op_span)?;
            Ok(OpValue::Expr(p.parse_expr()?))
        }
        "ok.creates" | "ok.discharges" | "ok.discharges_if_active" => {
            let paths = if p.eat(TokenKind::LBracket) {
                let list = if p.at(TokenKind::RBracket) {
                    Vec::new()
                } else {
                    p.parse_path_list()?
                };
                p.expect(TokenKind::RBracket, "`]`")?;
                list
            } else {
                p.parse_path_list()?
            };
            Ok(OpValue::Paths(paths))
        }
        "ok.transforms" => {
            require_assign(field, op, op_span)?;
            p.expect(TokenKind::LBracket, "`[`")?;
            let from = if p.at(TokenKind::RBracket) {
                Vec::new()
            } else {
                p.parse_path_list()?
            };
            p.expect(TokenKind::RBracket, "`]`")?;
            p.expect(TokenKind::FatArrow, "`=>`")?;
            let to = p.parse_path()?;
            Ok(OpValue::Transforms { from, to })
        }
        "logic_err" | "env_err" => match op {
            SetOp::Assign => {
                p.expect(TokenKind::LBracket, "`[`")?;
                let specs = if p.at(TokenKind::RBracket) {
                    Vec::new()
                } else {
                    p.parse_outcome_spec_list()?
                };
                p.expect(TokenKind::RBracket, "`]`")?;
                Ok(OpValue::OutcomeSpecs(specs))
            }
            SetOp::AddAssign | SetOp::SubAssign => {
                Ok(OpValue::OutcomeSpec(p.parse_outcome_spec()?))
            }
        },
        "catch" => Ok(OpValue::CatchArms(p.parse_catch_block()?.arms)),
        "retry" => {
            require_assign(field, op, op_span)?;
            #[cfg(feature = "m9-stage")]
            if p.authored() {
                p.settings(crate::syntax::authored::SiteRole::Retry)?;
                return Ok(OpValue::Attrs(Vec::new()));
            }
            if p.eat(TokenKind::LParen) {
                let attrs = p.parse_attr_list()?;
                p.expect(TokenKind::RParen, "`)`")?;
                Ok(OpValue::Attrs(attrs))
            } else {
                Ok(OpValue::Attrs(p.parse_attr_list()?))
            }
        }
        "next" => {
            require_assign(field, op, op_span)?;
            Ok(OpValue::StepTransfer(p.parse_step_transfer()?))
        }
        #[cfg(feature = "m9-stage")]
        "atomic" | "scope"
            if p.authored() && matches!(p.peek(0).kind, TokenKind::KwLock | TokenKind::KwFlow) =>
        {
            Ok(OpValue::AttrVal(p.setting_value(field)?))
        }
        _ => parse_generic_set_value(p, op),
    }
}

fn parse_generic_set_value(p: &mut Parser, op: SetOp) -> PResult<OpValue> {
    if op == SetOp::Assign {
        let saved = p.checkpoint();
        if let Ok(ty) = p.parse_type_expr()
            && p.at(TokenKind::Eof)
            && !is_ambiguous_attr_type(&ty)
        {
            return Ok(OpValue::Type(ty));
        }
        p.rollback(saved);
    }

    let saved = p.checkpoint();
    match p.parse_attr_val().and_then(|v| p.expect_eof().map(|()| v)) {
        Ok(val) => Ok(OpValue::AttrVal(val)),
        Err(orig_err) => {
            if op == SetOp::Assign {
                p.rollback(saved);
                if let Ok(ty) = p.parse_type_expr().and_then(|t| p.expect_eof().map(|()| t)) {
                    return Ok(OpValue::Type(ty));
                }
            }
            p.rollback(saved);
            Err(orig_err)
        }
    }
}

fn is_ambiguous_attr_type(ty: &TypeExpr) -> bool {
    if ty.optional {
        return false;
    }
    match &ty.base {
        BaseType::Named(_) => true,
        BaseType::Record { fields, .. } => {
            fields.is_empty() || fields.iter().all(|f| is_ambiguous_attr_type(&f.ty))
        }
        _ => false,
    }
}

fn require_assign(field: &str, op: SetOp, span: Span) -> PResult<()> {
    if op == SetOp::Assign {
        Ok(())
    } else {
        Err(Diagnostic::error(
            "E_PARSE",
            span,
            format!("`.{field}` only supports `=`"),
        ))
    }
}

fn op_kind_from_token(tok: &Token) -> Option<OpKind> {
    match tok.kind {
        TokenKind::KwDatastore => Some(OpKind::Datastore),
        TokenKind::KwSchema => Some(OpKind::Schema),
        TokenKind::KwStruct => Some(OpKind::Struct),
        TokenKind::KwType => Some(OpKind::Type),
        TokenKind::KwLock => Some(OpKind::Lock),
        TokenKind::KwObligation => Some(OpKind::Obligation),
        TokenKind::KwInvariant => Some(OpKind::Invariant),
        TokenKind::KwSource => Some(OpKind::Source),
        TokenKind::KwComponent => Some(OpKind::Component),
        TokenKind::KwMachine => Some(OpKind::Machine),
        TokenKind::KwPort => Some(OpKind::Port),
        TokenKind::KwFlow => Some(OpKind::Flow),
        TokenKind::KwTransaction => Some(OpKind::Transaction),
        TokenKind::Ident => match tok.text.as_str() {
            "relaxation" => Some(OpKind::Relaxation),
            "column" => Some(OpKind::Column),
            "field" => Some(OpKind::Field),
            "extern_fn" => Some(OpKind::ExternFn),
            "counter" => Some(OpKind::Counter),
            "transition" => Some(OpKind::Transition),
            "step" => Some(OpKind::Step),
            "lock_scope" => Some(OpKind::LockScope),
            _ => None,
        },
        _ => None,
    }
}

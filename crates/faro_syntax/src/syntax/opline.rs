//! MCP `faro_what_if` op-line parser (`docs/lang/01-faro-language-spec.md` §2.4).

use crate::diag::{Diagnostic, Span};
use crate::syntax::ParseResult;
use crate::syntax::ast::{OpInlineBody, OpKind, OpLine, OpValue, SetOp};
use crate::syntax::lexer;
use crate::syntax::parser::{PResult, Parser};
use crate::syntax::token::{Token, TokenKind};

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
    let lexed = lexer::lex(line);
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

fn parse_untagged_ref(p: &mut Parser) -> PResult<crate::syntax::ast::Ref> {
    let start = p.peek(0).span;
    let r = p.parse_ref()?;
    if r.tag.is_some() {
        return Err(Diagnostic::error(
            "E_PARSE",
            start,
            "unexpected `#` outcome tag in op-line target",
        ));
    }
    Ok(r)
}

fn parse_opline_inner(p: &mut Parser, raw_line: &str) -> PResult<(OpLine, Option<usize>)> {
    if p.at_ctx("del") {
        p.bump();
        let target = parse_untagged_ref(p)?;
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
    let maybe_kind = op_kind_from_token(p.peek(0));
    if let Some(kind) = maybe_kind
        && !matches!(p.peek(1).kind, TokenKind::ColonColon | TokenKind::Bang)
    {
        p.bump();
        let target = parse_untagged_ref(p)?;
        let like = if p.at_ctx("like") {
            p.bump();
            Some(parse_untagged_ref(p)?)
        } else {
            None
        };
        let body = if p.at(TokenKind::Eof) {
            None
        } else {
            Some(Box::new(parse_inline_body(p, kind)?))
        };
        p.expect_eof()?;
        return Ok(OpLine::Add {
            kind,
            target,
            like,
            body,
        });
    }

    let path = p.parse_path()?;
    p.expect(TokenKind::Bang, "`!`")?;
    let target = parse_untagged_ref(p)?;
    p.expect(TokenKind::LParen, "`(`")?;
    let attrs = if p.at(TokenKind::RParen) {
        Vec::new()
    } else {
        p.parse_attr_list()?
    };
    p.expect(TokenKind::RParen, "`)`")?;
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
    Ok(OpLine::AddMacro {
        path,
        target,
        attrs,
        body,
    })
}

fn parse_inline_body(p: &mut Parser, kind: OpKind) -> PResult<OpInlineBody> {
    match kind {
        OpKind::Column => {
            p.eat(TokenKind::Colon);
            let ty = p.parse_type_expr()?;
            let default = if p.eat(TokenKind::Eq) {
                Some(p.parse_literal()?)
            } else {
                None
            };
            let attrs = p.parse_col_attrs()?;
            Ok(OpInlineBody::Column { ty, default, attrs })
        }
        OpKind::Assumption => {
            p.expect(TokenKind::Colon, "`:`")?;
            Ok(OpInlineBody::Assumption(p.expect_str()?))
        }
        OpKind::Type => {
            p.expect(TokenKind::Eq, "`=`")?;
            Ok(OpInlineBody::Type(p.parse_type_rhs()?))
        }
        OpKind::SpecFn => {
            p.expect(TokenKind::LParen, "`(`")?;
            let params = if p.at(TokenKind::RParen) {
                Vec::new()
            } else {
                p.parse_param_list()?
            };
            p.expect(TokenKind::RParen, "`)`")?;
            p.expect(TokenKind::Arrow, "`->`")?;
            let ret = p.parse_type_expr()?;
            Ok(OpInlineBody::SpecFn { params, ret })
        }
        OpKind::Datastore | OpKind::Lock | OpKind::Obligation | OpKind::Source => {
            p.expect(TokenKind::LParen, "`(`")?;
            let attrs = p.parse_attr_list()?;
            p.expect(TokenKind::RParen, "`)`")?;
            Ok(OpInlineBody::Attrs(attrs))
        }
        OpKind::Invariant => {
            let (by, scope, _desc, body) = p.parse_invariant_rest(false)?;
            Ok(OpInlineBody::Invariant { by, scope, body })
        }
        OpKind::Counter => {
            p.expect(TokenKind::Colon, "`:`")?;
            let ty = p.parse_type_expr()?;
            p.expect(TokenKind::Eq, "`=`")?;
            let init = p.parse_signed_int()?;
            Ok(OpInlineBody::Counter { ty, init })
        }
        OpKind::Transition => Ok(OpInlineBody::Transition(p.parse_transition_rule()?)),
        OpKind::Port => Ok(OpInlineBody::Port(p.parse_port_tail()?)),
        OpKind::Step => Ok(OpInlineBody::Step(p.parse_step_tail()?)),
        OpKind::Schema | OpKind::Component | OpKind::Machine | OpKind::Flow => {
            Err(p.error_here("inline body is not valid for this `add` kind"))
        }
    }
}

fn parse_set_op(p: &mut Parser, raw_line: &str) -> PResult<(OpLine, Option<usize>)> {
    p.bump(); // `set`
    let mut target = parse_untagged_ref(p)?;
    let Some(field) = target.field_path.fields.pop() else {
        return Err(p.error_here("`set` target must end with `.<field>`"));
    };
    let op_tok = p.peek(0).clone();
    let op = match op_tok.kind {
        TokenKind::Eq => SetOp::Assign,
        TokenKind::PlusEq => SetOp::AddAssign,
        TokenKind::MinusEq => SetOp::SubAssign,
        _ => return Err(p.error_here("expected `=`, `+=`, or `-=` in `set` op-line")),
    };
    p.bump();

    let is_in_map = target.field_path.fields.len() == 2 && target.field_path.fields[1] == "in_map";

    if field == "description" && !is_in_map {
        if op != SetOp::Assign {
            return Err(Diagnostic::error(
                "E_PARSE",
                op_tok.span,
                "`description` only supports `=`",
            ));
        }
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

    let allow_type_fallback = target.field_path.fields.is_empty();
    let value = if is_in_map {
        require_assign(&field, op, op_tok.span)?;
        let v = OpValue::Expr(p.parse_expr()?);
        p.expect_eof()?;
        v
    } else if op == SetOp::Assign && field != "out" && allow_type_fallback {
        let saved_pos = p.pos;
        let saved_diags = p.diagnostics.len();
        match parse_dispatched_op_value(p, &field, op, op_tok.span, true)
            .and_then(|v| p.expect_eof().map(|()| v))
        {
            Ok(v) => v,
            Err(orig_err) => {
                p.pos = saved_pos;
                p.diagnostics.truncate(saved_diags);
                if let Ok(ty) = p
                    .parse_type_expr()
                    .and_then(|ty| p.expect_eof().map(|()| ty))
                {
                    OpValue::Type(ty)
                } else {
                    p.pos = saved_pos;
                    p.diagnostics.truncate(saved_diags);
                    return Err(orig_err);
                }
            }
        }
    } else {
        let v = parse_dispatched_op_value(p, &field, op, op_tok.span, allow_type_fallback)?;
        p.expect_eof()?;
        v
    };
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

#[allow(clippy::too_many_lines)]
fn parse_dispatched_op_value(
    p: &mut Parser,
    field: &str,
    op: SetOp,
    op_span: Span,
    allow_type_fallback: bool,
) -> PResult<OpValue> {
    if op == SetOp::Assign && field != "out" && allow_type_fallback {
        let saved_pos = p.pos;
        let saved_diags = p.diagnostics.len();
        if let Ok(ty) = p.parse_type_expr()
            && p.at(TokenKind::Eof)
            && !is_ambiguous_attr_type(&ty)
        {
            return Ok(OpValue::Type(ty));
        }
        p.pos = saved_pos;
        p.diagnostics.truncate(saved_diags);
    }
    match field {
        "in" => match op {
            SetOp::AddAssign => Ok(OpValue::Param(p.parse_param()?)),
            SetOp::SubAssign => Ok(OpValue::Word(p.expect_word()?)),
            SetOp::Assign => Err(Diagnostic::error(
                "E_PARSE",
                op_span,
                "`.in` only supports `+=` or `-=`",
            )),
        },
        "out" => {
            require_assign(field, op, op_span)?;
            Ok(OpValue::Type(p.parse_type_expr()?))
        }
        "fails" => match op {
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
        "env" => match op {
            SetOp::Assign => {
                p.expect(TokenKind::LBracket, "`[`")?;
                let tags = if p.at(TokenKind::RBracket) {
                    Vec::new()
                } else {
                    p.parse_tag_list()?
                };
                p.expect(TokenKind::RBracket, "`]`")?;
                Ok(OpValue::Tags(tags))
            }
            SetOp::AddAssign | SetOp::SubAssign => Ok(OpValue::Tag(p.expect_tag()?)),
        },
        "effects" => Ok(OpValue::Effects(p.parse_effect_list()?)),
        "atomic" => {
            require_assign(field, op, op_span)?;
            Ok(OpValue::Atomic(p.parse_atomic_spec()?))
        }
        "requires" | "ok_when" | "ensures_ok" => {
            require_assign(field, op, op_span)?;
            Ok(OpValue::Expr(p.parse_expr()?))
        }
        "creates_on_ok"
        | "discharges_on_ok"
        | "discharges_if_active_on_ok"
        | "assumes"
        | "enforces" => {
            if p.at(TokenKind::Star) {
                Ok(OpValue::Wildcard(p.parse_wildcard_set()?))
            } else if p.eat(TokenKind::LBracket) {
                let paths = if p.at(TokenKind::RBracket) {
                    Vec::new()
                } else {
                    p.parse_path_list()?
                };
                p.expect(TokenKind::RBracket, "`]`")?;
                Ok(OpValue::Paths(paths))
            } else {
                Ok(OpValue::Paths(p.parse_path_list()?))
            }
        }
        "creates_on_fail" | "creates_on_env" | "discharges_on_fail" => {
            Ok(OpValue::VariantObls(p.parse_variant_obl_block()?))
        }
        "invokes" => {
            require_assign(field, op, op_span)?;
            Ok(OpValue::Ref(parse_untagged_ref(p)?))
        }
        "next" => {
            require_assign(field, op, op_span)?;
            Ok(OpValue::StepTarget(p.parse_step_target()?))
        }
        "retry" => {
            require_assign(field, op, op_span)?;
            Ok(OpValue::Attrs(p.parse_attr_list()?))
        }
        "on_fail" | "on_env" => Ok(OpValue::OutcomeArms(p.parse_outcome_arm_block()?)),
        "hold_locks" => Ok(OpValue::LockSpans(p.parse_lock_spans()?)),
        "max_actors" | "instances" => {
            require_assign(field, op, op_span)?;
            Ok(OpValue::Int(p.expect_int()?))
        }
        "initial" | "absent" => {
            require_assign(field, op, op_span)?;
            Ok(OpValue::Tag(p.expect_tag()?))
        }
        _ => Ok(OpValue::AttrVal(p.parse_attr_val()?)),
    }
}

fn is_ambiguous_attr_type(ty: &crate::syntax::ast::TypeExpr) -> bool {
    if ty.optional {
        return false;
    }
    match &ty.base {
        crate::syntax::ast::BaseType::Named {
            projection: None | Some(crate::syntax::ast::NamedTypeProj::Member(_)),
            ..
        } => true,
        crate::syntax::ast::BaseType::Record(fields) => {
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
        TokenKind::KwAssumption => Some(OpKind::Assumption),
        TokenKind::KwSchema => Some(OpKind::Schema),
        TokenKind::KwType => Some(OpKind::Type),
        TokenKind::KwLock => Some(OpKind::Lock),
        TokenKind::KwObligation => Some(OpKind::Obligation),
        TokenKind::KwInvariant => Some(OpKind::Invariant),
        TokenKind::KwSource => Some(OpKind::Source),
        TokenKind::KwComponent => Some(OpKind::Component),
        TokenKind::KwMachine => Some(OpKind::Machine),
        TokenKind::KwPort => Some(OpKind::Port),
        TokenKind::KwFlow => Some(OpKind::Flow),
        TokenKind::Ident => match tok.text.as_str() {
            "column" => Some(OpKind::Column),
            "spec_fn" => Some(OpKind::SpecFn),
            "counter" => Some(OpKind::Counter),
            "transition" => Some(OpKind::Transition),
            "step" => Some(OpKind::Step),
            _ => None,
        },
        _ => None,
    }
}

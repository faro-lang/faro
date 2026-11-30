//! Type expressions, attribute lists, wildcard sets, and Pratt `FaroExpr` parsing.

use crate::syntax::ast::{
    Attr, AttrItem, AttrKey, AttrVal, BaseType, BinaryOp, Expr, InstantUnit, ListValSuffix,
    Literal, NamedTypeProj, Path, PatternCall, RangeSpec, RecordField, TextUnit, TransitionTarget,
    TypeExpr, UnaryOp, WildcardOp, WildcardSet,
};
use crate::syntax::parser::{PResult, Parser};
use crate::syntax::token::TokenKind;

impl Parser {
    pub(crate) fn parse_type_expr(&mut self) -> PResult<TypeExpr> {
        let base = self.parse_base_type()?;
        let optional = self.eat(TokenKind::Question);
        Ok(TypeExpr { base, optional })
    }

    fn parse_base_type(&mut self) -> PResult<BaseType> {
        if self.at(TokenKind::Ident) && !self.at_offset(1, TokenKind::ColonColon) {
            match self.peek(0).text.as_str() {
                "Unit" => {
                    self.bump();
                    return Ok(BaseType::Unit);
                }
                "Bool" => {
                    self.bump();
                    return Ok(BaseType::Bool);
                }
                "Int" => return self.parse_int_type(),
                "Decimal" => return self.parse_decimal_type(),
                "Text" => return self.parse_text_type(),
                "Bytes" => return self.parse_bytes_type(),
                "Instant" => return self.parse_instant_type(),
                "Enum" => return self.parse_enum_type(),
                "Id" => return self.parse_generic_path_type(BaseType::Id),
                "Row" => return self.parse_generic_path_type(BaseType::Row),
                "Pick" => return self.parse_pick_type(),
                "List" => return self.parse_list_type(),
                "Map" => return self.parse_map_type(),
                "Option" => return self.parse_option_type(),
                _ => {}
            }
        }
        if self.eat(TokenKind::LBrace) {
            return self.parse_record_type();
        }
        if self.at(TokenKind::Ident) {
            let path = self.parse_path()?;
            let projection = if self.eat(TokenKind::LBracket) {
                let fields = self.parse_ident_list()?;
                self.expect(TokenKind::RBracket, "`]`")?;
                Some(NamedTypeProj::Fields(fields))
            } else if self.eat(TokenKind::Dot) {
                Some(NamedTypeProj::Member(self.expect_word()?))
            } else {
                None
            };
            return Ok(BaseType::Named { path, projection });
        }
        Err(self.error_here("expected type expression"))
    }

    fn parse_int_type(&mut self) -> PResult<BaseType> {
        self.bump();
        let range = if self.eat(TokenKind::LParen) {
            let r = self.parse_range_spec()?;
            self.expect(TokenKind::RParen, "`)`")?;
            Some(r)
        } else {
            None
        };
        Ok(BaseType::Int(range))
    }

    fn parse_decimal_type(&mut self) -> PResult<BaseType> {
        self.bump();
        self.expect(TokenKind::LParen, "`(`")?;
        let precision = self.expect_int()?;
        self.expect(TokenKind::Comma, "`,`")?;
        let scale = self.expect_int()?;
        self.expect(TokenKind::Comma, "`,`")?;
        self.expect_ctx("rounding")?;
        self.expect(TokenKind::Colon, "`:`")?;
        let rounding = self.expect_ident()?;
        self.expect(TokenKind::RParen, "`)`")?;
        Ok(BaseType::Decimal {
            precision,
            scale,
            rounding,
        })
    }

    fn parse_text_type(&mut self) -> PResult<BaseType> {
        self.bump();
        self.expect(TokenKind::LParen, "`(`")?;
        let range = self.parse_range_spec()?;
        self.expect(TokenKind::Comma, "`,`")?;
        let unit = if self.at_ctx("bytes") {
            self.bump();
            TextUnit::Bytes
        } else if self.at_ctx("codepoints") {
            self.bump();
            TextUnit::Codepoints
        } else {
            return Err(self.error_here("expected `bytes` or `codepoints`"));
        };
        self.expect(TokenKind::RParen, "`)`")?;
        Ok(BaseType::Text { range, unit })
    }

    fn parse_bytes_type(&mut self) -> PResult<BaseType> {
        self.bump();
        self.expect(TokenKind::LParen, "`(`")?;
        let range = self.parse_range_spec()?;
        self.expect(TokenKind::RParen, "`)`")?;
        Ok(BaseType::Bytes(range))
    }

    fn parse_instant_type(&mut self) -> PResult<BaseType> {
        self.bump();
        self.expect(TokenKind::LParen, "`(`")?;
        let unit = if self.at_ctx("ms") {
            self.bump();
            InstantUnit::Ms
        } else if self.at_ctx("us") {
            self.bump();
            InstantUnit::Us
        } else {
            return Err(self.error_here("expected `ms` or `us`"));
        };
        self.expect(TokenKind::RParen, "`)`")?;
        Ok(BaseType::Instant(unit))
    }

    fn parse_enum_type(&mut self) -> PResult<BaseType> {
        self.bump();
        self.expect(TokenKind::LBracket, "`[`")?;
        let tags = self.parse_tag_list()?;
        self.expect(TokenKind::RBracket, "`]`")?;
        Ok(BaseType::Enum(tags))
    }

    fn parse_generic_path_type<F>(&mut self, wrap: F) -> PResult<BaseType>
    where
        F: FnOnce(Path) -> BaseType,
    {
        self.bump();
        self.expect(TokenKind::Lt, "`<`")?;
        let path = self.parse_path()?;
        self.expect(TokenKind::Gt, "`>`")?;
        Ok(wrap(path))
    }

    fn parse_pick_type(&mut self) -> PResult<BaseType> {
        self.bump();
        self.expect(TokenKind::Lt, "`<`")?;
        let schema = self.parse_path()?;
        self.expect(TokenKind::Comma, "`,`")?;
        self.expect(TokenKind::LBracket, "`[`")?;
        let fields = self.parse_ident_list()?;
        self.expect(TokenKind::RBracket, "`]`")?;
        self.expect(TokenKind::Gt, "`>`")?;
        Ok(BaseType::Pick { schema, fields })
    }

    fn parse_list_type(&mut self) -> PResult<BaseType> {
        self.bump();
        self.expect(TokenKind::Lt, "`<`")?;
        let elem = Box::new(self.parse_type_expr()?);
        self.expect(TokenKind::Gt, "`>`")?;
        let range = if self.eat(TokenKind::LParen) {
            let r = self.parse_range_spec()?;
            self.expect(TokenKind::RParen, "`)`")?;
            Some(r)
        } else {
            None
        };
        Ok(BaseType::List { elem, range })
    }

    fn parse_map_type(&mut self) -> PResult<BaseType> {
        self.bump();
        self.expect(TokenKind::Lt, "`<`")?;
        let key = Box::new(self.parse_type_expr()?);
        self.expect(TokenKind::Comma, "`,`")?;
        let value = Box::new(self.parse_type_expr()?);
        self.expect(TokenKind::Gt, "`>`")?;
        let range = if self.eat(TokenKind::LParen) {
            let r = self.parse_range_spec()?;
            self.expect(TokenKind::RParen, "`)`")?;
            Some(r)
        } else {
            None
        };
        Ok(BaseType::Map { key, value, range })
    }

    fn parse_option_type(&mut self) -> PResult<BaseType> {
        self.bump();
        self.expect(TokenKind::Lt, "`<`")?;
        let inner = Box::new(self.parse_type_expr()?);
        self.expect(TokenKind::Gt, "`>`")?;
        Ok(BaseType::Option(inner))
    }

    fn parse_record_type(&mut self) -> PResult<BaseType> {
        let mut fields = Vec::new();
        while !self.at(TokenKind::RBrace) && !self.at(TokenKind::Eof) {
            let name = self.expect_word()?;
            self.expect(TokenKind::Colon, "`:`")?;
            let ty = self.parse_type_expr()?;
            fields.push(RecordField { name, ty });
            if !self.eat(TokenKind::Comma) {
                break;
            }
        }
        self.expect(TokenKind::RBrace, "`}`")?;
        Ok(BaseType::Record(fields))
    }

    pub(crate) fn parse_signed_int(&mut self) -> PResult<String> {
        let neg = self.eat(TokenKind::Minus);
        let digits = self.expect_int()?;
        if neg {
            Ok(format!("-{digits}"))
        } else {
            Ok(digits)
        }
    }

    pub(crate) fn parse_range_spec(&mut self) -> PResult<RangeSpec> {
        if self.eat(TokenKind::DotDot) {
            return Ok(RangeSpec {
                lo: None,
                hi: Some(self.parse_signed_int()?),
            });
        }
        let lo = Some(self.parse_signed_int()?);
        self.expect(TokenKind::DotDot, "`..`")?;
        let hi = if self.at(TokenKind::IntLit) || self.at(TokenKind::Minus) {
            Some(self.parse_signed_int()?)
        } else {
            None
        };
        Ok(RangeSpec { lo, hi })
    }

    pub(crate) fn parse_attr(&mut self) -> PResult<Attr> {
        let head = self.expect(TokenKind::AtIdent, "`@attribute`")?.text;
        let mut path = vec![head.trim_start_matches('@').to_owned()];
        while self.eat(TokenKind::ColonColon) {
            path.push(self.expect_word()?);
        }
        let args = if self.eat(TokenKind::LParen) {
            let list = if self.at(TokenKind::RParen) {
                Vec::new()
            } else {
                self.parse_attr_list()?
            };
            self.expect(TokenKind::RParen, "`)`")?;
            Some(list)
        } else {
            None
        };
        Ok(Attr { path, args })
    }

    pub(crate) fn parse_pattern_call(&mut self) -> PResult<PatternCall> {
        let path = self.parse_path()?;
        self.expect(TokenKind::LParen, "`(`")?;
        let args = if self.at(TokenKind::RParen) {
            Vec::new()
        } else {
            self.parse_attr_list()?
        };
        self.expect(TokenKind::RParen, "`)`")?;
        Ok(PatternCall { path, args })
    }

    pub(crate) fn parse_attr_list(&mut self) -> PResult<Vec<AttrItem>> {
        let mut items = vec![self.parse_attr_item()?];
        while self.eat(TokenKind::Comma) {
            if matches!(
                self.peek(0).kind,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace
            ) {
                break;
            }
            items.push(self.parse_attr_item()?);
        }
        Ok(items)
    }

    fn parse_attr_item(&mut self) -> PResult<AttrItem> {
        // Word ":" AttrVal
        if self.peek(0).kind.is_word() && self.at_offset(1, TokenKind::Colon) {
            let word = self.expect_word()?;
            self.bump();
            let value = self.parse_attr_val()?;
            return Ok(AttrItem::Named {
                key: AttrKey::Word(word),
                value,
            });
        }
        // Left-factored outcome key `FieldPath "#" TAG_LIT ":" AttrVal` (V8)
        if self.at(TokenKind::Ident) {
            let saved = self.pos;
            if let Ok(fp) = self.parse_field_path()
                && self.eat(TokenKind::Hash)
                && let Ok(tag) = self.expect_tag()
                && self.eat(TokenKind::Colon)
            {
                let value = self.parse_attr_val()?;
                return Ok(AttrItem::Named {
                    key: AttrKey::Outcome(fp, tag),
                    value,
                });
            }
            self.pos = saved;
        }
        Ok(AttrItem::Positional(self.parse_attr_val()?))
    }

    pub(crate) fn parse_attr_val(&mut self) -> PResult<AttrVal> {
        if self.eat(TokenKind::LBracket) {
            let mut items = Vec::new();
            if !self.at(TokenKind::RBracket) {
                items.push(self.parse_attr_val()?);
                while self.eat(TokenKind::Comma) {
                    if self.at(TokenKind::RBracket) {
                        break;
                    }
                    items.push(self.parse_attr_val()?);
                }
            }
            self.expect(TokenKind::RBracket, "`]`")?;
            let suffix = if self.eat(TokenKind::Arrow) {
                Some(ListValSuffix::Arrow(self.parse_transition_target()?))
            } else if self.eat(TokenKind::FatArrow) {
                Some(ListValSuffix::FatArrow(self.parse_path()?))
            } else {
                None
            };
            return Ok(AttrVal::List { items, suffix });
        }
        if self.at(TokenKind::TagLit) && self.at_offset(1, TokenKind::Arrow) {
            let from = self.expect_tag()?;
            self.bump();
            let to = self.parse_transition_target()?;
            return Ok(AttrVal::TagTransition { from, to });
        }
        if self.at(TokenKind::Star) {
            return Ok(AttrVal::Wildcard(self.parse_wildcard_set()?));
        }
        if self.eat(TokenKind::LBrace) {
            let mut fields = Vec::new();
            while !self.at(TokenKind::RBrace) && !self.at(TokenKind::Eof) {
                let k = self.expect_word()?;
                self.expect(TokenKind::Colon, "`:`")?;
                let v = self.parse_attr_val()?;
                fields.push((k, v));
                if !self.eat(TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::RBrace, "`}`")?;
            return Ok(AttrVal::Record(fields));
        }
        if (self.at(TokenKind::IntLit) && self.at_offset(1, TokenKind::DotDot))
            || (self.at(TokenKind::Minus)
                && self.at_offset(1, TokenKind::IntLit)
                && self.at_offset(2, TokenKind::DotDot))
            || self.at(TokenKind::DotDot)
        {
            return Ok(AttrVal::Range(self.parse_range_spec()?));
        }
        Ok(AttrVal::Expr(self.parse_expr()?))
    }

    fn parse_transition_target(&mut self) -> PResult<TransitionTarget> {
        if self.at(TokenKind::TagLit) {
            Ok(TransitionTarget::Tag(self.expect_tag()?))
        } else if self.at_ctx("self") {
            self.bump();
            Ok(TransitionTarget::SelfState)
        } else {
            Err(self.error_here("expected state tag or `self`"))
        }
    }

    pub(crate) fn parse_wildcard_set(&mut self) -> PResult<WildcardSet> {
        self.expect(TokenKind::Star, "`*`")?;
        let mut ops = Vec::new();
        while self.at(TokenKind::Minus) || self.at(TokenKind::Plus) {
            let op = if self.eat(TokenKind::Minus) {
                WildcardOp::Sub
            } else {
                self.bump();
                WildcardOp::Add
            };
            self.expect(TokenKind::LBracket, "`[`")?;
            let paths = self.parse_path_list()?;
            self.expect(TokenKind::RBracket, "`]`")?;
            ops.push((op, paths));
        }
        Ok(WildcardSet { ops })
    }

    pub(crate) fn parse_expr(&mut self) -> PResult<Expr> {
        let lhs = self.parse_or_expr()?;
        if self.eat(TokenKind::KwImplies) {
            let rhs = self.parse_expr()?;
            Ok(Expr::Binary {
                op: BinaryOp::Implies,
                left: Box::new(lhs),
                right: Box::new(rhs),
            })
        } else {
            Ok(lhs)
        }
    }

    fn parse_or_expr(&mut self) -> PResult<Expr> {
        let mut expr = self.parse_and_expr()?;
        while self.eat(TokenKind::PipePipe) {
            let right = self.parse_and_expr()?;
            expr = Expr::Binary {
                op: BinaryOp::Or,
                left: Box::new(expr),
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_and_expr(&mut self) -> PResult<Expr> {
        let mut expr = self.parse_cmp_expr()?;
        while self.eat(TokenKind::AmpAmp) {
            let right = self.parse_cmp_expr()?;
            expr = Expr::Binary {
                op: BinaryOp::And,
                left: Box::new(expr),
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_cmp_expr(&mut self) -> PResult<Expr> {
        let expr = self.parse_add_expr()?;
        let cmp_op = match self.peek(0).kind {
            TokenKind::EqEq => Some(BinaryOp::Eq),
            TokenKind::BangEq => Some(BinaryOp::Ne),
            TokenKind::Lt => Some(BinaryOp::Lt),
            TokenKind::LtEq => Some(BinaryOp::Le),
            TokenKind::Gt => Some(BinaryOp::Gt),
            TokenKind::GtEq => Some(BinaryOp::Ge),
            _ => None,
        };
        if let Some(op) = cmp_op {
            self.bump();
            let right = self.parse_add_expr()?;
            return Ok(Expr::Binary {
                op,
                left: Box::new(expr),
                right: Box::new(right),
            });
        }
        if self.at_ctx("in") {
            self.bump();
            if self.eat(TokenKind::LBracket) {
                let mut items = vec![self.parse_in_list_item()?];
                while self.eat(TokenKind::Comma) {
                    if self.at(TokenKind::RBracket) {
                        break;
                    }
                    items.push(self.parse_in_list_item()?);
                }
                self.expect(TokenKind::RBracket, "`]`")?;
                return Ok(Expr::InList {
                    expr: Box::new(expr),
                    items,
                });
            }
            let range = self.parse_range_spec()?;
            return Ok(Expr::InRange {
                expr: Box::new(expr),
                range,
            });
        }
        Ok(expr)
    }

    fn parse_in_list_item(&mut self) -> PResult<Literal> {
        if self.at(TokenKind::TagLit) {
            Ok(Literal::Tag(self.expect_tag()?))
        } else if self.at(TokenKind::StrLit) {
            Ok(Literal::Str(self.expect_str()?))
        } else {
            Ok(Literal::Int(self.parse_signed_int()?))
        }
    }

    fn parse_add_expr(&mut self) -> PResult<Expr> {
        let mut expr = self.parse_mul_expr()?;
        while self.at(TokenKind::Plus) || self.at(TokenKind::Minus) {
            let op = if self.eat(TokenKind::Plus) {
                BinaryOp::Add
            } else {
                self.bump();
                BinaryOp::Sub
            };
            let right = self.parse_mul_expr()?;
            expr = Expr::Binary {
                op,
                left: Box::new(expr),
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_mul_expr(&mut self) -> PResult<Expr> {
        let mut expr = self.parse_unary_expr()?;
        while self.eat(TokenKind::Star) {
            let right = self.parse_unary_expr()?;
            expr = Expr::Binary {
                op: BinaryOp::Mul,
                left: Box::new(expr),
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_unary_expr(&mut self) -> PResult<Expr> {
        if self.eat(TokenKind::Bang) {
            return Ok(Expr::Unary {
                op: UnaryOp::Not,
                expr: Box::new(self.parse_unary_expr()?),
            });
        }
        if self.eat(TokenKind::Minus) {
            return Ok(Expr::Unary {
                op: UnaryOp::Neg,
                expr: Box::new(self.parse_unary_expr()?),
            });
        }
        self.parse_primary_expr()
    }

    fn parse_primary_expr(&mut self) -> PResult<Expr> {
        match self.peek(0).kind {
            TokenKind::IntLit
            | TokenKind::DecLit
            | TokenKind::StrLit
            | TokenKind::TagLit
            | TokenKind::KwTrue
            | TokenKind::KwFalse
            | TokenKind::KwNone => Ok(Expr::Literal(self.parse_literal()?)),
            TokenKind::KwSome => {
                self.bump();
                self.expect(TokenKind::LParen, "`(`")?;
                let inner = self.parse_expr()?;
                self.expect(TokenKind::RParen, "`)`")?;
                Ok(Expr::Some(Box::new(inner)))
            }
            TokenKind::KwObligation => {
                self.bump();
                self.expect(TokenKind::Dot, "`.`")?;
                let any_active = if self.at_ctx("active") {
                    self.bump();
                    false
                } else if self.at_ctx("any_active") {
                    self.bump();
                    true
                } else {
                    return Err(self.error_here("expected `active` or `any_active`"));
                };
                self.expect(TokenKind::LParen, "`(`")?;
                let target = self.parse_path()?;
                self.expect(TokenKind::RParen, "`)`")?;
                Ok(Expr::Obligation { any_active, target })
            }
            TokenKind::LBrace => {
                self.bump();
                let mut fields = Vec::new();
                while !self.at(TokenKind::RBrace) && !self.at(TokenKind::Eof) {
                    let k = self.expect_word()?;
                    self.expect(TokenKind::Colon, "`:`")?;
                    let v = self.parse_expr()?;
                    fields.push((k, v));
                    if !self.eat(TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(TokenKind::RBrace, "`}`")?;
                Ok(Expr::Record(fields))
            }
            TokenKind::LParen => {
                self.bump();
                let inner = self.parse_expr()?;
                self.expect(TokenKind::RParen, "`)`")?;
                Ok(Expr::Paren(Box::new(inner)))
            }
            TokenKind::Ident => {
                let reference = self.parse_ref()?;
                if self.eat(TokenKind::LParen) {
                    let args = if self.at(TokenKind::RParen) {
                        Vec::new()
                    } else {
                        self.parse_attr_list()?
                    };
                    self.expect(TokenKind::RParen, "`)`")?;
                    Ok(Expr::Call {
                        callee: reference,
                        args,
                    })
                } else {
                    Ok(Expr::Ref(reference))
                }
            }
            _ => Err(self.error_here("expected expression")),
        }
    }

    pub(crate) fn parse_literal(&mut self) -> PResult<Literal> {
        match self.peek(0).kind {
            TokenKind::IntLit => Ok(Literal::Int(self.bump().text)),
            TokenKind::DecLit => Ok(Literal::Dec(self.bump().text)),
            TokenKind::StrLit => Ok(Literal::Str(self.bump().text)),
            TokenKind::TagLit => Ok(Literal::Tag(self.bump().text)),
            TokenKind::KwTrue => {
                self.bump();
                Ok(Literal::Bool(true))
            }
            TokenKind::KwFalse => {
                self.bump();
                Ok(Literal::Bool(false))
            }
            TokenKind::KwNone => {
                self.bump();
                Ok(Literal::None)
            }
            _ => Err(self.error_here("expected literal")),
        }
    }

    pub(crate) fn parse_ident_list(&mut self) -> PResult<Vec<String>> {
        let mut items = vec![self.expect_ident()?];
        while self.eat(TokenKind::Comma) {
            if !self.at(TokenKind::Ident) {
                break;
            }
            items.push(self.expect_ident()?);
        }
        Ok(items)
    }

    pub(crate) fn parse_path_list(&mut self) -> PResult<Vec<Path>> {
        let mut items = vec![self.parse_path()?];
        while self.eat(TokenKind::Comma) {
            if !self.at(TokenKind::Ident) {
                break;
            }
            items.push(self.parse_path()?);
        }
        Ok(items)
    }

    pub(crate) fn parse_tag_list(&mut self) -> PResult<Vec<String>> {
        let mut items = vec![self.expect_tag()?];
        while self.eat(TokenKind::Comma) {
            if !self.at(TokenKind::TagLit) {
                break;
            }
            items.push(self.expect_tag()?);
        }
        Ok(items)
    }
}

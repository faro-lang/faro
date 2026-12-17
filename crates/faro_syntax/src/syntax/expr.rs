//! Type expressions, attribute lists, spreads/wildcards, and Pratt `FaroExpr` parsing
//! for `.faro` v0.2 (`docs/lang/03-faro-v0.2-syntax-spec.md` §5).

use crate::diag::Span;
use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, BinaryOp, Expr, InstantUnit, Literal, MacroAttr,
    PatternCall, RangeSpec, TextUnit, TypeExpr, UnaryOp,
};
use crate::syntax::parser::{PResult, Parser};
use crate::syntax::token::TokenKind;

impl Parser {
    pub(crate) fn parse_type_expr(&mut self) -> PResult<TypeExpr> {
        record!(self, Type, Self::read_type_expr)
    }

    fn read_type_expr(&mut self) -> PResult<TypeExpr> {
        let base = self.parse_base_type()?;
        let optional = self.eat(TokenKind::Question);
        Ok(TypeExpr { base, optional })
    }

    fn parse_base_type(&mut self) -> PResult<BaseType> {
        if self.eat(TokenKind::KwVoid) {
            return Ok(BaseType::Void);
        }
        if self.at(TokenKind::Ident)
            && !self.at_offset(1, TokenKind::ColonColon)
            && !self.at_offset(1, TokenKind::Dot)
        {
            match self.peek(0).text.as_str() {
                "Bool" => {
                    self.bump();
                    return Ok(BaseType::Bool);
                }
                "Uuid" => {
                    self.bump();
                    return Ok(BaseType::Uuid);
                }
                "Int" => return self.parse_int_type(),
                "Decimal" => return self.parse_decimal_type(),
                "Text" => return self.parse_text_type(),
                "Bytes" => return self.parse_bytes_type(),
                "Instant" => return self.parse_instant_type(),
                "Enum" => return self.parse_enum_type(),
                "Id" => return self.parse_generic_field_path_type(BaseType::Id),
                "Row" => return self.parse_generic_field_path_type(BaseType::Row),
                "Pick" => return self.parse_pick_type(),
                "Fk" => return self.parse_fk_type(),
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
            return Ok(BaseType::Named(self.parse_field_path()?));
        }
        Err(self.error_here(format!(
            "expected type expression, found `{}`",
            self.current_label()
        )))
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

    fn parse_generic_field_path_type<F>(&mut self, wrap: F) -> PResult<BaseType>
    where
        F: FnOnce(crate::syntax::ast::FieldPath) -> BaseType,
    {
        self.bump();
        self.expect(TokenKind::Lt, "`<`")?;
        let fp = self.parse_field_path()?;
        self.expect(TokenKind::Gt, "`>`")?;
        Ok(wrap(fp))
    }

    fn parse_pick_type(&mut self) -> PResult<BaseType> {
        self.bump();
        self.expect(TokenKind::Lt, "`<`")?;
        let schema = self.parse_field_path()?;
        self.expect(TokenKind::Comma, "`,`")?;
        self.expect(TokenKind::LBracket, "`[`")?;
        let fields = self.parse_ident_list()?;
        self.expect(TokenKind::RBracket, "`]`")?;
        self.expect(TokenKind::Gt, "`>`")?;
        Ok(BaseType::Pick { schema, fields })
    }

    fn parse_fk_type(&mut self) -> PResult<BaseType> {
        self.bump();
        self.expect(TokenKind::Lt, "`<`")?;
        let schema = self.parse_field_path()?;
        self.expect(TokenKind::LParen, "`(`")?;
        let column = self.expect_ident()?;
        self.expect(TokenKind::RParen, "`)`")?;
        self.expect(TokenKind::Gt, "`>`")?;
        Ok(BaseType::Fk { schema, column })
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
            if self.check_trailing_doc_before(&[TokenKind::RBrace, TokenKind::Eof]) {
                break;
            }
            fields.push(self.parse_field_decl()?);
        }
        let trailing_comments = self.take_comments();
        self.expect(TokenKind::RBrace, "`}`")?;
        Ok(BaseType::Record {
            fields,
            trailing_comments,
        })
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

    /// Parses `@Path` (`AT_IDENT ("::" Word)*`) returning the segment names (without `@`) and start byte.
    pub(crate) fn parse_at_path(&mut self) -> PResult<(Vec<String>, usize)> {
        record!(self, AtPath, Self::read_at_path)
    }

    fn read_at_path(&mut self) -> PResult<(Vec<String>, usize)> {
        let head_tok = self.expect(TokenKind::AtIdent, "`@macro`")?;
        let start = head_tok.span.start;
        let mut path = vec![head_tok.text.trim_start_matches('@').to_owned()];
        while self.eat(TokenKind::ColonColon) {
            path.push(self.expect_word()?);
        }
        Ok((path, start))
    }

    pub(crate) fn parse_macro_attr(&mut self) -> PResult<MacroAttr> {
        record!(self, Decorator, Self::read_macro_attr)
    }

    fn read_macro_attr(&mut self) -> PResult<MacroAttr> {
        let (path, start) = self.parse_at_path()?;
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
        let end = self.prev_end(start);
        Ok(MacroAttr {
            path,
            args,
            span: Span::new(start, end),
        })
    }

    pub(crate) fn parse_pattern_call(&mut self) -> PResult<PatternCall> {
        record!(self, Hook, Self::read_pattern_call)
    }

    fn read_pattern_call(&mut self) -> PResult<PatternCall> {
        let start = self.peek(0).span.start;
        let path = self.parse_path()?;
        self.expect(TokenKind::LParen, "`(`")?;
        let args = if self.at(TokenKind::RParen) {
            Vec::new()
        } else {
            self.parse_attr_list()?
        };
        self.expect(TokenKind::RParen, "`)`")?;
        let end = self.prev_end(start);
        Ok(PatternCall {
            path,
            args,
            span: Span::new(start, end),
        })
    }

    pub(crate) fn parse_attr_list(&mut self) -> PResult<Vec<AttrItem>> {
        let mut items = vec![self.parse_attr_item()?];
        while self.eat(TokenKind::Comma) {
            if matches!(
                self.peek(0).kind,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace | TokenKind::Eof
            ) {
                break;
            }
            items.push(self.parse_attr_item()?);
        }
        Ok(items)
    }

    /// Left-factored `AttrItem ::= FieldPath ":" AttrVal | Word ":" AttrVal | AttrVal` (`R4(d)`).
    fn parse_attr_item(&mut self) -> PResult<AttrItem> {
        record!(self, Argument, Self::read_attr_item)
    }

    fn read_attr_item(&mut self) -> PResult<AttrItem> {
        if self.peek(0).kind.is_word() && self.at_offset(1, TokenKind::Colon) {
            let word = self.expect_word()?;
            self.bump(); // `:`
            let value = self.parse_attr_val()?;
            return Ok(AttrItem::Named {
                key: AttrKey::Word(word),
                value,
            });
        }
        if self.at(TokenKind::Ident)
            && matches!(self.peek(1).kind, TokenKind::Dot | TokenKind::ColonColon)
        {
            let saved = self.checkpoint();
            if let Ok(fp) = self.parse_field_path()
                && self.eat(TokenKind::Colon)
            {
                let value = self.parse_attr_val()?;
                return Ok(AttrItem::Named {
                    key: AttrKey::FieldPath(fp),
                    value,
                });
            }
            self.rollback(saved);
        }
        Ok(AttrItem::Positional(self.parse_attr_val()?))
    }

    pub(crate) fn parse_attr_val(&mut self) -> PResult<AttrVal> {
        record!(self, Value, Self::read_attr_val)
    }

    fn read_attr_val(&mut self) -> PResult<AttrVal> {
        if self.eat(TokenKind::LBracket) {
            let mut items = Vec::new();
            if !self.at(TokenKind::RBracket) {
                items.push(self.parse_list_element()?);
                while self.eat(TokenKind::Comma) {
                    if self.at(TokenKind::RBracket) {
                        break;
                    }
                    items.push(self.parse_list_element()?);
                }
            }
            self.expect(TokenKind::RBracket, "`]`")?;
            let fat_arrow = if self.eat(TokenKind::FatArrow) {
                Some(self.parse_path()?)
            } else {
                None
            };
            return Ok(AttrVal::List { items, fat_arrow });
        }
        if !self.authored() && self.eat(TokenKind::Ellipsis) {
            return Ok(AttrVal::Spread(self.parse_field_path()?));
        }
        if self.eat(TokenKind::Star) {
            return Ok(AttrVal::Wildcard);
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
        if self.starts_range_spec() {
            return Ok(AttrVal::Range(self.parse_range_spec()?));
        }
        Ok(AttrVal::Expr(self.parse_expr()?))
    }

    fn parse_list_element(&mut self) -> PResult<AttrVal> {
        #[cfg(feature = "m9-stage")]
        if self.authored() && self.at(TokenKind::Ellipsis) {
            return self.tracked(crate::syntax::authored::Role::Value, |p| {
                p.bump();
                p.expect_ctx("local")?;
                Ok(AttrVal::Spread(Self::simple_reference("local")))
            });
        }
        self.parse_attr_val()
    }

    fn starts_range_spec(&self) -> bool {
        self.at(TokenKind::DotDot)
            || (self.at(TokenKind::IntLit) && self.at_offset(1, TokenKind::DotDot))
            || (self.at(TokenKind::Minus)
                && self.at_offset(1, TokenKind::IntLit)
                && self.at_offset(2, TokenKind::DotDot))
    }

    pub(crate) fn parse_expr(&mut self) -> PResult<Expr> {
        record!(self, Expression, Self::read_expr)
    }

    fn read_expr(&mut self) -> PResult<Expr> {
        let lhs = self.parse_or_expr()?;
        if self.eat(TokenKind::KwImplies) {
            #[cfg(feature = "m9-stage")]
            let rhs = self.binary_rhs(Self::parse_expr)?;
            #[cfg(not(feature = "m9-stage"))]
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
        while self.at(TokenKind::PipePipe) {
            self.bump();
            #[cfg(feature = "m9-stage")]
            let right = self.binary_rhs(Self::parse_and_expr)?;
            #[cfg(not(feature = "m9-stage"))]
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
        while self.at(TokenKind::AmpAmp) {
            self.bump();
            #[cfg(feature = "m9-stage")]
            let right = self.binary_rhs(Self::parse_cmp_expr)?;
            #[cfg(not(feature = "m9-stage"))]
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
            #[cfg(feature = "m9-stage")]
            let right = self.binary_rhs(Self::parse_add_expr)?;
            #[cfg(not(feature = "m9-stage"))]
            let right = self.parse_add_expr()?;
            return Ok(Expr::Binary {
                op,
                left: Box::new(expr),
                right: Box::new(right),
            });
        }
        if self.at_ctx("in") && !self.at_offset(1, TokenKind::Colon) {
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
            #[cfg(feature = "m9-stage")]
            let right = self.binary_rhs(Self::parse_mul_expr)?;
            #[cfg(not(feature = "m9-stage"))]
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
        while self.at(TokenKind::Star) {
            self.bump();
            #[cfg(feature = "m9-stage")]
            let right = self.binary_rhs(Self::parse_unary_expr)?;
            #[cfg(not(feature = "m9-stage"))]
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
        record!(self, Unary, Self::read_unary_expr)
    }

    fn read_unary_expr(&mut self) -> PResult<Expr> {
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
                let fp = self.parse_field_path()?;
                if self.eat(TokenKind::LParen) {
                    let args = if self.at(TokenKind::RParen) {
                        Vec::new()
                    } else {
                        self.parse_attr_list()?
                    };
                    self.expect(TokenKind::RParen, "`)`")?;
                    Ok(Expr::Call { callee: fp, args })
                } else {
                    Ok(Expr::FieldPath(fp))
                }
            }
            _ => Err(self.error_here(format!(
                "expected expression, found `{}`",
                self.current_label()
            ))),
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
            _ => Err(self.error_here(format!(
                "expected literal, found `{}`",
                self.current_label()
            ))),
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

    pub(crate) fn parse_path_list(&mut self) -> PResult<Vec<crate::syntax::ast::Path>> {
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

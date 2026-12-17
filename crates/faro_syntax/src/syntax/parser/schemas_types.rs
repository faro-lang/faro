//! Parsers for `datastore`, nested `schema`, `struct`, `type`, `extern fn`, and parameters
//! in `.faro` v0.2 (`docs/lang/03-faro-v0.2-syntax-spec.md` §3.4, §5).

use crate::diag::Span;
use crate::syntax::ast::{
    ColumnDecl, DatastoreDecl, ExternFnDecl, FieldDecl, ForeignKeyDecl, Param, SchemaDecl,
    SchemaMember, SchemaMemberKind, StructDecl, TypeDecl, TypeRhs,
};
use crate::syntax::parser::{PResult, Parser, is_schema_decl_sync, is_schema_member_sync};
use crate::syntax::token::TokenKind;

impl Parser {
    pub(super) fn parse_datastore_tail(&mut self) -> PResult<DatastoreDecl> {
        let start = self
            .expect(TokenKind::KwDatastore, "`datastore`")?
            .span
            .start;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon, "`:`")?;
        let kind = self.expect_ident()?;

        let (has_body, schemas, trailing_comments) = if self.eat(TokenKind::LBrace) {
            let schemas = self.parse_recovered_list(
                &[TokenKind::RBrace, TokenKind::Eof],
                Self::parse_schema_decl,
                is_schema_decl_sync,
                |p| p.at(TokenKind::RBrace),
            );
            let trailing = self.take_comments();
            self.expect(TokenKind::RBrace, "`}`")?;
            (true, schemas, trailing)
        } else {
            (false, Vec::new(), Vec::new())
        };
        let end = self.prev_end(start);
        Ok(DatastoreDecl {
            name,
            kind,
            has_body,
            schemas,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    pub(crate) fn parse_schema_decl(&mut self) -> PResult<SchemaDecl> {
        record!(self, Schema, Self::read_schema_decl)
    }

    fn read_schema_decl(&mut self) -> PResult<SchemaDecl> {
        let (mut comments, description, start) = self.take_doc_and_comments();
        let bracket_attrs = self.parse_opt_bracket_attrs(&mut comments)?;
        let vis = self.parse_opt_vis(&mut comments)?;
        comments.extend(self.take_comments());

        self.expect(TokenKind::KwSchema, "`schema`")?;
        let name = self.expect_ident()?;
        self.expect(TokenKind::LBrace, "`{`")?;
        let members = self.parse_recovered_list(
            &[TokenKind::RBrace, TokenKind::Eof],
            Self::parse_schema_member,
            is_schema_member_sync,
            |p| p.at(TokenKind::RBrace),
        );
        let trailing_comments = self.take_comments();
        let end = self.expect(TokenKind::RBrace, "`}`")?.span.end;
        Ok(SchemaDecl {
            comments,
            description,
            bracket_attrs,
            vis,
            name,
            members,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    fn parse_schema_member(&mut self) -> PResult<SchemaMember> {
        record!(self, SchemaMember, Self::read_schema_member)
    }

    fn read_schema_member(&mut self) -> PResult<SchemaMember> {
        let (mut comments, description, start) = self.take_doc_and_comments();
        let bracket_attrs = self.parse_opt_bracket_attrs(&mut comments)?;
        comments.extend(self.take_comments());

        let kind = if self.at_ctx("pk") && self.at_offset(1, TokenKind::LParen) {
            self.bump();
            self.bump();
            let cols = self.parse_ident_list()?;
            self.expect(TokenKind::RParen, "`)`")?;
            SchemaMemberKind::Pk(cols)
        } else if self.at_ctx("unique") && self.at_offset(1, TokenKind::LParen) {
            self.bump();
            self.bump();
            let cols = self.parse_ident_list()?;
            self.expect(TokenKind::RParen, "`)`")?;
            SchemaMemberKind::Unique(cols)
        } else if self.at_ctx("fk") && self.at_offset(1, TokenKind::LParen) {
            SchemaMemberKind::Fk(self.parse_fk_constraint()?)
        } else {
            SchemaMemberKind::Column(self.parse_column_decl()?)
        };

        self.optional_separator(true)?;
        let end = self.prev_end(start);
        Ok(SchemaMember {
            comments,
            description,
            bracket_attrs,
            kind,
            span: Span::new(start, end),
        })
    }

    fn parse_fk_constraint(&mut self) -> PResult<ForeignKeyDecl> {
        let start = self.expect_ctx("fk")?.span.start;
        self.expect(TokenKind::LParen, "`(`")?;
        let columns = self.parse_ident_list()?;
        self.expect(TokenKind::RParen, "`)`")?;
        self.expect(TokenKind::Arrow, "`->`")?;
        let target_schema = self.parse_field_path()?;
        self.expect(TokenKind::LParen, "`(`")?;
        let target_columns = self.parse_ident_list()?;
        let end = self.expect(TokenKind::RParen, "`)`")?.span.end;
        Ok(ForeignKeyDecl {
            columns,
            target_schema,
            target_columns,
            span: Span::new(start, end),
        })
    }

    pub(crate) fn parse_column_decl(&mut self) -> PResult<ColumnDecl> {
        let start = self.peek(0).span.start;
        let name = self.expect_word()?;
        self.expect(TokenKind::Colon, "`:`")?;
        let ty = self.parse_type_expr()?;
        let default = if self.eat(TokenKind::Eq) {
            Some(self.parse_literal()?)
        } else {
            None
        };
        let end = self.prev_end(start);
        Ok(ColumnDecl {
            name,
            ty,
            default,
            span: Span::new(start, end),
        })
    }

    pub(super) fn parse_struct_tail(&mut self) -> PResult<StructDecl> {
        let start = self.expect(TokenKind::KwStruct, "`struct`")?.span.start;
        let name = self.expect_ident()?;
        self.expect(TokenKind::LBrace, "`{`")?;
        let mut fields = Vec::new();
        while !self.at(TokenKind::RBrace) && !self.at(TokenKind::Eof) {
            if self.check_trailing_doc_before(&[TokenKind::RBrace, TokenKind::Eof]) {
                break;
            }
            fields.push(self.parse_field_decl()?);
        }
        let trailing_comments = self.take_comments();
        let end = self.expect(TokenKind::RBrace, "`}`")?.span.end;
        Ok(StructDecl {
            name,
            fields,
            trailing_comments,
            span: Span::new(start, end),
        })
    }

    pub(crate) fn parse_field_decl(&mut self) -> PResult<FieldDecl> {
        record!(self, Field, Self::read_field_decl)
    }

    fn read_field_decl(&mut self) -> PResult<FieldDecl> {
        let (comments, description, start) = self.take_doc_and_comments();
        let name = self.expect_word()?;
        self.expect(TokenKind::Colon, "`:`")?;
        let ty = self.parse_type_expr()?;
        self.optional_separator(true)?;
        let end = self.prev_end(start);
        Ok(FieldDecl {
            comments,
            description,
            name,
            ty,
            span: Span::new(start, end),
        })
    }

    pub(super) fn parse_type_tail(&mut self) -> PResult<TypeDecl> {
        let start = self.expect(TokenKind::KwType, "`type`")?.span.start;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Eq, "`=`")?;
        let rhs = self.parse_type_rhs()?;
        let end = self.prev_end(start);
        Ok(TypeDecl {
            name,
            rhs,
            span: Span::new(start, end),
        })
    }

    pub(crate) fn parse_type_rhs(&mut self) -> PResult<TypeRhs> {
        let next_is_path_or_opt = matches!(
            self.peek(1).kind,
            TokenKind::ColonColon | TokenKind::Dot | TokenKind::Question
        );
        if self.at_ctx("opaque") && !next_is_path_or_opt {
            self.bump();
            Ok(TypeRhs::Opaque)
        } else if self.at_ctx("distinct") && !next_is_path_or_opt {
            self.bump();
            Ok(TypeRhs::Distinct(self.parse_type_expr()?))
        } else {
            Ok(TypeRhs::Alias(self.parse_type_expr()?))
        }
    }

    pub(super) fn parse_extern_fn_tail(&mut self) -> PResult<ExternFnDecl> {
        let start = self.expect(TokenKind::KwExtern, "`extern`")?.span.start;
        self.expect_ctx("fn")?;
        let name = self.expect_ident()?;
        self.expect(TokenKind::LParen, "`(`")?;
        let params = if self.at(TokenKind::RParen) {
            Vec::new()
        } else {
            self.parse_param_list()?
        };
        self.expect(TokenKind::RParen, "`)`")?;
        self.expect(TokenKind::Arrow, "`->`")?;
        let ret = self.parse_type_expr()?;
        let end = self.prev_end(start);
        Ok(ExternFnDecl {
            name,
            params,
            ret,
            span: Span::new(start, end),
        })
    }

    pub(crate) fn parse_param_list(&mut self) -> PResult<Vec<Param>> {
        let mut params = vec![self.parse_param()?];
        while self.eat(TokenKind::Comma) {
            if self.at(TokenKind::RParen) || self.at(TokenKind::Eof) {
                break;
            }
            params.push(self.parse_param()?);
        }
        Ok(params)
    }

    pub(crate) fn parse_param(&mut self) -> PResult<Param> {
        record!(self, Parameter, Self::read_param)
    }

    fn read_param(&mut self) -> PResult<Param> {
        let start = self.peek(0).span.start;
        let name = self.expect_word()?;
        let ty = if self.eat(TokenKind::Colon) {
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        let end = self.prev_end(start);
        Ok(Param {
            name,
            ty,
            span: Span::new(start, end),
        })
    }
}

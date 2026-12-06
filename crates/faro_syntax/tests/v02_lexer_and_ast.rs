use faro_syntax::LANGUAGE_VERSION;
use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ParseResult;
use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, BinaryOp, ColumnDecl, CompMember, CompMemberKind,
    ComponentDecl, CounterDecl, CounterOp, CounterUpdate, DatastoreDecl, ErrChannel, Expr,
    ExternFnDecl, FieldDecl, FieldPath, File, ForeignKeyDecl, ImportGroupItem, ImportSpec,
    ImportTail, InstantUnit, InvariantBody, InvariantDecl, Literal, MachineDecl, MachineMember,
    MachineTail, MacroAttr, MacroBodyItem, MacroBodyKind, MacroDecl, NamedDecl, OblMod, OkChannel,
    OutcomeSpec, Param, Path, PatternCall, PortBody, PortDecl, RangeSpec, RelaxationEntry,
    RelaxationsDecl, ReturnsBlock, SchemaDecl, SchemaMember, SchemaMemberKind, StructDecl,
    TextUnit, TopEntry, TopEntryKind, TransitionRhs, TransitionRule, TransitionTarget,
    TransitionTrigger, TypeDecl, TypeExpr, TypeRhs, UnaryOp, Visibility,
};
use faro_syntax::syntax::ast_flow::{
    CallArg, CatchAction, CatchArm, CatchBlock, CompensateSection, ConcurrencyBlock, FlowDecl,
    FlowStepItem, ScopedBlock, StepBlock, StepDecl, StepTransfer, TerminalTransfer,
};
use faro_syntax::syntax::lexer::{escape_str_lit, lex, unescape_str_lit};
use faro_syntax::syntax::token::{Comment, TokenKind};

#[test]
fn reserved_keywords_exact_41_and_word_rule() {
    assert_eq!(LANGUAGE_VERSION, "0.2");
    assert_eq!(TokenKind::RESERVED_KEYWORDS.len(), 41);

    for kw in TokenKind::RESERVED_KEYWORDS {
        let kind = TokenKind::from_keyword(kw).unwrap_or_else(|| panic!("missing keyword `{kw}`"));
        assert!(kind.is_keyword(), "`{kw}` must satisfy is_keyword()");
        assert!(kind.is_word(), "`{kw}` must satisfy is_word()");

        let lexed = lex(kw);
        assert!(lexed.diagnostics.is_empty());
        assert_eq!(lexed.tokens.len(), 2);
        assert_eq!(lexed.tokens[0].kind, kind);
        assert_eq!(lexed.tokens[0].text, kw);
    }

    let contextual = [
        "faro",
        "as",
        "parent",
        "in",
        "distinct",
        "opaque",
        "fn",
        "counter",
        "local",
        "global",
        "pk",
        "unique",
        "fk",
        "deferrable",
        "auto_increment",
        "requires",
        "ensures",
        "ok",
        "logic_err",
        "env_err",
        "creates",
        "discharges",
        "discharges_if_active",
        "transforms",
        "retry",
        "uncertain",
        "timer",
        "self",
        "description",
        "Uuid",
        "Fk",
        "Pick",
        "Option",
        "active",
        "any_active",
    ];
    for word in contextual {
        assert_eq!(TokenKind::from_keyword(word), None);
        let lexed = lex(word);
        assert!(lexed.diagnostics.is_empty());
        assert_eq!(lexed.tokens[0].kind, TokenKind::Ident);
        assert!(lexed.tokens[0].kind.is_word());
        assert!(!lexed.tokens[0].kind.is_keyword());
    }
    assert!(!TokenKind::LParen.is_word());
}

#[test]
fn doc_comments_vs_line_and_divider_comments() {
    let src = concat!(
        "// regular comment\n",
        "//// divider banner\n",
        "/// Summary line\r\n",
        "///   - nested markdown item\n",
        "///\n",
        "///no-leading-space\n",
        "///\ttabbed\n",
        "/* outer /* nested */ still comment */\n",
        "namespace App::Demo\n",
        "// trailing comment\n",
    );
    let lexed = lex(src);
    assert!(lexed.diagnostics.is_empty(), "{:?}", lexed.diagnostics);

    let doc_tokens: Vec<&str> = lexed
        .tokens
        .iter()
        .filter(|t| t.kind == TokenKind::DocComment)
        .map(|t| t.text.as_str())
        .collect();
    assert_eq!(
        doc_tokens,
        vec![
            "Summary line",
            "  - nested markdown item",
            "",
            "no-leading-space",
            "\ttabbed",
        ]
    );

    assert_eq!(lexed.tokens[0].kind, TokenKind::DocComment);
    assert_eq!(lexed.tokens[0].leading_comments.len(), 2);
    assert_eq!(
        lexed.tokens[0].leading_comments[0].text,
        "// regular comment"
    );
    assert_eq!(
        lexed.tokens[0].leading_comments[1].text,
        "//// divider banner"
    );
    assert!(!lexed.tokens[0].leading_comments[0].is_block);

    let ns_tok = lexed
        .tokens
        .iter()
        .find(|t| t.kind == TokenKind::KwNamespace)
        .expect("namespace token");
    assert_eq!(ns_tok.leading_comments.len(), 1);
    assert!(ns_tok.leading_comments[0].is_block);

    let eof = lexed.tokens.last().expect("eof");
    assert_eq!(eof.kind, TokenKind::Eof);
    assert_eq!(eof.leading_comments.len(), 1);
    assert_eq!(eof.leading_comments[0].text, "// trailing comment");
}

#[test]
fn retired_syntax_and_lexical_diagnostics() {
    let lexed = lex("a#Tag ~> 1 /* unterminated");
    assert_eq!(lexed.diagnostics.len(), 3);
    assert_eq!(lexed.diagnostics[0].code, "E_LEX_RETIRED_SYNTAX");
    assert_eq!(lexed.diagnostics[1].code, "E_LEX_RETIRED_SYNTAX");
    assert_eq!(lexed.diagnostics[2].code, "E_LEX_UNTERMINATED_COMMENT");

    let bad_str = lex("\"unterminated");
    assert_eq!(bad_str.diagnostics[0].code, "E_LEX_UNTERMINATED_STR");

    let bad_triple = lex("\"\"\"unterminated");
    assert_eq!(bad_triple.diagnostics[0].code, "E_LEX_UNTERMINATED_STR");

    let bad_tag = lex("'123 'unclosed");
    assert_eq!(bad_tag.diagnostics.len(), 2);
    assert_eq!(bad_tag.diagnostics[0].code, "E_LEX_INVALID_TAG");
    assert_eq!(bad_tag.diagnostics[1].code, "E_LEX_INVALID_TAG");

    let bad_char = lex("$");
    assert_eq!(bad_char.diagnostics.len(), 1);
    assert_eq!(bad_char.diagnostics[0].code, "E_LEX_UNEXPECTED_CHAR");
}

#[test]
fn punctuation_literals_and_string_unescaping() {
    let src = "... .. :: -> => == != <= >= && || += -= . @ @tx_rw ! ? : , ; ( ) [ ] { } < > + - * = | 0..1 10_000 0.2 'Tag-1' \"a\\nb\\r\\t\\\"\\\\\\x\" \"\"\"triple\"\"\"";
    let lexed = lex(src);
    assert!(lexed.diagnostics.is_empty(), "{:?}", lexed.diagnostics);

    let kinds: Vec<TokenKind> = lexed.tokens.iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        vec![
            TokenKind::Ellipsis,
            TokenKind::DotDot,
            TokenKind::ColonColon,
            TokenKind::Arrow,
            TokenKind::FatArrow,
            TokenKind::EqEq,
            TokenKind::BangEq,
            TokenKind::LtEq,
            TokenKind::GtEq,
            TokenKind::AmpAmp,
            TokenKind::PipePipe,
            TokenKind::PlusEq,
            TokenKind::MinusEq,
            TokenKind::Dot,
            TokenKind::At,
            TokenKind::AtIdent,
            TokenKind::Bang,
            TokenKind::Question,
            TokenKind::Colon,
            TokenKind::Comma,
            TokenKind::Semi,
            TokenKind::LParen,
            TokenKind::RParen,
            TokenKind::LBracket,
            TokenKind::RBracket,
            TokenKind::LBrace,
            TokenKind::RBrace,
            TokenKind::Lt,
            TokenKind::Gt,
            TokenKind::Plus,
            TokenKind::Minus,
            TokenKind::Star,
            TokenKind::Eq,
            TokenKind::Pipe,
            TokenKind::IntLit,
            TokenKind::DotDot,
            TokenKind::IntLit,
            TokenKind::IntLit,
            TokenKind::DecLit,
            TokenKind::TagLit,
            TokenKind::StrLit,
            TokenKind::StrLit,
            TokenKind::Eof,
        ]
    );

    assert_eq!(unescape_str_lit("\"\"\"triple\"\"\""), "triple");
    assert_eq!(
        unescape_str_lit("\"a\\nb\\r\\t\\\"\\\\\\x\""),
        "a\nb\r\t\"\\\\x"
    );
    assert_eq!(unescape_str_lit("plain"), "plain");
    assert_eq!(unescape_str_lit("\"a\\\"\""), "a\"");
    assert_eq!(unescape_str_lit("trail\\"), "trail\\");

    let roundtrip = "line1\nline2\r\t\"quoted\"\\slash";
    assert_eq!(unescape_str_lit(&escape_str_lit(roundtrip)), roundtrip);
}

#[test]
fn lex_settlement_prototype_cleanly() {
    let src = include_str!("../../../examples/webhook-showcase/.faro/app/payments/settlement.faro");
    let lexed = lex(src);
    assert!(
        lexed.diagnostics.is_empty(),
        "unexpected lex diagnostics on settlement.faro: {:?}",
        lexed.diagnostics
    );
    let doc_count = lexed
        .tokens
        .iter()
        .filter(|t| t.kind == TokenKind::DocComment)
        .count();
    assert!(
        doc_count >= 10,
        "expected >=10 doc comments, got {doc_count}"
    );
}

fn sample_path() -> Path {
    Path {
        segments: vec!["App".to_owned(), "Demo".to_owned()],
    }
}

fn sample_field_path() -> FieldPath {
    FieldPath {
        path: sample_path(),
        fields: vec!["id".to_owned()],
    }
}

fn sample_expr() -> Expr {
    Expr::Binary {
        op: BinaryOp::And,
        left: Box::new(Expr::Unary {
            op: UnaryOp::Not,
            expr: Box::new(Expr::Literal(Literal::Bool(false))),
        }),
        right: Box::new(Expr::InRange {
            expr: Box::new(Expr::FieldPath(sample_field_path())),
            range: RangeSpec {
                lo: Some("0".to_owned()),
                hi: Some("10".to_owned()),
            },
        }),
    }
}

fn sample_catch(tag: &str, action: CatchAction) -> CatchBlock {
    let span = Span::new(0, 10);
    CatchBlock {
        arms: vec![CatchArm {
            comments: Vec::new(),
            tags: vec![tag.to_owned()],
            action,
            span,
        }],
        trailing_comments: Vec::new(),
        span,
    }
}

#[test]
fn ast_flow_nodes_and_spans() {
    let span = Span::new(0, 10);
    let fp = sample_field_path();
    let expr = sample_expr();

    let step = FlowStepItem::Step(StepDecl {
        comments: vec![Comment {
            span,
            text: "// step".to_owned(),
            is_block: false,
        }],
        description: Some("Step doc".to_owned()),
        name: "s1".to_owned(),
        bind: Some("_".to_owned()),
        callee: fp.clone(),
        args: vec![CallArg {
            name: Some("id".to_owned()),
            value: expr.clone(),
        }],
        retry: Some(vec![AttrItem::Named {
            key: AttrKey::Word("max_attempts".to_owned()),
            value: AttrVal::Expr(Expr::Literal(Literal::Int("2".to_owned()))),
        }]),
        catch: Some(sample_catch("'Err'", CatchAction::Rethrow)),
        transfer: Some(StepTransfer::IfElse {
            branches: vec![(
                expr,
                TerminalTransfer::ReturnOk(Some(Expr::Literal(Literal::None))),
            )],
            else_branch: TerminalTransfer::Goto("c1".to_owned()),
        }),
        span: Span::new(1, 5),
    });
    let tx_block = FlowStepItem::Transaction(ScopedBlock {
        comments: Vec::new(),
        description: None,
        label: Some("tx1".to_owned()),
        target: fp.clone(),
        items: vec![step.clone()],
        trailing_comments: Vec::new(),
        retry: None,
        catch: None,
        transfer: Some(StepTransfer::Terminal(TerminalTransfer::ReturnEnvErr(
            "'DbUnavailable'".to_owned(),
        ))),
        span: Span::new(6, 12),
    });
    let lk_block = FlowStepItem::Lock(ScopedBlock {
        comments: Vec::new(),
        description: None,
        label: None,
        target: fp.clone(),
        items: Vec::new(),
        trailing_comments: Vec::new(),
        retry: None,
        catch: Some(sample_catch(
            "'Locked'",
            CatchAction::Transfer(TerminalTransfer::ReturnLogicErr("'Busy'".to_owned())),
        )),
        transfer: None,
        span: Span::new(13, 20),
    });
    assert_eq!(step.span(), Span::new(1, 5));
    assert_eq!(tx_block.span(), Span::new(6, 12));
    assert_eq!(lk_block.span(), Span::new(13, 20));

    let flow = FlowDecl {
        name: "f".to_owned(),
        target: fp,
        concurrency: Some(ConcurrencyBlock {
            comments: Vec::new(),
            inner_comments: Vec::new(),
            attrs: vec![AttrItem::Positional(AttrVal::Wildcard)],
            trailing_comments: Vec::new(),
            span,
        }),
        steps: Some(StepBlock {
            comments: Vec::new(),
            items: vec![step, tx_block, lk_block],
            trailing_comments: Vec::new(),
            span,
        }),
        compensate: Some(CompensateSection::Pattern {
            comments: Vec::new(),
            call: PatternCall {
                path: sample_path(),
                args: Vec::new(),
                span,
            },
            span,
        }),
        trailing_comments: Vec::new(),
        span,
    };
    assert_eq!(flow, flow.clone());
    assert!(!format!("{flow:?}").is_empty());
}

const fn wrap_top(kind: TopEntryKind, vis: Option<Visibility>) -> TopEntry {
    TopEntry {
        comments: Vec::new(),
        description: None,
        macro_attrs: Vec::new(),
        bracket_attrs: Vec::new(),
        vis,
        kind,
        span: Span::new(0, 10),
    }
}

const fn wrap_comp(kind: CompMemberKind) -> CompMember {
    CompMember {
        comments: Vec::new(),
        description: None,
        macro_attrs: Vec::new(),
        bracket_attrs: Vec::new(),
        vis: None,
        kind,
        span: Span::new(0, 10),
    }
}

fn sample_machine(ty: &TypeExpr) -> MachineDecl {
    let span = Span::new(0, 10);
    MachineDecl {
        name: "M".to_owned(),
        tail: MachineTail::Inline {
            members: vec![
                MachineMember::Counter(CounterDecl {
                    comments: Vec::new(),
                    description: None,
                    name: "n".to_owned(),
                    ty: ty.clone(),
                    init: "0".to_owned(),
                    span,
                }),
                MachineMember::Transition(TransitionRule {
                    comments: Vec::new(),
                    description: None,
                    bracket_attrs: Vec::new(),
                    name: Some("t1".to_owned()),
                    from: vec!["'A'".to_owned()],
                    rhs: TransitionRhs::Normal {
                        to: TransitionTarget::SelfState,
                        trigger: TransitionTrigger::Port {
                            port: sample_field_path(),
                            err: Some((ErrChannel::LogicErr, "'Err'".to_owned())),
                        },
                        guard: Some(sample_expr()),
                        updates: vec![CounterUpdate {
                            counter: "n".to_owned(),
                            op: CounterOp::AddAssign,
                            amount: "1".to_owned(),
                        }],
                    },
                    span,
                }),
            ],
            trailing_comments: Vec::new(),
        },
        span,
    }
}

fn sample_component(ty: &TypeExpr) -> ComponentDecl {
    let span = Span::new(0, 10);
    let path = sample_path();
    let port = PortDecl {
        name: "p".to_owned(),
        params: Vec::new(),
        body: Some(PortBody {
            requires_comments: Vec::new(),
            requires: None,
            returns_comments: Vec::new(),
            returns: Some(ReturnsBlock {
                ok_comments: Vec::new(),
                ok: Some(OkChannel {
                    ty: TypeExpr {
                        base: BaseType::Void,
                        optional: false,
                    },
                    guard: None,
                    obl_mods: vec![OblMod::Transforms {
                        from: vec![path.clone()],
                        to: path.clone(),
                    }],
                    span,
                }),
                logic_err_comments: Vec::new(),
                logic_err: Some(vec![OutcomeSpec {
                    tag: "'E'".to_owned(),
                    guard: None,
                    obl_mods: vec![OblMod::Creates(vec![path])],
                    span,
                }]),
                env_err_comments: Vec::new(),
                env_err: None,
                trailing_comments: Vec::new(),
                span,
            }),
            ensures_comments: Vec::new(),
            ensures: None,
            trailing_comments: Vec::new(),
            span,
        }),
        span,
    };
    let mac = MacroDecl {
        path: vec!["webhook".to_owned()],
        name: "W".to_owned(),
        args: Vec::new(),
        body: Some(vec![MacroBodyItem {
            comments: Vec::new(),
            description: None,
            name: "payload".to_owned(),
            kind: MacroBodyKind::Field(ty.clone()),
            span,
        }]),
        trailing_comments: Vec::new(),
        span,
    };
    ComponentDecl {
        name: "c".to_owned(),
        members: vec![
            wrap_comp(CompMemberKind::Machine(sample_machine(ty))),
            wrap_comp(CompMemberKind::Port(Box::new(port))),
            wrap_comp(CompMemberKind::Macro(mac)),
        ],
        trailing_comments: Vec::new(),
        span,
    }
}

fn sample_datastore() -> DatastoreDecl {
    let span = Span::new(0, 10);
    let fp = sample_field_path();
    DatastoreDecl {
        name: "db".to_owned(),
        kind: "relational".to_owned(),
        has_body: true,
        schemas: vec![SchemaDecl {
            comments: Vec::new(),
            description: None,
            bracket_attrs: Vec::new(),
            vis: None,
            name: "t".to_owned(),
            members: vec![
                SchemaMember {
                    comments: Vec::new(),
                    description: None,
                    bracket_attrs: Vec::new(),
                    kind: SchemaMemberKind::Column(ColumnDecl {
                        name: "id".to_owned(),
                        ty: TypeExpr {
                            base: BaseType::Uuid,
                            optional: false,
                        },
                        default: Some(Literal::Dec("1.0".to_owned())),
                        span,
                    }),
                    span,
                },
                SchemaMember {
                    comments: Vec::new(),
                    description: None,
                    bracket_attrs: Vec::new(),
                    kind: SchemaMemberKind::Fk(ForeignKeyDecl {
                        columns: vec!["id".to_owned()],
                        target_schema: fp,
                        target_columns: vec!["id".to_owned()],
                        span,
                    }),
                    span,
                },
            ],
            trailing_comments: Vec::new(),
            span,
        }],
        trailing_comments: Vec::new(),
        span,
    }
}

fn sample_type_entries(ty: &TypeExpr) -> Vec<TopEntry> {
    let span = Span::new(0, 10);
    vec![
        wrap_top(
            TopEntryKind::Struct(StructDecl {
                name: "S".to_owned(),
                fields: vec![FieldDecl {
                    comments: Vec::new(),
                    description: None,
                    name: "x".to_owned(),
                    ty: ty.clone(),
                    span,
                }],
                trailing_comments: Vec::new(),
                span,
            }),
            None,
        ),
        wrap_top(
            TopEntryKind::Type(TypeDecl {
                name: "T".to_owned(),
                rhs: TypeRhs::Distinct(TypeExpr {
                    base: BaseType::Instant(InstantUnit::Ms),
                    optional: false,
                }),
                span,
            }),
            None,
        ),
        wrap_top(
            TopEntryKind::ExternFn(ExternFnDecl {
                name: "f".to_owned(),
                params: vec![Param {
                    name: "p".to_owned(),
                    ty: Some(ty.clone()),
                    span,
                }],
                ret: ty.clone(),
                span,
            }),
            None,
        ),
        wrap_top(
            TopEntryKind::Lock(NamedDecl {
                name: "l".to_owned(),
                span,
            }),
            None,
        ),
        wrap_top(
            TopEntryKind::Invariant(InvariantDecl {
                name: "inv".to_owned(),
                body_comments: Vec::new(),
                body: InvariantBody::Expr(sample_expr()),
                trailing_comments: Vec::new(),
                span,
            }),
            None,
        ),
    ]
}

#[test]
fn ast_top_decls_and_component_smoke() {
    let span = Span::new(0, 10);
    let path = sample_path();
    let fp = sample_field_path();
    let ty = TypeExpr {
        base: BaseType::Text {
            range: RangeSpec {
                lo: Some("1".to_owned()),
                hi: Some("8".to_owned()),
            },
            unit: TextUnit::Codepoints,
        },
        optional: true,
    };

    let mut import_entry = wrap_top(
        TopEntryKind::Import(ImportSpec {
            path: path.clone(),
            tail: ImportTail::Group(vec![ImportGroupItem {
                name: "X".to_owned(),
                alias: Some("Y".to_owned()),
            }]),
        }),
        Some(Visibility::PubIn(path.clone())),
    );
    import_entry.macro_attrs.push(MacroAttr {
        path: vec!["tx_rw".to_owned()],
        args: Some(vec![AttrItem::Named {
            key: AttrKey::FieldPath(fp.clone()),
            value: AttrVal::Spread(fp),
        }]),
        span,
    });
    import_entry
        .bracket_attrs
        .push(AttrItem::Positional(AttrVal::List {
            items: vec![AttrVal::Record(Vec::new())],
            fat_arrow: Some(path.clone()),
        }));

    let mut entries = vec![
        import_entry,
        wrap_top(
            TopEntryKind::Relaxations(RelaxationsDecl {
                entries: vec![RelaxationEntry {
                    comments: Vec::new(),
                    description: None,
                    vis: Some(Visibility::PubParent),
                    name: "r".to_owned(),
                    text: "unescaped".to_owned(),
                    span,
                }],
                trailing_comments: Vec::new(),
                span,
            }),
            Some(Visibility::Pub),
        ),
        wrap_top(
            TopEntryKind::Datastore(sample_datastore()),
            Some(Visibility::Internal),
        ),
    ];
    entries.extend(sample_type_entries(&ty));
    entries.push(wrap_top(
        TopEntryKind::Component(sample_component(&ty)),
        None,
    ));

    let file = File {
        header_comments: Vec::new(),
        version: Some("0.2".to_owned()),
        namespace_comments: Vec::new(),
        description: Some("Demo".to_owned()),
        namespace: path,
        entries,
        trailing_comments: Vec::new(),
        span,
    };

    assert_eq!(file, file.clone());
    assert!(!format!("{file:?}").is_empty());

    let ok_res = ParseResult {
        value: Some(file),
        diagnostics: Vec::new(),
    };
    assert!(ok_res.is_ok());

    let err_res: ParseResult<File> = ParseResult {
        value: None,
        diagnostics: vec![Diagnostic::error("E_PARSE", span, "bad")],
    };
    assert!(!err_res.is_ok());
}

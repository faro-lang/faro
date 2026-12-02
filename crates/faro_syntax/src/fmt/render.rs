//! Inline expression, type, clause, and attribute renderers for `.faro` formatting.

use std::fmt::Write as _;

use crate::syntax::ast::{
    AtomicSpec, Attr, AttrItem, AttrKey, AttrVal, BaseType, BinaryOp, CallArg, DeltaItem, Effect,
    EnvBranch, Expr, FieldPath, ImportSpec, ImportTail, InstantUnit, InvScope, ListValSuffix,
    Literal, LockSpan, NamedTypeProj, OutcomeArm, OutcomeSpec, Param, Path, PatternCall,
    PortClause, RangeSpec, Ref, SimpleTarget, StepOutcomeClause, StepTarget, TextUnit,
    TransitionKind, TransitionRule, TransitionTarget, TypeExpr, UnaryOp, VariantOblArm, ViaKind,
    Visibility, WildcardOp, WildcardSet,
};

pub(super) const fn port_clause_rank(clause: &PortClause) -> u8 {
    match clause {
        PortClause::Fails(_) => 0,
        PortClause::Env(_) => 1,
        PortClause::Effects(_) => 2,
        PortClause::Atomic(_) => 3,
        PortClause::Idempotent(_) => 4,
    }
}

/// Renders an optional declaration visibility prefix (e.g. `"pub "`, `"internal "`).
#[must_use]
pub fn render_vis_prefix(vis: Option<&Visibility>) -> String {
    match vis {
        None => String::new(),
        Some(Visibility::Internal) => "internal ".to_owned(),
        Some(Visibility::Pub) => "pub ".to_owned(),
        Some(Visibility::PubParent) => "pub(parent) ".to_owned(),
        Some(Visibility::PubIn(path)) => format!("pub(in {}) ", render_path(path)),
    }
}

#[must_use]
pub fn render_path(path: &Path) -> String {
    path.segments.join("::")
}

pub(super) fn render_paths(paths: &[Path]) -> String {
    paths.iter().map(render_path).collect::<Vec<_>>().join(", ")
}

/// Renders a dotted field path (`Path.field1.field2`).
#[must_use]
pub fn render_field_path(fp: &FieldPath) -> String {
    let mut s = render_path(&fp.path);
    for f in &fp.fields {
        s.push('.');
        s.push_str(f);
    }
    s
}

#[must_use]
pub fn render_ref(r: &Ref) -> String {
    let mut s = render_field_path(&r.field_path);
    if let Some(tag) = &r.tag {
        s.push('#');
        s.push_str(tag);
    }
    s
}

pub(super) fn render_import_spec(spec: &ImportSpec) -> String {
    let base = render_path(&spec.path);
    match &spec.tail {
        ImportTail::Plain => base,
        ImportTail::Alias(alias) => format!("{base} as {alias}"),
        ImportTail::Group(items) => {
            let list = items
                .iter()
                .map(|it| {
                    it.alias
                        .as_ref()
                        .map_or_else(|| it.name.clone(), |a| format!("{} as {a}", it.name))
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("{base}::{{{list}}}")
        }
    }
}

#[must_use]
pub fn render_type_expr(ty: &TypeExpr) -> String {
    // Canonical rule (§2.3): Option<T> formats as T?
    if let BaseType::Option(inner) = &ty.base {
        return format!("{}?", render_type_expr(inner));
    }
    let mut s = match &ty.base {
        BaseType::Unit => "Unit".to_owned(),
        BaseType::Bool => "Bool".to_owned(),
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
        BaseType::Instant(unit) => {
            let u = match unit {
                InstantUnit::Ms => "ms",
                InstantUnit::Us => "us",
            };
            format!("Instant({u})")
        }
        BaseType::Enum(tags) => format!("Enum[{}]", tags.join(", ")),
        BaseType::Id(p) => format!("Id<{}>", render_path(p)),
        BaseType::Row(p) => format!("Row<{}>", render_path(p)),
        BaseType::Pick { schema, fields } => {
            format!("Pick<{}, [{}]>", render_path(schema), fields.join(", "))
        }
        BaseType::List { elem, range } => {
            let base = format!("List<{}>", render_type_expr(elem));
            range
                .as_ref()
                .map_or_else(|| base.clone(), |r| format!("{base}({})", render_range(r)))
        }
        BaseType::Map { key, value, range } => {
            let base = format!(
                "Map<{}, {}>",
                render_type_expr(key),
                render_type_expr(value)
            );
            range
                .as_ref()
                .map_or_else(|| base.clone(), |r| format!("{base}({})", render_range(r)))
        }
        BaseType::Option(_) => unreachable!(),
        BaseType::Record(fields) => {
            let list = fields
                .iter()
                .map(|f| format!("{}: {}", f.name, render_type_expr(&f.ty)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{ {list} }}")
        }
        BaseType::Named { path, projection } => {
            let mut s = render_path(path);
            match projection {
                None => {}
                Some(NamedTypeProj::Fields(fields)) => {
                    let _ = write!(s, "[{}]", fields.join(", "));
                }
                Some(NamedTypeProj::Member(m)) => {
                    s.push('.');
                    s.push_str(m);
                }
            }
            s
        }
    };
    if ty.optional {
        s.push('?');
    }
    s
}

pub(super) fn render_range(r: &RangeSpec) -> String {
    match (&r.lo, &r.hi) {
        (Some(lo), Some(hi)) => format!("{lo}..{hi}"),
        (Some(lo), None) => format!("{lo}.."),
        (None, Some(hi)) => format!("..{hi}"),
        (None, None) => "..".to_owned(),
    }
}

/// Renders a comma-separated port or `spec fn` parameter list.
#[must_use]
pub fn render_params(params: &[Param]) -> String {
    params
        .iter()
        .map(render_param)
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn render_param(param: &Param) -> String {
    match param {
        Param::Spread { schema, fields } => {
            format!("...{}[{}]", render_path(schema), fields.join(", "))
        }
        Param::Named { name, ty } => ty.as_ref().map_or_else(
            || name.clone(),
            |t| format!("{name}: {}", render_type_expr(t)),
        ),
    }
}

#[must_use]
pub fn render_inv_scope(scope: &InvScope) -> String {
    match scope {
        InvScope::Always => "always".to_owned(),
        InvScope::OnInvoke(r) => format!("on invoke {}", render_ref(r)),
        InvScope::OnTerminalExit => "on terminal_exit".to_owned(),
        InvScope::OnQuiescence => "on quiescence".to_owned(),
    }
}

/// Renders a single port clause (`fails`, `env`, `effects`, `atomic`, or `idempotent`).
#[must_use]
pub fn render_port_clause(clause: &PortClause) -> String {
    match clause {
        PortClause::Fails(specs) => {
            let list = specs
                .iter()
                .map(render_outcome_spec)
                .collect::<Vec<_>>()
                .join(", ");
            format!("fails [{list}]")
        }
        PortClause::Env(tags) => format!("env [{}]", tags.join(", ")),
        PortClause::Effects(effects) => {
            let list = effects
                .iter()
                .map(render_effect)
                .collect::<Vec<_>>()
                .join(", ");
            format!("effects [{list}]")
        }
        PortClause::Atomic(spec) => format!("atomic {}", render_atomic(spec)),
        PortClause::Idempotent(attrs) => format!("idempotent({})", render_attr_items(attrs)),
    }
}

pub(super) fn render_outcome_spec(spec: &OutcomeSpec) -> String {
    spec.guard.as_ref().map_or_else(
        || spec.tag.clone(),
        |g| format!("{} when {}", spec.tag, render_expr(g)),
    )
}

pub(super) fn render_effect(effect: &Effect) -> String {
    match effect {
        Effect::Pure => "pure".to_owned(),
        Effect::Nondet => "nondet".to_owned(),
        Effect::Reads(p) => format!("reads({})", render_path(p)),
        Effect::Writes(p) => format!("writes({})", render_path(p)),
        Effect::External(p) => format!("external({})", render_path(p)),
        Effect::Acquires(p) => format!("acquires({})", render_path(p)),
        Effect::Releases(p) => format!("releases({})", render_path(p)),
    }
}

pub(super) fn render_atomic(spec: &AtomicSpec) -> String {
    match spec {
        AtomicSpec::None => "none".to_owned(),
        AtomicSpec::DbTxn(p) => format!("db_txn({})", render_path(p)),
        AtomicSpec::Lock(p) => format!("lock({})", render_path(p)),
        AtomicSpec::SingleWriter(p) => format!("single_writer({})", render_path(p)),
    }
}

pub(super) fn render_variant_obls(arms: &[VariantOblArm]) -> String {
    arms.iter()
        .map(|a| format!("{} => [{}]", a.tag, render_paths(&a.obligations)))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn render_transition(tr: &TransitionRule) -> String {
    let mut s = tr
        .name
        .as_ref()
        .map_or_else(String::new, |n| format!("{n}: "));
    if tr.from.len() == 1 {
        s.push_str(&tr.from[0]);
    } else {
        let _ = write!(s, "[{}]", tr.from.join(", "));
    }
    match &tr.kind {
        TransitionKind::Env { branches, via } => {
            let bs = branches
                .iter()
                .map(render_env_branch)
                .collect::<Vec<_>>()
                .join(", ");
            let _ = write!(s, " ~> [{bs}] via env {}", render_ref(via));
        }
        TransitionKind::Normal {
            to,
            via_kind,
            via,
            guard,
            deltas,
            inhibited_under,
        } => {
            let target = match to {
                TransitionTarget::Tag(t) => t.as_str(),
                TransitionTarget::SelfState => "self",
            };
            let vk = match via_kind {
                ViaKind::Normal => "",
                ViaKind::Err => "err ",
                ViaKind::AutoEnv => "auto_env ",
            };
            let _ = write!(s, " -> {target} via {vk}{}", render_ref(via));
            if let Some(g) = guard {
                let _ = write!(s, " when {}", render_expr(g));
            }
            if !deltas.is_empty() {
                let ds = deltas
                    .iter()
                    .map(render_delta)
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = write!(s, " delta({ds})");
            }
            if !inhibited_under.is_empty() {
                let _ = write!(s, " inhibited_under [{}]", render_paths(inhibited_under));
            }
        }
    }
    s
}

pub(super) fn render_delta(d: &DeltaItem) -> String {
    format!("{}: {}{}", d.counter, d.sign, d.amount)
}

pub(super) fn render_env_branch(b: &EnvBranch) -> String {
    b.observable.map_or_else(
        || b.name.clone(),
        |flag| format!("{}(observable: {flag})", b.name),
    )
}

pub(super) fn render_lock_span(span: &LockSpan) -> String {
    format!(
        "{} from {} to {}",
        render_path(&span.lock),
        span.from_step,
        span.to_step
    )
}

pub(super) fn render_call_arg(arg: &CallArg) -> String {
    arg.name.as_ref().map_or_else(
        || render_expr(&arg.value),
        |n| format!("{n}: {}", render_expr(&arg.value)),
    )
}

pub(super) fn render_step_target(target: &StepTarget) -> String {
    match target {
        StepTarget::Simple(s) => render_simple_target(s),
        StepTarget::Conditional { arms, else_target } => {
            let mut parts: Vec<String> = arms
                .iter()
                .map(|(cond, tgt)| {
                    format!(
                        "when {} => {}",
                        render_expr(cond),
                        render_simple_target(tgt)
                    )
                })
                .collect();
            parts.push(format!("else => {}", render_simple_target(else_target)));
            parts.join(" | ")
        }
    }
}

pub(super) fn render_simple_target(target: &SimpleTarget) -> String {
    match target {
        SimpleTarget::Step(name) => name.clone(),
        SimpleTarget::Ok(None) => "ok()".to_owned(),
        SimpleTarget::Ok(Some(e)) => format!("ok({})", render_expr(e)),
        SimpleTarget::Err(tag) => format!("err({tag})"),
        SimpleTarget::Env(tag) => format!("env({tag})"),
    }
}

pub(super) fn render_step_outcome(clause: &StepOutcomeClause) -> String {
    match clause {
        StepOutcomeClause::PropagateFail(tags) => format!("?fail[{}]", tags.join(", ")),
        StepOutcomeClause::PropagateEnv(tags) => format!("?env[{}]", tags.join(", ")),
        StepOutcomeClause::OnFail(arms) => format!("on_fail {{ {} }}", render_outcome_arms(arms)),
        StepOutcomeClause::OnEnv(arms) => format!("on_env {{ {} }}", render_outcome_arms(arms)),
    }
}

pub(super) fn render_outcome_arms(arms: &[OutcomeArm]) -> String {
    arms.iter()
        .map(|a| format!("{} => {}", a.tag, render_simple_target(&a.target)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Renders a declaration attribute (`@name` or `@name(...)`).
#[must_use]
pub fn render_attr(attr: &Attr) -> String {
    let base = format!("@{}", attr.path.join("::"));
    attr.args.as_ref().map_or_else(
        || base.clone(),
        |args| format!("{base}({})", render_attr_items(args)),
    )
}

pub(super) fn render_pattern_call(pat: &PatternCall) -> String {
    format!(
        "{}({})",
        render_path(&pat.path),
        render_attr_items(&pat.args)
    )
}

pub fn render_attr_items(items: &[AttrItem]) -> String {
    items
        .iter()
        .map(render_attr_item)
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn render_attr_item(item: &AttrItem) -> String {
    match item {
        AttrItem::Positional(val) => render_attr_val(val),
        AttrItem::Named { key, value } => {
            let k = match key {
                AttrKey::Word(w) => w.clone(),
                AttrKey::Outcome(fp, tag) => format!("{}#{tag}", render_field_path(fp)),
            };
            format!("{k}: {}", render_attr_val(value))
        }
    }
}

pub(super) fn render_attr_val(val: &AttrVal) -> String {
    match val {
        AttrVal::List { items, suffix } => {
            let inner = items
                .iter()
                .map(render_attr_val)
                .collect::<Vec<_>>()
                .join(", ");
            let mut s = format!("[{inner}]");
            match suffix {
                None => {}
                Some(ListValSuffix::Arrow(TransitionTarget::Tag(t))) => {
                    let _ = write!(s, " -> {t}");
                }
                Some(ListValSuffix::Arrow(TransitionTarget::SelfState)) => {
                    s.push_str(" -> self");
                }
                Some(ListValSuffix::FatArrow(p)) => {
                    let _ = write!(s, " => {}", render_path(p));
                }
            }
            s
        }
        AttrVal::TagTransition { from, to } => {
            let t = match to {
                TransitionTarget::Tag(tag) => tag.as_str(),
                TransitionTarget::SelfState => "self",
            };
            format!("{from} -> {t}")
        }
        AttrVal::Wildcard(ws) => render_wildcard(ws),
        AttrVal::Record(fields) => {
            let inner = fields
                .iter()
                .map(|(k, v)| format!("{k}: {}", render_attr_val(v)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{ {inner} }}")
        }
        AttrVal::Range(r) => render_range(r),
        AttrVal::Expr(e) => render_expr(e),
    }
}

pub(super) fn render_wildcard(ws: &WildcardSet) -> String {
    let mut s = "*".to_owned();
    for (op, paths) in &ws.ops {
        let sym = match op {
            WildcardOp::Sub => '-',
            WildcardOp::Add => '+',
        };
        let _ = write!(s, " {sym} [{}]", render_paths(paths));
    }
    s
}

pub fn render_expr(expr: &Expr) -> String {
    match expr {
        Expr::Literal(lit) => render_literal(lit),
        Expr::Some(inner) => format!("Some({})", render_expr(inner)),
        Expr::Obligation { any_active, target } => {
            let f = if *any_active { "any_active" } else { "active" };
            format!("obligation.{f}({})", render_path(target))
        }
        Expr::Record(fields) => {
            let inner = fields
                .iter()
                .map(|(k, v)| format!("{k}: {}", render_expr(v)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{ {inner} }}")
        }
        Expr::Ref(r) => render_ref(r),
        Expr::Call { callee, args } => {
            format!("{}({})", render_ref(callee), render_attr_items(args))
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
            let list = items
                .iter()
                .map(render_literal)
                .collect::<Vec<_>>()
                .join(", ");
            format!("{} in [{list}]", render_expr(expr))
        }
        Expr::InRange { expr, range } => {
            format!("{} in {}", render_expr(expr), render_range(range))
        }
    }
}

pub(super) fn render_literal(lit: &Literal) -> String {
    match lit {
        Literal::Int(s) | Literal::Dec(s) | Literal::Str(s) | Literal::Tag(s) => s.clone(),
        Literal::Bool(true) => "true".to_owned(),
        Literal::Bool(false) => "false".to_owned(),
        Literal::None => "None".to_owned(),
    }
}

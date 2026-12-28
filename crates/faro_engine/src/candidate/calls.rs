//! Static call binding. No interval non-inclusion constitutes a counterexample.
use super::{
    destination::Context,
    identity::{DeclId, File, Kind, Mark, Top},
    library::Port,
    products::Product,
};
use crate::check::{
    e0_resolve::{collect::returns, flows_cfg::collect_flat_flow},
    e2_interval::{
        eval::literal_info,
        flows::bind_name,
        refine::{refine_input_params_all, refine_result_from_exprs},
    },
};
use faro_syntax::syntax::{
    ast::{
        AttrItem, AttrKey, AttrVal, BinaryOp, Expr, FieldPath, Literal, Param, TopEntryKind,
        TypeExpr, UnaryOp,
    },
    ast_flow::StepDecl,
    authored::{NodeId, Role},
};
use std::collections::{BTreeMap, BTreeSet};

/// A call retains every actual in encounter order and the selected parameter.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Call {
    pub step: DeclId,
    pub target: DeclId,
    pub site: Mark,
    pub actuals: Vec<(usize, Mark)>,
}

struct Interface<'a> {
    params: &'a [Param],
    result: Option<&'a TypeExpr>,
    payload: Option<&'a DeclId>,
}
struct Signatures<'a> {
    ports: &'a BTreeMap<DeclId, Port>,
    products: &'a BTreeMap<DeclId, Product>,
}
impl Signatures<'_> {
    fn get(&self, id: &DeclId) -> Option<Interface<'_>> {
        if let Some(port) = self.ports.get(id) {
            return Some(Interface {
                params: &port.params,
                result: port.result.as_ref(),
                payload: None,
            });
        }
        let product = self.products.get(&id.parent()?)?;
        let port = product.ports.get(id)?;
        Some(Interface {
            params: &port.signature.params,
            result: returns(&port.signature)?.ok.as_ref().map(|o| &o.ty),
            payload: port.payload.as_ref(),
        })
    }
}

#[cfg(feature = "m9-stage")]
pub(super) mod bounds;
#[cfg(test)]
pub(super) mod domains;
pub(super) mod static_checks;
mod types;
use types::{Family, MISMATCH, MISSING, Type, compatible, declared};

fn parameter(ctx: &Context<'_>, owner: &DeclId, p: &Param, payload: Option<&DeclId>) -> Type {
    let Some(ty) = p.ty.as_ref() else {
        return Type::new(Family::Untyped);
    };
    let mark = ctx
        .declarations
        .ports
        .get(owner)
        .map(|d| d.file.mark(p.span))
        .or_else(|| ctx.mark(owner));
    mark.map_or_else(
        || Type::new(Family::Untyped),
        |m| declared(ctx, ty, &m, payload),
    )
}
/// Keep flow inputs separate from let bindings, including homonyms.
#[derive(Default)]
struct Environment {
    unavailable: bool,
    #[cfg(test)]
    operands: BTreeMap<(String, String), Vec<String>>,
    inputs: BTreeMap<String, Type>,
    locals: BTreeMap<String, Type>,
}

const UNRESOLVED: &str = "E_UNRESOLVED_SYMBOL";
type Evaluation = Result<Type, &'static str>;

fn project(ctx: &Context<'_>, env: &Environment, path: &FieldPath, at: &Mark) -> Evaluation {
    let [base] = path.path.segments.as_slice() else {
        return linked(ctx, at);
    };
    #[cfg(test)]
    if !env.locals.contains_key(base)
        && let [field] = path.fields.as_slice()
        && let Some(domain) = env.operands.get(&(base.clone(), field.clone()))
    {
        return Ok(Type::new(Family::Tags(domain.clone())));
    }
    let (mut current, fields) = if base == "input" {
        if env.unavailable {
            return Ok(Type::new(Family::Poison));
        }
        let Some((name, fields)) = path.fields.split_first() else {
            return Ok(Type::new(Family::Fields(std::rc::Rc::new(
                env.inputs.clone(),
            ))));
        };
        (env.inputs.get(name).ok_or(MISSING)?.clone(), fields)
    } else if let Some(local) = env.locals.get(base) {
        (local.clone(), path.fields.as_slice())
    } else {
        return linked(ctx, at);
    };
    for name in fields {
        let owner = current.resolve(ctx);
        current = owner.field(ctx, name).ok_or(MISSING)?;
        current.optional |= owner.optional;
    }
    Ok(current.resolve(ctx))
}

fn linked(ctx: &Context<'_>, at: &Mark) -> Evaluation {
    let id = ctx.reference(at).ok_or(UNRESOLVED)?;
    match id.kind() {
        Kind::Counter => Ok(Type::new(Family::Int)),
        Kind::Field | Kind::Column => Ok(Type::new(Family::Reference(id.clone())).resolve(ctx)),
        Kind::Top(Top::Machine) => Ok(Type::new(Family::Tags(vec![]))),
        _ => Err(MISMATCH),
    }
}

/// Parser tape and expression traversal both visit paths in source order.
/// Never recover a called function by its display name in the caller.
struct Expressions<'a, 'b> {
    ctx: &'a Context<'b>,
    env: &'a Environment,
    paths: std::vec::IntoIter<Mark>,
    nested: &'a mut Vec<Mark>,
}

impl Expressions<'_, '_> {
    #[cfg(test)]
    fn check_tag(&self, mut term: &Expr, mut literal: &Expr) -> Result<(), &'static str> {
        while let Expr::Paren(inner) = term {
            term = inner;
        }
        while let Expr::Paren(inner) = literal {
            literal = inner;
        }
        if let Expr::FieldPath(p) = term
            && let ([base], [field]) = (p.path.segments.as_slice(), p.fields.as_slice())
            && !self.env.locals.contains_key(base)
            && let Some(tags) = self.env.operands.get(&(base.clone(), field.clone()))
            && let Expr::Literal(Literal::Tag(t)) = literal
            && !tags.contains(t)
        {
            return Err("E_UNKNOWN_OUTCOME_TAG");
        }
        Ok(())
    }

    fn eval(&mut self, e: &Expr) -> Evaluation {
        match e {
            Expr::Literal(l) => {
                let info = literal_info(l);
                let mut ty = Type::new(match l {
                    Literal::None => Family::None,
                    Literal::Int(_) => Family::Int,
                    Literal::Bool(_) => Family::Bool,
                    Literal::Tag(_) => Family::Tags(info.enum_tags.unwrap_or_default()),
                    Literal::Str(_) => Family::Text,
                    Literal::Dec(_) => Family::Decimal,
                });
                ty.optional = info.optional;
                Ok(ty)
            }
            Expr::Paren(inner) => self.eval(inner),
            Expr::Some(inner) => {
                let mut ty = self.eval(inner)?;
                ty.some = !ty.optional;
                ty.optional = true;
                Ok(ty)
            }
            Expr::FieldPath(p) => {
                project(self.ctx, self.env, p, &self.paths.next().ok_or(UNRESOLVED)?)
            }
            Expr::Record(items) => {
                let mut fields = BTreeMap::new();
                for (k, v) in items {
                    if fields.insert(k.clone(), self.eval(v)?).is_some() {
                        return Err("E_ARGUMENT_DUPLICATE");
                    }
                }
                Ok(Type::new(Family::Fields(std::rc::Rc::new(fields))))
            }
            Expr::Call { callee, args } => self.call(callee, args),
            Expr::Unary {
                op: UnaryOp::Neg,
                expr,
            } => {
                let ty = self.eval(expr)?;
                if !number(&ty) {
                    return Err(MISMATCH);
                }
                Ok(ty)
            }
            Expr::Unary { expr, .. } | Expr::InList { expr, .. } | Expr::InRange { expr, .. } => {
                let v = self.eval(expr)?;
                if matches!(v.family, Family::Poison) {
                    return Ok(v);
                }
                if matches!(e, Expr::Unary { .. }) && !boolean(&v)
                    || matches!(e, Expr::InRange { .. }) && !number(&v)
                {
                    return Err(MISMATCH);
                }
                if let Expr::InList { items, .. } = e {
                    for lit in items {
                        #[cfg(test)]
                        self.check_tag(expr, &Expr::Literal(lit.clone()))?;
                        let item = self.eval(&Expr::Literal(lit.clone()))?;
                        comparable(self.ctx, &item, &v, self.nested)?;
                    }
                }
                let mut ty = Type::new(Family::Bool);
                ty.optional = v.optional;
                Ok(ty)
            }
            Expr::Binary { left, op, right } => {
                #[cfg(test)]
                {
                    self.check_tag(left, right)?;
                    self.check_tag(right, left)?;
                }
                let x = self.eval(left)?;
                let y = self.eval(right)?;
                binary(self.ctx, *op, &x, &y, self.nested)
            }
            Expr::Obligation { .. } => Ok(Type::new(Family::Bool)),
        }
    }
    fn value(&mut self, value: &AttrVal) -> Evaluation {
        match value {
            AttrVal::Expr(e) => self.eval(e),
            AttrVal::Record(entries) => {
                let mut fields = BTreeMap::new();
                for (k, v) in entries {
                    if fields.insert(k.clone(), self.value(v)?).is_some() {
                        return Err("E_ARGUMENT_DUPLICATE");
                    }
                }
                Ok(Type::new(Family::Fields(std::rc::Rc::new(fields))))
            }
            _ => Err(MISMATCH),
        }
    }
    fn call(&mut self, callee: &FieldPath, args: &[AttrItem]) -> Evaluation {
        let at = self.paths.next().ok_or(UNRESOLVED)?;
        if let Some(Kind::Library(crate::expand::Hook::Property(_))) =
            self.ctx.reference(&at).map(DeclId::kind)
        {
            return Ok(Type::new(Family::Bool));
        }
        let mut values = vec![];
        for arg in args {
            let (label, value) = match arg {
                AttrItem::Positional(v) => (None, v),
                AttrItem::Named {
                    key: AttrKey::Word(name),
                    value,
                } => (Some(name), value),
                AttrItem::Named { .. } => return Err("E_ARGUMENT_UNKNOWN"),
            };
            values.push((label, self.value(value)?));
        }
        let ctx = self.ctx;
        if let Some(target) = ctx.reference(&at) {
            let d = ctx.declarations.entries.get(target).ok_or(MISMATCH)?;
            let TopEntryKind::ExternFn(f) = &d.body.kind else {
                return Err(MISMATCH);
            };
            let mut cursor = 0;
            let mut supplied = BTreeSet::new();
            let mut checked = BTreeSet::new();
            let slots = f
                .params
                .iter()
                .map(|p| (&p.name, p))
                .collect::<BTreeMap<_, _>>();
            for (name, actual) in values {
                let key = bind_name(name, &mut supplied, &mut cursor, |i| {
                    f.params.get(i).map(|p| &p.name)
                })
                .ok_or("E_ARGUMENT_UNKNOWN")?;
                let param = slots.get(&key).ok_or("E_ARGUMENT_UNKNOWN")?;
                if !checked.insert(key) {
                    return Err("E_ARGUMENT_DUPLICATE");
                }
                if let Some(ty) = &param.ty {
                    nested_check(
                        ctx,
                        self.nested,
                        &actual,
                        &declared(ctx, ty, &d.file.mark(param.span), None),
                    )?;
                }
            }
            for p in &f.params {
                if !checked.contains(&p.name)
                    && p.ty.as_ref().is_none_or(|ty| {
                        !declared(ctx, ty, &d.file.mark(p.span), None)
                            .resolve(ctx)
                            .optional
                    })
                {
                    return Err(MISSING);
                }
            }
            let at = d.file.node(d.file.child(d.node, Role::Type));
            return Ok(declared(ctx, &f.ret, &at, None).resolve(ctx));
        }
        Self::intrinsic(ctx, callee, &values, self.nested)
    }
    fn intrinsic(
        ctx: &Context<'_>,
        callee: &FieldPath,
        values: &[(Option<&String>, Type)],
        evidence: &mut Vec<Mark>,
    ) -> Evaluation {
        let [name] = callee.path.segments.as_slice() else {
            return Err(UNRESOLVED);
        };
        if !callee.fields.is_empty() || !super::headers::intrinsic(name) {
            return Err(UNRESOLVED);
        }
        match (name.as_str(), values) {
            ("is_some" | "is_none", [_]) => Ok(Type::new(Family::Bool)),
            ("unwrap_or", [(_, x), (_, y)]) => {
                if matches!(x.family, Family::None) {
                    return Ok(y.clone());
                }
                let mut result = x.clone();
                result.optional = y.optional;
                nested_check(ctx, evidence, y, &result)?;
                Ok(result)
            }
            ("len", [(_, t)])
                if matches!(
                    t.family,
                    Family::Text
                        | Family::Bytes
                        | Family::List(_)
                        | Family::Map(..)
                        | Family::Untyped
                        | Family::Poison
                ) =>
            {
                Ok(integer(t.optional))
            }
            ("len_codepoints" | "len_bytes", [(_, t)])
                if matches!(t.family, Family::Text | Family::Untyped | Family::Poison) =>
            {
                Ok(integer(t.optional))
            }
            ("abs", [(_, t)]) if number(t) => Ok(t.clone()),
            ("min" | "max", [(_, x), (_, y)]) => binary(ctx, BinaryOp::Add, x, y, evidence),
            ("div_floor" | "div_trunc" | "mod_euclid", [(_, x), (_, y)])
                if [x, y].iter().all(|t| {
                    matches!(t.family, Family::Int | Family::Untyped | Family::Poison)
                }) =>
            {
                Ok(integer(x.optional || y.optional))
            }
            _ => Err(MISMATCH),
        }
    }
}

const fn number(ty: &Type) -> bool {
    matches!(
        ty.family,
        Family::Int | Family::Decimal | Family::Untyped | Family::Poison
    )
}
const fn boolean(ty: &Type) -> bool {
    matches!(ty.family, Family::Bool | Family::Untyped | Family::Poison)
}
const fn integer(optional: bool) -> Type {
    let mut t = Type::new(Family::Int);
    t.optional = optional;
    t
}

// Record the failing pair before the enclosing expression erases its types.
fn nested_check(
    ctx: &Context<'_>,
    evidence: &mut Vec<Mark>,
    actual: &Type,
    expected: &Type,
) -> Result<(), &'static str> {
    types::check_with_owners(ctx, actual, expected, |a, e, left, right| {
        evidence.extend(a.mark.clone());
        evidence.extend(e.mark.clone());
        evidence.extend(ctx.mark(left));
        evidence.extend(ctx.mark(right));
    })
}

fn comparable(
    ctx: &Context<'_>,
    left: &Type,
    right: &Type,
    evidence: &mut Vec<Mark>,
) -> Result<(), &'static str> {
    if matches!(left.family, Family::None)
        || matches!(right.family, Family::None)
        || matches!(
            (&left.family, &right.family),
            (Family::Tags(_), Family::Tags(_))
        )
    {
        return Ok(());
    }
    let mut expected = right.clone();
    expected.optional = true;
    nested_check(ctx, evidence, left, &expected)
}
fn binary(
    ctx: &Context<'_>,
    op: BinaryOp,
    left: &Type,
    right: &Type,
    evidence: &mut Vec<Mark>,
) -> Evaluation {
    if matches!(left.family, Family::Poison) || matches!(right.family, Family::Poison) {
        return Ok(Type::new(Family::Poison));
    }
    let kind = match op {
        BinaryOp::Add | BinaryOp::Mul | BinaryOp::Sub if number(left) && number(right) => {
            if matches!(left.family, Family::Decimal) || matches!(right.family, Family::Decimal) {
                Family::Decimal
            } else {
                Family::Int
            }
        }
        BinaryOp::And | BinaryOp::Or | BinaryOp::Implies if boolean(left) && boolean(right) => {
            Family::Bool
        }
        BinaryOp::Eq | BinaryOp::Ne => {
            comparable(ctx, left, right, evidence)?;
            Family::Bool
        }
        BinaryOp::Ge | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt
            if number(left) && number(right)
                || matches!(
                    (&left.family, &right.family),
                    (Family::Instant, Family::Instant)
                ) =>
        {
            Family::Bool
        }
        _ => return Err(MISMATCH),
    };
    let mut t = Type::new(kind);
    t.optional = !matches!(op, BinaryOp::Eq | BinaryOp::Ne) && (left.optional || right.optional);
    Ok(t)
}

fn parameters(ctx: &Context<'_>, id: &DeclId, sig: &Interface<'_>) -> Vec<Type> {
    let mut params = sig
        .params
        .iter()
        .map(|p| parameter(ctx, id, p, sig.payload).resolve(ctx))
        .collect::<Vec<_>>();
    if let Some(req) = ctx
        .declarations
        .ports
        .get(id)
        .and_then(|p| p.body.body.as_ref()?.requires.as_ref())
    {
        let mut facts = sig
            .params
            .iter()
            .zip(&params)
            .map(|(p, t)| (p.name.clone(), t.facts()))
            .collect();
        refine_input_params_all(&[req], &mut facts);
        for (p, t) in sig.params.iter().zip(&mut params) {
            if let Some(n) = facts.remove(&p.name) {
                t.optional = n.optional;
                t.narrowed = Some(std::rc::Rc::new(n));
            }
        }
    }
    params
}

// Keep checker-private families inside this module. The observer only sees
// the already resolved, nonoptional opaque identity and its actual key.
#[cfg(test)]
fn transfer_operand(ctx: &Context<'_>, ty: &Type) -> domains::Domain {
    use domains::Domain;
    let Family::Nominal(id) = &ty.family else {
        panic!("non-nominal transfer operand")
    };
    assert!(!ty.optional);
    let entry = &ctx.declarations.entries[id];
    let TopEntryKind::Type(def) = &entry.body.kind else {
        panic!("missing nominal declaration")
    };
    assert!(matches!(def.rhs, faro_syntax::syntax::ast::TypeRhs::Opaque));
    let scalar = Domain::Opaque(Some(id.clone()));
    if let Some(key) = &ty.key {
        assert_eq!(key.kind(), Kind::Schema);
        assert!(ctx.index.source.table.declarations.contains_key(key));
        Domain::Distinct(key.clone(), Box::new(scalar))
    } else {
        scalar
    }
}

#[cfg(test)]
fn observed_comparison(
    ctx: &Context<'_>,
    at: &Mark,
    result: bool,
    actual: &Type,
    expected: &Type,
    checked: Result<(), &'static str>,
) {
    super::binding::k2::tests::cases::comparison(at, result, checked, || {
        (
            transfer_operand(ctx, actual),
            transfer_operand(ctx, expected),
        )
    });
}

fn argument(
    ctx: &mut Context<'_>,
    env: &Environment,
    file: &File<'_>,
    node: NodeId,
    value: &Expr,
    expected: &Type,
    sites: [Mark; 2],
) {
    let at = file.node(file.child(node, Role::Expression));
    let paths = file
        .doc
        .source
        .nodes
        .iter()
        .enumerate()
        .skip(node.0 + 1)
        .take_while(|(_, n)| n.span.start < at.location.span.end)
        .filter(|(_, n)| n.role == Role::FieldPath)
        .map(|(i, _)| file.node(NodeId(i)))
        .collect::<Vec<_>>()
        .into_iter();
    let mut owners = Vec::new();
    let actual = Expressions {
        ctx,
        env,
        paths,
        nested: &mut owners,
    }
    .eval(value);
    let code = match &actual {
        Ok(ty) => {
            let checked = types::check_with_owners(ctx, ty, expected, |_, _, left, right| {
                owners.extend(ctx.mark(left));
                owners.extend(ctx.mark(right));
            });
            #[cfg(test)]
            observed_comparison(ctx, &at, false, ty, expected, checked);
            checked.err()
        }
        Err(code) => Some(*code),
    };
    if let Some(code) = code {
        let related = actual
            .ok()
            .and_then(|a| a.mark)
            .into_iter()
            .chain(expected.mark.clone())
            .chain(sites)
            .chain(owners);
        ctx.error(&at, code, related);
    }
}

/// Bind all actuals after the generated interfaces have been finalized.
pub fn bind(
    ctx: &mut Context<'_>,
    products: &BTreeMap<DeclId, Product>,
    ports: &BTreeMap<DeclId, Port>,
) -> Vec<Call> {
    let signatures = Signatures { ports, products };
    let mut calls = vec![];
    let owners = ctx.declarations.entries.keys().copied().collect::<Vec<_>>();
    for id in owners {
        let Some(d) = ctx.declarations.entries.get(id) else {
            continue;
        };
        let TopEntryKind::Flow(flow) = &d.body.kind else {
            continue;
        };
        let file = d.file;
        let mut env = Environment::default();
        if let Some(entry) = ctx.declarations.entry(ctx, id) {
            if let Some(sig) = signatures.get(entry) {
                for (p, t) in sig.params.iter().zip(parameters(ctx, entry, &sig)) {
                    env.inputs.insert(p.name.clone(), t);
                }
            } else {
                env.unavailable = true;
            }
        }
        let nodes = flow_nodes(file, d.node);
        for info in collect_flat_flow(flow).steps {
            let step = info.step;
            if let Some(&node) = nodes.get(&step.span.end)
                && let Some(call) = bind_step(ctx, &signatures, &mut env, file, node, step)
            {
                calls.push(call);
            }
        }
    }
    calls
}

fn bind_step(
    ctx: &mut Context<'_>,
    signatures: &Signatures<'_>,
    env: &mut Environment,
    file: &File<'_>,
    node: NodeId,
    step: &StepDecl,
) -> Option<Call> {
    let site = file.node(file.child(node, Role::FieldPath));
    let target = ctx.reference(&site)?;
    let owner = ctx.index.source.table.owner(file, node)?;
    let Some(sig) = signatures.get(target) else {
        if let Some(name) = &step.bind {
            env.locals.insert(name.clone(), Type::new(Family::Poison));
        }
        return None;
    };
    let params = parameters(ctx, target, &sig);
    let declaration = ctx.mark(target)?;
    let slots = sig
        .params
        .iter()
        .enumerate()
        .map(|(i, p)| (p.name.as_str(), (i, p)))
        .collect::<BTreeMap<_, _>>();
    let mut supplied = BTreeSet::new();
    let mut first = BTreeMap::<usize, Mark>::new();
    let mut actuals = vec![];
    let mut cursor = 0;
    let mut nodes = file.children(node, Role::StepArgument);
    let mut malformed = false;
    for arg in &step.args {
        let n = nodes.next()?;
        let m = if arg.name.is_some() {
            file.key(n)
        } else {
            file.node(n)
        };
        let name = bind_name(arg.name.as_ref(), &mut supplied, &mut cursor, |i| {
            sig.params.get(i).map(|p| &p.name)
        });
        let Some(&(i, param)) = name.as_deref().and_then(|k| slots.get(k)) else {
            ctx.error(
                &m,
                "E_ARGUMENT_UNKNOWN",
                [site.clone(), declaration.clone()],
            );
            ctx.describe(
                target,
                "parameter",
                arg.name.as_deref().unwrap_or("#positional"),
            );
            malformed = true;
            continue;
        };
        if let Some(earlier) = first.get(&i) {
            ctx.error(
                &m,
                "E_ARGUMENT_DUPLICATE",
                [earlier.clone(), site.clone(), declaration.clone()],
            );
            ctx.describe(target, "parameter", &param.name);
            malformed = true;
            continue;
        }
        first.insert(i, m);
        actuals.push((i, file.node(n)));
        let expected = params.get(i)?;
        let before = ctx.errors.len();
        argument(
            ctx,
            env,
            file,
            n,
            &arg.value,
            expected,
            [site.clone(), declaration.clone()],
        );
        if ctx.errors.len() != before {
            ctx.describe(target, "parameter", &param.name);
        }
    }
    if !malformed {
        missing(ctx, &sig, &params, target, &site, &declaration, &first);
    }
    if let Some(name) = step.bind.as_ref().filter(|s| *s != "_") {
        let result = returned(ctx, target, &sig, declaration);
        env.locals.insert(name.clone(), result);
    }
    Some(Call {
        step: owner.clone(),
        target: target.clone(),
        site,
        actuals,
    })
}

fn returned(ctx: &Context<'_>, target: &DeclId, sig: &Interface<'_>, declaration: Mark) -> Type {
    let at = ctx
        .declarations
        .ports
        .get(target)
        .and_then(|d| returns(d.body)?.ok.as_ref().map(|ok| d.file.mark(ok.span)))
        .unwrap_or(declaration);
    let result = sig.result.map_or_else(
        || Type::new(Family::Void),
        |ty| declared(ctx, ty, &at, sig.payload),
    );
    let mut result = result.resolve(ctx);
    if let Some(ensures) = ctx
        .declarations
        .ports
        .get(target)
        .and_then(|p| p.body.body.as_ref()?.ensures.as_ref())
    {
        let mut facts = result.facts();
        refine_result_from_exprs(&[ensures], &mut facts);
        result.optional = facts.optional;
        result.narrowed = Some(std::rc::Rc::new(facts));
    }
    result
}

fn missing(
    ctx: &mut Context<'_>,
    sig: &Interface<'_>,
    params: &[Type],
    target: &DeclId,
    site: &Mark,
    declaration: &Mark,
    first: &BTreeMap<usize, Mark>,
) {
    for (i, p) in sig.params.iter().enumerate() {
        if !first.contains_key(&i) && params.get(i).is_some_and(|t| !t.optional) {
            ctx.error(
                site,
                "E_UNMAPPED_INPUT",
                ctx.mark(&target.child(
                    Kind::Parameter,
                    &p.name,
                    super::identity::Origin::Authored,
                ))
                .into_iter()
                .chain([declaration.clone()]),
            );
            ctx.describe(target, "parameter", &p.name);
        }
    }
}

/// Resolved physical shape and nullability used by schema settings as well
/// as arguments. A single-column primary key additionally carries its owner.
pub fn column(ctx: &Context<'_>, id: &DeclId) -> (bool, bool) {
    let ty = Type::new(Family::Reference(id.clone())).resolve(ctx);
    (ty.optional, matches!(ty.family, Family::Int))
}

/// Table FKs compare physical shapes, independently of local key identity.
pub fn foreign_compatible(ctx: &Context<'_>, from: &DeclId, to: &DeclId) -> bool {
    let physical = |id: &DeclId| {
        let mut ty = Type::new(Family::Reference(id.clone())).resolve(ctx);
        ty.key = None;
        ty.optional = false;
        ty
    };
    compatible(ctx, &physical(from), &physical(to)).is_ok()
}

/// Index the original statements by parser production end byte.
pub(super) fn flow_nodes(file: &File<'_>, node: NodeId) -> BTreeMap<usize, NodeId> {
    file.doc
        .source
        .nodes
        .iter()
        .enumerate()
        .skip(node.0 + 1)
        .take_while(|(_, n)| n.span.start < file.span(node).end)
        .filter(|(_, n)| n.role == Role::FlowItem)
        .map(|(i, n)| (n.span.end, NodeId(i)))
        .collect::<BTreeMap<_, _>>()
}

#[cfg(test)]
use crate::ddl_facts::Shape;

/// Resolve physical shapes for the small staged SQL comparison domain.
/// Other types require separate rendering rules and are refused by this adapter.
#[cfg(test)]
pub(super) fn physical(ctx: &Context<'_>, id: &DeclId) -> (Shape, bool, Option<DeclId>) {
    use faro_syntax::syntax::ast::{TopEntryKind, TypeRhs};
    let ty = Type::new(Family::Reference(id.clone())).resolve(ctx);
    let name = match ty.family {
        Family::Uuid => Shape::Uuid,
        Family::Nominal(owner)
            if matches!(&ctx.declarations.entries[&owner].body.kind,
            TopEntryKind::Type(t) if matches!(t.rhs,TypeRhs::Opaque)) =>
        {
            Shape::Opaque(None)
        }
        Family::Int => Shape::Integer {
            lo: None,
            hi: None,
            overflow: false,
        },
        other => panic!("unregistered M10b column {id:?}: {other:?}"),
    };
    (name, ty.optional, ty.key)
}

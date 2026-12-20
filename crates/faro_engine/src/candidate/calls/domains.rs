//! Typed projection before resolving aliases erases units and nominal identity.
use super::{Context, DeclId, Family, Type, declared, parameter, returns};
use faro_syntax::syntax::ast::{BaseType, TextUnit, TopEntryKind, TypeExpr, TypeRhs};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Domain {
    Void,
    Bool,
    Int(i64, i64),
    Tags(Vec<String>),
    Opaque(Option<DeclId>),
    Text(usize, usize, bool),
    Bytes(usize, usize),
    Instant(String),
    Optional(Box<Self>),
    Distinct(DeclId, Box<Self>),
    Record(Vec<(String, Self)>),
}
type Fields = Vec<(String, Domain)>;
fn extent(n: Option<&str>, fallback: usize) -> Option<usize> {
    n.map_or(Some(fallback), |v| v.parse().ok())
}
struct Width {
    slots: usize,
    limit: usize,
}
impl Width {
    fn reserve(&mut self, n: usize) -> Option<()> {
        self.slots = self.slots.saturating_add(n);
        (self.slots <= self.limit).then_some(())
    }
}
fn shape(
    ctx: &Context<'_>,
    t: Type,
    written: Option<&TypeExpr>,
    left: &mut Width,
    depth: u8,
) -> Option<Domain> {
    let depth = depth.checked_sub(1)?;
    let t = t.resolve(ctx);
    let mut definition = t
        .mark
        .as_ref()
        .filter(|_| {
            matches!(
                t.family,
                Family::Fields(_) | Family::Instant | Family::Text | Family::Bytes
            )
        })
        .and_then(|at| {
            ctx.declarations
                .types
                .values()
                .find(|d| d.file.node(d.node) == *at)
        })
        .map(|d| d.body)
        .or(written);
    while let Some(TypeExpr {
        base: BaseType::Option(inner),
        ..
    }) = definition
    {
        definition = Some(inner);
    }
    let raw = match &t.family {
        Family::Void => Domain::Void,
        Family::Bool => Domain::Bool,
        Family::Uuid => Domain::Opaque(None),
        Family::Int => {
            let f = t.facts();
            if f.int_bound_overflow {
                return None;
            }
            let i = f.int_range?;
            Domain::Int(i.lo?.try_into().ok()?, i.hi?.try_into().ok()?)
        }
        Family::Tags(v) => Domain::Tags(v.clone()),
        Family::Nominal(id) => {
            let d = ctx.declarations.entries.get(id)?;
            let TopEntryKind::Type(def) = &d.body.kind else {
                return None;
            };
            match &def.rhs {
                TypeRhs::Opaque => Domain::Opaque(Some(id.clone())),
                TypeRhs::Distinct(inner) => Domain::Distinct(
                    id.clone(),
                    Box::new(shape(
                        ctx,
                        declared(ctx, inner, &d.file.node(d.node), None),
                        Some(inner),
                        left,
                        depth,
                    )?),
                ),
                TypeRhs::Alias(_) => return None,
            }
        }
        Family::Record(..) | Family::Fields(_) => {
            Domain::Record(record(ctx, &t, definition, left, depth)?)
        }
        Family::Text | Family::Bytes | Family::Instant => {
            let ty = definition?;
            match &ty.base {
                BaseType::Text { range, unit } => Domain::Text(
                    extent(range.lo.as_deref(), 0)?,
                    extent(range.hi.as_deref(), usize::MAX)?,
                    matches!(unit, TextUnit::Bytes),
                ),
                BaseType::Bytes(range) => Domain::Bytes(
                    extent(range.lo.as_deref(), 0)?,
                    extent(range.hi.as_deref(), usize::MAX)?,
                ),
                BaseType::Instant(u) => Domain::Instant(format!("{u:?}")),
                _ => return None,
            }
        }
        _ => return None,
    };
    if !matches!(&raw, Domain::Distinct(..))
        && !matches!(&raw,Domain::Record(fields) if !fields.is_empty())
    {
        left.reserve(1)?;
    }
    let raw = if let Some(id) = t.key {
        Domain::Distinct(id, Box::new(raw))
    } else {
        raw
    };
    Some(if t.optional {
        Domain::Optional(Box::new(raw))
    } else {
        raw
    })
}
pub(in crate::candidate) fn signature(ctx: &Context<'_>, id: &DeclId) -> Option<(Fields, Domain)> {
    let inputs = parameters(ctx, id)?;
    Some((inputs, output(ctx, id)?))
}
pub(in crate::candidate) fn parameters(ctx: &Context<'_>, id: &DeclId) -> Option<Fields> {
    measured_inputs(ctx, id, 4096)
        .ok()?
        .map(|(fields, _)| fields)
}
type Measured<T> = Result<Option<(T, usize)>, usize>;

/// Keep a rejected width distinct from a missing domain projection.
fn measure<T>(limit: usize, f: impl FnOnce(&mut Width) -> Option<T>) -> Measured<T> {
    let mut width = Width { slots: 0, limit };
    let projection = f(&mut width);
    if width.slots > limit {
        return Err(width.slots);
    }
    Ok(projection.map(|d| (d, width.slots)))
}
pub(in crate::candidate) fn measured_inputs(
    ctx: &Context<'_>,
    id: &DeclId,
    limit: usize,
) -> Measured<Fields> {
    measure(limit, |left| parameters_with(ctx, id, left))
}
/// Observe each projectable field independently of unsupported siblings.
pub(in crate::candidate) fn observe_parameters(
    ctx: &Context<'_>,
    id: &DeclId,
    mut observe: impl FnMut(&Domain),
) {
    let Some(d) = ctx.declarations.ports.get(id) else {
        return;
    };
    for p in &d.body.params {
        if let Ok(Some((domain, _))) = measure(4096, |left| {
            shape(ctx, parameter(ctx, id, p, None), p.ty.as_ref(), left, 48)
        }) {
            observe(&domain);
        }
    }
}
fn parameters_with(ctx: &Context<'_>, id: &DeclId, left: &mut Width) -> Option<Fields> {
    let d = ctx.declarations.ports.get(id)?;
    if d.body.params.len() > left.limit {
        left.reserve(d.body.params.len())?;
    }
    let mut inputs = vec![];
    for p in &d.body.params {
        inputs.push((
            p.name.clone(),
            shape(ctx, parameter(ctx, id, p, None), p.ty.as_ref(), left, 48)?,
        ));
    }
    Some(inputs)
}
pub(in crate::candidate) fn output(ctx: &Context<'_>, id: &DeclId) -> Option<Domain> {
    measured_output(ctx, id, 4096).ok()?.map(|(d, _)| d)
}
pub(in crate::candidate) fn measured_output(
    ctx: &Context<'_>,
    id: &DeclId,
    limit: usize,
) -> Measured<Domain> {
    measure(limit, |left| {
        let d = ctx.declarations.ports.get(id)?;
        returns(d.body)
            .and_then(|r| r.ok.as_ref())
            .map_or(Some(Domain::Void), |ok| {
                shape(
                    ctx,
                    declared(ctx, &ok.ty, &d.file.mark(ok.span), None),
                    Some(&ok.ty),
                    left,
                    48,
                )
            })
    })
}

fn record(
    ctx: &Context<'_>,
    t: &Type,
    definition: Option<&TypeExpr>,
    left: &mut Width,
    depth: u8,
) -> Option<Fields> {
    let mut fields = vec![];
    let mut names = t.names(ctx)?;
    if names.len() > left.limit - left.slots {
        left.reserve(names.len())?;
    }
    let inline = definition.and_then(|ty| {
        if let BaseType::Record { fields, .. } = &ty.base {
            Some(fields)
        } else {
            None
        }
    });
    if let Some(fields) = inline {
        names.sort_by_key(|name| fields.iter().position(|f| f.name == *name));
    } else if let Family::Record(id, _) = &t.family {
        names.sort_by_key(|name| {
            ctx.index
                .source
                .table
                .member(id, name)
                .and_then(|i| ctx.mark(i))
                .map(|m| m.location.span.start)
        });
    }
    for name in names {
        let ty = t.field(ctx, name)?;
        let spec = match &ty.family {
            Family::Reference(id) => ctx.declarations.types.get(id).map(|d| d.body),
            _ => inline
                .and_then(|fields| fields.iter().find(|f| f.name == name))
                .map(|f| &f.ty),
        };
        fields.push((name.to_owned(), shape(ctx, ty, spec, left, depth)?));
    }
    Some(fields)
}

use crate::candidate::destination::Lowered;

fn nominal(lowered: &Lowered, ty: &Type, domain: Domain) -> Domain {
    if let Family::Reference(id) = &ty.family
        && let Some(parent) = id.parent()
        && lowered
            .products
            .get(&parent)
            .is_some_and(|p| p.payload_id == *id)
    {
        Domain::Distinct(id.clone(), Box::new(domain))
    } else {
        domain
    }
}

/// Preserve a generated payload's member identity at both ends of a call.
/// Use the same parameter order, result and payload link as static binding.
pub(in crate::candidate) fn actor_inputs(
    ctx: &Context<'_>,
    lowered: &Lowered,
    id: &DeclId,
    limit: usize,
) -> Measured<Fields> {
    let signatures = super::Signatures {
        ports: &lowered.ports,
        products: &lowered.products,
    };
    measure(limit, |left| {
        let interface = signatures.get(id)?;
        if interface.params.len() > left.limit {
            left.reserve(interface.params.len())?;
        }
        let mut inputs = vec![];
        for p in interface.params {
            let ty = parameter(ctx, id, p, interface.payload);
            let d = shape(ctx, ty.clone(), p.ty.as_ref(), left, 48)?;
            inputs.push((p.name.clone(), nominal(lowered, &ty, d)));
        }
        Some(inputs)
    })
}

/// Project the original generated result without substituting the caller's payload.
pub(in crate::candidate) fn generated_result(
    ctx: &Context<'_>,
    lowered: &Lowered,
    id: &DeclId,
    limit: usize,
) -> Measured<Domain> {
    let signatures = super::Signatures {
        ports: &lowered.ports,
        products: &lowered.products,
    };
    measure(limit, |left| {
        let interface = signatures.get(id)?;
        let Some(result) = interface.result else {
            return Some(Domain::Void);
        };
        let ty = declared(ctx, result, &ctx.mark(id)?, interface.payload);
        let d = shape(ctx, ty.clone(), Some(result), left, 48)?;
        Some(nominal(lowered, &ty, d))
    })
}

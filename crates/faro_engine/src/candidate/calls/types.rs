//! Static shape comparison for step arguments. Keep declaration references
//! lazy so recursive types and shared aliases need no expanded type tree.
use super::{Context, DeclId, Kind, Mark, Top};
use crate::check::e2_interval::{TypeInfo, type_checks::nullability_leak};
use faro_syntax::syntax::ast::{BaseType, TopEntryKind, TypeExpr, TypeRhs};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

pub(super) const MISMATCH: &str = "E_TYPE_MISMATCH";
pub(super) const MISSING: &str = "E_UNMAPPED_INPUT";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Family {
    Bool,
    Int,
    Uuid,
    Text,
    Bytes,
    Instant,
    Decimal,
    Tags(Vec<String>),
    Nominal(DeclId),
    Identity(DeclId),
    Foreign(DeclId, String),
    Poison,
    Reference(DeclId),
    Record(DeclId, Option<BTreeSet<String>>),
    Fields(Rc<BTreeMap<String, Type>>),
    List(Rc<Type>),
    Map(Rc<Type>, Rc<Type>),
    Void,
    None,
    Untyped,
    Invalid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Type {
    pub family: Family,
    pub optional: bool,
    pub mark: Option<Mark>,
    pub key: Option<DeclId>,
    pub narrowed: Option<Rc<TypeInfo>>,
    pub some: bool,
    interval: Option<crate::check::interval::Interval>,
    overflow: bool,
    // Distinguish nested slots within the same declaration span.
    ordinal: usize,
}

/// Record fields can be followed by structural identity without a local
/// syntax mark. Inline slots need the ordinal within their defining type.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Position {
    Reference(DeclId),
    Written(std::sync::Arc<str>, usize, usize),
}

impl Type {
    pub const fn new(family: Family) -> Self {
        Self {
            family,
            optional: false,
            mark: None,
            key: None,
            narrowed: None,
            some: false,
            interval: None,
            overflow: false,
            ordinal: 0,
        }
    }
    fn position(&self) -> Option<(Position, bool, bool)> {
        // Refinements are finite trees. Consume them before memoizing the
        // recursive tail, so an earlier unrefined pair cannot mask a check.
        if self.narrowed.is_some() {
            return None;
        }
        let position = if let Family::Reference(id) = &self.family {
            Position::Reference(id.clone())
        } else {
            let location = &self.mark.as_ref()?.location;
            Position::Written(location.path.clone(), location.span.start, self.ordinal)
        };
        Some((position, self.optional, self.some))
    }
    /// Resolve only the outer type. Each named hop changes the authoring
    /// context to the declaration's own syntax, even for generated Payload.
    pub fn resolve(mut self, ctx: &Context<'_>) -> Self {
        let mut seen = BTreeSet::new();
        loop {
            let id = match &self.family {
                Family::Reference(id) => id,
                Family::Identity(schema) => {
                    if let Some(column) = ctx.declarations.primary.get(schema) {
                        column
                    } else {
                        self.family = Family::Nominal(schema.clone());
                        break;
                    }
                }
                Family::Foreign(schema, name) => {
                    let Some(column) = ctx.index.source.table.member(schema, name) else {
                        self.family = Family::Poison;
                        break;
                    };
                    column
                }
                _ => break,
            };
            if !seen.insert(id.clone()) {
                self.family = Family::Invalid;
                break;
            }
            if matches!(id.kind(), Kind::Top(Top::Struct) | Kind::Schema) {
                self.family = Family::Record(id.clone(), None);
                break;
            }
            if let Some(d) = ctx.declarations.entries.get(id)
                && matches!(&d.body.kind,TopEntryKind::Type(t) if !matches!(t.rhs,TypeRhs::Alias(_)))
            {
                self.family = Family::Nominal(id.clone());
                break;
            }
            let Some(d) = ctx.declarations.types.get(id) else {
                self.family = if id.parent().is_some_and(|p| p.kind() == Kind::Generator) {
                    Family::Void
                } else {
                    Family::Invalid
                };
                break;
            };
            let mut next = declared(ctx, d.body, &d.file.node(d.node), None);
            next.optional |= self.optional;
            next.narrowed = self.narrowed;
            next.some = self.some;
            next.key = id
                .parent()
                .filter(|owner| ctx.declarations.primary.get(owner) == Some(id))
                .or(self.key);
            self = next;
        }
        if self.narrowed.as_ref().is_some_and(|f| f.known_non_null) {
            self.optional = false;
        }
        self
    }

    /// Supply only type and nullability to the shared contract refiner.
    pub fn facts(&self) -> TypeInfo {
        TypeInfo {
            optional: self.optional,
            is_bool: matches!(self.family, Family::Bool),
            int_range: self.interval,
            int_bound_overflow: self.overflow,
            ..TypeInfo::default()
        }
    }

    /// Resolve a field on this concrete record, enforcing a Pick mask.
    pub fn field(&self, ctx: &Context<'_>, name: &str) -> Option<Self> {
        let mut ty = match &self.family {
            Family::Record(id, mask) if mask.as_ref().is_none_or(|names| names.contains(name)) => {
                let field = ctx.index.source.table.member(id, name)?;
                Some(Self::new(Family::Reference(field.clone())))
            }
            Family::Fields(fields) => fields.get(name).cloned(),
            Family::Untyped | Family::Poison => Some(self.clone()),
            _ => None,
        }?;
        if let Some(facts) = self.narrowed.as_ref().and_then(|n| n.fields.get(name)) {
            ty.narrowed = Some(Rc::new(facts.clone()));
        }
        Some(ty)
    }

    pub(super) fn names<'a>(&'a self, ctx: &'a Context<'_>) -> Option<Vec<&'a str>> {
        let keys = match &self.family {
            Family::Record(_, Some(names)) => names.iter().map(String::as_str).collect(),
            Family::Record(id, None) => ctx
                .index
                .source
                .table
                .names
                .get(id)
                .into_iter()
                .flat_map(|m| m.keys())
                .map(String::as_str)
                .collect(),
            Family::Fields(fields) => fields.keys().map(String::as_str).collect(),
            _ => return None,
        };
        Some(keys)
    }
}

/// Consume resolved type references in lexical order. This matters when
/// several collection slots or record fields have different nominal owners.
pub(super) fn declared(
    ctx: &Context<'_>,
    ty: &TypeExpr,
    at: &Mark,
    product: Option<&DeclId>,
) -> Type {
    let mut ids = product.into_iter().chain(ctx.within(at).filter(|d| {
        matches!(
            d.kind(),
            Kind::Top(Top::Struct | Top::Type) | Kind::Schema | Kind::Column | Kind::Field
        )
    }));
    shape(ty, at, &mut ids, &mut 0)
}

fn shape<'a>(
    ty: &TypeExpr,
    at: &Mark,
    ids: &mut impl Iterator<Item = &'a DeclId>,
    position: &mut usize,
) -> Type {
    let ordinal = *position;
    *position += 1;
    let family = match &ty.base {
        BaseType::Named(_) => ids
            .next()
            .cloned()
            .map_or(Family::Invalid, Family::Reference),
        BaseType::Id(_) => ids
            .next()
            .cloned()
            .map_or(Family::Invalid, Family::Identity),
        BaseType::Fk { column, .. } => ids
            .next()
            .cloned()
            .map_or(Family::Invalid, |id| Family::Foreign(id, column.clone())),
        BaseType::Row(_) => ids
            .next()
            .cloned()
            .map_or(Family::Invalid, |id| Family::Record(id, None)),
        BaseType::Pick { fields, .. } => ids.next().cloned().map_or(Family::Invalid, |id| {
            Family::Record(id, Some(fields.iter().cloned().collect()))
        }),
        BaseType::Option(inner) => {
            let mut t = shape(inner, at, ids, position);
            t.optional = true;
            return t;
        }
        BaseType::Bool => Family::Bool,
        BaseType::Int(_) => Family::Int,
        BaseType::Uuid => Family::Uuid,
        BaseType::Text { .. } => Family::Text,
        BaseType::Bytes(_) => Family::Bytes,
        BaseType::Instant(_) => Family::Instant,
        BaseType::Decimal { .. } => Family::Decimal,
        BaseType::Enum(tags) => Family::Tags(tags.clone()),
        BaseType::Record { fields, .. } => Family::Fields(Rc::new(
            fields
                .iter()
                .map(|f| (f.name.clone(), shape(&f.ty, at, ids, position)))
                .collect(),
        )),
        BaseType::List { elem, .. } => Family::List(Rc::new(shape(elem, at, ids, position))),
        BaseType::Map { key, value, .. } => Family::Map(
            Rc::new(shape(key, at, ids, position)),
            Rc::new(shape(value, at, ids, position)),
        ),
        BaseType::Void => Family::Void,
    };
    let (interval, overflow) = if let BaseType::Int(r) = &ty.base {
        crate::check::e2_interval::refine::parse_interval(r.as_ref())
    } else {
        (None, false)
    };
    Type {
        family,
        interval,
        overflow,
        optional: ty.optional,
        mark: Some(at.clone()),
        key: None,
        narrowed: None,
        some: false,
        ordinal,
    }
}

/// Match nested types without judging subset relations on numeric ranges.
/// Track pairs of named definitions before descending into their members.
pub(super) fn compatible(
    ctx: &Context<'_>,
    actual: &Type,
    expected: &Type,
) -> Result<(), &'static str> {
    check_with_owners(ctx, actual, expected, |_, _, _, _| {})
}

/// Preserve the two owners of the *failing* pair, including nested fields.
pub(super) fn check_with_owners(
    ctx: &Context<'_>,
    actual: &Type,
    expected: &Type,
    on_mismatch: impl FnOnce(&Type, &Type, &DeclId, &DeclId),
) -> Result<(), &'static str> {
    let mut work = vec![(actual.clone(), expected.clone())];
    let mut seen = BTreeSet::new();
    while let Some((a, e)) = work.pop() {
        // A recursive alias can be reached through different numbers of
        // collection slots on the two sides. Track exact positions even if
        // only one side of the current pair is a named reference.
        if (matches!(
            a.family,
            Family::Reference(_) | Family::Identity(_) | Family::Foreign(..)
        ) || matches!(
            e.family,
            Family::Reference(_) | Family::Identity(_) | Family::Foreign(..)
        )) && let Some(pair) = a.position().zip(e.position())
            && !seen.insert(pair)
        {
            continue;
        }
        let a = a.resolve(ctx);
        let e = e.resolve(ctx);
        if let (Some(left), Some(right)) = (&a.key, &e.key)
            && left != right
        {
            on_mismatch(&a, &e, left, right);
            return Err(MISMATCH);
        }
        match (&a.family, &e.family) {
            (Family::Poison, _) | (_, Family::Poison) => continue,
            (Family::Invalid, _) | (_, Family::Invalid) => return Err(MISMATCH),
            (Family::None | Family::Untyped, _) | (_, Family::Untyped) => {}
            (Family::Tags(values), Family::Tags(tags))
                if values.iter().all(|v| tags.contains(v)) => {}
            (Family::List(x), Family::List(y)) => {
                work.push((x.as_ref().clone(), y.as_ref().clone()));
            }
            (Family::Map(key, value), Family::Map(want_key, want_value)) => {
                work.push((value.as_ref().clone(), want_value.as_ref().clone()));
                work.push((key.as_ref().clone(), want_key.as_ref().clone()));
            }
            (Family::Record(left, _), Family::Record(right, _)) if left != right => {
                return Err(MISMATCH);
            }
            (Family::Record(..) | Family::Fields(_), Family::Record(..) | Family::Fields(_)) => {
                let same_record = matches!(
                    (&a.family, &e.family),
                    (Family::Record(left, first), Family::Record(right, second))
                        if left == right && first == second
                );
                let keys = if same_record {
                    // Equal declarations already agree on every unrefined
                    // field. Only inspect the paths required by the callee.
                    e.narrowed
                        .iter()
                        .flat_map(|n| n.fields.keys().map(String::as_str))
                        .collect()
                } else {
                    e.names(ctx).ok_or(MISMATCH)?
                };
                for key in keys {
                    let needed = e.field(ctx, key).ok_or(MISSING)?;
                    if let Some(given) = a.field(ctx, key) {
                        work.push((given, needed));
                    } else if !needed.resolve(ctx).optional {
                        return Err(MISSING);
                    }
                }
            }
            (l, r) if l == r => {}
            _ => return Err(MISMATCH),
        }
        if nullability_leak(
            (a.optional, a.some),
            e.optional || e.narrowed.as_ref().is_some_and(|n| n.known_non_null),
            e.optional,
        ) {
            return Err("E_NULLABILITY_LEAK");
        }
    }
    Ok(())
}

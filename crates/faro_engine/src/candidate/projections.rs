//! Typed projection follows the receiving declaration's record chain. A
//! contextual root never participates in ordinary namespace resolution.
use super::{
    destination::Context,
    identity::{DeclId, Kind, Mark, SiteId, Top},
    receivers::Declarations,
    signatures::{Contextual, input_key},
};
use faro_syntax::syntax::{
    ast::{BaseType, FieldPath, TypeExpr},
    authored::Role,
};
use std::collections::{BTreeMap, BTreeSet};

/// Exact receiver root, selected members and terminal static type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Projection {
    pub root: DeclId,
    pub fields: Vec<DeclId>,
    pub ty: TypeExpr,
    /// Type declarations traversed from the original owner, including aliases.
    pub aliases: Vec<DeclId>,
}

impl<'a> Declarations<'a> {
    /// Bind an ordered key to the port signature, detecting aliases before
    /// insertion. A malformed tuple fails once, at its first bad element.
    ///
    /// # Errors
    /// Returns shape or projection failure with the original element.
    pub fn keys<'b>(
        &self,
        id: &DeclId,
        values: impl IntoIterator<Item = Result<(&'b Mark, &'b FieldPath), (&'static str, Mark)>>,
        code: &'static str,
    ) -> Result<Vec<usize>, (&'static str, Mark)> {
        let slots = self
            .ports
            .get(id)
            .into_iter()
            .flat_map(|d| d.body.params.iter().enumerate())
            .map(|(i, p)| (p.name.as_str(), i))
            .collect::<BTreeMap<_, _>>();
        let mut seen = BTreeSet::new();
        let mut ordered = vec![];
        for value in values {
            let (m, p) = value?;
            input_key(p).ok_or_else(|| (code, m.clone()))?;
            let name = p
                .fields
                .first()
                .or_else(|| p.path.segments.first())
                .ok_or_else(|| (code, m.clone()))?;
            let slot = *slots
                .get(name.as_str())
                .ok_or_else(|| ("E_INVALID_PROJECTION", m.clone()))?;
            if !seen.insert(slot) {
                return Err((code, m.clone()));
            }
            ordered.push(slot);
        }
        Ok(ordered)
    }
    /// Resolve the flow entry through its settled header occurrence.
    pub fn entry(&self, ctx: &Context<'a>, id: &DeclId) -> Option<&'a DeclId> {
        let d = self.entries.get(id)?;
        let flow = d.file.child(d.node, Role::Flow);
        ctx.reference(&d.file.node(d.file.child(flow, Role::FieldPath)))
    }
    /// Sites explaining the expected type of a contextual operand.
    pub fn context_marks(&self, ctx: &Context<'a>, site: &SiteId, key: &str) -> Vec<Mark> {
        if !matches!(key, "per" | "dedup_key") {
            return vec![];
        }
        let owner = &site.owner;
        if let Some(payload) = ctx.index.source.table.member(owner, "Payload") {
            return self
                .types
                .get(payload)
                .map(|d| d.file.node(d.node))
                .into_iter()
                .chain(
                    ctx.index
                        .source
                        .table
                        .records
                        .get(payload)
                        .and_then(|r| ctx.mark(r)),
                )
                .collect();
        }
        self.entry(ctx, owner)
            .and_then(|p| ctx.mark(p))
            .into_iter()
            .collect()
    }
    /// Resolve a contextual path on one actual consumer.
    pub fn project(
        &self,
        ctx: &Context<'a>,
        site: &SiteId,
        context: Contextual,
        path: &FieldPath,
    ) -> Option<Projection> {
        let table = &ctx.index.source.table;
        let (root, fields) = match context {
            Contextual::Payload => (
                table.member(&site.owner, "Payload")?,
                path.fields.as_slice(),
            ),
            Contextual::Input => {
                let entry = self.entry(ctx, &site.owner)?;
                let (name, fields) = path.fields.split_first()?;
                if let Some(id) = table.member(entry, name) {
                    (id, fields)
                } else {
                    let owner = entry.parent()?;
                    if owner.kind() != Kind::Generator
                        || !matches!(
                            (entry.name(), name.as_str()),
                            ("publish", "msg") | ("verify_signature", "payload")
                        )
                    {
                        return None;
                    }
                    (table.member(&owner, "Payload")?, fields)
                }
            }
            Contextual::InputKey => return None,
        };
        let type_link = |id: &DeclId| {
            table
                .records
                .get(id)
                .or_else(|| self.column_types.get(id).copied())
        };
        let mut owner = root;
        let mut links = vec![];
        let mut aliases = vec![];
        let mut ty = self.type_of(ctx, owner)?;
        let mut optional = false;
        for name in fields {
            let mut visited = BTreeSet::new();
            optional |= nullable(ty);
            while let Some(next) = type_link(owner) {
                if !visited.insert(owner)
                    || table
                        .selections
                        .get(owner)
                        .is_some_and(|mask| !mask.contains(name))
                {
                    return None;
                }
                owner = next;
                aliases.push(owner.clone());
                if let Some(t) = self.types.get(owner) {
                    optional |= nullable(t.body);
                }
            }
            owner = table.member(owner, name)?;
            if !matches!(owner.kind(), Kind::Field | Kind::Column) {
                return None;
            }
            links.push(owner.clone());
            ty = self.type_of(ctx, owner)?;
        }
        let mut visited = BTreeSet::new();
        loop {
            optional |= nullable(ty);
            ty = crate::check::e0_resolve::visibility_helpers::underlying(ty);
            if !matches!(ty.base, BaseType::Named(_)) {
                break;
            }
            if !visited.insert(owner) {
                return None;
            }
            let next = type_link(owner).or_else(|| {
                let d = self.types.get(owner)?;
                ctx.within(&d.file.node(d.node)).next()
            })?;
            aliases.push(next.clone());
            let Some(d) = self.types.get(next) else {
                if matches!(next.kind(), Kind::Top(Top::Struct | Top::Type)) {
                    break;
                }
                return None;
            };
            owner = next;
            ty = d.body;
        }
        if matches!(ty.base, BaseType::Void) {
            return None;
        }
        let mut resolved = ty.clone();
        resolved.optional = optional;
        Some(Projection {
            root: root.clone(),
            fields: links,
            ty: resolved,
            aliases,
        })
    }
    fn type_of(&self, ctx: &Context<'a>, id: &DeclId) -> Option<&'a TypeExpr> {
        if let Some(d) = self.types.get(id) {
            return Some(d.body);
        }
        let mut here = id;
        let mut fields = vec![];
        let mut owner;
        loop {
            if here.kind() == Kind::Parameter {
                let p = self
                    .ports
                    .get(&here.parent()?)?
                    .body
                    .params
                    .iter()
                    .find(|p| p.name == here.name())?;
                return descend(p.ty.as_ref()?, &fields);
            }
            if here.kind() != Kind::Field {
                return None;
            }
            fields.push(here.name().to_owned());
            owner = here.parent()?;
            if let Some(d) = self.types.get(&owner) {
                return descend(d.body, &fields);
            }
            if owner.kind() == Kind::Top(Top::Struct) {
                return None;
            }
            here = ctx.index.source.table.declarations.get_key_value(&owner)?.0;
        }
    }
}

fn descend<'a>(mut ty: &'a TypeExpr, fields: &[String]) -> Option<&'a TypeExpr> {
    for name in fields.iter().rev() {
        let BaseType::Record { fields, .. } =
            &crate::check::e0_resolve::visibility_helpers::underlying(ty).base
        else {
            return None;
        };
        ty = &fields.iter().find(|f| f.name == *name)?.ty;
    }
    Some(ty)
}

const fn nullable(ty: &TypeExpr) -> bool {
    ty.optional || matches!(ty.base, BaseType::Option(_))
}

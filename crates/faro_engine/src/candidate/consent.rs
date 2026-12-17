//! Direct authorization requests. Association is checked only after all
//! effects exist. Activation belongs to the executing flow, never this pass.
use super::{
    destination::{Context, Data, Settings, Validation, Written},
    identity::{DeclId, File, Kind, Mark},
    signatures::Shape,
};
use faro_syntax::syntax::{
    ast::{AttrItem, AttrKey, AttrVal, Expr, FieldPath},
    authored::{NodeId, Role},
};
use std::collections::BTreeMap;

const INVALID: &str = "E_GATE_INVALID";
const MISMATCH: &str = "E_CONSENT_MISMATCH";

/// Explicit immutable request and the identities pinned at its declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Gate {
    pub choice: String,
    pub premises: Vec<DeclId>,
    pub keys: Vec<usize>,
    pub resources: Vec<FieldPath>,
    pub dlq: Option<DeclId>,
}

fn list(v: &AttrVal) -> Option<&[AttrVal]> {
    match v {
        AttrVal::List {
            items,
            fat_arrow: None,
        } => Some(items),
        _ => None,
    }
}

fn premises(
    ctx: &Context<'_>,
    file: &File<'_>,
    n: NodeId,
    v: &AttrVal,
    local: bool,
    code: &'static str,
) -> Result<Vec<Option<DeclId>>, (&'static str, Mark)> {
    let values = list(v).ok_or_else(|| (code, file.node(n)))?;
    if !local && values.is_empty() {
        return Err((code, file.node(n)));
    }
    let mut nodes = file.children(n, Role::Value);
    values
        .iter()
        .map(|value| {
            let mark = file.node(nodes.next().unwrap_or(n));
            match value {
                AttrVal::Spread(p)
                    if local && p.path.segments == ["local"] && p.fields.is_empty() =>
                {
                    Ok(None)
                }
                AttrVal::Expr(Expr::FieldPath(_)) => {
                    ctx.reference(&mark).cloned().map(Some).ok_or((code, mark))
                }
                _ => Err((code, mark)),
            }
        })
        .collect()
}

/// Validate a local premise list or explicit request.
///
/// # Errors
/// Returns the precise malformed slot or missing input reference.
pub fn direct(ctx: &Context<'_>, w: &Written<'_>) -> Validation {
    let c = &w.check;
    let file = c.file;
    let node = file.child(c.node, Role::Value);
    let at = w.at();
    if w.row.shape == Shape::Premises {
        let local = w.site.owner.kind() != Kind::Generator;
        let code = if local {
            "E_ATTR_TYPE"
        } else {
            "E_LIB_HIDDEN_ASSUMPTION"
        };
        let paths = premises(
            ctx,
            file,
            node,
            c.value.ok_or_else(|| (code, at.clone()))?,
            local,
            code,
        )?;
        return Ok((Data::Premises(paths), vec![at]));
    }
    request(ctx, w, node)
}
fn request(ctx: &Context<'_>, w: &Written<'_>, node: NodeId) -> Validation {
    let check = &w.check;
    let file = check.file;
    let at = w.at();
    let Some(AttrVal::Expr(Expr::Call { callee, args })) = check.value else {
        return Err((INVALID, at));
    };
    let [name] = callee.path.segments.as_slice() else {
        return Err((INVALID, at));
    };
    let (allowed, labels): (&[&str], &[&str]) = match check.key {
        "retry_effect" => (&["suppress"], &["keys", "resources", "relaxed_by"]),
        "external_failure" => (&["none"], &["resources", "relaxed_by"]),
        "dead_letter_failure" => (&["none"], &["dlq", "relaxed_by"]),
        _ => (w.row.gates, &["relaxed_by"]),
    };
    if !callee.fields.is_empty() || !allowed.contains(&name.as_str()) {
        return Err((INVALID, at));
    }
    let mut gate = Gate {
        choice: name.clone(),
        premises: vec![],
        keys: vec![],
        resources: vec![],
        dlq: None,
    };
    let mut marks = vec![at.clone()];
    let mut seen = BTreeMap::new();
    let call = file.child(file.child(node, Role::Expression), Role::Unary);
    let mut nodes = file.children(call, Role::Argument);
    for arg in args {
        let argument = nodes.next().ok_or_else(|| (INVALID, at.clone()))?;
        let AttrItem::Named {
            key: AttrKey::Word(key),
            value,
        } = arg
        else {
            return Err((INVALID, file.node(argument)));
        };
        if !labels.contains(&key.as_str()) || seen.insert(key, argument).is_some() {
            return Err((INVALID, file.key(argument)));
        }
        let operand = file.child(argument, Role::Value);
        let mark = file.node(operand);
        let bad = || (INVALID, mark.clone());
        marks.push(mark.clone());
        match key.as_str() {
            "relaxed_by" => {
                gate.premises = if matches!(value, AttrVal::Expr(Expr::FieldPath(_))) {
                    vec![ctx.reference(&mark).ok_or_else(bad)?.clone()]
                } else {
                    premises(ctx, file, operand, value, false, INVALID)?
                        .into_iter()
                        .flatten()
                        .collect()
                };
            }
            "dlq" if matches!(value, AttrVal::Expr(Expr::FieldPath(_))) => {
                gate.dlq = Some(ctx.reference(&mark).ok_or_else(bad)?.clone());
            }
            "keys" | "resources" => {
                let items = list(value).filter(|v| !v.is_empty()).ok_or_else(bad)?;
                let mut children = file.children(operand, Role::Value);
                let mut paths = vec![];
                for item in items {
                    let m = file.node(children.next().unwrap_or(operand));
                    let AttrVal::Expr(Expr::FieldPath(p)) = item else {
                        return Err((INVALID, m));
                    };
                    marks.push(m.clone());
                    paths.push((m, p));
                }
                if key == "keys" {
                    gate.keys = ctx.declarations.keys(
                        &w.site.owner,
                        paths.iter().map(|(m, p)| Ok((m, *p))),
                        INVALID,
                    )?;
                } else {
                    let mut unique = std::collections::BTreeSet::new();
                    for (m, p) in paths {
                        if !unique.insert((&p.path.segments, &p.fields)) {
                            return Err((INVALID, m));
                        }
                        gate.resources.push(p.clone());
                    }
                }
            }
            _ => return Err(bad()),
        }
    }
    if seen.len() != labels.len() {
        return Err((INVALID, at));
    }
    Ok((Data::Gate(gate), marks))
}

fn same_resources(labels: &[FieldPath], gate: &Gate) -> bool {
    let distinct = |paths: &[FieldPath]| {
        paths
            .iter()
            .map(|p| (p.path.segments.clone(), p.fields.clone()))
            .collect::<std::collections::BTreeSet<_>>()
    };
    distinct(labels) == distinct(&gate.resources)
}

/// Compare final operation identities without consuming or granting rights.
pub fn validate(
    ctx: &mut Context<'_>,
    owner: &DeclId,
    fields: &Settings,
    env: Option<usize>,
    env_valid: bool,
) {
    let external = match fields.get("external") {
        Some(Data::Labels(labels)) if !labels.is_empty() => Some(labels),
        _ => None,
    };
    let positives = match fields.get("relaxed_by") {
        Some(Data::Premises(paths)) => paths.as_slice(),
        _ => &[],
    };
    for key in ["retry_effect", "external_failure", "dead_letter_failure"] {
        let Some(input) = fields.field(key) else {
            continue;
        };
        let Data::Gate(gate) = &input.data else {
            continue;
        };
        let Some(at) = input.operands.first() else {
            continue;
        };
        if !env_valid && key == "external_failure"
            || ctx.invalid(owner, "relaxed_by")
            || external.is_none() && ctx.invalid(owner, "external")
            || key == "retry_effect" && ctx.invalid(owner, "idempotent_by")
            || key == "dead_letter_failure" && ctx.invalid(owner, "dlq")
        {
            continue;
        }
        let associated = gate
            .premises
            .iter()
            .all(|p| positives.iter().flatten().any(|q| q == p));
        let code = match key {
            "dead_letter_failure" if !matches!(fields.get("dlq"),Some(Data::Resources(r)) if r.first()==gate.dlq.as_ref()) => {
                Some(MISMATCH)
            }
            "dead_letter_failure" => None,
            _ if external.is_none() || key == "external_failure" && env.is_some_and(|n| n > 0) => {
                Some(INVALID)
            }
            _ if !external.is_some_and(|labels| same_resources(labels, gate)) => Some(MISMATCH),
            "retry_effect" if !matches!(fields.get("idempotent_by"),Some(Data::Inputs(keys)) if *keys==gate.keys) => {
                Some(MISMATCH)
            }
            _ => None,
        };
        if let Some(code) = code.or_else(|| (!associated).then_some(MISMATCH)) {
            let suppliers = ["relaxed_by", "external", "idempotent_by", "dlq"]
                .into_iter()
                .filter_map(|k| fields.field(k));
            let related = input
                .operands
                .iter()
                .skip(1)
                .chain(suppliers.clone().flat_map(|i| &i.operands))
                .cloned();
            ctx.reject(&input.source, at, code, related);
            for supplier in suppliers {
                ctx.supplier(supplier);
            }
        }
    }
    if env_valid
        && external.is_some()
        && (env.is_none()
            || env == Some(0)
                && !ctx.invalid(owner, "external_failure")
                && fields.get("external_failure").is_none())
        && let Some(at) = ctx.mark(owner)
        && let Some(input) = fields.field("external")
    {
        ctx.error(
            &at,
            "E_EXTERNAL_WITHOUT_ENV",
            input.operands.iter().cloned(),
        );
        ctx.describe(owner, "port", "external");
        ctx.supplier(input);
    }
}

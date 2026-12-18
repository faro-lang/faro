//! Standard decorators and leases consume checked operands in their own
//! declaration scope. Generated effects participate in the same conflict
//! and authorization checks as written contributions.
use super::{
    consent,
    destination::{Context, Data, Input, Settings, Source},
    identity::{DeclId, File, Kind, Mark, Top},
    receivers::{self, Inputs},
    signatures::{FIELDS, Purpose},
};
use crate::{
    M9_PAIR,
    check::e0_resolve::{collect::returns, ports::writer_allowed},
    expand::{
        Hook,
        patterns::{attr_val_as_field_path, attr_val_as_tag, attr_val_simple_word},
        port_attrs::{LeaseOperations, lease_transitions},
    },
};
use faro_syntax::syntax::{
    ast::{
        AttrItem, AttrKey, AttrVal, Expr, FieldPath, MachineMember, MachineTail, OutcomeSpec,
        Param, TypeExpr,
    },
    authored::{NodeId, Role},
};
use std::collections::BTreeMap;

const BAD: &str = "E_LIBRARY_SIGNATURE";

/// A specific standard rule invocation and the operand which produced a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Origin {
    pub owner: DeclId,
    pub rule: Hook,
    pub version: &'static str,
    pub invocation: Mark,
    pub operand: Mark,
}

/// Final port declaration without rewriting its source AST.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Port {
    pub fields: Settings,
    pub params: Vec<Param>,
    pub result: Option<TypeExpr>,
    pub logic: Option<Vec<OutcomeSpec>>,
    pub env: Option<Vec<OutcomeSpec>>,
    pub outcomes: Vec<(String, Origin)>,
    pub transforms: Vec<(Vec<DeclId>, DeclId, Origin)>,
}

/// Actual operations linked to the generating machine.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Lease {
    pub origin: Origin,
    pub initial: String,
    pub operations: Vec<(DeclId, Mark)>,
    pub transitions: Vec<MachineMember>,
    pub inhibition: Option<Source>,
}

type Arguments<'a> = BTreeMap<&'a str, (&'a AttrVal, Mark)>;

fn retired(rule: &str, key: &str) -> bool {
    match rule {
        "idempotent_external" => matches!(
            key,
            "env_from" | "idem_key" | "idempotent_by" | "relaxed_by"
        ),
        "reconcile_outbox" => key == "relaxed_by",
        "two_phase_lease" => matches!(key, "per" | "stored_in" | "absent" | "unless_relaxed_by"),
        _ => false,
    }
}

fn arguments<'a>(
    ctx: &mut Context<'_>,
    file: &File<'_>,
    node: NodeId,
    rule: &str,
    args: &'a [AttrItem],
) -> Option<Arguments<'a>> {
    let at = file.node(node);
    let mut operands = BTreeMap::new();
    let mut nodes = file.children(node, Role::Argument);
    let before = ctx.errors.len();
    let rows = || {
        FIELDS
            .iter()
            .filter(|row| row.receiver == rule && row.purpose == Purpose::Invocation)
    };
    for (i, arg) in args.iter().enumerate() {
        let n = nodes.next().unwrap_or(node);
        let (key, value) = match arg {
            AttrItem::Positional(v) if i == 0 => ("#1", v),
            AttrItem::Named {
                key: AttrKey::Word(k),
                value,
            } => (k.as_str(), value),
            _ => {
                ctx.error(&file.node(n), BAD, [at.clone()]);
                continue;
            }
        };
        if retired(rule, key) {
            ctx.error(&file.key(n), "E_RETIRED_FIELD", [at.clone()]);
            continue;
        }
        if !rows().any(|r| r.key == key) || operands.contains_key(key) {
            ctx.error(&file.key(n), BAD, [at.clone()]);
            continue;
        }
        operands.insert(key, (value, file.node(file.child(n, Role::Value))));
    }
    if before != ctx.errors.len() {
        return None;
    }
    if rows().any(|r| r.default == "required" && !operands.contains_key(r.key)) {
        ctx.error(&at, BAD, []);
        return None;
    }
    Some(operands)
}

/// Finalize every authored port, including those without a prefix.
pub fn ports(ctx: &mut Context<'_>, inputs: &Inputs<'_>) -> BTreeMap<DeclId, Port> {
    misplaced_decorators(ctx);
    let mut ports = BTreeMap::new();
    let owners = ctx.declarations.ports.keys().copied().collect::<Vec<_>>();
    for id in owners {
        let Some(d) = ctx.declarations.ports.get(id) else {
            continue;
        };
        let (file, node, body) = (d.file, d.node, d.body);
        let ret = returns(body);
        let mut port = Port {
            fields: inputs.get(id).clone(),
            params: body.params.clone(),
            result: ret.and_then(|r| r.ok.as_ref().map(|o| o.ty.clone())),
            logic: ret.and_then(|r| r.logic_err.clone()),
            env: ret.and_then(|r| r.env_err.clone()),
            outcomes: vec![],
            transforms: vec![],
        };
        channels(ctx, id, file, node, &port);
        let mut nodes = file.children(node, Role::Decorator);
        let mut env_valid = true;
        for attr in ctx
            .declarations
            .decorators
            .get(id)
            .copied()
            .unwrap_or_default()
        {
            let n = nodes.next().unwrap_or(node);
            let at = file.mark(attr.span);
            let Some(Kind::Library(Hook::Decorator(rule))) = ctx.reference(&at).map(DeclId::kind)
            else {
                ctx.error(&at, BAD, []);
                continue;
            };
            let Some(args) =
                arguments(ctx, file, n, rule, attr.args.as_deref().unwrap_or_default())
            else {
                if rule == "idempotent_external" {
                    ctx.invalidate(id, "external");
                    env_valid = false;
                }
                continue;
            };
            if rule == "idempotent_external"
                && !receivers::written(ctx, inputs, id, "idempotent_by")
            {
                ctx.error(&at, "E_ATTR_REQUIRED", [file.key(node)]);
                ctx.describe(id, "port", "idempotent_by");
                ctx.invalidate(id, "idempotent_by");
            }
            match decorate(ctx, id, &mut port, rule, &at, &args) {
                Ok(valid) => env_valid &= valid,
                Err(mark) => {
                    if rule == "idempotent_external" {
                        ctx.invalidate(id, "external");
                    }
                    env_valid &= !args.contains_key("env_err");
                    ctx.error(&mark, BAD, [at]);
                }
            }
        }
        effects(ctx, id, &port.fields, inputs);
        consent::validate(
            ctx,
            id,
            &port.fields,
            port.env.as_ref().map(Vec::len),
            env_valid,
        );
        ports.insert(id.clone(), port);
    }
    ports
}

fn misplaced_decorators(ctx: &mut Context<'_>) {
    for (&id, entry) in &ctx.declarations.entries {
        if !entry.body.macro_attrs.is_empty() {
            let at = entry.file.mark(
                entry
                    .body
                    .macro_attrs
                    .first()
                    .map_or(entry.body.span, |a| a.span),
            );
            let mut error = at.error(BAD, "port decorator", ctx.mark(id));
            error.stage = super::Stage::Destination;
            ctx.errors.push(error);
        }
    }
    let owners = ctx
        .declarations
        .decorators
        .keys()
        .copied()
        .collect::<Vec<_>>();
    for id in owners {
        if (id.kind() == Kind::Generator
            || id.kind() != Kind::Port
                && ctx
                    .declarations
                    .decorators
                    .get(id)
                    .is_some_and(|a| !a.is_empty()))
            && let Some(at) = ctx.mark(id)
        {
            ctx.error(&at, BAD, []);
        }
    }
}

fn channels(ctx: &mut Context<'_>, id: &DeclId, file: &File<'_>, node: NodeId, port: &Port) {
    let mut seen = BTreeMap::<_, Mark>::new();
    let ret = file.child(file.child(node, Role::PortBody), Role::Returns);
    let env = file
        .children(ret, Role::Channel)
        .find(|n| file.tokens(*n).first().is_some_and(|t| t.text == "env_err"));
    for (is_env, list) in [(false, &port.logic), (true, &port.env)] {
        for o in list.iter().flatten() {
            let tokens = file.tokens(ret);
            let first = tokens.partition_point(|t| t.span.start < o.span.start);
            let tag = file.mark(tokens.get(first).map_or(o.span, |t| t.span));
            if let Some(prior) = seen.get(&o.tag) {
                ctx.error(
                    &tag,
                    "E_DUPLICATE_OUTCOME_TAG",
                    std::iter::once(prior.clone()).chain(ctx.mark(id)),
                );
            } else {
                seen.insert(&o.tag, tag.clone());
            }
            if is_env && o.guard.is_some() {
                let at = file.mark(
                    tokens
                        .iter()
                        .skip(first)
                        .take_while(|t| t.span.start < o.span.end)
                        .find(|t| t.text == "when")
                        .map_or(o.span, |t| t.span),
                );
                ctx.error(
                    &at,
                    "E_ENV_GUARD",
                    std::iter::once(tag)
                        .chain(env.map(|n| file.key(n)))
                        .chain(ctx.mark(id)),
                );
            }
        }
    }
}

fn contribute(
    ctx: &mut Context<'_>,
    fields: &mut Settings,
    key: &'static str,
    data: Data,
    origin: Origin,
) {
    if let Some(first) = fields.field(key) {
        ctx.error(
            &origin.operand,
            "E_DUPLICATE_ATTR",
            [origin.invocation.clone()],
        );
        ctx.describe(&origin.owner, "port", key);
        ctx.attach_first(&first.source);
        if let Some(issue) = ctx.errors.last_mut() {
            issue.generated = Some(Box::new(origin));
        }
    } else {
        fields.push(Input {
            key,
            data,
            operands: vec![origin.operand.clone()],
            source: Source::Generated(Box::new(origin)),
        });
    }
}
fn conflict_channel(ctx: &mut Context<'_>, origin: Origin) {
    let id = &origin.owner;
    let channel = ctx.declarations.ports.get(id).and_then(|d| {
        let f = d.file;
        let ret = f.child(f.child(d.node, Role::PortBody), Role::Returns);
        f.children(ret, Role::Channel)
            .find(|n| f.tokens(*n).first().is_some_and(|t| t.text == "env_err"))
            .map(|n| f.node(n))
    });
    ctx.error(
        &origin.operand,
        "E_ATTR_CONFLICT",
        channel.into_iter().chain([origin.invocation.clone()]),
    );
    ctx.describe(id, "port", "env_err");
    if let Some(issue) = ctx.errors.last_mut() {
        issue.generated = Some(Box::new(origin));
    }
}
fn decorate(
    ctx: &mut Context<'_>,
    id: &DeclId,
    port: &mut Port,
    rule: &'static str,
    at: &Mark,
    args: &Arguments<'_>,
) -> Result<bool, Mark> {
    let mut valid = true;
    let origin = |m: &Mark| Origin {
        owner: id.clone(),
        rule: Hook::Decorator(rule),
        version: M9_PAIR.1,
        invocation: at.clone(),
        operand: m.clone(),
    };
    let key = match rule {
        "reconcile_outbox" => "table",
        "idempotent_external" => "writes",
        _ => "#1",
    };
    let (value, mark) = args.get(key).ok_or_else(|| at.clone())?;
    let schema = resource(ctx, value, mark, Kind::Schema)?;
    let store = schema.parent().ok_or_else(|| mark.clone())?;
    // Stage effects until all operands of this invocation have been checked.
    let mut fields = vec![];
    let mut add = |name, data, m: &Mark| fields.push((name, data, origin(m)));
    if matches!(rule, "tx_ro" | "tx_rw") {
        add("reads", Data::Resources([schema.clone()].into()), mark);
    }
    if rule != "tx_ro" {
        add("writes", Data::Resources([schema].into()), mark);
    }
    if rule == "idempotent_external" {
        let (v, p) = args.get("psp").ok_or_else(|| at.clone())?;
        let label = attr_val_as_field_path(v).ok_or_else(|| p.clone())?;
        add("external", Data::Labels(vec![label]), p);
        add("atomic", Data::Atomic("none".into(), None), p);
    } else {
        add("atomic", Data::Atomic("db_txn".into(), Some(store)), mark);
        if rule == "reconcile_outbox" {
            add("compensation", Data::Flag, mark);
        }
    }
    if let Some((v, m)) = args.get("lock") {
        let lock = resource(ctx, v, m, Kind::Top(Top::Lock))?;
        for key in ["acquires", "releases"] {
            add(key, Data::Resources([lock.clone()].into()), m);
        }
    }
    if let Some((v, m)) = args.get("env_err") {
        let tag = attr_val_as_tag(v).ok_or_else(|| m.clone())?;
        if let Some(other) = port.logic.iter().flatten().find(|o| o.tag == tag) {
            valid = false;
            let mut first = at.clone();
            first.location.span = other.span;
            if let Some(file) = ctx.index.files.iter().find(|f| f.root.namespace == at.ns) {
                first = file.mark(other.span);
            }
            ctx.error(m, "E_DUPLICATE_OUTCOME_TAG", [first, at.clone()]);
            ctx.describe(id, "port", "env_err");
            if let Some(issue) = ctx.errors.last_mut() {
                issue.generated = Some(Box::new(origin(m)));
            }
        } else if port.env.as_ref().is_some_and(Vec::is_empty) {
            valid = false;
            conflict_channel(ctx, origin(m));
        } else {
            let env = port.env.get_or_insert_with(Vec::new);
            if !env.iter().any(|o| o.tag == tag) {
                env.push(OutcomeSpec {
                    tag: tag.clone(),
                    guard: None,
                    obl_mods: vec![],
                    span: m.location.span,
                });
            }
            port.outcomes.push((tag, origin(m)));
        }
    }
    if let Some((v, m)) = args.get("transforms") {
        let AttrVal::List {
            items,
            fat_arrow: Some(_),
        } = v
        else {
            return Err(m.clone());
        };
        let mut ids = ctx.within(m).cloned().collect::<Vec<_>>();
        let target = ids.pop().ok_or_else(|| m.clone())?;
        if items.is_empty()
            || items.len() != ids.len()
            || items
                .iter()
                .any(|v| !matches!(v, AttrVal::Expr(Expr::FieldPath(_))))
        {
            return Err(m.clone());
        }
        port.transforms.push((ids, target, origin(m)));
    }
    for (name, data, origin) in fields {
        contribute(ctx, &mut port.fields, name, data, origin);
    }
    Ok(valid)
}

fn resource(ctx: &Context<'_>, value: &AttrVal, mark: &Mark, kind: Kind) -> Result<DeclId, Mark> {
    if !matches!(value, AttrVal::Expr(Expr::FieldPath(_))) {
        return Err(mark.clone());
    }
    ctx.reference(mark)
        .filter(|id| id.kind() == kind)
        .cloned()
        .ok_or_else(|| mark.clone())
}

fn effects(ctx: &mut Context<'_>, id: &DeclId, fields: &Settings, inputs: &Inputs<'_>) {
    let Some(component) = id.parent() else { return };
    let mut locks = BTreeMap::new();
    for input in &fields.ordered {
        let Some(at) = input.operands.last() else {
            continue;
        };
        let (locks_in, acquire, release) = match &input.data {
            Data::Atomic(name, Some(lock)) if name == "lock" => {
                (std::slice::from_ref(lock), true, true)
            }
            Data::Resources(ids) if matches!(input.key, "acquires" | "releases") => (
                ids.as_ref(),
                input.key == "acquires",
                input.key == "releases",
            ),
            _ => (&[][..], false, false),
        };
        for (i, lock) in locks_in.iter().enumerate() {
            let m = if input.key == "atomic" {
                at
            } else {
                input.operands.get(i).unwrap_or(at)
            };
            for direction in [true, false] {
                if (if direction { acquire } else { release })
                    && let Some((earlier, source)) =
                        locks.insert((direction, lock), (m, &input.source))
                {
                    ctx.reject_effect(
                        input,
                        m,
                        "E_ATTR_CONFLICT",
                        std::iter::once(earlier.clone()).chain(ctx.mark(lock)),
                    );
                    ctx.attach_first(source);
                }
            }
        }
        let (schemas, single) = match &input.data {
            Data::Resources(s) if input.key == "writes" => (s.as_ref(), false),
            Data::Atomic(name, Some(s)) if name == "single_writer" => {
                (std::slice::from_ref(s), true)
            }
            _ => (&[][..], false),
        };
        for (i, schema) in schemas.iter().enumerate() {
            let writers = match inputs.get(schema).get("writable_by_components") {
                Some(Data::Resources(w)) => Some(w.as_ref()),
                _ => None,
            };
            if !writer_allowed(!single && schema.namespace == id.namespace, writers, |w| {
                (!single || w.len() == 1) && w.contains(&component)
            }) {
                ctx.reject_effect(
                    input,
                    if single {
                        at
                    } else {
                        input.operands.get(i).unwrap_or(at)
                    },
                    "E_SCHEMA_WRITE_DENIED",
                    ctx.mark(schema),
                );
            }
        }
        if fields.get("pure").is_some()
            && matches!(
                input.key,
                "reads" | "writes" | "external" | "acquires" | "releases" | "atomic"
            )
            && (matches!(&input.data,Data::Resources(v) if !v.is_empty())
                || matches!(&input.data,Data::Labels(v) if !v.is_empty())
                || matches!(input.data, Data::Atomic(_, Some(_))))
        {
            ctx.reject_effect(input, at, "E_EFFECT_CONFLICT", ctx.mark(id));
        }
    }
}

/// Construct checked lease transitions from final logic channels.
pub fn leases(
    ctx: &mut Context<'_>,
    inputs: &Inputs<'_>,
    ports: &BTreeMap<DeclId, Port>,
) -> BTreeMap<DeclId, Lease> {
    let mut out = BTreeMap::new();
    let owners = ctx
        .declarations
        .machines
        .keys()
        .copied()
        .collect::<Vec<_>>();
    for id in owners {
        let Some(d) = ctx.declarations.machines.get(id) else {
            continue;
        };
        let MachineTail::Pattern(pat) = &d.body.tail else {
            continue;
        };
        let (file, n) = (d.file, d.file.child(d.node, Role::Hook));
        let at = file.mark(pat.span);
        let Some(args) = arguments(ctx, file, n, "two_phase_lease", &pat.args) else {
            continue;
        };
        let settings = inputs.get(id);
        let Some(Data::Tags(tags)) = settings.get("absent") else {
            continue;
        };
        let Some(absent) = tags.first() else { continue };
        if ["'Held'", "'Committed'", "'Released'", "'Expired'"].contains(&absent.as_str()) {
            receivers::conflict(ctx, settings, "absent", [at.clone()]);
        }
        receivers::conflict(ctx, settings, "initial", [at.clone()]);
        match lease(ctx, id, ports, &args, &at, absent) {
            Ok(mut l) => {
                if let Some(Data::Tags(tags)) = settings.get("states") {
                    let domain = tags
                        .iter()
                        .chain(std::iter::once(absent))
                        .collect::<std::collections::BTreeSet<_>>();
                    if l.transitions.iter().any(|m|matches!(m,MachineMember::Transition(t) if receivers::transition_states(t).any(|s|!domain.contains(s)))) {
                        receivers::conflict(ctx,settings,"states",[at.clone()]);
                        continue;
                    }
                }
                l.inhibition = settings
                    .field("unless_relaxed_by")
                    .map(|i| i.source.clone());
                out.insert(id.clone(), l);
            }
            Err(m) => ctx.error(&m, BAD, [at]),
        }
    }
    out
}

fn lease(
    ctx: &Context<'_>,
    id: &DeclId,
    ports: &BTreeMap<DeclId, Port>,
    args: &Arguments<'_>,
    at: &Mark,
    absent: &str,
) -> Result<Lease, Mark> {
    let mut operations = vec![];
    let mut tags = BTreeMap::new();
    let mut operation = |key: &str, allowed: &[&str]| -> Result<FieldPath, Mark> {
        let (v, m) = args.get(key).ok_or_else(|| at.clone())?;
        let (path, params) = match v {
            AttrVal::Expr(Expr::FieldPath(p)) => (p, &[][..]),
            AttrVal::Expr(Expr::Call { callee, args }) if key != "release" => {
                (callee, args.as_slice())
            }
            _ => return Err(m.clone()),
        };
        let target = ctx.reference(m).ok_or_else(|| m.clone())?;
        if id
            .parent()
            .is_some_and(|p| p.kind() == Kind::Top(Top::Component) && Some(p) != target.parent())
        {
            return Err(m.clone());
        }
        let port = ports.get(target).ok_or_else(|| m.clone())?;
        for a in params {
            let AttrItem::Named {
                key: AttrKey::Word(name),
                value,
            } = a
            else {
                return Err(m.clone());
            };
            let tag = attr_val_as_tag(value).ok_or_else(|| m.clone())?;
            if !allowed.contains(&name.as_str())
                || !port.logic.iter().flatten().any(|o| o.tag == tag)
                || tags.insert(name.as_str(), tag).is_some()
            {
                return Err(m.clone());
            }
        }
        operations.push((target.clone(), m.clone()));
        Ok(path.clone())
    };
    let reserve_fp = operation("reserve", &["empty_err", "dup_err"])?;
    let commit_fp = operation("commit", &["expired_err"])?;
    let release_fp = operation("release", &[])?;
    let (timer, m) = args.get("ttl_event").ok_or_else(|| at.clone())?;
    let ttl_ident = attr_val_simple_word(timer)
        .ok_or_else(|| m.clone())?
        .to_owned();
    let ops = LeaseOperations {
        reserve_fp,
        commit_fp,
        release_fp,
        ttl_ident,
        empty_err: tags.remove("empty_err"),
        dup_err: tags.remove("dup_err"),
        expired_err: tags.remove("expired_err"),
    };
    Ok(Lease {
        origin: Origin {
            owner: id.clone(),
            rule: Hook::Machine("two_phase_lease"),
            version: M9_PAIR.1,
            invocation: at.clone(),
            operand: m.clone(),
        },
        initial: absent.to_owned(),
        operations,
        transitions: lease_transitions(absent, ops, vec![], at.location.span),
        inhibition: None,
    })
}

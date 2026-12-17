//! Bind ordinary type, invocation and body sites through the same table.
use super::signatures::{FIELDS, Purpose, Shape};
use super::{
    binding::SourceGraph,
    diagnostics::Issue,
    headers::intrinsic,
    identity::{DeclId, File, Kind, Top},
    routes::Expected,
};
use crate::{check::e0_resolve::flows_cfg::collect_flat_flow, expand::Hook};
use faro_syntax::syntax::{
    ast::{FieldPath, Path, TopEntryKind},
    authored::{Entry, NodeId, Role},
    token::TokenKind as K,
};
use std::collections::BTreeMap;

/// Use the exact path extent committed by the syntax parser. Its nested
/// Path child covers the namespace part only. Keep the two axes distinct.
fn spelling(file: &File<'_>, node: NodeId) -> FieldPath {
    let mut segments = vec![];
    let mut fields = vec![];
    let mut dotted = false;
    for token in file.tokens(node) {
        match token.kind {
            K::ColonColon => {}
            K::Dot => dotted = true,
            _ if dotted => fields.push(token.text.clone()),
            _ => segments.push(token.text.trim_start_matches('@').to_owned()),
        }
    }
    FieldPath {
        path: Path { segments },
        fields,
    }
}

/// Result names in the same step order as the ordinary flow checker.
/// Each flow has an independent environment. The first successful binding
/// determines when a name shadows file bindings, including on rebinding.
#[derive(Default)]
struct FlowLocals<'a> {
    items: BTreeMap<usize, (usize, usize, usize)>,
    names: BTreeMap<usize, BTreeMap<&'a str, usize>>,
}

impl<'a> FlowLocals<'a> {
    fn new(file: &File<'a>) -> Self {
        let mut scopes = Self::default();
        for entry in &file.doc.entries {
            let Entry::Ordinary {
                node, declaration, ..
            } = entry
            else {
                continue;
            };
            let TopEntryKind::Flow(flow) = &declaration.kind else {
                continue;
            };
            let flat = collect_flat_flow(flow);
            // E2 checks block catches and transfers in the final step
            // environment. Nested step expressions still use the nearest item.
            for info in &flat.blocks {
                scopes
                    .items
                    .insert(info.block.span.end, (node.0, flat.steps.len(), 0));
            }
            for (index, info) in flat.steps.iter().enumerate() {
                let step = info.step;
                let catch_end = step.catch.as_ref().map_or(0, |catch| catch.span.end);
                scopes
                    .items
                    .insert(step.span.end, (node.0, index, catch_end));
                if let Some(name) = step.bind.as_deref()
                    && name != "_"
                {
                    scopes
                        .names
                        .entry(node.0)
                        .or_default()
                        .entry(name)
                        .or_insert(index);
                }
            }
        }
        scopes
    }

    fn visible(&self, file: &File<'_>, site: NodeId, name: &str) -> bool {
        let Some(item) = file
            .parents(site)
            .find(|n| file.role(*n) == Some(Role::FlowItem))
        else {
            return false;
        };
        let Some((flow, index, catch_end)) = self.items.get(&file.span(item).end) else {
            return false;
        };
        let Some(first) = self.names.get(flow).and_then(|names| names.get(name)) else {
            return false;
        };
        first < index
            || (first == index
                && file.span(site).start >= *catch_end
                && !file
                    .parents(site)
                    .any(|p| file.role(p) == Some(Role::StepArgument)))
    }
}

/// Resolve ordinary names and hook invocations at the authoring site.
pub(super) fn ordinary(
    graph: &mut SourceGraph,
    file: &File<'_>,
    types: bool,
    errors: &mut Vec<Issue>,
) {
    let mut hooks = BTreeMap::new();
    let locals = if types {
        FlowLocals::default()
    } else {
        FlowLocals::new(file)
    };
    for (i, node) in file.doc.source.nodes.iter().enumerate() {
        let n = NodeId(i);
        let Some(parent) = node.parent else { continue };
        let Some(role) = file.role(parent) else {
            continue;
        };
        if types != (role == Role::Type)
            || !matches!(
                node.role,
                Role::FieldPath | Role::Path | Role::AtPath | Role::Argument
            )
            || matches!(role, Role::FieldPath | Role::Visibility | Role::Document)
            || file
                .parents(n)
                .any(|p| file.role(p) == Some(Role::Settings))
        {
            continue;
        }
        let Some(author) = graph.table.owner(file, n).cloned() else {
            continue;
        };
        let (mut path, mut mark, expected) = if node.role == Role::Argument {
            let Some(name) = machine_label(file, n, hooks.get(&parent)) else {
                continue;
            };
            (name, file.key(n), Expected::Item(Kind::Top(Top::Machine)))
        } else {
            let path = spelling(file, n);
            let expected = if let Some((hook, arg)) = invocation(file, n, &hooks) {
                operand(file, hook, arg, &path, role)
            } else if file
                .parents(n)
                .any(|p| file.role(p) == Some(Role::Argument))
                && file
                    .parents(n)
                    .any(|p| matches!(file.role(p), Some(Role::Hook | Role::Decorator)))
            {
                // A failed hook or an operation's own arguments have no
                // independent expression-callee signature to bind here.
                None
            } else {
                ordinary_kind(graph, file, &author, n, &path, &locals)
            };
            let Some(expected) = expected else { continue };
            (path, file.node(n), expected)
        };
        if role == Role::MachineMember
            && followed_by_call(file, node.tokens.end)
            && matches!(
                path.fields.last().map(String::as_str),
                Some("logic_err" | "env_err")
            )
        {
            strip_field(file, n, &mut path, &mut mark);
        }
        if expected == Expected::Item(Kind::Port)
            && crate::check::e0_resolve::visibility_comp::sibling(&path)
            && bind_sibling(graph, &author, &mark, &path, errors)
        {
            continue;
        }
        let exposed = role == Role::Type && file.generic(parent) != Some("Id");
        let Some(route) = graph
            .bind(&author, mark, &path, expected, exposed, errors)
            .and_then(|id| graph.references.get(&id)?.lookup.settled())
        else {
            if types
                && matches!(
                    author.kind(),
                    Kind::Top(Top::Type)
                        | Kind::Field
                        | Kind::Column
                        | Kind::Parameter
                        | Kind::CollectionSlot
                )
                && !matches!(file.generic(parent), Some("Id" | "Fk"))
            {
                graph.table.pending_records.insert(author);
            }
            continue;
        };
        if role == Role::Type {
            record_link(graph, file, parent, &author, route.target.clone());
        } else if let Kind::Library(hook) = route.target.kind() {
            hooks.insert(parent, hook);
        }
    }
}

// A bare machine name in a projected argument key has no Path node.
fn machine_label(file: &File<'_>, n: NodeId, hook: Option<&Hook>) -> Option<FieldPath> {
    let [name, colon, ..] = file.tokens(n) else {
        return None;
    };
    if colon.kind != K::Colon || hook != Some(&Hook::Property("require_states")) {
        return None;
    }
    Some(FieldPath {
        path: Path {
            segments: vec![name.text.clone()],
        },
        fields: vec![],
    })
}

fn strip_field(file: &File<'_>, n: NodeId, path: &mut FieldPath, mark: &mut super::identity::Mark) {
    path.fields.pop();
    if let Some(t) = file.tokens(n).iter().rev().nth(2) {
        let mut span = file.span(n);
        span.end = t.span.end;
        *mark = file.mark(span);
    }
}

// Use only settled invocation identities, including explicit aliases. An
// operation nested inside a pattern argument is not an expression helper.
fn invocation(
    file: &File<'_>,
    node: NodeId,
    hooks: &BTreeMap<NodeId, Hook>,
) -> Option<(Hook, NodeId)> {
    let arg = file
        .parents(node)
        .find(|n| file.role(*n) == Some(Role::Argument))?;
    let owner = file.doc.source.nodes.get(arg.0)?.parent?;
    Some((*hooks.get(&owner)?, arg))
}

fn operand(
    file: &File<'_>,
    hook: Hook,
    arg: NodeId,
    path: &FieldPath,
    role: Role,
) -> Option<Expected> {
    let receiver = match hook {
        Hook::Generator(_) => return None,
        Hook::Machine(name) | Hook::Property(name) | Hook::Decorator(name) => name,
    };
    let slot = match file.tokens(arg) {
        _ if receiver == "require_states" && role == Role::Argument => "#pairs",
        [key, colon, ..] if colon.kind == K::Colon => key.text.as_str(),
        _ => {
            let owner = file.doc.source.nodes.get(arg.0)?.parent?;
            if file.child(owner, Role::Argument) == arg {
                "#1"
            } else {
                "#2"
            }
        }
    };
    let signature = FIELDS
        .iter()
        .find(|f| f.purpose == Purpose::Invocation && f.receiver == receiver && f.key == slot)?;
    match signature.shape {
        Shape::Resource(expected) | Shape::Resources(expected) => Some(expected),
        Shape::Transform => Some(Expected::Item(Kind::Top(Top::Obligation))),
        Shape::MachineTags => Some(Expected::Item(Kind::Top(Top::Machine))),
        Shape::Operation => Some(Expected::Item(Kind::Port)),
        Shape::StateOrCounterList if path.fields.last().is_some_and(|x| x == "state") => {
            Some(Expected::MachineState)
        }
        Shape::StateOrCounterList => Some(Expected::Item(Kind::Counter)),
        _ => None,
    }
}

fn ordinary_kind(
    graph: &SourceGraph,
    file: &File<'_>,
    author: &DeclId,
    n: NodeId,
    path: &FieldPath,
    locals: &FlowLocals<'_>,
) -> Option<Expected> {
    let node = file.doc.source.nodes.get(n.0)?;
    let parent = node.parent?;
    Some(match file.role(parent)? {
        Role::Generator => Expected::Generator,
        Role::Decorator => Expected::Decorator,
        Role::Hook => match author.kind() {
            Kind::Top(Top::Machine) => Expected::Machine,
            Kind::Top(Top::Invariant) => Expected::Property,
            _ => Expected::Compensation,
        },
        Role::Type if matches!(file.generic(parent), Some("Id" | "Row" | "Pick" | "Fk")) => {
            Expected::Item(Kind::Schema)
        }
        Role::Type => Expected::Type,
        Role::SchemaMember => Expected::Item(Kind::Schema),
        Role::Flow | Role::MachineMember => Expected::Item(Kind::Port),
        Role::FlowItem => flow_target(file, node.tokens.start),
        Role::Channel | Role::Outcome | Role::Unary if node.role == Role::Path => {
            Expected::Item(Kind::Top(Top::Obligation))
        }
        Role::Unary if followed_by_call(file, node.tokens.end) && path.fields.is_empty() => {
            if let [name] = path.path.segments.as_slice()
                && intrinsic(name)
            {
                return None;
            }
            Expected::Callable
        }
        Role::Unary => {
            if let [name] = path.path.segments.as_slice() {
                if locals.visible(file, n, name) {
                    return None;
                }
                let mut scope = Some(author.clone());
                while let Some(owner) = scope {
                    if owner.kind() == Kind::Namespace {
                        break;
                    }
                    if matches!(owner.kind(), Kind::Port | Kind::Top(Top::Flow))
                        && matches!(name.as_str(), "input" | "result")
                    {
                        return None;
                    }
                    if graph
                        .table
                        .member(&owner, name)
                        .is_some_and(|id| id.kind() != Kind::Step)
                    {
                        return None;
                    }
                    scope = owner.parent();
                }
                let state = path.fields.last().is_some_and(|field| field == "state");
                if !state
                    && !graph.table.member(&file.root, name).is_some_and(|item| {
                        matches!(item.kind(), Kind::Use | Kind::Set | Kind::Facade)
                    })
                {
                    return None;
                }
            }
            Expected::Value
        }
        _ => return None,
    })
}

fn followed_by_call(file: &File<'_>, end: usize) -> bool {
    file.doc
        .source
        .tokens
        .get(end)
        .is_some_and(|t| t.kind == K::LParen)
}

fn bind_sibling(
    graph: &mut SourceGraph,
    author: &DeclId,
    mark: &super::identity::Mark,
    path: &FieldPath,
    errors: &mut Vec<Issue>,
) -> bool {
    let mut parent = author.clone();
    while let Some(next) = parent.parent() {
        parent = next;
        if parent.kind() == Kind::Top(Top::Component) {
            let mut fp = path.clone();
            fp.fields = fp.path.segments;
            fp.path.segments = vec![parent.name().to_owned()];
            graph.bind_sibling(author, mark.clone(), path, &fp, errors);
            return true;
        }
    }
    false
}

fn flow_target(file: &File<'_>, start: usize) -> Expected {
    let preceding = start
        .checked_sub(2)
        .and_then(|j| file.doc.source.tokens.get(j));
    match preceding.map(|t| t.kind) {
        Some(K::KwLock) => Expected::Item(Kind::Top(Top::Lock)),
        Some(K::KwTransaction) => Expected::Item(Kind::Top(Top::Datastore)),
        _ => Expected::Item(Kind::Port),
    }
}

fn record_link(
    graph: &mut SourceGraph,
    file: &File<'_>,
    node: NodeId,
    author: &DeclId,
    target: DeclId,
) {
    if !matches!(
        target.kind(),
        Kind::Top(Top::Type | Top::Struct) | Kind::Schema
    ) {
        return;
    }
    if matches!(file.generic(node), Some("Id" | "Fk")) {
        return;
    }
    if matches!(
        author.kind(),
        Kind::Top(Top::Type) | Kind::Field | Kind::Column | Kind::Parameter | Kind::CollectionSlot
    ) {
        if file.generic(node) == Some("Pick") {
            let mask = file
                .tokens(node)
                .iter()
                .skip_while(|tok| tok.kind != K::LBracket)
                .take_while(|tok| tok.kind != K::RBracket)
                .filter(|tok| tok.kind == K::Ident)
                .map(|tok| tok.text.clone())
                .collect();
            graph.table.selections.insert(author.clone(), mask);
        }
        graph.table.records.insert(author.clone(), target);
    }
}

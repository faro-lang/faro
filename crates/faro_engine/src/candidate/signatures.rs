//! Closed setting domains from the 0.3 field audit. Rows describe one
//! receiver each. Union checks never infer a destination from adjacent keys.
use super::{
    identity::{DeclId, File, Kind, Mark, Origin, Top},
    parameters::{Domain, Parameter, Scalar, integer},
    routes::Expected,
};
use faro_syntax::syntax::{
    ast::{AttrItem, AttrVal, Expr, FieldPath, Literal, UnaryOp},
    authored::{NodeId, Role},
};

/// Value classification independent of receiver-specific validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    Flag,
    Scalar(Domain),
    Words(&'static [&'static str]),
    Tag,
    Tags,
    Resource(Expected),
    Resources(Expected),
    Labels,
    Inputs,
    Atomic,
    Grouping,
    Payload,
    Premises,
    Consent,
    Retired,
    Unknown,
    TypeExpr,
    Label,
    Transform,
    Operation,
    Range,
    MachineTags,
    StateOrCounterList,
    Rows,
}

/// Semantic role assigned by the field audit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    Config,
    Requirement,
    Metadata,
    Assumption,
    Invocation,
    Body,
}

/// Context callbacks classify symbolic projections now. They receive the
/// actual path, never a lookup attempted against a same-spelled resource.
type Context = fn(&FieldPath) -> Option<Contextual>;
/// A reference whose concrete target is supplied by the receiver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Contextual {
    Input,
    Payload,
    InputKey,
}

/// One permitted or explicitly retired field on a particular receiver.
#[derive(Debug)]
pub(super) struct Field {
    /// Permitted or explicitly retired receiver.
    pub receiver: &'static str,
    /// Written key or positional slot.
    pub key: &'static str,
    /// Checked scalar, path, list or structural domain.
    pub shape: Shape,
    /// Whether this slot admits a shared setting.
    pub shareable: bool,
    /// Omission behavior, including required slots.
    pub default: &'static str,
    /// Related settings or invocation operands.
    pub companions: &'static [&'static str],
    /// Role in the field audit.
    pub purpose: Purpose,
    /// Values requiring direct consent.
    pub gates: &'static [&'static str],
    context: Option<Context>,
}

fn payload(p: &FieldPath) -> Option<Contextual> {
    (p.path.segments == ["payload"] && !p.fields.is_empty()).then_some(Contextual::Payload)
}
fn input(p: &FieldPath) -> Option<Contextual> {
    (p.path.segments == ["input"] && !p.fields.is_empty()).then_some(Contextual::Input)
}
/// Classify a port key without searching file bindings.
pub(super) fn input_key(p: &FieldPath) -> Option<Contextual> {
    (p.path.segments.len() == 1
        && (p.fields.is_empty() || (p.path.segments == ["input"] && p.fields.len() == 1)))
        .then_some(Contextual::InputKey)
}

const fn field(
    receiver: &'static str,
    key: &'static str,
    shape: Shape,
    default: &'static str,
    purpose: Purpose,
) -> Field {
    let context: Option<Context> = match shape {
        Shape::Inputs => Some(input_key),
        Shape::Payload => Some(payload),
        _ => None,
    };
    Field {
        receiver,
        key,
        shape,
        shareable: !matches!(purpose, Purpose::Invocation | Purpose::Body)
            && !matches!(
                shape,
                Shape::Premises | Shape::Consent | Shape::Retired | Shape::Unknown
            ),
        default,
        companions: &[],
        purpose,
        gates: &[],
        context,
    }
}

use Purpose::{
    Assumption as A, Body as B, Config as C, Invocation as I, Metadata as M, Requirement as R,
};
use Shape::{
    Atomic, Consent, Flag, Grouping, Inputs, Labels, Payload, Premises, Resource, Resources,
    Retired, Tag, Tags, Words,
};
const BOOL: Shape = Shape::Scalar(Domain::Bool);
const POSITIVE: Shape = Shape::Scalar(Domain::Int(1, i128::MAX));
const ATTEMPTS: Shape = Shape::Scalar(Domain::Int(1, 255));
const LOCKS: Shape = Resources(Expected::Item(Kind::Top(Top::Lock)));
const SCHEMAS: Shape = Resources(Expected::Item(Kind::Schema));
const COLUMN: Shape = Resource(Expected::Item(Kind::Column));

const SCHEMA: Shape = Resource(Expected::Item(Kind::Schema));
const LOCK: Shape = Resource(Expected::Item(Kind::Top(Top::Lock)));
const OBLIGATION: Expected = Expected::Item(Kind::Top(Top::Obligation));
const ROLLBACK: &[&str] = &["known_rollback"];

/// Closed audit rows used by the definition union and later receiver checks.
pub(super) static FIELDS: &[Field] = &[
    Field {
        companions: &["idempotent_by", "external", "relaxed_by"],
        ..field("port", "retry_effect", Consent, "absent", A)
    },
    Field {
        companions: &["external", "relaxed_by", "env_err"],
        ..field("port", "external_failure", Consent, "absent", A)
    },
    Field {
        companions: &["dlq", "relaxed_by"],
        ..field("message", "dead_letter_failure", Consent, "absent", A)
    },
    field(
        "message",
        "delivery",
        Words(&["at_least_once", "at_most_once"]),
        "absent",
        R,
    ),
    field(
        "message",
        "ordering",
        Words(&["partition_fifo", "unordered"]),
        "unordered",
        R,
    ),
    field(
        "message",
        "max_attempts",
        Shape::Scalar(Domain::Int(1, 16)),
        "1",
        C,
    ),
    field("message", "dlq", Resource(Expected::Message), "absent", C),
    Field {
        context: Some(payload),
        ..field("message", "per", Grouping, "global", C)
    },
    field("message", "terminal", BOOL, "false", C),
    field("message", "relaxed_by", Premises, "required", A),
    field(
        "webhook",
        "signature",
        Words(&["hmac_sha256", "ed25519", "none"]),
        "required",
        C,
    ),
    field(
        "webhook",
        "replay_window_ms",
        Shape::Scalar(Domain::Int(1, 86_400_000)),
        "absent",
        C,
    ),
    field("webhook", "dedup_key", Payload, "absent", C),
    Field {
        context: Some(payload),
        ..field("webhook", "per", Grouping, "global", C)
    },
    field("webhook", "relaxed_by", Premises, "required", A),
    Field {
        gates: &["snapshot", "repeatable_read", "serializable"],
        ..field(
            "relational",
            "isolation",
            Words(&["read_committed"]),
            "read_committed",
            C,
        )
    },
    Field {
        gates: ROLLBACK,
        ..field(
            "relational",
            "commit_outcome",
            Words(&["unknown_on_err"]),
            "unknown_on_err",
            C,
        )
    },
    Field {
        gates: ROLLBACK,
        ..field(
            "kv",
            "commit_outcome",
            Words(&["unknown_on_err"]),
            "unknown_on_err",
            C,
        )
    },
    Field {
        gates: &["strong"],
        ..field("kv", "consistency", Words(&["eventual"]), "eventual", C)
    },
    field(
        "schema",
        "writable_by_components",
        Resources(Expected::Component),
        "all local",
        C,
    ),
    field("column", "pk", Flag, "absent", C),
    field("column", "unique", Flag, "absent", C),
    field("column", "auto_increment", Flag, "absent", C),
    field("fk column", "deferrable", Flag, "absent", C),
    field("table fk", "deferrable", Flag, "absent", C),
    field("column", "uk", Retired, "absent", C),
    field(
        "component",
        "deps",
        Resources(Expected::Component),
        "absent",
        C,
    ),
    field(
        "component",
        "async_deps",
        Resources(Expected::Component),
        "absent",
        C,
    ),
    field("lock", "per", Grouping, "global", C),
    field(
        "lock",
        "rank",
        Shape::Scalar(Domain::Int(0, i64::MAX as i128)),
        "1",
        C,
    ),
    field("lock", "reentrant", BOOL, "false", C),
    field("machine", "per", Grouping, "global", C),
    field("machine", "stored_in", COLUMN, "absent", C),
    field("machine", "states", Tags, "inferred", C),
    field("machine", "absent", Tag, "absent", C),
    field("machine", "initial", Tag, "absent then first", C),
    field("machine", "instances", POSITIVE, "1", C),
    field("timer", "unless_relaxed_by", Premises, "absent", A),
    field("obligation", "scope", Words(&["flow", "async"]), "flow", C),
    field("obligation", "allow_open_on_err", BOOL, "false", C),
    field("obligation", "cleanup_via", Retired, "absent", C),
    field(
        "invariant",
        "check",
        Words(&["always", "on_quiescence", "on_flow_exit"]),
        "always",
        C,
    ),
    field("port", "pure", Flag, "absent", C),
    field("port", "nondet", Flag, "absent", M),
    field("port", "reads", SCHEMAS, "absent", C),
    field("port", "writes", SCHEMAS, "absent", C),
    field("port", "external", Labels, "absent", C),
    field("port", "acquires", LOCKS, "absent", C),
    field("port", "releases", LOCKS, "absent", C),
    field("port", "atomic", Atomic, "none", C),
    field("port", "idempotent_by", Inputs, "absent", R),
    field("port", "env_from", Tags, "absent", M),
    field("port", "relaxed_by", Premises, "absent", A),
    field("port", "without_relaxations", Premises, "absent", A),
    field("port", "compensation", Flag, "absent", C),
    field("port", "enforces", Retired, "absent", R),
    field("port", "effects", Retired, "absent", C),
    field("port", "idempotent", Retired, "absent", R),
    field(
        "source",
        "invokes",
        Resource(Expected::PortOrFlow),
        "required",
        C,
    ),
    field(
        "source",
        "slots",
        Resource(Expected::Item(Kind::Top(Top::Machine))),
        "required",
        C,
    ),
    field(
        "source",
        "dispatch",
        Resource(Expected::Item(Kind::Port)),
        "required",
        C,
    ),
    field("source", "per", Grouping, "global", C),
    Field {
        gates: &["partition_fifo"],
        ..field("source", "ordering", Words(&["unordered"]), "unordered", C)
    },
    field("source", "recurring", BOOL, "false", C),
    field("source", "max_events", POSITIVE, "2", C),
    field(
        "source",
        "max_duplicates",
        Shape::Scalar(Domain::Int(0, i128::MAX)),
        "0",
        C,
    ),
    field("source", "relaxed_by", Premises, "absent", A),
    field("source", "on_error", Shape::Unknown, "absent", C),
    field(
        "flow",
        "enforces",
        Resources(Expected::Item(Kind::Top(Top::Invariant))),
        "absent",
        R,
    ),
    field("flow", "normative", Flag, "absent", M),
    Field {
        context: Some(input),
        ..field("concurrency", "per", Grouping, "global", C)
    },
    field(
        "concurrency",
        "conflicts",
        Resources(Expected::Item(Kind::Top(Top::Flow))),
        "self",
        C,
    ),
    field("concurrency", "max_actors", POSITIVE, "2", C),
    Field {
        gates: &["none"],
        ..field(
            "concurrency",
            "crash_model",
            Words(&["crash_between_steps"]),
            "crash_between_steps",
            C,
        )
    },
    Field {
        gates: &["fair"],
        ..field("concurrency", "liveness", Words(&["unfair"]), "unfair", C)
    },
    field("concurrency", "relaxed_by", Premises, "inherit", A),
    field("concurrency", "without_relaxations", Premises, "absent", A),
    field("step retry", "on", Tags, "required", C),
    Field {
        companions: &["on"],
        ..field("step retry", "max_attempts", ATTEMPTS, "2", C)
    },
    field("transaction retry", "on", Tags, "required", C),
    Field {
        companions: &["on"],
        ..field("transaction retry", "max_attempts", ATTEMPTS, "2", C)
    },
    field("lock retry", "on", Tags, "required", C),
    Field {
        companions: &["on"],
        ..field("lock retry", "max_attempts", ATTEMPTS, "2", C)
    },
    field("idempotent_external port", "env_from", Tags, "absent", M),
    field(
        "idempotent_external port",
        "idempotent_by",
        Inputs,
        "required",
        R,
    ),
    Field {
        companions: &["retry_effect"],
        ..field(
            "idempotent_external port",
            "relaxed_by",
            Premises,
            "absent",
            A,
        )
    },
    field("reconcile_outbox port", "relaxed_by", Premises, "absent", A),
    field("lease", "per", Grouping, "required", C),
    field("lease", "stored_in", COLUMN, "required", C),
    field("lease", "absent", Tag, "required", C),
    field("lease", "unless_relaxed_by", Premises, "absent", A),
    // Body and invocation slots participate in the audit but cannot be
    // supplied by settings. Positional slots have no writable label.
    field("message", "payload", Shape::TypeExpr, "void", B),
    field("webhook", "payload", Shape::TypeExpr, "required", B),
    field("tx_ro", "#1", SCHEMA, "required", I),
    field("tx_ro", "env_err", Tag, "absent", I),
    field("tx_rw", "#1", SCHEMA, "required", I),
    field("tx_rw", "lock", LOCK, "absent", I),
    field("tx_rw", "env_err", Tag, "absent", I),
    field("idempotent_external", "psp", Shape::Label, "required", I),
    field("idempotent_external", "writes", SCHEMA, "required", I),
    field("idempotent_external", "env_err", Tag, "required", I),
    field("reconcile_outbox", "table", SCHEMA, "required", I),
    field("reconcile_outbox", "lock", LOCK, "absent", I),
    field(
        "reconcile_outbox",
        "transforms",
        Shape::Transform,
        "absent",
        I,
    ),
    field(
        "two_phase_lease",
        "reserve",
        Shape::Operation,
        "required",
        I,
    ),
    field("reserve", "empty_err", Tag, "absent", I),
    field("reserve", "dup_err", Tag, "absent", I),
    field("two_phase_lease", "commit", Shape::Operation, "required", I),
    field("commit", "expired_err", Tag, "absent", I),
    field(
        "two_phase_lease",
        "release",
        Resource(Expected::Item(Kind::Port)),
        "required",
        I,
    ),
    field("two_phase_lease", "ttl_event", Shape::Label, "required", I),
    field(
        "bounded_counter",
        "#1",
        Resource(Expected::Item(Kind::Counter)),
        "required",
        I,
    ),
    field("bounded_counter", "#2", Shape::Range, "required", I),
    field(
        "no_active_obligations",
        "#1",
        Resources(OBLIGATION),
        "required",
        I,
    ),
    field(
        "require_states",
        "#pairs",
        Shape::MachineTags,
        "required",
        I,
    ),
    Field {
        companions: &["rows"],
        ..field(
            "conservation_table",
            "cols",
            Shape::StateOrCounterList,
            "required",
            I,
        )
    },
    Field {
        companions: &["cols"],
        ..field("conservation_table", "rows", Shape::Rows, "required", I)
    },
    field(
        "conservation_table",
        "or_escalated",
        Resource(OBLIGATION),
        "absent",
        I,
    ),
];

/// Classification of a value or one list element in its authoring scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Atom {
    Flag,
    Scalar(Scalar),
    Formal(DeclId),
    Keyword(String),
    Tag(String),
    Label(FieldPath),
    Context(Contextual, FieldPath),
    Resource(Expected, FieldPath),
}

/// Authored field and all matching receiver signatures in audit order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Fact {
    /// Written key or positional slot.
    pub key: String,
    /// Location of the setting name.
    pub key_mark: Mark,
    /// Classified operands in source order.
    pub values: Vec<(Mark, Atom)>,
    /// Matching receiver, role, default and companion facts.
    pub receivers: Vec<(&'static str, Purpose, &'static str, &'static [&'static str])>,
}

/// Inputs for a single field, without a selected destination.
pub(super) struct Check<'a> {
    /// Document containing the setting.
    pub file: &'a File<'a>,
    /// Declaration enclosing this list.
    pub owner: &'a DeclId,
    /// Formals visible inside the definition.
    pub parameters: &'a [Parameter],
    /// Parser node for this body item.
    pub node: NodeId,
    /// Written key or positional slot.
    pub key: &'a str,
    /// Supplied expression or list, absent for a flag.
    pub value: Option<&'a AttrVal>,
}

type Failure = (&'static str, Mark);
const TYPE: &str = "E_ATTR_TYPE";

const fn path(value: &AttrVal) -> Option<&FieldPath> {
    if let AttrVal::Expr(Expr::FieldPath(p)) = value {
        Some(p)
    } else {
        None
    }
}

fn word(value: &AttrVal) -> Option<&str> {
    let p = path(value)?;
    match p.path.segments.as_slice() {
        [name] if p.fields.is_empty() => Some(name),
        _ => None,
    }
}

fn scalar(value: &AttrVal) -> Result<Option<Scalar>, &'static str> {
    let text = match value {
        AttrVal::Expr(Expr::Literal(Literal::Bool(b))) => return Ok(Some(Scalar::Bool(*b))),
        AttrVal::Expr(Expr::Literal(Literal::Int(digits))) => digits.clone(),
        AttrVal::Expr(Expr::Unary {
            op: UnaryOp::Neg,
            expr,
        }) => {
            let Expr::Literal(Literal::Int(digits)) = expr.as_ref() else {
                return Ok(None);
            };
            format!("-{digits}")
        }
        _ => return Ok(None),
    };
    integer(&text)
        .map(Scalar::Int)
        .map(Some)
        .ok_or("E_INTEGER_OVERFLOW")
}

impl Check<'_> {
    /// Check the field against all shareable domains without selecting a destination.
    ///
    /// # Errors
    /// Returns the most specific error code and site when no domain admits this field.
    pub fn run(&self) -> Result<Fact, Failure> {
        let key_mark = self.file.key(self.node);
        let mut fact = Fact {
            key: self.key.to_owned(),
            key_mark: key_mark.clone(),
            values: Vec::new(),
            receivers: Vec::new(),
        };
        let mut failure = ("E_UNKNOWN_ATTR", key_mark.clone());

        let mut gated = false;
        for row in FIELDS.iter().filter(|row| row.key == self.key) {
            if !row.shareable {
                if row.shape == Retired {
                    failure = ("E_RETIRED_FIELD", key_mark.clone());
                }
                continue;
            }
            if self
                .value
                .and_then(word)
                .is_some_and(|s| row.gates.contains(&s))
            {
                gated = true;
            }
            {
                match self.validate(row) {
                    Ok(values) => {
                        fact.values = values;
                    }
                    Err((code, at)) => {
                        if code != TYPE
                            || !matches!(failure.0, "E_ATTR_RANGE" | "E_INTEGER_OVERFLOW")
                        {
                            failure = (code, at);
                        }
                        continue;
                    }
                }
            }
            fact.receivers
                .push((row.receiver, row.purpose, row.default, row.companions));
        }
        if fact.receivers.is_empty() {
            if gated {
                failure.0 = "E_GATE_REQUIRED";
            }
            Err(failure)
        } else {
            Ok(fact)
        }
    }
    /// Suppress dependent checks when the written value cannot select a
    /// unique formal. The caller has already checked direct-only grants.
    pub fn blocked(&self) -> bool {
        let Some(value) = self.value else {
            return false;
        };
        let blocked = |p: &FieldPath| self.formal(p).is_some_and(|f| f.conflicted);
        if let Some(p) = path(value) {
            return blocked(p)
                && FIELDS
                    .iter()
                    .any(|row| row.shareable && row.key == self.key);
        }
        if self.key == "atomic"
            && let AttrVal::Expr(Expr::Call { callee, args }) = value
        {
            return blocked(callee)
                || matches!(args.as_slice(), [AttrItem::Positional(arg)] if path(arg).is_some_and(blocked));
        }
        false
    }

    fn formal(&self, p: &FieldPath) -> Option<&Parameter> {
        let [name] = p.path.segments.as_slice() else {
            return None;
        };
        self.parameters.iter().find(|f| f.name == *name)
    }
    /// Check one exact receiver signature.
    ///
    /// # Errors
    /// Returns the offending operand and code.
    pub fn validate(&self, row: &Field) -> Result<Vec<(Mark, Atom)>, Failure> {
        let Some(value) = self.value else {
            let at = self.file.key(self.node);
            return if row.shape == Flag {
                Ok(vec![(at, Atom::Flag)])
            } else {
                Err((TYPE, at))
            };
        };
        let node = self.file.child(self.node, Role::Value);
        let mark = self.file.node(node);
        let fail = || (TYPE, mark.clone());
        if let Some(p) = path(value)
            && let Some(formal) = self.formal(p)
        {
            if p.fields.is_empty()
                && matches!(
                    (formal.domain, row.shape),
                    (Some(Domain::Bool), Shape::Scalar(Domain::Bool))
                        // An invalid Int range already has its own diagnostic.
                        | (Some(Domain::Int(..)) | None, Shape::Scalar(Domain::Int(..)))
                )
            {
                let id = self
                    .owner
                    .child(Kind::Formal, &formal.name, Origin::Authored);
                return Ok(vec![(mark, Atom::Formal(id))]);
            }
            return Err(fail());
        }
        let atom = match row.shape {
            Shape::Scalar(domain) => {
                match (scalar(value).map_err(|code| (code, mark.clone()))?, domain) {
                    (Some(Scalar::Int(n)), Domain::Int(lo, hi)) if n < lo || n > hi => {
                        return Err(("E_ATTR_RANGE", mark));
                    }
                    (Some(s @ Scalar::Int(_)), Domain::Int(..))
                    | (Some(s @ Scalar::Bool(_)), Domain::Bool) => Atom::Scalar(s),
                    _ => return Err(fail()),
                }
            }
            Words(words) => {
                let text = word(value).filter(|s| words.contains(s)).ok_or_else(fail)?;
                Atom::Keyword(text.to_owned())
            }
            Tag => tag(value).ok_or_else(fail)?,
            Grouping | Payload => {
                let p = path(value).ok_or_else(fail)?;
                if let Some(context) = row.context.and_then(|f| f(p)) {
                    Atom::Context(context, p.clone())
                } else if row.shape == Payload {
                    return Err(fail());
                } else if word(value) == Some("global") {
                    Atom::Keyword("global".into())
                } else if !(matches!(row.receiver, "webhook" | "message")
                    || p.fields.is_empty()
                    || p.path.segments == ["input"]
                    || p.path.segments == ["payload"])
                {
                    Atom::Resource(Expected::Key, p.clone())
                } else {
                    return Err(fail());
                }
            }
            Resource(expected) => Atom::Resource(expected, path(value).ok_or_else(fail)?.clone()),
            Atomic => return self.atomic(node, value),
            Tags | Labels | Resources(_) | Inputs => return self.list(row, node, value),
            _ => return Err(fail()),
        };
        Ok(vec![(mark, atom)])
    }

    fn atomic(&self, node: NodeId, value: &AttrVal) -> Result<Vec<(Mark, Atom)>, Failure> {
        let mark = self.file.node(node);
        let fail = || (TYPE, mark.clone());
        if word(value) == Some("none") {
            return Ok(vec![(mark, Atom::Keyword("none".into()))]);
        }
        let AttrVal::Expr(Expr::Call { callee, args }) = value else {
            return Err(fail());
        };
        let [name] = callee.path.segments.as_slice() else {
            return Err(fail());
        };
        if !callee.fields.is_empty() || self.formal(callee).is_some() {
            return Err(fail());
        }
        let expected = match name.as_str() {
            "lock" => Kind::Top(Top::Lock),
            "db_txn" => Kind::Top(Top::Datastore),
            "single_writer" => Kind::Schema,
            _ => return Err(fail()),
        };
        let [AttrItem::Positional(arg)] = args.as_slice() else {
            return Err(fail());
        };
        let p = path(arg).ok_or_else(fail)?;
        let tokens = self.file.tokens(node);
        let inner = tokens
            .get(2..)
            .unwrap_or_default()
            .split(|t| t.text == ")" || t.text == ",")
            .next()
            .unwrap_or_default();
        let at = match (inner.first(), inner.last()) {
            (Some(start), Some(end)) => self.file.mark(start.span.merge(end.span)),
            _ => mark.clone(),
        };
        if self.formal(p).is_some() {
            return Err((TYPE, at));
        }
        Ok(vec![
            (self.file.key(node), Atom::Keyword(name.clone())),
            (at, Atom::Resource(Expected::Item(expected), p.clone())),
        ])
    }
    fn list(
        &self,
        row: &Field,
        node: NodeId,
        value: &AttrVal,
    ) -> Result<Vec<(Mark, Atom)>, Failure> {
        let AttrVal::List {
            items,
            fat_arrow: None,
        } = value
        else {
            return Err((TYPE, self.file.node(node)));
        };
        if items.is_empty() && matches!(row.shape, Tags | Inputs) {
            return Err((TYPE, self.file.node(node)));
        }
        let mut values = Vec::new();
        let mut children = self.file.children(node, Role::Value);
        for item in items {
            let mark = self.file.node(children.next().unwrap_or(node));
            let fail = || (TYPE, mark.clone());
            if path(item)
                .and_then(|p| self.formal(p))
                .is_some_and(|f| f.conflicted)
            {
                continue;
            }
            let atom = if row.shape == Tags {
                tag(item).ok_or_else(fail)?
            } else {
                let p = path(item).ok_or_else(fail)?;
                if self.formal(p).is_some() {
                    return Err(fail());
                }
                match row.shape {
                    Labels => Atom::Label(p.clone()),
                    Resources(expected) => Atom::Resource(expected, p.clone()),
                    Inputs => {
                        Atom::Context(row.context.and_then(|f| f(p)).ok_or_else(fail)?, p.clone())
                    }
                    _ => return Err(fail()),
                }
            };
            values.push((mark, atom));
        }
        Ok(values)
    }
}
fn tag(value: &AttrVal) -> Option<Atom> {
    if let AttrVal::Expr(Expr::Literal(Literal::Tag(t))) = value {
        Some(Atom::Tag(t.clone()))
    } else {
        None
    }
}

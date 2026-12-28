//! Checked field observations for source-based comparisons.
use super::records::{Fields, array, q};
use crate::candidate::{
    CheckedModel, Scope,
    operational::{events::Cause, projections, report::Report},
};
use crate::check::e3::model::operational::Channel;
use std::collections::{BTreeMap, BTreeSet};

fn mail(model: &CheckedModel) -> String {
    let port = |name: &str| {
        model
            .lowered
            .ports
            .keys()
            .find(|id| id.name() == name)
            .unwrap()
    };
    let send = port("send");
    let check = port("check");
    let symbol = "handler.notify".to_owned();
    let bindings = BTreeMap::from([
        (send.clone(), vec![symbol.clone()]),
        (check.clone(), vec![symbol.clone()]),
    ]);
    let tx = BTreeSet::from([symbol]);
    let (notes, drift) = projections::effects(model, &bindings, &tx, &BTreeSet::new());
    let (_, unbound) = projections::effects(model, &bindings, &BTreeSet::new(), &BTreeSet::new());
    assert!(drift.iter().all(|(id, _)| id == send));
    array([
        q("iam"),
        model
            .effective
            .get(check)
            .values
            .contains_key("pure")
            .to_string(),
        model.facts.signatures[send].external.to_string(),
        array(notes.iter().map(|t| q(t))),
        array(drift.iter().map(|(_, code)| q(code))),
        array(unbound.iter().map(|(_, code)| q(code))),
    ])
}

fn attempts(r: &Report) -> String {
    let mut ok = BTreeSet::new();
    let mut exhausted = BTreeSet::new();
    for edge in &r.events.edges {
        let Cause::Call(channel) = &edge.cause else {
            continue;
        };
        let plan = &r.directions.policies[&edge.family].effects[&(0, 0)];
        let broker = plan.broker.as_ref().unwrap();
        assert_eq!(broker.role, "nack");
        let m = broker.machine;
        let before = edge.ready.as_ref().unwrap();
        let n = before.machine_counters[m][0][0];
        match channel {
            Channel::Ok => {
                assert_eq!(edge.after.machine_states[m][0], 1);
                ok.insert(n);
            }
            Channel::Logic(tag) => {
                assert_eq!(tag, "'MaxRetriesExhausted'");
                assert_eq!(before.machine_states, edge.after.machine_states);
                exhausted.insert(n);
            }
            Channel::Environment(tag) => assert_eq!(tag, "'BrokerUnavailable'"),
        }
    }
    array([
        q("nack"),
        array(ok.iter().map(ToString::to_string)),
        array(exhausted.iter().map(ToString::to_string)),
    ])
}

pub(super) fn project(id: &str, model: &CheckedModel, r: &Report, fields: &mut Fields) {
    if matches!(id, "fields.lease_926" | "fields.lease_926_shared") {
        lease_transaction(model, r);
    }
    if matches!(id, "transport.dispatched" | "transport.dispatched_shared") {
        super::transport::dispatched(r);
    }
    let result = match id {
        "fields.types" | "fields.order" | "fields.canonical" => schema(id, model),
        s if s.starts_with("transport.web_")
            || s.starts_with("transport.window_")
            || matches!(s, "transport.signed" | "transport.grant_708_named") =>
        {
            webhook(model)
        }
        "fields.lease_expire" | "fields.lease_run_934" => lease(r),
        "fields.uk_ordinary" | "fields.uk_unique" => {
            let (sql, restricted) = projections::sql(model, &Scope::Full);
            assert!(!restricted);
            array([q("ddl"), q(&sql)])
        }
        "fields.iam_explicit" | "fields.crosswalk" => mail(model),
        x if x.starts_with("fields.attempt_message_") => attempts(r),
        "fields.doc_docs" | "fields.doc_omitted" | "fields.doc_internal" | "fields.fn" => {
            metadata(model)
        }
        s if s.starts_with("transport.") => message(model),
        _ => return,
    };
    let expected = super::records::registry()
        .get("variants")
        .unwrap()
        .get(id)
        .unwrap()
        .get("control")
        .unwrap()
        .get("field")
        .unwrap();
    assert_eq!(&crate::json::parse_json(&result).unwrap(), expected, "{id}");
    fields.insert("field", result);
}

fn lease(report: &Report) -> String {
    use crate::check::e3::model::CompiledTransitionKind;
    let mut duplicates = BTreeSet::new();
    let mut releases = BTreeSet::new();
    for edge in &report.events.edges {
        let model = report.runs[&edge.family].admission.as_ref().unwrap();
        let machine = &model.machines[0];
        let name = |i: u8| machine.states[usize::from(i)].trim_matches('\'');
        let previous = &report.events.states[&(edge.family.clone(), edge.parent)];
        let before = name(previous.machine_states[0][0]);
        let after = name(edge.after.machine_states[0][0]);
        match &edge.cause {
            Cause::Timer(m, _) => {
                assert_eq!((*m, before, after), (0, "Held", "Expired"));
                assert!(
                    matches!(&machine.transitions[5].kind,CompiledTransitionKind::Timer{name,..} if name=="expires")
                );
            }
            Cause::Call(Channel::Logic(tag)) if tag == "'Empty'" => {
                assert_eq!((before, after), ("Unseen", "Unseen"));
            }
            Cause::Call(Channel::Logic(tag)) if tag == "'Expired'" => {
                assert_eq!((before, after), ("Held", "Expired"));
            }
            Cause::Call(Channel::Ok) if after == "Held" => assert_eq!(before, "Unseen"),
            Cause::Call(Channel::Ok) if after == "Committed" => assert_eq!(before, "Held"),
            Cause::Call(Channel::Logic(tag)) if tag == "'Dup'" => {
                assert_eq!(before, after);
                duplicates.insert(before);
            }
            Cause::Call(Channel::Ok) if after == "Released" => {
                releases.insert(before);
            }
            _ => {}
        }
    }
    array([
        q("lease"),
        array(duplicates.into_iter().map(q)),
        array(releases.into_iter().map(q)),
    ])
}

fn lease_transaction(model: &CheckedModel, report: &Report) {
    use crate::check::e3::explore::ActorPc;
    let (owner, lease) = model.lowered.leases.first_key_value().unwrap();
    let ttl = &lease.origin.operand.location;
    let mut held = false;
    let mut committed = false;
    let mut aborted = false;
    for policy in report.directions.policies.values() {
        let [timer] = policy.timers.as_slice() else {
            panic!("one checked lease expiry")
        };
        assert_eq!(
            (&timer.site.owner, timer.member, timer.transition),
            (owner, 5, Some(5))
        );
        assert_eq!(
            timer.site.site,
            (ttl.path.clone(), ttl.span.start, ttl.span.end)
        );
        assert!(timer.resolved && timer.inhibitors.len() == 1);
    }
    for edge in &report.events.edges {
        let admission = report.runs[&edge.family].admission.as_ref().unwrap();
        let machine = &admission.machines[0];
        let name = |i: u8| &machine.states[usize::from(i)];
        assert_eq!(name(machine.initial), "'Unseen'");
        assert_eq!(
            (machine.schema_idx, machine.datastore_idx),
            (Some(0), Some(0))
        );
        assert!(!matches!(edge.cause, Cause::Timer(..)));
        let Some(ready) = &edge.ready else { continue };
        let after = &edge.after;
        let actor = &after.actors[0];
        match (&ready.actors[0].pc, &edge.cause) {
            (ActorPc::Step(0), Cause::Call(Channel::Ok)) => {
                let staged = actor.active_tx.as_ref().unwrap();
                assert_eq!(name(after.machine_states[0][0]), "'Unseen'");
                let [(0, 0, i)] = staged.staged_states.as_slice() else {
                    panic!("staged hold")
                };
                assert_eq!(name(*i), "'Held'");
                held = true;
            }
            (ActorPc::Step(1), Cause::Call(Channel::Ok)) => {
                assert!(actor.active_tx.is_none());
                assert_eq!(name(after.machine_states[0][0]), "'Committed'");
                committed = true;
            }
            (ActorPc::Step(1), Cause::Call(Channel::Logic(tag))) if tag == "'Expired'" => {
                assert!(edge.aborted && actor.active_tx.is_none());
                assert_eq!(name(after.machine_states[0][0]), "'Unseen'");
                aborted = true;
            }
            _ => {}
        }
    }
    assert!(held && committed && aborted);
}

use faro_syntax::{
    fmt::{authored::format, render_field_path, render_type_expr},
    syntax::{
        ast::{BaseType, CompMemberKind, SchemaMemberKind, TopEntryKind, TypeRhs},
        authored::{Document, Entry, parse_document},
    },
};

fn declarations(doc: &Document) -> impl Iterator<Item = &TopEntryKind> {
    doc.entries.iter().filter_map(|e| match e {
        Entry::Ordinary { declaration, .. } => Some(&declaration.kind),
        Entry::Attrs(_) => None,
    })
}

fn names(items: &[String]) -> String {
    array(items.iter().map(|name| q(name)))
}

fn schema_shape(doc: &Document) -> Vec<String> {
    let entries = declarations(doc).collect::<Vec<_>>();
    let [
        TopEntryKind::Type(alias),
        TopEntryKind::Struct(record),
        TopEntryKind::Datastore(db),
        TopEntryKind::Component(c),
    ] = entries.as_slice()
    else {
        panic!("expected four declarations")
    };
    let TypeRhs::Alias(base) = &alias.rhs else {
        panic!("type alias")
    };
    let [field] = record.fields.as_slice() else {
        panic!("boxed value")
    };
    let form = match &field.ty.base {
        BaseType::Named(_) if field.ty.optional => "nullable",
        BaseType::Option(inner) if !field.ty.optional && !inner.optional => "Option",
        _ => panic!("optional alias"),
    };
    let [parent, child] = db.schemas.as_slice() else {
        panic!("two schemas")
    };
    assert_eq!(
        (&*db.name, &*parent.name, &*child.name),
        ("db", "parent", "child")
    );
    for (schema, columns, arity) in [(parent, ["a", "b"], 3), (child, ["x", "y"], 4)] {
        assert_eq!(schema.members.len(), arity);
        for (m, name) in schema.members.iter().zip(columns) {
            let SchemaMemberKind::Column(col) = &m.kind else {
                panic!("column")
            };
            assert_eq!(col.name, name);
            assert_eq!(render_type_expr(&col.ty), "Uuid");
            assert!(col.default.is_none());
        }
    }
    let SchemaMemberKind::Pk(pk) = &parent.members[2].kind else {
        panic!("primary key")
    };
    let SchemaMemberKind::Unique(unique) = &child.members[2].kind else {
        panic!("unique")
    };
    let SchemaMemberKind::Fk(fk) = &child.members[3].kind else {
        panic!("foreign key")
    };
    let CompMemberKind::Port(port) = &c.members[0].kind else {
        panic!("reader")
    };
    assert_eq!(port.name, "read_row");
    let result = &crate::check::e0_resolve::collect::returns(port)
        .unwrap()
        .ok
        .as_ref()
        .unwrap()
        .ty;
    assert!(!result.optional);
    let BaseType::Pick { schema, fields } = &result.base else {
        panic!("Pick")
    };
    vec![
        q("schema"),
        q(&alias.name),
        q(&render_type_expr(base)),
        q(&record.name),
        q(&field.name),
        q(&render_type_expr(&field.ty)),
        q(form),
        names(pk),
        names(unique),
        names(&fk.columns),
        q(&render_field_path(&fk.target_schema)),
        names(&fk.target_columns),
        q(&render_field_path(schema)),
        names(fields),
    ]
}

fn schema(id: &str, model: &CheckedModel) -> String {
    if id == "fields.types" {
        generic_types();
    }
    let (sql, restricted) = projections::sql(model, &Scope::Full);
    assert!(!restricted);
    let unique = if id == "fields.order" {
        r#"UNIQUE ("y", "x")"#
    } else {
        r#"UNIQUE ("x", "y")"#
    };
    for clause in [
        r#"PRIMARY KEY ("a", "b")"#,
        unique,
        r#"FOREIGN KEY ("x", "y") REFERENCES "parent" ("a", "b")"#,
    ] {
        assert_eq!(sql.matches(clause).count(), 1, "{clause}");
    }
    let doc = &model.graph.catalog.1["a.faro"];
    let mut observation = schema_shape(doc);
    let canonical = format(doc).unwrap();
    assert!(canonical.contains("value: Flag?") && !canonical.contains("Option<"));
    let parsed = parse_document(&canonical).result;
    assert!(parsed.diagnostics.is_empty());
    let again = parsed.value.unwrap();
    assert_eq!(format(&again).unwrap(), canonical);
    let shape = schema_shape(&again);
    assert_eq!(shape[6], q("nullable"));
    assert_eq!(shape[..6], observation[..6]);
    assert_eq!(shape[7..], observation[7..]);
    observation.push(shape[5].clone());
    array(observation)
}

fn webhook(model: &CheckedModel) -> String {
    use crate::candidate::{destination::Data, selectors::Shape};
    let products = &model.lowered.products;
    assert_eq!(products.len(), 1);
    let (id, product) = products.first_key_value().unwrap();
    assert_eq!(id.name(), "Paid");
    counter(product, true);
    let config = model.effective.get(id);
    let lifecycle = model.effective.get(&product.lifecycle_id);
    let algorithm = config.word("signature").unwrap();
    let window = config.number("replay_window_ms");
    let Shape::Webhook {
        signature,
        window: enabled,
    } = &product.shape
    else {
        panic!("hook")
    };
    assert_eq!(signature, algorithm);
    assert_eq!(*enabled, window.is_some());
    assert_eq!(config.values["per"], lifecycle.values["per"]);
    let per = grouping(&lifecycle.values["per"]);
    let dedup = match config.values.get("dedup_key") {
        None => "null".into(),
        Some(Data::Projection(p)) => {
            assert_eq!(p.fields.len(), 1);
            array([q(p.fields[0].name()), q(&render_type_expr(&p.ty))])
        }
        _ => panic!("dedup key"),
    };
    let payload = render_type_expr(&product.payload);
    let delivery_type = delivery_type(model, &payload);
    let grant = config.values.get("relaxed_by");
    let premises = model.effective.expand(id, grant);
    let mut receive = None;
    let mut verifier = None;
    for (port, member) in &product.ports {
        let effective = model.effective.get(port);
        assert_eq!(effective.values.get("relaxed_by"), grant);
        assert_eq!(
            effective.producers["relaxed_by"],
            config.producers["relaxed_by"]
        );
        let decl = &member.signature;
        assert_eq!(decl.name, port.name());
        let ret = crate::check::e0_resolve::collect::returns(decl).unwrap();
        let ok = render_type_expr(&ret.ok.as_ref().unwrap().ty);
        if matches!(port.name(), "receive" | "verify_signature") {
            assert_eq!(member.payload.as_ref(), Some(&product.payload_id));
            assert!(ret.env_err.is_none());
        }
        match port.name() {
            "receive" => {
                assert!(decl.params.is_empty());
                assert_eq!(member.receive.as_ref(), Some(id));
                receive = Some(q(&ok));
            }
            "verify_signature" => {
                assert!(member.pure && effective.values.contains_key("pure"));
                let [param] = decl.params.as_slice() else {
                    panic!("one argument")
                };
                let logic = ret.logic_err.as_ref().unwrap();
                verifier = Some(array([
                    q(&param.name),
                    q(&render_type_expr(param.ty.as_ref().unwrap())),
                    q(&ok),
                    array(logic.iter().map(|t| q(&t.tag))),
                ]));
            }
            "ack" | "reject" => assert!(decl.params.is_empty()),
            _ => panic!("unexpected webhook port"),
        }
    }
    assert_eq!(product.ports.len(), 3 + usize::from(verifier.is_some()));
    array([
        q("webhook"),
        q(algorithm),
        window.map_or_else(|| "null".to_owned(), |v| v.to_string()),
        per,
        dedup,
        q(&payload),
        q(&delivery_type),
        lifecycle.number("instances").unwrap().to_string(),
        product.attempts.to_string(),
        receive.unwrap(),
        verifier.unwrap_or_else(|| "null".into()),
        array(premises.iter().map(|p| q(p.name()))),
    ])
}

fn delivery_type(model: &CheckedModel, payload: &str) -> String {
    let doc = &model.graph.catalog.1["a.faro"];
    if payload == "Alias" {
        assert!(declarations(doc).any(|e|matches!(e,TopEntryKind::Type(alias) if alias.name=="Alias" && matches!(&alias.rhs,TypeRhs::Alias(t) if render_type_expr(t)=="Settlement"))));
    }
    let record = declarations(doc)
        .find_map(|e| match e {
            TopEntryKind::Struct(s) if s.name == "Settlement" => Some(s),
            _ => None,
        })
        .unwrap();
    assert_eq!(record.fields[1].name, "delivery_id");
    render_type_expr(&record.fields[1].ty)
}

fn message(model: &CheckedModel) -> String {
    use crate::candidate::{destination::Data, parameters::Scalar, selectors::Shape};
    let (id, product) = model
        .lowered
        .products
        .iter()
        .find(|(id, _)| id.name() == "OrderCreated")
        .unwrap();
    let config = model.effective.get(id);
    let lifecycle = model.effective.get(&product.lifecycle_id);
    assert_eq!(lifecycle.number("instances"), Some(2));
    assert_eq!(config.values["per"], lifecycle.values["per"]);
    let per = grouping(&lifecycle.values["per"]);
    counter(product, false);
    let Shape::Message { terminal } = product.shape else {
        panic!("expected message")
    };
    assert_eq!(
        config.values["terminal"],
        Data::Scalar(Scalar::Bool(terminal))
    );
    assert_eq!(config.number("max_attempts"), Some(product.attempts));
    assert_eq!(product.pending.is_none(), terminal);
    assert_eq!(product.no_silent_drop.is_none(), terminal);
    let routes = config.resources("dlq");
    if let [target] = routes {
        let Data::Gate(gate) = &config.values["dead_letter_failure"] else {
            panic!("letter gate")
        };
        assert_eq!(gate.dlq.as_ref(), Some(target));
        assert_eq!(gate.premises.len(), 1);
        assert_eq!(gate.premises[0].name(), "route_up");
        assert_eq!(
            model.lowered.products[target].shape,
            Shape::Message { terminal: true }
        );
    } else {
        assert!(routes.is_empty());
        assert!(!config.values.contains_key("dead_letter_failure"));
    }
    let grant = config.values.get("relaxed_by");
    let premises = model.effective.expand(id, grant);
    let mut keys = BTreeSet::new();
    for (port, member) in &product.ports {
        let effective = model.effective.get(port);
        assert_eq!(effective.values.get("relaxed_by"), grant);
        assert_eq!(
            effective.producers["relaxed_by"],
            config.producers["relaxed_by"]
        );
        let decl = &member.signature;
        assert!(keys.insert(port.name()));
        assert_eq!(decl.name, port.name());
        let ret = crate::check::e0_resolve::collect::returns(decl).unwrap();
        let ok = render_type_expr(&ret.ok.as_ref().unwrap().ty);
        if matches!(port.name(), "publish" | "consume") {
            assert_eq!(member.payload.as_ref(), Some(&product.payload_id));
        }
        if port.name() == "publish" {
            let [param] = decl.params.as_slice() else {
                panic!("publish argument")
            };
            assert_eq!(param.name, "msg");
            assert_eq!(
                render_type_expr(param.ty.as_ref().unwrap()),
                "OrderCreated::Payload"
            );
        } else {
            assert!(decl.params.is_empty());
        }
        if port.name() == "consume" {
            assert_eq!(ok, "OrderCreated::Payload");
            assert_eq!(member.receive.as_ref(), Some(id));
        } else {
            assert_eq!(ok, "void");
        }
        if matches!(port.name(), "consume" | "ack" | "dead_letter") {
            assert_eq!(member.pending, product.pending);
        }
        if port.name() == "dead_letter" {
            assert!(member.failure_gap && member.compensation);
            assert_eq!(ret.env_err.as_deref(), Some([].as_slice()));
        }
    }
    array([
        q("message"),
        q(config.word("ordering").unwrap()),
        config.word("delivery").map_or_else(|| "null".to_owned(), q),
        per,
        product.attempts.to_string(),
        q(&render_type_expr(&product.payload)),
        terminal.to_string(),
        array(keys.into_iter().map(q)),
        array(routes.iter().map(|t| q(t.name()))),
        array(premises.iter().map(|p| q(p.name()))),
    ])
}

fn metadata(model: &CheckedModel) -> String {
    use faro_syntax::{
        fmt::render_expr,
        syntax::{ast::Visibility, ast_flow::FlowStepItem},
    };
    let doc = &model.graph.catalog.1["a.faro"];
    let mut external = "null".to_owned();
    let mut note = None;
    let mut rationale = None;
    let mut visibility = None;
    let mut calls = Vec::new();
    for entry in &doc.entries {
        let Entry::Ordinary { declaration: d, .. } = entry else {
            panic!("ordinary")
        };
        match &d.kind {
            TopEntryKind::Relaxations(r) => {
                note = d.description.as_deref();
                let [premise] = r.entries.as_slice() else {
                    panic!("one premise")
                };
                assert_eq!(premise.name, "r");
                rationale = Some(&premise.text);
            }
            TopEntryKind::ExternFn(f) => {
                let [param] = f.params.as_slice() else {
                    panic!("one parameter")
                };
                external = array([
                    q(&f.name),
                    q(&param.name),
                    q(&render_type_expr(param.ty.as_ref().unwrap())),
                    q(&render_type_expr(&f.ret)),
                ]);
            }
            TopEntryKind::Component(c) => {
                visibility = Some(match d.vis {
                    Some(Visibility::Pub) => "pub",
                    Some(Visibility::Internal) => "internal",
                    _ => panic!("visibility"),
                });
                assert_eq!(c.members.len(), 2);
                for m in &c.members {
                    let CompMemberKind::Port(p) = &m.kind else {
                        panic!("port")
                    };
                    let [param] = p.params.as_slice() else {
                        panic!("one parameter")
                    };
                    assert_eq!(param.name, "x");
                    assert_eq!(render_type_expr(param.ty.as_ref().unwrap()), "Bool");
                }
            }
            TopEntryKind::Flow(flow) => {
                for item in &flow.steps.as_ref().unwrap().items {
                    let FlowStepItem::Step(step) = item else {
                        panic!("call")
                    };
                    let [arg] = step.args.as_slice() else {
                        panic!("one argument")
                    };
                    assert_eq!(render_field_path(&step.callee), "c.check");
                    calls.push(array([
                        q(step.bind.as_ref().unwrap()),
                        arg.name.as_deref().map_or_else(|| "null".to_owned(), q),
                        q(&render_expr(&arg.value)),
                    ]));
                }
            }
            _ => panic!("unexpected declaration"),
        }
    }
    array([
        q("meta"),
        note.map_or_else(|| "null".to_owned(), q),
        q(rationale.unwrap()),
        q(visibility.unwrap()),
        external,
        array(calls),
    ])
}

fn grouping(value: &crate::candidate::destination::Data) -> String {
    use crate::candidate::destination::Data;
    match value {
        Data::Word(value) => q(value),
        Data::Projection(p) => {
            assert_eq!(p.fields.len(), 1);
            assert_eq!(render_type_expr(&p.ty), "Uuid");
            q(p.fields[0].name())
        }
        _ => panic!("grouping"),
    }
}

/// Check the generated guard and update, independently of generator metadata.
fn counter(product: &crate::candidate::products::Product, webhook: bool) {
    use faro_syntax::syntax::ast::{
        BinaryOp, CounterOp, Expr, Literal, MachineMember, MachineTail, TransitionRhs,
        TransitionTarget, TransitionTrigger,
    };
    let MachineTail::Inline { members, .. } = &product.lifecycle.tail else {
        panic!("inline")
    };
    let MachineMember::Counter(c) = &members[0] else {
        panic!("attempt counter")
    };
    assert_eq!(c.name, "delivery_attempts");
    assert_eq!(c.init, "0");
    let BaseType::Int(Some(range)) = &c.ty.base else {
        panic!("bounded")
    };
    assert_eq!(range.lo.as_deref(), Some("0"));
    assert_eq!(range.hi.as_ref().unwrap(), &product.attempts.to_string());
    let (label, start, finish) = if webhook {
        ("receive", "'Pending'", "'Received'")
    } else {
        ("consume", "'Queued'", "'Delivering'")
    };
    let mut matched = 0;
    for member in members {
        let MachineMember::Transition(t) = member else {
            continue;
        };
        let TransitionRhs::Normal {
            to,
            trigger: TransitionTrigger::Port { port, err: None },
            guard,
            updates,
        } = &t.rhs
        else {
            continue;
        };
        if render_field_path(port) != label {
            continue;
        }
        matched += 1;
        assert_eq!(t.from, [start]);
        assert_eq!(to, &TransitionTarget::Tag(finish.into()));
        let Some(Expr::Binary {
            op: BinaryOp::Lt,
            left,
            right,
        }) = guard
        else {
            panic!("less-than")
        };
        assert!(matches!(left.as_ref(),Expr::FieldPath(f) if render_field_path(f)==c.name));
        assert_eq!(
            right.as_ref(),
            &Expr::Literal(Literal::Int(product.attempts.to_string()))
        );
        let [update] = updates.as_slice() else {
            panic!("increment")
        };
        assert_eq!(update.counter, c.name);
        assert!(matches!(update.op, CounterOp::AddAssign));
        assert_eq!(update.amount, "1");
    }
    assert_eq!(matched, 1);
}

/// Additional accepted syntax with fresh defaults and nested type arguments.
fn generic_types() {
    use faro_syntax::syntax::ast::Literal;
    let input = "namespace A\nstruct Line { ok: Bool }\ntype Rows = Map<Uuid, List<Option<Line>>>\ndatastore db: relational { schema flags { enabled: Bool = false } }";
    let doc = parse_document(input).result.value.unwrap();
    let canonical = format(&doc).unwrap();
    assert!(canonical.contains("Map<Uuid, List<Line?>>"));
    let parsed = parse_document(&canonical).result;
    assert!(parsed.diagnostics.is_empty());
    let doc = parsed.value.unwrap();
    assert_eq!(format(&doc).unwrap(), canonical);
    let entries = declarations(&doc).collect::<Vec<_>>();
    let [
        TopEntryKind::Struct(_),
        TopEntryKind::Type(alias),
        TopEntryKind::Datastore(db),
    ] = entries.as_slice()
    else {
        panic!("nested declarations")
    };
    let TypeRhs::Alias(base) = &alias.rhs else {
        panic!("alias")
    };
    let BaseType::Map { key, value, .. } = &base.base else {
        panic!("Map")
    };
    assert_eq!(key.base, BaseType::Uuid);
    let BaseType::List { elem, .. } = &value.base else {
        panic!("List")
    };
    assert!(elem.optional);
    let SchemaMemberKind::Column(c) = &db.schemas[0].members[0].kind else {
        panic!("column")
    };
    assert_eq!(c.default, Some(Literal::Bool(false)));
    for constraint in [
        "pk()",
        "unique()",
        "fk() -> db.flags(enabled)",
        "fk(enabled) -> db.flags()",
    ] {
        let text = format!(
            "namespace A\ndatastore db: relational {{ schema flags {{ enabled: Bool {constraint} }} }}"
        );
        let parsed = parse_document(&text);
        // Recovery can preserve a partial syntax tree. The staged boundary
        // must refuse that document even when the editor can display it.
        assert!(!parsed.result.diagnostics.is_empty());
        let snapshot =
            crate::catalog::snapshot::Snapshot::synthetic(&[crate::catalog::snapshot::Source {
                path: "a.faro".into(),
                text,
            }])
            .unwrap();
        let result = crate::candidate::analyze(snapshot);
        assert!(
            matches!(result.result,Err(crate::candidate::CheckFailure::Language(ref d)) if d.stage==crate::candidate::Stage::Syntax)
        );
    }
}

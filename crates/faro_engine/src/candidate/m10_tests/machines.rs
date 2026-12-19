//! Independent transition contracts. Preserve source order, uncertainty,
//! outcome channel, tag, guard, counter update and trigger identity.
use crate::candidate::{destination::Lowered, identity::DeclId};
use faro_syntax::syntax::ast::{
    BinaryOp, CounterOp, ErrChannel, Expr, FieldPath, Literal, MachineMember, MachineTail,
    TransitionRhs, TransitionTarget, TransitionTrigger,
};
use std::fmt::Write;

fn port(path: &FieldPath) -> &str {
    assert!(path.fields.is_empty() && path.path.segments.len() == 1);
    &path.path.segments[0]
}

fn rows(members: &[MachineMember], links: &[DeclId], attempts: i128) -> Vec<String> {
    let mut links = links.iter();
    let mut result = vec![];
    for member in members {
        let MachineMember::Transition(t) = member else {
            panic!()
        };
        assert!(t.bracket_attrs.is_empty());
        let mut row = format!("{} {}", t.name.as_deref().unwrap(), t.from.join(","));
        match &t.rhs {
            TransitionRhs::Uncertain {
                outcomes,
                port: path,
                env_tag,
            } => {
                let name = port(path);
                assert_eq!(links.next().unwrap().name(), name);
                write!(row, " ?{} {name} env {env_tag}", outcomes.join(",")).unwrap();
            }
            TransitionRhs::Normal {
                to,
                trigger,
                guard,
                updates,
            } => {
                let next = match to {
                    TransitionTarget::Tag(tag) => tag.as_str(),
                    TransitionTarget::SelfState => "self",
                };
                write!(row, " {next}").unwrap();
                match trigger {
                    TransitionTrigger::Timer(name) => write!(row, " timer {name}").unwrap(),
                    TransitionTrigger::Port { port: path, err } => {
                        let name = port(path);
                        assert_eq!(links.next().unwrap().name(), name);
                        write!(row, " {name}").unwrap();
                        if let Some((channel, tag)) = err {
                            assert_eq!(*channel, ErrChannel::LogicErr);
                            write!(row, " logic {tag}").unwrap();
                        }
                    }
                }
                if let Some(g) = guard {
                    let Expr::Binary { left, op, right } = g else {
                        panic!()
                    };
                    let Expr::FieldPath(path) = left.as_ref() else {
                        panic!()
                    };
                    assert_eq!(port(path), "delivery_attempts");
                    assert_eq!(
                        right.as_ref(),
                        &Expr::Literal(Literal::Int(attempts.to_string()))
                    );
                    row += match op {
                        BinaryOp::Eq => " ==cap",
                        BinaryOp::Lt => " <cap",
                        _ => panic!(),
                    };
                }
                for update in updates {
                    assert_eq!(update.counter, "delivery_attempts");
                    assert_eq!(update.op, CounterOp::AddAssign);
                    assert_eq!(update.amount, "1");
                    row += " +1";
                }
            }
        }
        result.push(row);
    }
    assert!(links.next().is_none());
    result
}

pub(in crate::candidate) fn transitions(l: &Lowered, group: &str, label: &str) {
    for (id, p) in &l.products {
        let MachineTail::Inline { members, .. } = &p.lifecycle.tail else {
            panic!()
        };
        let mut want = if p.rule == "std::http::webhook" {
            vec![
                "t_receive 'Pending' 'Received' receive <cap +1",
                "t_ack 'Received','Processed' 'Processed' ack",
                "t_reject 'Received','Processed' 'Processed' reject",
            ]
        } else {
            vec![
                "t_publish 'Idle','Queued' 'Queued' publish",
                "t_publish_env 'Idle','Queued' ?not_applied,applied publish env 'BrokerUnavailable'",
                "t_consume 'Queued' 'Delivering' consume <cap +1",
                "t_ack 'Delivering','Acked' 'Acked' ack",
            ]
        };
        if p.rule == "std::bus::message" && p.pending.is_some() {
            want.extend([
                "t_nack 'Delivering' 'Queued' nack <cap",
                "t_nack_cap 'Delivering' self nack logic 'MaxRetriesExhausted' ==cap",
                "t_dead_letter 'Delivering','DeadLettered' 'DeadLettered' dead_letter",
            ]);
        }
        assert!(
            p.triggers
                .iter()
                .all(|t| t.parent().as_ref() == Some(id) && p.ports.contains_key(t))
        );
        let actual = rows(&members[1..], &p.triggers, p.attempts);
        assert_eq!(actual, want);
        let mut wrong = actual;
        wrong[0] = if p.rule == "std::http::webhook" {
            wrong[0].replace("'Received' receive", "'Wrong' receive")
        } else {
            wrong[0].replace("'Queued' publish", "'Wrong' publish")
        };
        assert_ne!(wrong, want);
    }
    for (id, lease) in &l.leases {
        assert_eq!(lease.origin.owner, *id);
        assert_eq!(lease.origin.version, "0.3");
        let mut want = vec!["t_reserve 'Unseen' 'Held' hold"];
        let mut ops = vec![lease.operations[0].0.clone()];
        let extra = |key: &str| group.starts_with("lease-") || group == key && label != "omitted";
        if extra("field-930") {
            want.push("t_reserve_empty 'Unseen' self hold logic 'Empty'");
            ops.push(lease.operations[0].0.clone());
        }
        if extra("field-931") {
            want.push(
                "t_reserve_dup 'Held','Committed','Released','Expired' self hold logic 'Dup'",
            );
            ops.push(lease.operations[0].0.clone());
        }
        want.push("t_commit 'Held' 'Committed' finish");
        ops.push(lease.operations[1].0.clone());
        if extra("field-933") {
            want.push("t_commit_expired 'Held' 'Expired' finish logic 'Expired'");
            ops.push(lease.operations[1].0.clone());
        }
        want.extend([
            "t_ttl_expire 'Held' 'Expired' timer expires",
            "t_release 'Held','Committed','Released','Expired' 'Released' undo",
        ]);
        ops.push(lease.operations[2].0.clone());
        let mut actual = rows(&lease.transitions, &ops, 0);
        assert_eq!(actual, want);
        actual[0] = actual[0].replace("'Held'", "'Wrong'");
        assert_ne!(actual, want);
    }
}

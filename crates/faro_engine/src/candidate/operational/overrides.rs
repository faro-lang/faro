//! Resolve a whole lift request before touching checked premises.
use crate::candidate::{
    CheckedModel, DeclId,
    binding::k2::tests::cases::measure::{self, gated, passed},
    identity::{Kind, Top},
    inspection::{Access, Probe, RequestError, UNRESOLVED},
    routes::Route,
};
use std::collections::BTreeSet;

/// Coalesce aliases only after checking every ordered probe in the author's scope.
///
/// # Errors
/// Unavailable bindings obscure every other failure. Otherwise report the
/// first fully visible binding error, counting routes before checking kind.
pub(in crate::candidate) fn resolve(
    access: &Access<'_>,
    model: &CheckedModel,
    probes: &[Probe],
) -> Result<BTreeSet<DeclId>, RequestError> {
    let authorized = access.authorize(probes);
    measure::lifts_authorized(authorized.is_ok());
    authorized?;
    let table = &model.graph.source.table;
    let mut lifted = BTreeSet::new();
    let mut first = None;
    for probe in probes {
        let binding = probe
            .binding
            .split("::")
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let routes = measure::relaxing(probe, || table.probe_routes(&binding, &probe.spelling))
            .ok_or(UNRESOLVED)?;
        let visible = |id: &DeclId| access.visible(table, id);
        let shown = |r: &Route| r.hops.iter().chain([&r.target]).all(&visible);
        if !measure::relaxed("test.lift-visible", probe, routes.iter().all(shown)) {
            return Err(UNRESOLVED);
        }
        measure::relaxed("test.lift-unique", probe, routes.len() == 1);
        let [route] = routes.as_slice() else {
            first.get_or_insert(RequestError {
                code: "E_AMBIGUOUS_ROUTE",
                message: "Use an unambiguous visible route.",
            });
            continue;
        };
        let kind = route.target.kind() == Kind::Top(Top::Relaxation);
        if !measure::relaxed("test.lift-kind", probe, kind) {
            first.get_or_insert(RequestError {
                code: "E_WRONG_KIND",
                message: "Select a visible relaxation.",
            });
            continue;
        }
        let mut locals = model.effective.locals.values().flatten();
        if measure::relaxed(
            "test.lift-local",
            probe,
            locals.any(|id| id == &route.target),
        ) {
            lifted.insert(route.target.clone());
        } else {
            return Err(UNRESOLVED);
        }
    }
    first.map_or(Ok(lifted), Err)
}

use super::mutation::{Rejection, ResultOf, Rule, Site, Target, require, single};
use crate::{
    candidate::{
        claims::{self, Claim},
        destination::Context,
        graph::Index,
        identity::{File, Origin},
    },
    check::e0_resolve::collect::returns,
};
use faro_syntax::syntax::ast::{
    CounterOp, MachineMember, MachineTail, OblMod, TransitionRhs, TransitionTarget,
    TransitionTrigger,
};

impl Rule {
    pub(super) fn resolve(self, input: &CheckedModel, changed: bool) -> ResultOf<Site> {
        let (ns, entry, name, trigger) = match self {
            Self::Ack { .. } => (
                "App::Orders",
                "process_order",
                "NoSilentDrop",
                "on_quiescence",
            ),
            Self::Capture => ("A", "f", "once", "always"),
            Self::Source(edit) => edit.claim(),
            Self::Bounded => ("A", "process", "no_pending", "on_quiescence"),
        };
        let entry = single(
            input
                .facts
                .actors
                .keys()
                .filter(|id| id.namespace.join("::") == ns && id.name() == entry),
        )?;
        let property = single(input.enforced(entry).iter().filter(|id| id.name() == name))?;
        let claim = Claim::Invariant(entry.clone(), property.clone());
        require(
            claims::inventory(input).requested.contains(&claim)
                && input.effective.get(property).word("check") == Some(trigger),
            Rejection::Site,
        )?;
        let target = match self {
            Self::Ack { start } => Self::generated(input, entry, property, start)?,
            Self::Source(edit) => edit.bind(input, entry, changed)?,
            Self::Capture => Self::capture(input, changed)?,
            Self::Bounded => bounded(input, entry, changed)?,
        };
        Ok(Site {
            claim,
            target,
            trigger,
        })
    }

    fn generated(
        input: &CheckedModel,
        entry: &DeclId,
        property: &DeclId,
        start: usize,
    ) -> ResultOf<Target> {
        let owner = property.parent().ok_or(Rejection::Site)?;
        let product = input.lowered.products.get(&owner).ok_or(Rejection::Site)?;
        let rule = "std::bus::message";
        let version = "0.3";
        let child = |kind, role: &'static str| {
            owner.child(
                kind,
                role,
                Origin::Product {
                    rule,
                    version,
                    role,
                },
            )
        };
        let port = child(Kind::Port, "ack");
        let pending = child(Kind::Top(Top::Obligation), "Pending");
        require(
            owner.name() == "OrderCreated"
                && owner.namespace == entry.namespace
                && product.rule == rule
                && product.version == version
                && product.pending.as_ref() == Some(&pending)
                && product.no_silent_drop.as_ref() == Some(property)
                && *property == child(Kind::Top(Top::Invariant), "NoSilentDrop"),
            Rejection::Site,
        )?;
        let ack = product.ports.get(&port).ok_or(Rejection::Site)?;
        require(
            ack.pending.as_ref() == Some(&pending) && ack.signature.name == "ack",
            Rejection::Site,
        )?;
        let ok = returns(&ack.signature)
            .and_then(|ret| ret.ok.as_ref())
            .ok_or(Rejection::Operand)?;
        let [OblMod::DischargesIfActive(paths)] = ok.obl_mods.as_slice() else {
            return Err(Rejection::Operand);
        };
        require(
            paths.len() == 1 && paths[0].segments == ["OrderCreated", "Pending"],
            Rejection::Operand,
        )?;
        let (step, _) = single(input.facts.callees.iter().filter(|(id, target)| {
            id.parent().as_ref() == Some(entry) && id.name() == "handle_msg" && **target == port
        }))?;
        let (_, binding) = single(input.graph.source.references.iter().filter(|(r, b)| {
            r.author == *step && b.lookup.settled().is_some_and(|route| route.target == port)
        }))?;
        let loc = &binding.mark.location;
        require(
            loc.path.as_ref() == "app/orders.faro"
                && (loc.span.start, loc.span.end) == (start, start + 16)
                && loc.revision == input.graph.catalog.0,
            Rejection::Site,
        )?;
        Ok(Target::Conditional { port, pending })
    }

    fn capture(input: &CheckedModel, changed: bool) -> ResultOf<Target> {
        let files = File::all(&input.graph.catalog);
        let ctx = Context::new(
            Index::new(&input.graph.source, &files),
            &input.lowered.expansion,
        );
        let (&machine, d) = single(ctx.declarations.machines.iter().filter(|(id, _)| {
            id.namespace == ["A"]
                && id.name() == "Hold"
                && id.parent().is_some_and(|c| c.name() == "c")
        }))?;
        let MachineTail::Inline { members, .. } = &d.body.tail else {
            return Err(Rejection::Site);
        };
        let (member, t) = single(members.iter().enumerate().filter_map(|(i, m)| match m {
            MachineMember::Transition(t) if t.name.as_deref() == Some("capture") => Some((i, t)),
            _ => None,
        }))?;
        let TransitionRhs::Normal {
            to: TransitionTarget::SelfState,
            guard: None,
            trigger: TransitionTrigger::Port { port, err: None },
            updates,
        } = &t.rhs
        else {
            return Err(Rejection::Site);
        };
        let [update] = updates.as_slice() else {
            return Err(Rejection::Operand);
        };
        require(
            t.span.start <= 381
                && t.span.end >= 382
                && update.counter == "captures"
                && update.op == CounterOp::AddAssign
                && update.amount == if changed { "2" } else { "1" }
                && port.path.segments == ["charge"],
            Rejection::Operand,
        )?;
        let table = &input.graph.source.table;
        let counter = table
            .member(machine, "captures")
            .ok_or(Rejection::Site)?
            .clone();
        let port = table
            .member(&machine.parent().ok_or(Rejection::Site)?, "charge")
            .ok_or(Rejection::Site)?
            .clone();
        Ok(Target::Delta {
            machine: machine.clone(),
            member,
            counter,
            port,
        })
    }
}

/// Bind the authored operation and the only removable ok modifier.
pub(super) fn bounded(input: &CheckedModel, entry: &DeclId, changed: bool) -> ResultOf<Target> {
    let files = File::all(&input.graph.catalog);
    let ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    let (step, port) = single(
        input
            .facts
            .callees
            .iter()
            .filter(|(id, _)| id.parent().as_ref() == Some(entry)),
    )?;
    let pending = single(
        input
            .graph
            .source
            .table
            .declarations
            .keys()
            .filter(|id| id.name() == "Pending" && id.namespace == entry.namespace),
    )?;
    require(
        step.name() == "finish"
            && port.name() == "ack"
            && port.parent().is_some_and(|id| id.name() == "worker")
            && port.namespace == entry.namespace
            && port
                .owners
                .last()
                .is_some_and(|o| o.origin == Origin::Authored),
        Rejection::Site,
    )?;
    let d = ctx.declarations.ports.get(port).ok_or(Rejection::Site)?;
    let ok = returns(d.body)
        .and_then(|ret| ret.ok.as_ref())
        .ok_or(Rejection::Operand)?;
    let valid = match (changed, ok.obl_mods.as_slice()) {
        (false, [OblMod::DischargesIfActive(paths)]) => {
            paths.len() == 1 && paths[0].segments == ["Pending"]
        }
        (true, []) => true,
        _ => false,
    };
    require(valid && ok.guard.is_none(), Rejection::Operand)?;
    Ok(Target::Conditional {
        port: port.clone(),
        pending: pending.clone(),
    })
}

use super::mutation::{Reference, replacement};
use crate::candidate::inspection::{Grants, Scope};
use crate::catalog::snapshot::{Revision, Snapshot};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Authored structural edits with no direct compiled substitution.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::candidate) enum Edit {
    Unlock,
    Decline,
    Remove,
    Confirm,
    Bypass,
    Move,
    Skip,
    Pop,
    Blind,
}
impl Edit {
    pub(super) const fn change(self) -> (usize, &'static str, &'static str) {
        match self {
            Self::Unlock => (
                633,
                "lock(gate) { t:c.test(input.digest) catch {'WarmHit'=>return ok()} w:c.store(input.digest) }",
                "t:c.test(input.digest) catch {'WarmHit'=>return ok()} w:c.store(input.digest)",
            ),
            Self::Decline => (1074, "cleanup", "release"),
            Self::Remove => (279, "  confirm: 'Absent' -> 'Sent' on finish\n  ", ""),
            Self::Confirm => (302, "'Sent'", "self"),
            Self::Bypass => (
                1209,
                "route: worker.claim() catch { 'Duplicate' => goto done } goto append\n    ",
                "",
            ),
            Self::Move => (938, "q:c.enqueue() }", "} q:c.enqueue()"),
            Self::Skip => (580, "a:c.reserve() ", ""),
            Self::Pop => (187, "discharges [Frame] ", ""),
            Self::Blind => (
                526,
                "c.Version.state == input.expected,logic_err:['Stale' when c.Version.state != input.expected",
                "true,logic_err:['Stale' when false",
            ),
        }
    }
    const fn claim(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Unlock => ("A", "f", "one_store", "always"),
            Self::Decline => ("A", "f", "clear", "on_flow_exit"),
            Self::Remove | Self::Confirm => ("A", "f", "confirmed", "on_quiescence"),
            Self::Bypass => ("A", "process", "once", "always"),
            Self::Move => ("A", "f", "queued", "always"),
            Self::Skip => ("A", "f", "once", "always"),
            Self::Pop => ("A", "f", "closed", "on_flow_exit"),
            Self::Blind => ("A", "f", "one_write", "always"),
        }
    }
    pub(super) fn replace(self, before: &Snapshot) -> ResultOf<Snapshot> {
        let mut text = before
            .revision
            .files
            .get("a.faro")
            .ok_or(Rejection::Revision)?
            .text
            .clone();
        let (start, old, new) = self.change();
        let range = start..start + old.len();
        require(
            before.revision.files.len() == 1 && text.get(range.clone()) == Some(old),
            Rejection::Operand,
        )?;
        text.replace_range(range, new);
        replacement(before, text)
    }
    fn bind(self, input: &CheckedModel, entry: &DeclId, changed: bool) -> ResultOf<Target> {
        let (component, name, role) = match self {
            Self::Remove | Self::Confirm => ("c", "finish", "Receipt"),
            Self::Bypass => ("worker", "claim", "Log"),
            Self::Move => ("c", "enqueue", "Outbox"),
            Self::Skip => ("c", "reserve", "Hold"),
            Self::Pop => ("c", "pop", "Frame"),
            Self::Unlock => ("c", "test", "gate"),
            Self::Blind => ("c", "update", "Version"),
            Self::Decline => ("c", "charge", "pay"),
        };
        let table = &input.graph.source.table;
        let port = single(table.declarations.keys().filter(|id| {
            id.namespace == entry.namespace
                && id.kind() == Kind::Port
                && id.name() == name
                && id.parent().is_some_and(|p| p.name() == component)
        }))?;
        let owner = single(
            table
                .declarations
                .keys()
                .filter(|id| id.namespace == entry.namespace && id.name() == role),
        )?;
        let deleted = self.deleted().is_some() && changed;
        let mut uses = input
            .facts
            .callees
            .iter()
            .filter(|(_, target)| *target == port);
        if deleted {
            require(uses.next().is_none(), Rejection::Site)?;
        } else {
            let (step, _) = single(uses)?;
            require(step.parent().as_ref() == Some(entry), Rejection::Site)?;
        }
        let files = File::all(&input.graph.catalog);
        let ctx = Context::new(
            Index::new(&input.graph.source, &files),
            &input.lowered.expansion,
        );
        let decl = ctx.declarations.ports.get(port).ok_or(Rejection::Site)?;
        if self == Self::Blind {
            use faro_syntax::syntax::ast::{BinaryOp, Expr, Literal};
            let ret = returns(decl.body).ok_or(Rejection::Operand)?;
            let [bad] = ret.logic_err.as_deref().ok_or(Rejection::Operand)? else {
                return Err(Rejection::Operand);
            };
            let ok = ret
                .ok
                .as_ref()
                .and_then(|o| o.guard.as_ref())
                .ok_or(Rejection::Operand)?;
            let stale = bad.guard.as_ref().ok_or(Rejection::Operand)?;
            let test = |expr: &Expr, cause: bool| {
                if changed {
                    return *expr == Expr::Literal(Literal::Bool(cause));
                }
                let Expr::Binary { op, left, right } = expr else {
                    return false;
                };
                *op == if cause { BinaryOp::Eq } else { BinaryOp::Ne }
                    && matches!(&**left,Expr::FieldPath(p) if p.path.segments==["c"] && p.fields==["Version","state"])
                    && matches!(&**right,Expr::FieldPath(p) if p.path.segments==["input"] && p.fields==["expected"])
            };
            require(
                bad.tag == "'Stale'" && test(ok, true) && test(stale, false),
                Rejection::Operand,
            )?;
        }
        Ok(Target::Source {
            edit: self,
            owner: owner.clone(),
            port: port.clone(),
        })
    }
    pub(super) const fn deleted(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Bypass => Some(("route", "claim")),
            Self::Skip => Some(("a", "reserve")),
            _ => None,
        }
    }
    /// Map only actual surviving locations. The lock body moves together,
    /// the moved enqueue crosses a brace, and Stale stays between its guards.
    pub(super) fn offset(self, at: usize) -> Option<usize> {
        let (start, old, new) = self.change();
        if at <= start {
            return Some(if self == Self::Move && at == start {
                at + 2
            } else {
                at
            });
        }
        if at >= start + old.len() {
            return Some(at - old.len() + new.len());
        }
        match self {
            Self::Unlock if (646..=723).contains(&at) => Some(at - 13),
            Self::Blind if (559..=584).contains(&at) => Some(at - 29),
            Self::Move => Some(at + 2),
            _ => None,
        }
    }
}
type Revisions = (Rule, &'static str, &'static str, &'static str);
fn revisions(id: &str) -> ResultOf<Revisions> {
    Ok(match id {
        "mutation.cache.drop.All" => (
            Rule::Source(Edit::Unlock),
            "eadef8b2bb7354406c9a1a867ff597558ebb5bcdae4eb108b2a69e2f49bc57c1",
            "eadef8b2bb7354406c9a1a867ff597558ebb5bcdae4eb108b2a69e2f49bc57c1",
            "1ff12edb48d38297ba678dcf96fe555a848ae1d2d184f35ee8bd790573346337",
        ),
        "mutation.cleanup.decline.All" => (
            Rule::Source(Edit::Decline),
            "04e1a4913793b56d16c989b6453773b2908b09d977beb27ef068be19c4ef2642",
            "04e1a4913793b56d16c989b6453773b2908b09d977beb27ef068be19c4ef2642",
            "17a4bdca2a8b9dbff8e5901b95daee52a88ef9a5acb238a01192db18da33124b",
        ),
        "mutation.confirm.remove.All" => (
            Rule::Source(Edit::Remove),
            "187ce0c9736ebd33022791a99518dbf399fd2c32d5d0067febc4649a51fc7979",
            "187ce0c9736ebd33022791a99518dbf399fd2c32d5d0067febc4649a51fc7979",
            "d371f845d7857a3fccc7dc2cdb54e3e8308b4cd94a36e8bb92ab5b0e35e6ace5",
        ),
        "mutation.confirm.self.All" => (
            Rule::Source(Edit::Confirm),
            "187ce0c9736ebd33022791a99518dbf399fd2c32d5d0067febc4649a51fc7979",
            "187ce0c9736ebd33022791a99518dbf399fd2c32d5d0067febc4649a51fc7979",
            "9af59acf964e397a25f319fa2aabafba0aa5c03c8076dd13ae44c88b16c121a5",
        ),
        "mutation.duplicate.bypass.All" => (
            Rule::Source(Edit::Bypass),
            "bc6ecf7c4c99db19f274b7931b29cfe18c1a5146a0976f94c4be98674fc2cf23",
            "bc6ecf7c4c99db19f274b7931b29cfe18c1a5146a0976f94c4be98674fc2cf23",
            "154363e4fdc7ad4d85bc8ad795debccfe2769b3e825c7c581393b9ece984fec8",
        ),
        "mutation.enqueue.move.All" => (
            Rule::Source(Edit::Move),
            "617723e193334a201061b2879b67a57bc9d92b419912e073fdd03f5ba44bf2c0",
            "617723e193334a201061b2879b67a57bc9d92b419912e073fdd03f5ba44bf2c0",
            "d92f77fe26075076d82a9cfbc8110976bdf367e3a4b843554245120ef82539b4",
        ),
        "mutation.held.loose.skip.All" => (
            Rule::Source(Edit::Skip),
            "e967f92adc460e274d2ee77cb3b085cdc2b2c50c71c31eb10dad4e0267cf4db0",
            "e967f92adc460e274d2ee77cb3b085cdc2b2c50c71c31eb10dad4e0267cf4db0",
            "8b4bb2ba2cad4207697442376235625213bbee1133ccfdaaff4af5204a5ee5da",
        ),
        "mutation.held.skip.All" => (
            Rule::Source(Edit::Skip),
            "76d173b6c1cce126524047a8fe0ce36fc399b9cfeecc6ed2d812a0d824c7d700",
            "76d173b6c1cce126524047a8fe0ce36fc399b9cfeecc6ed2d812a0d824c7d700",
            "fb749376c4d6d1ccab53546711f3586d81e90d6314d378d97b35a6bb5bca09aa",
        ),
        "mutation.pop.leak.All" => (
            Rule::Source(Edit::Pop),
            "ee8692513402f0350599f354868234bc92eb4ac9ff9648db5909618776eb7c31",
            "ee8692513402f0350599f354868234bc92eb4ac9ff9648db5909618776eb7c31",
            "6768083ed649e94c570ad4500d918e83d4cbae7dccb200bfdb0b123706ce7ec5",
        ),
        "mutation.stamp.blind.All" => (
            Rule::Source(Edit::Blind),
            "410c78e0675ea71339029273d5360240424108b57e1850883b680f576e43c99c",
            "410c78e0675ea71339029273d5360240424108b57e1850883b680f576e43c99c",
            "f82a90264c89c4aa4b4d517ab2ec84c454e78b9aac2304e99ab6f1bcec012f86",
        ),
        _ => return variant_revisions(id),
    })
}
fn variant_revisions(id: &str) -> ResultOf<Revisions> {
    Ok(match id {
        "mutation.held.loose.two.All" => (
            Rule::Capture,
            "e967f92adc460e274d2ee77cb3b085cdc2b2c50c71c31eb10dad4e0267cf4db0",
            "e967f92adc460e274d2ee77cb3b085cdc2b2c50c71c31eb10dad4e0267cf4db0",
            "b99cd99859ab76383d2125636a79e366f024662d4850593b4c50eec5d9563246",
        ),
        "mutation.held.two.All" | "variant.lift" => (
            Rule::Capture,
            "76d173b6c1cce126524047a8fe0ce36fc399b9cfeecc6ed2d812a0d824c7d700",
            "76d173b6c1cce126524047a8fe0ce36fc399b9cfeecc6ed2d812a0d824c7d700",
            "de6452a949f0f7debda47ca664974c6578d68f2bcc724e7ef6fb3d829af1df80",
        ),
        "mutation.one.leak.All" => (
            Rule::Bounded,
            "1d55e8b069f782c01ff046a3a6b4ba6fb669fff665bf9e073e6f7dcb3fe7b9b7",
            "1d55e8b069f782c01ff046a3a6b4ba6fb669fff665bf9e073e6f7dcb3fe7b9b7",
            "3d886e72268c4ee2775973d30d243d692a5531aeed6c09ce6a975afb1630216c",
        ),
        "mutation.transport.ack.All" | "mutation.transport.ack.Claims" | "variant.baseline" => (
            Rule::Ack { start: 932 },
            "2797d52343e37699e829330f287cff31be79bbcea823f72a35998fd3858c1e43",
            "2797d52343e37699e829330f287cff31be79bbcea823f72a35998fd3858c1e43",
            "2797d52343e37699e829330f287cff31be79bbcea823f72a35998fd3858c1e43",
        ),
        "variant.incremental" => (
            Rule::Ack { start: 1287 },
            "e894fcdc5c6eb0e79990978e010b74a506c93e7b09ce199711a1ea7336b1b8b3",
            "e894fcdc5c6eb0e79990978e010b74a506c93e7b09ce199711a1ea7336b1b8b3",
            "e894fcdc5c6eb0e79990978e010b74a506c93e7b09ce199711a1ea7336b1b8b3",
        ),
        "variant.scratch" => (
            Rule::Capture,
            "76d173b6c1cce126524047a8fe0ce36fc399b9cfeecc6ed2d812a0d824c7d700",
            "e967f92adc460e274d2ee77cb3b085cdc2b2c50c71c31eb10dad4e0267cf4db0",
            "b99cd99859ab76383d2125636a79e366f024662d4850593b4c50eec5d9563246",
        ),
        _ => return Err(Rejection::Revision),
    })
}

/// Consumed only inside the fixed direct authorization control. No caller
/// can supply a permit digest or obtain an approved mutation from the control.
pub(in crate::candidate) struct Permit {
    before: Arc<Revision>,
    after: Arc<Revision>,
}

const BEFORE: &str = "0b68b2c2b876a1af03454fedd8c19457913c6a86563589417f5d0a167d72dcbc";
const AFTER: &str = "cc9a269af14a77a689b9d15f2ee6c068b8c6921c63c6cf1f2e6c47dc82d66bf4";

/// Require one decision of an authorization, and let the recorder see it.
fn gate(name: &'static str, ok: bool, reason: Rejection) -> ResultOf<()> {
    require(gated(name, ok), reason)
}
fn authored(input: &Snapshot) -> ResultOf<String> {
    let file = input.revision.files.get("a.faro");
    file.map(|file| file.text.clone())
        .ok_or(Rejection::Revision)
}

impl Permit {
    fn check(
        &self,
        proposal: &super::mutation::Proposal,
        base: &Snapshot,
        before: &Snapshot,
        after: &Snapshot,
        grants: &Grants,
    ) -> ResultOf<Revisions> {
        use super::mutation::Comparison;
        use crate::candidate::inspection::ClaimRequest;
        gated("some", true);
        gate(
            "permitId",
            proposal.id == "k2.lift.capture",
            Rejection::Context,
        )?;
        let full = *grants == Grants::uniform(Scope::Full);
        gate("uniformFull", full, Rejection::Authority)?;
        let context = proposal.origin == Comparison::Sensitivity
            && proposal.request == ClaimRequest::All
            && proposal.ordered == [Probe::new("A", "nc")];
        gate("permitContext", context, Rejection::Context)?;
        let same = base.revision == before.revision;
        gate("permitBase", same, Rejection::Revision)?;
        let triple = base.revision == self.before
            && before.revision == self.before
            && after.revision == self.after;
        gate("permitTriple", triple, Rejection::Revision)?;
        Ok((Rule::Capture, BEFORE, BEFORE, AFTER))
    }
}

impl super::mutation::Proposal {
    fn ordinary_revisions(&self) -> ResultOf<Revisions> {
        use super::mutation::Comparison;
        use crate::candidate::inspection::ClaimRequest;
        gated("none", true);
        let (origin, ordered) = match self.id {
            "variant.baseline" => (
                Comparison::WhatIf,
                vec![Probe::new("App::Orders", "broker_durable")],
            ),
            "variant.lift" => (Comparison::Sensitivity, vec![Probe::new("A", "nc")]),
            "variant.scratch" => (Comparison::WhatIf, vec![]),
            _ => (Comparison::Mutation, vec![]),
        };
        let request = if self.id == "mutation.transport.ack.Claims" {
            ClaimRequest::Claims(vec![Probe::new("App::Orders", "process_order")])
        } else {
            ClaimRequest::All
        };
        let context = self.origin == origin && self.ordered == ordered && self.request == request;
        gate("context", context, Rejection::Context)?;
        passed("lookup", revisions(self.id))
    }

    pub(super) fn validate_revisions(
        &self,
        base: &Snapshot,
        before: &Snapshot,
        after: &Snapshot,
        grants: &Grants,
    ) -> ResultOf<()> {
        let (rule, base_id, old_id, new_id) = match &self.permit {
            None => self.ordinary_revisions()?,
            Some(permit) => permit.check(self, base, before, after, grants)?,
        };
        let digests = rule == self.rule
            && base.revision.digest == base_id
            && before.revision.digest == old_id
            && after.revision.digest == new_id;
        gate("ruleDigests", digests, Rejection::Revision)?;
        if base.revision != before.revision {
            require(
                self.id == "variant.scratch"
                    && self.rule == Rule::Capture
                    && base.revision.files.len() == 1
                    && before.revision.files.len() == 1,
                Rejection::Revision,
            )?;
            let prior = &base
                .revision
                .files
                .get("a.faro")
                .ok_or(Rejection::Revision)?
                .text;
            let loose = prior.replacen("c.Hold.captures <= 1", "c.Hold.captures <= 2", 1);
            require(
                replacement(base, loose)?.revision == before.revision,
                Rejection::Revision,
            )?;
        }
        let expected = match self.rule {
            Rule::Ack { .. } => before.clone(),
            Rule::Source(edit) => passed("sourceEdit", edit.replace(before))?,
            Rule::Bounded => {
                let mut text = authored(before)?;
                require(
                    before.revision.files.len() == 1
                        && text.get(446..477) == Some(" discharges_if_active [Pending]"),
                    Rejection::Operand,
                )?;
                text.replace_range(446..477, "");
                replacement(before, text)?
            }
            Rule::Capture => {
                let mut text = passed("readBefore", authored(before))?;
                let operand = text.get(381..382) == Some("1");
                gate("editOperand", operand, Rejection::Operand)?;
                text.replace_range(381..382, "2");
                passed("replaceAfter", replacement(before, text))?
            }
        };
        let equal = expected.revision == after.revision;
        gate("afterEqual", equal, Rejection::Revision)
    }
}

use crate::check::e3::model::{
    CompiledFlow, CompiledSimpleTarget as Transfer, CompiledStepTarget as Next,
    CompiledTransitionKind, FlowModel, PortDef,
};
impl Edit {
    /// Validate every operand omitted by the structural comparison.
    pub(super) fn check_model(
        self,
        m: &FlowModel,
        f: &CompiledFlow,
        port: &PortDef,
        owner: &DeclId,
        changed: bool,
    ) -> ResultOf<()> {
        let steps = &f.steps;
        let names = || steps.iter().map(|s| s.name.as_str());
        let target = |label: &str| {
            single(steps.iter().enumerate().filter(|(_, s)| s.name == label))
                .map(|(i, _)| Transfer::Step(i))
        };
        let step = |label: &str| single(steps.iter().filter(|s| s.name == label));
        let valid = match self {
            Self::Skip | Self::Bypass => {
                let (label, _) = self.deleted().ok_or(Rejection::Site)?;
                let bypass = self == Self::Bypass;
                let suffix: &[&str] = if bypass { &["append", "done"] } else { &["b"] };
                if !changed {
                    let deleted = step(label)?;
                    require(
                        matches!(deleted.next, Next::Simple(Transfer::Step(1)))
                            && deleted.arg_bindings.is_empty()
                            && deleted.bind.is_none()
                            && deleted.on_env_err.is_empty()
                            && deleted.on_logic_err
                                == if bypass {
                                    BTreeMap::from([("'Duplicate'".into(), Transfer::Step(2))])
                                } else {
                                    BTreeMap::new()
                                }
                            && m.ports
                                .get(deleted.callee_port)
                                .is_some_and(|p| p.fqn == port.fqn),
                        Rejection::Operand,
                    )?;
                }
                names().eq((!changed)
                    .then_some(label)
                    .into_iter()
                    .chain(suffix.iter().copied()))
                    && if bypass && !changed {
                        matches!(port.logic_err.as_slice(),[(tag,None)] if tag=="'Duplicate'")
                    } else {
                        port.logic_err.is_empty()
                    }
            }
            Self::Unlock => {
                names().eq(["t", "w"])
                    && (if changed {
                        m.locks.is_empty()
                    } else {
                        matches!(m.locks.as_slice(),[l] if l.fqn==owner.kernel_key() && l.rank==1 && !l.reentrant)
                    })
                    && steps.iter().all(|s| {
                        if changed {
                            s.enclosing_lock_blocks.is_empty() && s.active_block_labels.is_empty()
                        } else {
                            s.enclosing_lock_blocks == [(0, 0)]
                                && s.active_block_labels == ["lock(gate)"]
                        }
                    })
            }
            Self::Move => {
                names().eq(["a", "b", "q"])
                    && matches!(f.tx_blocks.as_slice(),[t] if t.label=="t" && t.entry_step_idx==0)
                    && steps.iter().all(|s| {
                        if s.name == "q" && changed {
                            s.enclosing_tx.is_none() && s.active_block_labels.is_empty()
                        } else {
                            s.enclosing_tx == Some(0)
                                && s.active_block_labels == ["t:transaction(db)"]
                        }
                    })
            }
            Self::Decline => {
                let dest = target(if changed { "release" } else { "cleanup" })?;
                step("pay")?.on_logic_err == BTreeMap::from([("'CardDeclined'".into(), dest)])
            }
            Self::Pop => {
                matches!(m.obligations.as_slice(),[o] if o.fqn==owner.kernel_key())
                    && if changed {
                        port.discharges_on_ok.is_empty()
                    } else {
                        port.discharges_on_ok == [0]
                    }
            }
            Self::Blind => matches!(port.logic_err.as_slice(),[(tag,None)] if tag=="'Stale'"),
            Self::Confirm | Self::Remove => return self.check_receipt(m, port, owner, changed),
        };
        require(valid, Rejection::Operand)
    }

    fn check_receipt(
        self,
        m: &FlowModel,
        port: &PortDef,
        owner: &DeclId,
        changed: bool,
    ) -> ResultOf<()> {
        let receipt = || m.machines.iter().filter(|r| r.name == "Receipt");
        if changed && self == Self::Remove && m.invariants.is_empty() {
            return require(receipt().next().is_none(), Rejection::Operand);
        }
        let r = single(receipt())?;
        require(
            r.fqn == owner.kernel_key()
                && r.states == ["'Absent'", "'Sent'"]
                && r.initial == 0
                && r.counters.is_empty()
                && r.instances == 1,
            Rejection::Operand,
        )?;
        let valid = if changed && self == Self::Remove {
            r.transitions.is_empty()
        } else {
            let t = single(r.transitions.iter())?;
            t.name == "confirm"
                && t.site_name == "confirm#0"
                && t.from_mask == 1
                && matches!(&t.kind,CompiledTransitionKind::Normal{to,via_port,via_err:None,guard:None,deltas} if *to==(!changed).then_some(1)&&deltas.is_empty()&&m.ports.get(*via_port).is_some_and(|p|p.fqn==port.fqn))
        };
        require(valid, Rejection::Operand)
    }

    /// Calls, source lookups, and compiled policy joins have separate coordinates.
    pub(super) fn tables(self, before: &Reference, after: &Reference) -> ResultOf<()> {
        let mut calls = before.calls.clone();
        if let Some((step, port)) = self.deleted() {
            let id = single(before.calls.keys().filter(|id| id.name() == step))?;
            require(
                calls.remove(id).is_some_and(|p| p.name() == port),
                Rejection::Site,
            )?;
        }
        require(calls == after.calls, Rejection::Collateral)?;
        let (start, old, _) = self.change();
        let mut refs = BTreeMap::new();
        let mut removed = vec![];
        for (id, (expected, lookup, path, a, b)) in &before.references {
            require(path == "a.faro", Rejection::Site)?;
            if *a >= start
                && *b <= start + old.len()
                && !(self == Self::Move || self == Self::Unlock && *a >= 646)
            {
                let target = &lookup.settled().ok_or(Rejection::Site)?.target;
                removed.push(target.name());
                continue;
            }
            let mut key = id.clone();
            key.offset = self.offset(id.offset).ok_or(Rejection::Site)?;
            let row = (
                *expected,
                lookup.clone(),
                path.clone(),
                self.offset(*a).ok_or(Rejection::Site)?,
                self.offset(*b).ok_or(Rejection::Site)?,
            );
            require(refs.insert(key, row).is_none(), Rejection::Site)?;
        }
        let expected: &[&str] = match self {
            Self::Remove => &["finish"],
            Self::Bypass => &["claim"],
            Self::Unlock => &["gate"],
            Self::Skip => &["reserve"],
            Self::Pop => &["Frame"],
            Self::Blind => &["Version", "Version"],
            _ => &[],
        };
        require(
            removed == expected && refs == after.references,
            Rejection::Collateral,
        )?;
        require(
            before.directions.edit(self, &after.directions).is_some(),
            Rejection::Collateral,
        )
    }
}

/// Execute a direct control internally. Neither a permit nor a model or
/// admitted mutation can escape to the ordinary driver.
pub(in crate::candidate) fn direct_capture(
    template: Option<&crate::candidate::m10_tests::CaptureTemplate>,
    mut proposal: super::mutation::Proposal,
    before: &Snapshot,
    after: &Snapshot,
    grants: &Grants,
    omit: bool,
) -> ResultOf<()> {
    use crate::candidate::{
        binding::k2::tests::{Fault, at_edge},
        inspection::{COMPILES, EXPLORES, INVALID, SPAWN_ATTEMPTS, SPAWNS, UNAVAILABLE},
    };
    assert!(proposal.permit.is_none());
    if let Some(template) = template {
        let [a, b] = template.expected();
        assert_eq!(a.revision.digest, BEFORE);
        assert_eq!(b.revision.digest, AFTER);
        proposal.permit = Some(Permit {
            before: a.revision,
            after: b.revision,
        });
    }
    let counters = || {
        [
            SPAWN_ATTEMPTS.get(),
            SPAWNS.get(),
            COMPILES.get(),
            EXPLORES.get(),
        ]
    };
    let authorize = || {
        let start = counters();
        let result = match proposal.authorize(before, before, after, grants) {
            Ok((change, left, right)) => {
                for input in [&left, &right] {
                    assert_eq!(input.lifted.len(), 1);
                    assert!(
                        input
                            .lifted
                            .iter()
                            .all(|id| id.namespace == ["A"] && id.name() == "nc")
                    );
                }
                assert_eq!(change.site.trigger, "always");
                assert!(
                    matches!(&change.site.claim,Claim::Invariant(entry,id) if entry.name()=="f" && id.name()=="once")
                );
                assert!(
                    matches!(&change.site.target,Target::Delta{machine,member:2,counter,port} if
                    machine.name()=="Hold" && counter.name()=="captures" && port.name()=="charge")
                );
                Ok(())
            }
            Err(reason) => {
                assert_eq!(
                    crate::candidate::rejection_error(reason),
                    if reason == Rejection::Refused {
                        UNAVAILABLE
                    } else {
                        INVALID
                    }
                );
                Err(reason)
            }
        };
        assert_eq!(counters(), start);
        result
    };
    crate::candidate::binding::k2::tests::observe_capture(omit, || {
        if omit {
            at_edge(after, "a.faro", 855..898, 2, Fault::Omit, authorize)
        } else {
            authorize()
        }
    })
}

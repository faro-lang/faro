//! Entry-local ledgers. Rejected combinations consume work too.
use super::Reason;
pub const SLOTS: usize = 4096;
pub const FORMULAS: usize = 16384;
pub const QUERIES: usize = 65536;
pub const EXPANSION: usize = 4096;
pub const ENTRY: usize = 1_000_000;
pub const CAPS: [usize; 5] = [SLOTS, FORMULAS, QUERIES, EXPANSION, ENTRY];

/// Per-actor structural capacity, checked before allocating any of the
/// retained data. Transaction capacity is the peak of one live block.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Width {
    pub world: usize,
    pub key: usize,
    pub cursor: usize,
    pub origins: usize,
    pub staged: usize,
    pub snapshot: usize,
}
impl Width {
    pub(crate) fn total(self) -> usize {
        [
            self.world,
            self.key,
            self.cursor,
            self.origins,
            self.staged,
            self.snapshot,
        ]
        .into_iter()
        .fold(0, usize::saturating_add)
    }
    pub(crate) fn preflight(self) -> Result<usize, Reason> {
        let n = self.total();
        check("live_slots", n, SLOTS)?;
        Ok(n)
    }
}

/// Counts by the operation causing the primary debit. No secondary pass
/// may alter a counter, even if some other counter decreases by as much.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Branch {
    Descriptor,
    Timer,
    Crash,
    Acquire,
    Channel,
    Transfer,
    Group,
    Applied,
    Writer,
}
pub const BRANCHES: usize = 9;
pub type Balances = [usize; 6];
/// One admission segment, timer cursor or actor dispatch in execution order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub peer: super::DeclId,
    pub node: Option<usize>,
    pub actor: Option<usize>,
    pub start: Balances,
    pub finish: Balances,
    pub branches: [usize; BRANCHES],
}
/// Suffix includes the denied attempt. Position is interpreted against
/// the fixed table of the segment (descriptor, channel, input, arm, etc).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suffix {
    pub segment: usize,
    pub kind: &'static str,
    pub position: Vec<usize>,
    pub end: usize,
    pub reason: Reason,
    pub at: Balances,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryLedger {
    pub(crate) segments: Vec<Segment>,
    pub(crate) denied: Vec<Suffix>,
    pub(crate) validation_in: Balances,
    pub(crate) validation_out: Balances,
    /// Observed validation passes and any accidental second charge to
    /// the primary operation/query budget at their actual call boundary.
    pub validations: usize,
    pub recharged: usize,
    pub descriptors: usize,
    pub states: usize,
    pub limit: usize,
    /// Structural root, channel and branch combinations.
    pub combinations: usize,
    /// Additional typed candidates beyond the first on each channel.
    pub typed: usize,
    /// Per-actor prefix consumed by each seed cursor including rejected inputs.
    pub seed_prefixes: Vec<usize>,
    /// Charged descriptor ordinal, assignment, actor, first unpaid input
    /// and exact denied bound. The input ordinal resumes a dependent cursor.
    pub seed_stops: Vec<(usize, usize, usize, usize, Reason)>,
    pub seed_assignments: usize,
    /// (channel ordinal, input ordinal, result ordinal) at first excess.
    pub omitted_products: Vec<(usize, usize, usize)>,
    pub constructed: usize,
    /// Charged admission attempts that did not reach root construction.
    pub preflight: usize,
    /// Primary root constructions. A separate validation rebuild is not a new root.
    pub root_allocations: usize,
    pub duplicate_roots: usize,
    /// (initial configuration, first peer ordinal, count) remaining after first excess.
    pub remaining_descriptors: Vec<(usize, usize, usize)>,
    pub remaining: usize,
    pub frontier: usize,
    /// First through last omitted peer in the structurally ordered cursor,
    /// with the number of unbuilt families (including the first excess).
    pub omitted_families: Option<(super::DeclId, super::DeclId, usize)>,
}
pub const fn check(d: &'static str, n: usize, max: usize) -> Result<(), Reason> {
    if n > max {
        Err(Reason::ProofBudget(d, n as i128, max as i128))
    } else {
        Ok(())
    }
}
pub fn grant(depth: &mut u8) -> Result<(), Reason> {
    *depth = depth
        .checked_add(1)
        .ok_or(Reason::ProofBudget("lock_depth", 256, 255))?;
    Ok(())
}
impl EntryLedger {
    pub const fn new(limit: usize) -> Self {
        Self {
            segments: vec![],
            denied: vec![],
            validation_in: [0; 6],
            validation_out: [0; 6],
            validations: 0,
            recharged: 0,
            descriptors: 0,
            states: 0,
            limit,
            remaining: QUERIES,
            combinations: 0,
            typed: 0,
            seed_assignments: 0,
            seed_prefixes: vec![],
            seed_stops: vec![],
            omitted_products: vec![],
            constructed: 0,
            preflight: 0,
            root_allocations: 0,
            duplicate_roots: 0,
            remaining_descriptors: vec![],
            frontier: 0,
            omitted_families: None,
        }
    }
    pub(crate) fn balances(&self) -> Balances {
        [
            self.descriptors,
            self.combinations,
            self.typed,
            self.seed_assignments,
            self.states,
            QUERIES - self.remaining,
        ]
    }
    pub(crate) fn seal(&mut self) {
        let at = self.balances();
        if let Some(segment) = self.segments.last_mut() {
            segment.finish = at;
        }
    }
    pub(crate) fn begin(
        &mut self,
        peer: &super::DeclId,
        node: Option<usize>,
        actor: Option<usize>,
    ) {
        self.seal();
        self.segments.push(Segment {
            peer: peer.clone(),
            node,
            actor,
            start: self.balances(),
            finish: self.balances(),
            branches: [0; BRANCHES],
        });
    }
    pub(crate) fn deny(
        &mut self,
        kind: &'static str,
        position: &[usize],
        end: usize,
        reason: &Reason,
    ) {
        if self.segments.is_empty() {
            return;
        }
        assert!(position.last().is_some_and(|&i| i < end));
        self.denied.push(Suffix {
            segment: self.segments.len() - 1,
            kind,
            position: position.to_vec(),
            end,
            reason: reason.clone(),
            at: self.balances(),
        });
    }
    pub(crate) fn debit(&mut self, local: &mut usize, kind: Branch) -> Result<(), Reason> {
        self.charge(local)?;
        if let Some(current) = self.segments.last_mut() {
            current.branches[kind as usize] += 1;
        }
        Ok(())
    }
    /// Each primary attempt can induce a bounded number of independent
    /// checks (seed, candidate, record). The check may not consume work.
    pub(crate) fn validate<T>(&mut self, verify: impl FnOnce(&mut Self) -> T) -> T {
        assert!(self.validations < 3 * ENTRY);
        let at = self.balances();
        let value = verify(self);
        self.validations += 1;
        for (i, end) in self.balances().into_iter().enumerate() {
            self.validation_in[i] += at[i];
            self.validation_out[i] += end;
            if i != 0 {
                self.recharged += end.abs_diff(at[i]);
            }
        }
        value
    }

    /// Every attempted combination, including rejected roots and typed work.
    pub const fn total(&self) -> usize {
        self.combinations + self.typed + self.seed_assignments
    }
    /// Test the next unit before allocating a candidate. Replays use
    /// the identical cursor but never mutate the original ledger.
    pub fn reserve(local: usize, total: usize) -> Result<(), Reason> {
        check("operation", local + 1, EXPANSION)?;
        check("entry", total + 1, ENTRY)
    }
    pub fn descriptor(&mut self) -> Result<(), Reason> {
        self.debit(&mut 0, Branch::Descriptor)?;
        self.descriptors += 1;
        Ok(())
    }
    pub fn charge(&mut self, local: &mut usize) -> Result<(), Reason> {
        Self::reserve(*local, self.total())?;
        *local += 1;
        self.combinations += 1;
        Ok(())
    }
    pub fn typed(&mut self, local: &mut usize) -> Result<(), Reason> {
        Self::reserve(*local, self.total())?;
        *local += 1;
        self.typed += 1;
        Ok(())
    }
    pub fn seed(&mut self, local: &mut usize) -> Result<(), Reason> {
        Self::reserve(*local, self.total())?;
        *local += 1;
        self.seed_assignments += 1;
        Ok(())
    }
    pub const fn room(&self) -> Result<(), Reason> {
        check("max_states", self.states + 1, self.limit)
    }
}

/// Bounded, rightmost-first resource choices without a powerset allocation.
/// Enumeration alone carries no semantics for split effects.
pub struct Choices {
    bits: Vec<bool>,
    done: bool,
    local: usize,
}
impl Choices {
    pub fn new(width: usize) -> Result<Self, Reason> {
        product("live_slots", width, 1, SLOTS, |size| Self {
            bits: vec![false; size],
            done: false,
            local: 0,
        })
    }
    pub fn width(&self) -> usize {
        self.bits.len()
    }
    pub fn next<'a>(&'a mut self, work: &mut EntryLedger) -> Result<Option<&'a [bool]>, Reason> {
        if self.done {
            return Ok(None);
        }
        work.charge(&mut self.local)?;
        if self.local > 1 {
            for bit in self.bits.iter_mut().rev() {
                *bit = !*bit;
                if *bit {
                    break;
                }
            }
        }
        self.done = self.bits.iter().all(|b| *b);
        Ok(Some(&self.bits))
    }
}

/// Count live structural slots per actor, independent of how many exact
/// finite values an assignment represents. A record occupies its leaf slots.
pub fn width(v: &super::Value) -> usize {
    use super::Value;
    match v {
        Value::Record(r) => r.values().map(width).sum::<usize>().max(1),
        Value::Distinct(_, value) => width(value),
        _ => 1,
    }
}
pub fn world_width(world: &super::World) -> usize {
    world
        .inputs
        .values()
        .chain(world.locals.values())
        .map(width)
        .sum::<usize>()
        + tuple_width(&world.history)
        + tuple_width(&world.invocation)
}
pub fn actor_width(space: &super::values::Space) -> usize {
    space.iter().map(world_width).max().unwrap_or_default()
}
pub fn slots(actors: &[super::values::Space]) -> Result<(), Reason> {
    let total = actors.iter().map(actor_width).sum::<usize>();
    check("live_slots", total, SLOTS)
}

/// Execute a bounded construction only after all multiplicands are known to fit.
pub fn product<T>(
    dimension: &'static str,
    left: usize,
    right: usize,
    max: usize,
    build: impl FnOnce(usize) -> T,
) -> Result<T, Reason> {
    let n = left.checked_mul(right).ok_or_else(|| {
        Reason::ProofBudget(
            dimension,
            (left as i128)
                .checked_mul(right as i128)
                .unwrap_or(i128::MAX),
            max as i128,
        )
    })?;
    check(dimension, n, max)?;
    Ok(build(n))
}

/// Count structural slots before decoding any finite or symbolic values.
pub(super) fn measured<T>(
    prior: usize,
    projection: Result<Option<(T, usize)>, usize>,
) -> Result<(T, usize), Reason> {
    let (domain, width) = projection
        .map_err(|width| {
            Reason::ProofBudget(
                "live_slots",
                prior.saturating_add(width) as i128,
                SLOTS as i128,
            )
        })?
        .ok_or(super::values::THEORY)?;
    check("live_slots", prior.saturating_add(width), SLOTS)?;
    Ok((domain, width))
}

pub fn tuple_width(tuple: &super::values::Tuple) -> usize {
    tuple.values().map(width).fold(0, usize::saturating_add)
}
/// Effects retains a disjunction, so each concrete world's leaves are live.
pub fn worlds(actors: &[super::values::Space]) -> usize {
    actors
        .iter()
        .flatten()
        .map(world_width)
        .fold(0, usize::saturating_add)
}

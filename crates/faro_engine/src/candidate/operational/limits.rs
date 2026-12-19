//! Entry-local ledgers. Rejected combinations consume work too.
use super::Reason;
pub const SLOTS: usize = 4096;
pub const FORMULAS: usize = 16384;
pub const QUERIES: usize = 65536;
pub const EXPANSION: usize = 4096;
pub const ENTRY: usize = 1_000_000;
pub const CAPS: [usize; 5] = [SLOTS, FORMULAS, QUERIES, EXPANSION, ENTRY];

#[derive(Debug, Clone)]
pub struct EntryLedger {
    pub states: usize,
    pub limit: usize,
    /// Structural root, channel and branch combinations.
    pub combinations: usize,
    /// Additional typed candidates beyond the first on each channel.
    pub typed: usize,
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
impl EntryLedger {
    pub const fn new(limit: usize) -> Self {
        Self {
            states: 0,
            limit,
            remaining: QUERIES,
            combinations: 0,
            typed: 0,
            seed_assignments: 0,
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
    /// Every attempted combination, including rejected roots and typed work.
    pub const fn total(&self) -> usize {
        self.combinations + self.typed + self.seed_assignments
    }
    pub fn charge(&mut self, local: &mut usize) -> Result<(), Reason> {
        check("operation", *local + 1, EXPANSION)?;
        check("entry", self.total() + 1, ENTRY)?;
        *local += 1;
        self.combinations += 1;
        Ok(())
    }
    pub fn typed(&mut self, local: &mut usize) -> Result<(), Reason> {
        check("operation", *local + 1, EXPANSION)?;
        check("entry", self.total() + 1, ENTRY)?;
        *local += 1;
        self.typed += 1;
        Ok(())
    }
    pub fn seed(&mut self, local: &mut usize) -> Result<(), Reason> {
        check("operation", *local + 1, EXPANSION)?;
        check("entry", self.total() + 1, ENTRY)?;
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
        + world.history.len()
        + world.invocation.len()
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

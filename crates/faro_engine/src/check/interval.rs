//! AST-independent exact integer interval arithmetic (`[lo, hi]` over `Option<i128>`).

/// Exact integer interval `[lo, hi]` with open-ended bounds represented by `None` (`-inf` / `+inf`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interval {
    /// Inclusive lower bound (`None` = `-inf`).
    pub lo: Option<i128>,
    /// Inclusive upper bound (`None` = `+inf`).
    pub hi: Option<i128>,
}

impl Interval {
    /// Constructs an interval from optional inclusive lower and upper bounds.
    #[must_use]
    pub const fn new(lo: Option<i128>, hi: Option<i128>) -> Self {
        Self { lo, hi }
    }

    /// Returns the unbounded interval `(-inf, +inf)`.
    #[must_use]
    pub const fn unbounded() -> Self {
        Self { lo: None, hi: None }
    }

    /// Returns the singleton interval `[v, v]`.
    #[must_use]
    pub const fn point(v: i128) -> Self {
        Self {
            lo: Some(v),
            hi: Some(v),
        }
    }

    /// Returns `true` when this interval contains exactly one integer value.
    #[must_use]
    pub const fn is_const(self) -> bool {
        matches!((self.lo, self.hi), (Some(l), Some(h)) if l == h)
    }

    /// Returns `true` when `lo > hi`.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        matches!((self.lo, self.hi), (Some(l), Some(h)) if l > h)
    }

    /// Returns `true` when `0` lies inside this interval.
    #[must_use]
    pub const fn contains_zero(self) -> bool {
        let lo_le_zero = match self.lo {
            Some(l) => l <= 0,
            None => true,
        };
        let hi_ge_zero = match self.hi {
            Some(h) => h >= 0,
            None => true,
        };
        lo_le_zero && hi_ge_zero
    }

    /// Returns `true` when every integer in `self` is also contained in `other`.
    #[must_use]
    pub const fn is_subset_of(self, other: Self) -> bool {
        if self.is_empty() {
            return true;
        }
        let lo_ok = match (self.lo, other.lo) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some(a), Some(b)) => a >= b,
        };
        let hi_ok = match (self.hi, other.hi) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some(a), Some(b)) => a <= b,
        };
        lo_ok && hi_ok
    }

    /// Returns the intersection of two intervals (may be empty if disjoint).
    #[must_use]
    pub fn intersect(self, other: Self) -> Self {
        let lo = match (self.lo, other.lo) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        let hi = match (self.hi, other.hi) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        Self { lo, hi }
    }

    /// Returns the smallest interval containing both `self` and `other`.
    #[must_use]
    pub fn hull(self, other: Self) -> Self {
        let lo = match (self.lo, other.lo) {
            (Some(a), Some(b)) => Some(a.min(b)),
            _ => None,
        };
        let hi = match (self.hi, other.hi) {
            (Some(a), Some(b)) => Some(a.max(b)),
            _ => None,
        };
        Self { lo, hi }
    }
}

/// Formats an interval as `"lo..=hi"` using `"-inf"` / `"+inf"` for unbounded endpoints.
#[must_use]
pub fn fmt_interval(iv: Interval) -> String {
    let lo = iv.lo.map_or_else(|| "-inf".to_owned(), |v| v.to_string());
    let hi = iv.hi.map_or_else(|| "+inf".to_owned(), |v| v.to_string());
    format!("{lo}..={hi}")
}

//! Deterministic bounded assignment selection.
use super::paths::Error;

/// Requires prior feasibility. Each query also fixes all preceding slots.
/// # Errors
/// Invalid interval, arithmetic overflow or a failed feasibility check.
pub fn least(
    (mut lo, mut hi): (i64, i64),
    mut feasible: impl FnMut(i64) -> Result<bool, Error>,
) -> Result<i64, Error> {
    if lo > hi {
        return Err(Error::Missing);
    }
    while lo < hi {
        let middle = (i128::from(lo) + i128::from(hi)).div_euclid(2);
        let mid = i64::try_from(middle).map_err(|_| Error::Missing)?;
        if feasible(mid)? {
            hi = mid;
        } else {
            lo = mid.checked_add(1).ok_or(Error::Missing)?;
        }
    }
    Ok(lo)
}

/// Number equality classes locally per nominal type in structural order.
/// Validate the cardinality before constructing any representatives.
pub fn partition<T: Ord, V: Ord>(literals: &[(T, V)], capacity: usize) -> Option<Vec<usize>> {
    classes(literals.iter().map(|(owner, v)| (owner, v)), capacity)
        .map(|pair| pair.map(|(class, _)| class))
        .collect()
}

/// Preserve first-use order without materializing the uncharged suffix.
pub fn classes<T: Ord, V: Ord + Clone>(
    literals: impl Iterator<Item = (T, V)>,
    capacity: usize,
) -> impl Iterator<Item = Option<(usize, V)>> {
    use std::collections::BTreeMap;
    let mut classes: BTreeMap<T, BTreeMap<V, usize>> = BTreeMap::new();
    literals.map(move |(owner, value)| {
        let domain = classes.entry(owner).or_default();
        let next = domain.len();
        if let Some(&class) = domain.get(&value) {
            Some((class, value))
        } else if next < capacity {
            domain.insert(value.clone(), next);
            Some((next, value))
        } else {
            None
        }
    })
}

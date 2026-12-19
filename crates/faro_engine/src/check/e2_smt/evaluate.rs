//! Recheck arity and every bounded slot before exposing a candidate for
//! evaluation against the caller's original typed prefix.

pub fn bounded(bounds: &[(i64, i64)], values: &[i64]) -> bool {
    values.len() == bounds.len()
        && values
            .iter()
            .zip(bounds)
            .all(|(value, (lo, hi))| (lo..=hi).contains(&value))
}

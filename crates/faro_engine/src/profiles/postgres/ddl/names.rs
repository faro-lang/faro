//! Stable spelling of authorized identifiers and legacy constraint labels.
use crate::catalog::manifest::sha256_hex;
use crate::ddl_facts::NameCandidate;
use std::collections::{BTreeMap, BTreeSet};

/// Maximum UTF-8 byte length of a `PostgreSQL` identifier before SQL quoting.
const PG_MAX_IDENT_BYTES: usize = 63;

/// Bound long names at a character boundary and retain a stable hash.
pub(super) fn make_fk_constraint_name(
    table: &str,
    col: &str,
    ref_table: &str,
    ref_col: &str,
) -> String {
    let raw = format!("fk_{table}_{col}");
    if raw.len() <= PG_MAX_IDENT_BYTES {
        return raw;
    }
    let key = format!("{table}.{col}->{ref_table}.{ref_col}");
    let hash8 = &sha256_hex(key.as_bytes())[..8];
    let mut prefix = String::new();
    for ch in raw.chars() {
        if prefix.len() + ch.len_utf8() > PG_MAX_IDENT_BYTES - 9 {
            break;
        }
        prefix.push(ch);
    }
    format!("{prefix}_{hash8}")
}

/// Claim all names before replacing repeated identities.
pub(super) fn allocate(names: &[NameCandidate]) -> Vec<String> {
    let mut name_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for name in names {
        *name_counts.entry(name.schema.as_str()).or_insert(0) += 1;
    }
    let mut claimed_names: BTreeSet<String> = BTreeSet::new();

    names
        .iter()
        .map(
            |NameCandidate {
                 fqn,
                 namespace: ns,
                 schema,
             }| {
                let base = if name_counts.get(schema.as_str()).copied().unwrap_or(0) == 1 {
                    schema.clone()
                } else {
                    let ns_snake = ns.to_ascii_lowercase().replace("::", "_");
                    format!("{ns_snake}__{schema}")
                };
                let mut table_name = base.clone();
                if !claimed_names.insert(table_name.clone()) {
                    let hash6 = &sha256_hex(fqn.as_bytes())[..6];
                    table_name = format!("{base}_{hash6}");
                    let mut bump = 1usize;
                    while !claimed_names.insert(table_name.clone()) {
                        table_name = format!("{base}_{hash6}_{bump}");
                        bump += 1;
                    }
                }

                table_name
            },
        )
        .collect()
}

/// Shorten a domain after reserving every already legal spelling.
pub(super) fn bounded(raw: &[String]) -> BTreeMap<String, String> {
    claim(
        raw.iter().map(|name| {
            let fragment = if name.len() > PG_MAX_IDENT_BYTES {
                sha256_hex(name.as_bytes()).chars().take(8).collect()
            } else {
                String::new()
            };
            (name.as_str(), fragment)
        }),
        |_, _| {},
    )
}

/// Refit the entire suffix at each bump without splitting a code point.
fn candidate(raw: &str, fragment: &str, ordinal: usize) -> String {
    let bump = if ordinal == 0 {
        String::new()
    } else {
        format!("_{ordinal}")
    };
    let suffix = format!("_{fragment}{bump}");
    let cut = raw.floor_char_boundary(PG_MAX_IDENT_BYTES - 1 - suffix.len());
    format!("${}{suffix}", raw.get(..cut).unwrap_or_default())
}

/// Sorted, deduplicated claims. Once a group wins an ordinal every earlier
/// spelling stays occupied, even when two groups converge on later bumps.
/// At most `taken.len()` distinct candidates can be occupied.
fn claim<'a>(
    pairs: impl Iterator<Item = (&'a str, String)>,
    mut observe: impl FnMut(&str, usize),
) -> BTreeMap<String, String> {
    let ordered: BTreeMap<_, _> = pairs.collect();
    let mut result = BTreeMap::new();
    let mut taken = BTreeSet::new();
    for &name in ordered.keys().filter(|n| n.len() <= PG_MAX_IDENT_BYTES) {
        taken.insert(name.to_owned());
        result.insert(name.to_owned(), name.to_owned());
    }
    let mut cursors = BTreeMap::<String, usize>::new();
    for (name, fragment) in ordered
        .into_iter()
        .filter(|(n, _)| n.len() > PG_MAX_IDENT_BYTES)
    {
        let group = candidate(name, &fragment, 0);
        let start = cursors
            .get(&group)
            .and_then(|n| n.checked_add(1))
            .unwrap_or_default();
        for ordinal in start..=taken.len() {
            let value = candidate(name, &fragment, ordinal);
            observe(name, ordinal);
            if taken.insert(value.clone()) {
                result.insert(name.to_owned(), value);
                cursors.insert(group, ordinal);
                break;
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{NameCandidate, allocate, bounded, claim};

    #[test]
    fn bytes_and_legacy_suffix() {
        let short = "a".repeat(62);
        let limit = "a".repeat(63);
        let mixed = format!("{}{}", "a".repeat(52), "é".repeat(6));
        let utf = "é".repeat(32);
        let raw = [
            short.clone(),
            limit.clone(),
            mixed.clone(),
            utf.clone(),
            format!("{limit}x"),
            format!("{limit}y"),
        ];
        let map = bounded(&raw);
        assert_eq!(map[&short], short);
        assert_eq!(map[&limit], limit);
        assert_eq!(map[&mixed], format!("${}_78204eb0", "a".repeat(52)));
        assert_eq!(map[&utf], format!("${}_2e5152e6", "é".repeat(26)));
        for (end, hash) in [("x", "2e41c418"), ("y", "d296f001")] {
            assert_eq!(
                map[&format!("{limit}{end}")],
                format!("${}_{hash}", "a".repeat(53))
            );
        }
        let schema = "a".repeat(57);
        let name = NameCandidate {
            fqn: format!("A::db.{schema}"),
            namespace: "A".into(),
            schema: schema.clone(),
        };
        let raw = allocate(&[name.clone(), name]);
        let base = format!("a__{schema}");
        let collision = format!("{base}_af4ccc");
        assert_eq!(raw, [base.clone(), collision.clone()]);
        let map = bounded(&raw);
        assert_eq!(map[&base], base);
        assert_eq!(map[&collision], format!("$a__{}_2210b5f3", "a".repeat(50)));
    }

    #[test]
    fn converging_claims() {
        let p = "a".repeat(51);
        let mut keys = [
            ("bb", "x"),
            ("bb", "y"),
            ("bb", "z"),
            ("cc", "x"),
            ("cc", "y"),
            ("bb", "x"),
        ]
        .map(|(tail, c)| format!("{p}{tail}{}", c.repeat(11)));
        let expected = [
            "bb_deadbeef",
            "_deadbeef_1",
            "_deadbeef_2",
            "cc_deadbeef",
            "_deadbeef_3",
        ]
        .map(|s| format!("${p}{s}"));
        let probes = [(0, 0), (1, 1), (2, 2), (3, 0), (4, 1), (4, 2), (4, 3)]
            .map(|(i, o)| (keys[i].clone(), o));
        for _ in 0..2 {
            let mut trace = vec![];
            let map = claim(
                keys.iter().map(|name| (name.as_str(), "deadbeef".into())),
                |name, o| trace.push((name.to_owned(), o)),
            );
            assert_eq!(trace, probes);
            assert_eq!(map.into_values().collect::<Vec<_>>(), expected);
            keys.reverse();
        }
    }

    #[test]
    fn reserve_through_nine() {
        let raw = "a".repeat(64);
        let mut keys = vec![format!("${}_ffe054fe", "a".repeat(53))];
        keys.extend((1..=9).map(|i| format!("${}_ffe054fe_{i}", "a".repeat(51))));
        keys.push(raw.clone());
        for _ in 0..2 {
            let mut trace = vec![];
            let map = claim(
                keys.iter().map(|name| (name.as_str(), "ffe054fe".into())),
                |name, o| {
                    assert_eq!(name, raw);
                    trace.push(o);
                },
            );
            assert_eq!(trace, (0..=10).collect::<Vec<_>>());
            assert_eq!(map, bounded(&keys));
            assert_eq!(map[&raw], format!("${}_ffe054fe_10", "a".repeat(50)));
            assert_eq!(map.len(), 11);
            assert!(keys.iter().filter(|n| **n != raw).all(|n| &map[n] == n));
            keys.reverse();
        }
    }
}

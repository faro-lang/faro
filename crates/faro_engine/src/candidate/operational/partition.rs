//! Finite equality partitions. A free scalar may equal a literal or any live
//! scalar. Only one additional class per observable length region is needed.
//! Rebuild those choices after each slot so that two fresh slots can alias.
use super::{
    BTreeSet, Context, Domain, domains, limits,
    values::{Result, THEORY, Tuple, Value, World},
};
use faro_syntax::syntax::{lexer::unescape_str_lit, token::TokenKind};

#[derive(Default)]
pub(in crate::candidate) struct Partition {
    literals: Vec<Value>,
    bytes: BTreeSet<usize>,
    scalars: BTreeSet<usize>,
    binary: BTreeSet<usize>,
}
impl Partition {
    pub fn new(ctx: &Context<'_>) -> Self {
        let mut p = Self::default();
        for file in ctx.index.files {
            for token in &file.doc.source.tokens {
                if token.kind == TokenKind::StrLit {
                    p.literals.push(Value::Text(unescape_str_lit(&token.text)));
                }
            }
        }
        for id in ctx.declarations.ports.keys() {
            domains::observe_parameters(ctx, id, |d| p.observe(d));
            if let Some(result) = domains::output(ctx, id) {
                p.observe(&result);
            }
        }
        p
    }
    fn observe(&mut self, d: &Domain) {
        let (cuts, lo, hi) = match d {
            Domain::Record(fields) => {
                for (_, ty) in fields {
                    self.observe(ty);
                }
                return;
            }
            Domain::Distinct(_, inner) | Domain::Optional(inner) => return self.observe(inner),
            Domain::Text(a, b, true) => (&mut self.bytes, *a, *b),
            Domain::Text(a, b, false) => (&mut self.scalars, *a, *b),
            Domain::Bytes(a, b) => (&mut self.binary, *a, *b),
            _ => return,
        };
        cuts.insert(lo);
        if let Some(n) = hi.checked_add(1) {
            cuts.insert(n);
        }
    }

    fn representative(&self, d: &Domain, prior: &[Value], index: usize) -> Result<(Value, bool)> {
        let mut choices = vec![];
        let aliases = self
            .literals
            .iter()
            .chain(prior)
            .filter_map(|v| compatible(v, d).map(|value| (d, value)));
        for pair in crate::check::e2_smt::assignment::classes(aliases, index + 1) {
            let Some((class, value)) = pair else {
                // A distinct next alias exists. Keep it outside this charged digit.
                return Ok((choices.swap_remove(index), true));
            };
            if class == choices.len() {
                choices.push(value);
            }
        }
        match d {
            Domain::Opaque(_) | Domain::Distinct(..) if super::values::opaque(d) => {
                if index < choices.len() {
                    return Ok((choices.swap_remove(index), true));
                }
                let ids = choices
                    .iter()
                    .filter_map(|v| {
                        if let Value::Opaque(_, i) = v {
                            Some(*i)
                        } else {
                            None
                        }
                    })
                    .collect::<BTreeSet<_>>();
                let next = (0..=ids.len()).find(|i| !ids.contains(i)).ok_or(THEORY)?;
                Ok((Value::Opaque(d.clone(), next), false))
            }
            Domain::Bytes(a, b) => select(
                index,
                &choices,
                regions(&self.binary, *a, *b).map(Cell::Binary),
            ),
            Domain::Text(a, b, bytes) => {
                let (lo, hi) = if *bytes { (*a, *b) } else { (0, usize::MAX) };
                let (min, max) = if *bytes { (0, usize::MAX) } else { (*a, *b) };
                let cells = regions(&self.bytes, lo, hi).flat_map(|octets| {
                    regions(&self.scalars, min, max).map(move |chars| Cell::Text(octets, chars))
                });
                select(index, &choices, cells)
            }
            _ => Err(THEORY),
        }
    }
}

type Interval = (usize, usize);
enum Cell {
    Binary(Interval),
    Text(Interval, Interval),
}
impl Cell {
    // Look ahead at cardinalities only. Two bytes or two Unicode scalars
    // have more inhabitants than all 4096 possible known classes combined.
    fn open(&self, known: &[Value]) -> bool {
        match *self {
            Self::Binary((lo, hi)) => {
                if hi >= 2 {
                    return true;
                }
                let count = usize::from(lo == 0) + 256 * usize::from(hi == 1);
                known
                    .iter()
                    .filter(|v| matches!(v,Value::Bytes(b) if (lo..=hi).contains(&b.len())))
                    .count()
                    < count
            }
            Self::Text((lo, hi), (min, max)) => {
                let least = min.max(lo.div_ceil(4));
                let most = max.min(hi);
                if least > most {
                    return false;
                }
                if most >= 2 {
                    return true;
                }
                let mut count = usize::from(least == 0);
                if most == 1 {
                    for (n, capacity) in [(1, 128), (2, 1920), (3, 61440), (4, 1_048_576)] {
                        if (lo..=hi).contains(&n) {
                            count += capacity;
                        }
                    }
                }
                known.iter().filter(|v|matches!(v,Value::Text(s) if (lo..=hi).contains(&s.len()) && (min..=max).contains(&s.chars().count()))).count()<count
            }
        }
    }
}
/// Construct only this charged digit. A subsequent cell is a descriptor,
/// even when its first inhabitant would itself exceed the byte limit.
fn select(
    index: usize,
    known: &[Value],
    cells: impl Iterator<Item = Cell>,
) -> Result<(Value, bool)> {
    let mut available = cells.filter(|c| c.open(known));
    if let Some(value) = known.get(index) {
        return Ok((value.clone(), available.next().is_some()));
    }
    let item = available.nth(index - known.len()).ok_or(THEORY)?;
    let value = match item {
        Cell::Binary((lo, hi)) => fresh_bytes(lo, hi, known)?,
        Cell::Text(octets, chars) => fresh_text(octets, chars, known)?,
    }
    .ok_or(THEORY)?;
    Ok((value, available.next().is_some()))
}

fn compatible(v: &Value, d: &Domain) -> Option<Value> {
    if v.accepts(d) {
        return Some(v.clone());
    }
    if let Value::Opaque(source, i) = v {
        let payload = |d: &Domain| match d {
            Domain::Distinct(id, inner)
                if id.kind() == crate::candidate::identity::Kind::Schema =>
            {
                (**inner).clone()
            }
            _ => d.clone(),
        };
        if payload(source) == payload(d) {
            return Some(Value::Opaque(d.clone(), *i));
        }
    }
    None
}
fn regions(cuts: &BTreeSet<usize>, lo: usize, hi: usize) -> impl Iterator<Item = Interval> + '_ {
    cuts.range(lo..)
        .copied()
        .take_while(move |cut| *cut <= hi)
        .filter(move |cut| *cut > lo)
        .map(Some)
        .chain((lo <= hi).then_some(None))
        .scan(lo, move |start, cut| {
            let from = *start;
            let to = cut.map_or(hi, |n| {
                *start = n;
                n - 1
            });
            Some((from, to))
        })
}
pub(in crate::candidate) fn fresh_bytes(
    lo: usize,
    hi: usize,
    known: &[Value],
) -> Result<Option<Value>> {
    for n in lo..=hi {
        limits::check("value_bytes", n, limits::FORMULAS)?;
        for mut index in 0..=known.len() {
            let mut value = vec![0; n];
            for v in value.iter_mut().rev() {
                *v = index.to_le_bytes()[0];
                index /= 256;
                if index == 0 {
                    break;
                }
            }
            if index > 0 {
                break;
            }
            let value = Value::Bytes(value);
            if !known.contains(&value) {
                return Ok(Some(value));
            }
        }
    }
    Ok(None)
}
/// Enumerate scalar widths with an explicit stack. The only tiny UTF-8
/// regions are the empty string and fixed short strings. Never assume that
/// a region with a fixed byte count has enough distinct inhabitants.
fn fresh_text(
    (lo, hi): (usize, usize),
    (min, max): (usize, usize),
    known: &[Value],
) -> Result<Option<Value>> {
    let n = min.max(lo.div_ceil(4));
    for count in n..=max.min(hi) {
        limits::check("value_scalars", count, limits::FORMULAS)?;
        let mut text = String::new();
        let mut stack = vec![0u32];
        while !stack.is_empty() {
            let used = stack.len() - 1;
            if used == count {
                let v = Value::Text(text.clone());
                if !known.contains(&v) {
                    return Ok(Some(v));
                }
                stack.pop();
                text.pop();
                continue;
            }
            let rest = count - used - 1;
            let need = lo.saturating_sub(text.len() + 4 * rest);
            let next = stack.last_mut().ok_or(THEORY)?;
            *next = (*next).max(match need {
                0 | 1 => 0,
                2 => 0x80,
                3 => 0x800,
                4 => 0x10000,
                _ => 0x0011_0000,
            });
            if *next == 0xd800 {
                *next = 0xe000;
            }
            if let Some(ch) = char::from_u32(*next)
                && text.len() + ch.len_utf8() + rest <= hi
            {
                *next += 1;
                text.push(ch);
                stack.push(0);
            } else {
                stack.pop();
                text.pop();
            }
        }
    }
    Ok(None)
}

/// A rightmost-first dependent product. No tuple or output exists until the
/// caller has charged the next attempt. An optional absent skips its payload.
#[derive(Default)]
pub(in crate::candidate) struct Cursor {
    digits: Vec<(usize, usize)>,
    slot: usize,
    done: bool,
}
impl Cursor {
    pub const fn more(&self) -> bool {
        !self.done
    }
    fn digit(&mut self, size: usize) -> Result<usize> {
        if self.slot == self.digits.len() {
            self.digits.push((0, size));
        }
        let (n, len) = self.digits.get(self.slot).ok_or(THEORY)?;
        if *len != size || *n >= size {
            return Err(THEORY);
        }
        self.slot += 1;
        Ok(*n)
    }
    fn take(&mut self, p: &Partition, d: &Domain, known: &mut Vec<Value>) -> Result<Value> {
        Ok(match d {
            Domain::Void => Value::Void,
            Domain::Bool => Value::Bool(self.digit(2)? == 1),
            Domain::Tags(tags) => {
                Value::Tag(tags.get(self.digit(tags.len())?).ok_or(THEORY)?.clone())
            }
            Domain::Int(a, b) => {
                let len =
                    usize::try_from(i128::from(*b) - i128::from(*a) + 1).map_err(|_| THEORY)?;
                Value::Int(
                    i64::try_from(i128::from(*a) + self.digit(len)? as i128).map_err(|_| THEORY)?,
                )
            }
            Domain::Optional(inner) => {
                if self.digit(2)? == 0 {
                    Value::None
                } else {
                    self.take(p, inner, known)?
                }
            }
            Domain::Record(fields) => {
                let mut row = Tuple::new();
                for (name, field) in fields {
                    row.insert(name.clone(), self.take(p, field, known)?);
                }
                Value::Record(row)
            }
            Domain::Distinct(owner, inner) if !super::values::opaque(d) => {
                Value::Distinct(owner.clone(), Box::new(self.take(p, inner, known)?))
            }
            Domain::Instant(_) => return Err(THEORY),
            Domain::Bytes(..) | Domain::Text(..) | Domain::Opaque(_) | Domain::Distinct(..) => {
                let index = self.digits.get(self.slot).map_or(0, |digit| digit.0);
                let (v, more) = p.representative(d, known, index)?;
                let digit = (index, index + 1 + usize::from(more));
                if self.slot == self.digits.len() {
                    self.digits.push(digit);
                } else {
                    self.digits[self.slot] = digit;
                }
                self.slot += 1;
                known.push(v.clone());
                v
            }
        })
    }

    pub fn next(&mut self, p: &Partition, d: &Domain, w: &World) -> Result<Value> {
        if self.done {
            return Err(THEORY);
        }
        let mut known = vec![];
        let mut pending = w
            .inputs
            .values()
            .chain(w.locals.values())
            .collect::<Vec<_>>();
        pending.reverse();
        while let Some(v) = pending.pop() {
            match v {
                Value::Record(r) => pending.extend(r.values().rev()),
                Value::Distinct(_, v) => pending.push(v),
                Value::Opaque(..) | Value::Text(_) | Value::Bytes(_) => known.push(v.clone()),
                _ => {}
            }
        }
        self.slot = 0;
        let v = self.take(p, d, &mut known)?;
        self.done = true;
        while let Some((index, len)) = self.digits.pop() {
            if index + 1 < len {
                self.digits.push((index + 1, len));
                self.done = false;
                break;
            }
        }
        Ok(v)
    }
}

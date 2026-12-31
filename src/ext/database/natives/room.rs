//! The memory a statement and its rows take (DEC-778): the drivers copy what they are given and never
//! ask, so it is asked for here before they start.

use super::handles::{Binds, PosBind};
use crate::phstr::INLINE_CAP;
use crate::value::{alloc, HKey, Value};

/// What a text or bytes value takes outside its place.
fn outside(v: &Value) -> usize {
    match v {
        Value::Str(s) => s.len(),
        Value::Bytes(b) => b.len(),
        _ => 0,
    }
}

/// How often a driver and its library hold the text of a statement and the values bound to it at once,
/// and what each value takes besides.
pub(super) struct Copies {
    pub(super) sql: usize,
    /// What each `?` in the text takes besides, once it is a number and has its place, and what each `:name` does.
    pub(super) mark: usize,
    pub(super) name: usize,
    pub(super) values: usize,
    pub(super) place: usize,
    /// The most a driver puts in one packet, which grows by doubling and is then copied to be sent.
    pub(super) packet: usize,
}

impl Copies {
    /// What the `?` and `:name` of `sql` take.
    fn marks(&self, sql: &str) -> Result<usize, String> {
        if self.mark == 0 && self.name == 0 {
            return Ok(0);
        }
        let (mut marks, mut names) = (0, 0);
        for (i, b) in sql.bytes().enumerate() {
            marks += usize::from(b == b'?');
            let next = sql.as_bytes().get(i + 1);
            let named = next.is_some_and(|n| n.is_ascii_alphabetic() || *n == b'_');
            names += usize::from(b == b':' && named);
        }
        let marks = alloc::product(marks, self.mark)?;
        Ok(marks.saturating_add(alloc::product(names, self.name)?))
    }

    /// One request for a statement of `sql` bytes, whose marks take `marks`, and `values`.
    fn ask<'a>(
        &self,
        sql: usize,
        marks: usize,
        values: impl Iterator<Item = &'a Value>,
    ) -> Result<(), String> {
        let (mut count, mut bytes) = (0usize, 0usize);
        for v in values {
            count += 1;
            bytes = bytes.saturating_add(outside(v)); // the same text can be bound many times
        }
        let sql = alloc::product(sql, self.sql)?.saturating_add(marks);
        let values = alloc::product(bytes, self.values)?;
        let packets = bytes.min(self.packet).saturating_mul(4);
        let around = alloc::product(count, self.place)?.saturating_add(packets);
        alloc::admit::<u8>(sql.saturating_add(values).saturating_add(around))
    }

    /// Refuse `sql` with `binds` when the copies do not fit.
    pub(super) fn of_statement(&self, sql: &str, binds: &Binds) -> Result<(), String> {
        let marks = self.marks(sql)?;
        match binds {
            Binds::None => self.ask(sql.len(), marks, std::iter::empty()),
            Binds::Positional(all) => {
                let values = all.iter().flat_map(|b| match b {
                    PosBind::One(v) => std::slice::from_ref(v),
                    PosBind::List(vs) => vs.as_slice(),
                });
                self.ask(sql.len(), marks, values)
            }
            Binds::Named(pairs) => {
                let names: usize = pairs.iter().map(|(name, _)| name.len()).sum();
                let sql = sql.len().saturating_add(names);
                self.ask(sql, marks, pairs.iter().map(|(_, v)| v))
            }
        }
    }

    /// The same for `values` alone, bound to a statement that is prepared already.
    pub(super) fn of_values<'a>(
        &self,
        values: impl Iterator<Item = &'a Value>,
    ) -> Result<(), String> {
        self.ask(0, 0, values)
    }
}

/// Refuse a row of `cols` columns whose cells take `bytes` outside their places.
pub(super) fn row(cols: usize, bytes: usize) -> Result<(), String> {
    let places = alloc::product(cols, std::mem::size_of::<Option<(HKey, Value)>>())?;
    let long = cols.min(bytes / (INLINE_CAP + 1)); // the others take nothing outside their places
    let around = alloc::product(long, alloc::HEADERS)?.saturating_add(alloc::MAP);
    alloc::admit::<u8>(places.saturating_add(around).saturating_add(bytes))
}

/// The names of the columns, shared by all rows of a result.
pub(super) fn names<'a>(names: impl Iterator<Item = &'a str>) -> Result<Vec<HKey>, String> {
    let mut out = Vec::new();
    for name in names {
        alloc::admit::<u8>(name.len().saturating_add(alloc::HEADERS))?;
        alloc::push(&mut out, HKey::Str(name.into()))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name is a `:` before a letter or `_`, as the drivers read it; other colons take nothing.
    #[test]
    fn what_the_marks_of_a_statement_take() {
        let mut copies = Copies {
            sql: 1,
            mark: 10,
            name: 1000,
            values: 1,
            place: 1,
            packet: 0,
        };
        let sql = "SELECT ?, :a, :_b, x[1:2], '12:30', ?, :é, :";
        assert_eq!(copies.marks(sql), Ok(2 * 10 + 2 * 1000));
        copies.mark = usize::MAX;
        assert!(copies.marks(sql).is_err());
        (copies.mark, copies.name) = (0, 0);
        assert_eq!(copies.marks(sql), Ok(0));
    }
}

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
    /// What each `?` and each `:name` in the text takes besides, once it is a number and has its place.
    pub(super) mark: usize,
    pub(super) values: usize,
    pub(super) place: usize,
    /// The most a driver puts in one packet, which grows by doubling and is then copied to be sent.
    pub(super) packet: usize,
}

impl Copies {
    /// One request for a statement of `sql` bytes and `values`.
    fn ask<'a>(&self, sql: usize, values: impl Iterator<Item = &'a Value>) -> Result<(), String> {
        let (mut count, mut bytes) = (0usize, 0usize);
        for v in values {
            count += 1;
            bytes = bytes.saturating_add(outside(v)); // the same text can be bound many times
        }
        let sql = alloc::product(sql, self.sql)?;
        let values = alloc::product(bytes, self.values)?;
        let packets = bytes.min(self.packet).saturating_mul(4);
        let around = alloc::product(count, self.place)?.saturating_add(packets);
        alloc::admit::<u8>(sql.saturating_add(values).saturating_add(around))
    }

    /// Refuse `sql` with `binds` when the copies do not fit.
    pub(super) fn of_statement(&self, sql: &str, binds: &Binds) -> Result<(), String> {
        if self.mark > 0 {
            let marks = sql.bytes().filter(|b| matches!(b, b'?' | b':')).count();
            alloc::admit::<u8>(alloc::product(marks, self.mark)?)?;
        }
        match binds {
            Binds::None => self.ask(sql.len(), std::iter::empty()),
            Binds::Positional(all) => {
                let values = all.iter().flat_map(|b| match b {
                    PosBind::One(v) => std::slice::from_ref(v),
                    PosBind::List(vs) => vs.as_slice(),
                });
                self.ask(sql.len(), values)
            }
            Binds::Named(pairs) => {
                let names: usize = pairs.iter().map(|(name, _)| name.len()).sum();
                let sql = sql.len().saturating_add(names);
                self.ask(sql, pairs.iter().map(|(_, v)| v))
            }
        }
    }

    /// The same for `values` alone, bound to a statement that is prepared already.
    pub(super) fn of_values<'a>(
        &self,
        values: impl Iterator<Item = &'a Value>,
    ) -> Result<(), String> {
        self.ask(0, values)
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

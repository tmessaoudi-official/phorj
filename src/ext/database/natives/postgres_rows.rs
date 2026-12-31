//! The rows of a Postgres query, read one at a time and asked for before each is copied (DEC-778).

use super::postgres::pg_sql_err;
use super::postgres_sql::pg_row_to_map;
use super::room;
use crate::phstr::INLINE_CAP;
use crate::value::{alloc, HKey, Value};
use postgres::fallible_iterator::FallibleIterator;
use postgres::types::{FromSql, Kind, Type};
use postgres::{Row, RowIter};
use std::error::Error;

/// What one element of an array takes while it is read: as the driver gives it, its text, as a value.
const ELEMENT: usize =
    std::mem::size_of::<Option<String>>() + (INLINE_CAP + 10) + std::mem::size_of::<Value>();

/// A cell as it came.
struct Raw<'a>(&'a [u8]);

impl<'a> FromSql<'a> for Raw<'a> {
    fn from_sql(_: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn Error + Sync + Send>> {
        Ok(Raw(raw))
    }

    fn accepts(_: &Type) -> bool {
        true
    }
}

/// How many elements an array cell says it has. The driver makes room for that many before it reads one.
fn elements(raw: &[u8]) -> usize {
    let word = |at: usize| {
        let bytes = raw.get(at..at + 4)?.try_into().ok()?;
        usize::try_from(i32::from_be_bytes(bytes)).ok()
    };
    // The number of dimensions, two words, then the length and the first index of each.
    let dimensions = word(0).unwrap_or(0).min(raw.len() / 8);
    (0..dimensions)
        .map(|d| word(12 + 8 * d).unwrap_or(0))
        .fold(usize::from(dimensions > 0), usize::saturating_mul)
}

/// What the arrays of `row` take besides their bytes.
fn arrays(row: &Row) -> usize {
    let columns = row.columns().iter().enumerate();
    let arrays = columns.filter(|(_, col)| matches!(col.type_().kind(), Kind::Array(_)));
    arrays
        .filter_map(|(i, _)| row.try_get::<_, Option<Raw>>(i).ok().flatten())
        .map(|Raw(cell)| {
            let count = elements(cell);
            let long = count.min(cell.len() / (INLINE_CAP + 1));
            let texts = long.saturating_mul(alloc::HEADERS);
            count.saturating_mul(ELEMENT).saturating_add(texts)
        })
        .fold(0, usize::saturating_add)
}

/// The rows as `Row` values. A program can go on after a value it cannot have, so the rows that are left are
/// read then: until its last row is read, a statement keeps its locks on the server.
pub(super) fn collect(mut rows: RowIter, names: &[HKey]) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    while let Some(row) = rows.next().map_err(pg_sql_err)? {
        let bytes = row.raw_size_bytes().saturating_add(arrays(&row));
        room::row(names.len(), bytes)?;
        match pg_row_to_map(&row, names) {
            Ok(value) => alloc::push(&mut out, value)?,
            Err(refused) => {
                while rows.next().map_err(pg_sql_err)?.is_some() {}
                return Err(refused);
            }
        }
    }
    Ok(out)
}

/// The first row; the others are read too, since a statement can still fail at one of them.
pub(super) fn first(mut rows: RowIter) -> Result<Option<Row>, String> {
    let first = rows.next().map_err(pg_sql_err)?;
    if let Some(row) = &first {
        room::row(row.len(), row.raw_size_bytes().saturating_add(arrays(row)))?;
    }
    while rows.next().map_err(pg_sql_err)?.is_some() {}
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::elements;

    /// An array as the server sends it: its dimensions, then `rest`.
    fn array(dimensions: &[i32], rest: &[u8]) -> Vec<u8> {
        let count = i32::try_from(dimensions.len()).expect("few dimensions");
        let mut words = vec![count, 0, 23];
        words.extend(dimensions.iter().flat_map(|&len| [len, 1]));
        let mut raw: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
        raw.extend_from_slice(rest);
        raw
    }

    #[test]
    fn the_elements_an_array_says_it_has() {
        assert_eq!(elements(&array(&[], &[])), 0);
        assert_eq!(elements(&array(&[3], &[0; 24])), 3);
        assert_eq!(elements(&array(&[2, 5], &[0; 80])), 10);
        // A server can claim more than it sends.
        assert_eq!(elements(&array(&[i32::MAX], &[])), 0x7fff_ffff);
        assert_eq!(elements(&array(&[-1], &[])), 0);
        assert_eq!(elements(&[]), 0);
        assert_eq!(elements(&[0x7f, 0xff, 0xff, 0xff]), 0);
    }
}

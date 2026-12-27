//! The constants of a compiled graph: the strings it pins in every run's context, and the constant maps
//! and lists it reads by a key, laid out as tables of words the compiled code owns.
//!
//! A constant table never moves, never changes and belongs to no context, so its operand is an identity
//! known at compile time ([`Kind::ConstTable`]) and an element read is one load behind a bounds check (or
//! a short probe). A key that is missing leaves by code 5: the VM runs the call again and raises the fault.
//!
//! A string is a key by its [`text_word`]: the keys of every table are among the strings each run pins, in
//! the same places, so equal words are equal texts.

use super::*;
use crate::phstr::PhStr;
use crate::value::HKey;
use std::collections::HashMap;

/// What the elements of a constant table are.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::jit) enum Elem {
    Int,
    Float,
    Bool,
    Str,
}

impl Elem {
    fn of(v: &Value) -> Option<Elem> {
        match v {
            Value::Int(_) => Some(Elem::Int),
            Value::Float(_) => Some(Elem::Float),
            Value::Bool(_) => Some(Elem::Bool),
            Value::Str(_) => Some(Elem::Str),
            _ => None,
        }
    }

    /// The kind of an element read: a string is the pinned handle of its constant.
    pub(in crate::jit) fn kind(self) -> Kind {
        match self {
            Elem::Int => Kind::Int,
            Elem::Float => Kind::Float,
            Elem::Bool => Kind::Bool,
            Elem::Str => Kind::Str(Own::ConstBorrow),
        }
    }
}

/// Which constant a [`Kind::ConstTable`] is: constant `konst` of function `func`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::jit) struct TableRef {
    func: usize,
    konst: usize,
    pub(in crate::jit) elem: Elem,
    /// Its keys are strings.
    pub(in crate::jit) by_text: bool,
}

impl TableRef {
    /// Is an operand of kind `key` a key of this table?
    fn takes(self, key: Kind) -> bool {
        match key {
            Kind::Str(_) => self.by_text,
            Kind::Int | Kind::Bool => !self.by_text,
            _ => false,
        }
    }
}

/// A key of a constant map or list.
enum Key<'a> {
    Word(i64),
    Text(&'a PhStr),
}

/// The word a table finds the string pinned as handle `h` by: never 0, which is the word of a string no
/// constant is.
pub(in crate::jit) fn text_word(h: i64) -> i64 {
    if h & UB_TAG_SLOT != 0 {
        (h & UB_IDX_MASK) + 1 // the canon word of its slot
    } else {
        -h - 1
    }
}

/// The kind of constant `konst` of function `func`; `None` = the VM runs the function.
pub(in crate::jit) fn const_kind(func: usize, konst: usize, v: &Value) -> Option<Kind> {
    Some(match v {
        Value::Int(_) => Kind::Int,
        Value::Float(_) => Kind::Float,
        Value::Bool(_) => Kind::Bool,
        Value::Str(_) => Kind::Str(Own::ConstBorrow),
        Value::Null => Kind::NullMark,
        _ => {
            let entries = entries(v)?;
            let (key, first) = entries.first()?;
            let (elem, by_text) = (Elem::of(first)?, matches!(key, Key::Text(_)));
            if entries.iter().any(|(_, v)| Elem::of(v) != Some(elem)) {
                return None;
            }
            Kind::ConstTable(TableRef {
                func,
                konst,
                elem,
                by_text,
            })
        }
    })
}

/// The keys of a list or of a map, each with its value.
fn entries(v: &Value) -> Option<Vec<(Key<'_>, &Value)>> {
    Some(match v {
        Value::List(items) => (0..).map(Key::Word).zip(items.iter()).collect(),
        Value::Map(map) => map
            .iter()
            .map(|(k, v)| match k {
                HKey::Int(k) => (Key::Word(*k), v),
                HKey::Bool(k) => (Key::Word(i64::from(*k)), v),
                HKey::Str(k) => (Key::Text(k), v),
            })
            .collect(),
        _ => return None,
    })
}

/// The strings of a constant: itself, or the keys of a table, then its values.
fn texts(v: &Value) -> Vec<Value> {
    let entries = entries(v).unwrap_or_default();
    let keys = entries.iter().filter_map(|(k, _)| match k {
        Key::Text(k) => Some(Value::Str((*k).clone())),
        Key::Word(_) => None,
    });
    let values = std::iter::once(v).chain(entries.iter().map(|e| e.1));
    let values = values.filter(|v| matches!(v, Value::Str(_))).cloned();
    keys.chain(values).collect()
}

/// How the words of a table are found.
#[derive(Clone, Copy)]
pub(in crate::jit) enum Layout {
    /// The keys are `min..min + len`: the values alone, in key order.
    Dense { min: i64, len: i64 },
    /// `(key, value)` pairs, a power of two of them and at most half used, probed one after the other from
    /// the top bits of `key * MIX`. `empty` marks an unused pair and is the key of none.
    Probed { empty: i64, shift: u32 },
}

/// 2^64 divided by the golden ratio: spreads neighbouring keys over the top bits.
pub(in crate::jit) const MIX: i64 = 0x9E37_79B9_7F4A_7C15_u64 as i64;

/// The table of `entries`, whose keys all differ.
fn lay_out(mut entries: Vec<(i64, i64)>) -> (Layout, Vec<i64>) {
    entries.sort_unstable();
    let (min, max) = (entries[0].0, entries[entries.len() - 1].0);
    let len = entries.len();
    if max.wrapping_sub(min) == len as i64 - 1 {
        let words = entries.into_iter().map(|(_, value)| value).collect();
        let len = len as i64;
        return (Layout::Dense { min, len }, words);
    }
    let used = |key| entries.binary_search_by_key(&key, |e| e.0).is_ok();
    let empty = (0..).find(|key| !used(*key)).unwrap_or(i64::MAX);
    let size = (2 * len).next_power_of_two();
    let shift = 64 - size.trailing_zeros();
    let mut words = [empty, 0].repeat(size);
    for (key, value) in &entries {
        let mut at = (key.wrapping_mul(MIX) as u64 >> shift) as usize;
        while words[2 * at] != empty {
            at = (at + 1) % size;
        }
        words[2 * at] = *key;
        words[2 * at + 1] = *value;
    }
    (Layout::Probed { empty, shift }, words)
}

/// The constants of the functions of a graph.
#[derive(Default)]
pub(in crate::jit) struct ConstPool {
    /// The strings every run's context pins, in handle order.
    pub(in crate::jit) strings: Vec<Value>,
    /// The words of the tables. The compiled code holds their addresses, so they live as long as it does.
    pub(in crate::jit) words: Vec<Box<[i64]>>,
    handles: HashMap<(usize, usize), i64>,
    tables: HashMap<(usize, usize), (Layout, usize)>,
}

impl ConstPool {
    /// The constants the functions `order` reach, each string and each table once.
    pub(in crate::jit) fn of(
        program: &BytecodeProgram,
        order: &[usize],
    ) -> Result<ConstPool, JitError> {
        let mut pool = ConstPool::default();
        let mut positions: HashMap<String, usize> = HashMap::new();
        let mut used: Vec<((usize, usize), &Value)> = Vec::new();
        for &func in order {
            let chunk = &program.functions[func].chunk;
            let reach = reachable(&chunk.code);
            for (ip, op) in chunk.code.iter().enumerate() {
                let Op::Const(konst) = op else { continue };
                let Some(v) = chunk.consts.get(*konst).filter(|_| reach[ip]) else {
                    continue;
                };
                for s in texts(v) {
                    if let Value::Str(text) = &s {
                        positions.entry(text.to_string()).or_insert_with(|| {
                            pool.strings.push(s.clone());
                            pool.strings.len() - 1
                        });
                    }
                }
                used.push(((func, *konst), v));
            }
        }
        // Each short string is pinned in its own arena slot for the whole run, so a graph with more of them
        // than the arena holds indexed past its end (JIT-STRCONST-SLOT-PANIC, deep review 2026-12-09). At
        // least half the arena is kept for the strings of the run.
        let short = |v: &&Value| matches!(v, Value::Str(s) if s.len() <= crate::phstr::INLINE_CAP);
        let short = pool.strings.iter().filter(short).count();
        if short > UB_SLOT_CAP / 8 {
            return Err(JitError::Unsupported(format!(
                "unboxed: {short} short string constants exceed the arena budget ({})",
                UB_SLOT_CAP / 8
            )));
        }
        // `UbCtx::new` pins the strings of a run in this same order.
        let handles = UbCtx::const_compile_handles(&pool.strings);
        let word = |v: &Value| match v {
            Value::Int(n) => *n,
            Value::Bool(b) => i64::from(*b),
            Value::Float(f) => f.to_bits() as i64,
            Value::Str(s) => handles[positions[&**s]],
            _ => 0,
        };
        let mut laid: HashMap<Vec<(i64, i64)>, (Layout, usize)> = HashMap::new();
        for (at, v) in used {
            if let Value::Str(_) = v {
                pool.handles.insert(at, word(v));
            } else if let Some(Kind::ConstTable(_)) = const_kind(at.0, at.1, v) {
                let entries = entries(v).unwrap_or_default();
                let entries = entries.into_iter().map(|(key, v)| match key {
                    Key::Word(key) => (key, word(v)),
                    Key::Text(key) => (text_word(handles[positions[&**key]]), word(v)),
                });
                let entries: Vec<_> = entries.collect();
                let table = *laid.entry(entries).or_insert_with_key(|entries| {
                    let (layout, words) = lay_out(entries.clone());
                    pool.words.push(words.into_boxed_slice());
                    (layout, pool.words.len() - 1)
                });
                pool.tables.insert(at, table);
            }
        }
        Ok(pool)
    }

    /// How to read table `t`, and where its words are.
    pub(in crate::jit) fn table(&self, t: TableRef) -> Result<(Layout, i64), JitError> {
        let (layout, at) = *self
            .tables
            .get(&(t.func, t.konst))
            .ok_or_else(|| JitError::Codegen("unboxed: a constant table is not laid out".into()))?;
        Ok((layout, self.words[at].as_ptr() as i64))
    }

    /// The word and the kind native code holds constant `konst` of `func` by. A float has none: it lives in
    /// a register of its own.
    pub(in crate::jit) fn word(&self, func: usize, konst: usize, v: &Value) -> Option<(i64, Kind)> {
        let word = match v {
            Value::Int(n) => *n,
            Value::Bool(b) => i64::from(*b),
            Value::Str(_) => *self.handles.get(&(func, konst))?,
            Value::Float(_) => return None,
            _ => 0,
        };
        Some((word, const_kind(func, konst, v)?))
    }
}

/// The table and the key of `table[key]` or `Map.has(table, key)`, when those are the two top operands.
pub(in crate::jit) fn operands(kinds: &[Kind]) -> Option<TableRef> {
    match kinds {
        [.., Kind::ConstTable(t), key] if t.takes(*key) => Some(*t),
        _ => None,
    }
}

/// `table[key]`, or `Map.has(table, key)` when `has`: its effect on the kinds. `false` = not of a constant
/// table.
pub(in crate::jit) fn admit_const_read(kinds: &mut Vec<Kind>, has: bool) -> bool {
    let Some(t) = operands(kinds) else {
        return false;
    };
    kinds.truncate(kinds.len() - 2);
    kinds.push(if has { Kind::Bool } else { t.elem.kind() });
    true
}

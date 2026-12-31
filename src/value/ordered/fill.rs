//! Entries for a map of a few, written where they stay.

use super::{HKey, ValueMap, SCAN_LIMIT};
use crate::phstr::{PhStr, INLINE_CAP};
use crate::value::place::{give, shift};
use crate::value::{alloc, Value};

impl<V> ValueMap<V> {
    /// No entry any more, but the room for a few. `false`: it had room for many, which is not worth keeping.
    pub(crate) fn emptied(&mut self) -> bool {
        self.slots.clear();
        self.live = 0;
        self.index.take();
        self.keyed.take();
        self.slots.capacity() <= SCAN_LIMIT
    }
}

impl ValueMap<Value> {
    /// As [`ValueMap::insert`], for a key that is this text. The caller has asked for the memory of a long one.
    #[inline]
    pub fn insert_text(&mut self, key: &str, v: Value) -> Result<(), String> {
        if key.len() > INLINE_CAP || !self.is_open() {
            return self.insert(HKey::Str(PhStr::new(key)), v).map(|_| ());
        }
        match self.scan_text(key.as_bytes()) {
            Some(at) => self.set_at(at, v),
            None => {
                let (k, to) = self.new_entry();
                *k = HKey::Str(PhStr::new(key));
                give(to, v);
            }
        }
        Ok(())
    }

    /// As [`ValueMap::insert`], for an entry that lies elsewhere and is of no use there afterwards.
    #[inline]
    pub fn insert_from(&mut self, k: &mut Value, v: &mut Value) -> Result<(), String> {
        if let (Value::Str(text @ PhStr::Heap(_)), true) = (&*k, self.is_open()) {
            if let Some(at) = self.scan_text(text.as_bytes()) {
                self.set_at(at, std::mem::replace(v, Value::Unit));
                return Ok(());
            }
            let (key, to) = self.new_entry();
            if let Value::Str(PhStr::Heap(text)) = std::mem::replace(k, Value::Unit) {
                *key = HKey::Str(PhStr::Heap(text));
            }
            shift(to, v);
            return Ok(());
        }
        let key = match std::mem::replace(k, Value::Unit) {
            Value::Str(s) => HKey::Str(s),
            k => {
                HKey::from_value(&k).ok_or_else(|| format!("invalid map key: {}", k.type_name()))?
            }
        };
        let v = std::mem::replace(v, Value::Unit);
        self.insert(key, v).map(|_| ())
    }

    /// The value of one more entry, last, whose key is this short text, for the caller to fill. `None`: the key is there,
    /// or the entry needs a table or memory.
    #[cfg(feature = "json")]
    #[inline(always)]
    pub(crate) fn new_text(&mut self, key: &str) -> Option<&mut Value> {
        if !self.is_open() || self.scan_text(key.as_bytes()).is_some() {
            return None;
        }
        let (k, to) = self.new_entry();
        *k = HKey::Str(PhStr::new(key));
        Some(to)
    }

    /// The value of the key that is this text, and whether the key is new: then the value is nothing yet, for the caller
    /// to fill. The caller has asked for the memory of a long text.
    #[inline]
    pub fn text_entry(&mut self, key: &str) -> Result<(&mut Value, bool), String> {
        if key.len() > INLINE_CAP || !self.is_plain() {
            return self.entry(HKey::Str(PhStr::new(key)));
        }
        if let Some(at) = self.scan_text(key.as_bytes()) {
            return Ok((self.value_at(at), false));
        }
        if self.slots.len() == self.slots.capacity() {
            let more = if self.slots.is_empty() { 4 } else { 1 };
            alloc::reserve(&mut self.slots, more)?;
        }
        let (k, to) = self.new_entry();
        *k = HKey::Str(PhStr::short(key));
        Ok((to, true))
    }

    /// [`Self::text_entry`] for any key.
    pub fn entry(&mut self, key: HKey) -> Result<(&mut Value, bool), String> {
        if let Some(at) = self.position(&key)? {
            return Ok((self.value_at(at), false));
        }
        self.insert_new(key, Value::Unit)?;
        let last = self.slots.len() - 1;
        Ok((self.value_at(last), true))
    }

    #[inline]
    fn value_at(&mut self, at: usize) -> &mut Value {
        match &mut self.slots[at] {
            Some((_, v)) => v,
            None => unreachable!("a key was found in a hole"),
        }
    }

    /// Whether one more entry needs no table and no memory.
    #[inline]
    fn is_open(&self) -> bool {
        self.slots.len() < self.slots.capacity() && self.is_plain()
    }

    /// Whether one more entry needs no table.
    #[inline]
    fn is_plain(&self) -> bool {
        self.slots.len() < SCAN_LIMIT && self.index.get().is_none() && self.keyed.get().is_none()
    }

    #[inline]
    fn set_at(&mut self, at: usize, v: Value) {
        if let Some((_, held)) = &mut self.slots[at] {
            *held = v;
        }
    }

    /// One more entry, last, for the caller to fill.
    #[inline(always)]
    pub(crate) fn new_entry(&mut self) -> (&mut HKey, &mut Value) {
        self.live += 1;
        self.slots
            .extend((0..1).map(|_| Some((HKey::Int(0), Value::Unit))));
        match self.slots.last_mut() {
            Some(Some((k, v))) => (k, v),
            _ => unreachable!("an entry was added"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYS: [&str; 14] = [
        "a",
        "b",
        "",
        "a",
        "é",
        "twenty-two bytes, just",
        "one more than twenty-two",
        "c",
        "b",
        "d",
        "e",
        "f",
        "g",
        "one more than twenty-two",
    ];

    fn told(m: &ValueMap<Value>) -> String {
        let found = KEYS.map(|k| format!("{:?}", m.get(&HKey::Str(k.into())).expect("room")));
        format!("{} {:?} {found:?}", m.len(), m.iter().collect::<Vec<_>>())
    }

    /// Each way to add an entry leaves the map that `insert` does, for a new key, one that is there, and past the
    /// number of entries that are found without a table.
    #[test]
    fn every_way_in_makes_the_same_map() {
        for room in [0, 3, 32] {
            let mut maps: [ValueMap<Value>; 5] =
                std::array::from_fn(|_| ValueMap::with_room(room).expect("room"));
            for (i, key) in KEYS.iter().enumerate() {
                let v = || Value::Int(i as i64);
                let [plain, text, from, entry, any] = &mut maps;
                plain.insert(HKey::Str(PhStr::new(key)), v()).expect("room");
                text.insert_text(key, v()).expect("room");
                let literal = if i % 2 == 0 {
                    PhStr::literal(key)
                } else {
                    PhStr::new(key)
                };
                let (mut k, mut given) = (Value::Str(literal), v());
                from.insert_from(&mut k, &mut given).expect("room");
                let is_new = KEYS[..i].iter().all(|k| k != key);
                for (held, new) in [
                    entry.text_entry(key).expect("room"),
                    any.entry(HKey::Str(PhStr::new(key))).expect("room"),
                ] {
                    assert_eq!(new, is_new, "{room} {i}");
                    assert_eq!(matches!(held, Value::Unit), new, "{room} {i}");
                    *held = v();
                }
                assert_eq!(told(entry), told(plain), "{room} {i}");
                assert_eq!(told(any), told(plain), "{room} {i}");
                assert_eq!(told(text), told(plain), "{room} {i}");
                assert_eq!(told(from), told(plain), "{room} {i}");
            }
        }
    }

    #[test]
    fn an_emptied_map_is_a_new_one() {
        for n in [0, 1, 8, 9, 40] {
            let mut m = ValueMap::default();
            for i in 0..n {
                m.insert(HKey::Int(i), Value::Int(i)).expect("room");
            }
            assert!(m.remove(&HKey::Int(0)).expect("room").is_some() == (n > 0));
            assert_eq!(m.emptied(), n <= 8, "{n}");
            assert_eq!((m.len(), m.iter().count()), (0, 0));
            for i in (0..n).rev() {
                assert!(m.get(&HKey::Int(i)).expect("room").is_none(), "{i} of {n}");
                m.insert(HKey::Int(i), Value::Int(-i)).expect("room");
            }
            let kept: Vec<_> = m.iter().map(|(k, _)| format!("{k:?}")).collect();
            let want = (0..n).rev().map(|i| format!("{:?}", HKey::Int(i)));
            assert_eq!(kept, want.collect::<Vec<_>>());
        }
    }

    #[cfg(feature = "json")]
    #[test]
    fn a_place_is_given_only_for_a_new_key_with_room() {
        let mut m: ValueMap<Value> = ValueMap::with_room(2).expect("room");
        *m.new_text("a").expect("a new key") = Value::Int(1);
        assert!(m.new_text("a").is_none(), "there already");
        *m.new_text("b").expect("a new key") = Value::Int(2);
        let full = m.slots.len() == m.slots.capacity();
        assert_eq!(m.new_text("c").is_none(), full);
        assert!(matches!(
            m.get(&HKey::Str("b".into())),
            Ok(Some(Value::Int(2)))
        ));
    }

    #[test]
    fn a_key_no_map_has_is_refused() {
        let mut m = ValueMap::default();
        let refused = m.insert_from(&mut Value::Unit, &mut Value::Int(1));
        assert!(refused.is_err_and(|e| e.starts_with("invalid map key")));
        assert_eq!(m.len(), 0);
    }
}

//! The fields of an instance, by slot.

use super::Value;
use std::any::Any;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;

/// One place per slot of the class's layout; `None`: unset. One or two fields are in the instance itself, so such
/// an object is one block of memory and not two.
#[derive(Debug, Clone)]
pub enum Fields {
    One([Option<Value>; 1]),
    Two([Option<Value>; 2]),
    /// No field, or three and more.
    Many(Vec<Option<Value>>),
    /// Fields of which the unset ones are made when the program first reads them ([`super::Instance::read`]).
    Later(Vec<Option<Value>>, Rc<dyn LaterFields>),
    /// The same for an object of one field, which is a [`Part`] of the source: [`Fields::of_part`]. The variant says
    /// which one, as a number beside the source would make every object 16 bytes larger.
    First([Option<Value>; 1], Rc<dyn LaterFields>),
    Second([Option<Value>; 1], Rc<dyn LaterFields>),
    Third([Option<Value>; 1], Rc<dyn LaterFields>),
}

/// Which part of its source the one field of an object is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    First,
    Second,
    Third,
}

/// What the fields of an object come from, for one that is rarely read whole: a request.
pub trait LaterFields: Any + std::fmt::Debug {
    /// The value of the field at `slot` in `to`, which holds nothing. A program cannot tell when it is made: it
    /// depends on nothing that changes. The fault: there is no memory for it.
    fn make(self: Rc<Self>, slot: usize, to: &mut Value) -> Result<(), String>;

    /// The same for the only field of an object that is `part` of this.
    fn make_part(self: Rc<Self>, part: Part, to: &mut Value) -> Result<(), String>;
}

impl Fields {
    /// `n` unset fields.
    #[inline]
    pub fn unset(n: usize) -> Fields {
        match n {
            1 => Fields::One([None]),
            2 => Fields::Two([None, None]),
            _ => Fields::Many((0..n).map(|_| None).collect()),
        }
    }

    /// The field of an object that is `part` of `source`, still to be made.
    #[inline]
    pub fn of_part(source: Rc<dyn LaterFields>, part: Part) -> Fields {
        match part {
            Part::First => Fields::First([None], source),
            Part::Second => Fields::Second([None], source),
            Part::Third => Fields::Third([None], source),
        }
    }

    /// What an object is a part of, and which one, made or still to be made.
    #[inline]
    pub fn part(&self) -> Option<(&Rc<dyn LaterFields>, Part)> {
        match self {
            Fields::First(_, source) => Some((source, Part::First)),
            Fields::Second(_, source) => Some((source, Part::Second)),
            Fields::Third(_, source) => Some((source, Part::Third)),
            Fields::One(_) | Fields::Two(_) | Fields::Many(_) | Fields::Later(..) => None,
        }
    }
}

impl<const N: usize> From<[Option<Value>; N]> for Fields {
    #[inline]
    fn from(values: [Option<Value>; N]) -> Fields {
        if !(1..=2).contains(&N) {
            return Fields::Many(values.into());
        }
        let mut fields = Fields::unset(N);
        for (place, v) in fields.iter_mut().zip(values) {
            *place = v;
        }
        fields
    }
}

impl Deref for Fields {
    type Target = [Option<Value>];

    #[inline]
    fn deref(&self) -> &[Option<Value>] {
        match self {
            Fields::One(fields)
            | Fields::First(fields, _)
            | Fields::Second(fields, _)
            | Fields::Third(fields, _) => fields,
            Fields::Two(fields) => fields,
            Fields::Many(fields) | Fields::Later(fields, _) => fields,
        }
    }
}

impl DerefMut for Fields {
    #[inline]
    fn deref_mut(&mut self) -> &mut [Option<Value>] {
        match self {
            Fields::One(fields)
            | Fields::First(fields, _)
            | Fields::Second(fields, _)
            | Fields::Third(fields, _) => fields,
            Fields::Two(fields) => fields,
            Fields::Many(fields) | Fields::Later(fields, _) => fields,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ints(fields: &Fields) -> Vec<i64> {
        let int = |v: &Option<Value>| match v {
            Some(Value::Int(n)) => *n,
            _ => -1,
        };
        fields.iter().map(int).collect()
    }

    #[test]
    fn each_field_has_its_place() {
        let int = |n| Some(Value::Int(n));
        assert!(ints(&[].into()).is_empty());
        assert_eq!(ints(&[int(1)].into()), [1]);
        assert_eq!(ints(&[int(1), int(2)].into()), [1, 2]);
        assert_eq!(ints(&[int(1), None, int(3)].into()), [1, -1, 3]);
        for n in 0..5 {
            let mut fields = Fields::unset(n);
            assert_eq!(ints(&fields), vec![-1; n]);
            for i in 0..n {
                fields[i] = int(i as i64);
            }
            assert_eq!(ints(&fields.clone()), (0..n as i64).collect::<Vec<_>>());
        }
    }

    /// What makes it cheap: the two values and nothing beside them.
    #[test]
    fn it_is_no_larger_than_two_values() {
        assert_eq!(size_of::<Fields>(), 2 * size_of::<Value>());
    }
}

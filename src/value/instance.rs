//! An object: its class, and its fields by slot.

use super::{alloc, place, ClassLayout, Fields, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// A class instance — a **shared-mutable handle** (M-mut.6). The `class` is immutable (set once at
/// construction); only `fields` mutates, so it alone is interior-mutable (`RefCell`). Held in
/// `Rc<Instance>`, so cloning a `Value::Instance` shares the *same* cell: a field write through one
/// binding (`o.f = e`) is visible through every other binding — PHP/Java object semantics (F2).
/// Field reads clone the value out and drop the borrow immediately; writes take a `borrow_mut` only
/// after the value is fully evaluated, so a borrow is never held across a re-entrant `eval`/`run`.
#[derive(Debug, Clone)]
pub struct Instance {
    /// The class name, shared as `Rc<str>` so construction is a refcount bump, not a fresh `String`
    /// allocation per instance (the VM clones it from the compile-time `ClassDesc.class`). Content-
    /// equal to the old `String` on every surface — eq/hash/Display are byte-identical.
    pub class: Rc<str>,
    /// The shared `name → slot` layout for `class` (M-perf S1b). Every instance of one class shares the
    /// same `Rc`, so field access resolves a slot against the receiver's own runtime layout.
    pub layout: Rc<ClassLayout>,
    /// Slot-indexed field storage, `len() == layout.len()`. The `None` sentinel = an unset field
    /// (preserves the old "read of an unpopulated field faults" semantics — an absent HashMap key
    /// before S1b). Interior-mutable for shared-handle field writes (`o.f = e`), same as before.
    pub fields: RefCell<Fields>,
}

/// The class name of the injected `Core.Secret` opaque wrapper (`docs/specs` Fork B). Single-sourced
/// here so every value-render surface (`Debug.dump`, the fault-frame `inspect` dump, the debugger REPL,
/// the transpiled PHP twin) recognizes a secret identically — DEC-263. The DRY divergence that let
/// `Debug.dump` leak a secret's plaintext (`src/ext/debug/natives.rs` had a *separate* renderer that missed
/// the redaction `src/inspect.rs` already had) is closed by routing all of them through [`Instance::is_secret`].
pub const SECRET_CLASS: &str = "Secret";

/// The universal redaction sentinel a `Secret<T>` renders as on EVERY surface (DEC-263). Never the
/// wrapped value — `.expose()` is the sole read path. Byte-identical to the string the transpiled PHP
/// twin emits, so a dumped secret agrees across interp/VM/PHP.
pub const SECRET_REDACTED: &str = "Secret(<redacted>)";

impl Instance {
    /// True when this instance is the injected `Core.Secret` wrapper — the single redaction predicate
    /// shared by every render surface (DEC-263). Over-redaction is security-safe: a user's own class
    /// named `Secret` would also redact (never leak), whereas a missed real secret is the vulnerability.
    /// A future `#[Redacted]` attribute could generalize this to any opt-in type (recorded REOPENABLE
    /// in DEC-263); today the security primitive is the sole redacted type.
    pub fn is_secret(&self) -> bool {
        self.class.as_ref() == SECRET_CLASS
    }

    /// Allocate an instance of `class` with every slot unset (`None`).
    pub fn new(class: Rc<str>, layout: Rc<ClassLayout>) -> Self {
        let n = layout.len();
        Instance {
            class,
            layout,
            fields: RefCell::new(Fields::unset(n)),
        }
    }

    /// The fields the program sees, by slot, each with its value (`None`: unset): the hidden ones left
    /// out, and a `Deque`'s `items` from where they begin. Dumps, the inspector and `==` read an
    /// instance through this. The fault: no memory for the rest of a `Deque`.
    pub fn own_fields(&self) -> Result<Vec<(usize, Option<Value>)>, String> {
        let names = self.layout.names();
        (0..names.len())
            .filter(|&i| !crate::ast::is_hidden_field(&names[i]))
            .map(|i| Ok((i, self.own_field(&names[i])?)))
            .collect()
    }

    /// Field `name` as [`Self::own_fields`] gives it.
    pub fn own_field(&self, name: &str) -> Result<Option<Value>, String> {
        let held = self.read_named(name)?;
        if name != "items" {
            return Ok(held);
        }
        Ok(match (held, self.get_field(crate::ast::ITEMS_FROM_FIELD)) {
            (Some(Value::List(xs)), Some(Value::Int(taken))) if taken > 0 => {
                let taken = usize::try_from(taken).unwrap_or(0).min(xs.len());
                let rest = alloc::collect(xs.len() - taken, 0, xs[taken..].iter().cloned())?;
                Some(Value::List(Rc::new(rest)))
            }
            (held, _) => held,
        })
    }

    /// Read field `name`, cloning the value out (and dropping the borrow before returning, preserving
    /// handle semantics). `None` if the name is not in the layout *or* the slot is unset — the caller
    /// turns that into the same runtime fault as a pre-S1b absent key.
    /// A field still to be made for which there is no memory is `None` here; program code reads by [`Self::read`],
    /// which gives the fault.
    pub fn get_field(&self, name: &str) -> Option<Value> {
        self.read(self.layout.slot(name)?).ok()?
    }

    /// The value at `slot`, made now if the instance has its fields made late. `None`: unset.
    #[inline]
    pub fn read(&self, slot: usize) -> Result<Option<Value>, String> {
        let held = self.fields.borrow()[slot].clone();
        if held.is_some() {
            return Ok(held);
        }
        let mut made = Value::Unit;
        Ok(self.make_field(slot, &mut made)?.then_some(made))
    }

    /// [`Self::read`] in `to`, which holds nothing. `false`: unset.
    #[inline]
    pub(crate) fn read_to(&self, slot: usize, to: &mut Value) -> Result<bool, String> {
        if let Some(v) = &self.fields.borrow()[slot] {
            place::copy(to, v);
            return Ok(true);
        }
        self.make_field(slot, to)
    }

    /// [`Self::read`] of the field `name`.
    pub fn read_named(&self, name: &str) -> Result<Option<Value>, String> {
        match self.layout.slot(name) {
            Some(slot) => self.read(slot),
            None => Ok(None),
        }
    }

    #[cold]
    fn make_field(&self, slot: usize, to: &mut Value) -> Result<bool, String> {
        let (source, part) = match &*self.fields.borrow() {
            Fields::Later(_, source) => (Rc::clone(source), None),
            fields => match fields.part() {
                Some((source, part)) => (Rc::clone(source), Some(part)),
                None => return Ok(false),
            },
        };
        // Nothing is borrowed any more: what makes a field may read this object.
        let mut made = Value::Unit;
        match part {
            Some(part) => source.make_part(part, &mut made)?,
            None => source.make(slot, &mut made)?,
        }
        place::copy(to, &made);
        place::give(self.fields.borrow_mut()[slot].insert(Value::Unit), made);
        Ok(true)
    }

    /// Make every field that is still to be made.
    pub fn make_all(&self) -> Result<(), String> {
        let later =
            |fields: &Fields| matches!(fields, Fields::Later(..)) || fields.part().is_some();
        if later(&self.fields.borrow()) {
            for slot in 0..self.layout.len() {
                self.read(slot)?;
            }
        }
        Ok(())
    }

    /// A second object with the same values, for `with`. It shares what they refer to, so each field is made
    /// before: else both would make their own.
    pub fn copied(&self) -> Result<Instance, String> {
        self.make_all()?;
        alloc::note_object(self.layout.len());
        Ok(self.clone())
    }

    /// Construct with every slot already filled — one allocation and no per-field `RefCell` borrow.
    ///
    /// [`Instance::new`] + a `set_field` per field takes a fresh `borrow_mut` for EACH field, which is
    /// pure overhead when the caller is building a fresh instance nobody else can see yet. Natives that
    /// hand-build prelude objects (`Core.Native.Http.parseRequest` builds a dozen bags per request) go
    /// through here instead. `fields` must be in SLOT order and `layout.len()` long — the assert holds
    /// callers to it, since a short vector would silently leave trailing fields unset.
    pub fn from_slots(class: Rc<str>, layout: Rc<ClassLayout>, fields: Fields) -> Self {
        assert_eq!(
            fields.len(),
            layout.len(),
            "Instance::from_slots needs one entry per slot, in slot order"
        );
        Instance {
            class,
            layout,
            fields: RefCell::new(fields),
        }
    }

    /// Write field `name`. Returns `false` when `name` is not a declared storage slot — checker-
    /// unreachable for a valid program (the layout is a superset of declared fields), so callers may
    /// ignore the result; surfacing it keeps the write total/panic-free (EV-7).
    pub fn set_field(&self, name: &str, v: Value) -> bool {
        match self.layout.slot(name) {
            Some(i) => {
                self.fields.borrow_mut()[i] = Some(v);
                true
            }
            None => false,
        }
    }
}

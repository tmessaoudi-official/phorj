//! The `Value` repertoire: FNV hashing, class layouts, `Value`/closures/instances/enums,
//! hashable keys.

use super::*;

/// A hand-rolled **FNV-1a** hasher for instance field maps (M-perf). Field keys are short identifiers
/// (`"v"`, `"x"`, `"price"`), where std's DoS-resistant SipHash is overkill: FNV-1a is a handful of
/// XOR/multiply per byte with no keying overhead, measurably faster for short keys on the object hot
/// path. Field-map keys come only from a program's own source (never attacker-controlled network
/// input), so SipHash's collision-DoS resistance buys nothing here. Std-only, safe, deterministic.
pub struct FnvHasher(u64);

/// Seeded with the 64-bit FNV offset basis, so a fresh hasher (one per key via `BuildHasherDefault`)
/// starts correct and `write` is a pure XOR/multiply loop (no in-band re-seed).
impl Default for FnvHasher {
    fn default() -> Self {
        FnvHasher(0xcbf2_9ce4_8422_2325)
    }
}

impl Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        // FNV-1a per byte: XOR, then multiply by the FNV prime (wrapping). Same constants as
        // `bundle::cross::fnv1a_64`.
        let mut h = self.0;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.0 = h;
    }
}

/// A class's instance-field **slot layout** (M-perf slot-indexed fields, S1b): the bidirectional
/// name↔slot map shared by every instance of one class. Built once per class from
/// [`crate::ast::class_field_layout`] (so the two backends agree) and held behind `Rc` on each
/// [`Instance`], so construction *and* access both resolve `name → slot` against the instance's own
/// **runtime** layout — making slot order irrelevant to correctness (the multiple-inheritance
/// base-offset hazard never arises; slots are always runtime-resolved, never statically baked).
#[derive(Debug, Default)]
pub struct ClassLayout {
    /// field name → slot index, keyed by [`FnvHasher`]. The S2 inline cache fast-paths past this
    /// lookup on a monomorphic site; this map is the slow path / first miss.
    slots: HashMap<String, usize, BuildHasherDefault<FnvHasher>>,
    /// slot index → field name, in the deterministic sorted order from `class_field_layout`. Drives
    /// eq/reflect iteration so two instances of one class compare slot-aligned.
    names: Vec<String>,
    /// Per slot: a hook replaces the field (DEC-817). Empty when none does.
    hooked: Vec<bool>,
    /// See [`Self::every_slot_counts`].
    plain: bool,
}

impl ClassLayout {
    /// Build a layout from an **ordered, deduplicated** field-name list (as `class_field_layout`
    /// produces — sorted). The slot of a name is its index in `names`.
    pub fn new(names: Vec<String>) -> Rc<Self> {
        Self::with_hooked(names, &[])
    }

    /// [`Self::new`], where a hook replaces each field named in `hooked`.
    pub fn with_hooked(names: Vec<String>, hooked: &[String]) -> Rc<Self> {
        let mut replaced: Vec<bool> = names.iter().map(|n| hooked.contains(n)).collect();
        if !replaced.contains(&true) {
            replaced = Vec::new();
        }
        let slots = names
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, n)| (n, i))
            .collect();
        let plain = replaced.is_empty() && !names.iter().any(|n| crate::ast::is_hidden_field(n));
        Rc::new(ClassLayout {
            slots,
            names,
            hooked: replaced,
            plain,
        })
    }

    /// Build a layout for a **native carrier** (`Regex`, …) from the field names it populates. The
    /// names are sorted and deduped for self-consistency: two carriers of the same kind get an
    /// identical layout, matching what `class_field_layout` produces for the same field set — so
    /// eq/reflect parity holds.
    pub fn from_sorted_names(names: &[&str]) -> Rc<Self> {
        let mut v: Vec<String> = names.iter().map(|s| (*s).to_string()).collect();
        v.sort();
        v.dedup();
        Self::new(v)
    }

    /// The slot index of `name`, or `None` when the name is not a declared storage field of the class.
    #[inline]
    pub fn slot(&self, name: &str) -> Option<usize> {
        self.slots.get(name).copied()
    }

    /// The field names in slot order (slot `i` is `names()[i]`).
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// The names of the fields a dump shows: those no hook replaces.
    pub fn shown(&self) -> impl Iterator<Item = &String> {
        let shown = |i: &usize| !self.is_hooked(*i);
        (0..self.names.len()).filter(shown).map(|i| &self.names[i])
    }

    /// Whether a hook replaces the field in slot `i`.
    pub fn is_hooked(&self, i: usize) -> bool {
        self.hooked.get(i).is_some_and(|h| *h)
    }

    /// Whether `==` compares every slot: none is hidden, none replaced by a hook.
    pub fn every_slot_counts(&self) -> bool {
        self.plain
    }

    /// The number of slots (declared storage fields).
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Whether the class has no storage fields.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}

/// A lazily-parsed `Json` node's backing (DEC-294): the whole parsed document's bytes (shared by every
/// lazy node of one `Json.parse`) plus the byte offset where THIS node begins (at a validated value).
/// `crate::ext::json` owns the parse/materialize logic (`materialize_lazy`); this struct is pure data.
/// Gated on the `json` feature (the only producer is `Core.Json` parse) — with `json` off there is no
/// lazy node and the [`Value::JsonLazy`] variant does not exist.
#[cfg(feature = "json")]
#[derive(Debug)]
pub struct LazyJson {
    /// The parsed document, shared by every lazy node of one parse. Stored as the input [`PhStr`]
    /// itself so a heap-backed doc is an Rc bump (no per-parse full-doc copy) — DEC-294 residual fix.
    pub src: PhStr,
    pub start: usize,
    /// Memoizes this node's one-level materialization (DEC-294). Shared via the enclosing `Rc<LazyJson>`
    /// (cloning the `Value::JsonLazy` shares this cache), so the VM's separate `MatchTag` + `GetEnumField`
    /// reloads of the same scrutinee — and repeated matches — build the node ONCE, then Rc-clone it.
    pub cached: std::cell::OnceCell<Value>,
}

#[derive(Debug, Clone)]
pub enum Value {
    Int(i64),
    Float(f64),
    /// An exact fixed-point **`decimal`** (M-NUM S1): value = `unscaled × 10^(-scale)`. `19.99d` is
    /// `{ unscaled: 1999, scale: 2 }`. A distinct primitive from `float` (no implicit coercion — the
    /// whole point is keeping float out of money math). Arithmetic (`+ - *`) is single-sourced in the
    /// `decimal_*` kernels below; any i128 overflow is a clean [`FAULT_DECIMAL_OVERFLOW`] fault,
    /// byte-identical across both backends and the emitted BCMath PHP (the helper bounds-checks the
    /// result against i128 range and faults the same way). Rendering is [`fmt_decimal`].
    Decimal {
        unscaled: i128,
        scale: u8,
    },
    Bool(bool),
    Str(PhStr),
    /// Raw octet sequence (`bytes`). Shared (like `List`) — cloning is a refcount bump. Distinct from
    /// `Str` (which is UTF-8); converts only via the `core.bytes` natives (M6 W0).
    Bytes(Rc<Vec<u8>>),
    Unit,
    /// `null` — the sole inhabitant of an absent optional (`T?`). A non-optional `T` never holds it
    /// (the checker's non-null discipline); PHP-native, erases to PHP `null` (M3 S2).
    Null,
    /// Shared (M2 P5a): cloning a list value is a refcount bump, not a deep element copy.
    List(Rc<Vec<Value>>),
    /// An **insertion-ordered** key→value map (M-RT S3). The order is part of the value: PHP arrays
    /// preserve insertion order, so an ordered table ([`ValueMap`], not a `HashMap`) is what keeps
    /// `keys()`/iteration byte-identical with the PHP target (risk R1). Shared via `Rc` like `List`
    /// (cloning is a refcount bump). Built and indexed only through the `build_map`/`map_index`
    /// kernels below, so both backends agree on dedup and lookup semantics.
    Map(Rc<ValueMap<Value>>),
    /// An **insertion-ordered** set of hashable keys (M-RT S7b). Like `Map`, the order is part of the
    /// value (not a `HashSet`): PHP arrays preserve insertion order, so [`ValueSet`] keeps a
    /// `Set` iteration / `array_values` byte-identical with the PHP target (risk R1). Shared via `Rc`
    /// like `List`/`Map` (cloning is a refcount bump). Built only through the `build_set` kernel below,
    /// so both backends dedup identically.
    Set(Rc<ValueSet>),
    Instance(Rc<Instance>),
    Enum(Rc<EnumVal>),
    /// A lazily-parsed `Json` node (DEC-294): the shared parsed source bytes + this node's byte offset.
    /// It materializes to a `Value::Enum` (`Json.*`) ONE LEVEL at a time when a `match`/encode/compare
    /// deconstructs it (via `crate::ext::json::materialize_lazy`), so `Json.parse` never eagerly
    /// allocates the subtrees a program does not read. Behaves EXACTLY like the eager `Value::Enum` it
    /// materializes to — the Json ADT is immutable, and every deconstruction site materializes before
    /// inspecting, so byte-identity holds. Only ever produced by `Core.Json` parse (`json` feature).
    #[cfg(feature = "json")]
    JsonLazy(Rc<LazyJson>),
    /// A first-class function value: either a tree-walking closure (interpreter),
    /// a bare named-function reference, or a VM bytecode closure (Task 4).
    Closure(Rc<ClosureData>),
    /// A typed FIFO channel (M6 W4 green threads) — a **shared-mutable handle** like [`Instance`]:
    /// cloning a `Value::Channel` shares the *same* buffer, so a `send` through one binding is visible
    /// to a `recv` through another (the whole point of a channel). Carries its scheduler [`ChanId`]
    /// (allocated at `Channel.create()`) so a blocking `recv` can register on the right channel's
    /// wait-list; the `Rc<RefCell<VecDeque>>` is the shared buffer of erased `Value`s. The static
    /// element type is the compile-time-only `Channel<T>` annotation. **Opaque** to the
    /// arithmetic/compare/display kernels (the checker forbids using a channel as an operand), so the
    /// single-sourced `value.rs` kernels are untouched. Never transpiled — green threads have no PHP
    /// target (`E-CONCURRENCY-NO-PHP`); a `spawn`/channel program is quarantined from the PHP oracle.
    Channel(ChanId, Rc<RefCell<VecDeque<Value>>>),
    /// A green-task handle (M6 W4): just its scheduler [`TaskId`]. The task's result lives in the
    /// shared `Coop.results` map (keyed by this id), populated when the task completes — eagerly at
    /// `spawn` in the synchronous-degenerate path, or when the task's coroutine finishes in the
    /// cooperative path. `join` reads it by id. Opaque to the kernels; never transpiled.
    Task(TaskId),
    /// An opaque native database resource handle (DEC-208 `Core.Database`) — a connection or a
    /// lazily-executed prepared statement. Shared-mutable like [`Value::Channel`]/[`Value::Instance`]:
    /// cloning shares the same `Rc`, so a statement's accumulated binds are visible through every
    /// binding. **Opaque** to the arithmetic / compare / display kernels (the checker forbids using a
    /// handle as an operand or interpolating it), so the single-sourced `value.rs` kernels are
    /// untouched. The concrete rusqlite-backed impl is feature-gated (`database`) in `src/ext/database/natives.rs`;
    /// with `database` off this variant is unconstructable. Quarantined from the PHP oracle (impure natives);
    /// the transpiler emits faithful PDO (DEC-208, LADDER case 1).
    Db(Rc<dyn DbObject>),
}

/// The data of a first-class function value (M3 S3, Task 3).
///
/// - `Tree`: an expression-body lambda captured from the tree-walking interpreter.
/// - `Named`: a bare named-function reference (the name is resolved at call time).
/// - `Byte`: a bytecode closure constructed by the VM in Task 4; constructing it in the
///   interpreter is a bug — any such path panics with `unreachable!`.
#[derive(Debug, Clone)]
pub enum ClosureData {
    Tree {
        params: Vec<crate::ast::Param>,
        ret: Option<crate::ast::Type>,
        body: crate::ast::LambdaBody,
        env: Vec<(String, Value)>,
        /// The captured receiver when the lambda references `this` (Phase 1 closures slice), else
        /// `None`. It is the same `Rc` instance handle the enclosing method holds, so a field
        /// mutation through it is visible to the closure ("live" capture). Set at closure creation;
        /// restored as `self.this` while the body runs.
        this_capture: Option<Value>,
        /// The class whose body created the lambda, captured with `this_capture` and restored as
        /// the interpreter's `cur_class` while the body runs, so `parent` inside it resolves against
        /// the lambda's own class wherever it is called (PARENT-IN-LAMBDA).
        class_capture: Option<String>,
    },
    Named(String),
    /// Bytecode closure — constructed by the VM (Task 4). The interpreter never constructs
    /// this variant; encountering it at runtime is a bug (`unreachable!`).
    Byte {
        func: usize,
        captures: Vec<Value>,
    },
}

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
    pub fields: RefCell<Vec<Option<Value>>>,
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
            fields: RefCell::new(vec![None; n]),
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
        let held = self.get_field(name);
        if name != "items" {
            return Ok(held);
        }
        Ok(match (held, self.get_field(crate::ast::ITEMS_FROM_FIELD)) {
            (Some(Value::List(xs)), Some(Value::Int(taken))) if taken > 0 => {
                let taken = usize::try_from(taken).unwrap_or(0).min(xs.len());
                let rest = super::alloc::collect(xs.len() - taken, 0, xs[taken..].iter().cloned())?;
                Some(Value::List(Rc::new(rest)))
            }
            (held, _) => held,
        })
    }

    /// Read field `name`, cloning the value out (and dropping the borrow before returning, preserving
    /// handle semantics). `None` if the name is not in the layout *or* the slot is unset — the caller
    /// turns that into the same runtime fault as a pre-S1b absent key.
    pub fn get_field(&self, name: &str) -> Option<Value> {
        self.layout
            .slot(name)
            .and_then(|i| self.fields.borrow()[i].clone())
    }

    /// Write field `name`. Returns `false` when `name` is not a declared storage slot — checker-
    /// unreachable for a valid program (the layout is a superset of declared fields), so callers may
    /// ignore the result; surfacing it keeps the write total/panic-free (EV-7).
    /// Construct with every slot already filled — one allocation and no per-field `RefCell` borrow.
    ///
    /// [`Instance::new`] + a `set_field` per field takes a fresh `borrow_mut` for EACH field, which is
    /// pure overhead when the caller is building a fresh instance nobody else can see yet. Natives that
    /// hand-build prelude objects (`Core.Native.Http.parseRequest` builds a dozen bags per request) go
    /// through here instead. `fields` must be in SLOT order and `layout.len()` long — the assert holds
    /// callers to it, since a short vector would silently leave trailing fields unset.
    pub fn from_slots(class: Rc<str>, layout: Rc<ClassLayout>, fields: Vec<Option<Value>>) -> Self {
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

/// The associated data of an enum variant. Most variants carry ZERO or ONE value — every `Json` node,
/// `Option`/`Result`, and the common user-enum case — so those are stored INLINE, paying no heap `Vec`
/// allocation. Only a genuine multi-field variant (`Circle(x, y, r)`) spills to a heap `Vec`. This
/// removes one allocation per enum node vs the old `Vec<Value>` (the jsonround alloc-bound hot path;
/// benefits EVERY enum construction — user variants, Option/Result, Json). Content-identical to the
/// old `Vec<Value>`: [`Payload::as_slice`] presents the same `&[Value]` the value kernels, the
/// backends, and match lowering read, so eq / display / hash and byte-identity are unchanged.
#[derive(Debug, Clone)]
pub enum Payload {
    /// No associated data (`Json.Null`, `Option.None`, a bare user variant).
    Zero,
    /// Exactly one value, inline (`Json.Int(n)`, `Option.Some(v)`, a single-field variant).
    One(Value),
    /// Two or more values — a heap `Vec` (a genuine multi-field variant).
    Many(Vec<Value>),
}

impl Payload {
    /// Build from an owned `Vec` — the general enum-construction path (the interpreter/VM variant
    /// constructors, which arrive with a `Vec` of evaluated args). Collapses to the inline forms so a
    /// 0/1-field variant pays no allocation; a 2+-field variant keeps its `Vec`.
    #[must_use]
    pub fn from_vec(mut v: Vec<Value>) -> Self {
        match v.len() {
            0 => Payload::Zero,
            1 => Payload::One(v.pop().expect("len checked == 1")),
            _ => Payload::Many(v),
        }
    }
    /// The payload as a slice — the single read view the kernels, backends, and match lowering use.
    #[must_use]
    pub fn as_slice(&self) -> &[Value] {
        match self {
            Payload::Zero => &[],
            Payload::One(v) => std::slice::from_ref(v),
            Payload::Many(v) => v.as_slice(),
        }
    }
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Payload::Zero => 0,
            Payload::One(_) => 1,
            Payload::Many(v) => v.len(),
        }
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        matches!(self, Payload::Zero)
    }
    #[must_use]
    pub fn first(&self) -> Option<&Value> {
        self.as_slice().first()
    }
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, Value> {
        match self {
            Payload::Zero => [].iter_mut(),
            Payload::One(v) => std::slice::from_mut(v).iter_mut(),
            Payload::Many(v) => v.iter_mut(),
        }
    }
    /// Iterate the payload values (`= self.as_slice().iter()`).
    pub fn iter(&self) -> std::slice::Iter<'_, Value> {
        self.as_slice().iter()
    }
}

impl std::ops::Index<usize> for Payload {
    type Output = Value;
    fn index(&self, i: usize) -> &Value {
        &self.as_slice()[i]
    }
}

#[derive(Debug, Clone)]
pub struct EnumVal {
    /// Enum type + variant names, shared as `Rc<str>` (built once in `EnumDesc`, cloned as a refcount
    /// bump per construction instead of two fresh `String` allocations). Content-equal to the old
    /// `String` — eq/hash/Display byte-identical.
    pub ty: Rc<str>,
    pub variant: Rc<str>,
    /// Associated data — inline for the 0/1-payload common case (no per-node `Vec`); see [`Payload`].
    pub payload: Payload,
}

/// Hashable key subset for `Map`/`Set` (`Value` can't derive `Hash`/`Eq`: it
/// holds `f64`). Unused by the M1 sample but required by the value-type signatures.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum HKey {
    Int(i64),
    Bool(bool),
    Str(PhStr),
}

impl HKey {
    /// Project a runtime `Value` onto the hashable key subset, or `None` if it isn't a valid map key
    /// (`float`, list, instance, …). The checker forbids non-`{int,bool,string}` key *types*
    /// (`E-MAP-KEY`) and types the index of `m[k]` against the map's key type, so a `None` here is
    /// checker-unreachable — the callers turn it into a clean fault rather than a panic (EV-7).
    pub fn from_value(v: &Value) -> Option<HKey> {
        match v {
            Value::Int(n) => Some(HKey::Int(*n)),
            Value::Bool(b) => Some(HKey::Bool(*b)),
            Value::Str(s) => Some(HKey::Str(s.clone())),
            _ => None,
        }
    }

    /// Inverse of [`HKey::from_value`] — used when a key flows back out as a `Value` (a future
    /// `keys()` native). Total: every `HKey` variant maps to exactly one `Value`.
    pub fn to_value(&self) -> Value {
        match self {
            HKey::Int(n) => Value::Int(*n),
            HKey::Bool(b) => Value::Bool(*b),
            HKey::Str(s) => Value::Str(s.clone()),
        }
    }
}

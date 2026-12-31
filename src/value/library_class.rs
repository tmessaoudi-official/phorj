//! Instances of the library's own classes, as the natives make them.

use super::{alloc, ClassLayout, Fields, Instance, LaterFields, Part, Value};
use std::cell::{Cell, OnceCell};
use std::rc::Rc;

/// The classes of the library that a native makes instances of.
#[derive(Clone, Copy, Debug)]
pub enum Library {
    AttrBag,
    FileBag,
    HeaderBag,
    JsonError,
    Logger,
    MultipartPart,
    ParamBag,
    ProcessOutcome,
    ProcessResult,
    Regex,
    RegexMatch,
    Request,
    RequestBody,
    UploadedFile,
}

const COUNT: usize = Library::UploadedFile as usize + 1;

type Class = (Rc<str>, Rc<ClassLayout>);

thread_local! {
    /// By class, an instance to be filled again once the program has let go of it ([`spare`]).
    static SPARES: [Cell<Option<Rc<Instance>>>; COUNT] = const { [const { Cell::new(None) }; COUNT] };
    /// The name and the layout of each class, made at its first instance. The VM knows a class by the address of
    /// its name and a layout by its own, so each has one of both for as long as the thread lives.
    static CLASSES: [OnceCell<Class>; COUNT] = const { [const { OnceCell::new() }; COUNT] };
}

/// An instance of `class` with its fields unset. `names` are all of them, sorted: what `class_field_layout` derives
/// from the declaration.
#[inline]
pub fn library_object(class: Library, names: &[&'static str]) -> Rc<Instance> {
    library_object_of(class, names, Fields::unset(names.len()))
}

/// [`library_object`] with these `fields`.
#[inline(always)]
pub fn library_object_of(class: Library, names: &[&'static str], fields: Fields) -> Rc<Instance> {
    #[cold]
    #[inline(never)]
    fn make(class: Library, names: &[&'static str]) -> Class {
        assert!(names.is_sorted(), "the fields of {class:?} in their order");
        let made = || {
            let name = format!("{class:?}");
            (Rc::from(name), ClassLayout::from_sorted_names(names))
        };
        CLASSES.with(|classes| classes[class as usize].get_or_init(made).clone())
    }
    let known = CLASSES.with(|classes| classes[class as usize].get().cloned());
    let (name, layout) = known.unwrap_or_else(|| make(class, names));
    debug_assert!(
        names.iter().eq(layout.names()),
        "every instance of {class:?} has the same fields"
    );
    alloc::note_object(names.len());
    Rc::new(Instance::from_slots(name, layout, fields))
}

/// The instance last given to [`keep_spare`], if nobody else holds it: its fields are still those it had. Most objects
/// of a request are gone before the next one comes, and to fill one again costs less than to free it and ask for
/// another.
#[inline]
pub fn spare(class: Library) -> Option<Rc<Instance>> {
    let mut kept = SPARES.with(|spares| spares[class as usize].take())?;
    Rc::get_mut(&mut kept)?;
    Some(kept)
}

/// Keep `object` for [`spare`]. What its fields hold stays until then, so only for one that holds little.
#[inline]
pub fn keep_spare(class: Library, object: &Rc<Instance>) {
    SPARES.with(|spares| spares[class as usize].set(Some(Rc::clone(object))));
}

/// An instance of `class` whose one field is `part` of `source`, made when it is read. With it, what that field
/// held in an instance that nobody has any more. `keep`: it may be used again, and until then nothing of it is freed.
#[inline]
pub fn library_object_later(
    class: Library,
    names: &[&'static str; 1],
    source: Rc<dyn LaterFields>,
    part: Part,
    keep: bool,
) -> (Rc<Instance>, Option<Value>) {
    let mut object =
        spare(class).unwrap_or_else(|| library_object_of(class, names, Fields::One([None])));
    let mut held = None;
    if let Some(new) = Rc::get_mut(&mut object) {
        let fields = new.fields.get_mut();
        held = fields[0].take();
        *fields = Fields::of_part(source, part);
    }
    if keep {
        keep_spare(class, &object);
    }
    (object, held)
}

/// `library!(Logger { name: v })`: an instance of a [`Library`] class, with all its fields in the order of their
/// names. Each value is written where it stays: a value made elsewhere and copied at once costs the processor
/// more than making it.
macro_rules! library {
    ($class:ident { $($name:ident: $value:expr),+ $(,)? }) => {{
        let mut object = $crate::value::library_object(
            $crate::value::Library::$class,
            &[$(stringify!($name)),+],
        );
        if let Some(new) = std::rc::Rc::get_mut(&mut object) {
            let mut places = new.fields.get_mut().iter_mut();
            $(if let Some(place) = places.next() {
                *place = Some($value);
            })+
        }
        $crate::value::Value::Instance(object)
    }};
}
pub(crate) use library;

#[cfg(test)]
mod tests {
    use super::*;

    fn of(v: &Value) -> &Rc<Instance> {
        let Value::Instance(inst) = v else {
            panic!("no instance: {v:?}");
        };
        inst
    }

    /// The VM's caches know a class by the address of its name and a layout by its own. Were these freed with the
    /// instance, the next class could get the address, and be taken for the one before.
    #[test]
    fn a_library_class_keeps_its_name_and_layout() {
        let param = || {
            library!(ParamBag {
                data: Value::Int(1)
            })
        };
        let (first, second) = (param(), param());
        assert_eq!(&*of(&first).class, "ParamBag");
        assert!(Rc::ptr_eq(&of(&first).class, &of(&second).class));
        assert!(Rc::ptr_eq(&of(&first).layout, &of(&second).layout));
        let name = of(&first).class.as_ptr();
        drop((first, second));
        let other = library!(HeaderBag {
            data: Value::Int(1)
        });
        assert_eq!(&*of(&other).class, "HeaderBag");
        assert_ne!(of(&other).class.as_ptr(), name);
        let third = param();
        assert_eq!(of(&third).class.as_ptr(), name);
        assert!(matches!(of(&third).get_field("data"), Some(Value::Int(1))));
    }

    /// Every field it makes is this number.
    #[derive(Debug)]
    struct Number(i64);

    impl LaterFields for Number {
        fn make(self: Rc<Self>, _: usize, to: &mut Value) -> Result<(), String> {
            *to = Value::Int(self.0);
            Ok(())
        }

        fn make_part(self: Rc<Self>, part: Part, to: &mut Value) -> Result<(), String> {
            assert_eq!(part, Part::Second);
            self.make(0, to)
        }
    }

    /// An object serves again only when nobody has it, and with nothing left of what it was.
    #[test]
    fn an_object_is_used_again_when_it_is_free() {
        let later = |n| {
            let source = Rc::new(Number(n));
            library_object_later(Library::ParamBag, &["data"], source, Part::Second, true)
        };
        let data = |o: &Rc<Instance>| match o.get_field("data") {
            Some(Value::Int(n)) => n,
            v => panic!("{v:?}"),
        };
        let (first, _) = later(1);
        assert_eq!(data(&first), 1);
        // The program has it: another one is made.
        let (second, held) = later(2);
        assert!(held.is_none() && !Rc::ptr_eq(&first, &second));
        assert_eq!((data(&first), data(&second)), (1, 2));
        let at = Rc::as_ptr(&second);
        drop(second);
        let (third, held) = later(3);
        assert_eq!(Rc::as_ptr(&third), at);
        assert!(matches!(held, Some(Value::Int(2))));
        assert_eq!((data(&first), data(&third)), (1, 3));
        // Not read yet: there is nothing in it to use again.
        drop(third);
        drop(later(4));
        assert!(later(5).1.is_none());
        assert!(spare(Library::HeaderBag).is_none());
    }

    #[test]
    #[should_panic(expected = "in their order")]
    fn fields_out_of_order_are_refused() {
        let _ = library!(Logger {
            name: Value::Null,
            level: Value::Null,
        });
    }
}

//! `phg explain` — codes about a member a class declares again.

pub(super) fn text(code: &str) -> Option<&'static str> {
    Some(match code {
        "E-PRIVATE-OPEN" => {
            "E-PRIVATE-OPEN — a private method is marked `open` or `abstract`.\n\n\
             Both words promise that a subclass may supply the method, and a subclass does not see a\n\
             private one. Write `protected open function …` when subclasses should replace it, or drop\n\
             the word. A trait may still write `abstract private function …`: it states what the class\n\
             using the trait must provide.\n"
        }
        "E-OVERRIDE-VISIBILITY" => {
            "E-OVERRIDE-VISIBILITY — a member is declared again with a narrower visibility.\n\n\
             \x20 open class P { open public function w(): int { return 9; } }\n\
             \x20 class Q extends P { private function w(): int { return 90; } }\n\n\
             Whoever holds a `P` may call `w()`, and the object may be a `Q`. So a subclass declares the\n\
             member with the same visibility or a wider one. The same holds for a field, and for who may\n\
             write it (`private(set)`, `protected(set)`). `protected` and `internal` do not contain one\n\
             another. A private member of the parent is not seen by the subclass and sets no limit.\n"
        }
        "E-FIELD-OVERRIDE" => {
            "E-FIELD-OVERRIDE — a field or property is declared again with another type.\n\n\
             \x20 open class P { public mutable int x = 1; }\n\
             \x20 class Q extends P { public mutable string x = \"a\"; }\n\n\
             The methods of `P` read and write `x` as an `int`, also on a `Q`. Give it the same type, or\n\
             another name. A property hook that can only be read may return a subtype. A type that names a\n\
             type parameter of `P` can be written again only where every class in between declares it.\n\n\
             A field a class declares and also gets from a trait is one field, so both texts must give it\n\
             the same type and visibility. A static field may come from one place only.\n\n\
             A constant keeps its type too, and a class gets it once: the class and its traits must give it\n\
             the same value. Only the class that declares a `private(set)` field may write it, so no\n\
             subclass declares that field again; `protected(set)` allows it.\n"
        }
        "E-ERROR-MESSAGE" => {
            "E-ERROR-MESSAGE — an error class has no public `string message`.\n\n\
             \x20 class PortTakenError implements Error {}\n\n\
             Every error says what happened, so code that catches an `Error` can print `e.message`\n\
             without knowing which one it got, and an error nobody catches prints it. Give the class\n\
             one, or inherit it from a parent class:\n\n\
             \x20 class PortTakenError implements Error { constructor(public string message) {} }\n\n\
             A field with a value (`public string message = \"the port is taken\";`), a trait's field and\n\
             a property hook with a `get` do as well. An abstract class may leave it to its subclasses.\n"
        }
        "E-MEMBER-KIND" => {
            "E-MEMBER-KIND — one name is both static and per object.\n\n\
             \x20 class Box { static mutable int x = 1; constructor(public int x) {} }\n\n\
             A name is one or the other over the whole chain of parents and used traits, for fields and\n\
             for methods. Rename one of the two. A private member of a parent does not count.\n"
        }
        _ => return None,
    })
}

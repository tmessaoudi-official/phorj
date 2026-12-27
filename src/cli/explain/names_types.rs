//! `phg explain` sub-catalog: idents, types, aliases, packages, file-module layout, assignment, optionals, entry-kind, pipes, property hooks
//! (M-Decomp, Invariant 13 — dispatched from `explain/mod.rs`; same
//! `text(code) -> Option<&'static str>` contract as `explain_config`).

/// Explanation text for a code in this band, or `None` when `code` is not this catalog's.
pub(super) fn text(code: &str) -> Option<&'static str> {
    Some(match code {
        "E-UNKNOWN-IDENT" => {
            "E-UNKNOWN-IDENT — a name was used that is not in scope.\n\n\
             Phorj resolves identifiers lexically: block-scope locals (including `var` bindings\n\
             and `for` loop variables), parameters, top-level functions, and — inside a method —\n\
             the current class's fields. A typo or an out-of-scope reference triggers this; the\n\
             diagnostic suggests the nearest in-scope name when one is close.\n\n\
             A library package does not see `Main`'s functions: inside a library, a bare name of a `Main`\n\
             function (as a value or a call) is unknown unless the library imports or declares it.\n"
        }
        "E-UNKNOWN-TYPE" => {
            "E-UNKNOWN-TYPE — a type name was used that is not defined.\n\n\
             Built-in types are `int`, `float`, `bool`, `string`, `List<T>`, `Map<K,V>`, `Set<T>`.\n\
             User types come from `class`, `enum`, and `type` alias declarations. Check the\n\
             spelling and that the declaration is present. The bound of a type parameter\n\
             (`class Box<T: Named>`) has to name an interface, a class or an enum: `T: int` and a\n\
             bound that is an alias are reported here too.\n"
        }
        "E-INFER-NULL" => {
            "E-INFER-NULL — `var` cannot infer a type from `null` alone.\n\n\
             `null` has no element type on its own, so `var x = null;` is rejected. Annotate the\n\
             optional instead, e.g. `int? x = null;`.\n"
        }
        "E-ALIAS-CYCLE" => {
            "E-ALIAS-CYCLE — a `type` alias refers to itself.\n\n\
             `type A = B; type B = A;` has no underlying type. Break the cycle so every alias\n\
             bottoms out at a built-in, class, or enum type.\n"
        }
        "E-RANGE-TYPE" => {
            "E-RANGE-TYPE — a range bound is not an `int`.\n\n\
             Both bounds of `a..b` / `a..=b` must be `int`; the range materializes to a\n\
             `List<int>` (its role this slice is `for (int i in 0..n)`). Use integer bounds, or\n\
             build a `List` explicitly if you need other element types.\n"
        }
        "E-MAP-KEY" => {
            "E-MAP-KEY — a map's key type is not hashable.\n\n\
             A `Map<K, V>` key must be `int`, `bool`, or `string` (the hashable subset) — a\n\
             `float`, list, instance, or other composite can't be a key. Change the key type, or\n\
             model the lookup differently (e.g. key by a `string` id).\n\n\
             In generic code, a key built from a type parameter (`[k => v]`, `m[k] = v`, `Map.set`,\n\
             `List.groupBy`) needs the bound `Key`: `import Core.Bound.Key;` and `<K: Key>`.\n"
        }
        "E-EMPTY-LITERAL" => {
            "E-EMPTY-LITERAL — a bare empty `[]` literal has no element type.\n\n\
             An empty collection is CONSTRUCTED with mandatory `new`, self-typed from its type\n\
             arguments — `new List<T>()` or `new Map<K,V>()` — never inferred from the surrounding\n\
             declaration, return, or argument type (\"nothing in the wind\": no type-from-later-use).\n\
             A non-empty literal `[1, 2, 3]` / `[\"a\" => 1]` is unchanged — its element type is\n\
             locally obvious. Write `List<int> xs = new List<int>();` (not `List<int> xs = [];`).\n"
        }
        "E-NO-PACKAGE" => {
            "E-NO-PACKAGE — a file has no `package` declaration.\n\n\
             Everything is namespaced (\"nothing in the wind\"): every file must declare its package\n\
             as its first line, never inferred. A runnable program declares `package Main;` (the\n\
             reserved entry); library code declares a dotted path like `package app.util;`.\n"
        }
        "E-RESERVED-PACKAGE" => {
            "E-RESERVED-PACKAGE — a user file claimed a reserved package root.\n\n\
             The `Core.` root is reserved for the standard library (`Core.Console`, `Core.Math`,\n\
             `Core.File`, …), like a built-in type name. Root your own packages elsewhere, e.g.\n\
             `package App;` or `package App.Util;`.\n\n\
             `Namespace` is refused as a root too: PHP reads a leading `Namespace\\` as \"in this\n\
             namespace\" and does not load a file that declares it. `Acme.Namespace` is fine.\n"
        }
        "E-RESERVED-NAME" => {
            "E-RESERVED-NAME — a function / class / enum / interface / trait / type was named with a\n\
             word PHP reserves for that symbol position (e.g. `var`, `list`, `print`, `array`, `int`),\n\
             or a class-position symbol collides with a PHP BUILTIN class (Core/SPL/date/json —\n\
             e.g. `Exception`, `DateTime`, `ArrayObject`): the transpiled declaration would be a\n\
             parse error or a fatal redeclare, so Phorj rejects the name up front.\n\n\
             These words are perfectly good Phorj *value* identifiers — a variable, parameter, field,\n\
             property, or method may be named `var` / `list` / `int` (they map to a legal PHP `$list`\n\
             / `->list()`). But PHP rejects them as a *symbol* name: `function list()` or `class int {}`\n\
             is a PHP parse error, so Phorj rejects them there rather than emitting invalid PHP. The\n\
             check is kind-aware — the type words (`int`/`float`/`object`/…) are legal PHP *function*\n\
             names but illegal as *class* names. Rename the function/class/type (the value/parameter/\n\
             field/method name can keep the word).\n\n\
             `Is` and `Let` (any case) are refused as a class/enum/interface/trait name for a\n\
             different reason: PHP 8.6 deprecates them there, so the transpiled program would print a\n\
             `Deprecated:` line. A FUNCTION named `let`, `is` or `readonly` is not refused:\n\
             it is renamed in the PHP output (`let_`), like a function named after a PHP builtin.\n\
             A function of a library package may have any of these names (`Lib.use(…)`): it is\n\
             renamed the same way. A type may not, in any package.\n\n\
             A declared name that contains `__phorj` is refused too: the compiler gives such names to\n\
             what it adds to a program.\n"
        }
        "E-CASE-ONLY-NAME-CLASH" => {
            "E-CASE-ONLY-NAME-CLASH — two declarations differ only in letter case.\n\n\
             Phorj names are case-sensitive, but PHP's class, function and method names are not, so\n\
             `class Foo` beside `class FOO`, `function fooBar` beside `function foobar`, two methods\n\
             `get` and `gEt` of one class, or two variants `Circle` and `CIRCLE` of one enum would\n\
             transpile to a file PHP refuses to load. The tables compared are the ones PHP keeps: the\n\
             types of a package (classes, enums, interfaces and traits together), its functions, the\n\
             methods of one type (static and instance together) and the variants of one enum. The\n\
             methods of a class include those it inherits, takes from an interface or a trait, or\n\
             names in a `rename` clause: `gEt` in a subclass of a class with `get` is a second method\n\
             here and an override in PHP. Fields, constants and variables are case-sensitive in PHP\n\
             and are not compared. Rename one of the two.\n"
        }
        "E-PKG-PATH" => {
            "E-PKG-PATH — a file's `package` does not match its location.\n\n\
             In a project, the directory under the source root IS the package (folder = path, Go's\n\
             model): `src/app/util/*.phg` must declare `package app.util;`. `package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;` is exempt\n\
             (runnable anywhere). Move the file, or fix its package to match the directory.\n"
        }
        "E-FILE-NAME" => {
            "E-FILE-NAME — a public type lives in a file not named after it.\n\n\
             A file's public face is one thing (the public-surface rule): a non-`main` file that exports\n\
             exactly one public type must be named after it, byte-exactly including casing —\n\
             `public class Circle` lives in `Circle.phg` (not `circle.phg`, not `shapes.phg`). Rename the\n\
             file, or mark the type `private`/`internal` if it is not part of the package's public API.\n\
             A file that declares `main` is exempt (programs mix freely).\n"
        }
        "E-FILE-MULTI-PUBLIC" => {
            "E-FILE-MULTI-PUBLIC — a file declares more than one public type.\n\n\
             A non-`main` file exports at most one public type (class/enum/interface/trait), so its name\n\
             can identify it. Split the extra public types into their own `<TypeName>.phg` files, or mark\n\
             the helpers `private`/`internal` (those ride along free — they are single-file-scoped). This\n\
             keeps Phorj's function-heavy model: free functions and non-public helpers are unconstrained.\n"
        }
        "E-FILE-MIXED-PUBLIC" => {
            "E-FILE-MIXED-PUBLIC — a file mixes a public type with public free function(s).\n\n\
             A non-`main` file is either a *type module* (one public type, named after the file) or a\n\
             *function module* (public free functions, topic-named) — not both. Move the function(s) to\n\
             their own function module, turn them into methods/static methods of the type, or mark them\n\
             `private`/`internal`. `main` files are exempt.\n"
        }
        "E-SHADOW-IMPORT" => {
            "E-SHADOW-IMPORT — a local binding shadows an imported module qualifier.\n\n\
             Everything is namespaced (\"nothing in the wind\"): after `import Core.Output;` the\n\
             name `console` is a module qualifier, so a value binding (variable, parameter, loop or\n\
             match binding) of the same name would make `Console.x()` ambiguous — the run backends\n\
             would read a method call, the transpiler a native. Rename the binding, or drop the\n\
             matching import.\n"
        }
        "E-FINAL-PARENT-METHOD" => {
            "E-FINAL-PARENT-METHOD — a throwable class defines a method PHP's `Exception` marks `final`.\n\n\
             A class that `implements Error` transpiles to one extending PHP's `Exception`, and PHP makes\n\
             seven of its methods `final`:\n\n    \
             getMessage  getCode  getFile  getLine  getTrace  getPrevious  getTraceAsString\n\n\
             Defining one of them used to type-check clean and run fine on both Rust backends, then die on\n\
             the PHP leg with `Fatal error: Cannot override final method Exception::getMessage()` — the\n\
             byte-identity spine broken at RUNTIME, on one leg only. It is now refused here instead, whether\n\
             the method is the class's own, comes from a `use`d trait (an `exclude` does not help: PHP's\n\
             `use` still imports it), or is bound by `rename T.m as getMessage`. PHP method names\n\
             ignore letter case, so `getmessage` is refused too.\n\n\
             Fix it by renaming yours (`getMessageText`, `describe`, …), or by exposing the value as a\n\
             field — a throwable's message is already carried by its constructor, so `getMessage` is\n\
             usually re-inventing what you already have.\n\n\
             `__construct` and `__toString` are NOT final, so a throwable may still have its own\n\
             constructor and its own `#[ToString]`. A class that does NOT implement `Error` is unaffected:\n\
             it never extends `Exception`, so nothing collides.\n"
        }
        "E-ERROR-PARENT" => {
            "E-ERROR-PARENT — a class that implements `Error` extends a class that does not.\n\n\
             In the generated PHP an error class extends `Exception`, and a PHP class has one parent,\n\
             so the other parent would be lost with its fields and methods. Make the parent implement\n\
             `Error` too, or keep an object of it in a field:\n\n    \
             open class AppError implements Error { constructor(public string message) {} }\n    \
             class NotFoundError extends AppError {}\n"
        }
        "E-ERROR-FIELD" => {
            "E-ERROR-FIELD — a field of an error class does not fit the one PHP's `Exception` has.\n\n\
             In the generated PHP a class that implements `Error` extends `Exception`, which has the\n\
             fields `message`, `code`, `file` and `line`. A class may declare them again, but PHP\n\
             refuses a `private` or `static` one, a `file` that is not a `string` and a `line` that is\n\
             not an `int`. This holds for a field of the class, a constructor parameter that becomes a\n\
             field, a property hook and a field a trait brings. Change the declaration, or rename the\n\
             field.\n"
        }
        "E-SHADOW-LOCAL" => {
            "E-SHADOW-LOCAL — a declaration reuses the name of a live local or parameter.\n\n\
             Phorj has block scope; PHP does not. A nested redeclaration therefore means two different\n\
             things on the two legs — the Rust backends make a NEW binding, while the transpiled PHP\n\
             writes through to the OUTER variable. That is a silent wrong answer, and in a nested `for`\n\
             reusing a counter name it silently changes the ITERATION COUNT.\n\n\
             So a declaration is rejected when its name is already bound by a live local or parameter\n\
             IN THE SAME FUNCTION — same scope or an enclosing one. Fix it by renaming the inner one,\n\
             or by ASSIGNING to the existing binding (`a = 2;`) instead of declaring a second one\n\
             (`int a = 2;`) if writing through was what you meant.\n\n\
             A lambda is a new function, but the variables it reads from outside live in its own scope in\n\
             PHP. So a lambda body may not declare a name it also reads from outside: rename one.\n\n\
             These stay legal, and are not shadowing:\n    \
             * sibling blocks reusing a name — the first binding is already dead\n    \
             * sequential `for` loops reusing the counter — the ubiquitous idiom\n    \
             * sibling `match` arms, or sibling binding-`if`s, reusing a binding name\n    \
             * a LAMBDA parameter shadowing an outer local — a lambda starts a new function, and PHP\n      \
               arrow-fn params shadow correctly, so both legs already agree\n    \
               * a method local sharing a FIELD's name — `this.field` is mandatory, so a field is not a\n      \
               local binding and nothing is shadowed\n\n\
             Full 23-row case list: `docs/specs/UNIFIED-SPEC.md#block-scope-shadowing--the-redeclaration-rule`.\n"
        }
        "E-SHADOW-FN" => {
            "E-SHADOW-FN — a local binding shadows a top-level function name.\n\n\
             Functions are first-class values, so a bare `f` resolves to the function and a bare\n\
             `f(…)` calls it. A local binding (variable, parameter, loop or match binding) of the\n\
             same name would hide the function in its block, and a reader of `f(…)` could not tell\n\
             which of the two runs. Rename the binding. Only a function the code can name counts: a\n\
             library's own functions for the library, and never one of `Main`.\n"
        }
        "E-OPT-ASSIGN" => {
            "E-OPT-ASSIGN — an optional `T?` was used where a non-optional `T` is required.\n\n\
             A non-optional value can never be `null`, so a `T?` cannot flow into a `T` binding,\n\
             parameter, field, or return without handling absence first. Unwrap it with `??`\n\
             (default), `?.` (safe access), `if (var x = opt) { … }`, or `opt!` (checked).\n"
        }
        "E-ASSIGN-IMMUTABLE" => {
            "E-ASSIGN-IMMUTABLE — a reassignment targeted an immutable binding.\n\n\
             Bindings are immutable by default. Only a binding declared `mutable` may be reassigned\n\
             with `x = …;`. Declare it `mutable int x = …;` (or `mutable var x = …;`) — or, if it\n\
             never changes, keep it immutable and introduce a new binding instead.\n\n\
             An immutable FIELD with no initializer (and not ctor-promoted) is the one exception: its\n\
             own class's constructor may assign it through `this`, exactly once on every path\n\
             (see E-ASSIGN-IMMUTABLE-TWICE).\n"
        }
        "E-ASSIGN-TYPE" => {
            "E-ASSIGN-TYPE — a reassigned value's type does not match the binding's type.\n\n\
             Reassignment keeps the binding's declared type; the new value must be assignable to it\n\
             (the same rule as the original declaration). Convert the value, or change the binding's\n\
             declared type.\n\n\
             Inside a block that NARROWED the variable (`if (seen instanceof null) { … }`), a direct\n\
             statement of that block is checked against the DECLARED type and the variable then has the\n\
             assigned value's type. An assignment nested deeper is checked against the\n\
             narrowed type: write the condition as one test (`if (seen instanceof null && ok)`), or\n\
             assign outside the narrowed block.\n"
        }
        "E-ASSIGN-UNKNOWN" => {
            "E-ASSIGN-UNKNOWN — a reassignment targeted a name that is not an in-scope local.\n\n\
             `x = …;` reassigns an existing local variable; the name must already be declared in\n\
             scope. Declare it first (`mutable int x = …;`), or check for a typo.\n"
        }
        "E-UNUSED-VALUE" => {
            "E-UNUSED-VALUE — a non-`void`/`empty` result was used as a bare statement and dropped.\n\n\
             Every value a function or expression produces must be used: bind it (`int x = f();`),\n\
             return it, or pass it on. If you genuinely want the side effect and not the value,\n\
             discard it explicitly with `discard f();`. Only `void` and `empty` results (and a\n\
             diverging `never` call like `panic(…)`) may be dropped silently.\n"
        }
        "E-ASSIGN-SET-VISIBILITY" => {
            "E-ASSIGN-SET-VISIBILITY — a field with asymmetric visibility was assigned outside its\n\
             set scope.\n\n\
             `public private(set) mutable int x;` reads everywhere but may be ASSIGNED\n\
             only inside the owning class (`protected(set)`: the owner and its subclasses). Move\n\
             the write into the owning scope — usually behind a method — or widen the `(set)`\n\
             modifier. Transpiles 1:1 to PHP 8.4 asymmetric visibility.\n"
        }
        "E-SET-VIS-IMMUTABLE" => {
            "E-SET-VIS-IMMUTABLE — `private(set)`/`protected(set)` on an immutable member.\n\n\
             Phorj fields are immutable by default; a set-visibility modifier gates assignments,\n\
             and an immutable member has none to gate. Add `mutable`, or drop the `(set)` modifier\n\
.\n"
        }
        "E-SET-VIS-WIDER" => {
            "E-SET-VIS-WIDER — a member's set visibility is wider than its read visibility.\n\n\
             Writes cannot be more visible than reads (`private protected(set)` would let a\n\
             subclass assign a field it cannot read) — PHP rejects the same shape. Narrow the\n\
             `(set)` modifier or widen the read visibility.\n"
        }
        "E-ENTRY-KIND-REQUIRED" => {
            "E-ENTRY-KIND-REQUIRED — `#[Entry]` without a usable `EntryKind` variant.\n\n\
             The entry role is DECLARED, not inferred: write `#[Entry(kind: EntryKind.Cli)]`\n\
             for a `phg run` entry, or `#[Entry(kind: EntryKind.Web)]` for `phg serve`. This fires when the\n\
             `kind:` is missing entirely (bare `#[Entry]` — the retired signature-inference form),\n\
             when `kind:` is not an `EntryKind` variant at all (e.g. a literal), or when it names the\n\
             `EntryKind` enum with no variant (`kind: EntryKind` — add `.Cli`/`.Web`).\n"
        }
        "E-ENTRY-KIND-UNKNOWN" => {
            "E-ENTRY-KIND-UNKNOWN — `#[Entry(kind: …)]` that does not name a known `EntryKind` variant.\n\n\
             This fires two ways: the qualifier is not `EntryKind` (nor the fully-qualified\n\
             `Core.Runtime.EntryKind`) — e.g. `kind: Foo.Cli` — or the variant name is unrecognized —\n\
             e.g. `kind: EntryKind.Banana`. The active kinds are `Cli`, `Web` and `WebStart`;\n\
             `Desktop`/`Mobile`/`Worker`/`Embedded` are reserved (recognized, not yet built).\n\
             Use `#[Entry(kind: EntryKind.Cli)]` or `#[Entry(kind: EntryKind.Web)]`.\n"
        }
        "E-ENTRY-KIND-RESERVED" => {
            "E-ENTRY-KIND-RESERVED — `#[Entry(kind: …)]` naming a reserved-but-unbuilt kind.\n\n\
             `Desktop`/`Mobile`/`Worker`/`Embedded` are recognized for forward-compatibility but not\n\
             yet implemented. The active kinds are `Cli`, `Web` and `WebStart`.\n"
        }
        "E-ENTRY-SIG" => {
            "E-ENTRY-SIG — an `#[Entry(kind: …)]` function whose signature does not match its kind.\n\n\
             The role is declared by `kind:` and the signature must AGREE with it: a\n\
             `Cli` entry is `(): void`, `(): int`, `(List<string>): void` or `(List<string>): int`\n\
             (an `int` return is the process exit status); a `Web` entry is `(): void`, whose body\n\
             calls `Http.serve(cfg, handler)` — the handler is a closure ARGUMENT, not the entry\n\
             itself. The legacy `(Request): Response` web entry is RETIRED and no longer\n\
             checks at all: S3.3c removed it from the serve runtime, and S3.3d\n\
             narrowed this gate so you hit it here rather than at startup. `phg explain\n\
             E-SERVE-NO-HANDLER` carries the before/after migration.\n\n\
             `(): void` is legal for BOTH kinds, which is not a contradiction: the role comes from\n\
             `kind:`, not from the shape. What a `Web` entry may NOT borrow are the Cli-only shapes —\n\
             `(): int` is a process exit code and `(List<string>)` is argv, and neither means\n\
             anything to a server.\n\n\
             A `WebStart` function is run once by `phg serve`, before the `Web` entry, and its value is\n\
             given to the `Web` entry on every worker: `function start(): string` and then\n\
             `function web(string token): void`. It takes no parameter and returns plain data, which\n\
             can be copied to a worker: a `string`, `int`, `bool`, `bytes`, or a list or map of them.\n\n\
             Config parameters are not part of the shape: `#[Config]` providers are injected by a\n\
             pre-check that erases the parameters before this rule runs, so\n\
             `function web(Http.ServeConfig cfg): void` is checked as `(): void`.\n\
             Adjust the signature to the declared kind's shape.\n"
        }
        "E-NO-ENTRY-FOR-ROLE" => {
            "E-NO-ENTRY-FOR-ROLE \u{2014} the verb does not match the entry the program declares.\n\n\
             `phg run` runs the `#[Entry(kind: EntryKind.Cli)]` function; `phg serve` runs the\n\
             `#[Entry(kind: EntryKind.Web)]` one. This error means the program declares\n\
             one of them and you asked for the other \u{2014} so the fix is almost always a different\n\
             command, not a different program.\n\n\
             \x20   phg run app.phg      # app.phg declares only kind: EntryKind.Web\n\
             \x20   phg serve app.phg    # <- what you meant\n\n\
             On a terminal, `phg` offers to run the other verb for you; the answer defaults to NO, and\n\
             the prompt is skipped entirely when the session is not interactive \u{2014} the check is on\n\
             STDIN and STDERR, the two streams the prompt uses, so a pipe or a CI run never blocks on\n\
             a question nobody is there to answer. Redirecting only stdout\n\
             (`phg run app.phg > out.txt` from a terminal) still prompts, which is correct: the\n\
             conversation is with the terminal, not with the program's output. It is also skipped for `-e` and stdin sources, and for\n\
             `phg serve <dir>`, because `phg run` takes neither a directory nor inline source \u{2014}\n\
             the suggestion would name a command that cannot run.\n\n\
             A program may declare BOTH kinds (at most one of each \u{2014} `E-DUPLICATE-ENTRY-KIND`),\n\
             in which case both verbs work and this error cannot occur.\n\n\
             NOT this error: a program with NO entry at all is a library. `phg run` reports `no entry\n\
             point` and `phg serve` reports `E-SERVE-NO-HANDLER`, because there is no other verb to\n\
             suggest. A `kind:` that is reserved-but-unbuilt (Desktop/Mobile/Worker/Embedded) declares\n\
             no active role either and reports `E-ENTRY-KIND-RESERVED`.\n"
        }
        "E-SERVE-NO-HANDLER" => {
            "E-SERVE-NO-HANDLER — `phg serve` found nothing registered to handle requests.\n\n\
             A web entry is a closure FACTORY: `#[Entry(kind: EntryKind.Web)] function web(): void`\n\
             whose body calls `Http.serve(cfg, handler)`. `serve` REGISTERS the handler and returns;\n\
             the runtime then calls that handler once per request. If the entry returns without\n\
             calling it, no request can ever be answered — so this is a startup error rather than a\n\
             server that accepts connections and 500s on every one of them.\n\n\
             MIGRATING FROM `respond`/`handle`: the named `respond(bytes): bytes`\n\
             entry, and the `handle(Request): Response` entry that `import Core.Http` used to wrap in\n\
             a synthesized `respond`, are BOTH retired. Move the old body into a closure:\n\n\
             \x20   // before\n\
             \x20   #[Entry(kind: EntryKind.Web)] function handle(Request req): Response { … }\n\n\
             \x20   // after\n\
             \x20   #[Entry(kind: EntryKind.Web)] function web(): void {\n\
             \x20     Http.serve(new ServeConfig(), function(Request req): Response { … });\n\
             \x20   }\n\n\
             The handler is now an ordinary value, so it can capture state that persists across\n\
             requests — which a top-level entry could not.\n\n\
             `phg check` now REJECTS the old shape outright with\n\
             `E-ENTRY-SIG`, so you normally meet the retirement at check time rather than here.\n\
             This code remains the startup guard for the other way a program can be unservable:\n\
             a well-formed `(): void` entry that simply never calls `Http.serve`.\n"
        }
        "E-DIRECTION-CONTROL" => {
            "E-DIRECTION-CONTROL — the source holds a raw Unicode direction control.\n\n\
             U+202A to U+202E and U+2066 to U+2069 change the order in which text is SHOWN, not the\n\
             order in which it runs. One of them in a comment or a string can make a line look\n\
             harmless in an editor or a review and do something else (the Trojan Source attack,\n\
             CVE-2021-42574), so the whole file is refused, comments included.\n\n\
             Fix: delete the character. When the program needs it as text, write the escape:\n\n\
             \x20   string s = \"\\u{202E}\";        // in a string\n\
             \x20   Html h = html\"&#x202E;\";      // in an `html` template\n"
        }
        "W-INVISIBLE-CHARACTER" => {
            "W-INVISIBLE-CHARACTER — the source holds a character that draws nothing.\n\n\
             A zero-width space, a joiner, a byte-order mark or a control character is part of the\n\
             program but nobody reading it can see it: two names or two texts can look the same and\n\
             differ. The program still runs. One warning is given per line.\n\n\
             A joiner or a variation selector inside an emoji or a word is not reported.\n\n\
             Fix: delete the character, or write the escape: `\\u{200B}` in a string,\n\
             `&#x200B;` in an `html` template.\n"
        }
        "W-SERVE-CONFIG-OVERRIDDEN" => {
            "W-SERVE-CONFIG-OVERRIDDEN — a `phg serve` flag overrode the program's `ServeConfig`.\n\n\
             Not an error, and not something to fix: it is the ruled precedence being explicit.\n\
             The registered `Http.ServeConfig` is the DEFAULT source for what the serve loop binds;\n\
             a flag you actually passed, whose value DIFFERS, wins — and says so rather than\n\
             quietly discarding what the program asked for.\n\n\
             \x20   // serve.phg\n\
             \x20   Http.serve(new ServeConfig(port: 3000, workers: 4), handler);\n\n\
             \x20   $ phg serve serve.phg                          -> binds 127.0.0.1:3000, 4 workers\n\
             \x20   $ phg serve serve.phg --address 127.0.0.1:8080 -> binds 8080, and prints this\n\n\
             To silence it, remove the flag (let the program decide) or remove the field from the\n\
             `ServeConfig` (let the command line decide). A flag that merely RESTATES what the config\n\
             already says is not an override and prints nothing.\n\n\
             ONE LIMITATION worth knowing: on the config side, \"set\" is inferred by VALUE, because a\n\
             constructed object carries no provenance — `new ServeConfig()` fills `port` with 8080 and\n\
             nothing distinguishes that from a program that wrote `port: 8080` by hand. So a field left\n\
             at its class default reads as unset. In particular `new ServeConfig(timeout: 0)` cannot\n\
             express \"no timeout\" (0 IS the default); use `--timeout 0`, where the flag being present\n\
             is itself the signal. KNOWN_ISSUES section SERVE-CONFIG-PROVENANCE.\n"
        }
        "E-ENTRY-TARGET" => {
            "E-ENTRY-TARGET — `#[Entry]` on an instance method.\n\n\
             An entry runs before any instance exists. Put `#[Entry(kind: …)]` on a top-level function\n\
             or a class `static` method: `class App { #[Entry(kind: EntryKind.Cli)] static function run(): void { … } }`.\n"
        }
        "E-DUPLICATE-ENTRY-KIND" => {
            "E-DUPLICATE-ENTRY-KIND — more than one `#[Entry]` of the same kind.\n\n\
             A program declares at most ONE entry per kind. A `Cli` and a `Web` entry may coexist\n\
             (`phg run` uses the `Cli` one, `phg serve` the `Web` one, after the `WebStart` one if\n\
             there is one), but two of the same kind are ambiguous. Remove the extra, or give it a different kind.\n"
        }
        "E-ERROR-NAME" => {
            "E-ERROR-NAME — a throwable type whose name does not say it is one.\n\n\
             Any class that implements `Error` (directly, via a parent class, or via interface\n\
             extends) must be named `*Error` or `*Exception`: a `catch (InvalidUrl e)`\n\
             reads like a value type at every site — import, catch, throws clause — while\n\
             `catch (InvalidUrlError e)` is unambiguous everywhere. Rename the type; both\n\
             suffixes are accepted (`Error` matches the stdlib, `Exception` the PHP habit).\n"
        }
        "E-NULL-TYPE" => {
            "E-NULL-TYPE — `null` was written by itself in type position.\n\n\
             `null` is only a nullable-union member: `A | B | null` — which is the same\n\
             type as the canonical `(A | B)?` (the formatter canonicalizes). For a single type,\n\
             write the optional `T?`. There is no standalone `null` type: a binding that could\n\
             only ever hold null holds no information.\n"
        }
        "E-PIPE-PLACEHOLDER" => {
            "E-PIPE-PLACEHOLDER — a pipe placeholder `%` appeared somewhere other than a whole\n\
             argument of the pipe's top-level call.\n\n\
             `%` stands for the piped value in whole-argument slots of the pipe's own call —\n\
             `x |> f(%, 2)` means `f(x, 2)`, and several slots are fine (`x |> f(%, %)` evaluates\n\
             `x` once). It cannot sit inside a larger expression (`f(% + 1)`) or a nested call\n\
             (`f(g(%))`) — nesting is the lambda's job: `x |> (v => f(g(v), v + 1))`.\n"
        }
        "E-PIPE-LAMBDA-CONTEXT" => {
            "E-PIPE-LAMBDA-CONTEXT — a pipe lambda `(v => …)` was used as a plain value.\n\n\
             A contextually-typed pipe lambda omits its parameter type, which flows from the piped\n\
             value — so it only means something as the direct right-hand side of `|>`.\n\
             Because `|>` binds looser than arithmetic, `x |> (v => …) + 1` applies the `+ 1` to\n\
             the lambda itself, stranding it without a pipe. Parenthesize the pipe —\n\
             `(x |> (v => …)) + 1` — or write a fully-typed lambda `function(T v) => …` if you\n\
             really mean to operate on the function value.\n"
        }
        "E-ASSIGN-TARGET" => {
            "E-ASSIGN-TARGET — the left side of `=` is not an assignable place.\n\n\
             Assignable: a `mutable` local (`x = …`); a class field through any object (`o.f = …`,\n\
             `this.f = …`); and a VALUE place — a local, then any chain of `[i]` and named-tuple `.f`\n\
             steps (`xs[i] = …`, `g[i][j] = …`, `kept[0].tags = …`, `t.inner.x = …`). A\n\
             value place cannot start at a class field or a call result (`this.xs[0] = …`,\n\
             `b.row.id = …`, `f().x = …`), and `?.` is never a target. Copy the value into a\n\
             `mutable` local, assign, and store it back.\n"
        }
        "E-HOOK-NO-GET" => {
            "E-HOOK-NO-GET — a property hook with no `get` was read.\n\n\
             A property hook may be read-only, write-only, or both. Reading one that declares only a\n\
             `set` is not allowed. Add a `get => …;` clause, or do not read this property.\n"
        }
        "E-HOOK-NO-SET" => {
            "E-HOOK-NO-SET — a property hook with no `set` was assigned.\n\n\
             A read-only computed property (only a `get`) cannot be assigned. Add a `set(T v) { … }`\n\
             clause to make it writable, or do not assign this property.\n"
        }
        "E-HOOK-TYPE" => {
            "E-HOOK-TYPE — a property hook's `get` result or `set` parameter does not match its type.\n\n\
             A hook `T name { … }` reads as `T`, so its `get` expression must yield `T`; its `set`\n\
             parameter must be declared `set(T v)`. Align the get expression / set parameter with the\n\
             hook's declared type.\n"
        }
        "E-HOOK-DUP" => {
            "E-HOOK-DUP — a property hook collides with another member.\n\n\
             A hook is virtual (it has no storage), so its name must be distinct from every field,\n\
             static, method, and other hook in the class. Rename the hook or the colliding member.\n\n\
             The same holds for a field of the class and a hook it inherits, or a hook of a trait it\n\
             uses: the field would hide the hook. The other way is fine, a class may declare a hook over\n\
             a field or a hook it gets from elsewhere.\n"
        }
        _ => return None,
    })
}

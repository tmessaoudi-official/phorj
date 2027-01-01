//! `phg explain` sub-catalog: decimals, variadics, named args, default params, interfaces, class inheritance, traits, abstract/override
//! (M-Decomp, Invariant 13 — dispatched from `explain/mod.rs`; same
//! `text(code) -> Option<&'static str>` contract as `explain_config`).

/// Explanation text for a code in this band, or `None` when `code` is not this catalog's.
pub(super) fn text(code: &str) -> Option<&'static str> {
    Some(match code {
        "E-ORDER-LIST" => {
            "E-ORDER-LIST — a `List<T>` was used with `< > <= >=` or `<=>`. Lists are not orderable.\n\n\
             Ordering is a **tuple** capability. A tuple's arity is fixed at compile time,\n\
             so element-wise lexicographic order and PHP's own count-first array rule provably give\n\
             the same answer for every input — which is what lets `(a, b) <=> (c, d)` transpile to\n\
             PHP's `<=>` with no divergence.\n\n\
             A list's arity is a runtime property, and there the two rules DISAGREE: PHP compares\n\
             counts first, so `[2] <=> [1, 1]` is `-1`, while lexicographic order says `+1`. Phorj\n\
             refuses rather than pick one and silently diverge from its own PHP leg on the other.\n\n\
             Fixes:\n\
             \t• Use a tuple — `(a, b)` instead of `[a, b]` — when the arity really is fixed.\n\
             \t• Compare explicitly (length first, then elements) when it is not.\n\
             \t• Sorting a list is unaffected: `List.sort`/`sortWith`/`sortDescending` all work.\n"
        }
        "E-NOT-ORDERED" => {
            "E-NOT-ORDERED — values of a type that has no order were ordered.\n\n\
             `int`, `float`, `string`, `bool`, `decimal`, `bytes` and tuples of them are ordered:\n\
             numbers by value, `false` before `true`, strings and bytes byte by byte, a tuple by its\n\
             first position that differs. `List.sort`, `sortDescending`, `min` and `max` need such\n\
             elements; `List.sortBy`, `minBy` and `maxBy` need such keys. A list, a map, an object, an\n\
             enum, a union and an optional have no order.\n\n\
             Fixes:\n\
             \t• Order by a key that has one: `List.sortBy(people, function(Person p) => p.name)`.\n\
             \t• Compare two elements yourself: `List.sortWith`.\n\
             \t• Drop the nulls of a `List<T?>` first.\n\
             \t• In generic code, ask for an ordered type: `import Core.Bound.Ordered;` and\n\
             \t  `function top<T: Ordered>(List<T> xs): T? { return List.max(xs); }`. `<`, `>`, `<=`,\n\
             \t  `>=` and `<=>` then work on two `T` values too.\n"
        }
        "E-BOUND-AS-TYPE" => {
            "E-BOUND-AS-TYPE — a bound the compiler knows was used as a type.\n\n\
             `Core.Bound.Ordered` and `Core.Bound.Key` say something of a type parameter and name no\n\
             values: neither is the type of a variable, a parameter or a field, and no class implements\n\
             one. A type satisfies `Ordered` by being ordered (see `phg explain E-NOT-ORDERED`), and\n\
             `Key` by being `int`, `bool` or `string` (see `phg explain E-MAP-KEY`).\n\n\
             Write `function f<T: Ordered>(T x)` instead of `function f(Ordered x)`.\n"
        }
        "E-BOUND-FN-VALUE" => {
            "E-BOUND-FN-VALUE — a function whose type parameter is bounded `Ordered` or `Key` was\n\
             used as a value.\n\n\
             A function type such as `(T, T) => T` has no place for the bound, so the code that calls the\n\
             value could pass a type that does not meet it.\n\n\
             Call the function directly, or pass a lambda that calls it with types that are known:\n\
             `function(int a, int b) => big(a, b)`.\n"
        }
        "E-ORDER-TUPLE-SHAPE" => {
            "E-ORDER-TUPLE-SHAPE — two tuples of different shapes were ordered.\n\n\
             Tuple ordering is lexicographic over matching positions, so both sides must have the\n\
             same arity AND the same type at each position. `(int, int) < (int, int, int)` and\n\
             `(int, int) < (int, float)` are both rejected.\n\n\
             This is the same no-coercion stance the scalar rule takes: `1 < 2.0` is an error too.\n\
             Convert the differing position explicitly, or compare the shared prefix.\n"
        }
        "E-SPACESHIP-OPERANDS" => {
            "E-SPACESHIP-OPERANDS — `<=>` got operands it cannot compare.\n\n\
             `<=>` yields `-1`, `0` or `1` and accepts two `int`s, two `float`s, two `decimal`s, or two\n\
             tuples of the same shape (recursively). Both sides must be the SAME type — there is no implicit\n\
             widening, so `1 <=> 2.0` is rejected like `1 < 2.0` is.\n\n\
             It is the one comparison operator that produces an `int` rather than a `bool`, which is\n\
             what makes it usable directly as a `List.sortWith` comparator:\n\n\
             \tList.sortWith(rows, function(Row a, Row b) => (a.tier, a.position) <=> (b.tier, b.position))\n\n\
             NaN yields `1` for every pairing, matching PHP exactly.\n"
        }
        "E-ORDER-OPERANDS" => {
            "E-ORDER-OPERANDS — an ordering operator got a type that has no order.\n\n\
             `< > <= >=` and `<=>` accept `int`, `float`, `decimal`, and tuples of those. They do not\n\
             take strings or bools as written; maps, sets, objects and enums have no order at all.\n\n\
             Compare an explicit key instead (a field, a length, an ordinal). To sort, `List.sort`\n\
             and `List.sortBy` do order strings, bools and bytes, and `List.sortWith` takes a\n\
             comparator that spells out the ordering you mean.\n"
        }
        "E-DECIMAL-FLOAT-MIX" => {
            "E-DECIMAL-FLOAT-MIX — `decimal` and `float` were mixed in one operation.\n\n\
             `decimal` is exact fixed-point (money/fixed-point math); `float` is binary IEEE-754\n\
             (inexact for values like `0.1`). Phorj keeps them as **distinct** types with NO\n\
             implicit coercion — mixing a `float` into money is exactly the bug `decimal` exists to\n\
             prevent. So `1.50d + 1.5`, or comparing a `decimal` with a `float`, is rejected.\n\n\
             The one ergonomic edge is `int`: `decimal + int` (either order) widens the int to a\n\
             scale-0 `decimal` and stays `decimal` (qty/count math). To combine with a `float`,\n\
             convert explicitly first — there is no silent bridge.\n"
        }
        "E-DECIMAL-DIV" => {
            "E-DECIMAL-DIV — decimal division semantics (informational; no longer a compile error).\n\n\
             As of 2026-06-27, `decimal` supports both `%` and `/` as operators:\n\n\
             \t• `%` (remainder) is always exact — no rounding, result scale = max(operand scales).\n\
             \t• `/` is *exact-or-fault*: it returns the exact quotient when it terminates\n\
             \t  (`10.0d / 4.0d → 2.5`, `1d / 8d → 0.125`, minimal form), and FAULTS at runtime when\n\
             \t  the quotient does not terminate (`1d / 3d`) — no silent precision loss.\n\n\
             For a *rounded* quotient, name the scale and rounding mode explicitly:\n\n\
             \timport Core.Decimal;\n\
             \tdecimal unit = Decimal.div(10.00d, 3d, 2, new HalfEven());  // 3.33\n\
             \tdecimal cents = Decimal.round(2.345d, 2, new HalfUp());     // 2.35\n\n\
             `mode` is a `RoundingMode` (`HalfUp`/`HalfDown`/`HalfEven`/`Up`/`Down`/`Ceiling`/`Floor`,\n\
             injected when you import `Core.Decimal`). A zero divisor faults; so does a result past\n\
             i128 range.\n"
        }
        "E-DECIMAL-LITERAL" => {
            "E-DECIMAL-LITERAL — a `decimal` literal is malformed or out of range.\n\n\
             A `decimal` literal is digits with an optional fractional part and a `d` suffix\n\
             (`19.99d`, `100d`, `1.500d`); the scale is the count of fractional digits in the text\n\
             (so `1.50d` is scale 2 and `1.500d` is scale 3). An exponent is not allowed (`1e3d` is\n\
             rejected — write the digits out), and a literal whose unscaled value exceeds the\n\
             i128 range is a compile-time error (not a runtime fault). For dynamic/string input,\n\
             use `Decimal.of(s)` (returns `decimal?`, `null` on a bad string).\n"
        }
        "E-LEADING-ZERO" => {
            "E-LEADING-ZERO — an integer literal starts with a `0` (`0755`, `007`).\n\n\
             PHP reads `0755` as OCTAL (493); phorj used to read it as decimal 755, a silent difference\n\
             for anyone with PHP muscle memory, so a leading-zero integer is refused.\n\
             Write what you mean:\n\n\
             \t0o755   // octal 493 — explicit\n\
             \t755     // decimal 755\n\n\
             `0` alone, a float such as `0.5` or `007.5`, and the `0x` / `0b` / `0o` prefixes stay legal.\n\
             The PHP lifter turns `0755` into its value, 493.\n"
        }
        "E-VARIADIC-UNSUPPORTED" => {
            "E-VARIADIC-UNSUPPORTED — a variadic parameter (`...`) on a method or lambda.\n\n\
             Variadic parameters (`int ...nums`) are supported on FREE FUNCTIONS in v1; a\n\
             call gathers the trailing arguments into a `List<int>`. Methods and lambdas are a\n\
             follow-on slice — for them, declare an explicit `List<int>` parameter and pass a list.\n"
        }
        "E-VARIADIC-NOT-LAST" => {
            "E-VARIADIC-NOT-LAST — a variadic parameter is not the last parameter.\n\n\
             Only the FINAL parameter may be variadic (`...`), because it collects every remaining\n\
             argument. Move it to the end: `function log(string tag, int ...codes)`.\n"
        }
        "E-VARIADIC-DEFAULT" => {
            "E-VARIADIC-DEFAULT — a variadic parameter has a default value.\n\n\
             A variadic parameter (`int ...nums`) already defaults to an empty list when no trailing\n\
             arguments are passed, so an explicit `= …` default is redundant and not allowed.\n"
        }
        "E-NAMED-ARG-UNKNOWN" => {
            "E-NAMED-ARG-UNKNOWN — a named argument names no parameter.\n\n\
             `f(colour: …)` requires `f` to declare a parameter `colour`. Check the spelling against\n\
             the function/constructor's parameter names.\n"
        }
        "E-NAMED-ARG-DUPLICATE" => {
            "E-NAMED-ARG-DUPLICATE — a parameter is supplied twice.\n\n\
             Each parameter may be given once — either positionally or by name, not both, and not by\n\
             two `name:` arguments. Remove the duplicate.\n"
        }
        "E-NAMED-ARG-POSITIONAL-AFTER" => {
            "E-NAMED-ARG-POSITIONAL-AFTER — a positional argument follows a named one.\n\n\
             Once you start naming arguments, the rest must be named too (a trailing positional has no\n\
             unambiguous slot). Put all positional arguments before every `name:` argument.\n"
        }
        "E-NAMED-ARG-MISSING" => {
            "E-NAMED-ARG-MISSING — a required parameter got no value.\n\n\
             A named call must still supply every required (non-defaulted) parameter, positionally or\n\
             by name. Add the missing one.\n"
        }
        "E-NAMED-ARG-MISPLACED" => {
            "E-NAMED-ARG-MISPLACED — `name: value` outside a call's argument list.\n\n\
             Named arguments are only meaningful in a function/constructor/method call. Write just the\n\
             value in other positions.\n"
        }
        "E-NAMED-ARG-UNSUPPORTED" => {
            "E-NAMED-ARG-UNSUPPORTED — named arguments in an unsupported position.\n\n\
             v1 supports named arguments on non-generic, non-overloaded free functions, constructors,\n\
             and methods. They are not yet supported on stdlib natives, generic/overloaded calls, or\n\
             together with a variadic parameter — call those positionally.\n"
        }
        "E-DEFAULT-PARAM-ORDER" => {
            "E-DEFAULT-PARAM-ORDER — a required parameter follows a defaulted one.\n\n\
             A parameter with a default value (`int y = 10`) makes that argument optional, so every\n\
             parameter after it must also have a default — otherwise a call that omits the default\n\
             would leave a later required argument unfilled. Move all defaulted parameters to the end:\n\
             `function f(int x, int y = 1, int z = 2)`.\n"
        }
        "E-DEFAULT-PARAM-EXPR" => {
            "E-DEFAULT-PARAM-EXPR — a default value is not a literal constant.\n\n\
             A default parameter value must be a literal — a number (a negative one too), string,\n\
             bool, bytes, `null` — or a ZERO-payload enum variant construction (`new Mode.Fast()`):\n\
             both are compile-time-known. Arbitrary or side-effecting expressions (a\n\
             function call, a field read, a payload-carrying variant) are not allowed: the default is\n\
             inlined at each call site, so a constant keeps it predictable and byte-identical across\n\
             the backends. Use a literal/variant, or compute the value inside the body.\n"
        }
        "E-DEFAULT-PARAM-TYPE" => {
            "E-DEFAULT-PARAM-TYPE — a default value's type does not match the parameter.\n\n\
             The default literal must be assignable to the parameter's declared type (`int x = 3` ok;\n\
             `int x = \"no\"` is not). `null` is allowed only for an optional parameter (`int? x = null`).\n"
        }
        "E-CTOR-DEFAULT-GENERIC" => {
            "E-CTOR-DEFAULT-GENERIC — a generic class constructor cannot take default parameters yet.\n\n\
             Construction of a generic class infers its type arguments FROM the constructor call's\n\
             arguments, and the default fill runs before that inference — a defaulted (omittable)\n\
             argument could leave a type parameter unconstrained. Drop the default or use a static\n\
             factory on the generic class. The fill covers the constructors of non-generic classes\n\
             only; a generic class needs inference that accounts for the fill, not built yet.\n"
        }
        "E-DEFAULT-PARAM-CONTEXT" => {
            "E-DEFAULT-PARAM-CONTEXT — a null-safe call omits a defaulted argument.\n\n\
             Functions, methods and constructors may declare trailing default values, and a call that\n\
             omits them gets them filled in. A null-safe call `c?.m()` is the one call form the fill\n\
             does not cover yet: pass every argument explicitly there (`c?.m(1)`).\n"
        }
        "E-IFACE-IMPL" => {
            "E-IFACE-IMPL — a name in `implements`/`extends` is not an interface.\n\n\
             A class `implements` declared interfaces, and an interface `extends` other interfaces. A\n\
             name that resolves to a class, enum, or nothing cannot appear there. Declare the missing\n\
             `interface`, or remove the name.\n"
        }
        "E-IFACE-UNIMPL" => {
            "E-IFACE-UNIMPL — a class does not implement an interface method.\n\n\
             A class that `implements I` must provide every method of `I` and its `extends` chain. PHP\n\
             would fatal at class-declaration time, so Phorj rejects it up front. Add the missing\n\
             method (matching the interface's signature) to the class.\n"
        }
        "E-IFACE-SIG" => {
            "E-IFACE-SIG — a class method's signature does not match the interface's.\n\n\
             An implementing method must match the interface method's parameter types and return type\n\
             exactly (no variance this slice). Align the class method's signature with the interface\n\
             declaration.\n\n\
             An interface that extends another follows the same rule: a method it declares again keeps\n\
             the parent's parameter and return types, and two parents may not give one name two\n\
             signatures. Where it extends a generic one without declaring its type parameter\n\
             (`interface Some extends Put {}`), nobody below can name that type: messages call it\n\
             `parent's T`. Declare it in between, `interface Some<T> extends Put {}`. A method that\n\
             takes any type (`function put<U>(U x)`) answers it, when it asks no bound.\n"
        }
        "E-IFACE-VIS" => {
            "E-IFACE-VIS — a class implements an interface method with reduced visibility.\n\n\
             Interface methods are public, so an implementing method must be public too — declaring it\n\
             `private` or `protected` REDUCES the method's visibility, which PHP fatals on at class\n\
             declaration and which would otherwise let the method be reached (and its visibility\n\
             bypassed) through an intersection-typed receiver. Make the implementing method\n\
             public.\n"
        }
        "E-IFACE-CYCLE" => {
            "E-IFACE-CYCLE — interfaces form an `extends` cycle.\n\n\
             `interface A extends B` while `B extends A` (directly or transitively) has no well-founded\n\
             method set. Break the cycle so every interface's `extends` chain bottoms out.\n"
        }
        "E-EXTEND-FINAL" => {
            "E-EXTEND-FINAL — a class extends a non-`open` class.\n\n\
             Phorj is final-by-default (M-RT S6): a class can only be a parent if it is declared\n\
             `open class`. Mark the parent `open` to allow extension, or remove the `extends`. (This is\n\
             the inheritance dual of the `mutable` opt-in — safe by default, opt into the power.)\n"
        }
        "E-EXTEND-UNKNOWN" => {
            "E-EXTEND-UNKNOWN — a class extends a name that is not a class.\n\n\
             `extends` lists parent *classes*; the name resolved to an interface, enum, or nothing.\n\
             Use `implements` for interfaces, or declare the missing parent class.\n"
        }
        "E-MI-CYCLE" => {
            "E-MI-CYCLE — classes form an `extends` cycle.\n\n\
             `class A extends B` while `B extends A` (directly or transitively) has no well-founded\n\
             member set. Break the cycle so every class's `extends` chain bottoms out at a root class.\n"
        }
        "E-MI-CONFLICT" => {
            "E-MI-CONFLICT — a method is inherited from more than one parent.\n\n\
             Under multiple inheritance (`class C extends A, B`, M-RT S6b), if two parents each supply a\n\
             method of the same name Phorj will not silently pick one. Resolve it in C's body with a\n\
             clause: `use P.m` (pick parent P's `m`) or `exclude P.m` (drop one), or override by declaring\n\
             `function m(…)` in C. `rename P.m as n` adds a second name and removes none, so it keeps the\n\
             loser reachable beside one of these. A diamond where both arms reach the *same* declaring\n\
             method auto-merges and is never a conflict.\n\n\
             A trait counts as a parent here, and so does the alias a `rename P.m as n` clause makes: an\n\
             alias onto a name C already gets elsewhere (one a `use` clause settled, or a method C\n\
             inherits) is a second source for that name, and the same error.\n"
        }
        "E-MI-CLAUSE" => {
            "E-MI-CLAUSE — a `use`, `rename` or `exclude` clause names nothing, or leaves nothing.\n\n\
             A clause such as `use P.m` works on a method the class gets from a parent listed after\n\
             `extends` or from a trait it composes with `use`. It is refused when `P` is neither, when\n\
             `P` has no method `m`, and when the clauses together leave `m` with no source at all\n\
             (`exclude` for every trait that has it, with no parent and no own method behind them): the\n\
             class would lose a method its parents or interfaces promise. Keep one source, or declare\n\
             `m` in the class.\n"
        }
        "E-USE-UNKNOWN" => {
            "E-USE-UNKNOWN — a `use` clause names something that is not a declared trait.\n\n\
             A class composes a trait with `use T;` (M-RT S8). The name must resolve to a `trait`, not a\n\
             class, interface, or undeclared name. If you meant to inherit a class, use `extends` (a\n\
             class is an *is-a* supertype); `use` is for *has-the-behavior-of* horizontal reuse. Declare\n\
             the trait with `trait T { … }`.\n"
        }
        "E-USE-AS-TYPE" => {
            "E-USE-AS-TYPE — a trait was used where a type is expected.\n\n\
             A trait (M-RT S8) is horizontal reuse, NOT a type: you cannot type a variable/parameter/\n\
             field as a trait, and `instanceof T` on a trait is rejected. Compose it into a class with\n\
             `use T;` and type values by the class (or by an interface the class implements).\n"
        }
        "E-TRAIT-CTOR-COLLISION" => {
            "E-TRAIT-CTOR-COLLISION — a class composes constructors from two or more traits.\n\n\
             A `use`d trait's constructor becomes the class's constructor (M-RT S8). A class can adopt at\n\
             most one — two trait constructors would collide (PHP fatals on this). Resolve it by giving\n\
             the class its own `constructor(…)` (which wins and runs the trait initializers explicitly),\n\
             or by composing only one ctor-bearing trait.\n"
        }
        "W-TRAIT-CTOR-SHADOWED" => {
            "W-TRAIT-CTOR-SHADOWED — a class's own constructor shadows a `use`d trait's constructor.\n\n\
             When a class declares its own `constructor` AND composes a trait that also has one, the\n\
             class's ctor wins and the trait's never runs (PHP P1). This is a warning, not an error —\n\
             intentional if you meant to override. If the trait's initializer must run, call it from the\n\
             class ctor or drop the class ctor.\n"
        }
        "W-TRAIT-CTOR-PARENT-SKIPPED" => {
            "W-TRAIT-CTOR-PARENT-SKIPPED — a trait constructor runs instead of the parent's.\n\n\
             When a class `extends` a parent that has a constructor AND composes a trait that also has\n\
             one (with no class ctor of its own), the trait's constructor wins and the parent's is NOT\n\
             auto-run (PHP P2). A warning so the silent skip is visible: give the class its own ctor that\n\
             initializes the parent if that matters.\n"
        }
        "E-MI-FIELD-CONFLICT" => {
            "E-MI-FIELD-CONFLICT — a field is inherited from more than one parent.\n\n\
             Under multiple inheritance (`class C extends A, B`, M-RT S6c), if two parents each declare\n\
             an instance field of the same name Phorj will not silently pick one. Unlike a method\n\
             collision there are no `use`/`rename`/`exclude` clauses — PHP has no `insteadof` for\n\
             properties. Resolve it by redeclaring the field in C (or renaming it in a parent). A\n\
             diamond where both arms reach the *same* declaring field auto-merges and is never a\n\
             conflict, unless one arm no longer declares the type parameter the field's type names:\n\
             each arm then has a type of its own for it. Static fields and property hooks follow the\n\
             same rule.\n"
        }
        "E-ABSTRACT-INSTANTIATE" => {
            "E-ABSTRACT-INSTANTIATE — an abstract class cannot be instantiated.\n\n\
             An `abstract class` (M-RT S6b) may have bodyless `abstract function` methods, so it has no\n\
             complete behavior to construct. Instantiate a concrete subclass that implements every\n\
             abstract method instead.\n"
        }
        "E-ABSTRACT-UNIMPL" => {
            "E-ABSTRACT-UNIMPL — a concrete class leaves an abstract method unimplemented.\n\n\
             A non-`abstract` class must provide a body for every `abstract` method it declares or\n\
             inherits. Implement the method (`function name(…) -> void { … }`), or declare the class itself\n\
             `abstract` so a further subclass implements it.\n"
        }
        "E-OPEN-STATIC" => {
            "E-OPEN-STATIC — a method is both `open` and `static`.\n\n\
             Static methods are resolved by name, not by an instance's runtime class, so they are not\n\
             virtual and cannot be overridden. Drop `open` (the method stays callable) or drop `static`\n\
             (the method becomes a normal, overridable instance method).\n"
        }
        "E-OVERRIDE-FINAL" => {
            "E-OVERRIDE-FINAL — a method overrides a non-`open` ancestor method.\n\n\
             Methods are final-by-default (M-RT S6): a subclass may only redefine a parent method that\n\
             the parent declared `open function`. Mark the parent method `open` to allow the override,\n\
             or rename the subclass method so it does not shadow the inherited one.\n\
             A trait's method that takes the place of the parent's needs the same `open`: without it, keep\n\
             the parent's with `use Parent.m;`.\n"
        }
        _ => return None,
    })
}

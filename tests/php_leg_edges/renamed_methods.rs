//! `exclude O.build; rename A.make as build;`: PHP cannot leave `O`'s method out of a class that uses it
//! as a trait, and used to refuse the second name.

use super::{agrees, program};

#[test]
fn a_rename_takes_the_place_of_an_excluded_method() {
    for (types, main, want) in [
        (
            "open class O { constructor() {} open function build(): string { return \"O\"; } }
open class A { constructor() {} open function make(): string { return \"A\"; } }
class P extends O, A { constructor() {} exclude O.build; rename A.make as build; }",
            "P p = new P(); O o = p; A a = p; Output.printLine(p.build() + o.build() + a.make());",
            "AAA\n",
        ),
        (
            "trait O { static function build(string s = \"x\"): string { return \"O\"; } }
trait A { static function make(string s = \"x\"): string { return \"A\" + s; } }
class P { use O; use A; exclude O.build; rename A.make as build; constructor() {} }",
            "Output.printLine(P.build() + P.make(\"y\"));",
            "AxAy\n",
        ),
        (
            "open class O { constructor() {} protected open function build(int n): string { return \"O\"; } }
open class A { constructor() {} protected open function make(int n): string { return \"A{n}\"; } }
open class P extends O, A {
  constructor() {} exclude O.build; rename A.make as build;
  function go(): string { return this.build(3); }
}
class K extends P { constructor() {} protected function build(int n): string { return \"K\" + parent.build(n); } }",
            "Output.printLine(new P().go() + new K().go());",
            "A3KA3\n",
        ),
        // `P` and `Q` are written as traits here: `C` and `D` have two parents.
        (
            "trait O { function build(int n): string { return \"O\"; } }
trait T { function name(int n): string { return \"T{n}\"; } }
open class A { constructor() {} open function make(int n): string { return \"A{n}\"; } }
open class B { constructor() {} open function other(): string { return \"B\"; } }
open class P extends A { use O; exclude O.build; rename A.make as build; constructor() {} }
open class Q { use O; use T; exclude O.build; rename T.name as build; constructor() {} }
class C extends P, B { constructor() {} }
class D extends Q, B { constructor() {} }",
            "P p = new C(); Q q = new D();
Output.printLine(p.build(1) + p.make(2) + new P().build(3) + q.build(4) + new Q().build(5) + q.name(6));",
            "A1A2A3T4T5T6\n",
        ),
    ] {
        agrees(&program(&[], types, main), want);
    }
}

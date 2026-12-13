# `project/patterns-across-packages/` — `match` patterns that name a type of another package

A `match` pattern names a type in three forms:

| form | example | names |
|---|---|---|
| qualified variant | `Tenure.Social()` | the enum |
| type pattern | `Box b` | a class or interface, then binds the value narrowed to it |
| struct pattern | `Bag { colour }` | a class, then binds its fields |

```
patterns-across-packages/
└── src/
    ├── main.phg            # package Main: the same three forms, on types imported from Shop
    └── Shop/               # package Shop
        ├── Tenure.phg      #   enum Tenure { Lease(), Social(), Unknown() }
        ├── Item.phg        #   interface Item
        ├── Box.phg         #   class Box implements Item
        ├── Bag.phg         #   class Bag implements Item
        └── Describe.phg    #   the three forms written inside the library
```

Run it from this directory:

```
phg run src/main.phg
```

```
social
unknown
box of 3
red bag
main box 4
main bag blue
main lease
```

The interpreter, the VM and the transpiled PHP print the same lines (the differential runs all three).

## What this pins

Inside a package other than a single-file `Main`, a type is known by its package (`Shop\Tenure`). The loader
resolves every type a file names to that key, but it used to leave a pattern's type names as written, so
each of the three forms was refused here: the qualified variant with `E-VARIANT-QUALIFIER`
("pattern qualifier `Tenure` does not match the scrutinee's enum"), the type and struct patterns with
"must name a class". Patterns now resolve like every other type reference, in the library and in `Main`
through an import.

<?php
// DEC-397: PHP has FUNCTION scope, phorj has BLOCK scope. A variable first assigned inside a block
// used to be DECLARED inside it, so every later use was `E-ASSIGN-UNKNOWN` / `E-UNKNOWN-IDENT`.
//
// The declaration moves to the top only when every way to a read writes the variable first: out of a block
// that always runs, or after an `if`/`else` whose arms both write it. Out of a block that may not run it
// would be wrong:
//
//     function g(bool $c): int { if ($c) { $b = 5; } return $b + 0; }
//
// `g(false)` prints 0 in PHP — reading an unassigned $b gives null, and null + 0 is 0. A hoisted
// `mutable var b = 5;` would print 5: the draft would COMPILE and be WRONG. Those cases get a
// `// CANNOT LIFT:` note naming the variable instead of a silent wrong answer.
function pick(): string
{
    // `if (true)` always runs, so the declaration can move out of it soundly.
    if (true) {
        $chosen = "first";
    }
    $chosen = "second";
    return $chosen;
}

function sign(int $n): string
{
    // Both arms write it, so the read below has a value.
    if ($n < 0) {
        $said = "below";
    } else {
        $said = "at $n";
    }
    return $said;
}

echo pick() . "\n";
echo sign(-1) . " " . sign(2) . "\n";

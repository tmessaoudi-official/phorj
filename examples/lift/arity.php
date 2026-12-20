<?php
// Builtins whose phorj form depends on the arity (row 4g). Lift it: `phg lift examples/lift/arity.php`.

/**
 * One argument: `min`/`max` take an ARRAY and lift to `xs.min()!` — `!` because an empty list has no
 * minimum (PHP throws `ValueError`; phorj faults on the unwrap).
 *
 * @param list<int> $xs
 */
function spread(array $xs): int
{
    return max($xs) - min($xs);
}

// Three or more values: a left fold of the two-value form, `a.min(b).min(c)`.
function bound(int $v, int $lo, int $hi): int
{
    return max($lo, min($v, $hi, 100));
}

echo spread([4, 1, 7]), "|", bound(250, 0, 150), "|", bound(-5, 0, 150), "\n";

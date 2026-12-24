<?php

/**
 * PHP writes a float with 14 significant digits and a bool as `1` or nothing. phorj writes the float
 * in full and the bool as `true` or `false`. So where PHP turns one of them into text (`echo`, `.`, a
 * double-quoted string, `(string)`, `%s`, `implode`), the lift writes PHP's text out. The type comes
 * from what the source declares, its literals and its operators. Lifted with
 * `phg lift scalar-text.php`.
 */

/** The declared `float` is seen through a local, an operator and a call. */
function vat(float $net, float $rate): string
{
    $tax = $net * $rate;
    return "tax $tax, total " . ($net + $tax);
}

function mean(int $sum, int $n): float
{
    return $sum / $n;
}

/** @param list<float> $xs */
function row(array $xs): string
{
    return implode(' ', $xs);
}

function flags(int $n): string
{
    return 'even=' . ($n % 2 === 0) . ' big=' . ($n > 10);
}

echo vat(0.1, 0.2), "\n";
echo mean(10, 3), ' ', mean(4, 2), "\n";
echo row([0.1 + 0.2, 1.5, 100000.0]), "\n";
echo flags(4), "\n", flags(11), "\n";
echo sprintf('%s of %s', 1 / 3, in_array(2, [1, 2], true)), "\n";

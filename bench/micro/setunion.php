<?php
// Idiomatic PHP counterpart of setunion.phg (hand-authored): the operand is built inside the loop, as there.
function bench(int $iters): int {
    $a = [1, 2, 3, 4, 5, 6, 7, 8];
    $acc = 0;
    for ($i = 0; $i < $iters; $i++) {
        $b = [$i % 16 + 1, $i % 5 + 20, $i + 100, $i + 101];
        $acc = $acc + count(array_unique(array_merge($a, $b)));
    }
    return $acc;
}
$iters = 300000;
$warm = bench($iters); $guard = $warm - $warm;
$t = hrtime(true); $acc = bench($iters); $d = hrtime(true) - $t;
printf("setunion\t%d\t%d\n", $d + $guard, $acc);

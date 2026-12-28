<?php
// Idiomatic PHP counterpart of listparam.phg (hand-authored).
function sum(array $xs, int $from): int {
    $t = $from;
    foreach ($xs as $x) {
        $t = $t + $x;
    }
    return $t;
}
function bench(int $iters): int {
    $xs = [3, 1, 4, 1, 5, 9, 2, 6];
    $acc = 0;
    for ($i = 0; $i < $iters; $i++) {
        $acc = sum($xs, $acc) % 1000003;
    }
    return $acc;
}
$iters = 3000000;
$warm = bench($iters); $guard = $warm - $warm;
$t = hrtime(true); $acc = bench($iters); $d = hrtime(true) - $t;
printf("listparam\t%d\t%d\n", $d + $guard, $acc);

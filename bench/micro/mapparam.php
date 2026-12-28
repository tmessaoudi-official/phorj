<?php
// Idiomatic PHP counterpart of mapparam.phg (hand-authored).
function at(array $m, string $k): int {
    return $m[$k];
}
function bench(int $iters): int {
    $m = ["alpha" => 3, "beta" => 5, "gamma" => 7];
    $keys = ["alpha", "beta", "gamma"];
    $acc = 0;
    for ($i = 0; $i < $iters; $i++) {
        $acc = $acc + at($m, $keys[($i + $acc) % 3]);
    }
    return $acc;
}
$iters = 3000000;
$warm = bench($iters); $guard = $warm - $warm;
$t = hrtime(true); $acc = bench($iters); $d = hrtime(true) - $t;
printf("mapparam\t%d\t%d\n", $d + $guard, $acc);

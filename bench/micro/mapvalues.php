<?php
// Idiomatic PHP counterpart of mapvalues.phg (hand-authored): the operand is built inside the loop, as there.
function bench(int $iters): int {
    $acc = 0;
    for ($i = 0; $i < $iters; $i++) {
        $m = ["b" => $i, "k$i" => 4];
        $vs = array_values($m);
        $acc = $acc + $vs[$i % count($vs)] % 7;
    }
    return $acc;
}
$iters = 300000;
$warm = bench($iters); $guard = $warm - $warm;
$t = hrtime(true); $acc = bench($iters); $d = hrtime(true) - $t;
printf("mapvalues\t%d\t%d\n", $d + $guard, $acc);

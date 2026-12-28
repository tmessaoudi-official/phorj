<?php
// Idiomatic PHP counterpart of mapunion.phg (hand-authored): the operand is built inside the loop, as there.
function bench(int $iters): int {
    $a = ["a" => 1, "b" => 2, "c" => 3];
    $acc = 0;
    for ($i = 0; $i < $iters; $i++) {
        $m = ["b" => $i, "k$i" => 4];
        $u = $a + $m;
        $acc = $acc + count($u) + $u["b"] % 7;
    }
    return $acc;
}
$iters = 300000;
$warm = bench($iters); $guard = $warm - $warm;
$t = hrtime(true); $acc = bench($iters); $d = hrtime(true) - $t;
printf("mapunion\t%d\t%d\n", $d + $guard, $acc);

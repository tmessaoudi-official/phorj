<?php
// Idiomatic PHP counterpart of mapkeys.phg (hand-authored): the operand is built inside the loop, as there.
function bench(int $iters): int {
    $acc = 0;
    for ($i = 0; $i < $iters; $i++) {
        $m = ["b" => $i, "k$i" => 4];
        $ks = array_keys($m);
        $acc = $acc + strlen($ks[$i % count($ks)]);
    }
    return $acc;
}
$iters = 300000;
$warm = bench($iters); $guard = $warm - $warm;
$t = hrtime(true); $acc = bench($iters); $d = hrtime(true) - $t;
printf("mapkeys\t%d\t%d\n", $d + $guard, $acc);

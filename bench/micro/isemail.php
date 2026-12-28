<?php
// Idiomatic PHP counterpart of isemail.phg (hand-authored): the texts are made before the clock starts, as there.
function bench(int $iters, array $texts): int {
    $acc = 0;
    for ($i = 0; $i < $iters; $i++) {
        if (preg_match('/^(?!.*\.\.)[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}$/D', $texts[$i % 1000]) === 1) {
            $acc = $acc + 1;
        }
    }
    return $acc;
}
$texts = [];
for ($i = 0; $i < 500; $i++) {
    $texts[] = "user$i@b.co";
    $texts[] = "user$i@localhost";
}
$iters = 1000000;
$warm = bench($iters, $texts); $guard = $warm - $warm;
$t = hrtime(true); $acc = bench($iters, $texts); $d = hrtime(true) - $t;
printf("isemail\t%d\t%d\n", $d + $guard, $acc);

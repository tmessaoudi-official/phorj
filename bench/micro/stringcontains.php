<?php
// Idiomatic PHP counterpart of stringcontains.phg (hand-authored): the texts are made before the clock starts, as there.
function bench(int $iters, array $texts): int {
    $hay = "the quick brown k7 fox jumps k42 over the lazy k1999 dog";
    $acc = 0;
    for ($i = 0; $i < $iters; $i++) {
        if (str_contains($hay, $texts[$i % 1000])) {
            $acc = $acc + 1;
        }
    }
    return $acc;
}
$texts = [];
for ($i = 0; $i < 1000; $i++) {
    $texts[] = "k$i";
}
$iters = 1000000;
$warm = bench($iters, $texts); $guard = $warm - $warm;
$t = hrtime(true); $acc = bench($iters, $texts); $d = hrtime(true) - $t;
printf("stringcontains\t%d\t%d\n", $d + $guard, $acc);

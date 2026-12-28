<?php
// Idiomatic PHP counterpart of isurl.phg (hand-authored): the texts are made before the clock starts, as there.
function bench(int $iters, array $texts): int {
    $acc = 0;
    for ($i = 0; $i < $iters; $i++) {
        if (preg_match('/^https?:\/\/[A-Za-z0-9.-]+(:[0-9]+)?(\/[^\x00-\x20]*)?$/D', $texts[$i % 1000]) === 1) {
            $acc = $acc + 1;
        }
    }
    return $acc;
}
$texts = [];
for ($i = 0; $i < 500; $i++) {
    $texts[] = "https://x$i.io/p";
    $texts[] = "ftp://x$i.io/p";
}
$iters = 1000000;
$warm = bench($iters, $texts); $guard = $warm - $warm;
$t = hrtime(true); $acc = bench($iters, $texts); $d = hrtime(true) - $t;
printf("isurl\t%d\t%d\n", $d + $guard, $acc);

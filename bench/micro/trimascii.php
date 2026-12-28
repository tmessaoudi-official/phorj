<?php
// Idiomatic PHP counterpart of trimascii.phg (hand-authored): the texts are made before the clock starts, as there.
function bench(int $iters, array $texts): int {
    $acc = 0;
    for ($i = 0; $i < $iters; $i++) {
        $acc = $acc + strlen(trim($texts[$i % 1000]));
    }
    return $acc;
}
$texts = [];
for ($i = 0; $i < 1000; $i++) {
    $texts[] = " \t$i\r\n ";
}
$iters = 1000000;
$warm = bench($iters, $texts); $guard = $warm - $warm;
$t = hrtime(true); $acc = bench($iters, $texts); $d = hrtime(true) - $t;
printf("trimascii\t%d\t%d\n", $d + $guard, $acc);

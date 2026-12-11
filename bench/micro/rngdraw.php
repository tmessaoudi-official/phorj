<?php
// Idiomatic PHP counterpart of rngdraw.phg (hand-authored): die rolls from a per-instance seeded
// generator, Random\Randomizer over a seeded engine (PHP's own owned-generator API, 8.2+). The
// checksum counts the rolls that land in range, so it does not depend on the algorithm.
function bench(int $iters): int {
    $rng = new Random\Randomizer(new Random\Engine\Xoshiro256StarStar(7));
    $acc = 0;
    for ($i = 0; $i < $iters; $i++) {
        $v = $rng->getInt(1, 6);
        if ($v >= 1 && $v <= 6) {
            $acc = $acc + 1;
        }
    }
    return $acc;
}
$iters = 1000000;
$warm = bench($iters);
$guard = $warm - $warm;
$t = hrtime(true);
$acc = bench($iters);
$d = hrtime(true) - $t;
printf("rngdraw\t%d\t%d\n", $d + $guard, $acc);

<?php
// Idiomatic PHP counterpart of constmapstr.phg (hand-authored).
final class Fold { public const array TABLE = ['a' => 3, 'b' => 5, 'c' => 7, 'd' => 11]; }
function bench(int $iters): int {
    $keys = ['a', 'b', 'c', 'd'];
    $acc = 0;
    for ($i = 0; $i < $iters; $i++) {
        $acc = $acc + Fold::TABLE[$keys[$i % 4]];
    }
    return $acc;
}
$iters = 3000000;
$warm = bench($iters); $guard = $warm - $warm;
$t = hrtime(true); $acc = bench($iters); $d = hrtime(true) - $t;
printf("constmapstr\t%d\t%d\n", $d + $guard, $acc);

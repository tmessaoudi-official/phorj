<?php
// Idiomatic PHP counterpart of jsonopts.phg (hand-authored): json_encode with
// JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES over the same small document.
function bench(int $iters): int {
    $doc = [
        "path" => "/srv/café/données",
        "tags" => ["naïve", "Straße", "日本語"],
        "url" => "https://ex.am/ple?q=1",
        "n" => 42,
    ];
    // Count encodings equal to the same written-out text as jsonopts.phg (a length sum mixed bytes and codepoints).
    $flags = JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES;
    $expected = '{"path":"/srv/café/données","tags":["naïve","Straße","日本語"],"url":"https://ex.am/ple?q=1","n":42}';
    $acc = 0;
    for ($i = 0; $i < $iters; $i++) {
        if (json_encode($doc, $flags) === $expected) {
            $acc = $acc + 1;
        }
    }
    return $acc;
}
$iters = 200000;
$warm = bench($iters);
$guard = $warm - $warm;
$t = hrtime(true);
$acc = bench($iters);
$d = hrtime(true) - $t;
printf("jsonopts\t%d\t%d\n", $d + $guard, $acc);

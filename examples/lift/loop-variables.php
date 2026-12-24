<?php

/**
 * A PHP `foreach` or `catch` variable is an ordinary local: it may repeat a parameter, the body may
 * assign it, and it keeps its last value after the loop. In phorj it is a new, read-only name inside
 * its block. The lift gives it a name of its own where the two would differ, and stores it in the
 * variable on the block's first line. Every other loop keeps its variable. Lifted with
 * `phg lift loop-variables.php`.
 */

/**
 * `$item` is the parameter, reused by the loop and read after it.
 *
 * @param list<string> $words
 */
function last(string $item, array $words): string
{
    foreach ($words as $item) {
        echo $item, ' ';
    }
    return $item;
}

/**
 * The body assigns the loop's variable.
 *
 * @param list<string> $words
 */
function trimmed(array $words): string
{
    $out = '';
    foreach ($words as $w) {
        $w = trim($w);
        $out .= "<$w>";
    }
    return $out;
}

/** The caught error reuses a parameter's name. */
function attempt(int $e): string
{
    try {
        if ($e > 1) {
            throw new \InvalidArgumentException('too big');
        }
        return 'fine';
    } catch (\InvalidArgumentException $e) {
        return $e->getMessage();
    }
}

echo last('none', ['x', 'y']), "\n";
echo trimmed([' a', 'b ']), "\n";
echo attempt(1), ' ', attempt(2), "\n";

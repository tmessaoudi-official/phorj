<?php
declare(strict_types=1);
abstract class Shape {}
final class Shape_Circle extends Shape {
    public function __construct(public float $r) {}
}
final class Shape_Square extends Shape {
    public function __construct(public float $side) {}
}
final class Named {
    function __construct(private string $label) {}
    function labelOf(): string {
        return $this->label;
    }
}
function area(Shape $s): float {
    $__m1 = $s;
    if ($__m1 instanceof Shape_Circle) { $r = $__m1->r; return (3.14159 * $r) * $r; }
    elseif ($__m1 instanceof Shape_Square) { $side = $__m1->side; return $side * $side; }
    else { throw new \UnhandledMatchError("non-exhaustive match at runtime"); }
}
function main(): void {
    $n = new Named("demo");
    echo "{$n->labelOf()}: circle area = " . __phorj_float(area(new Shape_Circle(2.0))), "\n";
}
main();
function __phorj_float($v) {
    if (is_nan($v)) { return "NaN"; }
    if (is_infinite($v)) { return $v < 0 ? "-inf" : "inf"; }
    if ($v == 0.0) { return (fdiv(1.0, $v) < 0) ? "-0" : "0"; }
    $neg = $v < 0;
    $a = $neg ? -$v : $v;
    $bits = unpack("J", pack("E", $a))[1];
    $pow2 = ($bits & 0xFFFFFFFFFFFFF) === 0 && ($bits >> 52) > 1;
    $nearest = false;
    for ($p = 0; $p <= 16; $p++) {
        $repr = sprintf("%.{$p}e", $a);
        if ((float)$repr === $a) { $nearest = true; break; }
        if ($pow2) {
            $epos = strpos($repr, "e");
            $d = (string)((int)str_replace(".", "", substr($repr, 0, $epos)) + 1);
            $repr = $d[0] . "." . substr($d, 1) . "e" . ((int)substr($repr, $epos + 1) + strlen($d) - $p - 1);
            if ((float)$repr === $a) { break; }
        }
    }
    if ($nearest) {
        $t = sprintf("%." . ($p + 1) . "e", $a);
        $epos = strpos($t, "e");
        if ($t[$epos - 1] === "5") {
            $n = (int)str_replace(".", "", substr($t, 0, $epos));
            $et = (int)substr($t, $epos + 1);
            $sc = $et - $p - 1;
            $m = $n; $b = 0; $c = 0;
            while ($m % 2 === 0) { $m = intdiv($m, 2); $b++; }
            while ($m % 5 === 0) { $m = intdiv($m, 5); $c++; }
            for ($k = $c + $sc; $k > 0 && $m <= 1801439850948198; $k--) { $m *= 5; }
            if ($k === 0 && $m < 9007199254740992 && $b + $sc >= -1074 && (float)$m * 2.0 ** ($b + $sc) === $a) {
                $d = (string)(intdiv($n, 10) + 1);
                $up = $d[0] . "." . substr($d, 1) . "e" . ($et + strlen($d) - $p - 1);
                if ((float)$up === $a) { $repr = $up; }
            }
        }
    }
    $epos = strpos($repr, "e");
    $exp = (int)substr($repr, $epos + 1);
    $mant = str_replace(".", "", substr($repr, 0, $epos));
    $mant = rtrim($mant, "0");
    if ($mant === "") { $mant = "0"; }
    $ndig = strlen($mant);
    if ($exp >= $ndig - 1) {
        $s = $mant . str_repeat("0", $exp - ($ndig - 1));
    } elseif ($exp >= 0) {
        $s = substr($mant, 0, $exp + 1) . "." . substr($mant, $exp + 1);
    } else {
        $s = "0." . str_repeat("0", -$exp - 1) . $mant;
    }
    return $neg ? "-" . $s : $s;
}

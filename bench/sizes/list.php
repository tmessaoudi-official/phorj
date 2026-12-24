<?php

function app(int $n): int { $xs=[0]; $i=0; while ($i<$n) { $xs[]=$i; $i++; } return count($xs)+$xs[$n]; }
class Box { public function __construct(public array $items) {} function add(int $x): void { $this->items[]=$x; } }
function field(int $n): int { $b=new Box([0]); $i=0; while ($i<$n) { $b->add($i); $i++; } return count($b->items); }
function mapval(int $n): int { $m=["a"=>[0]]; $i=0; while ($i<$n) { $m["a"][]=$i; $i++; } return count($m["a"]); }
$t=hrtime(true); $r=app(20000); $d=hrtime(true)-$t; echo "app20k\t$d\t$r\n";
$t=hrtime(true); $r=app(40000); $d=hrtime(true)-$t; echo "app40k\t$d\t$r\n";
$t=hrtime(true); $r=field(20000); $d=hrtime(true)-$t; echo "field20k\t$d\t$r\n";
$t=hrtime(true); $r=mapval(20000); $d=hrtime(true)-$t; echo "mapval20k\t$d\t$r\n";

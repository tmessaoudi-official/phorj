<?php

function index(int $n): int { $m=[0=>0]; $i=0; while ($i<$n) { $m[$i*7]=$i; $i++; } return count($m)+$m[7]; }
function names(int $n): int { $m=["a"=>0]; $i=0; while ($i<$n) { $m["key$i"]=$i; $i++; } return count($m)+$m["key7"]; }
function adds(int $n): int { $s=[0=>true]; $i=0; while ($i<$n) { $s[$i*7]=true; $i++; } return count($s); }
function drops(int $n): int { $m=[0=>0]; $i=0; while ($i<$n) { $m[$i]=$i; $i++; } $i=0; while ($i<$n-5) { unset($m[$i]); $i++; } return count($m); }
$t=hrtime(true); $r=index(20000); $d=hrtime(true)-$t; echo "index20k\t$d\t$r\n";
$t=hrtime(true); $r=index(40000); $d=hrtime(true)-$t; echo "index40k\t$d\t$r\n";
$t=hrtime(true); $r=index(20000); $d=hrtime(true)-$t; echo "set20k\t$d\t$r\n";
$t=hrtime(true); $r=names(20000); $d=hrtime(true)-$t; echo "strkeys20k\t$d\t$r\n";
$t=hrtime(true); $r=adds(20000); $d=hrtime(true)-$t; echo "setadd20k\t$d\t$r\n";
$t=hrtime(true); $r=drops(20000); $d=hrtime(true)-$t; echo "remove20k\t$d\t$r\n";

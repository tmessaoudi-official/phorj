<?php
function risky(int $n): int { if ($n<0) { throw new Exception("negative"); } return $n; }
function beside(int $n): int { $acc=risky($n); $i=0; while ($i<$n) { $acc=($acc+$i%5*3)%1000003; $i++; } return $acc; }
$t=hrtime(true); $acc=0; $i=0; while ($i<5000000) { $acc=($acc+$i%5*3)%1000003; $i++; } $d=hrtime(true)-$t; echo "inmain5M\t$d\t$acc\n";
$t=hrtime(true); $r=beside(5000000); $d=hrtime(true)-$t; echo "beside5M\t$d\t$r\n";

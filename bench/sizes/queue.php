<?php

function fifo(int $n): int { $d=new SplDoublyLinkedList(); $i=0; while ($i<$n) { $d->push($i); $i++; } $s=0; while (!$d->isEmpty()) { $s=($s*3+$d->shift())%1000003; } return $s; }
function turn(int $n): int { $d=new SplDoublyLinkedList(); for ($i=0;$i<$n;$i++) { $d->push(1); } $i=0; $s=0; while ($i<$n) { $d->unshift($i); $s=($s*3+$d->shift())%1000003; $i++; } return $s; }
function prio(int $n): int { $q=new SplPriorityQueue(); $i=0; while ($i<$n) { $q->insert($i, [$i*7919%10007, -$i]); $i++; } $s=0; while (!$q->isEmpty()) { $s=($s*3+$q->extract())%1000003; } return $s; }
$t=hrtime(true); $r=fifo(20000); $d=hrtime(true)-$t; echo "fifo20k\t$d\t$r\n";
$t=hrtime(true); $r=fifo(20000); $d=hrtime(true)-$t; echo "front20k\t$d\t$r\n";
$t=hrtime(true); $r=turn(20000); $d=hrtime(true)-$t; echo "turn20k\t$d\t$r\n";
$t=hrtime(true); $r=prio(5000); $d=hrtime(true)-$t; echo "prio5k\t$d\t$r\n";

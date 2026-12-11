<?php
// Aggregate one scripts/http-bench.sh run: var/http-bench/<stamp>/raw/NNNN.{case,oha}.json -> summary.json + a table.
// usage: php bench/http/report.php var/http-bench/<stamp>
// Per server x route x case: the MEDIAN over rounds of requests/s and of the latency percentiles, the highest memory;
// a case with any non-2xx answer or any client error in any round is INVALID (no requests/s reported).
// HEADLINE (DEC-640, gating): per route x server, the highest open-loop rate (q=R) that is valid, keeps p99 under
// P99_BUDGET_MS and delivers at least HELD_FRACTION of R; phorj against the best PHP server (DEC-635: the bar).
// Peak verdicts per route x case (closed loop c=N, and each rate) are context, not the bar. TRACKED servers only.
// A cloud run prints every verdict OWED (a shared VM cannot judge, DEC-597).
declare(strict_types=1);

// The bar (DEC-635): the best of these. Tracked, never the bar: Go, Rust, and the Phorj app transpiled to PHP (the
// bridge's cost; it has no /db, Core.Database being native-only).
const PHP_SERVERS = ['frankenphp', 'fpm', 'swoole', 'roadrunner'];
const TRACKED = ['go', 'rust', 'phorj-transpiled'];
const P99_BUDGET_MS = 10.0;
const HELD_FRACTION = 0.95;

$dir = $argv[1] ?? '';
if ($dir === '' || !is_dir("$dir/raw")) {
    fwrite(STDERR, "report: usage: php report.php var/http-bench/<stamp>\n");
    exit(2);
}
$meta = json_decode((string) file_get_contents("$dir/meta.json"), true) ?: [];
$where = $meta['where'] ?? 'pc';

function median(array $xs): ?float
{
    $xs = array_values(array_filter($xs, static fn ($x) => $x !== null));
    if ($xs === []) {
        return null;
    }
    sort($xs);
    $n = count($xs);
    return $n % 2 === 1 ? (float) $xs[intdiv($n, 2)] : ($xs[$n / 2 - 1] + $xs[$n / 2]) / 2;
}

$groups = [];
foreach (glob("$dir/raw/*.case.json") ?: [] as $caseFile) {
    $case = json_decode((string) file_get_contents($caseFile), true);
    $oha = json_decode((string) @file_get_contents(str_replace('.case.json', '.oha.json', $caseFile)), true);
    $label = $case['mode'] === 'closed' ? "c={$case['param']}" : "q={$case['param']}";
    $key = "{$case['route']}|$label|{$case['server']}";
    $g = &$groups[$key];
    $g['route'] = $case['route'];
    $g['case'] = $label;
    $g['mode'] = $case['mode'];
    $g['param'] = (int) $case['param'];
    $g['server'] = $case['server'];
    $problems = [];
    if (!is_array($oha) || !isset($oha['summary'])) {
        $problems[] = 'no oha result';
    } else {
        foreach ($oha['statusCodeDistribution'] ?? [] as $code => $count) {
            if ($code < 200 || $code > 299) {
                $problems[] = "$count x HTTP $code";
            }
        }
        foreach ($oha['errorDistribution'] ?? [] as $err => $count) {
            $problems[] = "$count x $err";
        }
    }
    $g['problems'] = array_merge($g['problems'] ?? [], $problems);
    $g['rps'][] = $oha['summary']['requestsPerSec'] ?? null;
    foreach (['p50', 'p99', 'p99.9'] as $p) {
        $g[$p][] = isset($oha['latencyPercentiles'][$p]) ? $oha['latencyPercentiles'][$p] * 1000 : null;
    }
    $g['mem_idle'][] = $case['mem_idle'];
    $g['mem_max'][] = $case['mem_max'];
    unset($g);
}

$rows = [];
foreach ($groups as $g) {
    $valid = $g['problems'] === [];
    $rows[] = [
        'route' => $g['route'], 'case' => $g['case'], 'mode' => $g['mode'], 'param' => $g['param'],
        'server' => $g['server'], 'valid' => $valid,
        'problems' => array_values(array_unique($g['problems'])),
        'rps' => $valid ? median($g['rps']) : null,
        'p50_ms' => median($g['p50']), 'p99_ms' => median($g['p99']), 'p999_ms' => median($g['p99.9']),
        'mem_idle_mib' => ($m = median($g['mem_idle'])) === null ? null : $m / 1048576,
        'mem_max_mib' => ($x = array_filter($g['mem_max'], static fn ($v) => $v !== null)) === [] ? null : max($x) / 1048576,
        'rounds' => count($g['rps']),
    ];
}
usort($rows, static fn ($a, $b) => [$a['route'], $a['case'], $a['server']] <=> [$b['route'], $b['case'], $b['server']]);

// The headline: the highest rate each server holds within the budget.
$held = [];
foreach ($rows as $r) {
    if ($r['mode'] !== 'open' || !$r['valid'] || $r['p99_ms'] === null || $r['rps'] === null) {
        continue;
    }
    if ($r['p99_ms'] >= P99_BUDGET_MS || $r['rps'] < HELD_FRACTION * $r['param']) {
        continue;
    }
    $k = "{$r['route']}|{$r['server']}";
    $held[$k] = max($held[$k] ?? 0, $r['param']);
}
$headline = [];
foreach (array_unique(array_column($rows, 'route')) as $route) {
    $servers = array_unique(array_column(array_filter($rows, static fn ($r) => $r['route'] === $route), 'server'));
    $phorjRate = $held["$route|phorj"] ?? null;
    $best = null;
    $bestRate = null;
    foreach ($servers as $sv) {
        if (in_array($sv, PHP_SERVERS, true) && ($held["$route|$sv"] ?? null) !== null && $held["$route|$sv"] > ($bestRate ?? -1)) {
            [$best, $bestRate] = [$sv, $held["$route|$sv"]];
        }
    }
    $tracked = [];
    foreach (TRACKED as $sv) {
        if (in_array($sv, $servers, true)) {
            $tracked[$sv] = $held["$route|$sv"] ?? null;
        }
    }
    $verdict = match (true) {
        $best === null => 'NO COMPARISON (no PHP server held any measured rate)',
        $phorjRate === null => 'LOSS (phorj held none of the measured rates)',
        $phorjRate >= $bestRate => 'WIN',
        default => 'LOSS',
    };
    if ($where !== 'pc') {
        $verdict = "OWED ($where run; measured: $verdict)";
    }
    $headline[] = ['route' => $route, 'phorj_rate' => $phorjRate, 'best_php' => $best, 'best_php_rate' => $bestRate,
        'tracked' => $tracked, 'verdict' => $verdict];
}

$verdicts = [];
foreach (array_unique(array_map(static fn ($r) => $r['route'] . '|' . $r['case'], $rows)) as $rc) {
    [$route, $case] = explode('|', $rc);
    $mine = array_values(array_filter($rows, static fn ($r) => $r['route'] === $route && $r['case'] === $case));
    $phorj = array_values(array_filter($mine, static fn ($r) => $r['server'] === 'phorj'))[0] ?? null;
    $php = array_filter($mine, static fn ($r) => in_array($r['server'], PHP_SERVERS, true) && $r['valid']);
    usort($php, static fn ($a, $b) => $b['rps'] <=> $a['rps']);
    $best = $php[0] ?? null;
    $ratio = ($phorj && $phorj['valid'] && $best) ? $phorj['rps'] / $best['rps'] : null;
    $verdict = match (true) {
        $phorj === null || $best === null => 'NO COMPARISON',
        !$phorj['valid'] => 'LOSS (phorj invalid: ' . implode(', ', $phorj['problems']) . ')',
        $ratio >= 1.0 => 'WIN',
        default => 'LOSS',
    };
    if ($where !== 'pc') {
        $verdict = "OWED ($where run; measured: $verdict)";
    }
    $verdicts[] = ['route' => $route, 'case' => $case, 'best_php' => $best['server'] ?? null,
        'ratio' => $ratio, 'verdict' => $verdict];
}

file_put_contents("$dir/summary.json", json_encode(['meta' => $meta, 'headline' => $headline, 'rows' => $rows, 'verdicts' => $verdicts],
    JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES) . "\n");

$f = static fn (?float $v, int $d = 0): string => $v === null ? '-' : number_format($v, $d, '.', '');
printf("%-14s %-8s %-16s %10s %9s %9s %9s %8s %8s  %s\n", 'route', 'case', 'server', 'req/s', 'p50 ms', 'p99 ms',
    'p99.9 ms', 'idle MiB', 'max MiB', 'notes');
foreach ($rows as $r) {
    printf("%-14s %-8s %-16s %10s %9s %9s %9s %8s %8s  %s\n", $r['route'], $r['case'], $r['server'], $f($r['rps']),
        $f($r['p50_ms'], 2), $f($r['p99_ms'], 2), $f($r['p999_ms'], 2), $f($r['mem_idle_mib'], 1),
        $f($r['mem_max_mib'], 1), $r['valid'] ? '' : 'INVALID: ' . implode('; ', array_slice($r['problems'], 0, 3)));
}
printf("\nHEADLINE (DEC-640): highest rate held with p99 < %.0f ms and >= %.0f%% delivered; the bar = best PHP server:\n",
    P99_BUDGET_MS, HELD_FRACTION * 100);
foreach ($headline as $h) {
    $t = implode(' ', array_map(static fn ($k, $v) => "$k=" . ($v ?? 'none'), array_keys($h['tracked']), $h['tracked']));
    printf("  %-14s phorj=%-7s %s=%-7s %s%s\n", $h['route'], $h['phorj_rate'] ?? 'none', $h['best_php'] ?? 'php',
        $h['best_php_rate'] ?? 'none', $h['verdict'], $t === '' ? '' : "  (tracked: $t)");
}
echo "\ncontext, not the bar (phorj / best valid PHP server, requests per second per case):\n";
foreach ($verdicts as $v) {
    printf("  %-14s %-8s %-6s vs %-11s %s\n", $v['route'], $v['case'], $f($v['ratio'], 3), $v['best_php'] ?? '-',
        $v['verdict']);
}
echo "summary: $dir/summary.json\n";

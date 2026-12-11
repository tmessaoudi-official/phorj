<?php
// FrankenPHP worker mode: the script boots once per worker thread, keeps its PDO connection and prepared statement,
// and serves requests in a loop (routes.md, connection and statement policy).
declare(strict_types=1);

require __DIR__ . '/app.php';

ignore_user_abort(true);
$stmt = bench_connect(false)->prepare(BENCH_SQL);
$source = static fn (): PDOStatement => $stmt;

$handler = static function () use ($source): void {
    $path = parse_url($_SERVER['REQUEST_URI'] ?? '/', PHP_URL_PATH);
    [$status, $type, $body] = bench_route(is_string($path) ? $path : '/', $_GET, $source);
    http_response_code($status);
    header('Content-Type: ' . $type);
    echo $body;
};

$max = (int) ($_SERVER['MAX_REQUESTS'] ?? 0);
for ($n = 0; $max === 0 || $n < $max; $n++) {
    $keep = frankenphp_handle_request($handler);
    gc_collect_cycles();
    if (!$keep) {
        break;
    }
}

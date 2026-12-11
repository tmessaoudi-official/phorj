<?php
// Swoole (../swoole/Dockerfile): an HTTP server of WORKERS processes in SWOOLE_BASE mode, each an event loop that
// owns its connections, keeps one PDO connection and statement, and serves requests (routes.md, statement policy).
declare(strict_types=1);

require __DIR__ . '/app.php';

$server = new Swoole\Http\Server('127.0.0.1', (int) (getenv('PORT') ?: 18085), SWOOLE_BASE);
$server->set([
    'worker_num' => (int) (getenv('WORKERS') ?: 4),
    'log_level' => SWOOLE_LOG_ERROR,
    'http_compression' => false,
]);

$stmt = null;
$server->on('workerStart', static function () use (&$stmt): void {
    $stmt = bench_connect(false)->prepare(BENCH_SQL);
});
$server->on('request', static function (Swoole\Http\Request $req, Swoole\Http\Response $res) use (&$stmt): void {
    $path = parse_url($req->server['request_uri'] ?? '/', PHP_URL_PATH);
    [$status, $type, $body] = bench_route(
        is_string($path) ? $path : '/',
        $req->get ?? [],
        static fn (): PDOStatement => $stmt,
    );
    $res->status($status);
    $res->header('Content-Type', $type);
    $res->end($body);
});
$server->start();

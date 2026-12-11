<?php
// Classic front controller (php-fpm behind nginx, or FrankenPHP without worker mode): one request per script
// run, so the statement is prepared per request on a persistent PDO connection (routes.md, statement policy).
declare(strict_types=1);

require __DIR__ . '/app.php';

$path = parse_url($_SERVER['REQUEST_URI'] ?? '/', PHP_URL_PATH);
[$status, $type, $body] = bench_route(
    is_string($path) ? $path : '/',
    $_GET,
    static fn (): PDOStatement => bench_connect(true)->prepare(BENCH_SQL),
);
http_response_code($status);
header('Content-Type: ' . $type);
echo $body;

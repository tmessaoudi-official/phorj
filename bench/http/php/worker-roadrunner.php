<?php
// RoadRunner (../roadrunner/Dockerfile): each of WORKERS PHP processes boots once, keeps one PDO connection and
// statement, and serves the requests rr hands it over the goridge pipe (routes.md, statement policy). HttpWorker is
// RoadRunner's lowest-overhead PHP side (no PSR-7 objects).
declare(strict_types=1);

require '/rr/vendor/autoload.php';
require __DIR__ . '/app.php';

use Spiral\RoadRunner\Http\HttpWorker;
use Spiral\RoadRunner\Worker;

$http = new HttpWorker(Worker::create());
$stmt = bench_connect(false)->prepare(BENCH_SQL);
$source = static fn (): PDOStatement => $stmt;

while (($req = $http->waitRequest()) !== null) {
    try {
        $path = parse_url($req->uri, PHP_URL_PATH);
        [$status, $type, $body] = bench_route(is_string($path) ? $path : '/', $req->query, $source);
        $http->respond($status, $body, ['Content-Type' => [$type]]);
    } catch (Throwable $e) {
        $http->getWorker()->error((string) $e);
    }
}

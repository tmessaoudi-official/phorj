<?php
// The PHP bench routes (../routes.md), shared by every PHP server: php-fpm (index.php), the FrankenPHP
// worker, Swoole and RoadRunner. Each server only maps its own request/response objects onto bench_route().
declare(strict_types=1);

const BENCH_SQL = 'SELECT id, randomNumber FROM world WHERE id = ?';

function bench_db_path(): string
{
    $p = getenv('PHORJ_BENCH_DB');
    return is_string($p) && $p !== '' ? $p : __DIR__ . '/../data/world.db';
}

function bench_connect(bool $persistent): PDO
{
    return new PDO('sqlite:' . bench_db_path(), null, null, [
        PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION,
        PDO::ATTR_PERSISTENT => $persistent,
    ]);
}

function bench_int(array $query, string $name, int $fallback, int $lo, int $hi): int
{
    $v = $query[$name] ?? null;
    if (!is_string($v) || preg_match('/^-?[0-9]+$/', $v) !== 1) {
        return $fallback;
    }
    $n = (int) $v;
    return ($n < $lo || $n > $hi) ? $fallback : $n;
}

/**
 * @param array<string, mixed> $query
 * @param callable(): PDOStatement $stmt the server's statement source (kept per worker, or prepared per request)
 * @return array{int, string, string} status, Content-Type, body
 */
function bench_route(string $path, array $query, callable $stmt): array
{
    switch ($path) {
        case '/plaintext':
            return [200, 'text/plain', 'Hello, World!'];
        case '/json':
            return [200, 'application/json', json_encode(['message' => 'Hello, World!'], JSON_THROW_ON_ERROR)];
        case '/cpu':
            $n = bench_int($query, 'n', 100, PHP_INT_MIN, PHP_INT_MAX);
            $n = $n < 1 ? 1 : ($n > 1000 ? 1000 : $n);
            $body = '<table>';
            for ($i = 1; $i <= $n; $i++) {
                $body .= '<tr><td>' . $i . '</td><td>' . (($i * $i) % 997) . '</td></tr>';
            }
            return [200, 'text/html; charset=utf-8', $body . '</table>'];
        case '/db':
            $id = bench_int($query, 'id', 1, 1, 10000);
            $s = $stmt();
            $s->execute([$id]);
            $row = $s->fetch(PDO::FETCH_NUM);
            $s->closeCursor();
            if ($row === false) {
                return [404, 'text/plain', 'no row'];
            }
            return [200, 'application/json',
                json_encode(['id' => (int) $row[0], 'randomNumber' => (int) $row[1]], JSON_THROW_ON_ERROR)];
        default:
            return [404, 'text/plain', 'Not Found'];
    }
}

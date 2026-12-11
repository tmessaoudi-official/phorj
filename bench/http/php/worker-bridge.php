<?php
// The transpiled-bridge server: FrankenPHP worker mode running the PHP that `phg transpile
// bench/http/phorj/bridge.phg` emits (scripts/http-bench.sh writes it to var/http-bench/bridge.php). Each request is
// handed to the transpiled code as its wire bytes, so the transpiled `Request.parse` does the parse `phg serve` does
// natively; the transpiled `Routes.handle` answers. `/db` answers 501: Core.Database is native-only (E-TRANSPILE-DB).
declare(strict_types=1);

require '/app/var/http-bench/bridge.php';

ignore_user_abort(true);

$handler = static function (): void {
    $wire = ($_SERVER['REQUEST_METHOD'] ?? 'GET') . ' ' . ($_SERVER['REQUEST_URI'] ?? '/') . " HTTP/1.1\r\n";
    foreach ($_SERVER as $key => $value) {
        if (str_starts_with($key, 'HTTP_')) {
            $wire .= str_replace('_', '-', substr($key, 5)) . ': ' . $value . "\r\n";
        }
    }
    $req = \Main\Request::parse($wire . "\r\n");
    if ($req === null) {
        http_response_code(400);
        return;
    }
    $res = \Main\bridge($req);
    http_response_code($res->status);
    foreach ($res->headerLines as $line) {
        header($line);
    }
    echo $res->body;
};

$max = (int) ($_SERVER['MAX_REQUESTS'] ?? 0);
for ($n = 0; $max === 0 || $n < $max; $n++) {
    $keep = frankenphp_handle_request($handler);
    gc_collect_cycles();
    if (!$keep) {
        break;
    }
}

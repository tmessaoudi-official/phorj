<?php
// Make the SQLite database every bench server reads (`bench/http/routes.md`, route `/db`).
// usage: php make-world.php [PATH]   (default: data/world.db beside this file)
// 10000 rows, randomNumber = (id * 7919) % 10000 + 1: deterministic, so every server answers the same body.
declare(strict_types=1);

$path = $argv[1] ?? __DIR__ . '/data/world.db';
$dir = dirname($path);
if (!is_dir($dir) && !mkdir($dir, 0755, true)) {
    fwrite(STDERR, "make-world: cannot create $dir\n");
    exit(1);
}
$tmp = $path . '.tmp';
@unlink($tmp);
$db = new PDO('sqlite:' . $tmp, null, null, [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]);
$db->exec('CREATE TABLE world(id INTEGER PRIMARY KEY, randomNumber INTEGER NOT NULL)');
$db->beginTransaction();
$ins = $db->prepare('INSERT INTO world(id, randomNumber) VALUES(?, ?)');
for ($id = 1; $id <= 10000; $id++) {
    $ins->execute([$id, ($id * 7919) % 10000 + 1]);
}
$db->commit();
$db = null;
rename($tmp, $path);
echo "make-world: wrote $path (10000 rows)\n";

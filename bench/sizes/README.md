# Collection updates and loops at two sizes

`bench/micro` uses small collections, so it cannot show a cost that grows with the size. These programs can: each prints
`name<TAB>nanoseconds<TAB>result` for one or two sizes, and the `.php` file is what a PHP developer writes by hand.
The results must be equal; the times are compared by a person, no gate reads them.

| program | what | rows |
|---|---|---|
| `list` | `List.append` in a loop: a local, a field, a map value | PERF-LIST-APPEND-QUADRATIC |
| `map` | `Map.set`, `Set.add` and the removes in a loop | PERF-MAP-INSERT-QUADRATIC |
| `queue` | `Deque` and `PriorityQueue` | PERF-DEQUE-PRIORITYQUEUE |
| `loop` | a hot loop in `main`, and beside a call that can throw | PERF-JIT-LEAVES |

Run them several times, one side after the other, on a quiet box with both sides on one core, against release PHP with its JIT:

```bash
taskset -c 7 target/release/phg run bench/sizes/list.phg
```

```bash
docker run --rm --cpuset-cpus=7 -v "$PWD:/w" php:8.6-cli php -d opcache.enable_cli=1 -d opcache.jit=tracing -d opcache.jit_buffer_size=64M /w/bench/sizes/list.php
```

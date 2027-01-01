# Web throughput: `phg serve` above the fastest PHP server

Row: PERF-WEB-REQUESTS (DEC-915: first P1, beat all of them; DEC-635, DEC-639, DEC-640 stand). Written 2027-01-01 18:54.

## Where the time goes (PC, 4 workers, cores 0-3, load on 4-7)

| state | plain text, req/s (4 / 64 connections) | processor time a request, own + system |
|---|---|---|
| released 2026-12-31 | 39,096 (64) | 69 + 15 us |
| one warm program per worker, native code in serve | 65,397 / 67,972 | 17.4 + 16 us |
| Swoole 6.3.2 | 184,000 to 204,000 | 10 + 10 us |

With 34 us a request four cores could answer 118,000; they answer 68,000. The rest is waiting: a worker owns one
connection, so it sleeps while its client thinks, with other connections ready. Both halves are needed.

## Step 1: cheaper code for a request

Done in the prototype: the handler's program is built once per worker, native code is used, the answer is written by
`Core.Native.Http.response` when no header line needs a second look. Next: count what is left of the 17.4 us and remove it.

## Step 2: no worker tied to a connection

Reviewed twice before any code (2027-01-01); the rules marked (R) came out of that.

One readiness poll (`mio`) shared by all workers; whoever has nothing to do takes the next ready connection.

- **Who polls.** A queue of ready connections behind one lock. A worker takes the first. When the queue is empty and nobody
  polls, it polls itself; else it sleeps. (R) A worker that is about to run a handler while nobody polls wakes one sleeper to
  take the poll over, so a long handler delays only its own connection. With every worker busy nobody sleeps, and the wake
  costs nothing.
- **Why not one poll per worker (Swoole, nginx).** A handler that runs for 200 ms would hold every connection of its worker.
- **A connection** is owned by one worker while it works on it and lies in a table otherwise. Readiness that comes meanwhile is
  kept as a mark, and the connection goes back to the queue. (R) It is put in the table before it is registered, and it is
  parked only after a read or a write said `WouldBlock`: then a new edge is certain, on every system.
- **Turns.** (R) After an answer the connection goes to the end of the queue when another one waits, also when its next request
  is already here. So a client that sends a thousand requests at once gets one turn in each round.
- **Reading** is a state (`Framer`: the bytes so far, where the search for the end of the head stands, the length of the body),
  not a blocking loop. The verdicts and the fixed answers of `framing.rs` and `head.rs` stay as they are.
- **Writing** never waits for the client: what the socket does not take stays with the connection, with the place it stands at.
  (R) An answer is sent when the TLS layer has nothing left either (`wants_write`), and `Ok(0)` of a full TLS buffer means
  "blocked", not an error.
- **The socket** is mio's own type, so that Windows arms it again (R); `Conn` keeps its two forms.
- **Deadlines.** DEC-642: a whole request within `--timeout`, else 408. The same time without one byte taken closes a connection
  whose answer waits, as the write timeout does today (R). An idle one closes after it. The poller looks at them on a tick and puts the
  ones that are due in the queue; (R) the worker reads first and judges then, so a request that came in time is not refused
  because all workers were busy.
- **Shutdown**: no new connection; an idle one is read once and closes if nothing came; a request that has begun is finished
  or meets its deadline; an unsent answer is sent or meets its; every answer says `Connection: close`; the process ends when
  the table is empty (R).
- **`--workers 1`** takes the same path. The in-memory `Transport` of the tests stays. `idle.rs`, `wake.rs` and `deadline.rs`
  go away.

### What a client must not be able to do

| risk, new or kept | answer |
|---|---|
| request memory | (R) the first 16 KiB are free. A longer request needs one of as many permits as there are workers, handed out first come first served, each good for a whole request, held until the answer is made. So two uploads never wait for each other, and the memory is what it was before plus 16 KiB for each open connection. The clock of a request that waits for a permit stands still, as it does today for one that waits for a worker |
| unsent answers | (R) parked answers share workers x body cap. An answer that does not fit keeps its worker until the client has taken enough of it, which is today's behaviour for every slow reader. What else a slow reader may do is DEC-894, which waits for the developer |
| file handles | open connections are capped: half the soft limit where `/proc` tells it, else 10,000. At the cap, or when `accept` finds no handle left, the longest idle kept-alive one is closed (DEC-641), else no new one is accepted until one ends |
| a failed `accept` loses the edge | the listener stays marked ready and is tried again at the next close or tick |
| a head that trickles in | the search goes on where it stopped; the deadline is the one of the whole request |
| a panic in a handler | caught per request; the connection closes, its permit comes back, the table stays whole |
| a token used again | a late event can only cause one read that finds nothing |
| `maxBodySize` near the largest number | sums saturate (R) |

### What changes for a client

Nothing in the bytes. A connection ends after 1,000 requests instead of 100, nginx's default: the 100 existed to free its worker.

### With the crate (DEC-639)

`mio` is for every target but wasm32 (the playground compiles `serve`, so that part is left out there). In the same commit: the
policy table and the counts in `UNIFIED-SPEC.md`, `CLAUDE.md`, `VISION.md`, `README.md`, `FEATURES.md`.

### Order, and when to stop

1. A spike of the poll with a fixed answer, no handler: requests a second and processor time. It must pass 300,000 with four
   workers, or the shared poll is the limit and one poll per worker, with stealing, is next.
2. Then the whole of it. Worst failure: a lost wake-up, a connection that has bytes and sits in the table for ever. A test runs
   thousands of connections with requests cut at every byte, without a `--timeout` that would hide it, and asks that every one is answered.

## Step 3: measured against all of them

`scripts/http-bench.sh` with every server on four routes; Workerman, Swow and ngx_php after their downloads are allowed
(DEC-918).

## Decisions Log

- [2027-01-01 18:54] ASSUMED (review): one shared poll instead of one per worker, because a slow handler then holds only its own connection. Alternatives: one poll per worker, as Swoole (fewer locks; slow handlers hold others); a thread that only dispatches (one thread switch a request).
- [2027-01-01 18:54] ASSUMED (review): a kept-alive connection ends after 1,000 requests instead of 100, nginx's default, because the 100 existed to free its worker. Alternatives: keep 100; no limit.
## Resume (stopped 2027-01-01, at the developer's word; nothing of this is on `master`)

- The prototype of step 1 lies on the PC only: the worktree `var/claude/wt-web`, and the same as one patch,
  `var/claude/web-prototype.patch`, to be applied on the landed `master`. It builds and clippy is clean. Of its 339 tests the run
  stopped at the first failure, two counts in the header of `src/transpile/helper_buckets/mod.rs`, corrected since and not run again.
- Next: run those tests, write the one of `serialize()` on all three engines, measure the native answer (the table above is without
  it), then the spike of step 2.

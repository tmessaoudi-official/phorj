#![cfg(feature = "database-postgres")]
//! `Core.Database` Postgres driver (DEC-208 slice I) — LIVE round-trip, gated on a reachable server.
//!
//! A real Postgres round-trip needs a live server, which the build environment does not always have. So
//! this test is OPT-IN via the `PHORJ_PG_TEST_DSN` env var (the same discipline as the PHP oracle's
//! `PHORJ_REQUIRE_PHP`): unset → the test SKIPS LOUDLY (prints how to enable it) and passes, so the
//! standard gate never requires a live Postgres. Set it to a DSN and the full round-trip runs and is
//! asserted on BOTH backends (`interp ≡ VM`) — e.g.
//!
//! ```text
//! PHORJ_PG_TEST_DSN='postgres://developer:developer@localhost:42710/testx?sslmode=disable' \
//!   cargo test --features database-postgres --test db_postgres
//! ```
//!
//! The deterministic, server-free coverage of the driver — DSN dispatch, `?`/`:name`→`$n` translation,
//! SQLSTATE→taxonomy mapping, and credential redaction — lives in the `src/ext/database/postgres.rs` unit
//! tests, which DO run in every gate. This file proves the wire path end-to-end when a server exists.
//!
//! The test uses only its own throwaway table (`phorj_pg_it`, dropped at start and end) with synthetic
//! data — it never reads or touches any application schema in the target database.

use phorj::cli::{cmd_run, cmd_treewalk};

/// Build the round-trip program with `dsn` spliced in. Exercises: throwing connect; DDL via `exec`;
/// positional (`?`) + named (`:n`) binds; `query` with value mapping (int4/text/bool); `execReturningId`
/// via a `RETURNING` clause; and the typed `UniqueViolationError` taxonomy from a PG `23505` SQLSTATE.
fn program(dsn: &str) -> String {
    format!(
        r#"
package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.List;
import Core.Database;
import Core.Database.Connection;
import Core.Database.Statement;
import Core.Database.Row;
import Core.Database.DatabaseError;
import Core.Database.UniqueViolationError;

#[Entry(kind: EntryKind.Cli)] function main(): void {{
    try {{
        Connection db = new Connection("{dsn}");
        discard db.prepare("DROP TABLE IF EXISTS phorj_pg_it").exec();
        discard db.prepare("CREATE TABLE phorj_pg_it(id INT PRIMARY KEY, name TEXT, active BOOLEAN)").exec();

        // Positional binds (`?` -> `$1,$2,$3`).
        discard db
            .prepare("INSERT INTO phorj_pg_it(id, name, active) VALUES(?, ?, ?)")
            .bind(1)
            .bind("Ada")
            .bind(true)
            .exec();
        // Named binds (`:id`/`:name` -> `$1,$2`).
        discard db
            .prepare("INSERT INTO phorj_pg_it(id, name, active) VALUES(:id, :name, false)")
            .bindNamed("id", 2)
            .bindNamed("name", "Grace")
            .exec();

        // Query back, ordered — value mapping int4/text.
        List<Row> rows = db
            .prepare("SELECT id, name FROM phorj_pg_it WHERE id > ? ORDER BY id")
            .bind(0)
            .query();
        for (Row r in rows) {{
            int id = r.getInt("id");
            string name = r.getString("name");
            Output.printLine("{{id}}={{name}}");
        }}

        // RETURNING id -> execReturningId reads the first returned column.
        int newId = db
            .prepare("INSERT INTO phorj_pg_it(id, name, active) VALUES(3, 'Lin', true) RETURNING id")
            .execReturningId();
        Output.printLine("returning={{newId}}");

        // A duplicate PK -> PG 23505 -> the typed UniqueViolationError subtype.
        try {{
            discard db.prepare("INSERT INTO phorj_pg_it(id, name, active) VALUES(1, 'dup', true)").exec();
            Output.printLine("no-dup-error");
        }} catch (UniqueViolationError e) {{
            Output.printLine("unique-violation");
        }}

        // executeMany — the PG-divergent path: at tx-depth 0 it opens its OWN `BEGIN`/`COMMIT`
        // (Postgres rejects a standalone `SAVEPOINT`, unlike SQLite). Two homogeneous int rows.
        int bulk = db
            .prepare("INSERT INTO phorj_pg_it(id, name, active) VALUES(?, 'bulk', true)")
            .executeMany([[20], [21]]);
        Output.printLine("bulk={{bulk}}");

        // Array mapping (slice K): int[]/text[] columns read as typed lists via the array accessors;
        // a List<string> hydration field routes there too.
        discard db.prepare("CREATE TABLE phorj_pg_arr(id INT, nums INT[], tags TEXT[])").exec();
        discard db.prepare("INSERT INTO phorj_pg_arr VALUES(1, ARRAY[1,2,3], ARRAY['a','b'])").exec();
        List<Row> arows = db.prepare("SELECT nums, tags FROM phorj_pg_arr").query();
        for (Row ar in arows) {{
            List<int> nums = ar.getIntList("nums");
            List<string> tags = ar.getStringList("tags");
            Output.printLine("nums={{List.length(nums)}} first={{nums[0]}} tags={{List.length(tags)}}");
        }}
        discard db.prepare("DROP TABLE phorj_pg_arr").exec();

        // A closure transaction — BEGIN/COMMIT through the portable control SQL, returning a value.
        int tx = db.transaction(function(): int throws DatabaseError {{
            Statement s = db.prepare("UPDATE phorj_pg_it SET name = 'upd' WHERE id = 1")?;
            discard s.exec()?;
            return 7;
        }});
        Output.printLine("tx={{tx}}");

        discard db.prepare("DROP TABLE phorj_pg_it").exec();
        db.close();
    }} catch (DatabaseError e) {{
        Output.printLine("unexpected: {{e.message}}");
    }}
}}
"#
    )
}

#[test]
fn postgres_round_trip_on_both_backends() {
    let Ok(dsn) = std::env::var("PHORJ_PG_TEST_DSN") else {
        eprintln!(
            "db_postgres: SKIP — set PHORJ_PG_TEST_DSN to a live Postgres DSN to run the round-trip \
             (e.g. postgres://user:pw@host:5432/db?sslmode=disable). The deterministic driver coverage runs in the \
             src/ext/database/postgres.rs unit tests regardless."
        );
        return;
    };
    let src = program(&dsn);
    let expected =
        "1=Ada\n2=Grace\nreturning=3\nunique-violation\nbulk=2\nnums=3 first=1 tags=2\ntx=7\n";
    let tree = cmd_treewalk(&src).expect("postgres round-trip runs on the interpreter");
    assert_eq!(tree, expected, "interpreter output");
    // interp ≡ VM: the VM must produce byte-identical stdout.
    assert_eq!(
        cmd_run(&src).expect("postgres round-trip runs on the VM"),
        tree,
        "interp ≡ VM"
    );
}

/// DEC-351's D5 fold-in — NESTED savepoints against a live Postgres.
///
/// The nested `commit`/`rollback` path had ZERO coverage on Postgres and MySQL, and the SQL it emitted
/// had drifted into two non-portable forms (a bare `RELEASE`, and a `;`-joined `ROLLBACK TO … ; RELEASE …`
/// pair through the single-statement `control`). Postgres tolerated both, MySQL does not — so the bug was
/// invisible here and fatal there. `savepoint.rs` now single-sources the portable spellings; this proves
/// they actually compose on the wire.
///
/// Its own throwaway table (`phorj_pg_sp`), synthetic data only.
fn savepoint_program(dsn: &str) -> String {
    format!(
        r#"
package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Database;
import Core.Database.Connection;
import Core.Database.Statement;
import Core.Database.Row;
import Core.Database.DatabaseError;

function bal(Connection db): int throws DatabaseError {{
    Statement s = db.prepare("SELECT bal FROM phorj_pg_sp WHERE id = 1")?;
    List<Row> rows = s.query()?;
    return rows[0].getInt("bal")?;
}}

function put(Connection db, int n): void throws DatabaseError {{
    Statement s = db.prepare("UPDATE phorj_pg_sp SET bal = ? WHERE id = 1")?;
    Statement bound = s.bind(n)?;
    discard bound.exec()?;
}}

#[Entry(kind: EntryKind.Cli)] function main(): void {{
    try {{
        Connection db = new Connection("{dsn}");
        discard db.prepare("DROP TABLE IF EXISTS phorj_pg_sp").exec();
        discard db.prepare("CREATE TABLE phorj_pg_sp(id INT PRIMARY KEY, bal INT)").exec();
        discard db.prepare("INSERT INTO phorj_pg_sp(id, bal) VALUES(1, 100)").exec();

        // A nested ROLLBACK: `ROLLBACK TO SAVEPOINT` + `RELEASE SAVEPOINT`, two statements.
        db.begin();
        put(db, 200);
        db.begin();
        put(db, 300);
        db.rollback();
        Output.printLine("after-inner-rollback={{bal(db)}} depth={{db.transactionDepth()}}");
        db.commit();
        Output.printLine("after-outer-commit={{bal(db)}} depth={{db.transactionDepth()}}");

        // A nested COMMIT: `RELEASE SAVEPOINT` — the form MySQL rejects when the keyword is missing.
        db.begin();
        put(db, 400);
        db.begin();
        put(db, 500);
        db.commit();
        Output.printLine("after-inner-commit={{bal(db)}} depth={{db.transactionDepth()}}");
        db.rollback();
        Output.printLine("after-outer-rollback={{bal(db)}} depth={{db.transactionDepth()}}");

        // Three levels, unwound in one call (each level a `ROLLBACK TO`+`RELEASE` pair).
        db.begin(); put(db, 1);
        db.begin(); put(db, 2);
        db.begin(); put(db, 3);
        db.rollbackAll();
        Output.printLine("after-rollback-all={{bal(db)}} depth={{db.transactionDepth()}}");

        discard db.prepare("DROP TABLE phorj_pg_sp").exec();
        db.close();
    }} catch (DatabaseError e) {{
        Output.printLine("unexpected: {{e.message}}");
    }}
}}
"#
    )
}

#[test]
fn nested_savepoints_compose_on_a_live_postgres() {
    let Ok(dsn) = std::env::var("PHORJ_PG_TEST_DSN") else {
        eprintln!(
            "db_postgres: SKIP (nested savepoints) — set PHORJ_PG_TEST_DSN to a live Postgres DSN. \
             The server-free half of this coverage (the portable-form ratchet over every emitter) runs \
             in the src/ext/database/natives/savepoint.rs unit tests regardless."
        );
        return;
    };
    let src = savepoint_program(&dsn);
    let expected = "after-inner-rollback=200 depth=1\n\
                    after-outer-commit=200 depth=0\n\
                    after-inner-commit=500 depth=1\n\
                    after-outer-rollback=200 depth=0\n\
                    after-rollback-all=200 depth=0\n";
    let tree = cmd_treewalk(&src).expect("nested savepoints run on the interpreter");
    assert_eq!(tree, expected, "interpreter output");
    assert_eq!(
        cmd_run(&src).expect("nested savepoints run on the VM"),
        tree,
        "interp ≡ VM"
    );
}

/// A value of a type Phorj cannot read ends the query with an error a program can catch. The rows after it
/// are more than the connection holds, and the server keeps the locks until they are read.
#[test]
fn a_refused_row_leaves_no_lock_on_a_live_postgres() {
    let Ok(dsn) = std::env::var("PHORJ_PG_TEST_DSN") else {
        eprintln!("db_postgres: SKIP — set PHORJ_PG_TEST_DSN to a live Postgres DSN");
        return;
    };
    let src = format!(
        r#"
package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Database;
import Core.Database.Connection;
import Core.Database.DatabaseError;

#[Entry(kind: EntryKind.Cli)] function main(): void {{
    try {{
        Connection one = new Connection("{dsn}");
        Connection two = new Connection("{dsn}");
        discard one.prepare("DROP TABLE IF EXISTS phorj_pg_lock").exec();
        discard one.prepare("CREATE TABLE phorj_pg_lock(id INT)").exec();
        discard one.prepare("INSERT INTO phorj_pg_lock SELECT generate_series(1, 300)").exec();
        discard two.prepare("SET lock_timeout = '4s'").exec();
        try {{
            discard one.prepare("UPDATE phorj_pg_lock SET id = id + 1 RETURNING now(), repeat('x', 100000)").query();
        }} catch (DatabaseError e) {{ Output.printLine("refused"); }}
        int n = two.prepare("UPDATE phorj_pg_lock SET id = id + 1").exec();
        Output.printLine("free {{n}}");
        discard one.prepare("DROP TABLE phorj_pg_lock").exec();
        one.close();
        two.close();
    }} catch (DatabaseError e) {{
        Output.printLine("unexpected: {{e.message}}");
    }}
}}
"#
    );
    for run in [cmd_treewalk, cmd_run] {
        assert_eq!(run(&src).expect("the program runs"), "refused\nfree 300\n");
    }
}

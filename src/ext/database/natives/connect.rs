//! How long a network driver may take to connect. A server that takes the connection and then says nothing
//! would hold the program for good, and one that cannot be reached for as long as the system tries.

use std::net::ToSocketAddrs;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

/// How long to try one address of a server when the DSN names no limit. PHP's Postgres driver takes the same.
const LIMIT: Duration = Duration::from_secs(30);

/// The time the DSN gives one address: [`LIMIT`] when it names none, or 0.
pub(super) fn limit(named: Option<Duration>) -> Duration {
    named.filter(|t| !t.is_zero()).unwrap_or(LIMIT)
}

/// The time for all of `hosts`: `one` for each address they stand for, as the drivers try them in turn.
fn for_all(one: Duration, hosts: impl Iterator<Item = impl ToSocketAddrs>) -> Duration {
    // A name that stands for nothing is the driver's to report.
    let counts = hosts.map(|host| host.to_socket_addrs().map_or(1, |all| all.count().max(1)));
    times(one, counts.sum())
}

/// `one`, `count` times, and at least once.
fn times(one: Duration, count: usize) -> Duration {
    one.saturating_mul(u32::try_from(count.max(1)).unwrap_or(u32::MAX))
}

/// What an attempt tells the caller: how long the connect may take, now that the names are looked up, and
/// then its answer.
enum Step<T> {
    LookedUp(Duration),
    Done(T),
}

/// `connect()`, or the error of `redacted` when it has no answer within `one` for each address of `hosts`
/// (and the same time before that to look up the names). The drivers bound only the socket, not the lookup
/// nor the greeting of the server, so the attempt runs beside the caller; one that is given up ends when
/// its connection does (see [`silent`]).
pub(super) fn within<T: Send + 'static>(
    one: Duration,
    hosts: Vec<String>,
    redacted: &str,
    connect: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    let failed = |why: String| {
        Err(format!(
            "<<ConnectionError>>Core.Database: cannot connect to `{redacted}`: {why}"
        ))
    };
    if let Err(waiting) = silent::may_try(redacted) {
        return failed(format!(
            "{waiting} earlier attempts are still without an answer"
        ));
    }
    let (send, receive) = std::sync::mpsc::channel();
    let mut limit = times(one, hosts.len());
    let (mine, theirs) = silent::attempt(redacted);
    let attempt = std::thread::Builder::new().spawn(move || {
        // Dropped last, however this ends: after a connection nobody took.
        let _until_the_end = theirs;
        let names = hosts.iter().map(|host| (host.as_str(), 0));
        let _ = send.send(Step::LookedUp(for_all(one, names)));
        let _ = send.send(Step::Done(connect()));
    });
    if let Err(e) = attempt {
        return failed(e.to_string());
    }
    loop {
        match receive.recv_timeout(limit) {
            Ok(Step::LookedUp(all)) => limit = all,
            Ok(Step::Done(answer)) => {
                silent::answered(redacted);
                return Ok(answer);
            }
            Err(RecvTimeoutError::Timeout) => {
                mine.give_up();
                return failed(format!("no answer within {} ms", limit.as_millis()));
            }
            Err(RecvTimeoutError::Disconnected) => {
                return failed("the driver stopped without an answer".to_string());
            }
        }
    }
}

/// Servers that take a connection and stay silent. An attempt that is given up holds a thread and a
/// connection until the server ends it, so such a server is tried ever more seldom: one that never answers
/// collects about 160 attempts in a day and 750 in a month.
mod silent {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::time::{Duration, Instant};

    /// How many given-up attempts may wait for a server before it is refused.
    pub(super) const MOST: usize = 32;

    /// How long a server is refused for which `waiting` attempts wait: 10 s longer with each.
    pub(super) fn pause(waiting: usize) -> Duration {
        let past = u32::try_from((waiting + 1).saturating_sub(MOST)).unwrap_or(u32::MAX);
        Duration::from_secs(10).saturating_mul(past)
    }

    struct Server {
        /// The attempts that were given up and have not ended.
        waiting: usize,
        /// When the last one was given up, or let through to try again.
        last: Instant,
        /// It has answered since the last one was given up.
        answers: bool,
    }

    /// By DSN, without its password. One with nothing waiting has no entry.
    static SERVERS: Mutex<BTreeMap<String, Server>> = Mutex::new(BTreeMap::new());

    fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
        what.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `server` may be tried now, or how many attempts wait for it.
    pub(super) fn may_try(server: &str) -> Result<(), usize> {
        match lock(&SERVERS).get_mut(server) {
            Some(s) if s.waiting >= MOST && !s.answers => {
                if s.last.elapsed() < pause(s.waiting) {
                    return Err(s.waiting);
                }
                s.last = Instant::now();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// `server` works again, whatever the old connections do.
    pub(super) fn answered(server: &str) {
        if let Some(s) = lock(&SERVERS).get_mut(server) {
            s.answers = true;
        }
    }

    enum Stage {
        Running,
        GivenUp,
        Ended,
    }

    /// One attempt at a server, as its caller and its thread hold it.
    pub(super) struct Attempt(Arc<(String, Mutex<Stage>)>);

    /// The thread's side: dropping it ends the attempt.
    pub(super) struct Running(Attempt);

    pub(super) fn attempt(server: &str) -> (Attempt, Running) {
        let both = Arc::new((server.to_owned(), Mutex::new(Stage::Running)));
        (Attempt(both.clone()), Running(Attempt(both)))
    }

    impl Attempt {
        /// Nobody waits for it any more. One that has just ended does not count.
        pub(super) fn give_up(&self) {
            let (server, stage) = &*self.0;
            let mut stage = lock(stage);
            if matches!(*stage, Stage::Running) {
                *stage = Stage::GivenUp;
                let mut servers = lock(&SERVERS);
                let s = servers.entry(server.clone()).or_insert_with(|| Server {
                    waiting: 0,
                    last: Instant::now(),
                    answers: false,
                });
                s.waiting += 1;
                s.last = Instant::now();
                s.answers = false;
            }
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            let (server, stage) = &*self.0 .0;
            let mut stage = lock(stage);
            if matches!(*stage, Stage::GivenUp) {
                let mut servers = lock(&SERVERS);
                if let Some(s) = servers.get_mut(server) {
                    s.waiting -= 1;
                    if s.waiting == 0 {
                        servers.remove(server);
                    }
                }
            }
            *stage = Stage::Ended;
        }
    }

    #[cfg(test)]
    pub(super) fn waiting(server: &str) -> usize {
        lock(&SERVERS).get(server).map_or(0, |s| s.waiting)
    }

    /// Let `time` pass for `server`.
    #[cfg(test)]
    pub(super) fn later(server: &str, time: Duration) {
        if let Some(s) = lock(&SERVERS).get_mut(server) {
            s.last = s.last.checked_sub(time).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::time::Instant;

    /// The error of `open(dsn)` for a server that takes the connection and never speaks, and the time taken.
    fn against_a_silent_server<T>(
        open: fn(&str) -> Result<T, String>,
        dsn: impl Fn(u16) -> String,
    ) -> (String, Duration) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let start = Instant::now();
        let Err(e) = open(&dsn(port)) else {
            panic!("a server that never speaks was taken for a database");
        };
        (e, start.elapsed())
    }

    #[test]
    fn a_dsn_without_a_limit_gets_one() {
        assert_eq!(limit(None), LIMIT);
        assert_eq!(limit(Some(Duration::ZERO)), LIMIT);
        assert_eq!(limit(Some(Duration::from_secs(2))), Duration::from_secs(2));
    }

    #[test]
    fn every_address_gets_its_time() {
        let one = Duration::from_secs(5);
        let all = |one, hosts: &[&str]| for_all(one, hosts.iter().map(|host| (*host, 0)));
        assert_eq!(all(one, &[]), one);
        assert_eq!(all(one, &["127.0.0.1"]), one);
        assert_eq!(all(one, &["127.0.0.1", "::1", "10.0.0.1"]), one * 3);
        let two_of_one_name = [([127, 0, 0, 1], 0).into(), ([127, 0, 0, 2], 0).into()];
        let hosts: [&[std::net::SocketAddr]; 3] = [&two_of_one_name, &[], &two_of_one_name[..1]];
        assert_eq!(for_all(one, hosts.into_iter()), one * 4);
        assert_eq!(all(Duration::MAX, &["::1", "::1"]), Duration::MAX);
    }

    /// Wait until no given-up attempt at `server` is left.
    fn all_ended(server: &str) {
        let end = Instant::now() + Duration::from_secs(20);
        while silent::waiting(server) > 0 {
            assert!(
                Instant::now() < end,
                "an attempt that has ended still counts"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A silent server is refused after a number of attempts, tried again after a while, and taken back
    /// as soon as it answers, though the old connections are still silent.
    #[test]
    fn a_silent_server_does_not_collect_attempts_without_end() {
        let one = Duration::from_millis(20);
        let gate = std::sync::Arc::new(std::sync::RwLock::new(()));
        let closed = gate.write().unwrap();
        let attempt = |server: &str| {
            let gate = gate.clone();
            within(one, vec![], server, move || drop(gate.read())).unwrap_err()
        };
        let answer = |server: &str| within(LIMIT, vec![], server, || ());
        for _ in 0..silent::MOST {
            let e = attempt("test://silent");
            assert!(e.contains("no answer within 20 ms"), "{e}");
        }
        let e = answer("test://silent").unwrap_err();
        assert!(e.contains("32 earlier attempts"), "{e}");
        assert!(attempt("test://other").contains("no answer"));

        silent::later("test://silent", Duration::from_secs(10));
        assert!(attempt("test://silent").contains("no answer"));
        assert!(answer("test://silent").is_err());

        // Refused for longer with each attempt.
        silent::later("test://silent", Duration::from_secs(10));
        assert!(answer("test://silent").is_err());
        silent::later("test://silent", Duration::from_secs(10));
        answer("test://silent").unwrap();
        answer("test://silent").unwrap();
        assert_eq!(silent::waiting("test://silent"), silent::MOST + 1);
        assert!(attempt("test://silent").contains("no answer"));
        assert!(answer("test://silent").is_err());

        drop(closed);
        all_ended("test://silent");
        all_ended("test://other");
        answer("test://silent").unwrap();
    }

    #[test]
    fn the_pause_grows_with_the_attempts_that_wait() {
        let seconds = |waiting| silent::pause(waiting).as_secs();
        assert_eq!([31, 32, 33, 159].map(seconds), [0, 10, 20, 1280]);
        assert!(silent::pause(usize::MAX - 1) > Duration::from_secs(1 << 32));
    }

    /// A driver that panics is no silent server, whether somebody still waits for it or not.
    #[test]
    fn a_driver_that_panics_does_not_count() {
        let fails = || -> () { panic!("a driver that panics (expected in this test)") };
        for _ in 0..=silent::MOST {
            let e = within(LIMIT, vec![], "test://panics", fails).unwrap_err();
            assert!(e.contains("stopped without an answer"), "{e}");
        }
        assert_eq!(silent::waiting("test://panics"), 0);
        let (open, gate) = std::sync::mpsc::channel::<()>();
        let late = move || {
            let _ = gate.recv();
            fails()
        };
        let e = within(Duration::from_millis(20), vec![], "test://panics", late).unwrap_err();
        assert!(e.contains("no answer within 20 ms"), "{e}");
        assert_eq!(silent::waiting("test://panics"), 1);
        drop(open);
        all_ended("test://panics");
    }

    /// The caller's time is up just as the attempt ends.
    #[test]
    fn an_attempt_that_has_ended_is_not_given_up() {
        let (mine, theirs) = silent::attempt("test://ended");
        drop(theirs);
        mine.give_up();
        assert_eq!(silent::waiting("test://ended"), 0);
    }

    #[cfg(feature = "database-postgres")]
    #[test]
    fn a_silent_postgres_server_is_given_up() {
        let (e, took) = against_a_silent_server(super::super::postgres::open, |port| {
            format!("postgres://u:secret@127.0.0.1:{port}/d?sslmode=disable&connect_timeout=1")
        });
        assert!(e.starts_with("<<ConnectionError>>"), "{e}");
        assert!(e.contains("no answer within 1000 ms"), "{e}");
        assert!(!e.contains("secret"), "{e}");
        assert!(took < Duration::from_secs(20), "{took:?}");
    }

    #[cfg(feature = "database-mysql")]
    #[test]
    fn a_silent_mysql_server_is_given_up() {
        let (e, took) = against_a_silent_server(super::super::mysql::open, |port| {
            format!("mysql://u:secret@127.0.0.1:{port}/d?tcp_connect_timeout_ms=500")
        });
        assert!(e.starts_with("<<ConnectionError>>"), "{e}");
        assert!(e.contains("no answer within 500 ms"), "{e}");
        assert!(!e.contains("secret"), "{e}");
        assert!(took < Duration::from_secs(20), "{took:?}");
    }
}

//! What a DSN may name and what a diagnostic may show of it.
//!
//! A bare path is a SQLite database, so a DSN no driver recognises used to become one: a mistyped scheme
//! or a PDO-shaped `pgsql:…` created a file named after the whole text, credentials included, or printed
//! it in the error. [`refuse_foreign`] stops those before the SQLite driver sees them, and never repeats
//! the text. [`redact_dsn_password`] is for the drivers that do print a DSN: where the two readings of a
//! text differ it hides more, never less.

/// Names of a server database, as a scheme (`mysql://`) or as a PDO prefix (`mysql:host=…`).
const SERVERS: [&str; 5] = ["pgsql", "postgres", "postgresql", "mysql", "mariadb"];
/// A parameter whose name holds one of these carries a secret.
const SECRET: [&str; 5] = ["pass", "pwd", "secret", "token", "key"];

/// Refuse a DSN meant for a database server that is not one of ours: any `scheme://` left over by the
/// dispatcher, a PDO-shaped `mysql:…`/`pgsql:…`, and a `host=… password=…` keyword text. What remains is
/// `sqlite:PATH`, `:memory:`, `file:…` or a bare path.
pub(super) fn refuse_foreign(dsn: &str) -> Result<(), String> {
    const KNOWN: &str =
        "use `sqlite:PATH`, `postgres://user@host/db` or `mysql://user@host/db`, in lower case";
    if let Some(path) = dsn.strip_prefix("sqlite:").or(dsn.strip_prefix("file:")) {
        if path.starts_with("//") && holds_userinfo(path) {
            return Err(format!(
                "<<ConnectionError>>Core.Database: a SQLite DSN names a file, not a user and a host: {KNOWN}"
            ));
        }
        return Ok(());
    }
    let scheme = dsn.split(':').next().unwrap_or(dsn);
    let is_name = !scheme.is_empty()
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b));
    let server = dsn.len() > scheme.len() && SERVERS.iter().any(|s| scheme.eq_ignore_ascii_case(s));
    if dsn.contains("://") || server || (holds_userinfo(dsn) && !names_drive(dsn)) {
        let named = if is_name {
            format!(" `{scheme}:`")
        } else {
            String::new()
        };
        return Err(format!(
            "<<ConnectionError>>Core.Database: unknown DSN scheme{named}: {KNOWN}"
        ));
    }
    let lower = dsn.to_ascii_lowercase();
    if ["pass", "pwd"].iter().any(|s| lower.contains(s)) && redact_dsn_password(dsn) != dsn {
        return Err(format!(
            "<<ConnectionError>>Core.Database: a `password=` DSN is not supported: {KNOWN}"
        ));
    }
    Ok(())
}

/// Whether `text` reads as `user:PASS@host`: such a text is no file name, and a driver would print it.
fn holds_userinfo(text: &str) -> bool {
    text.split_once(':')
        .is_some_and(|(_, after)| after.contains('@'))
}

/// `C:\dir\me@home.db`: the first `:` belongs to a drive.
fn names_drive(dsn: &str) -> bool {
    let b = dsn.as_bytes();
    b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/')
}

/// Replace every secret of a DSN with `***`, for use in connect diagnostics: the URL form
/// (`postgres://user:PASS@host/db?password=PASS`) and the keyword form (`host=… password=PASS …`).
/// Defense-in-depth: the password is also never RETAINED on the handle (it lives only transiently in the
/// driver's config during connect), so this scrubs the one place a raw DSN could still surface.
pub(super) fn redact_dsn_password(dsn: &str) -> String {
    match dsn.find("://") {
        Some(i) => redact_url(&dsn[..i + 3], &dsn[i + 3..]),
        None => redact_keywords(dsn),
    }
}

fn is_secret(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    // A percent-encoded name is read after decoding by the drivers; it is not decoded here.
    name.contains('%') || SECRET.iter().any(|s| name.contains(s))
}

/// The user and password end at the LAST `@`: a password may hold an unencoded `@`, `/` or `?`.
fn redact_url(scheme: &str, after: &str) -> String {
    let (userinfo, rest) = match after.rfind('@') {
        Some(at) => after.split_at(at),
        // `user:PASS` with its host left out reads as `host:port`; a port is a number.
        None => {
            let end = after.find(['/', '?']).unwrap_or(after.len());
            let port = after[..end].split_once(':').map_or("", |(_, p)| p);
            let hosts = after.starts_with('[') || after[..end].contains(',');
            if hosts || port.bytes().all(|b| b.is_ascii_digit()) {
                ("", after)
            } else {
                after.split_at(end)
            }
        }
    };
    let userinfo = match userinfo.split_once(':') {
        Some((user, _)) => format!("{user}:***"),
        None => userinfo.to_string(),
    };
    let body = format!("{userinfo}{rest}");
    let Some((head, query)) = body.split_once('?') else {
        return format!("{scheme}{body}");
    };
    let query: Vec<String> = query
        .split('&')
        .map(|p| match p.split_once('=') {
            Some((n, _)) if is_secret(n) => format!("{n}=***"),
            _ => p.to_string(),
        })
        .collect();
    format!("{scheme}{head}?{}", query.join("&"))
}

/// `name = VALUE` pairs: a value is `'…'` with `\` escapes, or runs to the next blank not escaped by `\`.
/// A `;` separates the pairs of a PDO text, but is a plain character of a libpq password: it ends a value
/// only when that value is shown.
fn redact_keywords(dsn: &str) -> String {
    let mut out = String::with_capacity(dsn.len());
    let mut rest = dsn;
    while let Some(eq) = rest.find('=') {
        let (before, value) = (&rest[..eq], &rest[eq + 1..]);
        let name = before
            .trim_end()
            .rsplit(|c: char| c.is_whitespace() || c == ';' || c == ':')
            .next()
            .unwrap_or(before);
        let start = value.len() - value.trim_start().len();
        let secret = is_secret(name);
        let end = start + value_len(&value[start..], secret);
        out.push_str(&rest[..=eq]);
        if secret {
            out.push_str("***");
        } else {
            out.push_str(&value[..end]);
        }
        rest = &value[end..];
    }
    out.push_str(rest);
    out
}

fn value_len(value: &str, secret: bool) -> usize {
    let quoted = value.starts_with('\'');
    let mut escaped = false;
    for (i, c) in value.char_indices().skip(usize::from(quoted)) {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if quoted && c == '\'' {
            return i + 1;
        } else if !quoted && (c.is_whitespace() || (c == ';' && !secret)) {
            return i;
        }
    }
    value.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_url_form_password() {
        assert_eq!(
            redact_dsn_password("postgres://user:s3cr3t@localhost:5432/db"),
            "postgres://user:***@localhost:5432/db"
        );
        // No password in the URL → unchanged.
        assert_eq!(
            redact_dsn_password("postgres://user@localhost/db"),
            "postgres://user@localhost/db"
        );
        // Query params after the authority are preserved.
        assert_eq!(
            redact_dsn_password("postgresql://u:p@h/db?sslmode=disable"),
            "postgresql://u:***@h/db?sslmode=disable"
        );
    }

    #[test]
    fn redacts_keyword_form_password() {
        assert_eq!(
            redact_dsn_password("host=localhost user=me password=secret dbname=x"),
            "host=localhost user=me password=*** dbname=x"
        );
        assert_eq!(
            redact_dsn_password("host=h password=trailing"),
            "host=h password=***"
        );
    }

    #[test]
    fn every_secret_of_a_url_dsn_is_hidden() {
        for (dsn, shown) in [
            ("postgres://u:pw@h:5432/db", "postgres://u:***@h:5432/db"),
            ("postgres://u@h:5432/db", "postgres://u@h:5432/db"),
            ("postgres://h:5432/db?a=b", "postgres://h:5432/db?a=b"),
            ("postgres://h1:1,h2:2/db", "postgres://h1:1,h2:2/db"),
            ("postgres://[::1]:5432/db", "postgres://[::1]:5432/db"),
            ("mysql://u:p@w@h/db", "mysql://u:***@h/db"),
            ("mysql://u:p/w@h/db", "mysql://u:***@h/db"),
            ("mysql://u:p?w@h/db", "mysql://u:***@h/db"),
            ("mysql://u:pw", "mysql://u:***"),
            ("mysql://u:pw/db", "mysql://u:***/db"),
            (
                "postgres://u@h/db?sslmode=disable&Password=a&sslkey=b&p%61ss=c&x=d",
                "postgres://u@h/db?sslmode=disable&Password=***&sslkey=***&p%61ss=***&x=d",
            ),
            (
                "postgres://u@h/db?password=a@b",
                "postgres://u@h/db?password=***",
            ),
        ] {
            assert_eq!(redact_dsn_password(dsn), shown, "{dsn}");
        }
    }

    #[test]
    fn every_secret_of_a_keyword_dsn_is_hidden() {
        for (dsn, shown) in [
            (
                "host=h password=pw dbname=d",
                "host=h password=*** dbname=d",
            ),
            ("PASSWORD=a password=b x=c", "PASSWORD=*** password=*** x=c"),
            ("password = pw dbname=d", "password =*** dbname=d"),
            ("password='a b' x=c", "password=*** x=c"),
            (r"password='a\' b' x=c", "password=*** x=c"),
            (r"password=a\ b x=c", "password=*** x=c"),
            ("password='open x=c", "password=***"),
            (
                "pgsql:host=h;password=a;b dbname=d",
                "pgsql:host=h;password=*** dbname=d",
            ),
            ("data/app.db", "data/app.db"),
        ] {
            assert_eq!(redact_dsn_password(dsn), shown, "{dsn}");
        }
    }

    #[test]
    fn a_dsn_for_a_server_never_reaches_the_sqlite_driver() {
        for dsn in [
            "Postgres://u:hunter2@h/db",
            "pgsql://u:hunter2@h/db",
            "sqlserver://u:hunter2@h/db",
            " mysql://u:hunter2@h/db",
            "://u:hunter2@h",
            "pgsql:host=h;password=hunter2",
            "MySQL:host=h;password=hunter2",
            "postgres:u:hunter2@h",
            "host=h password=hunter2",
            "host=h PWD = 'hunter2'",
            "u:hunter2@h/db",
            "redis:hunter2@h/0",
            "u:hunter2@tcp(h:3306)/db",
            "sqlite://u:hunter2@h/db",
            "file://u:hunter2@h/db",
        ] {
            let e = refuse_foreign(dsn).expect_err(dsn);
            assert!(e.starts_with("<<ConnectionError>>"), "{dsn}: {e}");
            assert!(!e.contains("hunter2"), "{dsn}: {e}");
        }
        for dsn in [
            "sqlite::memory:",
            ":memory:",
            "sqlite:/data/a=b.db",
            "data/app.db",
            "mysql",
            "file:app.db?mode=ro",
            "/srv/x@y:1/app.db",
            "key=1.db",
            "C:\\data\\me@home.db",
            "C:/data/me@home.db",
            "sqlite:C:/data/me@home.db",
            "sqlite:///data/me@home.db",
            "me@home.db",
            "passwords.db",
            "",
        ] {
            assert_eq!(refuse_foreign(dsn), Ok(()), "{dsn}");
        }
    }
}

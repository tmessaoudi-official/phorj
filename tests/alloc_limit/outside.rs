//! What a program reads from outside and what it sends: the rows of a query, the values bound to it, the body of
//! an answer, a mail.

use super::{refuses_at, run_limited, LIMIT_KIB, SMALL_KIB};

const DATABASE: [&str; 5] = [
    "Core.String",
    "Core.List",
    "Core.Database",
    "Core.Database.Connection",
    "Core.Database.DatabaseError",
];

/// The statements of `body` with a connection `db`. A program can catch what the database refuses, not a
/// memory that is used up.
fn with_database(limit_kib: u64, tag: &str, body: &str) {
    let body = format!(
        "try {{\nConnection db = new Connection(\"sqlite::memory:\");\n{body}\n}} \
         catch (DatabaseError e) {{ Output.printLine(\"caught {{e.message}}\"); }}"
    );
    refuses_at(limit_kib, tag, &DATABASE, &body);
}

/// Numbers from 1, as many as the memory never holds.
const ROWS: &str =
    "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 900000000) ";

#[test]
fn the_rows_of_a_query_past_the_limit_are_refused() {
    let query = |tag: &str, select: &str| {
        let run = format!(
            "var rows = db.prepare(\"{ROWS}{select}\").query();\n\
             Output.printLine(\"{{List.length(rows)}}\");"
        );
        with_database(SMALL_KIB, tag, &run);
    };
    query("db-rows-narrow", "SELECT n FROM c");
    query(
        "db-rows-text",
        "SELECT n, 'a text that is not a short one ' || n AS t FROM c",
    );
    query("db-rows-blob", "SELECT zeroblob(1000000) AS b FROM c");
}

#[test]
fn a_cell_past_the_limit_is_refused() {
    let cells = "var rows = db.prepare(\"SELECT zeroblob(900000000) AS a, zeroblob(900000000) AS b\").query();\n\
                 Output.printLine(\"{List.length(rows)}\");";
    with_database(LIMIT_KIB, "db-cell", cells);
}

#[test]
fn a_bound_value_past_the_limit_is_refused() {
    let bound = "string s = String.repeat(\"b\", 700000000);\n\
                 var rows = db.prepare(\"SELECT length(?) + length(?) AS n\").bind(s).bind(s).query();\n\
                 Output.printLine(\"{List.length(rows)}\");";
    with_database(LIMIT_KIB, "db-bound", bound);
}

/// A server that answers every request with the same body of 60 MB.
#[cfg(feature = "http-client")]
fn large_answers() -> u16 {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("address").port();
    std::thread::spawn(move || {
        let body = vec![b'x'; 60_000_000];
        for stream in listener.incoming() {
            let mut stream = stream.expect("a request");
            let mut head = [0; 4096];
            let _ = stream.read(&mut head);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 60000000\r\n\r\n");
            let _ = stream.write_all(&body); // refused at last: the program has ended
        }
    });
    port
}

#[cfg(feature = "http-client")]
#[test]
fn answers_past_the_limit_are_refused() {
    let port = large_answers();
    let imports = [
        "Core.List",
        "Core.HttpClientModule",
        "Core.HttpClientModule.HttpClient",
        "Core.HttpClientModule.HttpResponse",
        "Core.HttpClientModule.HttpClientError",
    ];
    for (tag, kind) in [("bytes", "bodyBytes"), ("text", "body")] {
        let ty = if tag == "bytes" { "bytes" } else { "string" };
        let body = format!(
            "try {{\nHttpClient c = new HttpClient().allowLoopback(true);\nmutable List<{ty}> all = new List<{ty}>();\n\
             for (int i in 0..100) {{\nHttpResponse r = c.get(\"http://127.0.0.1:{port}/\");\n\
             all = List.append(all, r.{kind}());\n}}\nOutput.printLine(\"{{List.length(all)}}\");\n}} \
             catch (HttpClientError e) {{ Output.printLine(\"caught {{e.message}}\"); }}"
        );
        refuses_at(SMALL_KIB, &format!("answers-{tag}"), &imports, &body);
    }
}

/// `fill` of an email that fits by itself; the forms it takes to be sent do not.
#[cfg(feature = "mail")]
fn mail_is_refused(tag: &str, fill: &str, send: &str) {
    let mut imports = vec![
        "Core.String",
        "Core.Bytes",
        "Core.Mail",
        "Core.Mail.Mailer",
        "Core.Mail.Email",
        "Core.Mail.Address",
        "Core.Mail.NullTransport",
        "Core.Mail.MailError",
    ];
    if fill.contains("Attachment") {
        imports.push("Core.Mail.Attachment");
    }
    let body = format!(
        "try {{\nMailer m = new Mailer(new NullTransport());\nstring s = String.repeat(\"b\", 450000000);\n\
         Email e = new Email().from(Address.of(\"a@example.io\")).to(Address.of(\"b@example.io\")).{fill};\n\
         {send}\nOutput.printLine(\"{{Bytes.length(Bytes.fromString(s))}} sent\");\n}} \
         catch (MailError er) {{ Output.printLine(\"caught {{er.message}}\"); }}"
    );
    refuses_at(LIMIT_KIB, tag, &imports, &body);
}

#[cfg(feature = "mail")]
#[test]
fn a_mail_with_a_file_past_the_limit_is_refused() {
    mail_is_refused(
        "mail-file",
        "attach(Attachment.fromBytes(\"a.png\", \"image/png\", Bytes.fromString(s)))",
        "m.send(e);",
    );
}

#[cfg(feature = "mail")]
#[test]
fn a_mail_with_a_text_past_the_limit_is_refused() {
    mail_is_refused("mail-text", "text(s)", "m.send(e);");
}

#[cfg(feature = "mail")]
#[test]
fn a_mail_with_a_page_past_the_limit_is_refused() {
    mail_is_refused("mail-html", "html(s)", "m.send(e);");
}

#[cfg(feature = "mail")]
#[test]
fn a_batch_of_mails_past_the_limit_is_refused() {
    mail_is_refused("mail-batch", "text(s)", "discard m.sendAll([e]);");
}

/// What fits is sent, also when it takes most of what is there: a file the encoding makes three times as
/// long, and a page, whose text is derived.
#[cfg(feature = "mail")]
#[test]
fn a_large_mail_that_fits_is_sent() {
    let dir = std::env::temp_dir().join(format!("phorj-large-mail-{}", std::process::id()));
    let imports = [
        "Core.String",
        "Core.Bytes",
        "Core.Mail",
        "Core.Mail.Mailer",
        "Core.Mail.Email",
        "Core.Mail.Address",
        "Core.Mail.Attachment",
        "Core.Mail.FileTransport",
        "Core.Mail.MailError",
    ];
    let body = format!(
        "try {{\nMailer m = new Mailer(new FileTransport(\"{}\"));\nAddress a = Address.of(\"a@example.io\");\n\
         bytes file = Bytes.fromString(String.repeat(\"=\", 20000000));\n\
         m.send(new Email().from(a).to(a).attach(Attachment.fromBytes(\"a.txt\", \"text/plain\", file)));\n\
         m.send(new Email().from(a).to(a).html(String.repeat(\"a line of a page<br>\\n\", 1000000)));\n\
         Output.printLine(\"sent\");\n}} catch (MailError e) {{ Output.printLine(\"caught {{e.message}}\"); }}",
        dir.display()
    );
    for leg in [None, Some("--tree-walker")] {
        let (out, code, err) = run_limited(LIMIT_KIB, "mail-fits", &imports, &body, leg);
        assert_eq!(
            (out.as_str(), code),
            ("before\nsent\n", 0),
            "{leg:?}: {err}"
        );
    }
    let sizes = [0, 1].map(|n| {
        let mail = dir.join(format!("phorj-mail-{n}.eml"));
        std::fs::metadata(mail).expect("a mail").len()
    });
    assert!(sizes[0] > 60_000_000 && sizes[1] > 35_000_000, "{sizes:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The name of a column stands in the message when a row has none of that name; the name of a column comes
/// from the file of the database.
#[test]
fn a_name_of_a_column_past_the_limit_is_refused() {
    with_database(
        LIMIT_KIB,
        "db-name-asked",
        "string s = String.repeat(\"b\", 900000000);\nvar rows = db.prepare(\"SELECT 1 AS n\").query();\n\
         Output.printLine(\"{List.length(rows)} {rows[0].getInt(s)}\");",
    );
}

/// A subject is written six times as long at the worst, and copied to be sent.
#[cfg(feature = "mail")]
#[test]
fn a_mail_with_a_subject_past_the_limit_is_refused() {
    mail_is_refused("mail-subject", "subject(s)", "m.send(e);");
}

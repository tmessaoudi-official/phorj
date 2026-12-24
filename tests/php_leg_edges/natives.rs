//! Natives whose PHP builtin takes an input the kernel refuses, or the other way round.

use crate::{agrees, faults, program};

fn text(expr: &str) -> String {
    program(
        &["Core.String"],
        "",
        &format!("Output.printLine(\"{{{expr}}}\");"),
    )
}

#[test]
fn split_once_refuses_an_empty_separator() {
    let split = |sep: &str| {
        program(
            &["Core.String", "Core.List"],
            "",
            &format!(
                "string sep = \"{sep}\"; var p = String.splitOnce(\"a=b=c\", sep); \
                 Output.printLine(\"{{List.length(p)}} {{p[0]}}\");"
            ),
        )
    };
    agrees(&split("="), "2 a\n");
    agrees(&split("x"), "1 a=b=c\n");
    faults(&split(""), "String.splitOnce: separator must not be empty");
}

#[test]
fn round_has_no_int_for_what_is_out_of_range() {
    let round = |x: &str| {
        program(
            &["Core.Math"],
            "",
            &format!("float z = 0.0; float x = {x}; Output.printLine(\"{{Math.round(x + z)}}\");"),
        )
    };
    let powers = [
        ("2.5", "3\n"),
        ("-2.5", "-3\n"),
        ("-0.4", "0\n"),
        ("1e15", "1000000000000000\n"),
        ("-9223372036854775808.0", "-9223372036854775808\n"),
        ("9223372036854774784.0", "9223372036854774784\n"),
    ];
    for (x, want) in powers {
        agrees(&round(x), want);
    }
    for x in [
        "9223372036854775808.0",
        "1e300",
        "-1e300",
        "Math.sqrt(-1.0)",
        "Math.pow(10.0, 400.0)",
    ] {
        faults(&round(x), "Math.round: float is out of int range");
    }
}

#[test]
fn base64_decodes_padded_text_only() {
    let decode = |s: &str| {
        program(
            &["Core.Encoding", "Core.Bytes"],
            "",
            &format!(
                "string s = \"{s}\"; if (var b = Encoding.base64Decode(s)) {{ Output.printLine(\"{{Bytes.length(b)}}\"); }} \
                 else {{ Output.printLine(\"null\"); }}"
            ),
        )
    };
    for (s, want) in [
        ("YQ==", "1\n"),
        ("YWI=", "2\n"),
        ("", "0\n"),
        ("AP/+", "3\n"),
    ] {
        agrees(&decode(s), want);
    }
    let refused = [
        "YQ",
        "YWI",
        "YQ=",
        " YQ==",
        "YQ==\\n",
        "Y Q==",
        "YQ==   \\t",
        "    ",
        "\\r\\n\\r\\n",
        "YQ==YQ==",
        "=YQ=",
        "Y===",
        "====",
        "YQ-_",
        "\\u{e9}YQ",
    ];
    for s in refused {
        agrees(&decode(s), "null\n");
    }
}

#[test]
fn a_byte_native_never_leaves_half_a_character() {
    agrees(
        &text("String.translate(\"café\", \"cf\", \"CF\")"),
        "CaFé\n",
    );
    agrees(&text("String.translate(\"café\", \"é\", \"è\")"), "cafè\n");
    agrees(&text("String.padLeft(\"é\", 5, \"ab\")"), "ababé\n");
    agrees(&text("String.padRight(\"ab\", 5, \"é\")"), "abééé\n");
}

/// DEC-864: characters pair with characters, and the last pair of a character written twice counts.
#[test]
fn translate_pairs_characters() {
    for (s, from, to, want) in [
        ("café", "é", "e", "cafe"),
        ("abc", "b", "é", "aéc"),
        ("a©é", "é©", "ab", "aba"),
        ("aabb", "aab", "xyz", "yyzz"),
        ("éé", "éé", "xy", "yy"),
        ("a1é", "1éa", "é1", "aé1"),
        ("été", "é", "", "été"),
        ("été", "", "é", "été"),
        ("", "é", "e", ""),
        ("a👍b", "👍", "é", "aéb"),
        ("10", "01é", "ab", "ba"),
    ] {
        let call = format!("String.translate(\"{s}\", \"{from}\", \"{to}\")");
        agrees(&text(&call), &format!("{want}\n"));
    }
}

#[test]
fn a_power_of_zero_agrees_on_every_leg() {
    // PHP 8.6 deprecates a zero base with a negative exponent; the emitted code never runs that builtin.
    let main = "float z = 0.0; float n = -1.0; float m = -3.0; float neg = -0.0; \
                Output.printLine(\"{Math.pow(z, n)} {z ** n} {Math.pow(neg, m)} {Math.pow(neg, -2.0)}\");";
    agrees(&program(&["Core.Math"], "", main), "inf inf -inf inf\n");
}

#[test]
fn format_pads_an_infinity_and_a_nan() {
    let shown = |spec: &str, values: &str, want: &str| {
        let main = format!(
            "float z = 0.0; float i = Math.pow(z, -1.0); float n = i - i; Output.printLine(String.format(\"{spec}\", [{values}]));"
        );
        agrees(&program(&["Core.String", "Core.Math"], "", &main), want);
    };
    shown(
        "[%f] [%8.2f] [%-8.2f] [%+f] [%08.2f] [%.1f] [%-06f]",
        "i, i, i, i, i, 0.0 - i, i",
        "[inf] [     inf] [inf     ] [+inf] [00000inf] [-inf] [inf000]\n",
    );
    shown(
        "[%e] [%8.2E] [%+07e]",
        "i, 0.0 - i, 0.0 - i",
        "[inf] [    -inf] [-000inf]\n",
    );
    shown(
        "[%g] [%8.2G] [%2g]",
        "i, 0.0 - i, i",
        "[inf] [    -inf] [inf]\n",
    );
    shown(
        "[%f] [%8f] [%+e] [%g]",
        "n, n, n, n",
        "[NaN] [     NaN] [+NaN] [NaN]\n",
    );
}

/// A media type and the name of its parameter are read in any case, a boundary as it is written.
#[test]
fn a_form_is_read_whatever_the_case_of_its_media_type() {
    let main = r##"
        string nl = Bytes.toString(b"\x0d\x0a") ?? "";
        Request post = Request.fake("POST", "/u");
        Request a = post.withHeader("content-type", "Application/X-WWW-Form-URLEncoded").withBody(b"who=ada");
        Output.printLine(a.form.get("who") ?? "-");
        string part = "--zQ{nl}Content-Disposition: form-data; name=\"who\"{nl}{nl}eve{nl}--zQ--";
        Request b = post.withHeader("content-type", "Multipart/Form-Data; Boundary=zQ");
        Output.printLine(b.withBody(Bytes.fromString(part)).form.get("who") ?? "-");
    "##;
    let imports = ["Core.Bytes", "Core.Http.Request"];
    agrees(&program(&imports, "", main), "ada\neve\n");
}

//! Text of a source file in a message, with nothing in it a terminal obeys.

use std::borrow::Cow;

/// How a character a reader cannot see, or a terminal would obey, is shown: `\u{1B}`.
pub(super) fn shown(c: char) -> Option<String> {
    let hidden = !matches!(c, '\n' | '\t') && crate::format::printer::escape::is_invisible(c);
    hidden.then(|| format!("\\u{{{:X}}}", c as u32))
}

/// `text` from a source file as a message may quote it: no character of it moves the cursor, changes the
/// colour or turns the line around.
pub(crate) fn visible(text: &str) -> Cow<'_, str> {
    if !text.chars().any(|c| shown(c).is_some()) {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match shown(c) {
            Some(escape) => out.push_str(&escape),
            None => out.push(c),
        }
    }
    out.into()
}

/// `text` as part of one line of output, a line break in it shown too: a file name, a word of the command
/// line, a line of a log. Without it a name could write a line of its own.
pub(crate) fn one_line(text: impl std::fmt::Display) -> String {
    visible(&text.to_string()).replace('\n', "\\u{A}")
}

#[cfg(test)]
mod tests {
    use crate::diagnostic::{Diagnostic, Stage};

    #[test]
    fn a_quoted_line_shows_its_control_characters_and_keeps_the_caret_in_place() {
        let caret = |src: &str, col: u32| {
            let text = Diagnostic::new(Stage::Type, "no\u{1b}[31m", 2, col).render(src);
            let mut lines = text.lines();
            assert_eq!(
                lines.next(),
                Some(format!("type error at 2:{col}: no\\u{{1B}}[31m").as_str())
            );
            let (quoted, mark) = (lines.next().unwrap(), lines.next().unwrap());
            let at = mark.chars().count() - 1;
            (quoted.to_string(), quoted.chars().nth(at))
        };
        // The column counts bytes, as the tokenizer does.
        assert_eq!(caret("\n\tabX", 4), ("\tabX".into(), Some('X')));
        assert_eq!(caret("\nééX", 5), ("ééX".into(), Some('X')));
        assert_eq!(
            caret("\n\u{0}é\u{202e}X", 7),
            ("\\u{0}é\\u{202E}X".into(), Some('X'))
        );
        // What a program throws is its own text.
        let fault = Diagnostic::runtime("a\u{1b}[1mb").render("");
        assert!(fault.contains("a\u{1b}[1mb"), "{fault:?}");
    }

    #[test]
    fn a_list_is_shown_as_each_of_it_is() {
        let src = "one\ntwo\r\nthree";
        let found: Vec<Diagnostic> = [(1, 1), (2, 3), (3, 0), (0, 0), (9, 1)]
            .iter()
            .map(|(line, col)| Diagnostic::new(Stage::Lex, "m", *line, *col))
            .collect();
        let each: Vec<String> = found.iter().map(|d| d.render_as(src, "warning")).collect();
        assert_eq!(Diagnostic::render_all(&found, src, "warning"), each);
        assert!(each[1].contains("two\n  ^"), "{}", each[1]);
    }
}

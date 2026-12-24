use super::*;
use crate::pm::Manifest;

fn added(src: &str, name: &str, source: SourceSpec) -> String {
    let mut doc = Json::parse(src).unwrap();
    set_dependency(&mut doc, name, &source).unwrap();
    doc.to_pretty()
}

#[test]
fn an_edit_keeps_every_key_it_does_not_know() {
    let src = r#"{"$schema":"s","name":"Acme/App","serve":{"port":8080,"tls":null},"require":{"Acme/A":"^1.0"},"scripts":["x",1.50,true]}"#;
    let out = added(src, "Dev/Local", SourceSpec::Path("../l".into()));
    let want = r#"{
  "$schema": "s",
  "name": "Acme/App",
  "serve": {
    "port": 8080,
    "tls": null
  },
  "require": {
    "Acme/A": "^1.0",
    "Dev/Local": {
      "path": "../l"
    }
  },
  "scripts": [
    "x",
    1.50,
    true
  ]
}
"#;
    assert_eq!(out, want);
    let mut doc = Json::parse(&out).unwrap();
    assert!(remove_dependency(&mut doc, "Dev/Local").unwrap());
    assert_eq!(doc, Json::parse(src).unwrap(), "remove undoes add");
    assert!(!remove_dependency(&mut doc, "Dev/Local").unwrap());
}

#[test]
fn a_replaced_dependency_stays_where_it_stands_and_the_others_keep_their_text() {
    let src = r#"{"require":{"Zed/Z":"~1.0","Acme/A":{"path":"a","note":"kept"},"Zed/Z":"1.0.0"}}"#;
    let out = added(src, "Zed/Z", SourceSpec::Path("z".into()));
    assert_eq!(out.matches("Zed/Z").count(), 1, "{out}");
    assert!(out.contains(r#""note": "kept""#), "{out}");
    let m = Manifest::parse(&out).unwrap();
    assert_eq!(m.require[1].source, SourceSpec::Path("z".into()));
}

/// A reader takes the last of two equal keys: that `require` is the one an edit changes.
#[test]
fn an_edit_changes_the_require_that_is_read() {
    let src = r#"{"require":{"Old/One":"1.0.0"},"require":{"Acme/A":"^1.0"}}"#;
    let out = added(src, "Dev/Local", SourceSpec::Path("l".into()));
    let m = Manifest::parse(&out).unwrap();
    let names: Vec<&str> = m.require.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["Acme/A", "Dev/Local"]);
}

#[test]
fn a_new_dependency_goes_in_name_order_and_a_fresh_file_has_an_edition() {
    let mut doc = fresh();
    for name in ["Zed/Z", "Acme/A", "Mid/M"] {
        set_dependency(&mut doc, name, &SourceSpec::Path("p".into())).unwrap();
    }
    let m = Manifest::parse(&doc.to_pretty()).unwrap();
    let names: Vec<&str> = m.require.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["Acme/A", "Mid/M", "Zed/Z"]);
    assert_eq!(m.edition.as_deref(), Some(KNOWN_EDITIONS[0]));
}

#[test]
fn a_document_or_require_of_the_wrong_shape_is_an_error() {
    let dep = SourceSpec::Path("p".into());
    for src in ["[]", r#"{"require":[]}"#] {
        let mut doc = Json::parse(src).unwrap();
        assert!(set_dependency(&mut doc, "Acme/A", &dep).is_err(), "{src}");
    }
}

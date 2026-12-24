use super::*;

#[test]
fn file_natives_eval_and_emit() {
    let mut o = String::new();
    // A missing path reads as `null` (the `string?` absent case), never a fault.
    let missing = "/nonexistent/phorj/definitely/not/here.txt";
    assert!(matches!(
        file_read(&[Value::Str(missing.into())], &mut o),
        Ok(Value::Null)
    ));
    assert!(matches!(
        file_exists(&[Value::Str(missing.into())], &mut o),
        Ok(Value::Bool(false))
    ));
    // write → read round-trip through a temp file (write is unit-tested, not exampled).
    let tmp = std::env::temp_dir().join("phorj_native_file_test.txt");
    let p = tmp.to_string_lossy().to_string();
    let _ = std::fs::remove_file(&tmp);
    assert!(matches!(
        file_write(
            &[Value::Str(p.as_str().into()), Value::Str("hi\n".into())],
            &mut o
        ),
        Ok(Value::Unit)
    ));
    assert!(matches!(
        file_exists(&[Value::Str(p.as_str().into())], &mut o),
        Ok(Value::Bool(true))
    ));
    assert!(
        matches!(file_read(&[Value::Str(p.as_str().into())], &mut o), Ok(Value::Str(s)) if s == "hi\n")
    );
    let _ = std::fs::remove_file(&tmp);
    // `read` returns `string?`; PHP erasure distinguishes empty file from missing.
    assert_eq!(
        crate::native::registry()[index_of("Core.File", "read").unwrap()].ret,
        Ty::Optional(Box::new(Ty::String))
    );
    assert_eq!(
        (registry()[index_of("Core.File", "read").unwrap()].php)(&["$p".into()]),
"__phorj_fs_run(function($p){if(str_contains($p,\"\\0\")||$p===''||!file_exists($p=__phorj_path($p))||is_dir($p)){return null;}$c=@file_get_contents($p);return $c===false||!preg_match('//u',$c)?null:$c;}, $p)"
    );
    assert_eq!(
        index_of_by_leaf("File", "exists"),
        index_of("Core.File", "exists")
    );
}

use super::*;

#[test]
fn math_natives_eval_and_emit() {
    let mut out = String::new();
    // float ops
    assert!(matches!(math_sqrt(&[Value::Float(16.0)], &mut out), Ok(Value::Float(x)) if x == 4.0));
    assert!(
        matches!(math_pow(&[Value::Float(2.0), Value::Float(10.0)], &mut out), Ok(Value::Float(x)) if x == 1024.0)
    );
    assert!(matches!(math_floor(&[Value::Float(3.7)], &mut out), Ok(Value::Float(x)) if x == 3.0));
    assert!(matches!(math_ceil(&[Value::Float(3.2)], &mut out), Ok(Value::Float(x)) if x == 4.0));
    // int ops
    assert!(matches!(
        math_abs(&[Value::Int(-5)], &mut out),
        Ok(Value::Int(5))
    ));
    assert!(matches!(
        math_min(&[Value::Int(3), Value::Int(8)], &mut out),
        Ok(Value::Int(3))
    ));
    assert!(matches!(
        math_max(&[Value::Int(3), Value::Int(8)], &mut out),
        Ok(Value::Int(8))
    ));
    // EV-7: abs of i64::MIN faults, never panics
    assert!(math_abs(&[Value::Int(i64::MIN)], &mut out).is_err());
    // `ipow` is the integer-power native (the `**` twin); single-sourced with `value::int_pow`, so
    // a negative exponent faults rather than widening to a float.
    assert!(matches!(
        math_ipow(&[Value::Int(2), Value::Int(10)], &mut out),
        Ok(Value::Int(1024))
    ));
    assert!(math_ipow(&[Value::Int(2), Value::Int(-1)], &mut out).is_err());
    assert_eq!(
        (registry()[index_of("Core.Math", "integerPower").unwrap()].php)(&["5".into(), "2".into()]),
        "__phorj_checked_pow(5, 2)"
    );
    // resolvable by both index forms; PHP erasure to the float pow helper (FLOAT-POW-ZERO-NEGATIVE)
    let i = index_of("Core.Math", "pow").expect("pow registered");
    assert_eq!(index_of_by_leaf("Math", "pow"), Some(i));
    assert_eq!(
        (registry()[i].php)(&["2.0".into(), "10.0".into()]),
        "__phorj_float_pow(2.0, 10.0)"
    );
    assert_eq!(
        (registry()[index_of("Core.Math", "min").unwrap()].php)(&["$a".into(), "$b".into()]),
        "min($a, $b)"
    );
    // round → int, half-away-from-zero (matches PHP's default mode), then truncating cast.
    assert!(matches!(
        math_round(&[Value::Float(2.5)], &mut out),
        Ok(Value::Int(3))
    ));
    assert!(matches!(
        math_round(&[Value::Float(2.4)], &mut out),
        Ok(Value::Int(2))
    ));
    assert!(matches!(
        math_round(&[Value::Float(-2.5)], &mut out),
        Ok(Value::Int(-3))
    ));
    assert_eq!(
        (registry()[index_of("Core.Math", "round").unwrap()].php)(&["$x".into()]),
        "__phorj_round($x, 'Math.round')"
    );
}

#[test]
fn math_s3_predicates_special_and_intdiv() {
    let mut out = String::new();
    // predicates → bool (byte-identical even for non-representable floats)
    assert!(matches!(
        math_is_nan(&[Value::Float(f64::NAN)], &mut out),
        Ok(Value::Bool(true))
    ));
    assert!(matches!(
        math_is_nan(&[Value::Float(1.0)], &mut out),
        Ok(Value::Bool(false))
    ));
    assert!(matches!(
        math_is_finite(&[Value::Float(1.0)], &mut out),
        Ok(Value::Bool(true))
    ));
    assert!(matches!(
        math_is_finite(&[Value::Float(f64::INFINITY)], &mut out),
        Ok(Value::Bool(false))
    ));
    assert!(matches!(
        math_is_infinite(&[Value::Float(f64::INFINITY)], &mut out),
        Ok(Value::Bool(true))
    ));
    assert!(matches!(
        math_is_infinite(&[Value::Float(2.0)], &mut out),
        Ok(Value::Bool(false))
    ));
    // special-value constructors
    assert!(matches!(math_nan(&[], &mut out), Ok(Value::Float(x)) if x.is_nan()));
    assert!(
        matches!(math_infinity(&[], &mut out), Ok(Value::Float(x)) if x.is_infinite() && x > 0.0)
    );
    assert!(
        matches!(math_neg_infinity(&[], &mut out), Ok(Value::Float(x)) if x.is_infinite() && x < 0.0)
    );
    // round-trip: nan() through isNan, infinity() through isInfinite (the byte-identity-safe path)
    let nan = math_nan(&[], &mut out).unwrap();
    assert!(matches!(
        math_is_nan(&[nan], &mut out),
        Ok(Value::Bool(true))
    ));
    // intdiv: truncate toward zero + faults
    assert!(matches!(
        math_intdiv(&[Value::Int(7), Value::Int(2)], &mut out),
        Ok(Value::Int(3))
    ));
    assert!(matches!(
        math_intdiv(&[Value::Int(-7), Value::Int(2)], &mut out),
        Ok(Value::Int(-3))
    ));
    assert_eq!(
        math_intdiv(&[Value::Int(5), Value::Int(0)], &mut out).unwrap_err(),
        "division by zero"
    );
    assert_eq!(
        math_intdiv(&[Value::Int(i64::MIN), Value::Int(-1)], &mut out).unwrap_err(),
        "integer overflow"
    );
    // PHP erasure
    let php = |name: &str, args: &[&str]| {
        let i = index_of("Core.Math", name).unwrap();
        let a: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        (registry()[i].php)(&a)
    };
    assert_eq!(php("isNaN", &["$f"]), "is_nan($f)");
    assert_eq!(php("isFinite", &["$f"]), "is_finite($f)");
    assert_eq!(php("isInfinite", &["$f"]), "is_infinite($f)");
    assert_eq!(php("nan", &[]), "NAN");
    assert_eq!(php("infinity", &[]), "INF");
    assert_eq!(php("negativeInfinity", &[]), "-INF");
    assert_eq!(php("integerDivide", &["$a", "$b"]), "intdiv($a, $b)");
}

#[test]
fn math_s4_breadth_eval_and_emit() {
    let mut out = String::new();

    // sign — -1 / 0 / 1
    assert!(matches!(
        math_sign(&[Value::Int(-7)], &mut out),
        Ok(Value::Int(-1))
    ));
    assert!(matches!(
        math_sign(&[Value::Int(0)], &mut out),
        Ok(Value::Int(0))
    ));
    assert!(matches!(
        math_sign(&[Value::Int(42)], &mut out),
        Ok(Value::Int(1))
    ));

    // clamp = max(lo, min(v, hi)) when lo <= hi
    assert!(matches!(
        math_clamp(&[Value::Int(15), Value::Int(0), Value::Int(10)], &mut out),
        Ok(Value::Int(10))
    ));
    assert!(matches!(
        math_clamp(&[Value::Int(-3), Value::Int(0), Value::Int(10)], &mut out),
        Ok(Value::Int(0))
    ));
    // lo > hi is a caller bug → a clean fault (UA-1.7), not a silent pick.
    assert!(math_clamp(&[Value::Int(5), Value::Int(10), Value::Int(0)], &mut out).is_err());

    // gcd — Euclid over magnitudes; gcd(0,0)=0; i64::MIN magnitude overflow faults (EV-7)
    assert!(matches!(
        math_gcd(&[Value::Int(48), Value::Int(36)], &mut out),
        Ok(Value::Int(12))
    ));
    assert!(matches!(
        math_gcd(&[Value::Int(17), Value::Int(5)], &mut out),
        Ok(Value::Int(1))
    ));
    assert!(matches!(
        math_gcd(&[Value::Int(-12), Value::Int(8)], &mut out),
        Ok(Value::Int(4))
    ));
    assert!(matches!(
        math_gcd(&[Value::Int(0), Value::Int(0)], &mut out),
        Ok(Value::Int(0))
    ));
    assert!(math_gcd(&[Value::Int(i64::MIN), Value::Int(i64::MIN)], &mut out).is_err());

    // lcm — |a|/gcd*|b|; lcm(_,0)=0; sign-independent; i64-overflow faults (EV-7)
    assert!(matches!(
        math_lcm(&[Value::Int(4), Value::Int(6)], &mut out),
        Ok(Value::Int(12))
    ));
    assert!(matches!(
        math_lcm(&[Value::Int(21), Value::Int(6)], &mut out),
        Ok(Value::Int(42))
    ));
    assert!(matches!(
        math_lcm(&[Value::Int(-4), Value::Int(6)], &mut out),
        Ok(Value::Int(12))
    ));
    assert!(matches!(
        math_lcm(&[Value::Int(7), Value::Int(0)], &mut out),
        Ok(Value::Int(0))
    ));
    assert!(math_lcm(&[Value::Int(i64::MAX), Value::Int(2)], &mut out).is_err());

    // transcendentals at exact (IEEE-defined) points
    assert!(matches!(math_exp(&[Value::Float(0.0)], &mut out), Ok(Value::Float(x)) if x == 1.0));
    assert!(matches!(math_log(&[Value::Float(1.0)], &mut out), Ok(Value::Float(x)) if x == 0.0));
    assert!(matches!(math_log10(&[Value::Float(1.0)], &mut out), Ok(Value::Float(x)) if x == 0.0));
    assert!(matches!(math_cos(&[Value::Float(0.0)], &mut out), Ok(Value::Float(x)) if x == 1.0));
    assert!(matches!(math_sin(&[Value::Float(0.0)], &mut out), Ok(Value::Float(x)) if x == 0.0));
    assert!(matches!(math_tan(&[Value::Float(0.0)], &mut out), Ok(Value::Float(x)) if x == 0.0));
    assert!(matches!(math_pi(&[], &mut out), Ok(Value::Float(x)) if x == std::f64::consts::PI));
    assert!(matches!(math_e(&[], &mut out), Ok(Value::Float(x)) if x == std::f64::consts::E));

    // numberFormat — grouped string; -0 prints as 0; negative `decimals` clamps to 0
    let nf = |v: f64, d: i64| match math_number_format(
        &[Value::Float(v), Value::Int(d)],
        &mut String::new(),
    ) {
        Ok(Value::Str(s)) => s,
        other => panic!("numberFormat returned {other:?}"),
    };
    assert_eq!(nf(1234567.891, 2), "1,234,567.89");
    assert_eq!(nf(1234.5678, 2), "1,234.57");
    assert_eq!(nf(-1234.5, 1), "-1,234.5");
    assert_eq!(nf(0.0, 2), "0.00");
    assert_eq!(nf(-0.4, 0), "0"); // rounds to zero → no sign
    assert_eq!(nf(5.0, 0), "5");
    assert_eq!(nf(1234.0, 0), "1,234");
    assert_eq!(nf(12.5, -1), "13"); // negative decimals clamp to 0 (half-away)
                                    // Digit-string rounding (2026-06-27): the `.5`-boundary values the old float-scaling got wrong.
                                    // 0.285 / 2.675 are stored just below their literal, but rounding the shortest decimal string
                                    // gives the intended (and PHP-matching) result.
    assert_eq!(nf(0.285, 2), "0.29");
    assert_eq!(nf(2.675, 2), "2.68");
    assert_eq!(nf(999.99, 1), "1,000.0"); // carry ripples through every 9

    // PHP erasure
    let php = |name: &str, args: &[&str]| {
        let i = index_of("Core.Math", name).unwrap();
        let a: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        (registry()[i].php)(&a)
    };
    assert_eq!(php("sign", &["$x"]), "($x <=> 0)");
    assert_eq!(
        php("clamp", &["$v", "$lo", "$hi"]),
        "__phorj_clamp($v, $lo, $hi)"
    );
    assert_eq!(php("gcd", &["$a", "$b"]), "__phorj_gcd($a, $b)");
    assert_eq!(php("lcm", &["$a", "$b"]), "__phorj_lcm($a, $b)");
    assert_eq!(php("log", &["$x"]), "log($x)");
    assert_eq!(php("log10", &["$x"]), "log10($x)");
    assert_eq!(php("exp", &["$x"]), "exp($x)");
    assert_eq!(php("sin", &["$x"]), "sin($x)");
    assert_eq!(php("cos", &["$x"]), "cos($x)");
    assert_eq!(php("tan", &["$x"]), "tan($x)");
    assert_eq!(php("pi", &[]), "M_PI");
    assert_eq!(php("e", &[]), "M_E");
    assert_eq!(
        php("numberFormat", &["$v", "$d"]),
        "__phorj_number_format($v, $d)"
    );
}

#[test]
fn math_is_even_is_odd_incl_negatives() {
    let mut o = String::new();
    let even = |n: i64, o: &mut String| {
        matches!(
            math_is_even(&[Value::Int(n)], o).unwrap(),
            Value::Bool(true)
        )
    };
    let odd = |n: i64, o: &mut String| {
        matches!(math_is_odd(&[Value::Int(n)], o).unwrap(), Value::Bool(true))
    };
    assert!(even(4, &mut o) && even(0, &mut o) && even(-4, &mut o));
    assert!(!even(7, &mut o) && !even(-3, &mut o));
    assert!(odd(7, &mut o) && odd(-3, &mut o));
    assert!(!odd(4, &mut o) && !odd(0, &mut o));
}

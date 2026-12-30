//! The helpers of native code where the memory is nearly used up: one that copies or grows says -1, and
//! the VM names the fault; one that can share takes nothing.

use super::*;
use crate::value::alloc;
use std::rc::Rc;

/// A context that holds `list`, on a machine that has 100 KB left.
fn holding(list: &Rc<Vec<Value>>) -> (UbCtx, i64) {
    let mut ctx = UbCtx::new(&[]);
    let word = ctx.alloc(Value::List(Rc::clone(list)));
    alloc::on_machine(|| 100_000);
    (ctx, word)
}

#[test]
fn a_copy_with_one_element_more_is_refused() {
    for (repr, element) in [
        (3, Value::Str("text".into())),
        (4, Value::Int(7)),
        (5, Value::Bool(true)),
    ] {
        let large = Rc::new(vec![element.clone(); 100_000]);
        let (mut ctx, word) = holding(&large);
        assert_eq!(
            rt_u_list_append_dyn(&mut ctx, word, 1, 0, repr),
            -1,
            "form {repr}"
        );
        let (mut ctx, word) = holding(&Rc::new(vec![element; 100]));
        assert_ne!(
            rt_u_list_append_dyn(&mut ctx, word, 1, 0, repr),
            -1,
            "form {repr}: a short list has room"
        );
    }
}

#[test]
fn a_list_given_back_to_the_vm_is_shared() {
    let large = Rc::new(vec![Value::Int(7); 100_000]);
    let (ctx, word) = holding(&large);
    for repr in 3..=5 {
        let Some(Value::List(given)) = ctx.materialize(word, repr) else {
            panic!("form {repr}: a list");
        };
        assert!(Rc::ptr_eq(&given, &large), "form {repr}");
    }
}

/// The table of values doubles, and nothing a value pays for itself covers that step.
#[test]
fn a_value_without_a_place_is_refused() {
    let mut ctx = UbCtx::new(&[]);
    alloc::on_machine(|| 100_000);
    let kept: Vec<i64> = (0..100_000)
        .map(|i| ctx.keep(Value::Int(i)))
        .take_while(|word| *word >= 0)
        .collect();
    assert!((1_000..5_000).contains(&kept.len()), "{}", kept.len());
    assert_eq!(ctx.keep(Value::Unit), -1);
    ctx.release(kept[5]);
    assert_eq!(ctx.keep(Value::Unit), kept[5], "a place given back is free");
}

/// With every record in use a text is appended to where it is: a copy at each append made a loop of 600,000
/// take 72 s instead of 1.3 s.
#[test]
fn an_append_without_a_record_copies_nothing() {
    let mut ctx = UbCtx::new(&[]);
    let new = |ctx: &mut UbCtx, s: &str| ctx.alloc(Value::Str(crate::phstr::PhStr::new(s)));
    let piece = new(&mut ctx, "a piece of more than 22 letters");
    while rt_u_acc_open(&mut ctx, piece, 1).word & UB_TAG_ACC != 0 {}
    let long = new(&mut ctx, &"x".repeat(1 << 20));
    assert_eq!(rt_u_acc_append(&mut ctx, long, piece, 1), long, "it grows");
    alloc::on_machine(|| 100_000);
    for _ in 0..100 {
        assert_eq!(rt_u_acc_append(&mut ctx, long, piece, 1), long);
    }
}

/// A record that found no memory for the text is free again.
#[test]
fn a_text_too_long_for_a_record_is_refused() {
    let mut ctx = UbCtx::new(&[]);
    let new = |ctx: &mut UbCtx, s: &str| ctx.alloc(Value::Str(crate::phstr::PhStr::new(s)));
    let long = new(&mut ctx, &"x".repeat(1 << 20));
    let short = new(&mut ctx, "a piece of more than 22 letters");
    alloc::on_machine(|| 100_000);
    for _ in 0..100 {
        assert_eq!(rt_u_acc_append(&mut ctx, long, short, 0), -1);
    }
    assert_ne!(rt_u_acc_append(&mut ctx, short, short, 0) & UB_TAG_ACC, 0);
}

/// Each form of a list is copied only where there is room for the copy.
#[test]
fn the_values_of_a_list_are_refused() {
    let (ctx, word) = holding(&Rc::new(vec![Value::Int(7); 100_000]));
    assert!(ctx.list_values(word, false).is_none());
    assert!(ctx.dyn_list_values(word).is_none());
    let (ctx, word) = holding(&Rc::new(vec![Value::Int(7); 100]));
    assert_eq!(ctx.list_values(word, false).map(|v| v.len()), Some(100));
    assert_eq!(ctx.dyn_list_values(word).map(|v| v.len()), Some(100));
}

/// Between two runs a context holds no value of the first one and no large buffer.
#[test]
fn a_context_that_waits_holds_little() {
    let mut ctx = UbCtx::new(&[]);
    let text = Rc::new(vec![Value::Int(1)]);
    ctx.alloc(Value::List(Rc::clone(&text)));
    let new = |ctx: &mut UbCtx, s: &str| ctx.alloc(Value::Str(crate::phstr::PhStr::new(s)));
    let (long, short) = (
        new(&mut ctx, &"x".repeat(5 << 20)),
        new(&mut ctx, &"y".repeat(100)),
    );
    for word in [long, short] {
        assert_ne!(rt_u_acc_open(&mut ctx, word, 1).word & UB_TAG_ACC, 0);
    }
    ctx.let_go();
    assert_eq!(Rc::strong_count(&text), 1);
    let mut kept: Vec<usize> = ctx.buffers();
    kept.sort_unstable();
    assert!(
        kept.pop().is_some_and(|n| (100..2_000).contains(&n)),
        "{kept:?}"
    );
    assert!(kept.iter().all(|n| *n == 0), "{kept:?}");
    // Nor many places for values: a program that built a long list once does not keep them.
    ctx.reset_for_run();
    for i in 0..100_000 {
        assert!(ctx.alloc(Value::Int(i)) >= 0);
    }
    assert!(ctx.places() >= 100_000);
    ctx.let_go();
    assert!((1_000..20_000).contains(&ctx.places()), "{}", ctx.places());
    // Several that are each small enough do not stay together.
    ctx.reset_for_run();
    for _ in 0..8 {
        let word = new(&mut ctx, &"z".repeat(1 << 20));
        assert_ne!(rt_u_acc_open(&mut ctx, word, 1).word & UB_TAG_ACC, 0);
    }
    ctx.let_go();
    let kept: usize = ctx.buffers().iter().sum();
    assert!((1 << 20..5 << 20).contains(&kept), "{kept}");
    ctx.reset_for_run();
    let long = new(&mut ctx, &"x".repeat(1 << 20));
    let opened = rt_u_acc_open(&mut ctx, long, 1);
    assert_eq!((opened.word & UB_TAG_ACC != 0, opened.len), (true, 1 << 20));
}

//! A string as the key of a constant map: the slow path of `emit_unboxed/const_read.rs`.

use super::*;

/// The [`text_word`] of the constant string `key` is equal to, 0 when it is equal to none. `free` consumes
/// `key`. SAFETY: `ctx` is the live context of the run, which only this call uses while it runs (the
/// contract of every `rt_u_*` helper). The text of a slot is at most [`crate::phstr::INLINE_CAP`] bytes, so one lookup decides.
pub(in crate::jit) extern "C" fn rt_u_text_word(ctx: *mut UbCtx, key: i64, free: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let word = ctx.str_bytes(key).map_or(0, |text| {
        if text.len() > crate::phstr::INLINE_CAP {
            ctx.long_consts.get(text).copied().unwrap_or(0)
        } else {
            ctx.canon1_of(text) as i64
        }
    });
    if free != 0 {
        ctx.release(key);
    }
    word
}

//! The lookups of a `Map<string, int>` that the inline probes hand over, for every form a map has.

use super::*;

/// The handle is no map, or the key no string: the VM decides.
pub(super) struct NoMap;

impl UbCtx {
    fn slot_word(&self, at: usize) -> u64 {
        let mut word = [0u8; 8];
        word.copy_from_slice(&self.buf_storage[at..at + 8]);
        u64::from_le_bytes(word)
    }

    /// The value of the key `key` names in `map`.
    fn map_lookup(&self, map: i64, key: i64) -> Result<Option<i64>, NoMap> {
        let bytes = self.str_bytes(key).ok_or(NoMap)?;
        let at = (map & UB_IDX_MASK) as usize;
        let table: &[u8] = if map & UB_TAG_AMB != 0 {
            let buf = self.acc_bufs.get(at).ok_or(NoMap)?;
            let mut log = [0u8; 8];
            log.copy_from_slice(&buf[..8]);
            &buf[16..16 + (16 << u64::from_le_bytes(log))]
        } else if map & UB_TAG_FLAT_MAP == UB_TAG_FLAT_MAP {
            let pairs = ((map >> UB_MAP_CNT_SHIFT) & 0xFFF) as usize;
            let from = (at + 2 * pairs) * UB_SLOT_SIZE;
            &self.buf_storage[from..from + (16 << ((map >> UB_MAP_LOG_SHIFT) & 0x1F))]
        } else {
            let Some(Value::Map(m)) = self.handles.get(map as usize) else {
                return Err(NoMap);
            };
            let key = self.string_value(key).ok_or(NoMap)?;
            return match m.get(&crate::value::HKey::Str(key)) {
                Some(Value::Int(v)) => Ok(Some(*v)),
                Some(_) => Err(NoMap),
                None => Ok(None),
            };
        };
        // Every key of a table is registered, so one that is not is in none. A long one never is: it is not
        // even hashed.
        if bytes.len() > crate::phstr::INLINE_CAP {
            return Ok(None);
        }
        let Some(&slot) = self.interned.get(bytes) else {
            return Ok(None);
        };
        let hash = self.slot_word(slot as usize * UB_SLOT_SIZE + UB_SLOT_HASH_OFF);
        let mask = table.len() / 16 - 1;
        let word = |at: usize| {
            let mut word = [0u8; 8];
            word.copy_from_slice(&table[at..at + 8]);
            u64::from_le_bytes(word)
        };
        // At most half the buckets are taken, so the walk ends.
        let mut bucket = hash as usize & mask;
        loop {
            match word(bucket * 16) {
                0 => return Ok(None),
                canon if canon == u64::from(slot) + 1 => {
                    return Ok(Some(word(bucket * 16 + 8) as i64))
                }
                _ => bucket = (bucket + 1) & mask,
            }
        }
    }

    /// Frees what a finished lookup consumed: bit 0 the key, bit 1 the map.
    fn map_lookup_done(&mut self, map: i64, key: i64, free_mask: i64) {
        if free_mask & 1 != 0 {
            self.release(key);
        }
        if free_mask & 2 != 0 {
            self.release(map);
        }
    }
}

/// `#[repr(C)]` two-`i64` return, matching a Cranelift `returns = [i64, i64]` import signature exactly as
/// the compiled functions' own two-i64 return does (rax:rdx on SysV x86-64, x0:x1 on AArch64). `code` 0 =
/// ok; 5 = the call is redone on the VM.
#[repr(C)]
pub(in crate::jit) struct UbMapGetRet {
    pub(super) value: i64,
    pub(super) code: i64,
}

/// `m[k]`: a key that is not there is code 5, and the VM renders the fault.
pub(in crate::jit) extern "C" fn rt_u_map_get(
    ctx: *mut UbCtx,
    map: i64,
    key: i64,
    free_mask: i64,
) -> UbMapGetRet {
    let ctx = unsafe { &mut *ctx };
    let Ok(Some(value)) = ctx.map_lookup(map, key) else {
        return UbMapGetRet { value: 0, code: 5 };
    };
    ctx.map_lookup_done(map, key, free_mask);
    UbMapGetRet { value, code: 0 }
}

/// `Map.has(m, k)`: `value` 1 or 0.
pub(in crate::jit) extern "C" fn rt_u_map_has(
    ctx: *mut UbCtx,
    map: i64,
    key: i64,
    free_mask: i64,
) -> UbMapGetRet {
    let ctx = unsafe { &mut *ctx };
    let Ok(found) = ctx.map_lookup(map, key) else {
        return UbMapGetRet { value: 0, code: 5 };
    };
    ctx.map_lookup_done(map, key, free_mask);
    UbMapGetRet {
        value: i64::from(found.is_some()),
        code: 0,
    }
}

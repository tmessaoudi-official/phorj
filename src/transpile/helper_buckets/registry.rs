//! The registry of the emitted PHP helpers (see the parent module).

/// Every `__phorj_*` helper, with its DEC-377 bucket. Sorted; asserted complete by the test below.
///
/// `1` = semantic necessity · `2` = no single-expression equivalent · `3` = convenience/DRY (must be
/// inlined — **currently empty, and a new entry here should be inlined rather than recorded**).
/// Compiled for tests only: the registry is DOCUMENTATION plus the ratchet's expected set — no production code
/// reads it, and gating it keeps `-D warnings` honest rather than reaching for `#[allow(dead_code)]`.
/// The audit prose itself is in the parent module's `//!` header, so it is present in every build.
pub(super) const HELPER_BUCKETS: &[(&str, u8)] = &[
    ("__phorj_add", 1),
    ("__phorj_all", 2),
    ("__phorj_any", 2),
    ("__phorj_capture", 1),
    ("__phorj_char_span", 2),
    ("__phorj_checked_add", 1),
    // DEC-494 — charset transcoding. Bucket 2: PHP's only native answer is `mb_convert_encoding` /
    // `iconv`, both ini extensions the transpile rules forbid and both absent under the oracle's
    // `php -n`, so there is no native call to make — the codec is a loop over code points, which is
    // not an expression. The tables are formatted from `ext::encoding::charset`'s consts at emit
    // time, so this is one implementation rendered twice, not two implementations.
    ("__phorj_cs_decode", 2),
    ("__phorj_cs_encode", 2),
    ("__phorj_cs_name", 2),
    ("__phorj_checked_int", 1),
    ("__phorj_checked_mul", 1),
    ("__phorj_checked_neg", 1),
    ("__phorj_checked_pow", 1),
    ("__phorj_checked_rem", 1),
    ("__phorj_checked_sub", 1),
    ("__phorj_clamp", 2),
    ("__phorj_class_name", 1),
    ("__phorj_db_begin", 2),
    ("__phorj_db_classify", 2),
    ("__phorj_db_commit", 2),
    ("__phorj_db_depths", 2),
    ("__phorj_db_msg_is_unique", 2),
    ("__phorj_db_rollback", 2),
    ("__phorj_db_rollback_all", 2),
    ("__phorj_db_set_depth", 2),
    ("__phorj_db_try", 2),
    ("__phorj_db_try_unit", 2),
    ("__phorj_db_tx_depth", 2),
    ("__phorj_db_unwind_to", 2),
    ("__phorj_debug_bind", 1),
    ("__phorj_debug_enums", 1),
    ("__phorj_debug_fields", 1),
    ("__phorj_debug_held", 1),
    ("__phorj_debug_key", 1),
    ("__phorj_debug_quote", 1),
    ("__phorj_debug_render", 1),
    ("__phorj_debug_shape", 1),
    ("__phorj_debug_text", 1),
    ("__phorj_debug_wrap", 1),
    ("__phorj_dec_add", 1),
    ("__phorj_dec_check", 1),
    // DEC-631 — decimal comparison. Bucket 1: PHP compares two numeric strings as floats.
    ("__phorj_dec_cmp", 1),
    ("__phorj_dec_div", 1),
    ("__phorj_dec_div_exact", 1),
    ("__phorj_dec_fmt", 1),
    ("__phorj_dec_mul", 1),
    ("__phorj_dec_of", 1),
    ("__phorj_dec_rem", 1),
    ("__phorj_dec_round", 1),
    ("__phorj_dec_scale", 1),
    ("__phorj_dec_sub", 1),
    ("__phorj_dec_to_int", 1),
    ("__phorj_dec_to_int_exact", 1),
    ("__phorj_dec_unscaled", 1),
    ("__phorj_div", 1),
    ("__phorj_drop_while", 2),
    // DEC-557 — PHP's `==` is LOOSE (`"10" == "10.0"` is true) while phorj compares strings exactly, and
    // `===` on an array is key-ORDER-sensitive while phorj map equality is not; no single PHP operator is
    // both, so the structural compare is a helper. Bucket 1: PHP cannot do natively what phorj does.
    ("__phorj_eq", 1),
    ("__phorj_hash_hkdf", 1),
    ("__phorj_hash_pbkdf2", 1),
    ("__phorj_eq_bind", 1),
    ("__phorj_eq_fields", 1),
    ("__phorj_eq_held", 1),
    ("__phorj_eq_places", 1),
    ("__phorj_eq_text", 1),
    // The fields a Phorj class declares: PHP's array cast of an error object also yields the base
    // exception's own private state (trace with call arguments, file, line). Bucket 1.
    ("__phorj_error_with", 1),
    ("__phorj_own_fields", 1),
    // DEC-850 — the exit code a shutdown handler's fault must not overwrite. Bucket 1 (semantic
    // necessity): PHP gives a shutdown callback no way to read the code passed to `exit`.
    ("__phorj_exit_code", 1),
    ("__phorj_find", 2),
    ("__phorj_float", 1),
    ("__phorj_float_pow", 1),
    // DEC-468 — accent folding. Bucket 2: `strtr` alone would do it, but the map is a 190-entry
    // literal generated from `crate::fold_accents::FOLD`, so the alternative is emitting 4 kB of
    // array literal at every call site. PHP's nearest native, `iconv(…,'ASCII//TRANSLIT',…)`, is an
    // ini extension AND locale-dependent, so it is neither tier-1 nor byte-identical.
    ("__phorj_fold_accents", 2),
    ("__phorj_float_to_int", 1),
    ("__phorj_float_to_int_exact", 1),
    ("__phorj_format", 2),
    ("__phorj_fs_copy", 2),
    // R3b (DEC-720): a durable copy keeping the source's mode (temp, fsync, rename, folder fsync)
    ("__phorj_fs_copy_durable", 2),
    ("__phorj_fs_create_dir", 2),
    ("__phorj_fs_create_dir_mode", 2),
    ("__phorj_fs_delete", 2),
    ("__phorj_fs_err", 2),
    // DEC-842: what a failure is, in the system's words and in Phorj's (`fs_error_php.rs`). Bucket 2: a
    // table, and the two halves of one text.
    ("__phorj_fs_keep", 2),
    ("__phorj_fs_kind", 2),
    ("__phorj_fs_words", 2),
    // A path holding a NUL byte answers as the native legs do instead of PHP's ValueError
    // (FS-NUL-PATH-PHP-FATAL). Bucket 2: a loop over the paths with an early return.
    ("__phorj_fs_nul", 2),
    ("__phorj_fs_list_dir", 2),
    ("__phorj_fs_mkdir", 2),
    ("__phorj_fs_loops", 2),
    // PHP gives no error code: the reason is read from the system's words, and asked for where PHP would
    // not ask the system. Bucket 2: a table, and early returns.
    ("__phorj_fs_why", 2),
    ("__phorj_fs_gone", 2),
    ("__phorj_fs_blocked", 2),
    ("__phorj_fs_dotted", 2),
    ("__phorj_fs_fixed", 2),
    ("__phorj_fs_named", 2),
    ("__phorj_fs_pump", 2),
    ("__phorj_fs_to_folder", 2),
    ("__phorj_fs_refused", 2),
    ("__phorj_fs_rmdir", 2),
    ("__phorj_fs_open", 2),
    ("__phorj_fs_names", 2),
    ("__phorj_fs_run", 2),
    ("__phorj_path", 1),
    ("__phorj_fs_undot", 2),
    ("__phorj_fs_whole", 2),
    ("__phorj_fs_move", 2),
    ("__phorj_fs_put", 2),
    ("__phorj_fs_read_bytes", 2),
    // DEC-347 streaming lines. Bucket 2: PHP HAS every piece (`fopen`/`fseek`/`fread`/`fgets`), but the
    // helper is a LOOP plus a mid-line extension plus a UTF-8 gate plus the typed-error mapping — none
    // of which is an expression, and `fgets` alone would not give the offset-advance contract the
    // prelude depends on (terminators kept, chunk never ending mid-line).
    ("__phorj_fs_for_each_line", 2),
    ("__phorj_fs_read_lines_chunk", 2),
    // DEC-347's chunk splitter. Bucket 2: `explode` gives the pieces, but dropping the trailing empty
    // element and stripping a `\r` per line is a statement sequence, not an expression. It lives in a
    // helper for a PERFORMANCE reason too — doing it in the prelude was O(n²) via `List.append`'s
    // copy-per-call (58x slower than `fgets`), so both legs push it down to one pass.
    ("__phorj_fs_split_lines", 2),
    ("__phorj_fs_read_text", 2),
    ("__phorj_fs_real_path", 2),
    // DEC-348 advisory locking (6). Bucket 2 throughout: PHP HAS `flock`, but a scoped lock needs the
    // open handle to OUTLIVE the acquiring expression — the OS lock dies with the descriptor — so the
    // hold cannot be one expression. `__phorj_fs_locks` is the by-reference handle table that keeps it
    // alive, `_store` mints the ticket, `_open` centralises the typed-error pre-checks (PHP exposes no
    // ErrorKind), and `_acquire`/`_try_acquire`/`_release` are the three call-site entry points. Ticket
    // semantics are pinned to `src/native/fs_lock.rs`: 1-based, with 0 meaning not-acquired.
    ("__phorj_fs_lock_acquire", 2),
    ("__phorj_fs_lock_open", 2),
    ("__phorj_fs_lock_release", 2),
    ("__phorj_fs_lock_store", 2),
    ("__phorj_fs_lock_try_acquire", 2),
    ("__phorj_fs_locks", 2),
    // R3 durable writes (DEC-652, DEC-711..718; `fs_durable_php.rs`). Bucket 2 throughout: PHP has
    // every piece (`fopen('x')`, `fsync`, `rename`, `lstat`, `flock`) but each verb is a SEQUENCE with
    // cleanup on failure (temp file, rename, folder fsync, cut-back) and pre-checks that rebuild the
    // error kind PHP does not expose; none is one expression. `process_locks` returns BY REFERENCE to
    // hold the per-process lock table (the `fs_locks` reason).
    ("__phorj_fs_append_durable", 2),
    ("__phorj_fs_bad_mode", 2),
    ("__phorj_fs_create_new_as", 2),
    ("__phorj_fs_link_info", 2),
    ("__phorj_fs_lock_for_process", 2),
    ("__phorj_fs_lock_holds", 2),
    ("__phorj_fs_process_locks", 2),
    ("__phorj_fs_sync_dir", 2),
    // the temp behind the durable writes, private and given its mode before any byte (WRITEATOMIC-TEMP-READABLE)
    ("__phorj_fs_temp_open", 2),
    ("__phorj_fs_temp_write", 2),
    ("__phorj_fs_write_all", 2),
    ("__phorj_fs_write_atomic", 2),
    ("__phorj_fs_remove_dir", 2),
    ("__phorj_fs_remove_dir_all", 2),
    ("__phorj_fs_rmrf", 2),
    ("__phorj_fs_set_mode", 2),
    ("__phorj_fs_size", 2),
    ("__phorj_fs_walk", 2),
    ("__phorj_fs_walk_into", 2),
    ("__phorj_gcd", 2),
    ("__phorj_group_by", 2),
    ("__phorj_http_boundary_of", 2),
    ("__phorj_http_cookie_pairs", 2),
    ("__phorj_http_decode_path", 2),
    ("__phorj_http_header_pairs", 2),
    ("__phorj_http_json_parse", 2),
    ("__phorj_http_multipart_fields", 2),
    ("__phorj_http_parse_multipart", 2),
    ("__phorj_http_parse_query", 2),
    ("__phorj_http_parse_request", 2),
    ("__phorj_http_pct_decode", 2),
    ("__phorj_http_read_spill", 2),
    ("__phorj_http_stash_body", 2),
    ("__phorj_http_trim", 2),
    ("__phorj_index", 1),
    ("__phorj_index_of", 1),
    ("__phorj_is_dec", 1),
    ("__phorj_ini_parse", 2),
    ("__phorj_init_statics", 2),
    ("__phorj_inits", 2),
    ("__phorj_json_build", 1),
    ("__phorj_json_decode", 1),
    ("__phorj_json_encode", 1),
    ("__phorj_json_encode_pretty", 1),
    ("__phorj_json_encode_with", 1),
    ("__phorj_json_failure", 1),
    ("__phorj_json_fault", 1),
    ("__phorj_json_parse", 1),
    ("__phorj_json_parse_lines", 1),
    ("__phorj_json_pretty", 1),
    ("__phorj_json_prefix_keys", 1),
    ("__phorj_json_stringify_lines", 1),
    ("__phorj_key", 1),
    ("__phorj_keys", 1),
    ("__phorj_kind", 1),
    ("__phorj_last_index_of", 2),
    ("__phorj_lcm", 2),
    ("__phorj_list_difference", 2),
    ("__phorj_list_intersection", 2),
    ("__phorj_list_set", 1),
    ("__phorj_log_configure", 2),
    ("__phorj_log_emit", 2),
    ("__phorj_log_fmt", 2),
    ("__phorj_log_json_escape", 2),
    ("__phorj_log_ord", 2),
    ("__phorj_log_rotate", 2),
    ("__phorj_log_write", 2),
    ("__phorj_map_remove", 2),
    ("__phorj_map_set", 2),
    ("__phorj_max", 2),
    ("__phorj_max_by", 2),
    ("__phorj_min", 2),
    ("__phorj_min_by", 2),
    ("__phorj_none", 1),
    // DEC-850 — `Runtime.onShutdown`. Bucket 1 (semantic necessity): a bare
    // `register_shutdown_function` stops at the first callback that throws and exits 255.
    ("__phorj_on_shutdown", 1),
    ("__phorj_now_freeze", 2),
    ("__phorj_now_frozen", 2),
    ("__phorj_now_millis", 2),
    ("__phorj_now_unfreeze", 2),
    ("__phorj_number_format", 2),
    ("__phorj_option_and_then", 1),
    ("__phorj_option_filter", 1),
    ("__phorj_option_get_or_else", 1),
    ("__phorj_option_map", 1),
    ("__phorj_option_of_nullable", 1),
    ("__phorj_option_to_nullable", 1),
    ("__phorj_order", 1),
    ("__phorj_ordered", 1),
    ("__phorj_parse_float", 1),
    ("__phorj_parse_int", 1),
    // DEC-743 — `Path.normalize`. Bucket 2 (no single-expression equivalent): PHP has no textual
    // `normpath`, and the fold is a loop over the components.
    ("__phorj_path_normalize", 2),
    // PROCESS-ENV-PHP: a loop over the environment. DEC-758: the plain `run` reads its argument twice.
    ("__phorj_proc_env", 2),
    ("__phorj_proc_result", 2),
    // DEC-472 — `Process.run`. Bucket 1 (semantic necessity): PHP's `exec`/`shell_exec`/`system`
    // all take a SHELL STRING, exactly the form the ruling refuses. Only `proc_open`'s ARRAY form
    // passes argv without a shell, and the timeout needs a poll loop that drains both pipes.
    ("__phorj_proc_run", 1),
    // A captured byte string as text: PHP has no lossy UTF-8 decode without `mbstring`.
    // DEC-658 — `Process.which`. Bucket 2 (no single-expression equivalent): PHP has no PATH
    // lookup builtin, and the walk is a loop over the entries with an early return.
    ("__phorj_proc_which", 2),
    ("__phorj_range", 2),
    ("__phorj_reflect_of", 1),
    ("__phorj_regex_check", 2),
    ("__phorj_regex_compile", 2),
    ("__phorj_regex_delim", 2),
    ("__phorj_regex_expand", 2),
    ("__phorj_regex_find", 2),
    ("__phorj_regex_find_all", 2),
    ("__phorj_regex_find_all_groups", 2),
    ("__phorj_regex_find_groups", 2),
    ("__phorj_regex_linear_unsupported", 2),
    ("__phorj_regex_matches", 2),
    ("__phorj_regex_pcre_divergent", 2),
    ("__phorj_regex_quote_meta", 2),
    ("__phorj_regex_repeat_divergent", 2),
    ("__phorj_base64_decode", 1),
    ("__phorj_levenshtein", 1),
    ("__phorj_similar_text", 1),
    ("__phorj_split_once", 1),
    ("__phorj_translate", 1),
    ("__phorj_empty", 1),
    ("__phorj_gives_empty", 1),
    ("__phorj_regex_replace", 2),
    ("__phorj_regex_replace_callback", 2),
    // DEC-554 — `Regex.first` / `Regex.all` and the `RegexMatch` they build. Bucket 2: the match
    // array is a temporary (`preg_match(…, $m, PREG_OFFSET_CAPTURE | PREG_UNMATCHED_AS_NULL)`), and
    // splitting its entries into texts, byte offsets and non-null named groups is a loop.
    ("__phorj_regex_first", 2),
    ("__phorj_regex_all", 2),
    ("__phorj_regex_match_value", 2),
    ("__phorj_regex_split", 2),
    ("__phorj_regex_validated", 2),
    ("__phorj_rem", 1),
    ("__phorj_result_and_then", 1),
    ("__phorj_result_get_or_else", 1),
    ("__phorj_result_map", 1),
    ("__phorj_result_map_err", 1),
    ("__phorj_result_or_else", 1),
    ("__phorj_result_to_option", 1),
    ("__phorj_rng_int_between", 2),
    ("__phorj_rng_next", 2),
    ("__phorj_rng_next_float", 2),
    ("__phorj_rng_seed", 2),
    ("__phorj_rng_state", 2),
    ("__phorj_rng_step", 2),
    ("__phorj_round", 1),
    ("__phorj_round_div", 1),
    ("__phorj_round_mode", 1),
    // LIST-CONTAINS-INSTANCES — the list value searches. Bucket 1 (semantic necessity): PHP's strict
    // `in_array`/`array_search` compares two instances by IDENTITY, where phorj compares field by field.
    ("__phorj_search", 1),
    // DEC-487 — `Time.sleep`. Bucket 1 (semantic necessity): the naive `usleep($ms*1000)` would be
    // WRONG under `Time.freeze`, where the native is a no-op, so a frozen example would sleep for
    // real on this leg only and stop being byte-identical.
    ("__phorj_set_in", 1),
    ("__phorj_sleep", 1),
    ("__phorj_sort", 2),
    ("__phorj_sort_by", 2),
    ("__phorj_sort_with", 2),
    ("__phorj_str", 1),
    ("__phorj_str_chunk", 1),
    ("__phorj_substring", 1),
    ("__phorj_take_while", 2),
    ("__phorj_text_index_of", 1),
    ("__phorj_text_pad", 1),
    ("__phorj_text_reverse", 1),
    ("__phorj_text_trim", 1),
    ("__phorj_text_trim_end", 1),
    ("__phorj_text_trim_start", 1),
    ("__phorj_trunc", 1),
    ("__phorj_tz_default", 2),
    ("__phorj_tz_file", 2),
    ("__phorj_tz_frozen", 2),
    ("__phorj_tz_source", 2),
    ("__phorj_uri_text", 2),
    ("__phorj_utf8_scrub", 2),
    ("__phorj_verify_password", 1),
    // FN-STR — `String.wordWrap`. Bucket 1 (semantic necessity): PHP's own `wordwrap` is
    // byte-oriented and splits multi-byte characters into invalid UTF-8, so the naive native call
    // would be WRONG for a phorj `string`, not merely differently shaped.
    ("__phorj_wordwrap", 1),
    ("__phorj_unique", 2),
    ("__phorj_uri", 2),
    ("__phorj_uri_parse", 2),
    ("__phorj_uri_resolve", 2),
    ("__phorj_uri_with", 2),
];

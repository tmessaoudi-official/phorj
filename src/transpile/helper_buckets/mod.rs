//! **THE `__phorj_*` helper classification registry** (DEC-377 — Wave 2.2).
//!
//! The developer's rule: *a `__phorj_*` helper may exist ONLY when PHP cannot do natively what phorj
//! does.* DEC-377 sharpened it into three buckets, and the audit it demanded was OWED for four days —
//! *"nobody currently knows which bucket each is in, which is the same unverified-claims pattern this
//! whole agenda has been fixing."* This file is that audit, plus the ratchet that stops it decaying
//! again (DEC-356's inventory decayed 17→26 while it sat unbuilt; this one cannot).
//!
//! **The buckets.**
//! 1. **Semantic necessity** — PHP genuinely differs, so the naive native call would be WRONG.
//! 2. **No single-expression equivalent** — PHP has the pieces but not in one expression (a `try`/`catch`
//!    or a temporary is needed). DEC-377 requires the reason STATED per helper; families are annotated
//!    below.
//! 3. **Convenience/DRY only** — must be INLINED.
//!
//! ## The headline finding: bucket 3 is EMPTY
//!
//! DEC-412's heuristic first pass listed **17 bucket-3 candidates** to inline. Reading all 17 refutes
//! every one, and the two findings attached to that list are both wrong:
//!
//! - **`uri_parse` / `uri_resolve` / `uri_with` are NOT "pure waste".** The register suspected they
//!   reimplement PHP 8.5's URI extension. They *use* it — `new \Uri\Rfc3986\Uri($raw)`. What they add
//!   is the exception→sentinel bridge phorj's `Result` surface needs, and that needs `try`/`catch`, which
//!   **is not an expression in PHP** [Verified under php-8.5.8: `$x = try {…} catch {…};` is a parse
//!   error, and `@` does not suppress an exception]. Bucket 2, justified.
//! - **The `text_*` group is NOT "ASCII-oriented and inlinable".** It is the opposite: these exist
//!   *because* PHP's native calls are byte-oriented and therefore wrong. [Verified under php-8.5.8:
//!   `trim()` leaves U+00A0/U+2009 untouched where the helper's `/u` class strips them; `strrev("héllo")`
//!   produces mojibake where the codepoint-wise form does not.] Bucket 1.
//! - **`__phorj_trim` does not exist.** Zero `function __phorj_trim(` definitions — the list of 17
//!   contains a phantom, an artifact of prefix-matching `__phorj_trim_start`.
//!
//! So DEC-377's "must be INLINED" action applies to **nothing**. The deliverable is the classification
//! and the ratchet, not a code change.
//!
//! ## The count was wrong three times
//!
//! DEC-377 said **168**; DEC-412 corrected to **149 real**; the audited figure was **165**, and it is
//! **280** as of PROCESS-ENV-PHP (`__phorj_proc_env`: the child's environment and the program on its own PATH, which PHP looks for on the parent's); **279** as of EMPTY-THROUGH-TYPE-PARAMETER-PHP (`__phorj_gives_empty`: a function value whose calls give the `empty` value); **278** as of FS-PATH-SHAPES-PHP (`__phorj_fs_dotted`, `__phorj_fs_fixed`, `__phorj_fs_named`, `__phorj_fs_to_folder`: names PHP folds before the system sees them; `__phorj_fs_pump`: `stream_copy_to_stream` fails without a reason); **273** as of FILE-VERB-ERRORS-PHP (`__phorj_fs_why`, `__phorj_fs_gone`, `__phorj_fs_open`, `__phorj_fs_names`: why a file call failed, where PHP gives no code; `__phorj_fs_blocked`, `__phorj_fs_refused`, `__phorj_fs_rmdir`: the same where a thread-safe PHP looks at the path first; `__phorj_fs_copy_bytes` went into `__phorj_fs_copy`); **267** as of FS-PATH-PHP-LEG (`__phorj_path`: the file a name is, where PHP opens a stream for `php://x`; `__phorj_fs_run`: a file helper under PHP's own error handling); **265** as of CREATE-DIR-THREAD-SAFE-PHP (`__phorj_fs_loops`, `__phorj_fs_undot`: the links and the `a/..` a thread-safe PHP folds itself); **263** as of CREATE-DIR-ENDLESS-PHP (`__phorj_fs_mkdir`, `__phorj_fs_whole`: why `mkdir` failed, and a path without its `.` and doubled `/`); **261** as of DUMP-TYPES-LOST-PHP (`__phorj_debug_bind`, `__phorj_debug_fields`, `__phorj_debug_key`, `__phorj_debug_text`: what a PHP string, int key or empty list is in the program); **257** as of DEC-801 (`__phorj_empty`: the one object that stands for the `empty` value, which PHP cannot tell from `null`), DEC-847 and DEC-632 (`__phorj_levenshtein`, `__phorj_similar_text`: distances over characters where PHP counts bytes; `__phorj_base64_decode`, `__phorj_split_once`, `__phorj_whole_text`: inputs one side refuses; `__phorj_regex_repeat_divergent`: repeats PCRE reads differently); **250** as of GENERIC-STRING-KEY-INT-PHP (`__phorj_key`, `__phorj_keys`); **248** as of DEC-775 (`__phorj_text_pad`: a pad counted in characters, where `str_pad` counts bytes); **247** as of DEC-826 (`__phorj_order`, `__phorj_ordered` and `__phorj_sort_by`: one order for the ordered types, where PHP compares two numeric strings as floats and gives a NaN no place in a sort); **244** as of DECIMAL-EQ-PRECISION (`__phorj_eq_places`, `__phorj_eq_bind`, `__phorj_eq_fields` and `__phorj_is_dec`: where the values of a `==` hold decimals, which PHP's own `==` reads as floats); **240** as of THROWABLE-WITH-PHP (`__phorj_error_with`: `with` on an error object, which PHP refuses to clone); **239** as of DEC-763 (`__phorj_fs_bad_mode`, `__phorj_fs_create_dir_mode`, `__phorj_fs_set_mode`); **236** as of DEC-758 (`__phorj_proc_result`: the result of a run, or the error a failed one throws); **235** as of DEC-503 (`__phorj_json_parse`, `__phorj_json_fault`, `__phorj_json_failure`: `json_decode` names no byte offset and its messages differ between PHP releases); **232** as of URI-AUTHORITY-CONFUSION (`__phorj_uri_text`: the text of a URI without a host keeps a path that starts with `//` a path); **231** as of INPUT-INVALID-UTF8-CONTENT (`__phorj_utf8_scrub`: U+FFFD for bytes that are not UTF-8, which core PHP has only in mbstring); **230** as of SUBSTRING-FROM-ANY-NONASCII (`__phorj_char_span`: a set match over characters where PHP matches bytes); **229** as of KDF-LENGTH-ZERO-PARITY (`__phorj_hash_hkdf`, `__phorj_hash_pbkdf2`: PHP reads a length of 0 as the full digest); **227** as of DEC-789 (`__phorj_tz_frozen`: the zone a test pinned, beside the pinned clock); **226** as of LIST-SET-OUT-OF-RANGE-PHP (`__phorj_list_set` and `__phorj_set_in`: an element write the container has no place for is refused, where PHP adds the element); **224** as of DUMP-THROWABLE-PHP (`__phorj_own_fields`: the fields the program declares, since an array cast of a PHP exception also yields its trace, file and line); **223** as of DEC-850 (`__phorj_on_shutdown` and `__phorj_exit_code`: a shutdown handler that faults is reported, the next one still runs and the exit code becomes 1, where PHP stops at the first fault and exits 255); **221** as of DEC-631 (`__phorj_dec_cmp`: decimal comparisons through `bccomp`, where PHP compares two numeric strings as floats); **220** as of JSON-NUL-KEY-PHP-NULL (`__phorj_json_prefix_keys`: the decode retry prefixes object keys by a byte scan, since `json_decode` into objects refuses a key starting with NUL); **219** as of FS-NUL-PATH-PHP-FATAL (`__phorj_fs_nul`: a path holding a NUL byte answers with the native legs' kind, where PHP's path builtins throw `ValueError`); **218** as of G11c (DEC-744: `__phorj_fs_real_path`, `realpath` with the native leg's failure kinds, which PHP's `realpath` does not report); **217** as of G11b (DEC-743: `__phorj_path_normalize`, the POSIX `normpath` fold by text); **216** as of R2a (DEC-721: `__phorj_tz_source`, `__phorj_tz_default` and `__phorj_tz_file`, the system zone resolved as glibc resolves `TZ` and a zone file read under a cap); **213** as of R3b (DEC-720: `__phorj_fs_copy_durable`, `copyAtomic` and `copyNew`, a durable copy keeping the source's mode); **212** as of WRITEATOMIC-TEMP-READABLE (`__phorj_fs_temp_open`: the durable writes' temp, created private and given its mode before any byte); **211** as of FS-COPY-MODE (`__phorj_fs_copy_bytes`: a copy that sets the source's mode before it writes, as `std::fs::copy` does; PHP's `copy` keeps no mode); **210** as of DEC-711..718 (R3, the durable-write and process-lock helpers: `writeAtomic`, `createNew`, `appendDurable`, `linkInfo` and `lockForProcess`, ten in all, each needing a temp file, an fsync or a static lock table PHP has no single call for); **200** as of DEC-657 (`__phorj_json_encode_with`: the `JsonOptions` flags of `Json.stringifyWith`, folded into `json_encode`'s flag word for the shared walker); **199** as of DEC-658 (`__phorj_proc_which`: PHP has no PATH lookup builtin); **198** as of LIST-CONTAINS-INSTANCES (`__phorj_search`: the list value searches compare instances field by field, decimals numerically and maps by membership, where PHP's strict `in_array`/`array_search` compares by identity, by bytes and by order); **197** as of FLOAT-POW-ZERO-NEGATIVE (`__phorj_float_pow`: float `**` and `Math.pow` of a zero base to a negative power return +-inf without PHP 8.4+'s deprecation notice); **196** as of R9-AE-1 (`__phorj_checked_pow`: `**` and `Math.integerPower` fault on a negative exponent and on overflow where PHP returns a float); **195** as of DEC-575 (row 4h added `__phorj_inits`, the per-class initializer-chain dispatcher: PHP has no field-initializer expressions and never chains constructors); **194** as of DEC-561 (DEC-560 added `__phorj_checked_rem` and `__phorj_substring`, DEC-561 `__phorj_verify_password`; DEC-557 reached 191; DEC-348 added six lock helpers, DEC-347 two streaming-lines helpers,
//! DEC-494/496/487/489/472 the charset, accent-fold, sleep, word-wrap and process rows, DEC-554 the
//! three typed-match helpers, DEC-557 the structural `__phorj_eq`). The number moves whenever a
//! helper is added, which is fine; what must never drift again is the number stated here versus the
//! source, and the ratchet below is what ties them together. Both earlier numbers came from grepping `__phorj_` and subtracting guessed
//! artifacts; this one enumerates `function &?__phorj_x(` definitions plus the checked-arith codegen
//! table, and is asserted by the test below. `__phorj_unwrap` appears in comments but was inlined at
//! M3 S2.5 and is not a helper.
//!
//! ## Bucket 1 — semantic necessity (113)
//!
//! `checked_*` PHP overflows int→float instead of faulting · `dec_*` bcmath fixed-point, PHP has no
//! decimal · `float_*` `round_*` `trunc` `div` `rem` `add` PHP's rounding/division differ at the edges ·
//! `class_name` DEC-329.3 enum-variant naming · `json_*` PHP's `json_encode` differs on key order and
//! float rendering · `eq` PHP's `==` is loose on numeric strings (DEC-557) · `option_*` `result_*` `none` PHP has no such types · `text_*` `str_*` `index_*`
//! PHP's string calls are BYTE-oriented (verified above) · `debug_*` phorj's debug rendering has no PHP
//! analog and its escape table is parity-affecting · `reflect_*` `kind_*` `capture_*` `parse_*` no
//! native equivalent · `sleep` PHP's `sleep`/`usleep` take whole seconds or microseconds and cannot
//! express a frozen clock, which is what makes a sleeping program deterministic (DEC-487/497) ·
//! `search` PHP's strict `in_array`/`array_search` is identity on instances, byte-exact on decimals and order-sensitive on maps (LIST-CONTAINS-INSTANCES) ·
//! `list_set` `set_in` a PHP write past the end of a list adds the element and never faults ·
//! `wordwrap` PHP's `wordwrap` breaks on BYTES and mid-grapheme, and differs on an over-long word
//! (DEC-489) · `proc_run` PHP's `exec`/`shell_exec`/`system` all take a SHELL STRING, exactly the
//! form DEC-472 refuses; only `proc_open`'s array form passes argv without a shell.
//!
//!   `__phorj_add` `__phorj_capture` `__phorj_checked_add` `__phorj_checked_int`
//!   `__phorj_checked_mul` `__phorj_checked_neg` `__phorj_checked_pow` `__phorj_checked_rem`
//!   `__phorj_checked_sub`
//!   `__phorj_class_name`
//!   `__phorj_debug_bind` `__phorj_debug_enums` `__phorj_debug_fields` `__phorj_debug_key` `__phorj_debug_quote`
//!   `__phorj_debug_render` `__phorj_debug_text` `__phorj_debug_wrap`
//!   `__phorj_dec_add` `__phorj_dec_check` `__phorj_dec_cmp` `__phorj_dec_div` `__phorj_dec_div_exact`
//!   `__phorj_dec_fmt` `__phorj_dec_mul` `__phorj_dec_of` `__phorj_dec_rem`
//!   `__phorj_dec_round` `__phorj_dec_scale` `__phorj_dec_sub` `__phorj_dec_to_int`
//!   `__phorj_dec_to_int_exact` `__phorj_dec_unscaled` `__phorj_div` `__phorj_eq` `__phorj_eq_bind` `__phorj_eq_fields` `__phorj_eq_places` `__phorj_exit_code`
//!   `__phorj_error_with` `__phorj_float` `__phorj_float_pow`
//!   `__phorj_float_to_int` `__phorj_float_to_int_exact` `__phorj_index` `__phorj_index_of`
//!   `__phorj_json_build` `__phorj_json_decode` `__phorj_json_encode` `__phorj_json_encode_pretty`
//!   `__phorj_json_encode_with` `__phorj_json_failure` `__phorj_json_fault` `__phorj_json_parse`
//!   `__phorj_json_parse_lines` `__phorj_json_prefix_keys` `__phorj_json_pretty` `__phorj_json_stringify_lines` `__phorj_key` `__phorj_keys` `__phorj_kind`
//!   `__phorj_list_set` `__phorj_set_in`
//!   `__phorj_none` `__phorj_own_fields` `__phorj_on_shutdown` `__phorj_option_and_then` `__phorj_option_filter` `__phorj_option_get_or_else`
//!   `__phorj_option_map` `__phorj_option_of_nullable` `__phorj_option_to_nullable` `__phorj_order` `__phorj_ordered` `__phorj_parse_float`
//!   `__phorj_parse_int` `__phorj_proc_run` `__phorj_reflect_of` `__phorj_rem`
//!   `__phorj_result_and_then` `__phorj_result_get_or_else` `__phorj_result_map` `__phorj_result_map_err`
//!   `__phorj_result_or_else` `__phorj_result_to_option` `__phorj_round` `__phorj_round_div`
//!   `__phorj_round_mode` `__phorj_search` `__phorj_sleep` `__phorj_str` `__phorj_str_chunk` `__phorj_substring`
//!   `__phorj_text_index_of` `__phorj_text_pad` `__phorj_text_reverse` `__phorj_text_trim` `__phorj_text_trim_end`
//!   `__phorj_text_trim_start` `__phorj_trunc` `__phorj_verify_password` `__phorj_wordwrap`
//!   `__phorj_hash_hkdf` `__phorj_hash_pbkdf2` `__phorj_is_dec`
//!   `__phorj_base64_decode` `__phorj_levenshtein` `__phorj_similar_text`
//!   `__phorj_split_once` `__phorj_whole_text` `__phorj_empty` `__phorj_path` `__phorj_gives_empty`
//!
//! ## Bucket 2 — no single-expression equivalent (167)
//!
//! Reason stated per family, as DEC-377 requires: `fs_*` `http_*` `db_*` `uri_*` need `try`/`catch` to
//! turn an exception into a value, and `try` is not an expression in PHP · `regex_*` `log_*` need a
//! temporary for the match/handler array · `rng_*` `now_*` `db_depths` return BY REFERENCE
//! (`function &…`) to hold mutable global state · `sort` `min` `max` `all` `any` `find` `drop_*` `take_*`
//! `last` `unique` `group_*` `list_*` `map_*` PHP's equivalents differ in short-circuit or
//! evaluation-order semantics · `range` `number_format` `format` `clamp` `gcd` `lcm` `ini_*` `init_*`
//! are multi-statement · `cs_*` `fold_accents` are TABLE-DRIVEN loops: `mb_convert_encoding` and
//! `iconv` are ini extensions the transpile rules forbid, so DEC-494/496 hand-roll both legs from
//! one table and the loop is not an expression · `proc_result` reads its argument twice · `proc_which` PHP has no PATH lookup builtin and the walk
//! is a loop with an early return (DEC-658) · `path_normalize` folds the components in a loop (DEC-743) · `tz_*` resolve `TZ` in several steps and read a file
//! under a cap (R2a, DEC-721).
//!
//!   `__phorj_all` `__phorj_any` `__phorj_clamp` `__phorj_cs_decode`
//!   `__phorj_cs_encode` `__phorj_cs_name` `__phorj_db_begin` `__phorj_db_classify`
//!   `__phorj_db_commit` `__phorj_db_depths` `__phorj_db_msg_is_unique` `__phorj_db_rollback`
//!   `__phorj_db_rollback_all` `__phorj_db_set_depth` `__phorj_db_try` `__phorj_db_try_unit`
//!   `__phorj_db_tx_depth` `__phorj_db_unwind_to` `__phorj_drop_while` `__phorj_find`
//!   `__phorj_fold_accents` `__phorj_format` `__phorj_fs_append_durable` `__phorj_fs_copy` `__phorj_fs_copy_durable`
//!   `__phorj_fs_bad_mode` `__phorj_fs_create_dir` `__phorj_fs_create_dir_mode` `__phorj_fs_set_mode` `__phorj_fs_create_new_as` `__phorj_fs_delete` `__phorj_fs_err` `__phorj_fs_nul`
//!   `__phorj_fs_for_each_line` `__phorj_fs_link_info` `__phorj_fs_list_dir`
//!   `__phorj_fs_lock_acquire` `__phorj_fs_lock_for_process` `__phorj_fs_lock_holds` `__phorj_fs_lock_open` `__phorj_fs_lock_release`
//!   `__phorj_fs_lock_store` `__phorj_fs_lock_try_acquire` `__phorj_fs_locks` `__phorj_fs_mkdir` `__phorj_fs_move`
//!   `__phorj_fs_blocked` `__phorj_fs_dotted` `__phorj_fs_fixed` `__phorj_fs_gone` `__phorj_fs_loops` `__phorj_fs_named` `__phorj_fs_names` `__phorj_fs_open` `__phorj_fs_pump` `__phorj_fs_refused` `__phorj_fs_rmdir` `__phorj_fs_run` `__phorj_fs_to_folder` `__phorj_fs_why` `__phorj_fs_undot` `__phorj_fs_whole`
//!   `__phorj_fs_process_locks` `__phorj_fs_put` `__phorj_fs_read_bytes` `__phorj_fs_read_lines_chunk`
//!   `__phorj_fs_read_text` `__phorj_fs_real_path` `__phorj_fs_remove_dir` `__phorj_fs_remove_dir_all` `__phorj_fs_rmrf`
//!   `__phorj_fs_size` `__phorj_fs_split_lines` `__phorj_fs_sync_dir` `__phorj_fs_temp_open` `__phorj_fs_temp_write`
//!   `__phorj_fs_walk` `__phorj_fs_walk_into` `__phorj_fs_write_all` `__phorj_fs_write_atomic`
//!   `__phorj_gcd` `__phorj_group_by`
//!   `__phorj_http_boundary_of` `__phorj_http_cookie_pairs` `__phorj_http_decode_path` `__phorj_http_header_pairs`
//!   `__phorj_http_json_parse` `__phorj_http_multipart_fields` `__phorj_http_parse_multipart` `__phorj_http_parse_query`
//!   `__phorj_http_parse_request` `__phorj_http_pct_decode` `__phorj_http_read_spill` `__phorj_http_stash_body`
//!   `__phorj_http_trim` `__phorj_ini_parse` `__phorj_init_statics` `__phorj_inits` `__phorj_last_index_of`
//!   `__phorj_lcm` `__phorj_list_difference` `__phorj_list_intersection` `__phorj_log_configure`
//!   `__phorj_log_emit` `__phorj_log_fmt` `__phorj_log_json_escape` `__phorj_log_ord`
//!   `__phorj_log_rotate` `__phorj_log_write` `__phorj_map_remove` `__phorj_map_set`
//!   `__phorj_max` `__phorj_max_by` `__phorj_min` `__phorj_min_by`
//!   `__phorj_now_freeze` `__phorj_now_frozen` `__phorj_now_millis` `__phorj_now_unfreeze`
//!   `__phorj_number_format` `__phorj_path_normalize` `__phorj_proc_env` `__phorj_proc_result` `__phorj_proc_which` `__phorj_range` `__phorj_regex_check` `__phorj_regex_compile`
//!   `__phorj_regex_delim` `__phorj_regex_expand` `__phorj_regex_find` `__phorj_regex_find_all`
//!   `__phorj_regex_find_all_groups` `__phorj_regex_find_groups` `__phorj_regex_linear_unsupported` `__phorj_regex_matches`
//!   `__phorj_regex_pcre_divergent` `__phorj_regex_quote_meta` `__phorj_regex_repeat_divergent` `__phorj_regex_replace` `__phorj_regex_replace_callback`
//!   `__phorj_regex_first` `__phorj_regex_all` `__phorj_regex_match_value`
//!   `__phorj_regex_split` `__phorj_regex_validated` `__phorj_rng_int_between` `__phorj_rng_next`
//!   `__phorj_rng_next_float` `__phorj_rng_seed` `__phorj_rng_state` `__phorj_rng_step`
//!   `__phorj_sort` `__phorj_sort_by` `__phorj_sort_with` `__phorj_take_while` `__phorj_tz_default` `__phorj_tz_file` `__phorj_tz_frozen` `__phorj_tz_source` `__phorj_unique`
//!   `__phorj_uri` `__phorj_uri_parse` `__phorj_uri_resolve` `__phorj_uri_with`
//!   `__phorj_char_span`
//!   `__phorj_utf8_scrub`
//!   `__phorj_uri_text`

/// Every `__phorj_*` helper, with its DEC-377 bucket. Sorted; asserted complete by the test below.
///
/// `1` = semantic necessity · `2` = no single-expression equivalent · `3` = convenience/DRY (must be
/// inlined — **currently empty, and a new entry here should be inlined rather than recorded**).
/// `#[cfg(test)]`: the registry is DOCUMENTATION plus the ratchet's expected set — no production code
/// reads it, and gating it keeps `-D warnings` honest rather than reaching for `#[allow(dead_code)]`.
/// The audit prose itself is in this module's `//!` header, so it is present in every build.
#[cfg(test)]
const HELPER_BUCKETS: &[(&str, u8)] = &[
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
    ("__phorj_debug_key", 1),
    ("__phorj_debug_quote", 1),
    ("__phorj_debug_render", 1),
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
    ("__phorj_eq_places", 1),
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
    ("__phorj_whole_text", 1),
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

#[cfg(test)]
mod tests;

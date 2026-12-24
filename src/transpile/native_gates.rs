//! The transpiler's per-native helper gates: which gated `__phorj_*` helper block a native call
//! needs defined. A native's `php` closure has no `&mut self` to set the flag, so the call site in
//! `call.rs` sets it through this method (the established gated-helper pattern — see
//! `emit_runtime_helpers`). Moved out of `call.rs` whole when `Process.which` (DEC-658) pushed that
//! file past Invariant 13's hard cap; the chain is one cohesive unit, keyed on module and name only.

use super::*;
use crate::native::NativeFn;

impl Transpiler {
    pub(super) fn mark_native_gates(&mut self, nat: &NativeFn) {
        if nat.module == "Core.Set" {
            self.gates.uses_set = true;
        }
        // `Output.capture` erases to the gated `__phorj_capture` helper (DEC-220-S3).
        if nat.module == "Core.Output" && nat.name == "capture" {
            self.gates.uses_capture = true;
        }
        if nat.module == "Core.Native.Debug" && nat.name == "render" {
            self.gates.uses_debug_render = true;
            // Scalars render through the interpolation kernel twin.
            self.gates.uses_str = true;
        }
        if nat.module == "Core.String" && nat.name == "format" {
            self.gates.uses_string_format = true;
            // `__phorj_format`'s `%s` stringifies via `__phorj_str` (the same kernel
            // interpolation uses), so gate it in too.
            self.gates.uses_str = true;
        }
        if nat.module == "Core.Reflection" {
            match nat.name {
                "kind" => self.gates.uses_reflect_kind = true,
                "className" => self.gates.uses_reflect_class_name = true,
                "interfaces" | "parents" | "methods" | "fields" => {
                    self.gates.uses_reflect_tables = true;
                }
                _ => {}
            }
        }
        if nat.module == "Core.Json" {
            match nat.name {
                // `stringifyPretty` reuses `__phorj_json_encode` for scalars/empties,
                // so it gates both the pretty and the compact helper.
                "stringify" => self.gates.uses_json_encode = true,
                // DEC-657: the options helper hands its flags to the compact helper.
                "stringifyWith" => {
                    self.gates.uses_json_encode = true;
                    self.gates.uses_json_encode_with = true;
                }
                "stringifyPretty" => {
                    self.gates.uses_json_pretty = true;
                    self.gates.uses_json_encode = true;
                }
                "parse" => {
                    self.gates.uses_json_decode = true;
                    self.gates.uses_json_parse = true;
                }
                // NDJSON: parseLines reuses __phorj_json_build (decode); stringifyLines
                // reuses __phorj_json_encode. Each gates its own line helper too.
                "parseLines" => {
                    self.gates.uses_json_decode = true;
                    self.gates.uses_json_parse = true;
                    self.gates.uses_json_parse_lines = true;
                }
                "stringifyLines" => {
                    self.gates.uses_json_encode = true;
                    self.gates.uses_json_stringify_lines = true;
                }
                _ => {}
            }
        }
        if nat.module == "Core.Ini" && nat.name == "parse" {
            self.gates.uses_ini_parse = true;
        }
        if nat.module == "Core.Native.Http" {
            // The whole `__phorj_http_*` family is one gated block (DEC-331 s2);
            // `jsonParse` additionally rides `__phorj_json_parse` (one parser).
            self.gates.uses_http = true;
            if nat.name == "jsonParse" {
                self.gates.uses_json_decode = true;
                self.gates.uses_json_parse = true;
            }
        }
        if nat.module == "Core.Option" {
            match nat.name {
                "map" => self.gates.uses_option_map = true,
                "andThen" => self.gates.uses_option_and_then = true,
                "filter" => self.gates.uses_option_filter = true,
                "getOrElse" => self.gates.uses_option_get_or_else = true,
                "ofNullable" => self.gates.uses_option_of_nullable = true,
                "toNullable" => self.gates.uses_option_to_nullable = true,
                _ => {}
            }
        }
        if nat.module == "Core.Result" {
            match nat.name {
                "map" => self.gates.uses_result_map = true,
                "mapErr" => self.gates.uses_result_map_err = true,
                "andThen" => self.gates.uses_result_and_then = true,
                "getOrElse" => self.gates.uses_result_get_or_else = true,
                "orElse" => self.gates.uses_result_or_else = true,
                "toOption" => self.gates.uses_result_to_option = true,
                // isSuccess/isFailure emit an inline `instanceof` (no helper).
                _ => {}
            }
        }
        if nat.module == "Core.String" {
            match nat.name {
                "parseInt" => self.gates.uses_text_parse_int = true,
                "indexOf" => self.gates.uses_text_index_of = true,
                "padLeft" | "padRight" => self.gates.uses_text_pad = true,
                "reverse" => self.gates.uses_text_reverse = true,
                "trim" => self.gates.uses_text_trim = true,
                "trimStart" => self.gates.uses_text_trim_start = true,
                "trimEnd" => self.gates.uses_text_trim_end = true,
                "parseFloat" => self.gates.uses_text_parse_float = true,
                "chunk" => self.gates.uses_text_chunk = true,
                "substring" => self.gates.uses_substring = true,
                "splitOnce" => self.gates.uses_split_once = true,
                "translate" => self.gates.uses_whole_text = true,
                "levenshtein" => self.gates.uses_levenshtein = true,
                "similarText" | "similarTextPercent" => self.gates.uses_similar_text = true,
                _ => {}
            }
        }
        if nat.module == "Core.Cryptography" && nat.name == "verifyPassword" {
            self.gates.uses_verify_password = true;
        }
        if nat.module == "Core.List" {
            match nat.name {
                "sort" | "sortDescending" => self.gates.uses_list_sort = true,
                "sortBy" => self.gates.uses_list_sort_by = true,
                "sortWith" => self.gates.uses_list_sort_with = true,
                "takeWhile" => self.gates.uses_list_take_while = true,
                "dropWhile" => self.gates.uses_list_drop_while = true,
                "groupBy" => self.gates.uses_list_group_by = true,
                "indexOf" => self.gates.uses_list_index_of = true,
                "lastIndexOf" => self.gates.uses_list_last_index_of = true,
                "unique" => self.gates.uses_list_unique = true,
                "difference" => self.gates.uses_list_difference = true,
                "intersection" => self.gates.uses_list_intersection = true,
                "min" => self.gates.uses_list_min = true,
                "max" => self.gates.uses_list_max = true,
                "minBy" => self.gates.uses_list_min_by = true,
                "maxBy" => self.gates.uses_list_max_by = true,
                "find" => self.gates.uses_list_find = true,
                "any" => self.gates.uses_list_any = true,
                "none" => self.gates.uses_list_none = true,
                "all" => self.gates.uses_list_all = true,
                _ => {}
            }
        }
        if nat.module == "Core.Map" {
            match nat.name {
                "set" => self.gates.uses_map_set = true,
                "remove" => self.gates.uses_map_remove = true,
                _ => {}
            }
        }
        // `Convert.*` gated helpers: `toString` reuses `__phorj_str`; `toInt` /
        // `decimalToInt` each define their own edge-safe helper (M-NUM S3).
        if nat.module == "Core.Conversion" {
            match nat.name {
                "toString" => self.gates.uses_str = true,
                "toInt" => self.gates.uses_float_to_int = true,
                "truncate" => self.gates.uses_trunc = true,
                "round" => self.gates.uses_round = true,
                "decimalToInt" => self.gates.uses_dec_to_int = true,
                "floatToIntExact" => self.gates.uses_float_to_int_exact = true,
                "decimalToIntExact" => self.gates.uses_dec_to_int_exact = true,
                // `float as decimal` reuses the float-display + decimal-parse helpers.
                "floatToDecimal" => {
                    self.gates.uses_str = true;
                    self.gates.uses_dec_of = true;
                }
                _ => {}
            }
        }
        // `Math.gcd`/`numberFormat` erase to gated `__phorj_*` helpers (M-NUM S4):
        // gmp is absent under `php -n`, and `number_format` is single-sourced with the
        // Rust kernel (`-0`/locale quirks); the two powers too. Rest: a PHP builtin.
        if nat.module == "Core.Math" {
            match nat.name {
                "gcd" => self.gates.uses_math_gcd = true,
                "clamp" => self.gates.uses_math_clamp = true,
                "lcm" => self.gates.uses_math_lcm = true,
                "numberFormat" => self.gates.uses_math_number_format = true,
                "integerPower" => self.gates.uses_checked_pow = true,
                "pow" => self.gates.uses_float_pow = true,
                "round" => self.gates.uses_round = true,
                _ => {}
            }
        }
        // `Hash.hkdf`/`pbkdf2` check the key length before the PHP builtin (DEC-781).
        if nat.module == "Core.Hash" {
            match nat.name {
                "hkdf" => self.gates.uses_hash_hkdf = true,
                "pbkdf2" => self.gates.uses_hash_pbkdf2 = true,
                _ => {}
            }
        }
        // `Core.Random` erases to gated `__phorj_rng_*` helpers (2026-06-27): a
        // hand-rolled xorshift64 byte-identical to the Rust kernel (so seeded output
        // matches across all backends — Random is no longer quarantined).
        if nat.module == "Core.Random" {
            self.gates.uses_rng = true;
        }
        // `Core.Native.Uri` erases to the gated `__phorj_uri*` helpers (DEC-240): thin
        // wrappers over PHP 8.5's always-on `Uri\Rfc3986\Uri` — the extension IS
        // the implementation on this leg; the Rust kernel is pinned to it. The
        // DEC-279 percent-encoding rows (former `Core.Url`, now in this module) have
        // self-contained `urlencode`-family emitters and need no helper block.
        if nat.module == "Core.Native.Uri"
            && !matches!(
                nat.name,
                "encodeForm" | "encodeComponent" | "decodeForm" | "decodeComponent"
            )
        {
            self.gates.uses_uri = true;
        }
        // `Core.Regex` erases to gated `__phorj_regex_*` helpers (Fork A, 2026-06-28):
        // the injected `Regex` holds the bare pattern; the helpers build a
        // collision-free `~…~u` PCRE form and delegate to `preg_*`.
        if nat.module == "Core.Regex" {
            self.gates.uses_regex = true;
        }
        // `Core.Time` erases to gated `__phorj_now_*` helpers (M-TIME, 2026-06-28): a
        // freezable process-global clock hand-rolled to match the Rust kernel, so a frozen
        // program is byte-identical across all backends.
        if nat.module == "Core.Time" {
            self.gates.uses_clock = true;
        }
        // `Core.Native.Time` (R2a) erases to the gated `__phorj_tz_*` helpers.
        if nat.module == "Core.Native.Time" {
            self.gates.uses_zone = true;
        }
        // `Core.Log` / `Core.Native.Log` (DEC-317 Log-v2) route through the gated
        // `__phorj_log_*` helpers: a `$GLOBALS`-held channel config + an emit kernel
        // hand-rolled to the same deterministic line/json contract as the Rust one.
        if nat.module == "Core.Log" || nat.module == "Core.Native.Log" {
            self.gates.uses_log = true;
        }
        // `Core.Native.FileSystem` (DEC-313) routes through the gated `__phorj_fs_*`
        // helpers; the `FileSystemResult` wrap happens at the call site (R1).
        // DEC-340: the `Core.Native.Database` rows emit `__phorj_db_*` savepoint
        // helpers, so the program needs them defined.
        if nat.module == "Core.Native.Database" {
            self.gates.uses_db = true;
        }
        // Every path a program names goes through `__phorj_path` first.
        if matches!(
            nat.module,
            "Core.Native.FileSystem"
                | "Core.File"
                | "Core.Native.Time"
                | "Core.Log"
                | "Core.Native.Log"
        ) {
            self.gates.uses_path = true;
        }
        if nat.module == "Core.Native.FileSystem" {
            self.gates.uses_fs = true;
        }
        // `Process.run`/`runWith` erase to the gated `__phorj_proc_run` (DEC-472).
        if (nat.module == "Core.Process" && nat.name == "run")
            || nat.module == "Core.Native.Process"
        {
            self.gates.uses_proc_run = true;
            self.gates.uses_utf8_scrub = true;
        }
        // `Process.which` erases to the gated `__phorj_proc_which` (DEC-658).
        if nat.module == "Core.Process" && nat.name == "which" {
            self.gates.uses_proc_which = true;
        }
        // `Path.normalize` erases to the gated `__phorj_path_normalize` (DEC-743).
        if nat.module == "Core.Path" && nat.name == "normalize" {
            self.gates.uses_path_normalize = true;
        }
        // `String.wordWrap` erases to the gated codepoint `__phorj_wordwrap`.
        if nat.module == "Core.String" && nat.name == "wordWrap" {
            self.gates.uses_wordwrap = true;
        }
        // The two set matches over characters erase to the gated `__phorj_char_span`.
        if nat.module == "Core.String" && matches!(nat.name, "substringFromAny" | "countLeadingIn")
        {
            self.gates.uses_char_span = true;
        }
        // Standard input read as text passes the gated `__phorj_utf8_scrub`.
        if nat.module == "Core.Native.Input" && matches!(nat.name, "readAll" | "readLine") {
            self.gates.uses_utf8_scrub = true;
        }
        // `Runtime.onShutdown` erases to the gated `__phorj_on_shutdown` queue (DEC-850).
        if nat.module == "Core.Runtime" && nat.name == "onShutdown" {
            self.gates.uses_on_shutdown = true;
        }
        // `Time.sleep` erases to the gated `__phorj_sleep` helper (DEC-487).
        if nat.module == "Core.Time" && nat.name == "sleep" {
            self.gates.uses_sleep = true;
        }
        // `String.foldAccents` erases to the gated `__phorj_fold_accents` helper.
        if nat.module == "Core.String" && nat.name == "foldAccents" {
            self.gates.uses_fold_accents = true;
        }
        // `Encoding.decode`/`encode` erase to gated `__phorj_cs_*` helpers
        // (DEC-468/DEC-494), `base64Decode` to its own; the other codecs are PHP builtins.
        if nat.module == "Core.Encoding" && matches!(nat.name, "decode" | "encode") {
            self.gates.uses_charset = true;
        }
        if nat.module == "Core.Encoding" && nat.name == "base64Decode" {
            self.gates.uses_base64_decode = true;
        }
        // `Decimal.*` erases to gated `__phorj_dec_*` helpers (M-NUM S1/S2).
        if nat.module == "Core.Decimal" {
            match nat.name {
                "of" => self.gates.uses_dec_of = true,
                "divide" => self.gates.uses_dec_div = true,
                "round" => self.gates.uses_dec_round = true,
                _ => {}
            }
        }
    }
}

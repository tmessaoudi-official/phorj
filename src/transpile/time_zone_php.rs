//! PHP transpiler — the twins of `Core.Native.Time` (R2a, DEC-721), gated by `uses_zone`:
//! `__phorj_tz_source()` resolves `TZ` exactly as `src/native/time_zone.rs` does (glibc's rules) and
//! `__phorj_tz_file($p)` returns a regular file's bytes as a list of ints, so the pure-Phorj zone
//! reader runs on the same input on every leg. `__phorj_tz_frozen()` reads the zone a test pinned and,
//! given an argument, pins it (`null` lets go). PHP's own zone (`date_default_timezone_get`) is never
//! asked: under `php -n` it is UTC whatever `TZ` says. Ladder case 1: `getenv`, `is_file` and
//! `file_get_contents` with a length cap are core PHP.
//!
//! `clearstatcache()` runs first: PHP caches `stat` results per request, and a zone file can change
//! between two reads of a long-running program.

use super::*;

const TZ_HELPERS: &str = r#"function __phorj_tz_default() {
    return is_file('/etc/localtime') ? 'file:/etc/localtime' : 'utc';
}
function __phorj_tz_source() {
    clearstatcache();
    if (DIRECTORY_SEPARATOR === '\\') { return 'error:the system zone cannot be read on Windows yet'; }
    $tz = getenv('TZ');
    if ($tz === false) { return __phorj_tz_default(); }
    if ($tz === '') { return 'utc'; }
    if (preg_match('//u', $tz) !== 1) { return 'error:TZ is not valid UTF-8'; }
    $name = $tz[0] === ':' ? substr($tz, 1) : $tz;
    if ($name === '') { return __phorj_tz_default(); }
    if ($name[0] === '/') {
        $path = $name;
    } else {
        $dir = getenv('TZDIR');
        if ($dir === false || $dir === '' || preg_match('//u', $dir) !== 1) { $dir = '/usr/share/zoneinfo'; }
        $path = $dir . '/' . $name;
    }
    return is_file(__phorj_path($path)) ? 'file:' . $path : 'rule:' . $name;
}
function __phorj_tz_file($p) {
    $p = __phorj_path($p);
    clearstatcache();
    if (str_contains($p, "\0") || !is_file($p)) { return []; }
    $d = __phorj_fs_run(fn() => @file_get_contents($p, false, null, 0, 1048577));
    if ($d === false || $d === '' || strlen($d) > 1048576) { return []; }
    return array_values(unpack('C*', $d));
}
function __phorj_tz_frozen(...$pin) {
    static $zone = null;
    if ($pin !== []) { $zone = $pin[0]; }
    return $zone;
}"#;

impl Transpiler {
    pub(super) fn emit_tz_helpers(&mut self) {
        if !self.gates.uses_zone {
            return;
        }
        for line in TZ_HELPERS.lines() {
            self.line(line);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_php_twin_caps_the_read_where_the_native_does() {
        let cap = crate::native::time_zone::ZONE_FILE_CAP;
        assert!(super::TZ_HELPERS.contains(&format!("0, {})", cap + 1)));
        assert!(super::TZ_HELPERS.contains(&format!("strlen($d) > {cap}")));
    }
}

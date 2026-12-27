//! PHP transpiler — how a failure of the file verbs is told, emitted with the other `__phorj_fs_*` helpers
//! (`fs_php.rs`, gated by `uses_fs`). The twin of `src/native/fs_error.rs`: `<<Kind>>` before a message in
//! Phorj's own words, `<<Kind:what the system said>>` before one that is the system's (DEC-842).

pub(super) const FS_ERROR_HELPERS: &str = r#"// The system's words the kinds are read from.
function __phorj_fs_words() {
    return [
        'No such file or directory' => 'NotFound', 'Permission denied' => 'PermissionDenied',
        'Operation not permitted' => 'PermissionDenied', 'File exists' => 'AlreadyExists',
        'Not a directory' => 'NotADirectory', 'Is a directory' => 'IsADirectory',
        'Directory not empty' => 'DirNotEmpty', 'No space left on device' => 'NoSpace',
    ];
}
// The error of a verb on `$p`. `$why` is a kind, or a kind and the system's words (`Kind:words`); without
// one, the last call that failed says it. `$own` is Phorj's own reason: then the system said nothing.
function __phorj_fs_err($why, $op, $p, $own = '') {
    $why ??= $p === '' ? 'NotFound' : __phorj_fs_why();
    if ($own !== '') { $own = ': ' . $own; }
    elseif (!str_contains($why, ':') && ($words = array_search($why, __phorj_fs_words(), true))) { $why .= ':' . $words; }
    return [false, '<<' . $why . '>>Core.FileSystemModule.' . $op . ': `' . $p . '`' . $own];
}
// Why the last call failed, a kind and the system's own words: PHP gives no code.
function __phorj_fs_why($else = 'FileSystemIoError') {
    $m = error_get_last()['message'] ?? '';
    foreach (__phorj_fs_words() as $words => $kind) {
        if (str_ends_with($m, $words)) { return $kind . ':' . $words; }
    }
    // PHP's own refusal, which names the folders it allows: the system was not asked.
    if (str_contains($m, 'open_basedir restriction in effect')) { return $else; }
    // What PHP was doing comes first: `rename(a,b): ` or `fwrite(): Write of 3 bytes failed with errno=5 `.
    return $m === '' || $else !== 'FileSystemIoError' ? $else
        : $else . ':' . preg_replace('~^.*(?:: | errno=\d+ )~s', '', $m);
}
// The kind in a reason, without the system's words.
function __phorj_fs_kind($why) { return explode(':', $why, 2)[0]; }
// Why there is nothing at `$p`, which a stat does not say. The last `/` follows a link.
function __phorj_fs_gone($p, $last = '/') {
    if ($p === '') { return 'NotFound'; }
    error_clear_last();
    @readlink($p . $last);
    // On Windows a link's words are its own.
    return __phorj_fs_why(DIRECTORY_SEPARATOR === '\\' ? 'NotFound' : 'FileSystemIoError');
}
// Why a call on `$p` failed. To list a folder or to set a mode, a thread-safe PHP looks for `$p` first
// and calls whatever stops it a missing file.
function __phorj_fs_blocked($p) {
    $why = $p === '' ? 'NotFound' : __phorj_fs_why();
    return __phorj_fs_kind($why) === 'NotFound' ? __phorj_fs_gone($p) : $why;
}"#;

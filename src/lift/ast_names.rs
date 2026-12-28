//! What a PHP file imports, and every name it writes.

/// A `use A\B\C;` / `use A\B\C as D;` class import.
///
/// `use function …` and `use const …` are deliberately NOT represented: they import a symbol into the
/// current namespace rather than naming a type, and phorj has no equivalent, so the parser refuses them
/// loudly (DEC-166 — never guess) instead of lifting them as if they were class imports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhpUse {
    /// The dotted path segments, root marker stripped (`\Doctrine\ORM\Mapping` → `["Doctrine","ORM","Mapping"]`).
    pub path: Vec<String>,
    /// The `as D` alias, if written. `None` means PHP binds the path's LAST segment as the local name —
    /// which is also what an unaliased phorj `import` does, so the two agree without a synthesized alias.
    pub alias: Option<String>,
    /// 1-based source line, for lift diagnostics.
    pub line: usize,
    /// Whether the file has this line. One made from a path in the code gives no meaning to a name without a path.
    pub written: bool,
}

/// See [`PhpProgram::names`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhpName {
    pub segs: Vec<String>,
    /// Whether it starts with `\`.
    pub rooted: bool,
    pub kind: PhpNameKind,
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhpNameKind {
    Class,
    Function,
    Constant,
}

//! The generated PHP's `Set` (DEC-851): a small class, so `==`, `Debug.dump` and an overload can tell a
//! set from a list. Its elements are the values of `$items`, in the order they came; the key says the
//! element's type as well as its text, since a PHP array makes one key of `"1"`, `1` and `true`.
//!
//! The natives' PHP text (`src/native/set.rs`) calls its methods, always as `\__PhorjSet`: a class name,
//! unlike a function's, is not looked for in the global namespace.

use super::*;

const SET: &str = r#"final class __PhorjSet implements \IteratorAggregate, \Countable {
    private function __construct(private array $items) {}
    private static function key($x) { return is_int($x) ? $x : (is_string($x) ? 's' . $x : ($x ? 'b1' : 'b0')); }
    public static function of(array $xs): self {
        $items = [];
        foreach ($xs as $x) { $items[self::key($x)] ??= $x; }
        return new self($items);
    }
    public function contains($x): bool { return isset($this->items[self::key($x)]); }
    public function add($x): self { return new self($this->items + [self::key($x) => $x]); }
    public function remove($x): self { $items = $this->items; unset($items[self::key($x)]); return new self($items); }
    public function union(self $b): self { return new self($this->items + $b->items); }
    public function intersection(self $b): self { return new self(array_intersect_key($this->items, $b->items)); }
    public function difference(self $b): self { return new self(array_diff_key($this->items, $b->items)); }
    public function isSubset(self $b): bool { return array_diff_key($this->items, $b->items) === []; }
    public function isSuperset(self $b): bool { return $b->isSubset($this); }
    public function equals(self $b): bool { return count($this->items) === count($b->items) && $this->isSubset($b); }
    public function toList(): array { return array_values($this->items); }
    public function count(): int { return count($this->items); }
    public function getIterator(): \ArrayIterator { return new \ArrayIterator($this->items); }
}"#;

impl Transpiler {
    /// The class goes in at `at`, above the call that runs the program: PHP declares a class that
    /// implements an interface only when it reaches it, unlike a function.
    pub(super) fn insert_set_class(&mut self, at: usize) {
        if self.gates.uses_set {
            let below = self.out.split_off(at);
            for l in SET.lines() {
                self.line(l);
            }
            self.out.push_str(&below);
        }
    }

    /// `php`, a line of a helper that reads any value, in a program that has sets.
    pub(super) fn set_line(&mut self, php: &str) {
        if self.gates.uses_set {
            self.line(php);
        }
    }
}

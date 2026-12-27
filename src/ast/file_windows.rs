//! Which source file an offset belongs to.
//!
//! The loader gives each file of a project its own range of offsets (`loader::SpanWindows`) and joins the
//! files into one [`super::Program`]; the preludes live above `INJECTED_SPAN_BASE`. An import is a fact
//! about ONE file, so whatever asks what a name was imported as asks it for the file of that name.

use super::{Item, Program};
use crate::token::Span;
use std::collections::HashMap;

/// One source file of a program, or the preludes, which count as one file of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FileId(usize);

impl FileId {
    pub const PRELUDES: FileId = FileId(usize::MAX);
}

/// Where the offsets of each file start: the entry file at 0 (not listed), the others in ascending
/// order. Empty for a program read from one source.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileWindows(Vec<usize>);

impl FileWindows {
    /// The next file starts at `base`, which is above every file before it.
    pub fn push(&mut self, base: usize) {
        debug_assert!(self.0.last().is_none_or(|last| *last < base));
        self.0.push(base);
    }

    pub fn file_of(&self, at: Span) -> FileId {
        if at.is_injected() {
            return FileId::PRELUDES;
        }
        FileId(self.0.partition_point(|base| *base <= at.start))
    }
}

/// What each file of a program imports, in the form one stage asks for.
#[derive(Debug, Default)]
pub struct PerFile<T> {
    files: FileWindows,
    each: HashMap<FileId, T>,
}

impl<T> PerFile<T> {
    /// `names` is given the imports of one file at a time, in source order.
    pub fn of_imports(program: &Program, mut names: impl FnMut(&[&Item]) -> T) -> Self {
        let files = program.files.clone();
        let mut imports: std::collections::BTreeMap<FileId, Vec<&Item>> = Default::default();
        for it in &program.items {
            if let Item::Import { span, .. } = it {
                imports.entry(files.file_of(*span)).or_default().push(it);
            }
        }
        let each = imports
            .into_iter()
            .map(|(file, items)| (file, names(&items)))
            .collect();
        PerFile { files, each }
    }

    /// For the file of `at`; `None` when that file imports nothing.
    pub fn at(&self, at: Span) -> Option<&T> {
        self.each.get(&self.files.file_of(at))
    }

    /// For every file that imports something, in no order.
    pub fn each(&self) -> impl Iterator<Item = &T> {
        self.each.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: usize) -> Span {
        Span {
            start,
            len: 1,
            line: 1,
            col: 1,
        }
    }

    #[test]
    fn an_offset_belongs_to_the_file_whose_range_holds_it() {
        let mut files = FileWindows::default();
        assert_eq!(files.file_of(at(0)), files.file_of(at(5000)));
        files.push(100);
        files.push(250);
        assert_eq!(files.file_of(at(0)), files.file_of(at(99)));
        assert_ne!(files.file_of(at(99)), files.file_of(at(100)));
        assert_eq!(files.file_of(at(100)), files.file_of(at(249)));
        assert_ne!(files.file_of(at(249)), files.file_of(at(250)));
        let prelude = at(crate::token::INJECTED_SPAN_BASE);
        assert_eq!(files.file_of(prelude), FileId::PRELUDES);
        assert_eq!(files.file_of(at(usize::MAX)), FileId::PRELUDES);
    }
}

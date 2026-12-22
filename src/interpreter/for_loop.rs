//! The tree-walker's `for (T x in …)` loop.

use super::*;

impl Interp<'_> {
    pub(super) fn exec_for(
        &mut self,
        name: &str,
        val: Option<&str>,
        iter: &Expr,
        body: &[Stmt],
    ) -> Result<(), Signal> {
        // A range written in the loop header counts instead of building its list, so the loop holds two
        // integers whatever its width (RANGE-FOR-BUILDS-LIST).
        if let Expr::Range {
            start,
            end,
            inclusive,
            ..
        } = iter
        {
            let (from, to) = self.range_bounds(start, end)?;
            return if *inclusive {
                self.count(name, from..=to, body)
            } else {
                self.count(name, from..to, body)
            };
        }
        // B1 iteration protocol: normalize the source (`List`/`Set`/`string`/`Map`) to its
        // element sequence via the shared `value::iter_elements` kernel (byte-identical order
        // to the VM's `Op::IterElems`). A `Map` yields `[key, value]` 2-lists.
        let iterable = self.eval(iter)?;
        let items = match crate::value::iter_elements(&iterable) {
            Ok(v) => v,
            Err(e) => return rt(e),
        };
        for item in items.iter() {
            self.frame.push_scope();
            match val {
                // Two-binding Map form: `item` is a `[key, value]` list — unpack both.
                Some(vname) => {
                    if let Value::List(pair) = item {
                        self.frame.declare(name, pair[0].clone());
                        self.frame.declare(vname, pair[1].clone());
                    }
                }
                None => self.frame.declare(name, item.clone()),
            }
            let r = self.exec_stmts(body);
            self.frame.pop_scope();
            match r {
                Ok(()) | Err(Signal::Continue) => {}
                Err(Signal::Break) => break,
                Err(other) => return Err(other),
            }
        }
        Ok(())
    }

    fn count(
        &mut self,
        name: &str,
        range: impl Iterator<Item = i64>,
        body: &[Stmt],
    ) -> Result<(), Signal> {
        for i in range {
            self.frame.push_scope();
            self.frame.declare(name, Value::Int(i));
            let r = self.exec_stmts(body);
            self.frame.pop_scope();
            match r {
                Ok(()) | Err(Signal::Continue) => {}
                Err(Signal::Break) => break,
                Err(other) => return Err(other),
            }
        }
        Ok(())
    }

    /// Both bounds of a range, the start first: the compiler emits them in that order, and either may
    /// have a side effect.
    pub(super) fn range_bounds(&mut self, start: &Expr, end: &Expr) -> Result<(i64, i64), Signal> {
        let from = match self.eval(start)? {
            Value::Int(n) => n,
            v => return rt(format!("range start must be int, found {}", v.type_name())),
        };
        let to = match self.eval(end)? {
            Value::Int(n) => n,
            v => return rt(format!("range end must be int, found {}", v.type_name())),
        };
        Ok((from, to))
    }
}

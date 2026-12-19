//! DEC-647: `**` binds tighter than unary minus, as in PHP and Python (defect NEG-POW-PRECEDENCE).
//! `~` is not covered by the ruling and keeps its old grouping until it is ruled.

use super::support::*;

#[test]
fn unary_minus_binds_looser_than_pow() {
    assert_eq!(sexpr(&expr("-x ** 2")), "(- (** x 2))");
    assert_eq!(sexpr(&expr("-2 ** 2")), "(- (** 2 2))");
    assert_eq!(sexpr(&expr("(-x) ** 2")), "(** (- x) 2)");
    assert_eq!(sexpr(&expr("-x ** 2 + 1")), "(+ (- (** x 2)) 1)");
    // right-associative under the minus, and a minus on the exponent side, as PHP.
    assert_eq!(sexpr(&expr("-x ** 2 ** 3")), "(- (** x (** 2 3)))");
    assert_eq!(sexpr(&expr("2 ** -x ** 2")), "(** 2 (- (** x 2)))");
    assert_eq!(sexpr(&expr("-x * 2")), "(* (- x) 2)");
    assert_eq!(sexpr(&expr("- -x ** 2")), "(- (- (** x 2)))");
    // `~` keeps its grouping: DEC-647 names unary minus only.
    assert_eq!(sexpr(&expr("~x ** 2")), "(** (~ x) 2)");
}

//! The long division `Decimal.divide` falls back to past i128 must round exactly like the direct
//! `round_div` it replaces, so it is compared with it over a grid where both can run.

use super::*;

const MODES: [RoundMode; 7] = [
    RoundMode::HalfUp,
    RoundMode::HalfDown,
    RoundMode::HalfEven,
    RoundMode::Up,
    RoundMode::Down,
    RoundMode::Ceiling,
    RoundMode::Floor,
];

#[test]
fn long_division_rounds_like_round_div() {
    let values: Vec<i128> = (-25..=25)
        .chain([-1001, -999, 333, 1000, 12345, i64::MAX.into()])
        .collect();
    let mut checked = 0;
    for &au in &values {
        for &bu in values.iter().filter(|&&b| b != 0) {
            for n_exp in 0..4 {
                for d_exp in 0..4 {
                    for mode in MODES {
                        let direct = match (pow10_mul(au, n_exp), pow10_mul(bu, d_exp)) {
                            (Ok(n), Ok(d)) => round_div(n, d, mode),
                            _ => continue,
                        };
                        assert_eq!(
                            div_long(au, n_exp, bu, d_exp, mode),
                            direct,
                            "{au}·10^{n_exp} / {bu}·10^{d_exp} under {mode:?}"
                        );
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 100_000, "only {checked} cases ran");
}

#[test]
fn ten_times_a_remainder_never_overflows() {
    let d = 1u128 << 127;
    assert_eq!(mul10_divmod(d - 1, d), (9, d - 10));
    assert_eq!(mul10_divmod(0, d), (0, 0));
    assert_eq!(mul10_divmod(1, 3), (3, 1));
}

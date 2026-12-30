//! Exact quantity and money arithmetic on integers. No floating point anywhere.

use crate::{OpsError, Result};

/// Keeps every sum of ledger quantities comfortably inside `i64`.
pub const MAX_QTY_BASE: i64 = 1_000_000_000_000_000;
pub const MAX_MONEY_MINOR: i64 = 1_000_000_000_000_000;
pub const MAX_SCALE: u32 = 6;
pub const MAX_FACTOR: i64 = 1_000_000_000;

fn pow10(exponent: u32) -> i128 {
    10_i128.pow(exponent)
}

/// Parses an unsigned decimal such as `12` or `2.5` into digits and decimal places.
fn parse_decimal(input: &str, field: &'static str) -> Result<(i128, u32)> {
    let bad = || {
        OpsError::invalid(
            field,
            "Enter a number using digits and a dot, for example 12 or 2.5.",
        )
    };
    let input = input.trim();
    let (whole, fraction) = input.split_once('.').unwrap_or((input, ""));
    if whole.is_empty()
        || !whole.chars().all(|c| c.is_ascii_digit())
        || !fraction.chars().all(|c| c.is_ascii_digit())
        || (input.contains('.') && fraction.is_empty())
    {
        return Err(bad());
    }
    let fraction = fraction.trim_end_matches('0');
    if whole.len() > 16 || fraction.len() > MAX_SCALE as usize {
        return Err(OpsError::invalid(
            field,
            "That number is too large or has too many decimal places.",
        ));
    }
    let digits = format!("{whole}{fraction}")
        .parse::<i128>()
        .map_err(|_| bad())?;
    Ok((digits, fraction.len() as u32))
}

/// Converts a quantity of a unit into scaled base units, refusing anything inexact.
pub fn to_base(
    quantity: &str,
    factor_num: i64,
    factor_den: i64,
    scale: u32,
    field: &'static str,
) -> Result<i64> {
    let (digits, decimals) = parse_decimal(quantity, field)?;
    let numerator = digits
        .checked_mul(i128::from(factor_num))
        .and_then(|v| v.checked_mul(pow10(scale)));
    let denominator = pow10(decimals).checked_mul(i128::from(factor_den));
    let (Some(numerator), Some(denominator)) = (numerator, denominator) else {
        return Err(OpsError::invalid(field, "That quantity is too large."));
    };
    if numerator % denominator != 0 {
        return Err(OpsError::invalid(
            field,
            "That quantity does not convert exactly into this product's base unit.",
        ));
    }
    i64::try_from(numerator / denominator)
        .ok()
        .filter(|v| *v <= MAX_QTY_BASE)
        .ok_or_else(|| OpsError::invalid(field, "That quantity is too large."))
}

/// Whether one whole unit can be held at the product's precision.
pub fn factor_is_representable(factor_num: i64, factor_den: i64, scale: u32) -> bool {
    factor_den > 0 && (i128::from(factor_num) * pow10(scale)) % i128::from(factor_den) == 0
}

pub fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Formats a scaled integer, for example `format_scaled(2500, 3)` is `2.5`.
pub fn format_scaled(value: i64, scale: u32) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let magnitude = value.unsigned_abs();
    if scale == 0 {
        return format!("{sign}{magnitude}");
    }
    let unit = 10_u64.pow(scale);
    let fraction = format!("{:0width$}", magnitude % unit, width = scale as usize);
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        format!("{sign}{}", magnitude / unit)
    } else {
        format!("{sign}{}.{fraction}", magnitude / unit)
    }
}

/// A base quantity expressed in a unit, when that is an exact short decimal.
pub fn from_base(base: i64, factor_num: i64, factor_den: i64, scale: u32) -> Option<String> {
    let numerator = i128::from(base) * i128::from(factor_den) * pow10(MAX_SCALE);
    let denominator = i128::from(factor_num) * pow10(scale);
    if numerator % denominator != 0 {
        return None;
    }
    i64::try_from(numerator / denominator)
        .ok()
        .map(|v| format_scaled(v, MAX_SCALE))
}

/// Decimal places of the currency's minor unit (ISO 4217). Registration only
/// creates TZS businesses; any other code is refused rather than guessed.
pub fn currency_exponent(currency: &str) -> Result<u32> {
    match currency {
        "TZS" => Ok(2),
        _ => Err(OpsError::conflict(
            "Prices are supported for TZS businesses only.",
        )),
    }
}

/// Removes thousands separators from an amount such as `13,500`, but only when
/// every group is exactly three digits, so `2,5` is never read as `25`.
fn ungroup(input: &str) -> String {
    let input = input.trim();
    let (whole, rest) = input.split_at(input.find('.').unwrap_or(input.len()));
    let mut groups = whole.split(',');
    let first = groups.next().unwrap_or_default();
    let grouped =
        (1..=3).contains(&first.len()) && whole.contains(',') && groups.all(|g| g.len() == 3);
    if grouped {
        format!("{}{rest}", whole.replace(',', ""))
    } else {
        input.to_owned()
    }
}

pub fn parse_money(input: &str, currency: &str, field: &'static str) -> Result<i64> {
    let exponent = currency_exponent(currency)?;
    let (digits, decimals) = parse_decimal(&ungroup(input), field)?;
    if decimals > exponent {
        return Err(OpsError::invalid(
            field,
            format!("{currency} amounts have at most {exponent} decimal places."),
        ));
    }
    digits
        .checked_mul(pow10(exponent - decimals))
        .and_then(|v| i64::try_from(v).ok())
        .filter(|v| *v <= MAX_MONEY_MINOR)
        .ok_or_else(|| OpsError::invalid(field, "That amount is too large."))
}

/// For display: thousands separators, and cents only when there are any.
pub fn format_money(minor: i64, currency: &str) -> Result<String> {
    let unit = 10_u64.pow(currency_exponent(currency)?);
    let sign = if minor < 0 { "-" } else { "" };
    let minor = minor.unsigned_abs();
    let whole = (minor / unit).to_string();
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let cents = minor % unit;
    Ok(if cents == 0 {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped}.{cents:02}")
    })
}

fn round_half_up(numerator: i128, denominator: i128) -> Option<i64> {
    let doubled = numerator.checked_mul(2)?.checked_add(denominator)?;
    i64::try_from(doubled / denominator.checked_mul(2)?).ok()
}

/// Price of a quantity: `unit price x quantity in that unit`, rounded half-up
/// to the minor unit once per line. This is the only place a sale rounds, so the
/// open rounding decision (D-10) can be changed here.
pub fn line_amount(
    unit_price_minor: i64,
    qty_base: i64,
    factor_num: i64,
    factor_den: i64,
    scale: u32,
) -> Result<i64> {
    let too_large = || OpsError::invalid("quantity", "That line amount is too large.");
    let numerator = i128::from(unit_price_minor)
        .checked_mul(i128::from(qty_base))
        .and_then(|v| v.checked_mul(i128::from(factor_den)))
        .ok_or_else(too_large)?;
    round_half_up(numerator, i128::from(factor_num) * pow10(scale))
        .filter(|v| *v <= MAX_MONEY_MINOR)
        .ok_or_else(too_large)
}

/// Adds amounts, refusing a total too large to store.
pub fn sum(amounts: impl IntoIterator<Item = i64>) -> Result<i64> {
    let total: i128 = amounts.into_iter().map(i128::from).sum();
    i64::try_from(total)
        .ok()
        .filter(|v| *v <= MAX_MONEY_MINOR)
        .ok_or_else(|| OpsError::invalid("amount", "That total is too large."))
}

/// The part of `total` that `part` of `whole` stands for. Taking the difference
/// between cumulative shares makes partial returns add up to exactly the total.
pub fn share_of(total: i64, part: i64, whole: i64) -> Result<i64> {
    round_half_up(i128::from(total) * i128::from(part), i128::from(whole))
        .ok_or_else(|| OpsError::invalid("quantity", "That amount is too large."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_only_exact_quantities() {
        assert_eq!(to_base("2", 24, 1, 0, "q").unwrap(), 48);
        assert_eq!(to_base("2.5", 12, 1, 0, "q").unwrap(), 30);
        assert_eq!(to_base("0.750", 1, 1, 3, "q").unwrap(), 750);
        assert_eq!(to_base("3", 1, 3, 0, "q").unwrap(), 1);
        for (quantity, num, den, scale) in [
            ("0.5", 1, 1, 0),
            ("1", 1, 3, 0),
            ("2.05", 12, 1, 0),
            ("0.0001", 1, 1, 3),
        ] {
            assert!(
                to_base(quantity, num, den, scale, "q").is_err(),
                "{quantity} {num}/{den}"
            );
        }
    }

    #[test]
    fn rejects_anything_that_is_not_a_plain_decimal() {
        for input in [
            "",
            " ",
            "-1",
            "+1",
            "1,000",
            "1e3",
            "1.",
            ".5",
            "abc",
            "1.2.3",
            "99999999999999999",
            "NaN",
        ] {
            assert!(to_base(input, 1, 1, 6, "q").is_err(), "{input:?}");
        }
    }

    #[test]
    fn large_values_are_refused_rather_than_wrapped() {
        assert!(to_base("9999999999999999", MAX_FACTOR, 1, 6, "q").is_err());
        assert!(parse_money("9999999999999999", "TZS", "p").is_err());
    }

    #[test]
    fn formats_quantities_and_money() {
        assert_eq!(format_scaled(-2500, 3), "-2.5");
        assert_eq!(format_scaled(7, 3), "0.007");
        assert_eq!(format_scaled(12000, 3), "12");
        assert_eq!(from_base(30, 12, 1, 0).as_deref(), Some("2.5"));
        assert_eq!(from_base(1, 3, 1, 0), None);
        assert_eq!(parse_money("1500.5", "TZS", "p").unwrap(), 150_050);
        assert_eq!(format_money(123_456_750, "TZS").unwrap(), "1,234,567.50");
        assert_eq!(format_money(150_000, "TZS").unwrap(), "1,500");
        assert_eq!(
            parse_money("1,234,567.50", "TZS", "p").unwrap(),
            123_456_750
        );
        for ambiguous in ["2,5", "1,50", ",500", "1,2345", "1.000,50"] {
            assert!(parse_money(ambiguous, "TZS", "p").is_err(), "{ambiguous}");
        }
        assert!(parse_money("1.005", "TZS", "p").is_err());
        assert!(parse_money("1", "XXX", "p").is_err());
    }

    #[test]
    fn negative_money_is_grouped_like_positive() {
        assert_eq!(format_money(-15_000_050, "TZS").unwrap(), "-150,000.50");
        assert_eq!(format_money(-5, "TZS").unwrap(), "-0.05");
    }

    #[test]
    fn line_amounts_round_half_up_once() {
        assert_eq!(line_amount(1_400_000, 48, 24, 1, 0).unwrap(), 2_800_000);
        assert_eq!(line_amount(100, 5, 1, 1, 3).unwrap(), 1); // 0.5 rounds up
        assert_eq!(line_amount(100, 4, 1, 1, 3).unwrap(), 0);
        assert_eq!(line_amount(155_500, 335, 1, 1, 3).unwrap(), 52_093); // 52,092.5
        assert!(line_amount(MAX_MONEY_MINOR, MAX_QTY_BASE, 1, MAX_FACTOR, 0).is_err());
        assert!(line_amount(MAX_MONEY_MINOR, 2, 1, 1, 0).is_err());
    }

    #[test]
    fn cumulative_shares_add_up_to_the_total() {
        let (total, whole) = (10_000, 3);
        let mut credited = 0;
        for returned in 1..=whole {
            credited += share_of(total, returned, whole).unwrap() - credited;
        }
        assert_eq!(credited, total);
    }
}

//! Numeric range regex generators calibrated specifically for Path of Exile 2's regex dialect.
//!
//! Uses `[0-9]` instead of `.` (since `.` matches spaces/letters/hyphens in PoE 2) and `\d{2,}` /
//! `\d{3,}` / `\d{4,}` instead of `?` (which PoE 2's in-game engine does not support).

/// Maximum number of values enumerated inline before falling back to `AND(>=min, <=max)`.
pub const MAX_ENUMERATE_RANGE: u32 = 50;

/// Generates a PoE 2 regex pattern matching numbers `>=` the digits parsed from `number`.
///
/// When `round10` is `true`, rounds the threshold down to the nearest multiple of 10.
#[must_use]
pub fn generate_number_regex(number: &str, round10: bool) -> String {
    let digits: String = number.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return String::new();
    }

    let Ok(parsed) = digits.parse::<u32>() else {
        return String::new();
    };

    let quant = if round10 { (parsed / 10) * 10 } else { parsed };
    if quant == 0 {
        if round10 && digits.len() == 1 {
            return "[0-9]".to_owned();
        }
        return String::new();
    }

    if quant >= 100 {
        return three_digit_min(quant);
    }

    if quant > 9 {
        let d0 = quant / 10;
        let d1 = quant % 10;

        if d0 == 9 {
            return match d1 {
                0 => r"(9[0-9]|\d{3,})".to_owned(),
                9 => r"(99|\d{3,})".to_owned(),
                _ => format!(r"(9[{d1}-9]|\d{{3,}})"),
            };
        }

        if d1 == 0 {
            return format!(r"([{d0}-9][0-9]|\d{{3,}})");
        }

        return format!(r"({d0}[{d1}-9]|[{}-9][0-9]|\d{{3,}})", d0 + 1);
    }

    if quant == 9 {
        r"(9|\d{2,})".to_owned()
    } else {
        format!(r"([{quant}-9]|\d{{2,}})")
    }
}

/// Generates a PoE 2 regex pattern matching non-negative integers `<=` the digits parsed from `number`.
#[must_use]
pub fn generate_max_number_regex(number: &str, round10: bool) -> String {
    let digits: String = number.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return String::new();
    }

    let Ok(parsed) = digits.parse::<u32>() else {
        return String::new();
    };

    let quant = if round10 {
        parsed.div_ceil(10) * 10
    } else {
        parsed
    };

    if quant == 0 {
        return "(0)".to_owned();
    }
    if quant >= 100 {
        return three_digit_max(quant);
    }
    if quant > 9 {
        return two_digit_max(quant);
    }
    if quant >= 9 {
        return "([0-9])".to_owned();
    }
    format!("([0-{quant}])")
}

/// Generates a compact PoE 2 regex pattern matching strictly `[min, max]` inclusive.
///
/// Uses decade grouping (e.g. `27..=52` -> `(2[7-9]|3[0-9]|4[0-9]|5[0-2])`) and splits cleanly
/// across 1/2/3-digit boundaries (`98..=102` -> `(9[8-9]|10[0-2])`). Returns `None` if `min > max`
/// or `max - min + 1 > MAX_ENUMERATE_RANGE`.
#[must_use]
pub fn generate_enumerated_range_regex(min: u32, max: u32) -> Option<String> {
    if min > max {
        return None;
    }
    let span = max - min + 1;
    if span > MAX_ENUMERATE_RANGE {
        return None;
    }
    if min == max {
        return Some(min.to_string());
    }
    if span == 2 {
        return Some(format!("({min}|{max})"));
    }

    if let Some(compact) = generate_compact_enumeration(min, max) {
        return Some(compact);
    }

    let flat: Vec<String> = (min..=max).map(|v| v.to_string()).collect();
    Some(format!("({})", flat.join("|")))
}

fn two_digit_max(n: u32) -> String {
    let d0 = n / 10;
    let d1 = n % 10;

    if d1 == 0 {
        if d0 == 1 {
            return "([0-9]|10)".to_owned();
        }
        return format!("([0-9]|[1-{}][0-9]|{n})", d0 - 1);
    }
    if d0 == 1 {
        return format!("([0-9]|1[0-{d1}])");
    }
    let prefix_part = if d0 > 2 {
        format!("[1-{}][0-9]", d0 - 1)
    } else {
        "1[0-9]".to_owned()
    };
    format!("([0-9]|{prefix_part}|{d0}[0-{d1}])")
}

fn three_digit_max(n: u32) -> String {
    let d0 = n / 100;
    let d1 = (n / 10) % 10;
    let d2 = n % 10;

    if d1 == 0 && d2 == 0 {
        if d0 == 1 {
            return "([0-9]|[1-9][0-9]|100)".to_owned();
        }
        return format!("([0-9]|[1-9][0-9]|[1-{}][0-9][0-9]|{n})", d0 - 1);
    }

    if d0 == 1 {
        if d1 == 0 {
            return format!("([0-9]|[1-9][0-9]|10[0-{d2}])");
        }
        if d2 == 0 {
            return format!("([0-9]|[1-9][0-9]|1[0-{}][0-9]|{n})", d1 - 1);
        }
        let prev_d1 = d1.saturating_sub(1);
        if prev_d1 == 0 {
            return format!("([0-9]|[1-9][0-9]|10[0-9]|1{d1}[0-{d2}])");
        }
        return format!("([0-9]|[1-9][0-9]|1[0-{prev_d1}][0-9]|1{d1}[0-{d2}])");
    }

    let prev_digits = if d0 > 2 {
        format!("[1-{}][0-9][0-9]", d0 - 1)
    } else {
        "1[0-9][0-9]".to_owned()
    };

    if d1 == 0 {
        return format!("([0-9]|[1-9][0-9]|{prev_digits}|{d0}0[0-{d2}])");
    }

    let prev_d1 = d1 - 1;
    if d2 == 0 {
        if prev_d1 == 0 {
            return format!("([0-9]|[1-9][0-9]|{prev_digits}|{d0}0[0-9]|{n})");
        }
        return format!("([0-9]|[1-9][0-9]|{prev_digits}|{d0}[0-{prev_d1}][0-9]|{n})");
    }

    if prev_d1 == 0 {
        format!("([0-9]|[1-9][0-9]|{prev_digits}|{d0}0[0-9]|{d0}{d1}[0-{d2}])")
    } else {
        format!("([0-9]|[1-9][0-9]|{prev_digits}|{d0}[0-{prev_d1}][0-9]|{d0}{d1}[0-{d2}])")
    }
}

fn three_digit_min(n: u32) -> String {
    let d0 = n / 100;
    let d1 = (n / 10) % 10;
    let d2 = n % 10;

    if d1 == 0 && d2 == 0 {
        if d0 == 9 {
            return r"(9[0-9][0-9]|\d{4,})".to_owned();
        }
        if d0 == 1 {
            return r"\d{3,}".to_owned();
        }
        return format!(r"([{d0}-9][0-9][0-9]|\d{{4,}})");
    }

    let head = if d2 == 0 {
        if d1 == 9 {
            format!("{d0}9[0-9]")
        } else {
            format!("{d0}[{d1}-9][0-9]")
        }
    } else if d1 == 0 {
        format!("{d0}(0[{d2}-9]|[1-9][0-9])")
    } else if d1 == 9 && d2 == 9 {
        format!("{d0}99")
    } else if d1 == 9 {
        format!("{d0}9[{d2}-9]")
    } else {
        format!("{d0}({d1}[{d2}-9]|[{} - 9][0-9])", d1 + 1).replace(" - ", "-")
    };

    if d0 == 9 {
        head
    } else {
        format!(r"({head}|[{}-9][0-9][0-9]|\d{{4,}})", d0 + 1)
    }
}

fn generate_compact_enumeration(min: u32, max: u32) -> Option<String> {
    let min_digits = digit_count(min);
    let max_digits = digit_count(max);

    if min_digits != max_digits {
        let boundary = 10_u32.pow(min_digits);
        let lower_part = generate_compact_enumeration(min, boundary - 1)?;
        let upper_part = generate_compact_enumeration(boundary, max)?;
        return Some(format!(
            "({}|{})",
            unwrap_parens(&lower_part),
            unwrap_parens(&upper_part)
        ));
    }

    let mut segments = Vec::new();
    match min_digits {
        1 => {
            if min == max {
                return Some(min.to_string());
            }
            if min == 0 && max == 9 {
                return Some("[0-9]".to_owned());
            }
            return Some(format!("[{min}-{max}]"));
        }
        2 => {
            let mut current = min;
            while current <= max {
                let tens = current / 10;
                let decade_end = tens * 10 + 9;
                let seg_end = decade_end.min(max);
                segments.push(format_decade_segment(
                    &tens.to_string(),
                    current % 10,
                    seg_end % 10,
                    seg_end - current + 1,
                ));
                current = seg_end + 1;
            }
        }
        3 => {
            let mut current = min;
            while current <= max {
                let hundreds = current / 100;
                let tens = (current % 100) / 10;
                let decade_end = hundreds * 100 + tens * 10 + 9;
                let seg_end = decade_end.min(max);
                let prefix = format!("{hundreds}{tens}");
                segments.push(format_decade_segment(
                    &prefix,
                    current % 10,
                    seg_end % 10,
                    seg_end - current + 1,
                ));
                current = seg_end + 1;
            }
        }
        _ => return None,
    }

    if segments.is_empty() {
        return None;
    }
    if segments.len() == 1 {
        return Some(segments.into_iter().next().unwrap_or_default());
    }
    Some(format!("({})", segments.join("|")))
}

fn digit_count(mut n: u32) -> u32 {
    if n == 0 {
        return 1;
    }
    let mut digits = 0;
    while n > 0 {
        n /= 10;
        digits += 1;
    }
    digits
}

fn unwrap_parens(s: &str) -> &str {
    s.strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or(s)
}

fn format_decade_segment(prefix: &str, start_ones: u32, end_ones: u32, count: u32) -> String {
    if count == 1 || start_ones == end_ones {
        format!("{prefix}{start_ones}")
    } else if start_ones == 0 && end_ones == 9 {
        format!("{prefix}[0-9]")
    } else {
        format!("{prefix}[{start_ones}-{end_ones}]")
    }
}

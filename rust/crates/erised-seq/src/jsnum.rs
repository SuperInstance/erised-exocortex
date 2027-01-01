//! ECMAScript `Number::toString(x, 10)` — the exact form `JSON.stringify`
//! emits for finite f64. Identity-critical: every chain hash preimage runs
//! numbers through this. `-0` -> `"0"`, integral floats -> no `.0`,
//! `1e21` -> `"1e+21"` (n > 21 or n <= -6 switches to exponential form).

/// JS Number::toString base 10 for finite x. None for NaN/±Infinity
/// (JSON.stringify renders those as "null"; String() keeps "NaN"/"Infinity").
pub fn js_number(x: f64) -> Option<String> {
    if x.is_nan() {
        return None;
    }
    if x == 0.0 {
        // covers both +0 and -0 (JSON.stringify(-0) === "0")
        return Some("0".into());
    }
    if !x.is_finite() {
        return None;
    }
    let neg = x < 0.0;
    let ax = x.abs();
    // Rust's LowerExp is shortest round-trip (Ryu); recover digits + exponent.
    let e = format!("{ax:e}");
    let (mant, exp) = e.split_once('e').expect("rust lower-exp shape");
    let exp: i32 = exp.parse().expect("rust lower-exp exponent");
    let mut digits = String::new();
    for c in mant.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        }
    }
    let digits = digits.trim_start_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let k = digits.len() as i32; // significant digit count (digits are ASCII)
                                 // Rust: x = d.ddd * 10^exp with k digits  =>  ES s * 10^(n-k) = x => n = exp + 1
    let nn = exp + 1;
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if k <= nn && nn <= 21 {
        out.push_str(digits);
        for _ in 0..(nn - k) {
            out.push('0');
        }
    } else if nn > 0 && nn <= 21 {
        let head: String = digits.chars().take(nn as usize).collect();
        let tail: String = digits.chars().skip(nn as usize).collect();
        out.push_str(&head);
        out.push('.');
        out.push_str(&tail);
    } else if nn > -6 && nn <= 0 {
        out.push_str("0.");
        for _ in 0..(-nn) {
            out.push('0');
        }
        out.push_str(digits);
    } else {
        let mut it = digits.chars();
        let first = it.next().unwrap();
        out.push(first);
        let rest: String = it.collect();
        if !rest.is_empty() {
            out.push('.');
            out.push_str(&rest);
        }
        out.push('e');
        let m = nn - 1;
        if m >= 0 {
            out.push('+');
        } else {
            out.push('-');
        }
        out.push_str(&m.abs().to_string());
    }
    Some(out)
}

/// JS `Math.round` (half toward +INFINITY, NOT away from zero).
/// floor(x + 0.5): differs from JS only in the SIGN OF ZERO for -0.5 < x < 0
/// (JS yields -0, this yields +0); js_number renders both as "0", and every
/// rounding site in this family feeds a non-negative product, so the emitted
/// bytes are identical. f64::round (half away from 0) would NOT be equivalent.
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// JS `Number.prototype.toFixed(f)` for f=3 (half toward +INFINITY: for exact
/// ties on negatives the magnitude rounds DOWN, e.g. (-0.0625).toFixed(3) ===
/// "-0.062"). Used only in thrown-message strings, never in hashed bytes.
pub fn js_to_fixed(x: f64, f: usize) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    let neg = x < 0.0;
    let ax = x.abs();
    let e = format!("{ax:e}");
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let digits = digits.trim_start_matches('0').to_string();
    let digits = if digits.is_empty() {
        "0".to_string()
    } else {
        digits
    };
    let nn = exp + 1; // x = 0.digits * 10^nn
    let mut int_part: Vec<char> = Vec::new();
    let mut frac_part: Vec<char> = Vec::new();
    if nn <= 0 {
        frac_part.extend(std::iter::repeat('0').take((-nn) as usize));
        frac_part.extend(digits.chars());
    } else if (nn as usize) >= digits.len() {
        int_part.extend(digits.chars());
        int_part.extend(std::iter::repeat('0').take(nn as usize - digits.len()));
    } else {
        int_part.extend(digits.chars().take(nn as usize));
        frac_part.extend(digits.chars().skip(nn as usize));
    }
    // Round at position f, half toward +INF (negatives tie downward).
    let round_up = if frac_part.len() > f {
        let rest = &frac_part[f..];
        if rest[0] > '5' {
            true
        } else if rest[0] == '5' {
            let exact_tie = rest.len() == 1 || rest[1..].iter().all(|&c| c == '0');
            if exact_tie {
                !neg
            } else {
                true
            }
        } else {
            false
        }
    } else {
        false
    };
    frac_part.truncate(f);
    let mut carry = round_up;
    if carry {
        for c in frac_part.iter_mut().rev() {
            if *c == '9' {
                *c = '0';
            } else {
                *c = ((*c as u8) + 1) as char;
                carry = false;
                break;
            }
        }
        if carry {
            for c in int_part.iter_mut().rev() {
                if *c == '9' {
                    *c = '0';
                } else {
                    *c = ((*c as u8) + 1) as char;
                    carry = false;
                    break;
                }
            }
            if carry {
                int_part.insert(0, '1');
            }
        }
    }
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if int_part.is_empty() {
        out.push('0');
    } else {
        out.extend(int_part);
    }
    if f > 0 {
        out.push('.');
        while frac_part.len() < f {
            frac_part.push('0');
        }
        out.extend(frac_part.iter().take(f));
    }
    out
}
